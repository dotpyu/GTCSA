//! Phase 5: wanted-response police vehicles (patrol car and Bearcat).
//!
//! The rules layer drives both vehicles with the *same* lane-graph A* plan and
//! [`PurePursuit`] controller as the Phase 4b armoured van, so the police fleet
//! reuses the authored `map_hk_v022_roads` network instead of a straight line:
//!
//! * 1–2 stars dispatch a **patrol car** with two `police` officers,
//! * 3 stars dispatch the 6x6 **Caiman MRAP** with `police_tactical` officers
//!   (the Bearcat answers only if the Caiman GLB cannot load),
//! * the car halts at a sensible distance from the player, the crew dismounts
//!   and the hull stays behind as cover.
//!
//! Spawns start from [`POLICE_RESPONSE_ENTRIES`]; when no legal lane route
//! exists the host keeps the existing infantry response as the fallback.

use glam::Vec3;

use crate::lane_graph::{AuthoredRoadSource, LaneGraph, LaneRoute, PurePursuit, plan_lane_path};
use crate::map_hk_cyberpunk::v022_roads::POLICE_RESPONSE_ENTRIES;
use crate::modes::HeatTier;

/// Cruise speed of a responding unit in metres per second (~34 km/h; sirens and
/// a city grid, not a motorway).
pub const GTA_POLICE_CRUISE_SPEED: f32 = 9.5;
/// Distance from the player at which the unit stops and deploys.
pub const GTA_POLICE_STOP_DISTANCE: f32 = 14.0;
/// Seconds the unit stands parked before the crew dismounts.
pub const GTA_POLICE_DISMOUNT_SECS: f32 = 1.2;
/// Tightest radius the controller may use on the police route.
pub const GTA_POLICE_TURN_RADIUS: f32 = 4.5;
/// Beyond this camera distance the unit switches to the LOD1 scene.
pub const GTA_POLICE_LOD_DISTANCE: f32 = 30.0;
/// Patrol crew (a two-officer sedan).
pub const GTA_PATROL_OFFICERS: u8 = 2;
/// Caiman / Bearcat crew (a tactical team).
pub const GTA_TACTICAL_OFFICERS: u8 = 4;

/// Which vehicle answers the call.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PoliceVehicleKind {
    PatrolCar,
    /// 6x6 Caiman MRAP, the active 3-star vehicle.
    Caiman,
    /// 4x4 Bearcat, kept as the 3-star fallback if the Caiman GLB is missing.
    Bearcat,
}

impl PoliceVehicleKind {
    /// Tier → vehicle. 1–2 stars send a patrol car, 3+ stars the Caiman; a
    /// cleared wanted level sends nothing.
    pub const fn from_tier(tier: HeatTier) -> Option<Self> {
        match tier {
            HeatTier::Clear => None,
            HeatTier::PatrolInvestigate => Some(Self::PatrolCar),
            HeatTier::CyberSwat | HeatTier::ExoResponse => Some(Self::Caiman),
        }
    }

    /// Asset folder under `assets/vehicles/`.
    pub const fn asset(self) -> &'static str {
        match self {
            Self::PatrolCar => "police_car",
            Self::Caiman => "caiman",
            Self::Bearcat => "bearcat",
        }
    }

    /// Officer rig folder under `assets/characters/`.
    pub const fn officer_asset(self) -> &'static str {
        match self {
            Self::PatrolCar => "police",
            Self::Caiman | Self::Bearcat => "police_tactical",
        }
    }

    pub const fn officers(self) -> u8 {
        match self {
            Self::PatrolCar => GTA_PATROL_OFFICERS,
            Self::Caiman | Self::Bearcat => GTA_TACTICAL_OFFICERS,
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::PatrolCar => "PATROL CAR",
            Self::Caiman => "CAIMAN MRAP",
            Self::Bearcat => "BEARCAT",
        }
    }

    /// Drivable kind the registry spawns this unit's hull as.
    pub const fn drive_kind(self) -> crate::vehicles::VehicleKind {
        match self {
            Self::PatrolCar => crate::vehicles::VehicleKind::PatrolCar,
            Self::Caiman => crate::vehicles::VehicleKind::Caiman,
            Self::Bearcat => crate::vehicles::VehicleKind::Bearcat,
        }
    }

    /// Manifest half extents, used when the GLB collision proxy is unavailable.
    /// The Caiman box is the authored 6.651 × 2.402 × 2.510 m proxy, i.e.
    /// `(width, height, length) / 2`. The registry now owns the hull body, so
    /// this stays as the documented cover-box contract for QA captures.
    #[allow(dead_code)]
    pub const fn fallback_half(self) -> [f32; 3] {
        match self {
            Self::PatrolCar => [0.8416, 0.6443, 2.2580],
            Self::Caiman => [1.2010, 1.2550, 3.3255],
            Self::Bearcat => [1.0471, 1.2909, 2.9185],
        }
    }

    /// The next vehicle that can answer the same tier when this one's GLB is
    /// missing. Only the Caiman has a fallback; the patrol car has none.
    pub const fn fallback(self) -> Option<Self> {
        match self {
            Self::Caiman => Some(Self::Bearcat),
            Self::PatrolCar | Self::Bearcat => None,
        }
    }
}

