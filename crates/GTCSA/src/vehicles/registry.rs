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
/// A retired police hull inside this radius of the player is never collected:
/// it is the car the player just walked up to (or is about to enter). It is
/// deliberately larger than [`crate::police_response::GTA_POLICE_LOD_DISTANCE`]
/// so a visual LOD switch is never mistaken for a lifecycle event.
pub const POLICE_HULL_RETIRE_RADIUS_M: f32 = 45.0;
/// And a retired hull must have stayed outside that radius, unoccupied and not
/// interaction-pending for this long before it is collected.
pub const POLICE_HULL_GRACE_SECS: f32 = 8.0;
/// Stopped traffic-pool cars that may be handed to the player.
pub const TRAFFIC_ACTIVE_BUDGET: usize = 6;
/// Largest height difference between a parking bay's declared deck and the
/// support the world resolves for it, in metres.
pub const SUPPORT_DECK_TOLERANCE_M: f32 = 0.75;
/// How far above the declared deck a support probe starts. This must stay below
/// the next real deck: a bay under a 7.2 m flyover is queried from its own deck,
/// not from a fixed 12 m height that would hit the flyover first.
pub const SUPPORT_PROBE_ABOVE_M: f32 = 4.0;
/// Maximum number of stacked surfaces a single support probe may step through.
const SUPPORT_PROBE_LAYERS: usize = 6;

/// Surface/layer-qualified support query for one parking bay.
///
/// The deck height is the bay's own authored level. A downward ray starts just
/// above that deck band, so a flyover above it is never the answer; if another
/// slab inside the band is hit first the probe steps below it and keeps looking
/// for the bay's real top surface.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DeckSupport {
    pub deck_y: f32,
    pub tolerance_m: f32,
}

impl DeckSupport {
    pub fn around(deck_y: f32) -> Self {
        Self {
            deck_y,
            tolerance_m: SUPPORT_DECK_TOLERANCE_M,
        }
    }
}

/// Highest collider top inside `support`'s declared deck band.
pub fn support_top_on_deck(
    world: &HybridPhysicsWorld,
    x: f32,
    z: f32,
    support: DeckSupport,
) -> Option<f32> {
    let floor = support.deck_y - support.tolerance_m;
    let mut origin_y = support.deck_y + SUPPORT_PROBE_ABOVE_M;
    for _ in 0..SUPPORT_PROBE_LAYERS {
        if origin_y <= floor {
            return None;
        }
        let max_distance = origin_y - floor + 0.05;
        let hit = engine_physics::cast_ray_world(
            world,
            Vec3::new(x, origin_y, z),
            Vec3::NEG_Y,
            max_distance,
        )?;
        if hit.pos.y < floor {
            return None;
        }
        if (hit.pos.y - support.deck_y).abs() <= support.tolerance_m {
            return Some(hit.pos.y);
        }
        // A higher surface inside the probe column: step below it and keep
        // looking for the declared deck.
        origin_y = hit.pos.y - 0.05;
    }
    None
}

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

/// Physics/hull lifecycle of one dispatched police unit (W5).
///
/// Ending a dispatch is **not** collecting its hull: a retired car stays parked
/// and enterable near the player, and only an abandoned hull far away for
/// [`POLICE_HULL_GRACE_SECS`] is reclaimed. `Collected` never comes back.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PoliceSlotState {
    /// Dispatch live: the route planner owns the pose, crew aboard.
    #[default]
    Responding,
    /// Dispatch over (heat cleared / tier changed). Hull parked, enterable.
    Abandoned,
    /// Hull reclaimed and removed; the slot is gone.
    Collected,
}

/// One dispatched police hull owned by the registry.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PoliceSlot {
    pub unit_id: u32,
    pub vehicle: u32,
    pub kind: VehicleKind,
    pub state: PoliceSlotState,
    /// Seconds this hull has spent abandoned, unoccupied and out of the player's
    /// retirement radius. Reset whenever it is protected again.
    abandoned_secs: f32,
}

/// Per-step host view used by [`VehicleRegistry::collect_police`]. The caller
/// owns the player input state; the registry owns the body.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PoliceCollectContext {
    pub player_pos: Vec3,
    pub dt: f32,
    /// The player is driving this hull (`VehicleManager::driven`).
    pub player_driven: bool,
    /// An enter/interaction prompt for this hull is pending.
    pub interaction_pending: bool,
}

impl PoliceCollectContext {
    pub fn new(player_pos: Vec3, dt: f32) -> Self {
        Self {
            player_pos,
            dt,
            player_driven: false,
            interaction_pending: false,
        }
    }

    pub fn with_driver(mut self, player_driven: bool) -> Self {
        self.player_driven = player_driven;
        self
    }

