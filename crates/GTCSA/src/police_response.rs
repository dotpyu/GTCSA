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
#![allow(dead_code)]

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
    /// Stable dispatch id, shared with the vehicle registry slot.
    pub unit_id: u32,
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
            unit_id: 0,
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

    /// Stable dispatch identity (the registry's `PoliceDispatch { unit_id }`).
    /// `0` until the host tags the unit; identity never changes afterwards.
    pub fn unit_id(&self) -> u32 {
        self.unit_id
    }

    /// Tags the dispatch with its stable unit id (host assigns it once).
    pub fn with_unit_id(mut self, unit_id: u32) -> Self {
        self.unit_id = unit_id;
        self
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

// ---------------------------------------------------------------------------
// W1: low-heat officer encounter (dispatch -> approach -> challenge -> arrest)
// ---------------------------------------------------------------------------

/// The exact HUD / subtitled challenge text. The host shows and speaks this
/// string, so it is part of the W1 contract rather than a formatting detail.
pub const GTA_POLICE_CHALLENGE_TEXT: &str = "POLICE: Stop here and lower your weapon";
/// Response window a compliant player gets after the challenge (trial value).
pub const GTA_POLICE_CHALLENGE_SECS: f32 = 4.0;
/// The lead officer only speaks inside this range *and* with line of sight, so
/// the challenge is never played through a wall or from another deck.
pub const GTA_POLICE_CHALLENGE_RANGE_M: f32 = 7.0;
/// Running beyond this radius during the window is flight, not compliance.
pub const GTA_POLICE_FLIGHT_RADIUS_M: f32 = 14.0;
/// Player and officer must be on the same reachable level (same deck / street).
pub const GTA_POLICE_SAME_LEVEL_M: f32 = 1.6;

/// Where one low-heat encounter is in its life.
///
/// The phase is host-local: it is not replicated, and none of the wire fields
/// in [`engine_core::GtaNetState`] change. A unit only ever occupies one phase
/// and the terminal phases never restart on their own.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PoliceContactPhase {
    /// No encounter started (heat clear, or the host has not engaged yet).
    #[default]
    Idle,
    /// Low heat, crew deployed: close to speaking range, non-lethal.
    Approach,
    /// `POLICE: Stop here and lower your weapon` is on screen; window running.
    Challenge,
    /// Non-lethal arrest resolved. Terminal for this encounter.
    Arrested,
    /// Player fled the challenge: chase, but no gunfire from this unit.
    Pursuit,
    /// Player attacked, aimed at the officer or the tier escalated. Terminal:
    /// the host hands over to the existing hostile response.
    Hostile,
    /// Heat legitimately cleared (or the host withdrew): stand down, no pinning.
    StoodDown,
}

impl PoliceContactPhase {
    /// Non-lethal approach/challenge: officers may not fire or throw anything.
    pub const fn is_non_lethal(self) -> bool {
        matches!(self, Self::Approach | Self::Challenge)
    }

    /// Flight is a pursuit, not a firefight.
    pub const fn is_pursuit(self) -> bool {
        matches!(self, Self::Pursuit)
    }

    /// Terminal phases: the encounter never re-resolves from here.
    pub const fn is_terminal(self) -> bool {
        matches!(self, Self::Arrested | Self::Hostile | Self::StoodDown)
    }

    /// Officers keep their weapons down in every phase except `Hostile`.
    pub const fn holds_fire(self) -> bool {
        !matches!(self, Self::Hostile | Self::Idle)
    }

    pub const fn prompt_visible(self) -> bool {
        matches!(self, Self::Challenge)
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Idle => "IDLE",
            Self::Approach => "APPROACHING",
            Self::Challenge => "CHALLENGE",
            Self::Arrested => "ARRESTED",
            Self::Pursuit => "PURSUIT",
            Self::Hostile => "HOSTILE",
            Self::StoodDown => "STOOD DOWN",
        }
    }
}

/// Why an arrest attempt stopped.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PoliceCancelReason {
    /// Ran out of the challenge radius.
    Fled,
    /// Aimed a weapon at the officer at close range.
    AimedAtOfficer,
    /// Fired at the officer / police.
    AttackedOfficer,
    /// Wanted tier climbed past the low-heat path.
    HigherTier,
    /// Window expired but the player was no longer nearby or on the deck.
    OutOfContact,
}

