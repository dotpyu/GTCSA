//! Phase 3a GTA-mode anchor catalogue for the v0.2.1 HK map.
//!
//! This module is **data only**: it owns stable ids, names and positions for the
//! shops, fixers, security devices, cash-transport beats, mission beats and event
//! areas the GTA sandbox needs.  Interaction, robbery, turf-war and VIP-drop rules
//! live in gameplay code and query these tables by id.
//!
//! Every anchor reuses [`MapAnchor`] and stays inside [`PLAYABLE_BOUNDS_MIN`] /
//! [`PLAYABLE_BOUNDS_MAX`].  Ground anchors sit on the modelled pavement, tramway
//! or terrace so bots and players can reach them without custom navigation links.

use glam::Vec3;

use super::v021_anchors::{AnchorKind, MapAnchor, PLAYABLE_BOUNDS_MAX, PLAYABLE_BOUNDS_MIN};

/// Districts that host GTA-mode content in the Central expansion.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum District {
    DesVoeux,
    LanKwaiFong,
    QueensRoad,
    MidLevels,
    EastMarket,
}

impl District {
    pub const fn label(self) -> &'static str {
        match self {
            District::DesVoeux => "Des Voeux Road Central",
            District::LanKwaiFong => "Lan Kwai Fong",
            District::QueensRoad => "Queen's Road",
            District::MidLevels => "Mid-Levels",
            District::EastMarket => "East Market Avenue",
        }
    }
}

/// Storefront chains used by the robbery loop.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StoreBrand {
    SevenCyber,
    NeonPawn,
}

impl StoreBrand {
    pub const fn label(self) -> &'static str {
        match self {
            StoreBrand::SevenCyber => "7-Cyber",
            StoreBrand::NeonPawn => "Neon Pawn",
        }
    }
}

/// A robbable shop with its own counter register and back-room safe anchors.
#[derive(Clone, Copy, Debug)]
pub struct StoreAnchor {
    /// Doorway / street-level interaction point.
    pub anchor: MapAnchor,
    pub brand: StoreBrand,
    pub district: District,
    /// Counter register anchor (interaction point in front of the till).
    pub register: MapAnchor,
    /// Safe anchor (interaction point at the back-room wall).
    pub safe: MapAnchor,
}

impl StoreAnchor {
    pub fn id(&self) -> &'static str {
        self.anchor.id
    }

    pub fn label(&self) -> &'static str {
        self.anchor.name
    }
}

/// Role a fixer plays in the GTA loop.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FixerRole {
    Fence,
    Broker,
    Rigger,
    Wheelman,
}

impl FixerRole {
    pub const fn label(self) -> &'static str {
        match self {
            FixerRole::Fence => "Fence",
            FixerRole::Broker => "Broker",
            FixerRole::Rigger => "Rigger",
            FixerRole::Wheelman => "Wheelman",
        }
    }
}

/// Named fixer with a stable venue anchor.
#[derive(Clone, Copy, Debug)]
pub struct FixerAnchor {
    pub anchor: MapAnchor,
    pub role: FixerRole,
    pub district: District,
    /// Human-readable venue, e.g. `"LKF Alley Stall"`.
    pub venue: &'static str,
}

/// Security / counter-intelligence props that gate the GTA sandbox.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SecurityDeviceKind {
    Cctv,
    NeonSecurityBox,
    BreakerBox,
    BribeTerminal,
}

/// A device's floor-level interaction anchor plus the physical mount offset.
#[derive(Clone, Copy, Debug)]
pub struct SecurityDeviceAnchor {
    /// Player-reachable interaction point on the floor.
    pub anchor: MapAnchor,
    pub device: SecurityDeviceKind,
    pub district: District,
    /// Store id whose alarm / safe this device protects, when applicable.
    pub guards_store: Option<&'static str>,
    /// Device height above `anchor.pos`; `0.0` means floor-standing.
    pub mount_height: f32,
}

/// Ordered beats on the armoured cash-transport route.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CashRouteAction {
    Start,
    Pickup,
    Checkpoint,
    DropOff,
}

impl CashRouteAction {
    pub const fn label(self) -> &'static str {
        match self {
            CashRouteAction::Start => "start",
            CashRouteAction::Pickup => "pickup",
            CashRouteAction::Checkpoint => "checkpoint",
            CashRouteAction::DropOff => "drop-off",
        }
    }
}

/// One waypoint on a named GTA route.
#[derive(Clone, Copy, Debug)]
pub struct RouteWaypoint {
    pub anchor: MapAnchor,
    /// Route id shared by every waypoint in the same convoy / heist.
    pub route: &'static str,
    /// Monotonic order inside the route, starting at zero.
    pub order: u8,
    pub action: CashRouteAction,
}

/// Scripted mission beats exposed to gameplay code.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MissionId {
    NeonDragon,
    MidLevelsInspection,
    DesVoeuxWarehouse,
    TramHeist,
}

impl MissionId {
    pub const fn slug(self) -> &'static str {
        match self {
            MissionId::NeonDragon => "neon_dragon",
            MissionId::MidLevelsInspection => "midlevels_inspection",
            MissionId::DesVoeuxWarehouse => "des_voeux_warehouse",
            MissionId::TramHeist => "tram_heist",
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            MissionId::NeonDragon => "Neon Dragon Gambling Den",
            MissionId::MidLevelsInspection => "Mid-Levels Inspection Route",
            MissionId::DesVoeuxWarehouse => "Des Voeux Warehouse Contraband",
            MissionId::TramHeist => "Tram Heist to MTR Emergency Exit",
        }
    }
}

/// A stage anchor belonging to a [`MissionId`].
#[derive(Clone, Copy, Debug)]
pub struct MissionAnchor {
    pub anchor: MapAnchor,
    pub mission: MissionId,
    /// Zero-based stage order inside the mission.
    pub stage: u8,
}

impl MissionAnchor {
    pub fn label(&self) -> &'static str {
        self.anchor.name
    }
}

/// Timed GTA event families.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EventKind {
    TurfWar,
    VipCashDrop,
}

impl EventKind {
    pub const fn label(self) -> &'static str {
        match self {
            EventKind::TurfWar => "Turf War",
            EventKind::VipCashDrop => "VIP Cash Drop",
        }
    }
}

/// Axis-aligned event volume anchored on a walkable floor.
///
/// `half_extents` is measured from the floor plane: X/Z expand the footprint and
/// `y` is the usable height above the floor, so the volume never dips below the
/// modelled walking surface.
#[derive(Clone, Copy, Debug)]
pub struct EventArea {
    pub anchor: MapAnchor,
    pub event: EventKind,
    pub half_extents: Vec3,
}

impl EventArea {
    pub fn min(&self) -> Vec3 {
        Vec3::new(
            self.anchor.pos.x - self.half_extents.x,
            self.anchor.pos.y,
            self.anchor.pos.z - self.half_extents.z,
        )
    }

    pub fn max(&self) -> Vec3 {
        Vec3::new(
            self.anchor.pos.x + self.half_extents.x,
            self.anchor.pos.y + self.half_extents.y,
            self.anchor.pos.z + self.half_extents.z,
        )
    }
}

