//! Versioned lobby wire protocol shared with `workers/gtcsa-sfu`.
//!
//! Protocol v2 adds an immutable room mode (`GUNRACE` / `COOP_SIEGE`, with
//! `DEATHMATCH` kept as the legacy default) and a generic `mode_state`
//! broadcast channel. The channel only transports state snapshots: all
//! gameplay rules stay in the `GTCSA` crate.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

/// Protocol version spoken by this client build.
pub const PROTOCOL_VERSION: u16 = 2;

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
}

impl GameMode {
    pub const ALL: [GameMode; 5] = [
        GameMode::BombDefusal,
        GameMode::FreeForAll,
        GameMode::Hunt,
        GameMode::GunRace,
        GameMode::CoopSiege,
    ];

    /// Lowercase CLI id (`--mode`).
    pub const fn id(self) -> &'static str {
        match self {
            Self::BombDefusal => "bomb",
            Self::FreeForAll => "ffa",
            Self::Hunt => "hunt",
            Self::GunRace => "gunrace",
            Self::CoopSiege => "siege",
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
        }
    }

    pub fn from_id(id: &str) -> Option<Self> {
        match id.trim().to_ascii_lowercase().replace('-', "_").as_str() {
            "bomb" | "bomb_defusal" | "defusal" | "classic" => Some(Self::BombDefusal),
            "ffa" | "free_for_all" | "dm" | "deathmatch" => Some(Self::FreeForAll),
            "hunt" | "pve" => Some(Self::Hunt),
            "gunrace" | "gun_race" | "gg" | "gungame" => Some(Self::GunRace),
            "siege" | "coop_siege" | "coop" => Some(Self::CoopSiege),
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
        }
    }

    pub fn from_wire(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_uppercase().as_str() {
            "DEATHMATCH" | "FFA" | "FREE_FOR_ALL" => Some(Self::FreeForAll),
            "GUNRACE" | "GUN_RACE" => Some(Self::GunRace),
            "COOP_SIEGE" | "SIEGE" => Some(Self::CoopSiege),
            "HUNT" => Some(Self::Hunt),
            "BOMB_DEFUSAL" | "BOMB" => Some(Self::BombDefusal),
            _ => None,
        }
    }

    pub const fn is_single_player(self) -> bool {
        matches!(self, Self::BombDefusal | Self::Hunt)
    }

    pub const fn is_pve(self) -> bool {
        matches!(self, Self::Hunt | Self::CoopSiege)
    }

    pub const fn min_players(self) -> usize {
        match self {
            Self::BombDefusal | Self::Hunt => 1,
            Self::FreeForAll | Self::GunRace | Self::CoopSiege => 2,
        }
    }

    pub const fn max_players(self) -> usize {
        match self {
            Self::BombDefusal | Self::FreeForAll => 16,
            Self::Hunt => 1,
            Self::GunRace => 8,
            Self::CoopSiege => 4,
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
    Raw(serde_json::Value),
}

impl ModeStateData {
    /// Namespaced payload object placed in `mode_state.data`.
    pub fn to_wire(&self) -> serde_json::Value {
        match self {
            Self::GunRace(state) => serde_json::json!({ "gunrace": state }),
            Self::CoopSiege(state) => serde_json::json!({ "coop_siege": state }),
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
}
