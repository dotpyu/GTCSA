//! Versioned lobby wire protocol shared with `workers/gtcsa-sfu`.
//!
//! Protocol v2 adds an immutable room mode (`GUNRACE` / `COOP_SIEGE`, with
//! `DEATHMATCH` kept as the legacy default) and a generic `mode_state`
//! broadcast channel. The channel only transports state snapshots: all
//! gameplay rules stay in the `GTCSA` crate.
//!
//! Protocol v3 adds the 1-4 player extraction raid room (`RAID`), a
//! server-anchored 25 minute raid clock, extraction point / signal smoke
//! snapshots, teammate-recoverable death drops and a durable stash channel
//! backed by Durable Object SQLite. Everything is additive: v2 clients keep
//! the v2 surface and never see v3 frames.
//!
//! v0.2.2 GTA compatibility notes (still protocol v3, purely additive):
//!
//! * [`GameMode::Gta`] is a new member of the shared mode enum with wire id
//!   `GTA` ([`GTA_MODE_ID`]). Parsing is case-insensitive, so the lowercase
//!   `gta` CLI id round-trips too.
//! * [`GtaNetState`] is carried either inside `mode_state.data.gta` or on the
//!   [`GTA_STATE_CHANNEL`] stream. Both payloads are optional and
//!   self-describing: a v3 peer that predates GTA keeps every existing mode id
//!   working and preserves an undecodable payload as [`ModeStateData::Raw`].
//! * The Worker accepts the `GTA` room id for protocol-3 peers only; v2 peers
//!   get HTTP 400/409 and keep every existing room id working.
//!
//! v0.2.3 character customization and drivable vehicles (still protocol v3,
//! purely additive):
//!
//! * [`CharacterAppearanceNet`] is a fixed 10 byte mirror of the `GTCSA`
//!   crate's `CharacterAppearance`. The gameplay type stays in `GTCSA`;
//!   `engine_core` only knows the byte layout so it never depends on gameplay.
//! * [`NetVehicleState`] is an optional `vehicle` field on the per-frame
//!   player `state` message. Every field is `#[serde(default)]` and the whole
//!   payload is transported as `Option<NetVehicleState>`, so a peer that
//!   predates v0.2.3 simply keeps sending and reading frames without it.
//! * [`PeerPresenceNet`] is the `peer_join` / `char_select` payload carrying the
//!   optional appearance mirror. The Worker validates both additions, relays
//!   them and never simulates them.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

/// Protocol version spoken by this client build.
pub const PROTOCOL_VERSION: u16 = 3;

/// Single mode enum shared by the gameplay rules, the local HUD and the SFU
/// wire protocol. The gameplay crate owns the rules; this crate owns the
/// identity so no crate has to redefine it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum GameMode {
    /// Classic single-player bomb defusal.
    BombDefusal,
    /// Free-for-all deathmatch (the legacy v1 room mode, wire id `DEATHMATCH`).
    FreeForAll,
    /// Single-player PvE bounty contract.
    Hunt,
    /// Free-for-all gun progression race, 2-8 players.
    GunRace,
    /// Two-to-four player PvE siege with a shared core.
    CoopSiege,
    /// v0.2.2 open-city GTA loop: wanted heat, fixer contracts and street
    /// events. Protocol v3 additive; see the module compatibility notes.
    Gta,
}

impl GameMode {
    pub const ALL: [GameMode; 6] = [
        GameMode::BombDefusal,
        GameMode::FreeForAll,
        GameMode::Hunt,
        GameMode::GunRace,
        GameMode::CoopSiege,
        GameMode::Gta,
    ];

    /// Lowercase CLI id (`--mode`).
    pub const fn id(self) -> &'static str {
        match self {
            Self::BombDefusal => "bomb",
            Self::FreeForAll => "ffa",
            Self::Hunt => "hunt",
            Self::GunRace => "gunrace",
            Self::CoopSiege => "siege",
            Self::Gta => "gta",
        }
    }

    /// Long uppercase name for menus and the status banner.
    pub const fn display_name(self) -> &'static str {
        match self {
            Self::BombDefusal => "BOMB DEFUSAL",
            Self::FreeForAll => "FREE FOR ALL",
            Self::Hunt => "HUNT",
            Self::GunRace => "GUNRACE",
            Self::CoopSiege => "COOP SIEGE",
            Self::Gta => "GTA: OPEN CITY",
        }
    }

    /// Short uppercase label used by the HUD.
    pub const fn label(self) -> &'static str {
        match self {
            Self::BombDefusal => "BOMB DEFUSAL",
            Self::FreeForAll => "DEATHMATCH",
            Self::Hunt => "HUNT",
            Self::GunRace => "GUN RACE",
            Self::CoopSiege => "COOP SIEGE",
            Self::Gta => "GTA",
        }
    }

    pub fn from_id(id: &str) -> Option<Self> {
        match id.trim().to_ascii_lowercase().replace('-', "_").as_str() {
            "bomb" | "bomb_defusal" | "defusal" | "classic" => Some(Self::BombDefusal),
            "ffa" | "free_for_all" | "dm" | "deathmatch" => Some(Self::FreeForAll),
            "hunt" | "pve" => Some(Self::Hunt),
            "gunrace" | "gun_race" | "gg" | "gungame" => Some(Self::GunRace),
            "siege" | "coop_siege" | "coop" => Some(Self::CoopSiege),
            "gta" | "open_city" | "opencity" => Some(Self::Gta),
            _ => None,
        }
    }

    /// Uppercase room mode id used on the wire (`mode` query param / `mode.id`).
    pub fn as_wire(self) -> &'static str {
        match self {
            Self::BombDefusal => "BOMB_DEFUSAL",
            Self::FreeForAll => "DEATHMATCH",
            Self::Hunt => "HUNT",
            Self::GunRace => "GUNRACE",
            Self::CoopSiege => "COOP_SIEGE",
            Self::Gta => GTA_MODE_ID,
        }
    }

    pub fn from_wire(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_uppercase().as_str() {
            "DEATHMATCH" | "FFA" | "FREE_FOR_ALL" => Some(Self::FreeForAll),
            "GUNRACE" | "GUN_RACE" => Some(Self::GunRace),
            "COOP_SIEGE" | "SIEGE" => Some(Self::CoopSiege),
            "HUNT" => Some(Self::Hunt),
            "BOMB_DEFUSAL" | "BOMB" => Some(Self::BombDefusal),
            "GTA" | "OPEN_CITY" => Some(Self::Gta),
            _ => None,
        }
    }

    pub const fn is_single_player(self) -> bool {
        matches!(self, Self::BombDefusal | Self::Hunt | Self::Gta)
    }

    pub const fn is_pve(self) -> bool {
        matches!(self, Self::Hunt | Self::CoopSiege | Self::Gta)
    }

    pub const fn min_players(self) -> usize {
        match self {
            Self::BombDefusal | Self::Hunt | Self::Gta => 1,
            Self::FreeForAll | Self::GunRace | Self::CoopSiege => 2,
        }
    }

    pub const fn max_players(self) -> usize {
        match self {
            Self::BombDefusal | Self::FreeForAll => 16,
            Self::Hunt => 1,
            Self::GunRace => 8,
            Self::CoopSiege => 4,
            // The SFU GTA room is 1-4 players; each client runs its own city
            // sandbox and shares wallet/heat through `gta_state`.
            Self::Gta => 4,
        }
    }

    pub fn supports_player_count(self, players: usize) -> bool {
        (self.min_players()..=self.max_players()).contains(&players)
    }
}