/// Route id shared by the Des Voeux tramway cash-transport waypoints.
pub const ARMORED_CASH_ROUTE: &str = "des_voeux_tramway_armored_cash";

/// Five robbable shops across Des Voeux and Lan Kwai Fong.
///
/// The last pair of anchors on every entry is the register and the safe, both on
/// the same walkable floor as the storefront so no interior collision is implied.
pub const STORES: [StoreAnchor; 5] = [
    StoreAnchor {
        anchor: MapAnchor {
            id: "store_7cyber_des_voeux_west",
            name: "7-Cyber Des Voeux West",
            kind: AnchorKind::Storefront,
            pos: Vec3::new(-80.0, 0.20, -18.40),
            radius: 2.0,
            layer: 0,
        },
        brand: StoreBrand::SevenCyber,
        district: District::DesVoeux,
        register: MapAnchor {
            id: "store_7cyber_des_voeux_west_register",
            name: "7-Cyber Des Voeux West Register",
            kind: AnchorKind::StoreRegister,
            pos: Vec3::new(-80.0, 0.20, -18.95),
            radius: 1.0,
            layer: 0,
        },
        safe: MapAnchor {
            id: "store_7cyber_des_voeux_west_safe",
            name: "7-Cyber Des Voeux West Safe",
            kind: AnchorKind::StoreSafe,
            pos: Vec3::new(-81.05, 0.20, -18.55),
            radius: 1.0,
            layer: 0,
        },
    },
    StoreAnchor {
        anchor: MapAnchor {
            id: "store_7cyber_des_voeux_north",
            name: "7-Cyber Des Voeux North",
            kind: AnchorKind::Storefront,
            pos: Vec3::new(-68.0, 0.20, -5.60),
            radius: 2.0,
            layer: 0,
        },
        brand: StoreBrand::SevenCyber,
        district: District::DesVoeux,
        register: MapAnchor {
            id: "store_7cyber_des_voeux_north_register",
            name: "7-Cyber Des Voeux North Register",
            kind: AnchorKind::StoreRegister,
            pos: Vec3::new(-68.0, 0.20, -6.15),
            radius: 1.0,
            layer: 0,
        },
        safe: MapAnchor {
            id: "store_7cyber_des_voeux_north_safe",
            name: "7-Cyber Des Voeux North Safe",
            kind: AnchorKind::StoreSafe,
            pos: Vec3::new(-69.05, 0.20, -5.75),
            radius: 1.0,
            layer: 0,
        },
    },
    StoreAnchor {
        anchor: MapAnchor {
            id: "store_neon_pawn_des_voeux_east",
            name: "Neon Pawn Des Voeux East",
            kind: AnchorKind::Storefront,
            pos: Vec3::new(-47.0, 0.20, -17.60),
            radius: 2.0,
            layer: 0,
        },
        brand: StoreBrand::NeonPawn,
        district: District::DesVoeux,
        register: MapAnchor {
            id: "store_neon_pawn_des_voeux_east_register",
            name: "Neon Pawn Des Voeux East Register",
            kind: AnchorKind::StoreRegister,
            pos: Vec3::new(-47.0, 0.20, -18.15),
            radius: 1.0,
            layer: 0,
        },
        safe: MapAnchor {
            id: "store_neon_pawn_des_voeux_east_safe",
            name: "Neon Pawn Des Voeux East Safe",
            kind: AnchorKind::StoreSafe,
            pos: Vec3::new(-46.55, 0.20, -17.75),
            radius: 1.0,
            layer: 0,
        },
    },
    StoreAnchor {
        anchor: MapAnchor {
            id: "store_7cyber_lkf_lane",
            name: "7-Cyber Lan Kwai Fong Lane",
            kind: AnchorKind::Storefront,
            pos: Vec3::new(30.5, 0.20, -80.20),
            radius: 2.0,
            layer: 0,
        },
        brand: StoreBrand::SevenCyber,
        district: District::LanKwaiFong,
        register: MapAnchor {
            id: "store_7cyber_lkf_lane_register",
            name: "7-Cyber Lan Kwai Fong Lane Register",
            kind: AnchorKind::StoreRegister,
            pos: Vec3::new(30.5, 0.20, -80.75),
            radius: 1.0,
            layer: 0,
        },
        safe: MapAnchor {
            id: "store_7cyber_lkf_lane_safe",
            name: "7-Cyber Lan Kwai Fong Lane Safe",
            kind: AnchorKind::StoreSafe,
            pos: Vec3::new(31.55, 0.20, -80.35),
            radius: 1.0,
            layer: 0,
        },
    },
    StoreAnchor {
        anchor: MapAnchor {
            id: "store_neon_pawn_lkf_terrace",
            name: "Neon Pawn LKF Terrace",
            kind: AnchorKind::Storefront,
            pos: Vec3::new(34.0, 6.20, -97.20),
            radius: 2.0,
            layer: 0,
        },
        brand: StoreBrand::NeonPawn,
        district: District::LanKwaiFong,
        register: MapAnchor {
            id: "store_neon_pawn_lkf_terrace_register",
            name: "Neon Pawn LKF Terrace Register",
            kind: AnchorKind::StoreRegister,
            pos: Vec3::new(34.0, 6.20, -97.75),
            radius: 1.0,
            layer: 0,
        },
        safe: MapAnchor {
            id: "store_neon_pawn_lkf_terrace_safe",
            name: "Neon Pawn LKF Terrace Safe",
            kind: AnchorKind::StoreSafe,
            pos: Vec3::new(33.45, 6.20, -97.35),
            radius: 1.0,
            layer: 0,
        },
    },
];

/// The four named fixers requested by the GTA mode.
pub const FIXERS: [FixerAnchor; 4] = [
    FixerAnchor {
        anchor: MapAnchor {
            id: "fixer_auntie_mei",
            name: "Auntie Mei",
            kind: AnchorKind::Fixer,
            pos: Vec3::new(23.4, 0.20, -80.40),
            radius: 2.5,
            layer: 0,
        },
        role: FixerRole::Fence,
        district: District::LanKwaiFong,
        venue: "LKF Alley Stall",
    },
    FixerAnchor {
        anchor: MapAnchor {
            id: "fixer_kieran_vance",
            name: "Kieran Vance",
            kind: AnchorKind::Fixer,
            pos: Vec3::new(-77.2, 0.20, -18.40),
            radius: 2.5,
            layer: 0,
        },
        role: FixerRole::Broker,
        district: District::DesVoeux,
        venue: "Des Voeux Bank Underpass",
    },
    FixerAnchor {
        anchor: MapAnchor {
            id: "fixer_zero_nine",
            name: "Zero-Nine",
            kind: AnchorKind::Fixer,
            pos: Vec3::new(68.0, 18.10, -32.20),
            radius: 2.0,
            layer: 3,
        },
        role: FixerRole::Rigger,
        district: District::MidLevels,
        venue: "Rooftop Relay Shack",
    },
    FixerAnchor {
        anchor: MapAnchor {
            id: "fixer_big_fai",
            name: "Big Fai",
            kind: AnchorKind::Fixer,
            pos: Vec3::new(41.0, 0.20, -35.90),
            radius: 2.5,
            layer: 0,
        },
        role: FixerRole::Wheelman,
        district: District::EastMarket,
        venue: "Black-Market Garage",
    },
];

