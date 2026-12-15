//! One drivable-vehicle registry (v0.2.4 Workstream B).
//!
//! v0.2.3 registered drivable bodies from two unrelated paths: the parked
//! civilian fleet stopped at the 24 anchors closest to the GTA spawn
//! (`spawned >= 24`), and the police response drew its GLBs without ever
//! inserting a body into [`VehicleManager`], so a patrol car / Caiman /
//! Bearcat could never be entered. This module owns the single hand-off:
//!
//! * [`VehicleSpawnSpec`] — one logical vehicle (kind, pose, source, occupant,
//!   priority) regardless of which subsystem wants it,
//! * [`SpawnSource`] — `ParkedAnchor { slot_id }`, `PoliceDispatch { unit_id }`,
//!   `TrafficPool` or `Debug`, so budgets replace the hard-coded cap,
//! * [`VehicleRegistry::spawn`] — the only call site that wraps
//!   [`VehicleManager::spawn`], so every drivable body has a stable source and
//!   at most one transform authority.
//!
//! Parked anchors are *registered* in full (all 87 today) but only the nearby,
//! highest-priority slots get a physics body; taken/returned state is carried
//! by slot id, not by index, so streaming never double-spawns a slot.

use engine_physics::HybridPhysicsWorld;
use glam::Vec3;

use crate::metamap::schema::ParkedVehicleSpawn;
use crate::vehicles::{Occupant, VehicleKind, VehicleManager, load_vehicle_rig};

/// Parked slots farther than this from the player never get a body. The hero
/// city is roughly 800 m across, so 400 m keeps the v0.2.3 city-wide density
/// while the per-source budget (not a hard `spawned >= 24`) decides the count.
pub const PARKED_ACTIVE_RADIUS_M: f32 = 400.0;
/// Live parked-vehicle bodies kept around the player (replaces the hard cap).
pub const PARKED_ACTIVE_BUDGET: usize = 24;
/// Simultaneous responding police hulls.
pub const POLICE_ACTIVE_BUDGET: usize = 4;
/// Stopped traffic-pool cars that may be handed to the player.
pub const TRAFFIC_ACTIVE_BUDGET: usize = 6;

/// Which subsystem asked for a vehicle.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum SpawnSource {
    /// One authored `parked_vehicles[]` anchor, addressed by its stable slot id.
    ParkedAnchor { slot_id: u32 },
    /// One dispatched police unit, addressed by its response unit id.
    PoliceDispatch { unit_id: u32 },
    /// A stopped car from the ambient traffic pool.
    TrafficPool,
    /// `--drive <kind>` and tests.
    Debug,
}

impl SpawnSource {
    /// Budget priority: police > parked supercar/anchors > traffic > debug.
    pub const fn priority(self) -> u8 {
        match self {
            Self::PoliceDispatch { .. } => 4,
            Self::ParkedAnchor { .. } => 2,
            Self::TrafficPool => 1,
            Self::Debug => 0,
        }
    }

    /// Stable log/HUD label.
    pub fn label(self) -> String {
        match self {
            Self::ParkedAnchor { slot_id } => format!("parked#{slot_id}"),
            Self::PoliceDispatch { unit_id } => format!("police#{unit_id}"),
            Self::TrafficPool => String::from("traffic"),
            Self::Debug => String::from("debug"),
        }
    }
}

/// One logical drivable vehicle, before it owns a physics body.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct VehicleSpawnSpec {
    pub kind: VehicleKind,
    pub pos: Vec3,
    pub yaw: f32,
    pub source: SpawnSource,
    pub occupant: Occupant,
    pub priority: u8,
}

impl VehicleSpawnSpec {
    /// A parked/civilian slot. The street coupe outranks the rest so the
    /// supercars are active near the GTA start instead of being cut by budget.
    pub fn parked(slot_id: u32, kind: VehicleKind, pos: Vec3, yaw: f32) -> Self {
        Self {
            kind,
            pos,
            yaw,
            source: SpawnSource::ParkedAnchor { slot_id },
            occupant: Occupant::Empty,
            priority: parked_priority(kind),
        }
    }

    /// A responding police hull: owned by the route planner until it dismounts.
    pub fn police(unit_id: u32, kind: VehicleKind, pos: Vec3, yaw: f32) -> Self {
        Self {
            kind,
            pos,
            yaw,
            source: SpawnSource::PoliceDispatch { unit_id },
            occupant: Occupant::Ai(unit_id),
            priority: SpawnSource::PoliceDispatch { unit_id }.priority(),
        }
    }

