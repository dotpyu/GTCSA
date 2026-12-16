//! Vehicle-vs-street-prop smashing and solid-impact damage (Workstream E, step E3).
//!
//! Street furniture is authored as [`BreakableStreetProp`] with a momentum
//! threshold in newton-seconds. A 1,500 kg taxi at 8 m/s carries 12,000 N·s, so
//! bins and food carts explode out of the way while steel bollards and lamp
//! posts need a faster hit. Smashing a prop removes almost no speed: the
//! `delta_v` is capped at `0.35 × threshold / mass`, which is the "plow through,
//! don't stop dead" feel GTA needs.
//!
//! This module is pure data + math so the rules are unit-testable without a GPU
//! or a physics world.

use engine_audio::SoundId;
use glam::Vec3;

/// Below this speed the vehicle does not sweep props at all.
pub const PROP_SWEEP_SPEED_MIN: f32 = 3.0;
/// How far ahead of the hull the prop sweep starts, in metres.
pub const PROP_SWEEP_AHEAD: f32 = 0.25;
/// Buildings / barriers / other cars only hurt above this relative speed.
pub const SOLID_IMPACT_SPEED: f32 = 7.5;
/// Hull damage per m/s above [`SOLID_IMPACT_SPEED`].
pub const SOLID_DAMAGE_PER_MPS: f32 = 4.2;
/// Share of the break threshold removed from vehicle speed when smashing.
pub const PROP_DELTA_V_FACTOR: f32 = 0.35;
/// Most props one sweep may consume (debris budget).
pub const PROP_SWEEP_LIMIT: usize = 3;

/// Roadside furniture a car can flatten.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StreetPropKind {
    Bollard,
    Streetlamp,
    TrafficLightPole,
    TrashBin,
    FoodCart,
    UmbrellaTable,
    FenceRailing,
    BusStopGlass,
    CardboardStack,
}

impl StreetPropKind {
    /// `(min, max)` debris shards spawned on a smash.
    pub const fn shard_range(self) -> (u8, u8) {
        match self {
            Self::Bollard | Self::Streetlamp | Self::TrafficLightPole => (5, 8),
            Self::BusStopGlass => (6, 8),
            Self::TrashBin | Self::FoodCart | Self::UmbrellaTable => (4, 7),
            Self::FenceRailing | Self::CardboardStack => (4, 8),
        }
    }

    /// Momentum (N·s) needed to break the prop. A 1,500 kg taxi at 8 m/s carries
    /// 12,000 N·s, so bins/food carts give way easily while steel bollards and
    /// lamp posts need a proper hit.
    pub const fn threshold_ns(self) -> f32 {
        match self {
            Self::TrashBin | Self::FoodCart | Self::UmbrellaTable => 1_800.0,
            Self::CardboardStack => 600.0,
            Self::FenceRailing => 2_400.0,
            Self::BusStopGlass => 2_000.0,
            Self::Bollard | Self::Streetlamp | Self::TrafficLightPole => 5_500.0,
        }
    }

    /// Prop mass used for the debris impulse.
    pub const fn mass_kg(self) -> f32 {
        match self {
            Self::TrashBin => 18.0,
            Self::FoodCart => 65.0,
            Self::UmbrellaTable => 40.0,
            Self::CardboardStack => 9.0,
            Self::FenceRailing => 55.0,
            Self::BusStopGlass => 80.0,
            Self::Bollard => 35.0,
            Self::Streetlamp => 120.0,
            Self::TrafficLightPole => 150.0,
        }
    }

    pub const fn sound(self) -> PropImpactSound {
        match self {
            Self::BusStopGlass => PropImpactSound::GlassShatter,
            Self::CardboardStack | Self::FenceRailing => PropImpactSound::WoodCrack,
            _ => PropImpactSound::MetalCrunch,
        }
    }

    /// A lamp or traffic pole throws live wires / sparks when it lets go.
    pub const fn sparks(self) -> bool {
        matches!(self, Self::Streetlamp | Self::TrafficLightPole)
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Bollard => "bollard",
            Self::Streetlamp => "streetlamp",
            Self::TrafficLightPole => "traffic light",
            Self::TrashBin => "trash bin",
            Self::FoodCart => "food cart",
            Self::UmbrellaTable => "umbrella table",
            Self::FenceRailing => "fence railing",
            Self::BusStopGlass => "bus stop glass",
            Self::CardboardStack => "cardboard stack",
        }
    }
}