    pub fn with_interaction(mut self, interaction_pending: bool) -> Self {
        self.interaction_pending = interaction_pending;
        self
    }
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
            let declared = slot.spec.pos.y;
            let supplied = ground_y.get(slot.anchor).copied().unwrap_or(declared);
            // Surface-qualified support: a host ray that resolved a flyover over
            // this bay must not lift the car onto the wrong deck. Fall back to a
            // probe that starts above the bay's own declared surface.
            let ground = if (supplied - declared).abs() <= SUPPORT_DECK_TOLERANCE_M {
                supplied
            } else {
                support_top_on_deck(
                    world,
                    slot.spec.pos.x,
                    slot.spec.pos.z,
                    DeckSupport::around(declared),
                )
                .unwrap_or(declared)
            };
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
    ///
    /// Idempotent by `unit_id`: repeating the call returns the existing body and
    /// never spawns a second hull. The budget counts *every* police hull that
    /// still exists (responding or abandoned), so when it is full a new dispatch
    /// is deferred (`None`) instead of evicting a car the player can see.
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
            state: PoliceSlotState::Responding,
            abandoned_secs: 0.0,
        });
        Some(id)
    }

    pub fn police_vehicle(&self, unit_id: u32) -> Option<u32> {
        self.police
            .iter()
            .find(|slot| slot.unit_id == unit_id)
            .map(|slot| slot.vehicle)
    }

    /// The registered police slot for a dispatch id (stable identity).
    pub fn police_slot(&self, unit_id: u32) -> Option<&PoliceSlot> {
        self.police.iter().find(|slot| slot.unit_id == unit_id)
    }

    /// Live police hulls (responding + abandoned, collected ones are gone).
    pub fn police_hull_count(&self) -> usize {
        self.police.len()
    }

    pub fn police_responding_count(&self) -> usize {
        self.police
            .iter()
            .filter(|slot| slot.state == PoliceSlotState::Responding)
            .count()
    }

    /// Ends a dispatch **without** touching the hull (W5).
    ///
    /// The body stays where it parked, becomes enterable (`Empty`) and may serve
    /// as cover; collection is a separate, distance-based decision made by
    /// [`Self::collect_police`]. Idempotent: only the first call reports `true`.
    pub fn end_dispatch(&mut self, manager: &mut VehicleManager, unit_id: u32) -> bool {
        let Some(slot) = self.police.iter_mut().find(|slot| slot.unit_id == unit_id) else {
            return false;
        };
        if slot.state != PoliceSlotState::Responding {
            return false;
        }
        slot.state = PoliceSlotState::Abandoned;
        slot.abandoned_secs = 0.0;
        let vehicle = slot.vehicle;
        // A parked, retired hull is enterable through the normal drive prompt.
        if let Some(actor) = manager.actor_mut(vehicle) {
            if matches!(actor.occupant, Occupant::Ai(_)) {
                actor.occupant = Occupant::Empty;
            }
        }
        true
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

    /// Reclaims one *abandoned* police hull, at most once.
    ///
    /// Collection policy (all of it lives here, not in the host):
    /// `dispatch_finished && !occupied && !interaction_pending &&
    /// distance_m > retire_radius_m && unseen_secs >= grace_secs`, and never for
    /// a player-driven hull. A live dispatch is never collectible, and a nearby
    /// retired car stays parked and enterable.
    pub fn collect_police(
        &mut self,
        world: &mut HybridPhysicsWorld,
        manager: &mut VehicleManager,
        unit_id: u32,
        ctx: PoliceCollectContext,
    ) -> bool {
        let Some(index) = self.police.iter().position(|slot| slot.unit_id == unit_id) else {
            return false;
        };
        if self.police[index].state != PoliceSlotState::Abandoned {
            return false;
        }
        let vehicle = self.police[index].vehicle;
        let driven = ctx.player_driven || manager.driven == Some(vehicle);
        let occupied = manager
            .actor(vehicle)
            .is_some_and(|actor| actor.occupant == Occupant::Player);
        let distance = manager
            .actor(vehicle)
            .and_then(|actor| actor.body_kinematics(world))
            .map(|kin| kin.pos.distance(ctx.player_pos))
            .unwrap_or(f32::MAX);
        let protected = driven
            || occupied
            || ctx.interaction_pending
            || distance <= POLICE_HULL_RETIRE_RADIUS_M;
        let slot = &mut self.police[index];
        if protected {
            slot.abandoned_secs = 0.0;
            return false;
        }
        slot.abandoned_secs += ctx.dt.max(0.0);
        if slot.abandoned_secs < POLICE_HULL_GRACE_SECS {
            return false;
        }
        let slot = self.police.remove(index);
        manager.despawn(world, slot.vehicle);
        true
    }

    /// Hard reset used on mode exit (QA: no ghost hulls).
    ///
    /// [`Self::end_dispatch`] parks a hull and leaves it enterable, which is what
    /// a wanted **tier change** wants; a sandbox restart wants the fleet gone.
    /// This removes the registry slot *and* despawns the manager-owned body, so
    /// the next restart starts clean and the dispatch budget is fully available.
    /// Idempotent: a second call for the same unit is a no-op.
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
    fn police_dispatch_identity_is_stable_from_spawn_to_interaction_range() {
        // W5: walk the player in from outside the retirement radius to the
        // driver's door while the host re-runs activation and collection every
        // step. The unit keeps one body and one stable id the whole way.
        let mut world = flat_world();
        let mut manager = VehicleManager::new();
        let mut registry = VehicleRegistry::new();
        let spot = Vec3::new(0.0, 0.0, 0.0);
        let id = registry
            .ensure_police(
                &mut world,
                &mut manager,
                1,
                VehicleKind::PatrolCar,
                spot,
                0.0,
                0.0,
            )
            .expect("dispatch hull");
        let mut player = Vec3::new(0.0, 0.0, -120.0);
        assert!(player.distance(spot) > POLICE_HULL_RETIRE_RADIUS_M);
        for _ in 0..600 {
            player.z = (player.z + 0.2).min(-2.0);
            registry.sync_police_pose(&mut world, &manager, 1, spot, 0.0);
            manager.step(&mut world, DT, VehicleInput::NEUTRAL);
            world.step();
            assert_eq!(
                registry.ensure_police(
                    &mut world,
                    &mut manager,
                    1,
                    VehicleKind::PatrolCar,
                    spot,
                    0.0,
                    0.0,
                ),
                Some(id),
                "re-activation must return the same body"
            );
            assert!(
                !registry.collect_police(
                    &mut world,
                    &mut manager,
                    1,
                    PoliceCollectContext::new(player, DT),
                ),
                "a live dispatch is never collected"
            );
            assert_eq!(manager.actors.len(), 1, "no duplicate hull");
        }
        assert!(
            player.distance(spot) <= DRIVE_DOOR_RANGE,
            "the player reached the driver's door: {} m",
            player.distance(spot)
        );
        // The dispatch ends at interaction distance: the car stays parked and
        // enterable instead of vanishing next to the player.
        assert!(registry.end_dispatch(&mut manager, 1));
        assert_eq!(
            registry.police_slot(1).unwrap().state,
            PoliceSlotState::Abandoned
        );
        assert_eq!(manager.actors.len(), 1, "ending a dispatch keeps the hull");
        assert_eq!(manager.actor(id).unwrap().occupant, Occupant::Empty);
        let door = {
            let actor = manager.actor(id).unwrap();
            let kin = world.body_kinematics(actor.body).expect("kinematics");
            actor.driver_door(&kin)
        };
        let door = Vec3::new(door.x, 0.0, door.z);
        assert!(
            manager.drive_prompt(&world, door).is_some(),
            "a retired nearby hull stays enterable"
        );
        // Sitting next to it for 30 s must not collect it either.
        for _ in 0..(30.0 / DT) as usize {
            assert!(!registry.collect_police(
                &mut world,
                &mut manager,
                1,
                PoliceCollectContext::new(player, DT),
            ));
        }
        assert_eq!(manager.actors.len(), 1);
        assert_eq!(registry.police_hull_count(), 1);
    }

    #[test]
    fn repeated_police_activation_does_not_duplicate_or_retire() {
        let mut world = flat_world();
        let mut manager = VehicleManager::new();
        let mut registry = VehicleRegistry::new();
        let spot = Vec3::new(4.0, 0.0, 4.0);
        let id = registry
            .ensure_police(
                &mut world,
                &mut manager,
                8,
                VehicleKind::PatrolCar,
                spot,
                0.5,
                0.0,
            )
            .expect("dispatch hull");
        for _ in 0..16 {
            assert_eq!(
                registry.ensure_police(
                    &mut world,
                    &mut manager,
                    8,
                    VehicleKind::PatrolCar,
                    spot,
                    0.5,
                    0.0,
                ),
                Some(id)
            );
            assert_eq!(registry.police_responding_count(), 1);
            assert_eq!(manager.actors.len(), 1);
        }
        // Ending the dispatch is idempotent and does not touch the body.
        assert!(registry.end_dispatch(&mut manager, 8));
        assert!(!registry.end_dispatch(&mut manager, 8));
        assert_eq!(manager.actors.len(), 1);
        // The mode-exit hard reset removes the slot and despawns the hull, so a
        // restart cannot inherit a ghost; a second call is a no-op.
        assert!(registry.release_police(&mut world, &mut manager, 8));
        assert!(!registry.release_police(&mut world, &mut manager, 8));
        assert_eq!(manager.actors.len(), 0);
        assert_eq!(registry.police_count(), 0);
        // A fresh dispatch after the reset is a new unit, not a duplicate.
        let fresh = registry
            .ensure_police(
                &mut world,
                &mut manager,
                8,
                VehicleKind::PatrolCar,
                spot,
                0.5,
                0.0,
            )
            .expect("dispatch after the hard reset");
        assert_ne!(fresh, id);
        assert_eq!(manager.actors.len(), 1);
        assert_eq!(registry.police_responding_count(), 1);
    }

    #[test]
    fn gta_restarts_leave_no_ghost_hulls_and_keep_the_dispatch_budget() {
        // QA repro: `start_gta_sandbox` withdraws every police actor through
        // `release_police`; when that delegated to `end_dispatch` it left the
        // bodies and slots behind, so two restarts burned the whole 4-hull
        // budget on ghosts and the next dispatch silently failed.
        let mut world = flat_world();
        let mut manager = VehicleManager::new();
        let mut registry = VehicleRegistry::new();
        for restart in 0..2u32 {
            let spot = Vec3::new(restart as f32 * 30.0, 0.0, 0.0);
            registry
                .ensure_police(
                    &mut world,
                    &mut manager,
                    restart,
                    VehicleKind::PatrolCar,
                    spot,
                    0.5,
                    0.0,
                )
                .expect("sandbox dispatch");
            assert!(registry.release_police(&mut world, &mut manager, restart));
            assert_eq!(
                registry.police_count(),
                0,
                "restart {restart} left a ghost registry slot"
            );
            assert_eq!(
                manager.actors.len(),
                0,
                "restart {restart} left a ghost hull body"
            );
        }
        // The budget is intact: a full fresh response still fits.
        for unit in 0..POLICE_ACTIVE_BUDGET as u32 {
            assert!(
                registry
                    .ensure_police(
                        &mut world,
                        &mut manager,
                        100 + unit,
                        VehicleKind::PatrolCar,
                        Vec3::new(unit as f32 * 30.0, 0.0, 0.0),
                        0.5,
                        0.0,
                    )
                    .is_some(),
                "dispatch {unit} lost its budget slot to a ghost hull"
            );
        }
        assert_eq!(registry.police_count(), POLICE_ACTIVE_BUDGET);
        assert_eq!(manager.actors.len(), POLICE_ACTIVE_BUDGET);
    }

    #[test]
    fn retired_police_hull_is_cleaned_up_exactly_once() {
        let mut world = flat_world();
        let mut manager = VehicleManager::new();
        let mut registry = VehicleRegistry::new();
        let spot = Vec3::new(0.0, 0.0, 0.0);
        let id = registry
            .ensure_police(
                &mut world,
                &mut manager,
                21,
                VehicleKind::PatrolCar,
                spot,
                0.0,
                0.0,
            )
            .expect("dispatch hull");
        assert!(registry.end_dispatch(&mut manager, 21));
        // Nearby: protected for as long as the player stays.
        let near = Vec3::new(0.0, 0.0, -6.0);
        for _ in 0..(60.0 / DT) as usize {
            assert!(!registry.collect_police(
                &mut world,
                &mut manager,
                21,
                PoliceCollectContext::new(near, DT),
            ));
        }
        assert_eq!(manager.actors.len(), 1);
        // Far away: the grace window runs, then exactly one cleanup.
        let far = Vec3::new(0.0, 0.0, -200.0);
        let mut collected = 0;
        for _ in 0..((POLICE_HULL_GRACE_SECS + 1.0) / DT) as usize {
            if registry.collect_police(
                &mut world,
                &mut manager,
                21,
                PoliceCollectContext::new(far, DT),
            ) {
                collected += 1;
            }
        }
        assert_eq!(collected, 1, "the hull is reclaimed exactly once");
        assert!(manager.actor(id).is_none());
        assert_eq!(manager.actors.len(), 0);
        assert_eq!(registry.police_hull_count(), 0);
        assert!(
            !registry.collect_police(
                &mut world,
                &mut manager,
                21,
                PoliceCollectContext::new(far, DT),
            ),
            "a collected unit cannot be collected twice"
        );
    }

    #[test]
    fn player_driven_or_interaction_pending_police_hulls_are_never_collected() {
        let mut world = flat_world();
        let mut manager = VehicleManager::new();
        let mut registry = VehicleRegistry::new();
        let spot = Vec3::new(0.0, 0.0, 0.0);
        let id = registry
            .ensure_police(
                &mut world,
                &mut manager,
                31,
                VehicleKind::PatrolCar,
                spot,
                0.0,
                0.0,
            )
            .expect("dispatch hull");
        registry.end_dispatch(&mut manager, 31);
        let far = Vec3::new(0.0, 0.0, -300.0);
        // An interaction prompt is pending: leave the hull alone.
        for _ in 0..((POLICE_HULL_GRACE_SECS + 4.0) / DT) as usize {
            assert!(!registry.collect_police(
                &mut world,
                &mut manager,
                31,
                PoliceCollectContext::new(far, DT).with_interaction(true),
            ));
        }
        assert_eq!(manager.actors.len(), 1);
        // The player gets in and drives away: still never collected.
        let door = {
            let actor = manager.actor(id).unwrap();
            let kin = world.body_kinematics(actor.body).expect("kinematics");
            actor.driver_door(&kin)
        };
        let door = Vec3::new(door.x, 0.0, door.z);
        assert_eq!(manager.enter_nearest(&world, door), Some(id));
        assert_eq!(manager.driven, Some(id));
        for _ in 0..((POLICE_HULL_GRACE_SECS + 4.0) / DT) as usize {
            assert!(!registry.collect_police(
                &mut world,
                &mut manager,
                31,
                PoliceCollectContext::new(far, DT).with_driver(true),
            ));
        }
        assert_eq!(manager.actors.len(), 1, "a driven police hull survives");
        // Abandoned far away by an on-foot player: collected after the grace.
        manager.driven = None;
        if let Some(actor) = manager.actor_mut(id) {
            actor.occupant = Occupant::Empty;
        }
        let mut collected = false;
        for _ in 0..((POLICE_HULL_GRACE_SECS + 1.0) / DT) as usize {
            collected |= registry.collect_police(
                &mut world,
                &mut manager,
                31,
                PoliceCollectContext::new(far, DT),
            );
        }
        assert!(collected);
        assert!(manager.actor(id).is_none());
    }

    #[test]
    fn police_tier_change_while_approaching_keeps_the_old_hull_enterable() {
        // W5: a tier change ends the *dispatch*, not the car. The patrol car the
        // player is walking towards stays parked and enterable, the new unit
        // gets its own hull, and a full budget defers the dispatch instead of
        // evicting a protected vehicle.
        let mut world = flat_world();
        let mut manager = VehicleManager::new();
        let mut registry = VehicleRegistry::new();
        let player = Vec3::new(0.0, 0.0, -5.0);
        let patrol = registry
            .ensure_police(
                &mut world,
                &mut manager,
                41,
                VehicleKind::PatrolCar,
                Vec3::new(0.0, 0.0, 0.0),
                0.0,
                0.0,
            )
            .expect("patrol hull");
        // The tier rises to 3 stars while the player is still approaching.
        assert!(registry.end_dispatch(&mut manager, 41));
        let caiman = registry
            .ensure_police(
                &mut world,
                &mut manager,
                42,
                VehicleKind::Caiman,
                Vec3::new(0.0, 0.0, -60.0),
                0.0,
                0.0,
            )
            .expect("caiman hull");
        assert_ne!(patrol, caiman);
        assert_eq!(manager.actors.len(), 2);
        // The old hull is not collected just because the player is near it.
        for _ in 0..(20.0 / DT) as usize {
            assert!(!registry.collect_police(
                &mut world,
                &mut manager,
                41,
                PoliceCollectContext::new(player, DT),
            ));
        }
        assert!(manager.actor(patrol).is_some());
        let door = {
            let actor = manager.actor(patrol).unwrap();
            let kin = world.body_kinematics(actor.body).expect("kinematics");
            actor.driver_door(&kin)
        };
        let door = Vec3::new(door.x, 0.0, door.z);
        assert!(manager.drive_prompt(&world, door).is_some());
        // Fill the budget, then ask for a fifth unit: deferred, and the hull the
        // player is next to survives.
        for unit in 43..POLICE_ACTIVE_BUDGET as u32 + 42 {
            if registry.police_hull_count() >= POLICE_ACTIVE_BUDGET {
                break;
            }
            assert!(
                registry
                    .ensure_police(
                        &mut world,
                        &mut manager,
                        unit,
                        VehicleKind::PatrolCar,
                        Vec3::new(unit as f32 * 10.0, 0.0, 40.0),
                        0.0,
                        0.0,
                    )
                    .is_some()
            );
        }
        assert_eq!(registry.police_hull_count(), POLICE_ACTIVE_BUDGET);
        assert!(
            registry
                .ensure_police(
                    &mut world,
                    &mut manager,
                    99,
                    VehicleKind::PatrolCar,
                    Vec3::new(0.0, 0.0, 90.0),
                    0.0,
                    0.0,
                )
                .is_none(),
            "a full budget defers a new dispatch"
        );
        assert_eq!(
            registry.police_slot(41).map(|slot| slot.state),
            Some(PoliceSlotState::Abandoned),
            "the deferred dispatch did not evict the protected hull"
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

    // -----------------------------------------------------------------------
    // V: v0.2.5 baseline reproduction (Wave 1) and W2 support fixture
    // -----------------------------------------------------------------------

    /// W2 support adapter mirror of the host's fleet placement, now
    /// surface-qualified: the probe starts above the slot's own declared deck
    /// instead of at a fixed 12 m, so a flyover cannot capture a lower bay.
    fn fleet_ground_y(world: &HybridPhysicsWorld, x: f32, z: f32) -> f32 {
        if let Some(support) = support_top_on_deck(world, x, z, DeckSupport::around(0.0)) {
            return support;
        }
        let lo = crate::map_hk_cyberpunk::PLAYABLE_BOUNDS_MIN;
        let hi = crate::map_hk_cyberpunk::PLAYABLE_BOUNDS_MAX;
        if x >= lo.x && x <= hi.x && z >= lo.z && z <= hi.z {
            0.036
        } else {
            0.0
        }
    }

    /// W2 failing test: a bay under a flyover must keep the support of its own
    /// deck.
    ///
    /// Fails today because fleet placement casts one ray from a fixed 12 m
    /// height (`main.rs::fleet_ground_y_in`): the flyover deck is hit first, so
    /// the lower slot's car is placed 7.2 m up on the wrong surface.
    #[test]
    fn w2_lower_parking_slot_keeps_its_own_deck_support() {
        let mut world = flat_world();
        world.add_static_box(
            Vec3::new(0.0, 7.0, 0.0),
            Vec3::new(30.0, 0.2, 30.0),
            ColliderTag {
                kind: ColliderKind::StaticWorld,
                id: 1,
                material: engine_core::MaterialKind::Concrete,
            },
        );
        for _ in 0..2 {
            world.step();
        }
        let support = fleet_ground_y(&world, 0.0, 0.0);
        assert!(
            support.abs() < 0.1,
            "the lower bay resolved {support:.2} m up onto the flyover deck"
        );
        // The same query on the upper deck still finds its own surface, so the
        // fix is a qualified query, not a blanket downward bias.
        let upper = support_top_on_deck(&world, 0.0, 0.0, DeckSupport::around(7.2))
            .expect("the flyover's own deck");
        assert!(
            (upper - 7.2).abs() < 0.1,
            "the upper deck resolved {upper:.2} m"
        );
    }

    fn collider_label(
        world: &HybridPhysicsWorld,
        handle: engine_physics::ColliderHandle,
    ) -> String {
        match world.inner.colliders.get(handle) {
            Some(collider) => {
                let tag = ColliderTag::unpack(collider.user_data);
                format!("{:?}/{}", tag.kind, tag.id)
            }
            None => String::from("missing"),
        }
    }

    fn surface_label(pos: Vec3) -> String {
        use crate::city_chunks::street_net::StreetLayer;
        let street = crate::city_chunks::ground_height_on_layer(pos.x, pos.z, StreetLayer::Street);
        let bridge = crate::city_chunks::ground_height_on_layer(pos.x, pos.z, StreetLayer::Bridge);
        let ground = crate::city_chunks::ground_height_at(pos.x, pos.z);
        format!("street={street:?} bridge={bridge:?} ground={ground:?}")
    }

    fn vec_label(pos: Vec3) -> String {
        format!("({:.2},{:.2},{:.2})", pos.x, pos.y, pos.z)
    }

    /// V.4 contact probe: walks the real kinematic controller into a hull for
    /// 320 fixed ticks and reports whether the capsule ever entered the
    /// footprint.
    fn walk_contact(
        world: &HybridPhysicsWorld,
        ground: f32,
        center: Vec3,
        yaw: f32,
        half: Vec3,
    ) -> Vec<(String, Vec3, Vec3, bool)> {
        let rotation = glam::Quat::from_rotation_y(yaw);
        let mut rows = Vec::new();
        for (name, dir) in [
            ("+X", Vec3::X),
            ("-X", Vec3::NEG_X),
            ("+Z", Vec3::Z),
            ("-Z", Vec3::NEG_Z),
        ] {
            let mut start =
                Vec3::new(center.x, ground, center.z) + dir * (half.z.max(half.x) + 5.0);
            start.y = ground;
            if !world.is_position_clear(Vec3::new(start.x, ground + 0.9, start.z), 0.4) {
                start += dir * 4.0;
            }
            let mut controller = engine_physics::CsPlayerController::new(start);
            let mut entered = false;
            for _ in 0..320 {
                controller.step(
                    world,
                    engine_physics::CsMovementInput {
                        wish_dir: -dir,
                        sprint: true,
                        ..Default::default()
                    },
                    1.0 / 128.0,
                );
                let local =
                    rotation.inverse() * (controller.pos - Vec3::new(center.x, ground, center.z));
                if local.x.abs() <= half.x && local.z.abs() <= half.z {
                    entered = true;
                }
            }
            rows.push((String::from(name), start, controller.pos, entered));
        }
        rows
    }

    fn print_contact(
        source: &str,
        world: &HybridPhysicsWorld,
        ground: f32,
        center: Vec3,
        yaw: f32,
        half: Vec3,
    ) {
        for (approach, start, end, entered) in walk_contact(world, ground, center, yaw, half) {
            println!(
                "[vrepro] contact source={source} approach={approach} start={} clear={} end={} entered_hull={entered}",
                vec_label(start),
                world.is_position_clear(Vec3::new(start.x, start.y + 0.9, start.z), 0.4),
                vec_label(end)
            );
        }
    }

    /// V repro harness for the v0.2.5 release map.
    ///
    /// Captures the same-frame record V step 1 asks for on the real registry
    /// path (authored anchor, streamed parked supercar, ambient taxi, responding
    /// police hull) and then the on-foot contact matrix. Run with:
    ///
    /// ```sh
    /// cargo test -p GTCSA --bin GTCSA v_repro_visible_vehicle_frame -- --ignored --nocapture
    /// ```
    #[test]
    #[ignore = "V repro harness: prints the v0.2.5 baseline; run with --ignored --nocapture"]
    fn v_repro_visible_vehicle_frame() {
        let meta = crate::city_chunks::geography::city_metamap();
        let anchors = meta.parked_vehicles.clone();
        let focus = crate::map_hk_cyberpunk::gta_spawn_point().expect("GTA spawn");
        let mut world = flat_world();
        let mut manager = VehicleManager::new();
        let mut registry = VehicleRegistry::new();
        let registered = registry.register_parked(&anchors);
        let mut grounds = vec![0.0f32; anchors.len()];
        for (index, anchor) in anchors.iter().enumerate() {
            grounds[index] = fleet_ground_y(&world, anchor.position().x, anchor.position().z);
        }
        let spawned = registry.activate_nearby(
            &mut world,
            &mut manager,
            focus,
            PARKED_ACTIVE_BUDGET,
            &grounds,
        );
        for _ in 0..8 {
            manager.step(&mut world, DT, VehicleInput::NEUTRAL);
            world.step();
        }
        println!(
            "[vrepro] fleet registered={registered} active={spawned} budget={PARKED_ACTIVE_BUDGET} focus={}",
            vec_label(focus)
        );
        // V step 1: enumerate every authored coupe, not just the nearest one the
        // registry unit test happens to use.
        for slot in registry
            .parked
            .iter()
            .filter(|slot| slot.spec.kind == VehicleKind::CyberCoupe)
        {
            let collider = slot
                .vehicle
                .map(|id| {
                    manager
                        .actor(id)
                        .map(|actor| collider_label(&world, actor.collider))
                        .unwrap_or_else(|| String::from("missing-actor"))
                })
                .unwrap_or_else(|| String::from("none"));
            println!(
                "[vrepro] coupe slot={} anchor={} distance_to_spawn={:.1} state={:?} vehicle={:?} collider={collider}",
                slot.slot_id,
                slot.anchor,
                slot.spec.pos.distance(focus),
                slot.state,
                slot.vehicle
            );
        }

        let coupe = registry
            .parked
            .iter()
            .filter(|slot| slot.spec.kind == VehicleKind::CyberCoupe)
            .filter_map(|slot| slot.vehicle.map(|id| (slot, id)))
            .min_by(|(a, _), (b, _)| {
                a.spec
                    .pos
                    .distance(focus)
                    .total_cmp(&b.spec.pos.distance(focus))
            });

        if let Some((slot, id)) = coupe {
            let actor = manager.actor(id).expect("coupe actor");
            let kin = world.body_kinematics(actor.body).expect("kinematics");
            let half = actor.rig.collision_half;
            let door = actor.driver_door(&kin);
            let passenger = kin.pos + kin.right() * (half.x + 0.40)
                - kin.forward() * (half.z * 0.18)
                + kin.up() * 0.55;
            let probe = Vec3::new(door.x, kin.pos.y - half.y, door.z);
            let gap = actor.hull_distance_xz(&kin, probe);
            let prompt = manager
                .drive_prompt(&world, probe)
                .map(|prompt| format!("id={} gap={gap:.2}m", prompt.vehicle_id))
                .unwrap_or_else(|| {
                    format!("none gap={gap:.2}m DRIVE_DOOR_RANGE={DRIVE_DOOR_RANGE}")
                });
            let yaw = kin.rot.to_euler(glam::EulerRot::YXZ).0;
            let support = grounds[slot.anchor];
            println!(
                "[vrepro] frame source=parked_active render_owner=VehicleManager.actor registry_id=vehicle#{} slot#{} model={} pos={} yaw={yaw:.3} collider={} surface={} support={support:.2} driver_door={} passenger_door={} interact={prompt}",
                id,
                slot.slot_id,
                actor.kind.asset(),
                vec_label(kin.pos),
                collider_label(&world, actor.collider),
                surface_label(kin.pos),
                vec_label(door),
                vec_label(passenger),
            );
            let mut isolated = flat_world();
            let mut isolated_manager = VehicleManager::new();
            let mut isolated_registry = VehicleRegistry::new();
            let ground = fleet_ground_y(&isolated, slot.spec.pos.x, slot.spec.pos.z);
            if let Some(copy) = isolated_registry.spawn_at_ground(
                &mut isolated,
                &mut isolated_manager,
                slot.spec,
                ground,
            ) {
                for _ in 0..8 {
                    isolated_manager.step(&mut isolated, DT, VehicleInput::NEUTRAL);
                    isolated.step();
                }
                if let Some(actor) = isolated_manager.actor(copy) {
                    let kin = isolated.body_kinematics(actor.body).expect("kinematics");
                    print_contact(
                        "parked_active",
                        &isolated,
                        ground,
                        kin.pos,
                        kin.rot.to_euler(glam::EulerRot::YXZ).0,
                        actor.rig.collision_half,
                    );
                }
            }
        }

        if let Some(slot) = registry
            .parked
            .iter()
            .find(|slot| slot.spec.kind == VehicleKind::CyberCoupe && slot.vehicle.is_none())
        {
            println!(
                "[vrepro] frame source=authored_anchor render_owner=none registry_id=slot#{} model={} pos={} yaw={:.3} collider=none surface={} driver_door=none passenger_door=none interact=none",
                slot.slot_id,
                slot.spec.kind.asset(),
                vec_label(slot.spec.pos),
                slot.spec.yaw,
                surface_label(slot.spec.pos),
            );
        }

        let police_spot = focus + Vec3::new(8.0, 0.0, 0.0);
        let police_ground = fleet_ground_y(&world, police_spot.x, police_spot.z);
        if let Some(unit) = registry.ensure_police(
            &mut world,
            &mut manager,
            9_001,
            VehicleKind::PatrolCar,
            police_spot,
            0.0,
            police_ground,
        ) {
            manager.step(&mut world, DT, VehicleInput::NEUTRAL);
            world.step();
            let actor = manager.actor(unit).expect("police actor");
            let kin = world.body_kinematics(actor.body).expect("kinematics");
            let half = actor.rig.collision_half;
            let door = actor.driver_door(&kin);
            let probe = Vec3::new(door.x, kin.pos.y - half.y, door.z);
            let prompt = manager
                .drive_prompt(&world, probe)
                .map(|prompt| format!("id={}", prompt.vehicle_id))
                .unwrap_or_else(|| String::from("none"));
            println!(
                "[vrepro] frame source=police_response render_owner=VehicleRegistry.police registry_id=unit#{unit} model={} pos={} yaw={:.3} collider={} surface={} support={police_ground:.2} driver_door={} passenger_door=none interact={prompt}",
                actor.kind.asset(),
                vec_label(kin.pos),
                kin.rot.to_euler(glam::EulerRot::YXZ).0,
                collider_label(&world, actor.collider),
                surface_label(kin.pos),
                vec_label(door),
            );
            let mut isolated = flat_world();
            let mut isolated_manager = VehicleManager::new();
            let mut isolated_registry = VehicleRegistry::new();
            let isolated_ground = fleet_ground_y(&isolated, 0.0, 0.0);
            if let Some(copy) = isolated_registry.ensure_police(
                &mut isolated,
                &mut isolated_manager,
                9_002,
                VehicleKind::PatrolCar,
                Vec3::new(0.0, 0.0, 0.0),
                0.0,
                isolated_ground,
            ) {
                for _ in 0..8 {
                    isolated_manager.step(&mut isolated, DT, VehicleInput::NEUTRAL);
                    isolated.step();
                }
                if let Some(actor) = isolated_manager.actor(copy) {
                    let kin = isolated.body_kinematics(actor.body).expect("kinematics");
                    print_contact(
                        "police_response",
                        &isolated,
                        isolated_ground,
                        kin.pos,
                        kin.rot.to_euler(glam::EulerRot::YXZ).0,
                        actor.rig.collision_half,
                    );
                }
            }
        }

        let net = crate::metamap::traffic_ai::LaneNetwork::from_metamap(meta);
        let mut pool = crate::metamap::traffic_ai::AmbientTrafficPool::new(
            crate::metamap::traffic_ai::TrafficQuality::Standard,
            7,
        );
        let lane = net
            .nearest_lane(focus, 120.0)
            .map(|(id, _)| id)
            .unwrap_or(0);
        let ambient_id = pool.insert_ambient(
            lane,
            6.0,
            crate::metamap::traffic_ai::AmbientArchetype::Taxi,
        );
        if let Some(vehicle) = pool
            .vehicles()
            .iter()
            .find(|vehicle| vehicle.id == ambient_id)
        {
            if let Some(pos) = pool.vehicle_position(&net, vehicle) {
                let yaw = net.lane(lane).map(|lane| lane.yaw()).unwrap_or(0.0);
                println!(
                    "[vrepro] frame source=ambient_taxi render_owner=AmbientTrafficPool registry_id=ambient#{ambient_id} model=hk_taxi pos={} yaw={yaw:.3} collider=none surface=lane_sample support={:.2} driver_door=none passenger_door=none interact=none (traffic reservation only)",
                    vec_label(pos),
                    pos.y,
                );
                let mut isolated = flat_world();
                isolated.step();
                isolated.step();
                let half = Vec3::new(
                    vehicle.archetype.half_width_m(),
                    vehicle.archetype.height_m() * 0.5,
                    vehicle.archetype.length_m() * 0.5,
                );
                print_contact("ambient_taxi", &isolated, pos.y, pos, yaw, half);
            }
        }
    }
}