/// Room mode descriptor broadcast in `welcome.mode` (protocol >= 2).
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ModeConfig {
    pub id: String,
    pub label: String,
    pub team_mode: String,
    pub pve: bool,
    pub min_players: u32,
    pub max_players: u32,
    #[serde(default)]
    pub player_count: u32,
}

impl ModeConfig {
    pub fn game_mode(&self) -> Option<GameMode> {
        GameMode::from_wire(&self.id)
    }
}

/// Per-player GUNRACE progression carried inside `mode_state.data.gunrace`.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct GunRacePlayerNet {
    /// Current weapon tier index (0-based; rules live in the gameplay crate).
    pub tier: u32,
    #[serde(default)]
    pub kills: u32,
    /// Set once this player cleared the last tier.
    #[serde(default)]
    pub finished: bool,
}

/// GUNRACE mode snapshot: weapon tier + kill progress keyed by network id.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct GunRaceNetState {
    #[serde(default)]
    pub players: BTreeMap<u32, GunRacePlayerNet>,
}

/// A player waiting for a revive inside `mode_state.data.coop_siege`.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct DownedPlayer {
    pub id: u32,
    #[serde(default)]
    pub bleed_out: f32,
    #[serde(default)]
    pub rescue_progress: f32,
}

/// COOP_SIEGE mode snapshot: shared core, wave progress and downed players.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct CoopSiegeNetState {
    pub core_hp: f32,
    #[serde(default)]
    pub core_hp_max: f32,
    #[serde(default)]
    pub wave: u32,
    #[serde(default)]
    pub wave_total: u32,
    /// Free-form wave phase label owned by the gameplay crate (e.g. "combat").
    #[serde(default)]
    pub phase: String,
    #[serde(default)]
    pub downed: Vec<DownedPlayer>,
}

/// Opaque mode payload. Unknown namespaces round-trip through [`ModeStateData::Raw`]
/// so newer gameplay payloads do not break older clients.
#[derive(Clone, Debug)]
pub enum ModeStateData {
    GunRace(GunRaceNetState),
    CoopSiege(CoopSiegeNetState),
    Gta(GtaNetState),
    Raw(serde_json::Value),
}

impl ModeStateData {
    /// Namespaced payload object placed in `mode_state.data`.
    pub fn to_wire(&self) -> serde_json::Value {
        match self {
            Self::GunRace(state) => serde_json::json!({ "gunrace": state }),
            Self::CoopSiege(state) => serde_json::json!({ "coop_siege": state }),
            Self::Gta(state) => serde_json::json!({ "gta": state }),
            Self::Raw(value) => value.clone(),
        }
    }

    /// Parse a `mode_state.data` object, keeping unknown payloads as [`Self::Raw`].
    pub fn from_wire(value: &serde_json::Value) -> Self {
        if let Some(gunrace) = value.get("gunrace") {
            if let Ok(state) = serde_json::from_value::<GunRaceNetState>(gunrace.clone()) {
                return Self::GunRace(state);
            }
        }
        if let Some(siege) = value.get("coop_siege") {
            if let Ok(state) = serde_json::from_value::<CoopSiegeNetState>(siege.clone()) {
                return Self::CoopSiege(state);
            }
        }
        if let Some(gta) = value.get("gta") {
            if let Ok(state) = serde_json::from_value::<GtaNetState>(gta.clone()) {
                return Self::Gta(state);
            }
        }
        Self::Raw(value.clone())
    }

    pub fn gunrace(&self) -> Option<&GunRaceNetState> {
        match self {
            Self::GunRace(state) => Some(state),
            _ => None,
        }
    }

    pub fn coop_siege(&self) -> Option<&CoopSiegeNetState> {
        match self {
            Self::CoopSiege(state) => Some(state),
            _ => None,
        }
    }

    /// Open-city payload, present only on GTA frames.
    pub fn gta(&self) -> Option<&GtaNetState> {
        match self {
            Self::Gta(state) => Some(state),
            _ => None,
        }
    }
}

/// Latest authoritative-by-sequence `mode_state` snapshot for the room.
#[derive(Clone, Debug)]
pub struct ModeStateSnapshot {
    /// Monotonic per-room sequence assigned by the Worker.
    pub seq: u64,
    pub mode: String,
    pub source_id: u32,
    pub source_name: String,
    pub data: ModeStateData,
}

// ---------------------------------------------------------------------------
// Protocol 3: extraction raid room, extraction points and durable stash.
// ---------------------------------------------------------------------------

/// Wire id of the v3 extraction raid room.
///
/// `RAID` is deliberately not a [`GameMode`]: the room lifecycle, clock and
/// persistence live in the SFU, while the raid rules themselves are contributed
/// by the gameplay crate. Keeping the ids apart lets both evolve independently.
pub const RAID_MODE_ID: &str = "RAID";

/// Server-anchored raid length: 25 minutes.
pub const RAID_DURATION_SECS: u32 = 25 * 60;

/// Canonical extraction points: `(wire id, HUD label)`.
pub const RAID_EXTRACTIONS: [(&str, &str); 3] = [
    ("MID_LEVELS_HELIPAD", "MID-LEVELS HELIPAD"),
    ("STAR_FERRY_PIER_TUNNEL", "STAR FERRY PIER TUNNEL"),
    ("MTR_EMERGENCY_EXIT", "MTR EMERGENCY EXIT"),
];

/// Raid phase labels understood by the wire. Gameplay owns the transitions.
pub mod raid_phase {
    pub const PREPARING: &str = "preparing";
    pub const LIVE: &str = "live";
    pub const EXTRACTED: &str = "extracted";
    pub const FAILED: &str = "failed";
}

