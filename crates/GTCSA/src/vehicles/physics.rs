//! Raycast-suspension vehicle solver (Workstream E, step E1).
//!
//! Every active vehicle is a Rapier dynamic body whose hull rides on a downward
//! suspension probe per wheel. The probe starts at the **authored** GLB wheel
//! pivot, so a wheel never leaves its suspension mount: compression only moves
//! the tyre along the chassis up axis between [`VehicleHandlingSpec::max_bump`]
//! and [`VehicleHandlingSpec::max_droop`].
//!
//! The spring is preloaded by the wheel's share of the vehicle weight, which is
//! what keeps the chassis at the authored ride height (static tyre contact
//! `y = 0`) with zero suspension displacement. Compression above zero adds force
//! (bump), negative compression unloads the spring (droop / full rebound) until
//! the droop clamp stops it.
//!
//! Everything here is deterministic: fixed `dt`, no wall clock, no RNG.

use engine_physics::{
    ColliderKind, ColliderTag, HybridPhysicsWorld, RigidBodyHandle, cast_vehicle_wheel_ray,
};
use glam::{Quat, Vec3};

use crate::vehicle_glb::WheelCorner;

use super::{VehicleHandlingSpec, VehicleRig};

/// World gravity used by [`HybridPhysicsWorld`] (`-18.5 m/s²`). The spring
/// preload divides the vehicle weight by the wheel count, so it must match.
pub const VEHICLE_GRAVITY: f32 = 18.5;

/// Driver intent for one fixed tick.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct VehicleInput {
    /// `-1.0` reverse .. `+1.0` full throttle.
    pub throttle: f32,
    /// `-1.0` right .. `+1.0` left.
    pub steer: f32,
    /// `S`: brake while rolling forward, reverse once stopped.
    pub brake: bool,
    /// `Space`: drops rear lateral grip for a controllable drift.
    pub handbrake: bool,
}

impl VehicleInput {
    pub const NEUTRAL: Self = Self {
        throttle: 0.0,
        steer: 0.0,
        brake: false,
        handbrake: false,
    };

    pub fn sanitized(self) -> Self {
        Self {
            throttle: if self.throttle.is_finite() {
                self.throttle.clamp(-1.0, 1.0)
            } else {
                0.0
            },
            steer: if self.steer.is_finite() {
                self.steer.clamp(-1.0, 1.0)
            } else {
                0.0
            },
            ..self
        }
    }
}

/// Per-wheel state handed to the renderer and the next solver tick.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SuspensionState {
    /// Signed compression in metres: `+` bump (tyre up into the arch), `-` droop.
    pub compression: [f32; 6],
    pub compression_vel: [f32; 6],
    /// `true` when the probe found ground under that wheel this tick.
    pub contact: [bool; 6],
    /// Render offset along the chassis up axis, clamped to the authored travel.
    pub travel: [f32; 6],
    pub steer: f32,
    /// Accumulated roll angle per wheel (radians).
    pub spin_angle: [f32; 6],
}

impl Default for SuspensionState {
    fn default() -> Self {
        Self {
            compression: [0.0; 6],
            compression_vel: [0.0; 6],
            contact: [false; 6],
            travel: [0.0; 6],
            steer: 0.0,
            spin_angle: [0.0; 6],
        }
    }
}

impl SuspensionState {
    /// Renderer-facing travel for a wheel corner. Zero at the authored mount.
    pub fn travel_for(&self, corner: WheelCorner) -> f32 {
        self.travel[corner.index()]
    }

    pub fn grounded(&self) -> bool {
        self.contact.iter().any(|contact| *contact)
    }

    /// Resets the solver without touching the body (used when teleporting a
    /// vehicle back to the road).
    pub fn reset(&mut self) {
        *self = Self::default();
    }
}

/// What one solver tick produced.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct VehicleStep {
    pub steer: f32,
    /// Signed speed along the chassis nose (`-Z` is forward).
    pub forward_speed: f32,
    pub contacts: [bool; 6],
    pub max_compression: f32,
    pub grounded: bool,
    /// Handbrake was held this tick (host uses it for skid smoke / audio).
    pub handbrake: bool,
}