/// CCTV cameras, alarm boxes, breaker boxes and bribe terminals.
pub const SECURITY_DEVICES: [SecurityDeviceAnchor; 18] = [
    SecurityDeviceAnchor {
        anchor: MapAnchor {
            id: "cctv_des_voeux_tram_stop",
            name: "CCTV Des Voeux Tram Stop",
            kind: AnchorKind::Cctv,
            pos: Vec3::new(-60.5, 0.20, -12.0),
            radius: 1.2,
            layer: 0,
        },
        device: SecurityDeviceKind::Cctv,
        district: District::DesVoeux,
        guards_store: None,
        mount_height: 3.6,
    },
    SecurityDeviceAnchor {
        anchor: MapAnchor {
            id: "cctv_des_voeux_bank_underpass",
            name: "CCTV Des Voeux Bank Underpass",
            kind: AnchorKind::Cctv,
            pos: Vec3::new(-76.4, 0.20, -18.0),
            radius: 1.2,
            layer: 0,
        },
        device: SecurityDeviceKind::Cctv,
        district: District::DesVoeux,
        guards_store: None,
        mount_height: 4.0,
    },
    SecurityDeviceAnchor {
        anchor: MapAnchor {
            id: "cctv_lkf_lane",
            name: "CCTV LKF Lane",
            kind: AnchorKind::Cctv,
            pos: Vec3::new(10.0, 0.20, -80.0),
            radius: 1.2,
            layer: 0,
        },
        device: SecurityDeviceKind::Cctv,
        district: District::LanKwaiFong,
        guards_store: None,
        mount_height: 3.4,
    },
    SecurityDeviceAnchor {
        anchor: MapAnchor {
            id: "cctv_lkf_terrace",
            name: "CCTV LKF Terrace",
            kind: AnchorKind::Cctv,
            pos: Vec3::new(24.0, 6.20, -97.80),
            radius: 1.2,
            layer: 0,
        },
        device: SecurityDeviceKind::Cctv,
        district: District::LanKwaiFong,
        guards_store: None,
        mount_height: 3.4,
    },
    SecurityDeviceAnchor {
        anchor: MapAnchor {
            id: "cctv_midlevels_l2",
            name: "CCTV Mid-Levels L2",
            kind: AnchorKind::Cctv,
            pos: Vec3::new(56.0, 10.95, -36.0),
            radius: 1.2,
            layer: 2,
        },
        device: SecurityDeviceKind::Cctv,
        district: District::MidLevels,
        guards_store: None,
        mount_height: 3.4,
    },
    SecurityDeviceAnchor {
        anchor: MapAnchor {
            id: "cctv_midlevels_l3",
            name: "CCTV Mid-Levels L3",
            kind: AnchorKind::Cctv,
            pos: Vec3::new(68.0, 16.25, -20.0),
            radius: 1.2,
            layer: 3,
        },
        device: SecurityDeviceKind::Cctv,
        district: District::MidLevels,
        guards_store: None,
        mount_height: 3.4,
    },
    SecurityDeviceAnchor {
        anchor: MapAnchor {
            id: "security_box_7cyber_des_voeux_west",
            name: "Neon Security Box 7-Cyber West",
            kind: AnchorKind::NeonSecurityBox,
            pos: Vec3::new(-81.90, 0.20, -18.80),
            radius: 1.2,
            layer: 0,
        },
        device: SecurityDeviceKind::NeonSecurityBox,
        district: District::DesVoeux,
        guards_store: Some("store_7cyber_des_voeux_west"),
        mount_height: 1.1,
    },
    SecurityDeviceAnchor {
        anchor: MapAnchor {
            id: "security_box_7cyber_des_voeux_north",
            name: "Neon Security Box 7-Cyber North",
            kind: AnchorKind::NeonSecurityBox,
            pos: Vec3::new(-66.50, 0.20, -6.35),
            radius: 1.2,
            layer: 0,
        },
        device: SecurityDeviceKind::NeonSecurityBox,
        district: District::DesVoeux,
        guards_store: Some("store_7cyber_des_voeux_north"),
        mount_height: 1.1,
    },
    SecurityDeviceAnchor {
        anchor: MapAnchor {
            id: "security_box_neon_pawn_des_voeux_east",
            name: "Neon Security Box Neon Pawn East",
            kind: AnchorKind::NeonSecurityBox,
            pos: Vec3::new(-48.30, 0.20, -17.85),
            radius: 1.2,
            layer: 0,
        },
        device: SecurityDeviceKind::NeonSecurityBox,
        district: District::DesVoeux,
        guards_store: Some("store_neon_pawn_des_voeux_east"),
        mount_height: 1.1,
    },
    SecurityDeviceAnchor {
        anchor: MapAnchor {
            id: "security_box_7cyber_lkf_lane",
            name: "Neon Security Box 7-Cyber LKF",
            kind: AnchorKind::NeonSecurityBox,
            pos: Vec3::new(32.30, 0.20, -80.60),
            radius: 1.2,
            layer: 0,
        },
        device: SecurityDeviceKind::NeonSecurityBox,
        district: District::LanKwaiFong,
        guards_store: Some("store_7cyber_lkf_lane"),
        mount_height: 1.1,
    },
    SecurityDeviceAnchor {
        anchor: MapAnchor {
            id: "security_box_neon_pawn_lkf_terrace",
            name: "Neon Security Box Neon Pawn Terrace",
            kind: AnchorKind::NeonSecurityBox,
            pos: Vec3::new(35.40, 6.20, -97.75),
            radius: 1.2,
            layer: 0,
        },
        device: SecurityDeviceKind::NeonSecurityBox,
        district: District::LanKwaiFong,
        guards_store: Some("store_neon_pawn_lkf_terrace"),
        mount_height: 1.1,
    },
    SecurityDeviceAnchor {
        anchor: MapAnchor {
            id: "breaker_des_voeux_west",
            name: "Streetlamp Breaker Des Voeux West",
            kind: AnchorKind::BreakerBox,
            pos: Vec3::new(-84.90, 0.20, -5.15),
            radius: 1.0,
            layer: 0,
        },
        device: SecurityDeviceKind::BreakerBox,
        district: District::DesVoeux,
        guards_store: None,
        mount_height: 1.3,
    },
    SecurityDeviceAnchor {
        anchor: MapAnchor {
            id: "breaker_des_voeux_mid",
            name: "Streetlamp Breaker Des Voeux Mid",
            kind: AnchorKind::BreakerBox,
            pos: Vec3::new(-49.10, 0.20, -5.15),
            radius: 1.0,
            layer: 0,
        },
        device: SecurityDeviceKind::BreakerBox,
        district: District::DesVoeux,
        guards_store: None,
        mount_height: 1.3,
    },
    SecurityDeviceAnchor {
        anchor: MapAnchor {
            id: "breaker_des_voeux_south",
            name: "Streetlamp Breaker Des Voeux South",
            kind: AnchorKind::BreakerBox,
            pos: Vec3::new(-85.00, 0.20, -18.05),
            radius: 1.0,
            layer: 0,
        },
        device: SecurityDeviceKind::BreakerBox,
        district: District::DesVoeux,
        guards_store: None,
        mount_height: 1.3,
    },
    SecurityDeviceAnchor {
        anchor: MapAnchor {
            id: "breaker_queens_road_lkf",
            name: "Streetlamp Breaker Queen's Road",
            kind: AnchorKind::BreakerBox,
            pos: Vec3::new(-8.90, 0.20, -54.0),
            radius: 1.0,
            layer: 0,
        },
        device: SecurityDeviceKind::BreakerBox,
        district: District::QueensRoad,
        guards_store: None,
        mount_height: 1.3,
    },
    SecurityDeviceAnchor {
        anchor: MapAnchor {
            id: "bribe_terminal_lkf_alley",
            name: "Bribe Terminal LKF Alley",
            kind: AnchorKind::BribeTerminal,
            pos: Vec3::new(25.0, 0.20, -79.40),
            radius: 1.4,
            layer: 0,
        },
        device: SecurityDeviceKind::BribeTerminal,
        district: District::LanKwaiFong,
        guards_store: None,
        mount_height: 1.0,
    },
    SecurityDeviceAnchor {
        anchor: MapAnchor {
            id: "bribe_terminal_garage",
            name: "Bribe Terminal Black-Market Garage",
            kind: AnchorKind::BribeTerminal,
            pos: Vec3::new(43.20, 0.20, -35.90),
            radius: 1.4,
            layer: 0,
        },
        device: SecurityDeviceKind::BribeTerminal,
        district: District::EastMarket,
        guards_store: None,
        mount_height: 1.0,
    },
    SecurityDeviceAnchor {
        anchor: MapAnchor {
            id: "bribe_terminal_tram_stop",
            name: "Bribe Terminal Tram Stop",
            kind: AnchorKind::BribeTerminal,
            pos: Vec3::new(-64.80, 0.20, -12.0),
            radius: 1.4,
            layer: 0,
        },
        device: SecurityDeviceKind::BribeTerminal,
        district: District::DesVoeux,
        guards_store: None,
        mount_height: 1.0,
    },
];