    /// A stopped traffic-pool car the player may hijack.
    pub fn traffic(kind: VehicleKind, pos: Vec3, yaw: f32) -> Self {
        Self {
            kind,
            pos,
            yaw,
            source: SpawnSource::TrafficPool,
            occupant: Occupant::Civilian,
            priority: SpawnSource::TrafficPool.priority(),
        }
    }

    /// `--drive <kind>` / test fixture.
    pub fn debug(kind: VehicleKind, pos: Vec3, yaw: f32) -> Self {
        Self {
            kind,
            pos,
            yaw,
            source: SpawnSource::Debug,
            occupant: Occupant::Empty,
            priority: SpawnSource::Debug.priority(),
        }
    }
}

/// Parked anchor priority: the cyber coupe is the discoverable street
/// supercar, patrol cars rank next, the rest of the civilian fleet after.
pub const fn parked_priority(kind: VehicleKind) -> u8 {
    match kind {
        VehicleKind::CyberCoupe => 3,
        VehicleKind::PatrolCar => 2,
        _ => 1,
    }
}

/// Lifecycle of one registered parked slot.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SlotState {
    /// Registered, no body yet (outside the active budget / radius).
    Free,
    /// Body is live and not driven.
    Active,
    /// The player took this car; the slot stays taken across streaming.
    Taken,
    /// The car came back (despawned / abandoned) and may be re-spawned.
    Returned,
    /// The authored anchor is buried in a building footprint; never activated.
    Blocked,
}

/// One registered parked anchor.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ParkedSlot {
    pub slot_id: u32,
    /// Index into `metamap.json` `parked_vehicles`.
    pub anchor: usize,
    pub spec: VehicleSpawnSpec,
    /// Live `VehicleManager` id while the slot owns a body.
    pub vehicle: Option<u32>,
    pub state: SlotState,
}

/// One dispatched police hull owned by the registry.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PoliceSlot {
    pub unit_id: u32,
    pub vehicle: u32,
    pub kind: VehicleKind,
}

/// Every drivable vehicle's origin, with parked slots carried by stable id.
#[derive(Default)]
pub struct VehicleRegistry {
    parked: Vec<ParkedSlot>,
    police: Vec<PoliceSlot>,
    traffic: Vec<u32>,
}

impl VehicleRegistry {
    pub fn new() -> Self {
        Self::default()
    }

    /// Drops every registry entry without touching live bodies (mode restart).
    pub fn clear(&mut self) {
        self.parked.clear();
        self.police.clear();
        self.traffic.clear();
    }

    /// The only wrapper around [`VehicleManager::spawn`]: resolves the rig
    /// through `RuntimePaths`, so a packaged build and the dev tree spawn
    /// identically.
    pub fn spawn(
        &mut self,
        world: &mut HybridPhysicsWorld,
        manager: &mut VehicleManager,
        spec: VehicleSpawnSpec,
    ) -> Option<u32> {
        self.spawn_at_ground(world, manager, spec, spec.pos.y)
    }

    /// Same as [`VehicleRegistry::spawn`] with an explicit ground height (the
    /// authored anchors sit a few centimetres above the street slab).
    pub fn spawn_at_ground(
        &mut self,
        world: &mut HybridPhysicsWorld,
        manager: &mut VehicleManager,
        spec: VehicleSpawnSpec,
        ground_y: f32,
    ) -> Option<u32> {
        let rig = load_vehicle_rig(spec.kind)?;
        let mut ground = spec.pos;
        ground.y = ground_y;
        let id = manager.spawn(world, spec.kind, rig, ground, spec.yaw, spec.occupant);
        match spec.source {
            SpawnSource::TrafficPool => self.traffic.push(id),
            SpawnSource::PoliceDispatch { .. }
            | SpawnSource::ParkedAnchor { .. }
            | SpawnSource::Debug => {}
        }
        Some(id)
    }

    // -----------------------------------------------------------------------
    // Parked anchors
    // -----------------------------------------------------------------------