/// Suspends one vehicle body on its wheel rays and integrates the tyre forces
/// for one fixed tick. `dt` must be the world's fixed step (128 Hz).
pub fn step_raycast_vehicle(
    world: &mut HybridPhysicsWorld,
    body: RigidBodyHandle,
    rig: &VehicleRig,
    spec: &VehicleHandlingSpec,
    input: VehicleInput,
    dt: f32,
    state: &mut SuspensionState,
) -> VehicleStep {
    let input = input.sanitized();
    let Some(kin) = world.body_kinematics(body) else {
        return VehicleStep {
            steer: state.steer,
            forward_speed: 0.0,
            contacts: [false; 6],
            max_compression: 0.0,
            grounded: false,
            handbrake: input.handbrake,
        };
    };
    if dt <= 0.0 {
        return VehicleStep {
            steer: state.steer,
            forward_speed: kin.linvel.dot(kin.forward()),
            contacts: state.contact,
            max_compression: state.compression.iter().copied().fold(0.0, f32::max),
            grounded: state.grounded(),
            handbrake: input.handbrake,
        };
    }

    let chassis_up = kin.up();
    let chassis_fwd = kin.forward();
    let chassis_right = kin.right();
    let forward_speed = kin.linvel.dot(chassis_fwd);
    let speed_ratio = (forward_speed.abs() / spec.max_speed_mps.max(1.0)).clamp(0.0, 1.0);
    // Speed-sensitive steering plus a lateral-acceleration cap: full lock on the
    // forecourt, a wide arc at speed so a top-heavy MRAP leans instead of gripping
    // hard enough to roll over.
    let wheelbase = (rig.mounts[WheelCorner::RearLeft.index()].z
        - rig.mounts[WheelCorner::FrontLeft.index()].z)
        .abs()
        .max(1.5);
    let speed_abs = forward_speed.abs().max(0.1);
    let lateral_limit = VEHICLE_GRAVITY * 0.88;
    let geometric_limit = (lateral_limit * wheelbase / (speed_abs * speed_abs)).atan();
    let steer_limit =
        (spec.max_steer_rad * (1.0 - 0.68 * speed_ratio)).min(geometric_limit.max(0.05));
    let steer_angle = input.steer * steer_limit;
    state.steer = steer_angle;

    struct WheelSample {
        corner: WheelCorner,
        compression: f32,
    }

    let mut total_force = Vec3::ZERO;
    let mut total_torque = Vec3::ZERO;
    let mut samples: Vec<WheelSample> = Vec::with_capacity(6);
    let mut contacts = [false; 6];

    let active_count = rig.wheel_count().max(1) as f32;
    let static_compression = spec.mass_kg * VEHICLE_GRAVITY / (active_count * spec.spring_k);
    let ray_length = rig.wheel_radius + spec.max_droop + 0.06;

    for corner in WheelCorner::ALL {
        let index = corner.index();
        if !rig.active[index] {
            continue;
        }
        let mount_local = rig.mounts[index];
        let mount_ws = kin.pos + kin.rot * mount_local;
        let Some(hit) = cast_vehicle_wheel_ray(world, mount_ws, -chassis_up, ray_length, body)
        else {
            state.contact[index] = false;
            state.compression[index] = -spec.max_droop;
            state.compression_vel[index] = 0.0;
            state.travel[index] = -spec.max_droop;
            continue;
        };
        // A wheel pressed against a wall must not be treated as ground.
        if hit.normal.dot(chassis_up) < 0.35 {
            state.contact[index] = false;
            state.compression[index] = -spec.max_droop;
            state.compression_vel[index] = 0.0;
            state.travel[index] = -spec.max_droop;
            continue;
        }
        contacts[index] = true;

        // Mount sits at the authored hub; at rest the ray length equals the
        // wheel radius, so compression is exactly zero and the tyre is on y=0.
        let mut compression =
            (rig.wheel_radius - hit.distance).clamp(-spec.max_droop, spec.max_bump);
        if !compression.is_finite() {
            compression = 0.0;
        }
        let comp_vel = ((compression - state.compression[index]) / dt).clamp(-3.5, 3.5);
        state.compression[index] = compression;
        state.compression_vel[index] = comp_vel;
        state.travel[index] = compression;
        state.contact[index] = true;

        let spring = spec.spring_k * (static_compression + compression) + spec.damper_c * comp_vel;
        let normal_force = spring.clamp(0.0, spec.mass_kg * VEHICLE_GRAVITY * 2.0 / active_count);
        let mut wheel_force = hit.normal * normal_force;

        // Steered wheel basis: +Y rotation steers the nose (-Z) to the left.
        let wheel_rot = if corner.steers() {
            kin.rot * Quat::from_rotation_y(steer_angle)
        } else {
            kin.rot
        };
        let wheel_fwd = wheel_rot * Vec3::NEG_Z;
        let wheel_right = wheel_rot * Vec3::X;

        let contact_vel = kin.point_velocity(hit.pos);
        let v_lat = contact_vel.dot(wheel_right);
        let v_long = contact_vel.dot(wheel_fwd);

        // Lateral tyre grip, with the handbrake dropping rear grip for drifts.
        let grip = if corner.steers() {
            spec.front_lateral_grip
        } else if input.handbrake {
            2.8
        } else {
            spec.rear_lateral_grip
        };
        let max_lat = normal_force * 1.15;
        let lat = (-v_lat * grip * (spec.mass_kg / active_count)).clamp(-max_lat, max_lat);
        wheel_force += wheel_right * lat;

        // Longitudinal drive / brake, rear-biased.
        let braking =
            input.brake || (input.handbrake && !corner.steers() && forward_speed.abs() > 0.5);
        if braking {
            let share = if corner.steers() { 0.30 } else { 0.70 };
            let brake = -v_long.signum() * spec.brake_force * share / active_count;
            wheel_force += wheel_fwd * brake;
        } else if input.throttle.abs() > 0.01
            && forward_speed < spec.max_speed_mps
            && forward_speed > -spec.max_speed_mps * 0.45
        {
            let share = if corner.steers() { 0.18 } else { 0.32 };
            let drive = input.throttle * spec.engine_force * share;
            wheel_force += wheel_fwd * drive;
        }

        total_force += wheel_force;
        total_torque += (hit.pos - kin.pos).cross(wheel_force);
        samples.push(WheelSample {
            corner,
            compression,
        });
    }

    // Aerodynamic drag + rolling resistance. The vertical component is tiny and
    // keeps the drag from fighting the suspension at rest (linvel ≈ 0).
    let speed = kin.linvel.length();
    total_force += -kin.linvel * (speed * 0.42 + 9.0);

    // Mild roll stabilization: the compression difference across an axle adds a
    // counter-torque around the forward axis, so hard cornering leans instead of
    // flipping. It never touches the wheel mounts themselves.
    if samples.len() >= 2 {
        let mut left: f32 = 0.0;
        let mut right: f32 = 0.0;
        let mut pairs: f32 = 0.0;
        for sample in &samples {
            if sample.corner.index() % 2 == 0 {
                left += sample.compression;
            } else {
                right += sample.compression;
            }
            pairs += 0.5;
        }
        let roll = (right - left) / pairs.max(1.0);
        let roll_rate = kin.angvel.dot(chassis_fwd);
        total_torque += chassis_fwd * (-roll * 12_000.0 - roll_rate * 5_000.0);
    }

    // Pitch stabilization (anti-dive / anti-wheelie): drive forces are applied at
    // the contact patch, which is below the centre of mass, so a heavy MRAP would
    // otherwise pull a wheelie and flip onto its roof on a full-throttle launch.
    if upright_for_pitch(chassis_up) {
        let pitch = chassis_fwd.y;
        let pitch_rate = kin.angvel.dot(chassis_right);
        total_torque += chassis_right * (-pitch * 22_000.0 - pitch_rate * 6_000.0);
    }

    // Arcade rollover guard: past ~25° of lean, add a righting torque so a full-
    // lock high-speed turn slides instead of ending on the roof. This acts on the
    // chassis only; wheel mounts and suspension travel are untouched.
    let upright = chassis_up.y;
    if upright < 0.90 {
        let axis = chassis_up.cross(Vec3::Y);
        if axis.length_squared() > 1e-6 {
            let axis = axis.normalize();
            let righting = (0.90 - upright) * 120_000.0;
            let damping = kin.angvel.dot(axis) * 4_500.0;
            total_torque += axis * (righting - damping).max(0.0);
        }
    }

    world.apply_body_force_and_torque(body, total_force, total_torque, dt);

    // Wheel roll: free wheels follow ground speed, handbrake locks the rears.
    let radius = rig.wheel_radius.max(0.05);
    for corner in WheelCorner::ALL {
        let index = corner.index();
        if !rig.active[index] {
            continue;
        }
        let locked = input.handbrake && !corner.steers();
        if !locked {
            let rolling = if contacts[index] {
                forward_speed
            } else {
                forward_speed * 0.35
            };
            state.spin_angle[index] =
                (state.spin_angle[index] - rolling / radius * dt) % std::f32::consts::TAU;
        }
    }

    let max_compression = state
        .compression
        .iter()
        .copied()
        .fold(f32::NEG_INFINITY, f32::max);
    VehicleStep {
        steer: steer_angle,
        forward_speed,
        contacts,
        max_compression: if max_compression.is_finite() {
            max_compression
        } else {
            0.0
        },
        grounded: contacts.iter().any(|contact| *contact),
        handbrake: input.handbrake,
    }
}