/// Six beats of the armoured cash run along the Des Voeux tramway.
pub const CASH_ROUTE_WAYPOINTS: [RouteWaypoint; 6] = [
    RouteWaypoint {
        anchor: MapAnchor {
            id: "cash_route_tram_depot_gate",
            name: "Tram Depot Gate",
            kind: AnchorKind::CashRoute,
            pos: Vec3::new(-86.0, 0.10, -14.8),
            radius: 3.0,
            layer: 0,
        },
        route: ARMORED_CASH_ROUTE,
        order: 0,
        action: CashRouteAction::Start,
    },
    RouteWaypoint {
        anchor: MapAnchor {
            id: "cash_route_armored_pickup",
            name: "Armored Cash Pickup",
            kind: AnchorKind::CashRoute,
            pos: Vec3::new(-74.0, 0.10, -14.8),
            radius: 3.0,
            layer: 0,
        },
        route: ARMORED_CASH_ROUTE,
        order: 1,
        action: CashRouteAction::Pickup,
    },
    RouteWaypoint {
        anchor: MapAnchor {
            id: "cash_route_tram_stop_transfer",
            name: "Tram Stop Transfer",
            kind: AnchorKind::CashRoute,
            pos: Vec3::new(-62.0, 0.20, -12.0),
            radius: 3.5,
            layer: 0,
        },
        route: ARMORED_CASH_ROUTE,
        order: 2,
        action: CashRouteAction::Checkpoint,
    },
    RouteWaypoint {
        anchor: MapAnchor {
            id: "cash_route_market_curve",
            name: "Market Curve",
            kind: AnchorKind::CashRoute,
            pos: Vec3::new(-50.0, 0.10, -14.8),
            radius: 3.0,
            layer: 0,
        },
        route: ARMORED_CASH_ROUTE,
        order: 3,
        action: CashRouteAction::Checkpoint,
    },
    RouteWaypoint {
        anchor: MapAnchor {
            id: "cash_route_east_switch",
            name: "East Track Switch",
            kind: AnchorKind::CashRoute,
            pos: Vec3::new(-42.0, 0.10, -9.2),
            radius: 3.0,
            layer: 0,
        },
        route: ARMORED_CASH_ROUTE,
        order: 4,
        action: CashRouteAction::Checkpoint,
    },
    RouteWaypoint {
        anchor: MapAnchor {
            id: "cash_route_final_drop",
            name: "Des Voeux Cash Drop",
            kind: AnchorKind::CashRoute,
            pos: Vec3::new(-39.0, 0.10, -12.0),
            radius: 3.5,
            layer: 0,
        },
        route: ARMORED_CASH_ROUTE,
        order: 5,
        action: CashRouteAction::DropOff,
    },
];