/// Room mode requested when connecting. v3 adds [`RoomMode::Raid`] and the
/// v0.2.2 open-city [`RoomMode::Gta`] next to the protocol-2 [`GameMode`] rooms.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum RoomMode {
    Game(GameMode),
    Raid,
    /// v0.2.2 open-city free-roam room (`GTA`, protocol 3 only).
    Gta,
}

impl RoomMode {
    /// Uppercase room id used by the `mode` query parameter.
    pub fn as_wire(self) -> &'static str {
        match self {
            Self::Game(mode) => mode.as_wire(),
            Self::Raid => RAID_MODE_ID,
            Self::Gta => GTA_MODE_ID,
        }
    }

    pub fn from_wire(raw: &str) -> Option<Self> {
        let up = raw.trim();
        if up.eq_ignore_ascii_case(RAID_MODE_ID) {
            Some(Self::Raid)
        } else if up.eq_ignore_ascii_case(GTA_MODE_ID) {
            Some(Self::Gta)
        } else {
            GameMode::from_wire(raw).map(Self::Game)
        }
    }

    /// Gameplay mode for classic/GTA rooms; `None` for the raid room.
    pub const fn game_mode(self) -> Option<GameMode> {
        match self {
            Self::Game(mode) => Some(mode),
            Self::Gta => Some(GameMode::Gta),
            Self::Raid => None,
        }
    }
}

impl From<GameMode> for RoomMode {
    fn from(mode: GameMode) -> Self {
        if mode == GameMode::Gta {
            Self::Gta
        } else {
            Self::Game(mode)
        }
    }
}

/// Extraction point lifecycle. `Unknown` keeps newer server states readable.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ExtractionState {
    #[default]
    Locked,
    Open,
    Closing,
    Closed,
    Unknown,
}

impl ExtractionState {
    pub const fn as_wire(self) -> &'static str {
        match self {
            Self::Locked => "locked",
            Self::Open => "open",
            Self::Closing => "closing",
            Self::Closed => "closed",
            Self::Unknown => "unknown",
        }
    }

    pub fn from_wire(raw: &str) -> Self {
        match raw.trim().to_ascii_lowercase().as_str() {
            "locked" => Self::Locked,
            "open" => Self::Open,
            "closing" => Self::Closing,
            "closed" => Self::Closed,
            _ => Self::Unknown,
        }
    }

    /// Whether a squad can still extract through the point.
    pub const fn is_usable(self) -> bool {
        matches!(self, Self::Open | Self::Closing)
    }
}

/// One dynamic extraction point inside `raid_state.data.extractions`.
///
/// `state` stays a string on the wire so a newer Worker can add states without
/// breaking older clients; use [`Self::state_kind`] for the typed view.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ExtractionPointNet {
    /// Stable id from [`RAID_EXTRACTIONS`].
    pub id: String,
    #[serde(default)]
    pub label: String,
    #[serde(default)]
    pub state: String,
    /// Seconds until this point changes state (0 when not counting down).
    #[serde(default)]
    pub countdown: f32,
    /// Signal smoke deployed at the point.
    #[serde(default)]
    pub signal_smoke: bool,
    /// Free-form smoke color label owned by gameplay (e.g. "green").
    #[serde(default)]
    pub smoke_color: String,
}

impl ExtractionPointNet {
    pub fn new(id: impl Into<String>, label: impl Into<String>) -> Self {
        Self {
            id: id.into(),
            label: label.into(),
            state: ExtractionState::Locked.as_wire().to_string(),
            countdown: 0.0,
            signal_smoke: false,
            smoke_color: String::new(),
        }
    }

    pub fn state_kind(&self) -> ExtractionState {
        ExtractionState::from_wire(&self.state)
    }

    pub fn set_state(&mut self, state: ExtractionState) {
        self.state = state.as_wire().to_string();
    }
}

/// The three canonical points with their initial locked state.
pub fn canonical_extractions() -> Vec<ExtractionPointNet> {
    RAID_EXTRACTIONS
        .iter()
        .map(|(id, label)| ExtractionPointNet::new(*id, *label))
        .collect()
}

/// A stash/raid item. `qty` defaults to 1 so gameplay payloads stay terse.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct StashItemNet {
    /// Stable item id owned by gameplay / the weapon table.
    pub id: String,
    #[serde(default)]
    pub name: String,
    #[serde(default = "default_item_qty")]
    pub qty: u32,
    #[serde(default)]
    pub value: u32,
}

const fn default_item_qty() -> u32 {
    1
}

/// A death drop left in the raid. Teammates recover it by claiming the drop;
/// the gameplay crate decides when a claim is legal, the SFU only syncs it.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct RaidDropNet {
    /// Room-scoped drop id.
    pub id: u32,
    /// Player that died and dropped the crate.
    pub owner_id: u32,
    #[serde(default)]
    pub owner_name: String,
    #[serde(default)]
    pub pos: [f32; 3],
    #[serde(default)]
    pub credits: u32,
    #[serde(default)]
    pub items: Vec<StashItemNet>,
    /// Set by the teammate that recovered the drop.
    #[serde(default)]
    pub claimed_by: Option<u32>,
}

/// Full raid snapshot published through the `raid_state` channel.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct RaidNetState {
    /// Seconds left on the 25 minute clock (kept in sync with the session).
    #[serde(default)]
    pub time_left: f32,
    /// One of [`raid_phase`].
    #[serde(default)]
    pub phase: String,
    #[serde(default)]
    pub extractions: Vec<ExtractionPointNet>,
    #[serde(default)]
    pub drops: Vec<RaidDropNet>,
}

impl RaidNetState {
    pub fn extraction(&self, id: &str) -> Option<&ExtractionPointNet> {
        self.extractions.iter().find(|point| point.id == id)
    }

    pub fn extraction_mut(&mut self, id: &str) -> Option<&mut ExtractionPointNet> {
        self.extractions.iter_mut().find(|point| point.id == id)
    }

    /// Drops that stay lootable (nobody recovered them yet).
    pub fn recoverable_drops(&self) -> impl Iterator<Item = &RaidDropNet> {
        self.drops.iter().filter(|drop| drop.claimed_by.is_none())
    }
}

/// Latest authoritative-by-sequence `raid_state` snapshot for the room.
#[derive(Clone, Debug, PartialEq)]
pub struct RaidStateSnapshot {
    pub seq: u64,
    pub source_id: u32,
    pub source_name: String,
    /// Server timestamp in unix milliseconds.
    pub ts: u64,
    pub state: RaidNetState,
}

/// Server-anchored raid session. Clients derive the shared clock from
/// `ends_at - server_time`, so a late joiner sees the same countdown.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct RaidSessionNet {
    pub raid_id: String,
    /// Unix ms when the raid started.
    pub started_at: u64,
    /// Unix ms when the raid auto-fails.
    pub ends_at: u64,
    #[serde(default)]
    pub duration_secs: u32,
    /// Server clock at the time this frame was produced.
    #[serde(default)]
    pub server_time: u64,
}