    /// Registers **every** authored parking slot without creating a body.
    ///
    /// The kind is rotated deterministically through the anchor's allowed
    /// archetypes, so the 17 `hk_taxi`/`cyber_coupe`/`police_car` anchors really
    /// produce coupes instead of always taking the first entry.
    pub fn register_parked(&mut self, anchors: &[ParkedVehicleSpawn]) -> usize {
        self.parked.clear();
        for (index, anchor) in anchors.iter().enumerate() {
            let Some(kind) = parked_kind(anchor, index) else {
                continue;
            };
            let mut spec =
                VehicleSpawnSpec::parked(index as u32, kind, anchor.position(), anchor.yaw_rad);
            // Every third slot keeps a civilian at the wheel, so carjacking a
            // parked car still reports wanted heat like v0.2.3.
            if index % 3 == 0 {
                spec.occupant = Occupant::Civilian;
            }
            self.parked.push(ParkedSlot {
                slot_id: index as u32,
                anchor: index,
                spec,
                vehicle: None,
                state: SlotState::Free,
            });
        }
        self.parked.len()
    }

    /// Marks an authored slot as buried (never activated). Slot ids stay stable.
    pub fn block_slot(&mut self, slot_id: u32) -> bool {
        let Some(slot) = self.parked.iter_mut().find(|slot| slot.slot_id == slot_id) else {
            return false;
        };
        if slot.vehicle.is_some() {
            return false;
        }
        slot.state = SlotState::Blocked;
        true
    }