/// Eleven mission beats: Neon Dragon (2), Mid-Levels inspection (3),
/// Des Voeux warehouse (2) and the tram heist to the MTR exit (4).
pub const MISSION_ANCHORS: [MissionAnchor; 11] = [
    MissionAnchor {
        anchor: MapAnchor {
            id: "mission_neon_dragon_entry",
            name: "Neon Dragon Entrance",
            kind: AnchorKind::Mission,
            pos: Vec3::new(12.0, 0.20, -79.40),
            radius: 2.5,
            layer: 0,
        },
        mission: MissionId::NeonDragon,
        stage: 0,
    },
    MissionAnchor {
        anchor: MapAnchor {
            id: "mission_neon_dragon_cashier",
            name: "Neon Dragon Cashier",
            kind: AnchorKind::Mission,
            // Upper storey of the den (see `v022_interiors::ROOMS`), not the
            // pavement below: the tribute is collected at the upper-floor cage.
            pos: Vec3::new(12.60, 3.55, -75.20),
            radius: 1.6,
            layer: 0,
        },
        mission: MissionId::NeonDragon,
        stage: 1,
    },
    MissionAnchor {
        anchor: MapAnchor {
            id: "mission_inspection_l2_skybridge",
            name: "L2 Skybridge Inspection",
            kind: AnchorKind::Mission,
            pos: Vec3::new(49.0, 10.95, -12.0),
            radius: 2.0,
            layer: 2,
        },
        mission: MissionId::MidLevelsInspection,
        stage: 0,
    },
    MissionAnchor {
        anchor: MapAnchor {
            id: "mission_inspection_l3_skybridge",
            name: "L3 Skybridge Inspection",
            kind: AnchorKind::Mission,
            pos: Vec3::new(50.0, 16.25, -26.5),
            radius: 2.0,
            layer: 3,
        },
        mission: MissionId::MidLevelsInspection,
        stage: 1,
    },
    MissionAnchor {
        anchor: MapAnchor {
            id: "mission_inspection_rooftop",
            name: "Rooftop Relay Inspection",
            kind: AnchorKind::Mission,
            pos: Vec3::new(66.0, 18.10, -31.0),
            radius: 2.0,
            layer: 3,
        },
        mission: MissionId::MidLevelsInspection,
        stage: 2,
    },
    MissionAnchor {
        anchor: MapAnchor {
            id: "mission_warehouse_contraband_crates",
            name: "Des Voeux Contraband Crates",
            kind: AnchorKind::Mission,
            pos: Vec3::new(-44.0, 0.20, -18.20),
            radius: 2.0,
            layer: 0,
        },
        mission: MissionId::DesVoeuxWarehouse,
        stage: 0,
    },
    MissionAnchor {
        anchor: MapAnchor {
            id: "mission_warehouse_loading_shutter",
            name: "Des Voeux Loading Shutter",
            kind: AnchorKind::Mission,
            pos: Vec3::new(-41.5, 0.20, -18.20),
            radius: 2.0,
            layer: 0,
        },
        mission: MissionId::DesVoeuxWarehouse,
        stage: 1,
    },
    MissionAnchor {
        anchor: MapAnchor {
            id: "mission_tram_heist_tram_stop",
            name: "Tram Heist Staging",
            kind: AnchorKind::Mission,
            pos: Vec3::new(-66.0, 0.20, -12.0),
            radius: 3.0,
            layer: 0,
        },
        mission: MissionId::TramHeist,
        stage: 0,
    },
    MissionAnchor {
        anchor: MapAnchor {
            id: "mission_tram_heist_east_switch",
            name: "Tram Heist East Switch",
            kind: AnchorKind::Mission,
            pos: Vec3::new(-43.0, 0.10, -9.2),
            radius: 2.5,
            layer: 0,
        },
        mission: MissionId::TramHeist,
        stage: 1,
    },
    MissionAnchor {
        anchor: MapAnchor {
            id: "mission_tram_heist_lkf_junction",
            name: "Tram Heist LKF Junction",
            kind: AnchorKind::Mission,
            pos: Vec3::new(8.4, 0.20, -80.0),
            radius: 2.5,
            layer: 0,
        },
        mission: MissionId::TramHeist,
        stage: 2,
    },
    MissionAnchor {
        anchor: MapAnchor {
            id: "mission_tram_heist_mtr_exit",
            name: "Tram Heist MTR Exit",
            kind: AnchorKind::Mission,
            pos: Vec3::new(16.0, 0.25, -79.0),
            radius: 3.0,
            layer: 0,
        },
        mission: MissionId::TramHeist,
        stage: 3,
    },
];

/// Storefront the GTA sandbox starts and respawns at.
///
/// The 7-Cyber Des Voeux West shop fronts the Central pavement the v0.2.2
/// sandbox was authored around, so a wasted player wakes inside the open city
/// instead of the v0.2.0 CT plaza. Pinned by id so reordering [`STORES`] cannot
/// silently move the spawn.
pub const GTA_SPAWN_STORE_ID: &str = "store_7cyber_des_voeux_west";

/// GTA-mode spawn point: the [`GTA_SPAWN_STORE_ID`] pavement anchor, lifted onto
/// the modelled walking surface (feet height).
pub fn gta_spawn_point() -> Option<Vec3> {
    let store = STORES
        .iter()
        .find(|store| store.anchor.id == GTA_SPAWN_STORE_ID)?;
    let pos = store.anchor.pos + Vec3::new(0.0, 0.05, 0.0);
    inside_playable_bounds(pos).then_some(pos)
}

/// A diegetic objective prop placed at a mission anchor.
///
/// `item` is a `loot_manifest.json` id so every prop reuses the shipped
/// `assets/models/loot/<id>/<id>.glb` crate/terminal geometry — no bespoke
/// mission geometry is invented here.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MissionPropSite {
    /// Mission beat the prop marks (a [`MISSION_ANCHORS`] anchor id).
    pub anchor_id: &'static str,
    /// `assets/models/loot` item id from the manifest.
    pub item: &'static str,
    /// Floor-relative placement offset from the anchor, metres.
    pub offset: Vec3,
    pub yaw: f32,
    pub scale: f32,
}

/// One prop per mission beat, so every objective venue has diegetic geometry.
/// The cash-route and fixer anchors are included because two contracts stage
/// objectives there rather than at a [`MISSION_ANCHORS`] beat.
///
/// `loot_manifest.json` only ships crates, tags and weapon mods; missions that
/// would want a bespoke model (the Neon Dragon cashier cage, the data-core
/// shrine terminal, the harbour manifest board) reuse the closest crate/terminal
/// case and are listed in the build report as a known prop gap.
pub const MISSION_PROPS: [MissionPropSite; 14] = [
    MissionPropSite {
        anchor_id: "mission_neon_dragon_entry",
        item: "tech_crate_01",
        offset: Vec3::new(1.10, 0.0, 0.40),
        yaw: 0.35,
        scale: 1.0,
    },
    MissionPropSite {
        anchor_id: "mission_neon_dragon_cashier",
        item: "intel_crate_01",
        offset: Vec3::new(0.90, 0.0, -0.60),
        yaw: 1.20,
        scale: 1.0,
    },
    MissionPropSite {
        anchor_id: "mission_inspection_l2_skybridge",
        item: "tech_crate_02",
        offset: Vec3::new(0.90, 0.0, -0.80),
        yaw: 0.0,
        scale: 1.0,
    },
    MissionPropSite {
        anchor_id: "mission_inspection_l3_skybridge",
        item: "tech_crate_02",
        offset: Vec3::new(0.80, 0.0, -0.70),
        yaw: 0.0,
        scale: 1.0,
    },
    MissionPropSite {
        anchor_id: "mission_inspection_rooftop",
        item: "tech_crate_01",
        offset: Vec3::new(-0.80, 0.0, 0.90),
        yaw: 0.70,
        scale: 1.0,
    },
    MissionPropSite {
        anchor_id: "mission_warehouse_contraband_crates",
        item: "tech_crate_01",
        offset: Vec3::new(1.80, 0.0, 0.40),
        yaw: 0.20,
        scale: 1.15,
    },
    MissionPropSite {
        anchor_id: "mission_warehouse_loading_shutter",
        item: "intel_crate_01",
        offset: Vec3::new(-1.40, 0.0, 0.60),
        yaw: 1.90,
        scale: 1.0,
    },
    MissionPropSite {
        anchor_id: "mission_tram_heist_tram_stop",
        item: "intel_crate_01",
        offset: Vec3::new(1.60, 0.0, 0.80),
        yaw: 0.45,
        scale: 1.0,
    },
    MissionPropSite {
        anchor_id: "mission_tram_heist_east_switch",
        item: "tech_crate_02",
        offset: Vec3::new(0.0, 0.0, 1.40),
        yaw: 2.30,
        scale: 1.0,
    },
    MissionPropSite {
        anchor_id: "mission_tram_heist_lkf_junction",
        item: "tech_crate_01",
        offset: Vec3::new(1.20, 0.0, 0.60),
        yaw: 0.90,
        scale: 1.0,
    },
    MissionPropSite {
        anchor_id: "mission_tram_heist_mtr_exit",
        item: "intel_crate_01",
        offset: Vec3::new(-1.20, 0.0, 0.50),
        yaw: 0.10,
        scale: 1.0,
    },
    // Canal Courier stages two objectives on the tramway beats and hands off to
    // Kieran at his bank underpass.
    MissionPropSite {
        anchor_id: "cash_route_armored_pickup",
        item: "intel_crate_01",
        offset: Vec3::new(1.40, 0.0, 0.60),
        yaw: 0.55,
        scale: 1.0,
    },
    MissionPropSite {
        anchor_id: "cash_route_tram_stop_transfer",
        item: "tech_crate_02",
        offset: Vec3::new(-1.20, 0.0, 0.80),
        yaw: 1.40,
        scale: 1.0,
    },
    MissionPropSite {
        anchor_id: "fixer_kieran_vance",
        item: "intel_crate_01",
        offset: Vec3::new(1.00, 0.0, 0.50),
        yaw: 0.30,
        scale: 1.0,
    },
];