impl RaidSessionNet {
    /// Countdown in seconds, clamped at zero.
    pub fn time_left_secs(&self, now_ms: u64) -> f32 {
        self.ends_at.saturating_sub(now_ms) as f32 / 1000.0
    }

    pub fn elapsed_secs(&self, now_ms: u64) -> f32 {
        now_ms.saturating_sub(self.started_at) as f32 / 1000.0
    }

    pub fn is_expired(&self, now_ms: u64) -> bool {
        now_ms >= self.ends_at
    }
}

/// Durable player stash persisted by the Worker's SQLite-backed Durable Object.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct StashNet {
    #[serde(default)]
    pub player_id: String,
    #[serde(default)]
    pub credits: u64,
    /// Optimistic-concurrency revision; bumped on every server-side write.
    #[serde(default)]
    pub revision: u64,
    #[serde(default)]
    pub items: Vec<StashItemNet>,
    /// Equipped loadout slots (item ids), persisted with the stash.
    #[serde(default)]
    pub equipped: Vec<String>,
    /// Server timestamp of the last write.
    #[serde(default)]
    pub updated_at: u64,
}

impl StashNet {
    /// Sum of `value * qty` over all stored items.
    pub fn items_value(&self) -> u64 {
        self.items
            .iter()
            .map(|item| u64::from(item.value) * u64::from(item.qty))
            .sum()
    }

    pub fn item(&self, id: &str) -> Option<&StashItemNet> {
        self.items.iter().find(|item| item.id == id)
    }
}

// ---------------------------------------------------------------------------
// v0.2.2 GTA open city: wanted heat, fixer contracts and street events.
// ---------------------------------------------------------------------------

/// Wire id of the v0.2.2 GTA open-city mode (case-insensitive on parse).
///
/// Additive on protocol v3: existing ids are untouched, so a v3 peer that
/// predates GTA only has to ignore this one. The lowercase `gta` CLI form
/// ([`GameMode::id`]) parses through the same [`GameMode::from_wire`] path.
pub const GTA_MODE_ID: &str = "GTA";

/// Channel reserved for the future SFU open-city snapshot stream. Until the
/// Worker (Phase 2b) publishes it, the same payload rides `mode_state.data.gta`.
pub const GTA_STATE_CHANNEL: &str = "gta_state";

/// Open-city loop phase labels understood by the wire. Gameplay owns the
/// transitions (free roam <-> active contract).
pub mod gta_phase {
    pub const FREE_ROAM: &str = "free_roam";
    pub const CONTRACT: &str = "contract";
}

/// Contract lifecycle labels. `offered` exists so a fixer can pitch a job
/// before the player accepts it.
pub mod gta_mission_phase {
    pub const OFFERED: &str = "offered";
    pub const ACTIVE: &str = "active";
    pub const COMPLETED: &str = "completed";
    pub const FAILED: &str = "failed";
}

/// Active fixer contract inside [`GtaNetState::mission`].
///
/// Ids stay strings so the gameplay crate owns the fixer/mission table and a
/// newer build can add contracts without a wire change.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct GtaMissionNet {
    /// Stable mission id (e.g. `neon_shakedown`).
    pub id: String,
    #[serde(default)]
    pub fixer: String,
    /// One of [`gta_mission_phase`].
    #[serde(default)]
    pub phase: String,
    /// 0-based index of the current objective.
    #[serde(default)]
    pub objective: u32,
    #[serde(default)]
    pub objective_count: u32,
    /// HUD text for the current objective.
    #[serde(default)]
    pub objective_label: String,
    /// 0..1 progress within the current objective.
    #[serde(default)]
    pub progress: f32,
    #[serde(default)]
    pub payout_cash: i32,
    #[serde(default)]
    pub payout_reputation: i32,
    #[serde(default)]
    pub payout_stash: i32,
}

impl GtaMissionNet {
    /// Seconds of work still expected on the current objective (HUD hint only).
    pub fn is_complete(&self) -> bool {
        self.phase
            .eq_ignore_ascii_case(gta_mission_phase::COMPLETED)
    }
}

/// One live street event (Turf War / VIP Cash Drop).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct GtaStreetEventNet {
    /// `turf_war` or `vip_cash_drop`.
    pub kind: String,
    /// `active`, `expired` or `claimed`.
    #[serde(default)]
    pub state: String,
    /// Index into the host map's street anchor list.
    #[serde(default)]
    pub anchor: u32,
    #[serde(default)]
    pub time_left: f32,
    #[serde(default)]
    pub reward_cash: i32,
    #[serde(default)]
    pub reward_reputation: i32,
}

/// Full open-city snapshot for the HUD and the future `gta_state` channel.
///
/// The rules stay in the `GTCSA` crate: this payload only transports what a
/// HUD or a late-joining peer needs to draw the same city state.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct GtaNetState {
    /// One of [`gta_phase`].
    #[serde(default)]
    pub phase: String,
    #[serde(default)]
    pub cash: i32,
    #[serde(default)]
    pub reputation: i32,
    /// Credits banked in the safehouse stash.
    #[serde(default)]
    pub stash_credits: i32,
    /// Whole wanted stars 0-5 (HUD stars); `heat` keeps the sub-star amount.
    #[serde(default)]
    pub heat_stars: u8,
    #[serde(default)]
    pub heat: f32,
    /// Response tier label owned by gameplay (`patrol` / `cyber_swat` / `exo`).
    #[serde(default)]
    pub tier: String,
    #[serde(default)]
    pub mission: Option<GtaMissionNet>,
    #[serde(default)]
    pub events: Vec<GtaStreetEventNet>,
    /// Seconds until the next street event is scheduled.
    #[serde(default)]
    pub next_event_in: f32,
}

/// Latest sequenced `gta_state` snapshot for the room (Worker-stamped).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct GtaStateSnapshot {
    pub seq: u64,
    pub source_id: u32,
    pub source_name: String,
    /// Server timestamp in unix milliseconds.
    pub ts: u64,
    pub state: GtaNetState,
}

impl GtaNetState {
    /// First active event of a kind, for HUD markers and SFU validation.
    pub fn event(&self, kind: &str) -> Option<&GtaStreetEventNet> {
        self.events.iter().find(|event| event.kind == kind)
    }

    /// Events that have not expired yet.
    pub fn active_events(&self) -> impl Iterator<Item = &GtaStreetEventNet> {
        self.events
            .iter()
            .filter(|event| !event.state.eq_ignore_ascii_case("expired"))
    }
}