impl PoliceCancelReason {
    pub const fn label(self) -> &'static str {
        match self {
            Self::Fled => "FLED",
            Self::AimedAtOfficer => "AIMED AT OFFICER",
            Self::AttackedOfficer => "ATTACKED OFFICER",
            Self::HigherTier => "WANTED ESCALATED",
            Self::OutOfContact => "BROKE CONTACT",
        }
    }
}

/// One host observability event. The host applies it; the rules keep no host
/// handles, so the same machine runs headless in tests.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PoliceContactEvent {
    /// Play/show the challenge line. Emitted exactly once per encounter.
    Challenged,
    /// Non-lethal arrest resolved. The host clears wanted heat, withdraws the
    /// response, shows `ARRESTED` and safe-respawns the player exactly once.
    Arrested { unit_id: u32 },
    /// The arrest attempt was cancelled; the host selects the named response.
    Cancelled(PoliceCancelReason),
    /// Heat cleared before contact: withdraw quietly.
    StoodDown,
}

/// What the host observed this step. Every field is host-local; nothing here is
/// replicated.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct PoliceContactInput {
    pub dt: f32,
    pub player_pos: [f32; 3],
    /// Lead officer position (the one officer this encounter ID owns).
    pub officer_pos: [f32; 3],
    /// The lead officer can see the player right now.
    pub line_of_sight: bool,
    /// Player is aiming at an officer at close range.
    pub aiming_at_officer: bool,
    /// Player fired at police since the last step.
    pub fired_at_officer: bool,
    /// Current wanted tier (drives the escalation cancel).
    pub tier: HeatTier,
    /// Current wanted stars (0 means the heat legitimately cleared).
    pub stars: u8,
    /// The dispatched unit has arrived and its crew is deployed.
    pub arrived: bool,
}

/// Per-step output. [`PoliceContactStep::challenge`] is `Some` only on the
/// transition, so the line is played once; the prompt stays visible while the
/// phase is [`PoliceContactPhase::Challenge`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PoliceContactStep {
    pub phase: PoliceContactPhase,
    pub challenge: Option<&'static str>,
    pub prompt_visible: bool,
    pub window_left: f32,
    pub event: Option<PoliceContactEvent>,
}

impl PoliceContactStep {
    const fn idle(phase: PoliceContactPhase, window_left: f32) -> Self {
        Self {
            phase,
            challenge: None,
            prompt_visible: phase.prompt_visible(),
            window_left,
            event: None,
        }
    }
}

/// One lead officer's low-heat encounter.
///
/// Deterministic and idempotent: it owns no clock of its own (the host passes
/// `dt`), resolves at most one arrest, emits the challenge once and never
/// restarts a terminal phase. `unit_id` ties it to the dispatch and its registry
/// hull so a tier change or a respawn cannot re-target another unit.
#[derive(Clone, Debug, PartialEq)]
pub struct PoliceEncounter {
    /// Dispatch this encounter belongs to.
    pub unit_id: u32,
    /// Host bot slot of the lead officer.
    pub officer: usize,
    pub phase: PoliceContactPhase,
    window_left: f32,
    arrests: u8,
    challenges: u8,
}

impl PoliceEncounter {
    pub fn new(unit_id: u32, officer: usize) -> Self {
        Self {
            unit_id,
            officer,
            phase: PoliceContactPhase::Idle,
            window_left: 0.0,
            arrests: 0,
            challenges: 0,
        }
    }

    pub fn arrests(&self) -> u8 {
        self.arrests
    }

    pub fn challenges(&self) -> u8 {
        self.challenges
    }

    pub fn window_left(&self) -> f32 {
        self.window_left
    }