/// World placement of one mission prop: anchor floor plus its offset.
pub fn mission_prop_position(site: &MissionPropSite) -> Option<Vec3> {
    anchor_by_id(site.anchor_id).map(|anchor| anchor.pos + site.offset)
}

pub fn mission_props() -> &'static [MissionPropSite] {
    &MISSION_PROPS
}

/// Props placed at `anchor_id` (usually one).
pub fn mission_props_for(anchor_id: &str) -> impl Iterator<Item = &'static MissionPropSite> {
    MISSION_PROPS
        .iter()
        .filter(move |site| site.anchor_id == anchor_id)
}

/// Turf War and VIP Cash Drop volumes. The Mid-Levels plaza is the Phase 4a
/// drone-drop stage; the LKF terrace stays as a second drop venue.
pub const EVENT_AREAS: [EventArea; 3] = [
    EventArea {
        anchor: MapAnchor {
            id: "event_turf_war_des_voeux_tramway",
            name: "Des Voeux Tramway Turf War",
            kind: AnchorKind::EventArea,
            pos: Vec3::new(-63.0, 0.10, -12.0),
            radius: 21.0,
            layer: 0,
        },
        event: EventKind::TurfWar,
        half_extents: Vec3::new(21.0, 3.0, 8.0),
    },
    EventArea {
        anchor: MapAnchor {
            id: "event_vip_cash_drop_midlevels_plaza",
            name: "Mid-Levels Plaza VIP Cash Drop",
            kind: AnchorKind::EventArea,
            pos: Vec3::new(49.0, 10.95, -12.0),
            radius: 9.0,
            layer: 2,
        },
        event: EventKind::VipCashDrop,
        half_extents: Vec3::new(9.0, 3.0, 3.0),
    },
    EventArea {
        anchor: MapAnchor {
            id: "event_vip_cash_drop_lkf_terrace",
            name: "LKF Terrace VIP Cash Drop",
            kind: AnchorKind::EventArea,
            pos: Vec3::new(24.0, 6.20, -100.50),
            radius: 10.0,
            layer: 0,
        },
        event: EventKind::VipCashDrop,
        half_extents: Vec3::new(10.0, 3.0, 3.0),
    },
];

/// Number of [`MapAnchor`] rows exposed by this module.
pub const GTA_ANCHOR_COUNT: usize = STORES.len() * 3
    + FIXERS.len()
    + SECURITY_DEVICES.len()
    + CASH_ROUTE_WAYPOINTS.len()
    + MISSION_ANCHORS.len()
    + EVENT_AREAS.len();

/// Per-category counts used by logs, tests and the phase report.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct AnchorCounts {
    pub storefronts: usize,
    pub store_registers: usize,
    pub store_safes: usize,
    pub fixers: usize,
    pub cctv: usize,
    pub neon_security_boxes: usize,
    pub breaker_boxes: usize,
    pub bribe_terminals: usize,
    pub cash_route_waypoints: usize,
    pub mission_anchors: usize,
    pub event_areas: usize,
}

impl AnchorCounts {
    pub const fn total(&self) -> usize {
        self.storefronts
            + self.store_registers
            + self.store_safes
            + self.fixers
            + self.cctv
            + self.neon_security_boxes
            + self.breaker_boxes
            + self.bribe_terminals
            + self.cash_route_waypoints
            + self.mission_anchors
            + self.event_areas
    }
}

pub fn anchor_counts() -> AnchorCounts {
    let count_device = |kind: SecurityDeviceKind| {
        SECURITY_DEVICES
            .iter()
            .filter(|device| device.device == kind)
            .count()
    };
    AnchorCounts {
        storefronts: STORES.len(),
        store_registers: STORES.len(),
        store_safes: STORES.len(),
        fixers: FIXERS.len(),
        cctv: count_device(SecurityDeviceKind::Cctv),
        neon_security_boxes: count_device(SecurityDeviceKind::NeonSecurityBox),
        breaker_boxes: count_device(SecurityDeviceKind::BreakerBox),
        bribe_terminals: count_device(SecurityDeviceKind::BribeTerminal),
        cash_route_waypoints: CASH_ROUTE_WAYPOINTS.len(),
        mission_anchors: MISSION_ANCHORS.len(),
        event_areas: EVENT_AREAS.len(),
    }
}

pub fn stores() -> &'static [StoreAnchor] {
    &STORES
}

pub fn store(id_or_name: &str) -> Option<&'static StoreAnchor> {
    STORES.iter().find(|store| {
        store.anchor.id == id_or_name || store.anchor.name.eq_ignore_ascii_case(id_or_name)
    })
}

/// Resolves a storefront, register or safe id back to its [`StoreAnchor`].
pub fn store_by_anchor(anchor_id: &str) -> Option<&'static StoreAnchor> {
    STORES.iter().find(|store| {
        store.anchor.id == anchor_id || store.register.id == anchor_id || store.safe.id == anchor_id
    })
}

pub fn fixers() -> &'static [FixerAnchor] {
    &FIXERS
}

pub fn fixer(id_or_name: &str) -> Option<&'static FixerAnchor> {
    FIXERS.iter().find(|fixer| {
        fixer.anchor.id == id_or_name || fixer.anchor.name.eq_ignore_ascii_case(id_or_name)
    })
}

pub fn security_devices() -> &'static [SecurityDeviceAnchor] {
    &SECURITY_DEVICES
}

pub fn security_device(id_or_name: &str) -> Option<&'static SecurityDeviceAnchor> {
    SECURITY_DEVICES.iter().find(|device| {
        device.anchor.id == id_or_name || device.anchor.name.eq_ignore_ascii_case(id_or_name)
    })
}