/// Where the unit is in its response.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PolicePhase {
    /// Driving the A* route toward the player.
    Rolling,
    /// Parked at the stop distance, crew still inside.
    Stopped,
    /// Crew deployed; the hull is static cover.
    Dismounted,
    /// Heat cleared; the host despawns the unit.
    Retired,
}

impl PolicePhase {
    pub const fn label(self) -> &'static str {
        match self {
            Self::Rolling => "RESPONDING",
            Self::Stopped => "STOPPED",
            Self::Dismounted => "DEPLOYED",
            Self::Retired => "CLEARED",
        }
    }
}

/// Host actions produced by [`PoliceVehicle::tick`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum PoliceEvent {
    /// Crew steps out at these world positions.
    Dismount { count: u8, positions: [[f32; 3]; 4] },
    /// The unit reached the player but has no crew left to deploy.
    Arrived,
}

/// One responding unit. `route` is the A* lane path from a
/// [`POLICE_RESPONSE_ENTRIES`] point to the player's lane node.
#[derive(Clone, Debug, PartialEq)]
pub struct PoliceVehicle {
    pub kind: PoliceVehicleKind,
    pub pos: [f32; 3],
    pub yaw: f32,
    pub speed: f32,
    /// Wheel roll angle in radians (render only).
    pub wheel_spin: f32,
    /// Front-axle steer angle in radians (render only).
    pub steer: f32,
    pub phase: PolicePhase,
    pub route: LaneRoute,
    pub cursor: usize,
    park_secs: f32,
    pub officers: u8,
    /// Entry label the unit spawned from (diagnostics).
    pub entry: &'static str,
    /// Seconds of siren clock, drives the light-bar blink.
    siren: f32,
    pub headlights: bool,
}