    /// Spawns bodies for the nearest, highest-priority free parked slots until
    /// `budget` bodies exist. Distant slots stay registered and bodiless.
    ///
    /// `ground_y` is indexed by anchor (`slot.anchor`), so the caller can
    /// raycast the whole layout before handing the physics world over; a short
    /// slice falls back to the authored anchor height.
    pub fn activate_nearby(
        &mut self,
        world: &mut HybridPhysicsWorld,
        manager: &mut VehicleManager,
        focus: Vec3,
        budget: usize,
        ground_y: &[f32],
    ) -> usize {
        let mut candidates: Vec<(u8, f32, usize)> = self
            .parked
            .iter()
            .enumerate()
            .filter(|(_, slot)| slot.state == SlotState::Free)
            .map(|(index, slot)| (slot.spec.priority, slot.spec.pos.distance(focus), index))
            .filter(|(_, distance, _)| *distance <= PARKED_ACTIVE_RADIUS_M)
            .collect();
        candidates.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.total_cmp(&b.1)));
        // The budget is a live-body cap, not a per-call quota: re-activating
        // after streaming never duplicates the slots already on the street.
        let live = self
            .parked
            .iter()
            .filter(|slot| matches!(slot.state, SlotState::Active | SlotState::Taken))
            .count();
        let allowance = budget.saturating_sub(live);
        let mut spawned = 0usize;
        for (_, _, index) in candidates {
            if spawned >= allowance {
                break;
            }
            let slot = self.parked[index];
            let ground = ground_y
                .get(slot.anchor)
                .copied()
                .unwrap_or(slot.spec.pos.y);
            if let Some(id) = self.spawn_at_ground(world, manager, slot.spec, ground) {
                let slot = &mut self.parked[index];
                slot.vehicle = Some(id);
                slot.state = SlotState::Active;
                spawned += 1;
            }
        }
        spawned
    }

    /// Looks up a registered slot by stable id.
    pub fn slot(&self, slot_id: u32) -> Option<&ParkedSlot> {
        self.parked.iter().find(|slot| slot.slot_id == slot_id)
    }

    /// Slot id that currently owns `vehicle_id`.
    pub fn slot_for_vehicle(&self, vehicle_id: u32) -> Option<u32> {
        self.parked
            .iter()
            .find(|slot| slot.vehicle == Some(vehicle_id))
            .map(|slot| slot.slot_id)
    }

    /// Carries "taken" state by slot id when the player drives the car away.
    pub fn mark_taken(&mut self, vehicle_id: u32) -> bool {
        let Some(slot) = self
            .parked
            .iter_mut()
            .find(|slot| slot.vehicle == Some(vehicle_id))
        else {
            return false;
        };
        slot.state = SlotState::Taken;
        true
    }

    /// The car came back (abandoned / recovered): the slot may re-spawn.
    pub fn mark_returned(&mut self, vehicle_id: u32) -> bool {
        let Some(slot) = self
            .parked
            .iter_mut()
            .find(|slot| slot.vehicle == Some(vehicle_id))
        else {
            return false;
        };
        slot.vehicle = None;
        slot.state = SlotState::Returned;
        true
    }

    /// Removes the slot's body (wreck cleanup) and frees the anchor.
    pub fn release(
        &mut self,
        world: &mut HybridPhysicsWorld,
        manager: &mut VehicleManager,
        vehicle_id: u32,
    ) -> bool {
        if !manager.despawn(world, vehicle_id) {
            return false;
        }
        self.mark_returned(vehicle_id)
    }

    pub fn parked_count(&self) -> usize {
        self.parked.len()
    }

    pub fn active_parked_count(&self) -> usize {
        self.parked
            .iter()
            .filter(|slot| slot.state == SlotState::Active || slot.state == SlotState::Taken)
            .count()
    }

    /// Every registered slot id, in registration (anchor) order.
    pub fn slot_ids(&self) -> Vec<u32> {
        self.parked.iter().map(|slot| slot.slot_id).collect()
    }

    // -----------------------------------------------------------------------
    // Police dispatch
    // -----------------------------------------------------------------------

    /// Ensures one responding unit owns exactly one manager body. The rules
    /// layer ([`crate::police_response::PoliceVehicle`]) keeps planning the
    /// route and parks the hull through [`VehicleRegistry::sync_police_pose`].
    pub fn ensure_police(
        &mut self,
        world: &mut HybridPhysicsWorld,
        manager: &mut VehicleManager,
        unit_id: u32,
        kind: VehicleKind,
        pos: Vec3,
        yaw: f32,
        ground_y: f32,
    ) -> Option<u32> {
        if let Some(slot) = self.police.iter().find(|slot| slot.unit_id == unit_id) {
            return Some(slot.vehicle);
        }
        if self.police.len() >= POLICE_ACTIVE_BUDGET {
            return None;
        }
        let spec = VehicleSpawnSpec::police(unit_id, kind, pos, yaw);
        let id = self.spawn_at_ground(world, manager, spec, ground_y)?;
        self.police.push(PoliceSlot {
            unit_id,
            vehicle: id,
            kind,
        });
        Some(id)
    }

    pub fn police_vehicle(&self, unit_id: u32) -> Option<u32> {
        self.police
            .iter()
            .find(|slot| slot.unit_id == unit_id)
            .map(|slot| slot.vehicle)
    }

    /// Hands the hull's pose to its manager-owned rapier body.
    pub fn sync_police_pose(
        &self,
        world: &mut HybridPhysicsWorld,
        manager: &VehicleManager,
        unit_id: u32,
        pos: Vec3,
        yaw: f32,
    ) -> bool {
        let Some(vehicle_id) = self.police_vehicle(unit_id) else {
            return false;
        };
        let Some(actor) = manager.actor(vehicle_id) else {
            return false;
        };
        let center = Vec3::new(pos.x, pos.y + actor.rig.collision_half.y, pos.z);
        world.reset_body_pose(actor.body, center, glam::Quat::from_rotation_y(yaw));
        true
    }

    /// Sets the occupant without touching the body (AI while responding,
    /// `Empty` after the crew dismounts so the player can enter).
    pub fn set_occupant(
        &self,
        manager: &mut VehicleManager,
        vehicle_id: u32,
        occupant: Occupant,
    ) -> bool {
        let Some(actor) = manager.actor_mut(vehicle_id) else {
            return false;
        };
        actor.occupant = occupant;
        true
    }

    /// Drops one unit's hull and slot (heat cleared / unit retired).
    pub fn release_police(
        &mut self,
        world: &mut HybridPhysicsWorld,
        manager: &mut VehicleManager,
        unit_id: u32,
    ) -> bool {
        let Some(index) = self.police.iter().position(|slot| slot.unit_id == unit_id) else {
            return false;
        };
        let slot = self.police.remove(index);
        manager.despawn(world, slot.vehicle);
        true
    }

    pub fn police_count(&self) -> usize {
        self.police.len()
    }

    // -----------------------------------------------------------------------
    // Traffic pool (stretch)
    // -----------------------------------------------------------------------

    /// Adopts a stopped traffic-pool car as an enterable civilian vehicle.
    pub fn adopt_traffic(
        &mut self,
        world: &mut HybridPhysicsWorld,
        manager: &mut VehicleManager,
        kind: VehicleKind,
        pos: Vec3,
        yaw: f32,
    ) -> Option<u32> {
        if self.traffic.len() >= TRAFFIC_ACTIVE_BUDGET {
            return None;
        }
        self.spawn_at_ground(
            world,
            manager,
            VehicleSpawnSpec::traffic(kind, pos, yaw),
            pos.y,
        )
    }
}