    /// Prompt text to show while the challenge window is open.
    pub fn prompt(&self) -> Option<&'static str> {
        self.phase
            .prompt_visible()
            .then_some(GTA_POLICE_CHALLENGE_TEXT)
    }

    /// Heat cleared / unit withdrawn by the host: stand down without pinning
    /// heat and without restarting the encounter.
    pub fn stand_down(&mut self) {
        if !self.phase.is_terminal() {
            self.phase = PoliceContactPhase::StoodDown;
            self.window_left = 0.0;
        }
    }

    /// One fixed step. Idempotent in the terminal phases and in `dt <= 0`.
    pub fn step(&mut self, input: &PoliceContactInput) -> PoliceContactStep {
        if self.phase.is_terminal() || input.dt <= 0.0 {
            return PoliceContactStep::idle(self.phase, self.window_left);
        }
        // Heat legitimately cleared before/at contact: stand down, never pin it.
        if input.stars == 0 {
            if self.phase == PoliceContactPhase::Idle {
                return PoliceContactStep::idle(self.phase, self.window_left);
            }
            self.phase = PoliceContactPhase::StoodDown;
            self.window_left = 0.0;
            return PoliceContactStep {
                event: Some(PoliceContactEvent::StoodDown),
                ..PoliceContactStep::idle(self.phase, self.window_left)
            };
        }
        let dist = Vec3::from(input.player_pos).distance(Vec3::from(input.officer_pos));
        let same_level =
            (input.player_pos[1] - input.officer_pos[1]).abs() <= GTA_POLICE_SAME_LEVEL_M;
        // Escalation precedence: a deliberate attack outranks everything, then
        // aiming, then a wanted tier that no longer uses the low-heat path.
        let cancel = if input.fired_at_officer {
            Some(PoliceCancelReason::AttackedOfficer)
        } else if input.aiming_at_officer {
            Some(PoliceCancelReason::AimedAtOfficer)
        } else if !matches!(input.tier, HeatTier::PatrolInvestigate) {
            Some(PoliceCancelReason::HigherTier)
        } else {
            None
        };
        if let Some(reason) = cancel {
            self.phase = PoliceContactPhase::Hostile;
            self.window_left = 0.0;
            return PoliceContactStep {
                event: Some(PoliceContactEvent::Cancelled(reason)),
                ..PoliceContactStep::idle(self.phase, self.window_left)
            };
        }
        match self.phase {
            PoliceContactPhase::Idle => {
                self.phase = PoliceContactPhase::Approach;
                PoliceContactStep::idle(self.phase, self.window_left)
            }
            PoliceContactPhase::Approach => {
                // Speak only when the unit has arrived, is close, is visible and
                // is on the same reachable level.
                if input.arrived
                    && input.line_of_sight
                    && same_level
                    && dist <= GTA_POLICE_CHALLENGE_RANGE_M
                {
                    self.phase = PoliceContactPhase::Challenge;
                    self.window_left = GTA_POLICE_CHALLENGE_SECS;
                    self.challenges = self.challenges.saturating_add(1);
                    return PoliceContactStep {
                        phase: self.phase,
                        challenge: Some(GTA_POLICE_CHALLENGE_TEXT),
                        prompt_visible: true,
                        window_left: self.window_left,
                        event: Some(PoliceContactEvent::Challenged),
                    };
                }
                PoliceContactStep::idle(self.phase, self.window_left)
            }
            PoliceContactPhase::Challenge => {
                // Interrupted contact (wall, wrong deck) pauses the window
                // instead of silently restarting or punishing the player.
                if !input.line_of_sight {
                    return PoliceContactStep::idle(self.phase, self.window_left);
                }
                if dist > GTA_POLICE_FLIGHT_RADIUS_M || !same_level {
                    self.phase = PoliceContactPhase::Pursuit;
                    self.window_left = 0.0;
                    return PoliceContactStep {
                        event: Some(PoliceContactEvent::Cancelled(PoliceCancelReason::Fled)),
                        ..PoliceContactStep::idle(self.phase, self.window_left)
                    };
                }
                self.window_left = (self.window_left - input.dt).max(0.0);
                if self.window_left > 0.0 {
                    return PoliceContactStep::idle(self.phase, self.window_left);
                }
                if dist <= GTA_POLICE_CHALLENGE_RANGE_M {
                    self.phase = PoliceContactPhase::Arrested;
                    self.window_left = 0.0;
                    self.arrests = self.arrests.saturating_add(1);
                    return PoliceContactStep {
                        event: Some(PoliceContactEvent::Arrested {
                            unit_id: self.unit_id,
                        }),
                        ..PoliceContactStep::idle(self.phase, self.window_left)
                    };
                }
                self.phase = PoliceContactPhase::Pursuit;
                self.window_left = 0.0;
                PoliceContactStep {
                    event: Some(PoliceContactEvent::Cancelled(
                        PoliceCancelReason::OutOfContact,
                    )),
                    ..PoliceContactStep::idle(self.phase, self.window_left)
                }
            }
            // Terminal or pursuit phases keep their state; pursuit is resolved
            // by the host's hostile/pursuit response, not restarted.
            PoliceContactPhase::Pursuit
            | PoliceContactPhase::Arrested
            | PoliceContactPhase::Hostile
            | PoliceContactPhase::StoodDown => {
                PoliceContactStep::idle(self.phase, self.window_left)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::modes::GtaState;

    /// Fixed step used by every deterministic lifecycle test.
    const DT: f32 = 1.0 / 128.0;

    /// Player standing on the South Cross Avenue carriageway, far enough from
    /// every response entry that the unit has to actually drive in.
    fn player() -> [f32; 3] {
        [0.0, 0.1, -14.0]
    }

    /// One host observation, i.e. what `main.rs` would gather per fixed step.
    #[derive(Clone, Copy)]
    struct Contact {
        player: [f32; 3],
        officer: [f32; 3],
        arrived: bool,
        los: bool,
        aiming: bool,
        firing: bool,
    }

    impl Contact {
        fn new(player: [f32; 3], officer: [f32; 3]) -> Self {
            Self {
                player,
                officer,
                arrived: true,
                los: true,
                aiming: false,
                firing: false,
            }
        }
    }

    /// Minimal host: applies exactly the W1 integration hooks (challenge line,
    /// `on_arrest` + one safe respawn, cancellation routing) so the tests cover
    /// the host contract rather than only the state enum.
    #[derive(Default)]
    struct HostLog {
        challenge: Option<&'static str>,
        arrests: u32,
        safe_respawns: u32,
        hostile_secs: f32,
        cancelled: Vec<PoliceCancelReason>,
        stood_down: u32,
        arrests_seen_while_wanted: Vec<u8>,
    }

    impl HostLog {
        /// Rounds the hostile response would have put into the player at the
        /// scripted 2 Hz cadence (zero anywhere else).
        fn shots_at_player(&self) -> u32 {
            (self.hostile_secs * 2.0) as u32
        }

        fn apply(&mut self, step: &PoliceContactStep, gta: &mut GtaState) {
            if let Some(text) = step.challenge {
                assert_eq!(text, GTA_POLICE_CHALLENGE_TEXT);
                self.challenge = Some(text);
            }
            match step.event {
                Some(PoliceContactEvent::Arrested { .. }) => {
                    self.arrests += 1;
                    self.arrests_seen_while_wanted.push(gta.wanted.stars());
                    // Integration hook: clear heat through the rules, then the
                    // host safe-respawns exactly once in this handler.
                    let _ = gta.on_arrest();
                    self.safe_respawns += 1;
                }
                Some(PoliceContactEvent::Cancelled(reason)) => self.cancelled.push(reason),
                Some(PoliceContactEvent::StoodDown) => self.stood_down += 1,
                Some(PoliceContactEvent::Challenged) | None => {}
            }
            if step.phase == PoliceContactPhase::Hostile {
                self.hostile_secs += DT;
            }
        }
    }

    fn step_mut(
        encounter: &mut PoliceEncounter,
        gta: &mut GtaState,
        host: &mut HostLog,
        contact: Contact,
    ) -> PoliceContactStep {
        let input = PoliceContactInput {
            dt: DT,
            player_pos: contact.player,
            officer_pos: contact.officer,
            line_of_sight: contact.los,
            aiming_at_officer: contact.aiming,
            fired_at_officer: contact.firing,
            tier: gta.wanted.tier(),
            stars: gta.wanted.stars(),
            arrived: contact.arrived,
        };
        let out = encounter.step(&input);
        host.apply(&out, gta);
        out
    }

    /// Drives an encounter to the challenge phase and returns the step.
    fn reach_challenge(
        encounter: &mut PoliceEncounter,
        gta: &mut GtaState,
        host: &mut HostLog,
    ) -> PoliceContactStep {
        let player = [0.0, 0.1, 0.0];
        let officer = [0.0, 0.1, -3.0];
        let far = [0.0, 0.1, -12.0];
        // Approach from outside speaking range first.
        let mut out = step_mut(encounter, gta, host, Contact::new(player, far));
        assert_eq!(out.phase, PoliceContactPhase::Approach);
        assert_eq!(out.challenge, None);
        out = step_mut(encounter, gta, host, Contact::new(player, officer));
        assert_eq!(out.phase, PoliceContactPhase::Challenge);
        assert_eq!(out.challenge, Some(GTA_POLICE_CHALLENGE_TEXT));
        assert_eq!(out.event, Some(PoliceContactEvent::Challenged));
        out
    }

    #[test]
    fn challenge_text_is_exact() {
        assert_eq!(
            GTA_POLICE_CHALLENGE_TEXT,
            "POLICE: Stop here and lower your weapon"
        );
        assert_eq!(GTA_POLICE_CHALLENGE_SECS, 4.0);
    }

    #[test]
    fn one_star_police_approach_challenge_and_arrest_without_damage() {
        let mut gta = GtaState::new();
        gta.wanted.set_stars(1);
        let mut encounter = PoliceEncounter::new(7, 2);
        let mut host = HostLog::default();
        let player = [0.0, 0.1, 0.0];
        let officer = [0.0, 0.1, -3.0];
        let far = [0.0, 0.1, -12.0];

        // The unit is still driving: no challenge, no shots, non-lethal.
        let out = step_mut(
            &mut encounter,
            &mut gta,
            &mut host,
            Contact {
                arrived: false,
                ..Contact::new(player, far)
            },
        );
        assert_eq!(out.phase, PoliceContactPhase::Approach);
        assert!(out.phase.holds_fire());

        reach_challenge(&mut encounter, &mut gta, &mut host);
        assert_eq!(host.challenge, Some(GTA_POLICE_CHALLENGE_TEXT));
        assert_eq!(encounter.challenges(), 1);

        // A second step must not repeat the line or restart the window.
        let out = step_mut(
            &mut encounter,
            &mut gta,
            &mut host,
            Contact::new(player, officer),
        );
        assert_eq!(out.challenge, None);
        assert!(out.window_left < GTA_POLICE_CHALLENGE_SECS);

        // Stay compliant for the whole window: exactly one arrest, zero shots.
        let mut arrested = None;
        for _ in 0..600 {
            let out = step_mut(
                &mut encounter,
                &mut gta,
                &mut host,
                Contact::new(player, officer),
            );
            if out.event.is_some() {
                arrested = out.event;
                break;
            }
        }
        assert_eq!(arrested, Some(PoliceContactEvent::Arrested { unit_id: 7 }));
        assert_eq!(host.arrests, 1);
        assert_eq!(host.safe_respawns, 1);
        assert_eq!(host.arrests_seen_while_wanted, vec![1]);
        assert_eq!(host.shots_at_player(), 0);
        assert_eq!(encounter.phase, PoliceContactPhase::Arrested);
        // The arrest cleared wanted heat (host hook) and cannot resolve twice.
        assert_eq!(gta.wanted.stars(), 0);
        for _ in 0..64 {
            let out = step_mut(
                &mut encounter,
                &mut gta,
                &mut host,
                Contact::new(player, officer),
            );
            assert_eq!(out.event, None);
        }
        assert_eq!(host.arrests, 1);
        assert_eq!(host.safe_respawns, 1);
    }

    #[test]
    fn arrest_clears_wanted_and_uses_safe_respawn_once() {
        let mut gta = GtaState::new();
        gta.wanted.set_stars(1);
        gta.cash = 3_300;
        let mut encounter = PoliceEncounter::new(77, 1);
        let mut host = HostLog::default();
        reach_challenge(&mut encounter, &mut gta, &mut host);
        let player = [0.0, 0.1, 0.0];
        let officer = [0.0, 0.1, -3.0];
        for _ in 0..600 {
            if step_mut(
                &mut encounter,
                &mut gta,
                &mut host,
                Contact::new(player, officer),
            )
            .event
            .is_some()
            {
                break;
            }
        }
        assert_eq!(host.arrests, 1);
        assert_eq!(host.safe_respawns, 1);
        assert_eq!(gta.wanted.stars(), 0, "the arrest clears wanted heat");
        assert_eq!(gta.cash, 3_300, "the arrest takes no cash");
        // The terminal phase can never respawn the player a second time.
        for _ in 0..256 {
            step_mut(
                &mut encounter,
                &mut gta,
                &mut host,
                Contact::new(player, officer),
            );
        }
        assert_eq!(host.safe_respawns, 1);
        assert_eq!(host.arrests, 1);
        assert_eq!(gta.cash, 3_300);
    }

    #[test]
    fn player_flight_or_attack_cancels_arrest_and_escalates_response() {
        let player = [0.0, 0.1, 0.0];
        let officer = [0.0, 0.1, -3.0];

        // Flight: a pursuit, not a firefight.
        let mut gta = GtaState::new();
        gta.wanted.set_stars(1);
        let mut encounter = PoliceEncounter::new(3, 0);
        let mut host = HostLog::default();
        reach_challenge(&mut encounter, &mut gta, &mut host);
        let out = step_mut(
            &mut encounter,
            &mut gta,
            &mut host,
            Contact::new([22.0, 0.1, 0.0], officer),
        );
        assert_eq!(out.phase, PoliceContactPhase::Pursuit);
        assert_eq!(
            out.event,
            Some(PoliceContactEvent::Cancelled(PoliceCancelReason::Fled))
        );
        for _ in 0..256 {
            step_mut(
                &mut encounter,
                &mut gta,
                &mut host,
                Contact::new([22.0, 0.1, 0.0], officer),
            );
        }
        assert_eq!(host.arrests, 0);
        assert_eq!(host.shots_at_player(), 0, "flight alone must not shoot");

        // Attack: the existing hostile response.
        let mut gta = GtaState::new();
        gta.wanted.set_stars(1);
        let mut encounter = PoliceEncounter::new(4, 0);
        let mut host = HostLog::default();
        reach_challenge(&mut encounter, &mut gta, &mut host);
        let out = step_mut(
            &mut encounter,
            &mut gta,
            &mut host,
            Contact {
                firing: true,
                ..Contact::new(player, officer)
            },
        );
        assert_eq!(out.phase, PoliceContactPhase::Hostile);
        assert_eq!(
            out.event,
            Some(PoliceContactEvent::Cancelled(
                PoliceCancelReason::AttackedOfficer
            ))
        );
        for _ in 0..512 {
            step_mut(
                &mut encounter,
                &mut gta,
                &mut host,
                Contact::new(player, officer),
            );
        }
        assert_eq!(host.arrests, 0, "an attacker is not arrested");
        assert!(host.shots_at_player() > 0, "the hostile response engages");

        // Aiming at the officer at close range also cancels.
        let mut gta = GtaState::new();
        gta.wanted.set_stars(1);
        let mut encounter = PoliceEncounter::new(5, 0);
        let mut host = HostLog::default();
        reach_challenge(&mut encounter, &mut gta, &mut host);
        let out = step_mut(
            &mut encounter,
            &mut gta,
            &mut host,
            Contact {
                aiming: true,
                ..Contact::new(player, officer)
            },
        );
        assert_eq!(
            out.event,
            Some(PoliceContactEvent::Cancelled(
                PoliceCancelReason::AimedAtOfficer
            ))
        );
        assert_eq!(out.phase, PoliceContactPhase::Hostile);

        // A higher wanted tier abandons the low-heat path entirely.
        let mut gta = GtaState::new();
        gta.wanted.set_stars(1);
        let mut encounter = PoliceEncounter::new(6, 0);
        let mut host = HostLog::default();
        reach_challenge(&mut encounter, &mut gta, &mut host);
        gta.wanted.set_stars(3);
        let out = step_mut(
            &mut encounter,
            &mut gta,
            &mut host,
            Contact::new(player, officer),
        );
        assert_eq!(
            out.event,
            Some(PoliceContactEvent::Cancelled(
                PoliceCancelReason::HigherTier
            ))
        );
        assert_eq!(out.phase, PoliceContactPhase::Hostile);
        assert_eq!(host.arrests, 0);
    }

    #[test]
    fn heat_cleared_before_contact_stands_down_without_pinning_heat() {
        let mut gta = GtaState::new();
        gta.wanted.set_stars(1);
        let mut encounter = PoliceEncounter::new(9, 1);
        let mut host = HostLog::default();
        let player = [0.0, 0.1, 0.0];
        let officer = [0.0, 0.1, -12.0];
        step_mut(
            &mut encounter,
            &mut gta,
            &mut host,
            Contact::new(player, officer),
        );
        assert_eq!(encounter.phase, PoliceContactPhase::Approach);
        // Heat decays to zero while the unit is still rolling up.
        gta.wanted.clear_heat();
        let out = step_mut(
            &mut encounter,
            &mut gta,
            &mut host,
            Contact::new(player, officer),
        );
        assert_eq!(out.phase, PoliceContactPhase::StoodDown);
        assert_eq!(out.event, Some(PoliceContactEvent::StoodDown));
        assert_eq!(host.stood_down, 1);
        // The encounter does not restart itself and heat stays at zero.
        for _ in 0..64 {
            let out = step_mut(
                &mut encounter,
                &mut gta,
                &mut host,
                Contact::new(player, officer),
            );
            assert_eq!(out.event, None);
            assert_eq!(out.phase, PoliceContactPhase::StoodDown);
        }
        assert_eq!(gta.wanted.stars(), 0);
        assert_eq!(host.arrests, 0);
    }

    #[test]
    fn challenge_waits_for_line_of_sight_and_the_same_deck() {
        let mut gta = GtaState::new();
        gta.wanted.set_stars(1);
        let mut encounter = PoliceEncounter::new(11, 0);
        let mut host = HostLog::default();
        let player = [0.0, 0.1, 0.0];
        let close = [0.0, 0.1, -3.0];

        // Behind a wall: still approaching, no line played.
        let out = step_mut(
            &mut encounter,
            &mut gta,
            &mut host,
            Contact {
                los: false,
                ..Contact::new(player, close)
            },
        );
        assert_eq!(out.phase, PoliceContactPhase::Approach);
        assert_eq!(out.challenge, None);

        // Officer on the Mid-Levels deck above the player: wrong level.
        let out = step_mut(
            &mut encounter,
            &mut gta,
            &mut host,
            Contact::new(player, [0.0, 5.0, -3.0]),
        );
        assert_eq!(out.phase, PoliceContactPhase::Approach);
        assert_eq!(out.challenge, None);

        // Correct level and sight: the challenge plays once.
        let out = step_mut(
            &mut encounter,
            &mut gta,
            &mut host,
            Contact::new(player, close),
        );
        assert_eq!(out.phase, PoliceContactPhase::Challenge);
        assert_eq!(out.challenge, Some(GTA_POLICE_CHALLENGE_TEXT));

        // Losing sight mid-window pauses the window instead of restarting it.
        for _ in 0..64 {
            step_mut(
                &mut encounter,
                &mut gta,
                &mut host,
                Contact::new(player, close),
            );
        }
        let before = encounter.window_left();
        for _ in 0..128 {
            step_mut(
                &mut encounter,
                &mut gta,
                &mut host,
                Contact {
                    los: false,
                    ..Contact::new(player, close)
                },
            );
        }
        assert!((encounter.window_left() - before).abs() < 1e-6);
        assert_eq!(encounter.challenges(), 1);
        // Contact restored: the arrest still resolves once.
        let mut arrested = false;
        for _ in 0..600 {
            let out = step_mut(
                &mut encounter,
                &mut gta,
                &mut host,
                Contact::new(player, close),
            );
            arrested |= matches!(out.event, Some(PoliceContactEvent::Arrested { .. }));
        }
        assert!(arrested);
        assert_eq!(host.arrests, 1);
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