pub fn cash_route_waypoints() -> &'static [RouteWaypoint] {
    resolved_waypoints()
}

pub fn cash_route_waypoint(id: &str) -> Option<&'static RouteWaypoint> {
    resolved_waypoints()
        .iter()
        .find(|waypoint| waypoint.anchor.id == id)
}

/// Waypoints with the v0.2.4 resolved anchor positions applied once.
fn resolved_waypoints() -> &'static [RouteWaypoint; 6] {
    static TABLE: std::sync::OnceLock<[RouteWaypoint; 6]> = std::sync::OnceLock::new();
    TABLE.get_or_init(|| {
        let mut table = CASH_ROUTE_WAYPOINTS;
        for waypoint in table.iter_mut() {
            waypoint.anchor = resolved(waypoint.anchor);
        }
        table
    })
}

pub fn mission_anchors() -> &'static [MissionAnchor] {
    &MISSION_ANCHORS
}

pub fn mission_anchors_for(mission: MissionId) -> impl Iterator<Item = &'static MissionAnchor> {
    MISSION_ANCHORS
        .iter()
        .filter(move |anchor| anchor.mission == mission)
}

pub fn mission_anchor(id_or_name: &str) -> Option<&'static MissionAnchor> {
    MISSION_ANCHORS.iter().find(|anchor| {
        anchor.anchor.id == id_or_name || anchor.anchor.name.eq_ignore_ascii_case(id_or_name)
    })
}

pub fn event_areas() -> &'static [EventArea] {
    &EVENT_AREAS
}

pub fn event_area(event: EventKind) -> Option<&'static EventArea> {
    EVENT_AREAS.iter().find(|area| area.event == event)
}

/// Index of the canonical event volume for a kind (the first matching row).
///
/// The rules store a plain `usize` anchor, so hosts and rules share this map
/// instead of assuming a fixed row order.
pub fn event_area_index(event: EventKind) -> Option<usize> {
    EVENT_AREAS.iter().position(|area| area.event == event)
}

/// Every anchor row, including shop registers/safes and event centres,
/// **before** v0.2.4 resolution.  The world compiler reads this table for its
/// migration ledger; runtime callers must use [`all_anchors`].
pub(crate) fn all_anchors_raw() -> impl Iterator<Item = MapAnchor> {
    STORES
        .iter()
        .flat_map(|store| [store.anchor, store.register, store.safe])
        .chain(FIXERS.iter().map(|fixer| fixer.anchor))
        .chain(SECURITY_DEVICES.iter().map(|device| device.anchor))
        .chain(CASH_ROUTE_WAYPOINTS.iter().map(|waypoint| waypoint.anchor))
        .chain(MISSION_ANCHORS.iter().map(|mission| mission.anchor))
        .chain(EVENT_AREAS.iter().map(|area| area.anchor))
}

/// Applies the v0.2.4 resolved position for one authored anchor.
///
/// The hard-coded tables stay the authored input, but every runtime lookup goes
/// through the compiler so a future district can move an anchor with a ledger
/// row instead of editing coordinates in place.
fn resolved(anchor: MapAnchor) -> MapAnchor {
    match crate::city_chunks::district_plan::resolve_world_anchor(anchor.id) {
        Some(row) => MapAnchor {
            pos: row.pos,
            ..anchor
        },
        None => anchor,
    }
}

/// Every anchor row, resolved through the v0.2.4 world compiler.
pub fn all_anchors() -> impl Iterator<Item = MapAnchor> {
    all_anchors_raw().map(resolved)
}

pub fn anchor_by_id(id: &str) -> Option<MapAnchor> {
    all_anchors().find(|anchor| anchor.id == id)
}