/// 3D audio cue the host plays for a smash.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PropImpactSound {
    MetalCrunch,
    GlassShatter,
    WoodCrack,
}

impl PropImpactSound {
    /// The sample the host should play. MetalCrunch deliberately avoids
    /// `CasingBounce`: that is a 3.4/5.2 kHz metallic ping which reads as
    /// ringing on an ordinary smash, so a dry surface transient is used
    /// instead. W0 applies this at the `VehicleEvent::PropSmashed` call site in
    /// `main.rs`, replacing its local match.
    #[allow(dead_code)]
    pub const fn sound_id(self) -> SoundId {
        match self {
            Self::MetalCrunch => SoundId::SurfaceImpact,
            Self::GlassShatter => SoundId::GlassBreak,
            Self::WoodCrack => SoundId::WoodBreak,
        }
    }
}

/// One breakable prop placed in the street.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BreakableStreetProp {
    pub id: u32,
    pub kind: StreetPropKind,
    pub pos: Vec3,
    /// Half extents used by the sweep and the debris spawn.
    pub half: Vec3,
    pub intact: bool,
}

impl BreakableStreetProp {
    pub fn new(id: u32, kind: StreetPropKind, pos: Vec3, half: Vec3) -> Self {
        Self {
            id,
            kind,
            pos,
            half,
            intact: true,
        }
    }
}

/// Prop / vehicle pose needed by the sweep (no physics dependency).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct VehicleMotion {
    /// Chassis centre (authored collision centre).
    pub pos: Vec3,
    pub yaw: f32,
    pub half: Vec3,
    pub velocity: Vec3,
}

impl VehicleMotion {
    pub fn speed(&self) -> f32 {
        Vec3::new(self.velocity.x, 0.0, self.velocity.z).length()
    }

    pub fn forward(&self) -> Vec3 {
        Vec3::new(-self.yaw.sin(), 0.0, -self.yaw.cos())
    }

    pub fn right(&self) -> Vec3 {
        Vec3::new(self.yaw.cos(), 0.0, -self.yaw.sin())
    }
}

/// A prop that broke this tick.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SmashEvent {
    pub prop_id: u32,
    pub kind: StreetPropKind,
    pub position: Vec3,
    /// Debris impulse direction × prop mass.
    pub impulse: Vec3,
    pub shards: u8,
    pub sound: PropImpactSound,
    pub sparks: bool,
}

/// Solid geometry impact (building, barrier, other vehicle).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SolidImpact {
    pub point: Vec3,
    pub normal: Vec3,
    pub relative_speed: f32,
    pub damage: f32,
}

/// One sweep result consumed by the vehicle owner.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PropSweepResult {
    pub smashed: Vec<SmashEvent>,
    /// Speed removed by smashing (already capped).
    pub delta_v: Vec3,
    /// A prop too strong for the current momentum, or None.
    pub solid: Option<SolidImpact>,
}