// ---------------------------------------------------------------------------
// v0.2.3 custom character appearance mirror and drivable vehicle snapshots.
// ---------------------------------------------------------------------------

/// Number of bytes in the [`CharacterAppearanceNet`] mirror.
pub const APPEARANCE_WIRE_LEN: usize = 10;

/// Slot 0: appearance layout version ([`APPEARANCE_SCHEMA_VERSION`]).
pub const APPEARANCE_SLOT_VERSION: usize = 0;
/// Slot 1: base rig id (`0=Sul .. 8=Police`).
pub const APPEARANCE_SLOT_BASE_RIG: usize = 1;
/// Slot 2: skin tone index (`0..=6`).
pub const APPEARANCE_SLOT_SKIN: usize = 2;
/// Slot 3: hair colour index (`0..=8`).
pub const APPEARANCE_SLOT_HAIR: usize = 3;
/// Slot 4: top palette index (`0..=16`).
pub const APPEARANCE_SLOT_TOP: usize = 4;
/// Slot 5: bottom palette index (`0..=12`).
pub const APPEARANCE_SLOT_BOTTOM: usize = 5;
/// Slot 6: accent index (`0..=8`).
pub const APPEARANCE_SLOT_ACCENT: usize = 6;
/// Slot 7: headwear id (`0=None .. 5=Beanie`).
pub const APPEARANCE_SLOT_HEADWEAR: usize = 7;
/// Slot 8: back gear id (`0=None .. 3=ShoulderHolster`).
pub const APPEARANCE_SLOT_BACK_GEAR: usize = 8;
/// Slot 9: build preset (`0=Lean .. 3=Tall`).
pub const APPEARANCE_SLOT_BUILD: usize = 9;

/// Appearance layout version written into [`APPEARANCE_SLOT_VERSION`].
pub const APPEARANCE_SCHEMA_VERSION: u8 = 1;

/// Highest accepted value per slot; the Worker mirrors this exact table.
///
/// Slot 0 also accepts `0`, which is what an all-zero legacy array carries.
pub const APPEARANCE_SLOT_MAX: [u8; APPEARANCE_WIRE_LEN] = [1, 8, 6, 8, 16, 12, 8, 5, 3, 3];

/// Wire mirror of the `GTCSA` crate's `CharacterAppearance`.
///
/// The gameplay type owns the meaning of every slot; `engine_core` only fixes
/// the byte layout so the SFU and the Rust client agree on the wire without
/// `engine_core` depending on `GTCSA`. Serialised as a 10 element JSON array:
///
/// ```text
/// [version, base_rig, skin, hair, top, bottom, accent, headwear, back_gear, build]
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct CharacterAppearanceNet {
    slots: [u8; APPEARANCE_WIRE_LEN],
}

impl CharacterAppearanceNet {
    /// Builds a mirror from the gameplay fields, stamping the current version.
    pub const fn new(
        base_rig: u8,
        skin: u8,
        hair: u8,
        top: u8,
        bottom: u8,
        accent: u8,
        headwear: u8,
        back_gear: u8,
        build: u8,
    ) -> Self {
        Self {
            slots: [
                APPEARANCE_SCHEMA_VERSION,
                base_rig,
                skin,
                hair,
                top,
                bottom,
                accent,
                headwear,
                back_gear,
                build,
            ],
        }
    }

    /// Wraps a raw 10 byte array (already in slot order).
    pub const fn from_bytes(slots: [u8; APPEARANCE_WIRE_LEN]) -> Self {
        Self { slots }
    }

    /// Raw 10 byte array in slot order.
    pub const fn to_bytes(self) -> [u8; APPEARANCE_WIRE_LEN] {
        self.slots
    }

    pub const fn version(self) -> u8 {
        self.slots[APPEARANCE_SLOT_VERSION]
    }

    pub const fn base_rig(self) -> u8 {
        self.slots[APPEARANCE_SLOT_BASE_RIG]
    }

    pub const fn skin(self) -> u8 {
        self.slots[APPEARANCE_SLOT_SKIN]
    }

    pub const fn hair(self) -> u8 {
        self.slots[APPEARANCE_SLOT_HAIR]
    }

    pub const fn top(self) -> u8 {
        self.slots[APPEARANCE_SLOT_TOP]
    }

    pub const fn bottom(self) -> u8 {
        self.slots[APPEARANCE_SLOT_BOTTOM]
    }

    pub const fn accent(self) -> u8 {
        self.slots[APPEARANCE_SLOT_ACCENT]
    }

    pub const fn headwear(self) -> u8 {
        self.slots[APPEARANCE_SLOT_HEADWEAR]
    }

    pub const fn back_gear(self) -> u8 {
        self.slots[APPEARANCE_SLOT_BACK_GEAR]
    }

    pub const fn build(self) -> u8 {
        self.slots[APPEARANCE_SLOT_BUILD]
    }

    /// Every slot inside [`APPEARANCE_SLOT_MAX`]. The Worker applies the same
    /// rule, so anything it relays is guaranteed to pass here.
    pub fn is_valid(self) -> bool {
        self.slots
            .iter()
            .zip(APPEARANCE_SLOT_MAX.iter())
            .all(|(slot, max)| slot <= max)
    }
}

impl Default for CharacterAppearanceNet {
    /// Version 1 with every selector at index 0 (the default Sul look).
    fn default() -> Self {
        Self::from_bytes([APPEARANCE_SCHEMA_VERSION, 0, 0, 0, 0, 0, 0, 0, 0, 0])
    }
}

/// Flag bits carried in [`NetVehicleState::flags`].
pub mod vehicle_flags {
    /// Engine running.
    pub const ENGINE_ON: u8 = 1 << 0;
    /// Siren / beacon on (police car, ambulance).
    pub const SIREN_ON: u8 = 1 << 1;
    /// A player is in a seat.
    pub const OCCUPIED: u8 = 1 << 2;
    /// Chassis destroyed / undrivable.
    pub const WRECKED: u8 = 1 << 3;
    /// Handbrake pulled.
    pub const BRAKING: u8 = 1 << 4;

    /// Bits this protocol version defines; anything else is reserved.
    pub const KNOWN: u8 = ENGINE_ON | SIREN_ON | OCCUPIED | WRECKED | BRAKING;
}