/// True when `pos` lies inside the shared v0.2.1 playable envelope.
pub fn inside_playable_bounds(pos: Vec3) -> bool {
    pos.x >= PLAYABLE_BOUNDS_MIN.x
        && pos.x <= PLAYABLE_BOUNDS_MAX.x
        && pos.y >= PLAYABLE_BOUNDS_MIN.y
        && pos.y <= PLAYABLE_BOUNDS_MAX.y
        && pos.z >= PLAYABLE_BOUNDS_MIN.z
        && pos.z <= PLAYABLE_BOUNDS_MAX.z
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Modelled walkable surfaces used by this catalogue.  The tolerance covers
    /// the existing anchor convention of sitting ~0.15 m above a deck top.
    const WALKABLE_FLOOR_LEVELS: [f32; 8] = [0.10, 0.20, 0.25, 3.55, 6.20, 10.95, 16.25, 18.10];
    const FLOOR_TOLERANCE: f32 = 0.20;

    #[test]
    fn anchor_ids_are_unique() {
        let mut ids: Vec<&str> = all_anchors().map(|anchor| anchor.id).collect();
        assert_eq!(ids.len(), GTA_ANCHOR_COUNT);
        ids.sort_unstable();
        let total = ids.len();
        ids.dedup();
        assert_eq!(ids.len(), total, "duplicate GTA anchor id");
    }

    #[test]
    fn anchor_names_are_unique() {
        let mut names: Vec<&str> = all_anchors().map(|anchor| anchor.name).collect();
        names.sort_unstable();
        let total = names.len();
        names.dedup();
        assert_eq!(names.len(), total, "duplicate GTA anchor name");
    }

    #[test]
    fn anchors_are_inside_playable_bounds() {
        for anchor in all_anchors() {
            assert!(
                inside_playable_bounds(anchor.pos),
                "{} at {:?} escapes {:?}..{:?}",
                anchor.id,
                anchor.pos,
                PLAYABLE_BOUNDS_MIN,
                PLAYABLE_BOUNDS_MAX
            );
        }
        for area in event_areas() {
            assert!(
                inside_playable_bounds(area.min()),
                "{} min {:?} escapes bounds",
                area.anchor.id,
                area.min()
            );
            assert!(
                inside_playable_bounds(area.max()),
                "{} max {:?} escapes bounds",
                area.anchor.id,
                area.max()
            );
        }
    }

    #[test]
    fn anchors_sit_on_known_walkable_floor_levels() {
        for anchor in all_anchors() {
            assert!(
                WALKABLE_FLOOR_LEVELS
                    .iter()
                    .any(|level| (anchor.pos.y - level).abs() <= FLOOR_TOLERANCE),
                "{} at y={:.2} is not on a modelled walkable floor",
                anchor.id,
                anchor.pos.y
            );
            assert!(
                anchor.radius > 0.0,
                "{} has no interaction radius",
                anchor.id
            );
        }
        for area in event_areas() {
            assert!(
                WALKABLE_FLOOR_LEVELS
                    .iter()
                    .any(|level| (area.anchor.pos.y - level).abs() <= FLOOR_TOLERANCE),
                "{} event centre is not on a walkable floor",
                area.anchor.id
            );
        }
    }

    #[test]
    fn store_register_and_safe_are_local_to_the_storefront() {
        for store in stores() {
            assert_eq!(store.register.kind, AnchorKind::StoreRegister);
            assert_eq!(store.safe.kind, AnchorKind::StoreSafe);
            assert_eq!(store.register.layer, store.anchor.layer);
            assert_eq!(store.safe.layer, store.anchor.layer);
            assert!(
                (store.register.pos - store.anchor.pos).length() <= 3.0,
                "{} register is too far from the storefront",
                store.anchor.id
            );
            assert!(
                (store.safe.pos - store.anchor.pos).length() <= 3.0,
                "{} safe is too far from the storefront",
                store.anchor.id
            );
        }
    }

    #[test]
    fn cash_route_orders_are_monotonic_and_bracketed() {
        let waypoints = cash_route_waypoints();
        assert_eq!(waypoints.len(), 6);
        assert_eq!(waypoints[0].action, CashRouteAction::Start);
        assert_eq!(
            waypoints.last().map(|waypoint| waypoint.action),
            Some(CashRouteAction::DropOff)
        );
        for pair in waypoints.windows(2) {
            assert_eq!(pair[0].route, ARMORED_CASH_ROUTE);
            assert_eq!(pair[1].route, ARMORED_CASH_ROUTE);
            assert!(pair[0].order < pair[1].order, "cash route order regression");
        }
    }

    #[test]
    fn lookup_apis_resolve_every_category() {
        assert_eq!(stores().len(), 5);
        assert!(store("7-Cyber Des Voeux West").is_some());
        assert!(store("store_neon_pawn_lkf_terrace").is_some());
        assert!(
            store_by_anchor("store_7cyber_lkf_lane_register")
                .is_some_and(|store| store.anchor.id == "store_7cyber_lkf_lane")
        );

        assert_eq!(fixers().len(), 4);
        for name in ["Auntie Mei", "Kieran Vance", "Zero-Nine", "Big Fai"] {
            assert!(fixer(name).is_some(), "missing fixer {name}");
        }
        assert_eq!(fixer("Zero-Nine").unwrap().role, FixerRole::Rigger);

        assert_eq!(security_devices().len(), 18);
        assert_eq!(
            security_device("CCTV LKF Terrace").unwrap().device,
            SecurityDeviceKind::Cctv
        );

        assert_eq!(
            cash_route_waypoint("cash_route_final_drop").unwrap().order,
            5
        );
        assert_eq!(mission_anchors_for(MissionId::NeonDragon).count(), 2);
        assert_eq!(
            mission_anchors_for(MissionId::MidLevelsInspection).count(),
            3
        );
        assert_eq!(mission_anchors_for(MissionId::DesVoeuxWarehouse).count(), 2);
        assert_eq!(mission_anchors_for(MissionId::TramHeist).count(), 4);
        assert_eq!(
            event_area(EventKind::TurfWar).unwrap().event,
            EventKind::TurfWar
        );
        assert_eq!(
            event_area(EventKind::VipCashDrop).unwrap().anchor.id,
            "event_vip_cash_drop_midlevels_plaza"
        );
        for kind in [EventKind::TurfWar, EventKind::VipCashDrop] {
            let index = event_area_index(kind).expect("event kind has a volume");
            assert_eq!(event_areas()[index].event, kind);
        }

        let counts = anchor_counts();
        assert_eq!(counts.total(), GTA_ANCHOR_COUNT);
        assert_eq!(counts.fixers, 4);
        assert_eq!(counts.cctv, 6);
        assert_eq!(counts.neon_security_boxes, 5);
        assert_eq!(counts.breaker_boxes, 4);
        assert_eq!(counts.bribe_terminals, 3);
        assert_eq!(counts.mission_anchors, 11);
        assert_eq!(counts.event_areas, 3);
        assert_eq!(
            anchor_by_id("fixer_big_fai").unwrap().kind,
            AnchorKind::Fixer
        );
        assert_eq!(all_anchors().count(), counts.total());
    }

    #[test]
    fn every_mission_anchor_has_a_loot_prop_from_the_manifest() {
        #[derive(serde::Deserialize)]
        struct Manifest {
            items: Vec<Item>,
        }
        #[derive(serde::Deserialize)]
        struct Item {
            id: String,
            glb: String,
        }
        let path = crate::runtime_paths::asset_path("assets/models/loot/loot_manifest.json");
        let raw = std::fs::read_to_string(&path)
            .unwrap_or_else(|err| panic!("{} is unreadable: {err}", path.display()));
        let manifest: Manifest = serde_json::from_str(&raw).expect("loot manifest parses");
        let ids: Vec<&str> = manifest.items.iter().map(|item| item.id.as_str()).collect();

        for anchor in mission_anchors() {
            let sites: Vec<&MissionPropSite> = mission_props_for(anchor.anchor.id).collect();
            assert_eq!(
                sites.len(),
                1,
                "{} should host exactly one objective prop",
                anchor.anchor.id
            );
            let site = sites[0];
            assert!(
                ids.contains(&site.item),
                "{} uses {} which is not a loot_manifest item",
                anchor.anchor.id,
                site.item
            );
            let item = manifest
                .items
                .iter()
                .find(|item| item.id == site.item)
                .expect("checked above");
            assert!(
                crate::runtime_paths::asset_path(&item.glb).exists(),
                "{} prop GLB {} is missing",
                anchor.anchor.id,
                item.glb
            );
            let pos = mission_prop_position(site).expect("anchor resolves");
            assert!(
                inside_playable_bounds(pos),
                "{} prop at {pos:?} escapes the playable bounds",
                anchor.anchor.id
            );
            assert!(
                WALKABLE_FLOOR_LEVELS
                    .iter()
                    .any(|level| (pos.y - level).abs() <= FLOOR_TOLERANCE),
                "{} prop at y={:.2} is not on a walkable floor",
                anchor.anchor.id,
                pos.y
            );
            assert!(
                pos.distance(anchor.anchor.pos) <= 2.5,
                "{} prop drifted away from its objective anchor",
                anchor.anchor.id
            );
        }
    }

    #[test]
    fn gta_spawn_is_the_storefront_pavement_not_the_ct_plaza() {
        let spawn = gta_spawn_point().expect("GTA spawn resolves on the HK map");
        assert!(
            inside_playable_bounds(spawn),
            "GTA spawn {spawn:?} escapes the playable bounds"
        );
        let store = store(GTA_SPAWN_STORE_ID).expect("spawn storefront exists");
        assert!(
            spawn.distance(store.anchor.pos) <= 0.5,
            "GTA spawn {spawn:?} drifted off the {GTA_SPAWN_STORE_ID} pavement"
        );
        // The v0.2.0 CT plaza must never be the GTA respawn again.
        let ct_plaza = Vec3::new(-0.8, 0.25, -42.0);
        assert!(
            spawn.distance(ct_plaza) > 20.0,
            "GTA spawn {spawn:?} is still the CT plaza"
        );
        assert!(
            WALKABLE_FLOOR_LEVELS
                .iter()
                .any(|level| (spawn.y - level).abs() <= FLOOR_TOLERANCE),
            "GTA spawn stands at y={:.2}, not on a walkable floor",
            spawn.y
        );
    }
}