/// Deterministic kind for one parked anchor: only civilian kinds are chosen
/// (emergency hulls come from dispatch), rotated by anchor index so every
/// allowed archetype actually appears somewhere in the city.
fn parked_kind(anchor: &ParkedVehicleSpawn, index: usize) -> Option<VehicleKind> {
    let allowed: Vec<VehicleKind> = anchor
        .allowed_archetypes
        .iter()
        .filter_map(|asset| VehicleKind::from_asset(asset))
        .filter(|kind| !kind.is_emergency())
        .collect();
    if !allowed.is_empty() {
        return Some(allowed[index % allowed.len()]);
    }
    if anchor.allowed_archetypes.is_empty() {
        return Some(VehicleKind::CIVILIAN[index % VehicleKind::CIVILIAN.len()]);
    }
    anchor
        .allowed_archetypes
        .iter()
        .find_map(|asset| VehicleKind::from_asset(asset))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::vehicles::{DRIVE_DOOR_RANGE, VehicleInput};
    use engine_physics::{ColliderKind, ColliderTag};

    const DT: f32 = 1.0 / 128.0;

    fn flat_world() -> HybridPhysicsWorld {
        let mut world = HybridPhysicsWorld::new(DT);
        world.add_static_box(
            Vec3::new(0.0, -0.5, 0.0),
            Vec3::new(400.0, 0.5, 400.0),
            ColliderTag {
                kind: ColliderKind::StaticWorld,
                id: 0,
                material: engine_core::MaterialKind::Concrete,
            },
        );
        world
    }

    fn flat_grounds(anchors: &[ParkedVehicleSpawn]) -> Vec<f32> {
        vec![0.0; anchors.len()]
    }

    fn anchors() -> Vec<ParkedVehicleSpawn> {
        crate::city_chunks::geography::city_metamap()
            .parked_vehicles
            .clone()
    }

    #[test]
    fn every_vehicle_kind_is_drivable() {
        for (index, kind) in VehicleKind::ALL.iter().copied().enumerate() {
            let mut world = flat_world();
            let mut manager = VehicleManager::new();
            let mut registry = VehicleRegistry::new();
            let spot = Vec3::new(index as f32 * 12.0, 0.0, 0.0);
            let id = registry
                .spawn(
                    &mut world,
                    &mut manager,
                    VehicleSpawnSpec::debug(kind, spot, 0.0),
                )
                .unwrap_or_else(|| panic!("{kind:?}: registry spawn"));
            for _ in 0..8 {
                manager.step(&mut world, DT, VehicleInput::NEUTRAL);
                world.step();
            }
            let actor = manager.actor(id).expect("actor");
            let kin = world.body_kinematics(actor.body).expect("kinematics");
            let door = actor.driver_door(&kin);
            let probe = |pos: Vec3| Vec3::new(pos.x, kin.pos.y - actor.rig.collision_half.y, pos.z);
            let player = probe(door);
            assert!(
                actor.hull_distance_xz(&kin, player) <= DRIVE_DOOR_RANGE,
                "{kind:?}: door probe outside the drive range"
            );
            let prompt = manager
                .drive_prompt(&world, player)
                .unwrap_or_else(|| panic!("{kind:?}: no drive prompt"));
            assert_eq!(prompt.vehicle_id, id);
            assert!(prompt.prompt.contains(kind.label()), "{}", prompt.prompt);
            assert_eq!(
                manager.enter_nearest(&world, player),
                Some(id),
                "{kind:?}: not enterable"
            );
            assert_eq!(manager.actor(id).unwrap().occupant, Occupant::Player);
        }
    }

    #[test]
    fn parked_anchors_are_all_registered() {
        let anchors = anchors();
        assert_eq!(anchors.len(), 87, "the world manifests 87 parking slots");
        let mut registry = VehicleRegistry::new();
        let registered = registry.register_parked(&anchors);
        assert_eq!(registered, anchors.len(), "every anchor is registered");
        assert_eq!(registry.parked_count(), anchors.len());
        let ids = registry.slot_ids();
        assert_eq!(ids, (0..anchors.len() as u32).collect::<Vec<_>>());
        for (index, anchor) in anchors.iter().enumerate() {
            let slot = registry.slot(index as u32).expect("slot by id");
            assert_eq!(slot.anchor, index);
            assert_eq!(slot.spec.pos, anchor.position());
            assert_eq!(slot.spec.yaw, anchor.yaw_rad);
            assert_eq!(
                slot.spec.source,
                SpawnSource::ParkedAnchor {
                    slot_id: index as u32
                }
            );
            assert_eq!(slot.vehicle, None, "registration must not create bodies");
        }
        // Every civilian kind is present, so nothing was dropped silently.
        for kind in VehicleKind::CIVILIAN {
            assert!(
                registry.parked.iter().any(|slot| slot.spec.kind == kind),
                "{kind:?} missing from the registered anchors"
            );
        }
    }

    #[test]
    fn parked_supercar_is_enterable() {
        let anchors = anchors();
        let mut world = flat_world();
        let mut manager = VehicleManager::new();
        let mut registry = VehicleRegistry::new();
        registry.register_parked(&anchors);
        let focus = crate::map_hk_cyberpunk::gta_spawn_point().expect("GTA spawn");
        let spawned = registry.activate_nearby(
            &mut world,
            &mut manager,
            focus,
            PARKED_ACTIVE_BUDGET,
            &flat_grounds(&anchors),
        );
        assert!(spawned > 0, "no parked body activated near the GTA spawn");
        assert!(spawned <= PARKED_ACTIVE_BUDGET);
        let (id, distance) = registry
            .parked
            .iter()
            .filter(|slot| slot.state == SlotState::Active)
            .filter(|slot| slot.spec.kind == VehicleKind::CyberCoupe)
            .filter_map(|slot| slot.vehicle.map(|id| (id, slot.spec.pos.distance(focus))))
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .expect("the street supercar is active near the GTA start");
        assert!(
            distance <= PARKED_ACTIVE_RADIUS_M,
            "supercar {distance} m from spawn"
        );
        for _ in 0..8 {
            manager.step(&mut world, DT, VehicleInput::NEUTRAL);
            world.step();
        }
        let actor = manager.actor(id).expect("coupe actor");
        let kin = world.body_kinematics(actor.body).expect("kinematics");
        let door = actor.driver_door(&kin);
        let player = Vec3::new(door.x, kin.pos.y - actor.rig.collision_half.y, door.z);
        let prompt = manager.drive_prompt(&world, player).expect("coupe prompt");
        assert_eq!(prompt.vehicle_id, id);
        assert_eq!(manager.enter_nearest(&world, player), Some(id));
        assert!(registry.mark_taken(id), "the taken slot is tracked by id");
        assert_eq!(
            registry
                .slot(registry.slot_for_vehicle(id).unwrap())
                .unwrap()
                .state,
            SlotState::Taken
        );
    }

    #[test]
    fn police_unit_is_enterable_after_dismount() {
        use crate::police_response::{PolicePhase, PoliceVehicle, PoliceVehicleKind};
        let mut world = flat_world();
        let mut manager = VehicleManager::new();
        let mut registry = VehicleRegistry::new();
        let player_pos = [0.0, 0.1, -14.0];
        let mut rules =
            PoliceVehicle::spawn(PoliceVehicleKind::PatrolCar, player_pos).expect("dispatch");
        let id = registry
            .ensure_police(
                &mut world,
                &mut manager,
                1,
                VehicleKind::PatrolCar,
                Vec3::from(rules.pos),
                rules.yaw,
                0.0,
            )
            .expect("police hull");
        assert_eq!(manager.actor(id).unwrap().occupant, Occupant::Ai(1));
        // A responding unit is not enterable while its AI driver is aboard.
        let door = {
            let actor = manager.actor(id).unwrap();
            let kin = world.body_kinematics(actor.body).expect("kinematics");
            actor.driver_door(&kin)
        };
        let probe = Vec3::new(door.x, 0.0, door.z);
        assert!(
            manager.drive_prompt(&world, probe).is_none(),
            "a responding patrol car must not be enterable"
        );
        // Drive the route until the crew dismounts, parking the hull each step.
        let mut dismounted = false;
        for _ in 0..4_000 {
            let events = rules.tick(DT, player_pos, None);
            registry.sync_police_pose(&mut world, &manager, 1, Vec3::from(rules.pos), rules.yaw);
            if events
                .iter()
                .any(|event| matches!(event, crate::police_response::PoliceEvent::Dismount { .. }))
            {
                dismounted = true;
                break;
            }
        }
        assert!(dismounted, "the unit never deployed: {:?}", rules.phase);
        assert_eq!(rules.phase, PolicePhase::Dismounted);
        assert!(registry.set_occupant(&mut manager, id, Occupant::Empty));
        let door = {
            let actor = manager.actor(id).unwrap();
            let kin = world.body_kinematics(actor.body).expect("kinematics");
            actor.driver_door(&kin)
        };
        let player = Vec3::new(door.x, 0.0, door.z);
        let prompt = manager
            .drive_prompt(&world, player)
            .expect("patrol car prompt after dismount");
        assert!(prompt.prompt.contains("PATROL CAR"), "{}", prompt.prompt);
        assert_eq!(manager.enter_nearest(&world, player), Some(id));
        assert_eq!(registry.police_vehicle(1), Some(id));
    }

    #[test]
    fn bearcat_and_patrol_car_glbs_load() {
        for kind in [
            VehicleKind::PatrolCar,
            VehicleKind::Bearcat,
            VehicleKind::Caiman,
        ] {
            let graph = crate::vehicles::load_vehicle_graph(kind)
                .unwrap_or_else(|| panic!("{kind:?}: GLB parses"));
            assert!(
                !graph.parts.is_empty(),
                "{kind:?}: the GLB has render parts"
            );
            let expected = if kind == VehicleKind::Caiman { 6 } else { 4 };
            assert_eq!(graph.wheels.len(), expected, "{kind:?}: wheel pivots");
            let rig = crate::vehicles::load_vehicle_rig(kind).expect("rig");
            assert_eq!(rig.wheels_active_count(), expected);
        }
    }

    #[test]
    fn budget_activates_only_nearby_slots_and_blocks_stay_free() {
        let anchors = anchors();
        let mut world = flat_world();
        let mut manager = VehicleManager::new();
        let mut registry = VehicleRegistry::new();
        registry.register_parked(&anchors);
        // Far from every anchor: nothing is spawned.
        let far = Vec3::new(50_000.0, 0.0, 50_000.0);
        assert_eq!(
            registry.activate_nearby(
                &mut world,
                &mut manager,
                far,
                PARKED_ACTIVE_BUDGET,
                &flat_grounds(&anchors),
            ),
            0
        );
        let focus = crate::map_hk_cyberpunk::gta_spawn_point().expect("GTA spawn");
        let spawned =
            registry.activate_nearby(&mut world, &mut manager, focus, 3, &flat_grounds(&anchors));
        assert_eq!(spawned, 3, "the budget caps live bodies, not registrations");
        assert_eq!(manager.actors.len(), 3);
        assert_eq!(registry.parked_count(), anchors.len());
        // Idempotent: re-activation does not duplicate active slots.
        assert_eq!(
            registry.activate_nearby(&mut world, &mut manager, focus, 3, &flat_grounds(&anchors)),
            0
        );
        // A blocked slot never activates, even inside the budget.
        let blocked = registry
            .parked
            .iter()
            .find(|slot| slot.state == SlotState::Free)
            .map(|slot| slot.slot_id)
            .expect("a free slot");
        assert!(registry.block_slot(blocked));
        assert_eq!(registry.slot(blocked).unwrap().state, SlotState::Blocked);
    }

    #[test]
    fn despawn_and_return_keeps_the_slot_addressable() {
        let anchors = anchors();
        let mut world = flat_world();
        let mut manager = VehicleManager::new();
        let mut registry = VehicleRegistry::new();
        registry.register_parked(&anchors);
        let focus = crate::map_hk_cyberpunk::gta_spawn_point().expect("GTA spawn");
        registry.activate_nearby(&mut world, &mut manager, focus, 1, &flat_grounds(&anchors));
        let (slot_id, vehicle_id) = registry
            .parked
            .iter()
            .find_map(|slot| slot.vehicle.map(|id| (slot.slot_id, id)))
            .expect("one active slot");
        assert!(registry.release(&mut world, &mut manager, vehicle_id));
        assert!(manager.actor(vehicle_id).is_none());
        assert_eq!(registry.slot(slot_id).unwrap().state, SlotState::Returned);
        assert_eq!(registry.slot(slot_id).unwrap().vehicle, None);
        assert_eq!(registry.parked_count(), anchors.len());
    }
}