/// Replicated state of one drivable vehicle (protocol v3, v0.2.3 additive).
///
/// Transported as `Option<NetVehicleState>` on the per-frame player `state`
/// message, normally under the key `vehicle`. Every field defaults, so a
/// v0.2.2 peer that never sends the payload keeps parsing perfectly and a
/// v0.2.2 client simply ignores the extra key.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct NetVehicleState {
    /// Room-stable vehicle id (network id of the spawned car).
    #[serde(default)]
    pub id: u32,
    /// Vehicle archetype id owned by gameplay (`hk_taxi`, `minibus_red`, ...).
    #[serde(default)]
    pub kind: String,
    /// World-space chassis position in metres.
    #[serde(default)]
    pub position: [f32; 3],
    /// Chassis heading around the Y axis, radians.
    #[serde(default)]
    pub yaw: f32,
    /// World-space linear velocity in m/s.
    #[serde(default)]
    pub velocity: [f32; 3],
    /// Chassis hit points; gameplay decides when it reaches zero.
    #[serde(default)]
    pub hp: f32,
    /// Bit field described by [`vehicle_flags`].
    #[serde(default)]
    pub flags: u8,
}

impl NetVehicleState {
    pub const fn has_flag(&self, flag: u8) -> bool {
        self.flags & flag != 0
    }

    pub const fn siren_on(&self) -> bool {
        self.has_flag(vehicle_flags::SIREN_ON)
    }

    pub const fn is_occupied(&self) -> bool {
        self.has_flag(vehicle_flags::OCCUPIED)
    }

    /// Planar speed in m/s (Y is ignored, cars do not fly).
    pub fn planar_speed(&self) -> f32 {
        (self.velocity[0] * self.velocity[0] + self.velocity[2] * self.velocity[2]).sqrt()
    }
}