/// Sweeps the hull `0.25 m` ahead of a moving vehicle and smashes props whose
/// momentum threshold is met. Props must be `intact` to be considered; smashed
/// props are marked so a later tick cannot double-count them.
pub fn sweep_props(
    motion: &VehicleMotion,
    mass_kg: f32,
    props: &mut [BreakableStreetProp],
) -> PropSweepResult {
    let speed = motion.speed();
    let mut result = PropSweepResult::default();
    if speed < PROP_SWEEP_SPEED_MIN || mass_kg <= 0.0 {
        return result;
    }
    let forward = motion.forward();
    let right = motion.right();
    let momentum = mass_kg * speed;

    for prop in props.iter_mut() {
        if !prop.intact || result.smashed.len() >= PROP_SWEEP_LIMIT {
            continue;
        }
        let local = prop.pos - motion.pos;
        let along = local.dot(forward);
        let lateral = local.dot(right);
        let vertical = local.y;
        let ahead_limit = motion.half.z + prop.half.z + PROP_SWEEP_AHEAD;
        let inside = along > -motion.half.z - prop.half.z
            && along < ahead_limit
            && lateral.abs() < motion.half.x + prop.half.x
            && vertical.abs() < motion.half.y + prop.half.y + 0.25;
        if !inside {
            continue;
        }
        let threshold = prop.kind.threshold_ns();
        if momentum >= threshold {
            prop.intact = false;
            let (min_shards, max_shards) = prop.kind.shard_range();
            let extra = ((momentum / threshold) - 1.0).clamp(0.0, 1.0);
            let shards =
                (min_shards as f32 + (max_shards - min_shards) as f32 * extra).round() as u8;
            let impulse = (motion.velocity * 1.15 + Vec3::Y * 3.0) * prop.kind.mass_kg();
            result.smashed.push(SmashEvent {
                prop_id: prop.id,
                kind: prop.kind,
                position: prop.pos,
                impulse,
                shards: shards.clamp(min_shards, max_shards),
                sound: prop.kind.sound(),
                sparks: prop.kind.sparks(),
            });
            let dv = -(threshold / mass_kg) * PROP_DELTA_V_FACTOR;
            result.delta_v += motion.velocity.normalize_or_zero() * dv;
        } else if result.solid.is_none() {
            // Too tough to break: the hull takes the hit at this speed, and the
            // host keeps the prop intact as a barrier.
            let relative = speed;
            result.solid = Some(SolidImpact {
                point: prop.pos,
                normal: -forward,
                relative_speed: relative,
                damage: hull_damage(relative),
            });
        }
    }
    // A 2-ton car should not be launched backwards by a bin.
    let cap = speed * 0.25;
    if result.delta_v.length() > cap && cap > 0.0 {
        result.delta_v = result.delta_v.normalize() * cap;
    }
    result
}

/// Hull damage for a solid impact; zero below [`SOLID_IMPACT_SPEED`].
pub fn hull_damage(relative_speed: f32) -> f32 {
    if !relative_speed.is_finite() || relative_speed <= SOLID_IMPACT_SPEED {
        0.0
    } else {
        (relative_speed - SOLID_IMPACT_SPEED) * SOLID_DAMAGE_PER_MPS
    }
}

/// Damaging hit against a bot / NPC.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct NpcImpact {
    /// Health removed from the NPC (fatal above ~120).
    pub damage: f32,
    /// Ragdoll impulse applied to the body.
    pub ragdoll_impulse: Vec3,
    /// Wanted heat added for a witnessed hit.
    pub wanted_heat: u32,
    /// Set when the impact is fast enough to dismember.
    pub dismember: bool,
}