/// Pitch stabilization only helps while the chassis is broadly upright; on a
/// steep ramp the ramp itself should win.
fn upright_for_pitch(up: Vec3) -> bool {
    up.y > 0.80
}

/// Spawns the rigid chassis for a rig at a ground position (tyres on `y = 0`).
pub fn spawn_vehicle_body(
    world: &mut HybridPhysicsWorld,
    rig: &VehicleRig,
    spec: &VehicleHandlingSpec,
    ground: Vec3,
    yaw: f32,
    id: u32,
) -> (RigidBodyHandle, engine_physics::ColliderHandle) {
    let half = rig.collision_half;
    let center = Vec3::new(ground.x, ground.y + half.y, ground.z);
    let clearance = (rig.wheel_radius * 0.94).clamp(0.12, half.y * 0.8);
    let tag = ColliderTag {
        kind: ColliderKind::Vehicle,
        id,
        material: engine_core::MaterialKind::Metal,
    };
    let (body, collider) = world.add_vehicle_body(center, half, spec.mass_kg, clearance, tag);
    world.reset_body_pose(body, center, Quat::from_rotation_y(yaw));
    (body, collider)
}

/// Restores a rolled-over vehicle onto its wheels at `ground` without moving
/// its heading, clearing all velocities.
pub fn recover_vehicle(
    world: &mut HybridPhysicsWorld,
    body: RigidBodyHandle,
    rig: &VehicleRig,
    ground: Vec3,
    yaw: f32,
) {
    let center = Vec3::new(ground.x, ground.y + rig.collision_half.y, ground.z);
    world.reset_body_pose(body, center, Quat::from_rotation_y(yaw));
}