/// `peer_join` / `char_select` payload (protocol v3, v0.2.3 additive).
///
/// The `character` string stays the legacy v1 rig id; `appearance` carries the
/// full customisation and defaults to the default look when a peer predates
/// v0.2.3 and omits it.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct PeerPresenceNet {
    #[serde(default)]
    pub id: u32,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub character: String,
    #[serde(default)]
    pub appearance: CharacterAppearanceNet,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_mode_round_trips_through_the_wire_id() {
        for mode in GameMode::ALL {
            assert_eq!(GameMode::from_wire(mode.as_wire()), Some(mode));
            assert_eq!(GameMode::from_id(mode.id()), Some(mode));
        }
        assert_eq!(
            GameMode::from_wire("DEATHMATCH"),
            Some(GameMode::FreeForAll)
        );
        assert_eq!(GameMode::from_wire("coop_siege"), Some(GameMode::CoopSiege));
        assert_eq!(GameMode::from_wire("nope"), None);
    }

    #[test]
    fn room_mode_bounds_match_the_gameplay_rules() {
        assert_eq!(GameMode::GunRace.min_players(), 2);
        assert_eq!(GameMode::GunRace.max_players(), 8);
        assert_eq!(GameMode::CoopSiege.min_players(), 2);
        assert_eq!(GameMode::CoopSiege.max_players(), 4);
        assert!(GameMode::CoopSiege.is_pve());
        assert!(!GameMode::GunRace.is_pve());
    }

    #[test]
    fn mode_config_resolves_the_game_mode() {
        let cfg = ModeConfig {
            id: "COOP_SIEGE".into(),
            label: "COOP SIEGE".into(),
            team_mode: "coop".into(),
            pve: true,
            min_players: 2,
            max_players: 4,
            player_count: 3,
        };
        assert_eq!(cfg.game_mode(), Some(GameMode::CoopSiege));
    }

    #[test]
    fn unknown_mode_payloads_survive_as_raw() {
        let raw = serde_json::json!({ "future_mode": { "score": 7 } });
        let data = ModeStateData::from_wire(&raw);
        assert!(data.gunrace().is_none());
        assert!(data.coop_siege().is_none());
        assert_eq!(data.to_wire(), raw);
    }

    #[test]
    fn gunrace_payload_round_trips() {
        let mut state = GunRaceNetState::default();
        state.players.insert(
            3,
            GunRacePlayerNet {
                tier: 4,
                kills: 6,
                finished: false,
            },
        );
        let wire = ModeStateData::GunRace(state).to_wire();
        let parsed = ModeStateData::from_wire(&wire);
        let back = parsed.gunrace().expect("gunrace payload");
        assert_eq!(back.players.get(&3).map(|p| p.tier), Some(4));
        assert_eq!(back.players.get(&3).map(|p| p.kills), Some(6));
    }

    #[test]
    fn protocol_three_keeps_raid_separate_from_game_modes() {
        assert_eq!(PROTOCOL_VERSION, 3);
        assert_eq!(RoomMode::Raid.as_wire(), "RAID");
        assert_eq!(RoomMode::from_wire("raid"), Some(RoomMode::Raid));
        assert_eq!(
            RoomMode::from_wire("COOP_SIEGE"),
            Some(RoomMode::Game(GameMode::CoopSiege))
        );
        assert_eq!(RoomMode::Raid.game_mode(), None);
        assert_eq!(
            RoomMode::from(GameMode::GunRace).game_mode(),
            Some(GameMode::GunRace)
        );
        // Every protocol-2 room mode still round-trips.
        for mode in GameMode::ALL {
            let room = RoomMode::from(mode);
            assert_eq!(RoomMode::from_wire(room.as_wire()), Some(room));
        }
    }

    #[test]
    fn canonical_extractions_cover_the_three_helipad_pier_tunnel_and_mtr_points() {
        let points = canonical_extractions();
        assert_eq!(points.len(), 3);
        let ids: Vec<&str> = points.iter().map(|point| point.id.as_str()).collect();
        assert_eq!(
            ids,
            vec![
                "MID_LEVELS_HELIPAD",
                "STAR_FERRY_PIER_TUNNEL",
                "MTR_EMERGENCY_EXIT"
            ]
        );
        assert!(points.iter().all(|point| !point.label.is_empty()));
        assert!(
            points
                .iter()
                .all(|point| point.state_kind() == ExtractionState::Locked)
        );
    }

    #[test]
    fn extraction_states_parse_open_and_closing_as_usable() {
        assert_eq!(ExtractionState::from_wire("OPEN"), ExtractionState::Open);
        assert_eq!(
            ExtractionState::from_wire("closing"),
            ExtractionState::Closing
        );
        assert!(ExtractionState::Open.is_usable());
        assert!(ExtractionState::Closing.is_usable());
        assert!(!ExtractionState::Locked.is_usable());
        assert_eq!(
            ExtractionState::from_wire("future-state"),
            ExtractionState::Unknown
        );
        for state in [
            ExtractionState::Locked,
            ExtractionState::Open,
            ExtractionState::Closing,
            ExtractionState::Closed,
        ] {
            assert_eq!(ExtractionState::from_wire(state.as_wire()), state);
        }
    }

    #[test]
    fn raid_state_round_trips_with_drops_and_smoke() {
        let mut state = RaidNetState {
            time_left: 1320.5,
            phase: raid_phase::LIVE.to_string(),
            extractions: canonical_extractions(),
            drops: vec![RaidDropNet {
                id: 7,
                owner_id: 2,
                owner_name: "Alpha".into(),
                pos: [1.0, 2.0, 3.0],
                credits: 450,
                items: vec![StashItemNet {
                    id: "smg_mp5".into(),
                    name: "MP5".into(),
                    qty: 2,
                    value: 300,
                }],
                claimed_by: None,
            }],
        };
        let helipad = state.extraction_mut("MID_LEVELS_HELIPAD").unwrap();
        helipad.set_state(ExtractionState::Open);
        helipad.countdown = 45.0;
        helipad.signal_smoke = true;
        helipad.smoke_color = "green".into();

        let wire = serde_json::to_value(&state).unwrap();
        let parsed: RaidNetState = serde_json::from_value(wire).unwrap();
        assert_eq!(parsed, state);
        assert_eq!(parsed.recoverable_drops().count(), 1);
        let point = parsed.extraction("MID_LEVELS_HELIPAD").unwrap();
        assert!(point.state_kind().is_usable());
        assert!(point.signal_smoke);
        assert_eq!(point.countdown, 45.0);

        let mut claimed = parsed;
        claimed.drops[0].claimed_by = Some(3);
        assert_eq!(claimed.recoverable_drops().count(), 0);
    }

    #[test]
    fn raid_session_countdown_is_anchored_to_server_time() {
        let session = RaidSessionNet {
            raid_id: "1234-1".into(),
            started_at: 1_000_000,
            ends_at: 1_000_000 + u64::from(RAID_DURATION_SECS) * 1000,
            duration_secs: RAID_DURATION_SECS,
            server_time: 1_600_000,
        };
        assert_eq!(session.elapsed_secs(1_600_000), 600.0);
        assert_eq!(
            session.time_left_secs(1_600_000),
            (RAID_DURATION_SECS as f32) - 600.0
        );
        assert!(!session.is_expired(1_600_000));
        assert!(session.is_expired(session.ends_at));
        assert_eq!(session.time_left_secs(session.ends_at + 5_000), 0.0);
    }

    #[test]
    fn stash_defaults_missing_quantity_and_round_trips() {
        let wire = serde_json::json!({
            "player_id": "Alpha",
            "credits": 1200,
            "revision": 4,
            "items": [{ "id": "rifle_ak", "value": 900 }],
            "equipped": ["rifle_ak"]
        });
        let stash: StashNet = serde_json::from_value(wire).unwrap();
        assert_eq!(stash.items[0].qty, 1);
        assert_eq!(stash.items_value(), 900);
        assert!(stash.item("rifle_ak").is_some());
        assert_eq!(stash.equipped, vec!["rifle_ak".to_string()]);
        let back: StashNet = serde_json::from_value(serde_json::to_value(&stash).unwrap()).unwrap();
        assert_eq!(back, stash);
    }

    #[test]
    fn gta_mode_round_trips_and_stays_v3_compatible() {
        assert_eq!(GameMode::Gta.id(), "gta");
        assert_eq!(GameMode::Gta.as_wire(), GTA_MODE_ID);
        assert_eq!(GTA_MODE_ID, "GTA");
        // Lowercase CLI form and uppercase room form resolve to the same mode.
        assert_eq!(GameMode::from_id("gta"), Some(GameMode::Gta));
        assert_eq!(GameMode::from_wire("gta"), Some(GameMode::Gta));
        assert_eq!(GameMode::from_wire("GTA"), Some(GameMode::Gta));
        assert_eq!(
            RoomMode::from_wire("gta").and_then(RoomMode::game_mode),
            Some(GameMode::Gta)
        );
        assert_eq!(RoomMode::from_wire("GTA"), Some(RoomMode::Gta));
        assert_eq!(RoomMode::from(GameMode::Gta), RoomMode::Gta);
        assert_eq!(RoomMode::Gta.as_wire(), "GTA");
        assert!(GameMode::ALL.contains(&GameMode::Gta));
        assert_eq!(GameMode::ALL.len(), 6);
        // Additive on protocol v3: no version bump for the new mode.
        assert_eq!(PROTOCOL_VERSION, 3);
        assert_eq!(GTA_STATE_CHANNEL, "gta_state");
    }

    #[test]
    fn gta_payload_round_trips_through_mode_state() {
        let state = GtaNetState {
            phase: gta_phase::CONTRACT.to_string(),
            cash: 4_200,
            reputation: 65,
            stash_credits: 1_100,
            heat_stars: 3,
            heat: 55.0,
            tier: "cyber_swat".to_string(),
            mission: Some(GtaMissionNet {
                id: "neon_shakedown".to_string(),
                fixer: "auntie_mei".to_string(),
                phase: gta_mission_phase::ACTIVE.to_string(),
                objective: 1,
                objective_count: 3,
                objective_label: "COLLECT THE TRIBUTE".to_string(),
                progress: 0.5,
                payout_cash: 2_400,
                payout_reputation: 45,
                payout_stash: 800,
            }),
            events: vec![GtaStreetEventNet {
                kind: "turf_war".to_string(),
                state: "active".to_string(),
                anchor: 4,
                time_left: 42.0,
                reward_cash: 2_200,
                reward_reputation: 30,
            }],
            next_event_in: 138.0,
        };
        let wire = ModeStateData::Gta(state.clone()).to_wire();
        let parsed = ModeStateData::from_wire(&wire);
        assert_eq!(parsed.gta(), Some(&state));
        assert!(parsed.gunrace().is_none());
        assert!(parsed.coop_siege().is_none());
        assert_eq!(parsed.to_wire(), wire);
        assert_eq!(state.active_events().count(), 1);
        assert!(state.event("turf_war").is_some());
        assert!(state.event("vip_cash_drop").is_none());
        assert!(
            state
                .mission
                .as_ref()
                .is_some_and(|mission| !mission.is_complete())
        );
    }

    #[test]
    fn gta_payload_defaults_missing_optional_fields() {
        let wire = serde_json::json!({
            "phase": "free_roam",
            "cash": 900,
            "heat_stars": 1
        });
        let parsed = ModeStateData::from_wire(&serde_json::json!({ "gta": wire }));
        let state = parsed.gta().expect("gta payload");
        assert_eq!(state.cash, 900);
        assert_eq!(state.heat_stars, 1);
        assert_eq!(state.reputation, 0);
        assert!(state.mission.is_none());
        assert!(state.events.is_empty());
    }

    #[test]
    fn appearance_mirror_round_trips_as_ten_bytes() {
        let appearance = CharacterAppearanceNet::new(4, 3, 6, 9, 2, 1, 3, 2, 1);
        assert_eq!(appearance.version(), APPEARANCE_SCHEMA_VERSION);
        assert_eq!(appearance.base_rig(), 4);
        assert_eq!(appearance.skin(), 3);
        assert_eq!(appearance.hair(), 6);
        assert_eq!(appearance.top(), 9);
        assert_eq!(appearance.bottom(), 2);
        assert_eq!(appearance.accent(), 1);
        assert_eq!(appearance.headwear(), 3);
        assert_eq!(appearance.back_gear(), 2);
        assert_eq!(appearance.build(), 1);
        assert!(appearance.is_valid());
        assert_eq!(appearance.to_bytes().len(), APPEARANCE_WIRE_LEN);

        let wire = serde_json::to_value(appearance).unwrap();
        assert_eq!(wire.as_array().map(Vec::len), Some(APPEARANCE_WIRE_LEN));
        let parsed: CharacterAppearanceNet = serde_json::from_value(wire).unwrap();
        assert_eq!(parsed, appearance);
    }

    #[test]
    fn appearance_default_and_legacy_all_zero_arrays_are_accepted() {
        let default = CharacterAppearanceNet::default();
        assert_eq!(default.version(), APPEARANCE_SCHEMA_VERSION);
        assert!(default.is_valid());
        // A peer that predates v0.2.3 writes an all-zero array.
        let legacy = CharacterAppearanceNet::from_bytes([0; APPEARANCE_WIRE_LEN]);
        assert_eq!(legacy.version(), 0);
        assert!(legacy.is_valid());
        // Out-of-range selectors and future layout versions are rejected.
        let mut bad_rig = default;
        bad_rig.slots[APPEARANCE_SLOT_BASE_RIG] = 9;
        assert!(!bad_rig.is_valid());
        let mut bad_version = default;
        bad_version.slots[APPEARANCE_SLOT_VERSION] = 2;
        assert!(!bad_version.is_valid());
        // The mirror is exactly ten bytes; shorter arrays fail to parse.
        assert!(
            serde_json::from_value::<CharacterAppearanceNet>(serde_json::json!([1, 0, 0])).is_err()
        );
    }

    #[test]
    fn presence_payload_defaults_appearance_for_old_peers() {
        let wire = serde_json::json!({ "id": 2, "name": "Bravo", "character": "ninja" });
        let presence: PeerPresenceNet = serde_json::from_value(wire).unwrap();
        assert_eq!(presence.id, 2);
        assert_eq!(presence.character, "ninja");
        assert_eq!(presence.appearance, CharacterAppearanceNet::default());

        let custom = PeerPresenceNet {
            id: 2,
            name: "Bravo".into(),
            character: "ninja".into(),
            appearance: CharacterAppearanceNet::new(2, 1, 4, 3, 1, 2, 1, 0, 0),
        };
        let back: PeerPresenceNet =
            serde_json::from_value(serde_json::to_value(&custom).unwrap()).unwrap();
        assert_eq!(back, custom);
    }

    #[test]
    fn vehicle_state_defaults_every_field_and_round_trips() {
        // A v0.2.3 frame with no vehicle payload parses with every field at
        // its default, which is what an old peer's `state` frame looks like.
        let empty: NetVehicleState = serde_json::from_value(serde_json::json!({})).unwrap();
        assert_eq!(empty, NetVehicleState::default());
        assert_eq!(empty.id, 0);
        assert!(!empty.is_occupied());
        assert!(!empty.siren_on());
        assert_eq!(empty.planar_speed(), 0.0);

        let car = NetVehicleState {
            id: 12,
            kind: "hk_taxi".into(),
            position: [12.5, 0.6, -8.0],
            yaw: 1.25,
            velocity: [3.0, 0.0, 4.0],
            hp: 880.0,
            flags: vehicle_flags::ENGINE_ON | vehicle_flags::SIREN_ON | vehicle_flags::OCCUPIED,
        };
        assert!(car.siren_on());
        assert!(car.is_occupied());
        assert!(!car.has_flag(vehicle_flags::WRECKED));
        assert_eq!(car.planar_speed(), 5.0);
        assert_eq!(car.flags & !vehicle_flags::KNOWN, 0);

        let wire = serde_json::to_value(&car).unwrap();
        let back: NetVehicleState = serde_json::from_value(wire).unwrap();
        assert_eq!(back, car);
    }

    #[test]
    fn player_state_frames_stay_compatible_with_and_without_vehicle() {
        // Mirror of the additive `PlayerNetState` extension: `vehicle` and
        // `appearance` are optional and defaulted.
        #[derive(Serialize, Deserialize)]
        struct StateFrame {
            pos: [f32; 3],
            hp: f32,
            #[serde(default, skip_serializing_if = "Option::is_none")]
            vehicle: Option<NetVehicleState>,
            #[serde(default)]
            appearance: CharacterAppearanceNet,
        }

        let old = serde_json::json!({ "pos": [1.0, 2.0, 3.0], "hp": 100.0 });
        let parsed: StateFrame = serde_json::from_value(old).unwrap();
        assert!(parsed.vehicle.is_none());
        assert_eq!(parsed.appearance, CharacterAppearanceNet::default());
        // Re-serialising a v0.2.2 peer keeps the frame free of v0.2.3 keys.
        let back = serde_json::to_value(&parsed).unwrap();
        assert!(back.get("vehicle").is_none());

        let driving = serde_json::json!({
            "pos": [1.0, 2.0, 3.0],
            "hp": 100.0,
            "vehicle": { "id": 7, "kind": "minibus_red", "position": [4.0, 0.5, 6.0],
                         "yaw": 0.5, "velocity": [2.0, 0.0, 0.0], "hp": 1200.0, "flags": 5 }
        });
        let parsed: StateFrame = serde_json::from_value(driving).unwrap();
        let vehicle = parsed.vehicle.expect("vehicle payload");
        assert_eq!(vehicle.kind, "minibus_red");
        assert!(vehicle.is_occupied());
        assert!(!vehicle.siren_on());
        // Unknown future keys inside the vehicle payload are still tolerated.
        let future = serde_json::json!({
            "pos": [0.0, 0.0, 0.0], "hp": 1.0,
            "vehicle": { "id": 3, "kind": "cyber_coupe", "steer_angle": 0.2 }
        });
        let parsed: StateFrame = serde_json::from_value(future).unwrap();
        assert_eq!(parsed.vehicle.map(|v| v.id), Some(3));
        assert_eq!(PROTOCOL_VERSION, 3);
    }
}