impl PoliceVehicle {
    /// Dispatches from the response entry that is closest to the player and has
    /// a legal lane route. Returns `None` when no entry can route, so the host
    /// keeps the infantry fallback.
    pub fn spawn(kind: PoliceVehicleKind, player_pos: [f32; 3]) -> Option<Self> {
        let graph = LaneGraph::from_source(&AuthoredRoadSource);
        let player = Vec3::from(player_pos);
        let mut best: Option<(f32, LaneRoute, &'static str)> = None;
        for (entry, label) in POLICE_RESPONSE_ENTRIES {
            let Some(route) = plan_lane_path(&graph, Vec3::from(entry), player) else {
                continue;
            };
            let score = (Vec3::from(entry) - player).length() + route.length * 0.25;
            if best.as_ref().is_none_or(|(best, ..)| score < *best) {
                best = Some((score, route, label));
            }
        }
        let (_, route, entry) = best?;
        let start = Vec3::from(*route.points.first()?);
        let next = Vec3::from(*route.points.get(1)?);
        let delta = next - start;
        Some(Self {
            kind,
            pos: start.to_array(),
            yaw: delta.x.atan2(delta.z),
            speed: 0.0,
            wheel_spin: 0.0,
            steer: 0.0,
            phase: PolicePhase::Rolling,
            route,
            cursor: 1,
            park_secs: 0.0,
            officers: kind.officers(),
            entry,
            siren: 0.0,
            headlights: true,
        })
    }

    pub fn is_live(&self) -> bool {
        matches!(
            self.phase,
            PolicePhase::Rolling | PolicePhase::Stopped | PolicePhase::Dismounted
        )
    }

    pub fn retire(&mut self) {
        self.phase = PolicePhase::Retired;
        self.speed = 0.0;
    }

    /// Red / blue beacon intensity, alternating every half cycle.
    pub fn beacon(&self) -> [f32; 2] {
        if !self.is_live() {
            return [0.0, 0.0];
        }
        if (self.siren * 2.4) % 2.0 < 1.0 {
            [1.0, 0.05]
        } else {
            [0.05, 1.0]
        }
    }

    /// Where the crew steps out: both flanks, staggered toward the rear.
    pub fn dismount_positions(&self) -> [[f32; 3]; 4] {
        let forward = Vec3::new(self.yaw.sin(), 0.0, self.yaw.cos());
        let right = Vec3::new(forward.z, 0.0, -forward.x);
        let base = Vec3::from(self.pos);
        let mut out = [[0.0; 3]; 4];
        for (index, slot) in out.iter_mut().enumerate() {
            let side = if index % 2 == 0 { -1.0 } else { 1.0 };
            let row = (index / 2) as f32;
            *slot = (base + right * (side * 1.55) - forward * (0.4 + row * 1.5)).to_array();
        }
        out
    }

    /// One fixed step: pure-pursuit drive, then park and deploy.
    pub fn tick(
        &mut self,
        dt: f32,
        player_pos: [f32; 3],
        obstacle: Option<f32>,
    ) -> Vec<PoliceEvent> {
        let mut events = Vec::new();
        if dt <= 0.0 || !self.is_live() {
            return events;
        }
        self.siren += dt;
        let player = Vec3::from(player_pos);
        match self.phase {
            PolicePhase::Rolling => {
                let pos = Vec3::from(self.pos);
                let distance = player.distance(pos);
                if distance <= GTA_POLICE_STOP_DISTANCE {
                    self.speed = 0.0;
                    self.steer = 0.0;
                    self.phase = PolicePhase::Stopped;
                    self.park_secs = GTA_POLICE_DISMOUNT_SECS;
                    return events;
                }
                let path: Vec<Vec3> = self
                    .route
                    .points
                    .iter()
                    .map(|point| Vec3::from(*point))
                    .collect();
                if path.len() < 2 || self.cursor >= path.len() {
                    self.speed = 0.0;
                    self.phase = PolicePhase::Stopped;
                    self.park_secs = GTA_POLICE_DISMOUNT_SECS;
                    return events;
                }
                while self.cursor < path.len() && pos.distance(path[self.cursor]) <= 2.0 {
                    self.cursor += 1;
                }
                if self.cursor >= path.len() {
                    self.speed = 0.0;
                    self.phase = PolicePhase::Stopped;
                    self.park_secs = GTA_POLICE_DISMOUNT_SECS;
                    return events;
                }
                let controller = PurePursuit {
                    min_turn_radius: GTA_POLICE_TURN_RADIUS,
                    ..PurePursuit::default()
                };
                let limit = self.route.speed_limit.min(GTA_POLICE_CRUISE_SPEED);
                let command = controller.steer(
                    pos,
                    self.yaw,
                    &path,
                    self.cursor,
                    limit,
                    obstacle,
                    self.speed,
                    dt,
                );
                self.yaw = wrap_angle(self.yaw + command.yaw_rate * dt);
                self.speed = command.speed;
                let forward = Vec3::new(self.yaw.sin(), 0.0, self.yaw.cos());
                let moved = pos + forward * self.speed * dt;
                self.pos = [moved.x, path[self.cursor].y, moved.z];
                // Render pose: front wheels steer into the corner and the tyres
                // roll at the travelled distance / radius.
                let radius = if self.kind == PoliceVehicleKind::Bearcat {
                    0.53
                } else {
                    0.34
                };
                self.wheel_spin =
                    (self.wheel_spin + self.speed * dt / radius).rem_euclid(std::f32::consts::TAU);
                // Front wheels point at the lookahead target, clamped to the
                // physical steering lock.
                self.steer = wrap_angle(command.target_yaw - self.yaw).clamp(-0.55, 0.55);
            }
            PolicePhase::Stopped => {
                self.park_secs = (self.park_secs - dt).max(0.0);
                if self.park_secs <= 0.0 {
                    self.phase = PolicePhase::Dismounted;
                    if self.officers > 0 {
                        events.push(PoliceEvent::Dismount {
                            count: self.officers,
                            positions: self.dismount_positions(),
                        });
                    } else {
                        events.push(PoliceEvent::Arrived);
                    }
                }
            }
            PolicePhase::Dismounted | PolicePhase::Retired => {}
        }
        events
    }
}

fn wrap_angle(angle: f32) -> f32 {
    (angle + std::f32::consts::PI).rem_euclid(std::f32::consts::TAU) - std::f32::consts::PI
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Player standing on the South Cross Avenue carriageway, far enough from
    /// every response entry that the unit has to actually drive in.
    fn player() -> [f32; 3] {
        [0.0, 0.1, -14.0]
    }

    #[test]
    fn heat_tiers_map_to_the_right_vehicle_and_crew() {
        assert_eq!(PoliceVehicleKind::from_tier(HeatTier::Clear), None);
        assert_eq!(
            PoliceVehicleKind::from_tier(HeatTier::PatrolInvestigate),
            Some(PoliceVehicleKind::PatrolCar)
        );
        assert_eq!(
            PoliceVehicleKind::from_tier(HeatTier::CyberSwat),
            Some(PoliceVehicleKind::Caiman)
        );
        assert_eq!(
            PoliceVehicleKind::from_tier(HeatTier::ExoResponse),
            Some(PoliceVehicleKind::Caiman)
        );
        assert_eq!(PoliceVehicleKind::PatrolCar.officers(), 2);
        assert_eq!(PoliceVehicleKind::Caiman.officers(), 4);
        assert_eq!(PoliceVehicleKind::Bearcat.officers(), 4);
        assert_eq!(PoliceVehicleKind::PatrolCar.officer_asset(), "police");
        assert_eq!(PoliceVehicleKind::Caiman.officer_asset(), "police_tactical");
        assert_eq!(
            PoliceVehicleKind::Bearcat.officer_asset(),
            "police_tactical"
        );
        assert_eq!(PoliceVehicleKind::PatrolCar.asset(), "police_car");
        assert_eq!(PoliceVehicleKind::Caiman.asset(), "caiman");
        assert_eq!(PoliceVehicleKind::Bearcat.asset(), "bearcat");
    }

    #[test]
    fn the_caiman_is_the_three_star_vehicle_and_the_bearcat_its_fallback() {
        assert_eq!(
            PoliceVehicleKind::Caiman.fallback(),
            Some(PoliceVehicleKind::Bearcat)
        );
        assert_eq!(PoliceVehicleKind::Bearcat.fallback(), None);
        assert_eq!(PoliceVehicleKind::PatrolCar.fallback(), None);
        // The cover box matches the authored 6.651 x 2.402 x 2.510 m proxy.
        let half = PoliceVehicleKind::Caiman.fallback_half();
        assert!((half[0] * 2.0 - 2.402).abs() < 1e-3, "width {half:?}");
        assert!((half[1] * 2.0 - 2.510).abs() < 1e-3, "height {half:?}");
        assert!((half[2] * 2.0 - 6.651).abs() < 1e-3, "length {half:?}");
    }

    #[test]
    fn a_patrol_car_routes_from_a_response_entry() {
        let car = PoliceVehicle::spawn(PoliceVehicleKind::PatrolCar, player()).expect("dispatch");
        assert_eq!(car.phase, PolicePhase::Rolling);
        assert!(car.route.length > 5.0, "route length {}", car.route.length);
        assert!(car.route.points.len() > 2);
        // The spawn point is one of the authored response entries.
        let start = Vec3::from(car.pos);
        let nearest = POLICE_RESPONSE_ENTRIES
            .iter()
            .map(|(pos, _)| Vec3::from(*pos).distance(start))
            .fold(f32::MAX, f32::min);
        assert!(nearest < 1.0, "spawned {start:?} not on a response entry");
        assert!(!car.entry.is_empty());
    }

    #[test]
    fn the_caiman_answers_three_stars() {
        let caiman = PoliceVehicle::spawn(PoliceVehicleKind::Caiman, player()).expect("dispatch");
        assert_eq!(caiman.officers, GTA_TACTICAL_OFFICERS);
        assert_eq!(caiman.kind.asset(), "caiman");
        // The 6x6 is far too wide for the tramway, so it still plans a lane
        // route rather than cutting across the map.
        assert!(caiman.route.length >= 5.0);
    }

    #[test]
    fn pure_pursuit_drives_then_parks_and_deploys_the_crew() {
        let mut car =
            PoliceVehicle::spawn(PoliceVehicleKind::PatrolCar, player()).expect("dispatch");
        let start = Vec3::from(car.pos);
        // Drive with the player standing still; the unit closes in and parks.
        let mut dismount = None;
        for step in 0..4_000 {
            let events = car.tick(1.0 / 128.0, player(), None);
            if let Some(PoliceEvent::Dismount { count, positions }) = events.first() {
                dismount = Some((*count, *positions));
                break;
            }
            assert!(
                step < 3_999,
                "unit never reached the player: pos {:?} phase {:?}",
                car.pos,
                car.phase
            );
        }
        let (count, positions) = dismount.expect("crew dismounts");
        assert_eq!(count, GTA_PATROL_OFFICERS);
        assert_eq!(car.phase, PolicePhase::Dismounted);
        // Both flanks are used and the crew lands beside the hull, not on it.
        let base = Vec3::from(car.pos);
        let forward = Vec3::new(car.yaw.sin(), 0.0, car.yaw.cos());
        let right = Vec3::new(forward.z, 0.0, -forward.x);
        for slot in positions.iter().take(count as usize) {
            let offset = Vec3::from(*slot) - base;
            assert!(
                offset.dot(right).abs() > 1.0,
                "officer {slot:?} is not on a flank"
            );
            assert!(
                offset.length() < 4.0,
                "officer {slot:?} is too far from the car"
            );
        }
        assert!(
            Vec3::from(car.pos).distance(start) > 1.0,
            "the unit actually drove"
        );
        // Parked hull: no further motion, and the unit stays live as cover.
        let parked = car.pos;
        car.tick(0.5, [player()[0] + 30.0, 0.1, player()[2]], None);
        assert_eq!(car.pos, parked);
        assert!(car.is_live());
    }

    #[test]
    fn wheels_roll_and_steer_while_rolling() {
        // Deep in the Central grid: the route has to turn off South Cross.
        let mut car = PoliceVehicle::spawn(PoliceVehicleKind::PatrolCar, [0.0, 0.1, -30.0])
            .expect("dispatch");
        let mut spun = false;
        let mut steered = false;
        for _ in 0..2_000 {
            car.tick(1.0 / 128.0, [0.0, 0.1, -30.0], None);
            if car.phase != PolicePhase::Rolling {
                break;
            }
            spun |= car.wheel_spin > 0.2;
            steered |= car.steer.abs() > 0.01;
        }
        assert!(spun, "wheel spin angle advances with distance");
        assert!(steered, "front axle steers into the route");
        assert!(car.steer.abs() <= 0.55);
    }

    #[test]
    fn the_light_bar_alternates_red_and_blue() {
        let mut car =
            PoliceVehicle::spawn(PoliceVehicleKind::PatrolCar, player()).expect("dispatch");
        let mut saw_red = false;
        let mut saw_blue = false;
        for _ in 0..64 {
            car.tick(1.0 / 32.0, player(), None);
            let beacon = car.beacon();
            saw_red |= beacon[0] > 0.9 && beacon[1] < 0.1;
            saw_blue |= beacon[1] > 0.9 && beacon[0] < 0.1;
        }
        assert!(saw_red && saw_blue, "beacon cycles both channels");
        let mut retired = car.clone();
        retired.retire();
        assert_eq!(retired.beacon(), [0.0, 0.0]);
        assert!(!retired.is_live());
    }

    #[test]
    fn no_lane_route_leaves_the_infantry_fallback() {
        // A dispatch whose start and goal snap to the same lane node has no
        // legal drive, so `spawn` returns `None` and the host keeps the
        // existing infantry response.
        let (entry, _) = POLICE_RESPONSE_ENTRIES[0];
        assert!(
            PoliceVehicle::spawn(PoliceVehicleKind::PatrolCar, entry).is_none(),
            "a zero-length drive must not force a path"
        );
    }
}