/// Resolves a vehicle hitting a pedestrian / bot at `relative_speed`.
pub fn npc_impact(
    relative_speed: f32,
    vehicle_mass_kg: f32,
    npc_mass_kg: f32,
    direction: Vec3,
) -> Option<NpcImpact> {
    if relative_speed <= 1.4 || vehicle_mass_kg <= 0.0 || npc_mass_kg <= 0.0 {
        return None;
    }
    let momentum = vehicle_mass_kg * relative_speed;
    let damage = (relative_speed * 14.0 + momentum / npc_mass_kg * 0.02).min(400.0);
    Some(NpcImpact {
        damage,
        ragdoll_impulse: direction.normalize_or_zero() * momentum * 0.12 + Vec3::Y * 120.0,
        wanted_heat: if relative_speed > SOLID_IMPACT_SPEED {
            1
        } else {
            0
        },
        dismember: relative_speed > 18.0,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn motion(speed: f32) -> VehicleMotion {
        VehicleMotion {
            pos: Vec3::new(0.0, 0.8, 0.0),
            yaw: 0.0,
            half: Vec3::new(0.9, 0.7, 2.2),
            velocity: Vec3::new(0.0, 0.0, -speed),
        }
    }

    fn prop(kind: StreetPropKind, z: f32) -> BreakableStreetProp {
        BreakableStreetProp::new(1, kind, Vec3::new(0.0, 0.5, z), Vec3::splat(0.3))
    }

    #[test]
    fn a_1500_kg_taxi_at_8_mps_flattens_a_trash_bin() {
        let mut props = [prop(StreetPropKind::TrashBin, -2.5)];
        let result = sweep_props(&motion(8.0), 1_500.0, &mut props);
        assert_eq!(result.smashed.len(), 1);
        assert!(!props[0].intact);
        assert!(result.solid.is_none());
        let event = result.smashed[0];
        assert!((4..=7).contains(&event.shards));
        assert_eq!(event.sound, PropImpactSound::MetalCrunch);
        assert!(result.delta_v.length() <= (5_500.0 / 1_500.0) * 0.35 + 1e-3);
        assert!(result.delta_v.dot(Vec3::new(0.0, 0.0, -1.0)) < 0.0);
    }

    #[test]
    fn a_slow_car_cannot_break_a_steel_bollard() {
        let mut props = [prop(StreetPropKind::Bollard, -2.4)];
        let result = sweep_props(&motion(3.3), 1_500.0, &mut props);
        assert!(result.smashed.is_empty());
        assert!(props[0].intact);
        let solid = result.solid.expect("bollard is a solid impact");
        assert_eq!(solid.damage, 0.0, "slow taps must not damage the hull");
    }

    #[test]
    fn streetlamps_smash_with_sparks_at_speed() {
        let mut props = [prop(StreetPropKind::Streetlamp, -2.5)];
        let result = sweep_props(&motion(15.0), 1_500.0, &mut props);
        let event = result.smashed.first().expect("lamp smashed");
        assert!(event.sparks);
        assert!((5..=8).contains(&event.shards));
        assert!(event.impulse.y > 0.0);
    }

    #[test]
    fn props_behind_the_car_are_not_hit() {
        let mut props = [BreakableStreetProp::new(
            1,
            StreetPropKind::TrashBin,
            Vec3::new(0.0, 0.5, 3.0),
            Vec3::splat(0.3),
        )];
        let result = sweep_props(&motion(12.0), 1_500.0, &mut props);
        assert!(result.smashed.is_empty());
        assert!(result.solid.is_none());
    }

    #[test]
    fn smashing_is_capped_per_tick() {
        let mut props: Vec<_> = (0..6)
            .map(|i| {
                BreakableStreetProp::new(
                    i,
                    StreetPropKind::CardboardStack,
                    Vec3::new(0.0, 0.5, -2.0 - i as f32 * 0.1),
                    Vec3::splat(0.3),
                )
            })
            .collect();
        let result = sweep_props(&motion(10.0), 1_500.0, &mut props);
        assert_eq!(result.smashed.len(), PROP_SWEEP_LIMIT);
        assert_eq!(props.iter().filter(|p| !p.intact).count(), PROP_SWEEP_LIMIT);
    }

    #[test]
    fn solid_impact_damage_starts_above_7_5_mps() {
        assert_eq!(hull_damage(7.5), 0.0);
        assert_eq!(hull_damage(4.0), 0.0);
        let damage = hull_damage(20.0);
        assert!((damage - (20.0 - 7.5) * SOLID_DAMAGE_PER_MPS).abs() < 1e-3);
    }

    #[test]
    fn vehicle_metal_crunch_is_not_a_ringing_cue() {
        let metal = PropImpactSound::MetalCrunch.sound_id();
        assert_eq!(metal, SoundId::SurfaceImpact);
        assert_ne!(
            metal,
            SoundId::CasingBounce,
            "casing ping must not be reused"
        );
        assert_ne!(metal, SoundId::BulletWhiz);
        assert_ne!(metal, SoundId::Tinnitus);
        assert!(!metal.is_ringing_cue());
        assert_eq!(
            PropImpactSound::GlassShatter.sound_id(),
            SoundId::GlassBreak
        );
        assert_eq!(PropImpactSound::WoodCrack.sound_id(), SoundId::WoodBreak);
    }

    #[test]
    fn smashing_a_bin_still_reports_a_metal_crunch_event() {
        let mut props = [prop(StreetPropKind::TrashBin, -2.5)];
        let result = sweep_props(&motion(8.0), 1_500.0, &mut props);
        let event = result.smashed.first().expect("bin smashed");
        assert_eq!(event.sound, PropImpactSound::MetalCrunch);
        assert!(!event.sound.sound_id().is_ringing_cue());
    }

    #[test]
    fn npc_impacts_scale_with_speed_and_add_heat() {
        assert!(npc_impact(1.0, 1_500.0, 80.0, Vec3::NEG_Z).is_none());
        let hit = npc_impact(9.0, 1_500.0, 80.0, Vec3::NEG_Z).expect("hit");
        assert!(hit.damage > 100.0);
        assert_eq!(hit.wanted_heat, 1);
        assert!(!hit.dismember);
        let fast = npc_impact(20.0, 1_500.0, 80.0, Vec3::NEG_Z).expect("hit");
        assert!(fast.dismember);
        assert!(fast.ragdoll_impulse.y > 0.0);
    }
}
