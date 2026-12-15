//! Workstream G (integration) contract tests.
//!
//! These pin the seams between the C2 city expansion and the traffic / vehicle /
//! minimap / appearance workstreams, and freeze the v0.2.1 / v0.2.2 anchors the
//! roadmap says must never move.

use crate::character_custom::CharacterAppearance;
use crate::city_chunks::geography::{CITY_BOUNDS_MAX, CITY_BOUNDS_MIN, city_metamap};
use crate::map_hk_cyberpunk::{
    EXTRACTION_ANCHORS, HIGH_VALUE_LOOT_ANCHORS, PLAYABLE_BOUNDS_MAX, PLAYABLE_BOUNDS_MIN, fixers,
};
use crate::metamap::schema::LaneKindTag;
use crate::metamap::traffic_ai::{
    AMBIENT_SPAWN_MAX_M, AMBIENT_SPAWN_MIN_M, AmbientArchetype, TrafficQuality,
};
use crate::net_client::PlayerNetState;
use crate::vehicles::VehicleKind;
use glam::Vec3;

#[test]
fn city_bounds_expand_the_frozen_playable_bounds() {
    assert!(CITY_BOUNDS_MIN.x <= PLAYABLE_BOUNDS_MIN.x);
    assert!(CITY_BOUNDS_MIN.z <= PLAYABLE_BOUNDS_MIN.z);
    assert!(CITY_BOUNDS_MAX.x >= PLAYABLE_BOUNDS_MAX.x);
    assert!(CITY_BOUNDS_MAX.z >= PLAYABLE_BOUNDS_MAX.z);
    // The expansion is real estate, not a rename: the city is several times the
    // v0.2.1 hero block on both axes.
    let hero = (PLAYABLE_BOUNDS_MAX.x - PLAYABLE_BOUNDS_MIN.x)
        * (PLAYABLE_BOUNDS_MAX.z - PLAYABLE_BOUNDS_MIN.z);
    let city = (CITY_BOUNDS_MAX.x - CITY_BOUNDS_MIN.x) * (CITY_BOUNDS_MAX.z - CITY_BOUNDS_MIN.z);
    assert!(city > hero * 20.0);
}

#[test]
fn v021_extraction_anchors_are_untouched() {
    assert_eq!(EXTRACTION_ANCHORS.len(), 3);
    let expected = [
        ("exfil_midlevels_helipad", Vec3::new(62.0, 18.30, -24.0)),
        ("exfil_star_ferry_tunnel", Vec3::new(-88.0, 0.25, -12.0)),
        ("exfil_mtr_emergency_exit", Vec3::new(16.0, 0.25, -79.0)),
    ];
    for (anchor, (id, pos)) in EXTRACTION_ANCHORS.iter().zip(expected) {
        assert_eq!(anchor.id, id);
        assert_eq!(anchor.pos, pos);
    }
}

#[test]
fn v021_loot_and_v022_fixer_anchors_are_untouched() {
    assert_eq!(HIGH_VALUE_LOOT_ANCHORS.len(), 8);
    assert_eq!(HIGH_VALUE_LOOT_ANCHORS[0].id, "loot_colonial_bank_vault");
    assert_eq!(
        HIGH_VALUE_LOOT_ANCHORS[0].pos,
        Vec3::new(-62.0, 0.35, -18.9)
    );
    assert_eq!(fixers().len(), 4);
    assert_eq!(fixers()[0].anchor.id, "fixer_auntie_mei");
    assert_eq!(fixers()[0].anchor.pos, Vec3::new(23.4, 0.20, -80.40));
}

#[test]
fn four_authored_hero_chunks_survive_the_expansion() {
    let lots = crate::city_chunks::building_lots();
    assert_eq!(lots.authored_chunks().count(), 4);
    assert!(lots.generated_chunks().count() >= 50);
    assert_eq!(
        lots.chunks.len(),
        lots.authored_chunks().count() + lots.generated_chunks().count()
    );
}

#[test]
fn metamap_matches_the_committed_document() {
    let map = city_metamap();
    assert_eq!(map.lanes.len(), 783);
    assert_eq!(map.chunks.len(), 60);
    assert_eq!(map.parked_vehicles.len(), 87);
    let carriageways = map
        .lanes
        .iter()
        .filter(|lane| lane.lane_kind != LaneKindTag::Junction)
        .count();
    assert_eq!(carriageways, 421);
}

#[test]
fn traffic_annulus_and_pool_sizes_match_the_roadmap() {
    assert_eq!(AMBIENT_SPAWN_MIN_M, 80.0);
    assert_eq!(AMBIENT_SPAWN_MAX_M, 220.0);
    assert_eq!(TrafficQuality::Performance.pool_size(), 8);
    assert_eq!(TrafficQuality::Standard.pool_size(), 16);
    assert_eq!(TrafficQuality::Ultra.pool_size(), 24);
}

#[test]
fn ambient_archetypes_cover_the_four_civilian_bodies() {
    assert_eq!(AmbientArchetype::ALL.len(), 4);
    for archetype in AmbientArchetype::ALL {
        assert!(archetype.length_m() >= 4.0, "{archetype:?}");
        assert!(crate::vehicle_kind_from_asset(archetype.asset()).is_some());
    }
}

#[test]
fn drivable_kinds_keep_the_police_fleet() {
    assert_eq!(VehicleKind::ALL.len(), 7);
    assert_eq!(VehicleKind::CIVILIAN.len(), 4);
    for kind in VehicleKind::ALL {
        assert_eq!(crate::vehicle_kind_from_asset(kind.asset()), Some(kind));
        assert!(!kind.label().is_empty());
        assert!(kind.max_hp() > 0.0);
    }
    assert!(VehicleKind::ALL.len() > VehicleKind::CIVILIAN.len());
}

#[test]
fn appearance_wire_round_trips_through_ten_bytes() {
    for seed in 0u32..64 {
        let appearance = crate::appearance_for_seed(seed);
        let wire = appearance.to_net();
        assert_eq!(wire.len(), 10);
        let net = engine_core::CharacterAppearanceNet::from_bytes(wire);
        assert_eq!(net.to_bytes(), wire);
        let back = CharacterAppearance::from_net(net.to_bytes());
        assert_eq!(back, appearance.sanitized());
    }
}

#[test]
fn bot_appearances_stay_on_the_1_80_m_rig() {
    for seed in 0u32..256 {
        let appearance = crate::appearance_for_seed(seed);
        assert_eq!(appearance.build_preset, 0);
        assert!(appearance.base_rig_id < 7);
        assert_eq!(appearance.base_rig().height_m, 1.80);
    }
    assert_eq!(CharacterAppearance::DEFAULT.base_rig().height_m, 1.80);
}

#[test]
fn player_net_state_accepts_v022peers_without_appearance_or_vehicle() {
    let legacy = r#"{
        "pos": [1.0, 2.0, 3.0],
        "vel": [0.0, 0.0, 0.0],
        "yaw": 0.5,
        "pitch": -0.1,
        "body_yaw": 0.5,
        "crouch_t": 0.0,
        "pre_jump_t": 0.0,
        "grounded": true,
        "aim_blend": 0.0,
        "weapon_idx": 0,
        "hp": 100.0
    }"#;
    let state: PlayerNetState = serde_json::from_str(legacy).expect("legacy frame parses");
    assert_eq!(
        state.appearance.to_bytes(),
        CharacterAppearance::DEFAULT.to_net()
    );
    assert!(state.vehicle.is_none());
}

#[test]
fn player_net_state_carries_appearance_and_vehicle_additively() {
    let mut state = PlayerNetState::default();
    state.appearance = engine_core::CharacterAppearanceNet::from_bytes(
        CharacterAppearance {
            top_palette_idx: 5,
            headwear_id: 2,
            back_gear_id: 3,
            ..CharacterAppearance::DEFAULT
        }
        .to_net(),
    );
    state.vehicle = Some(engine_core::NetVehicleState {
        id: 7,
        kind: "hk_taxi".to_string(),
        position: [1.0, 0.5, 2.0],
        yaw: 0.25,
        velocity: [3.0, 0.0, 0.0],
        hp: 420.0,
        flags: engine_core::vehicle_flags::OCCUPIED,
    });
    let json = serde_json::to_value(&state).expect("state serialises");
    assert_eq!(json["appearance"].as_array().map(Vec::len), Some(10));
    assert_eq!(json["vehicle"]["kind"], "hk_taxi");
    // On foot the vehicle key is dropped entirely so v0.2.2 peers see no change.
    state.vehicle = None;
    let foot = serde_json::to_value(&state).expect("state serialises");
    assert!(foot.get("vehicle").is_none());
}

#[test]
fn minimap_document_is_bounded() {
    let map = city_metamap();
    let districts = crate::minimap_data::city_district_polygons(map);
    let lots = crate::city_chunks::building_lot_aabbs();
    let data = crate::minimap_data::build_minimap_data(map, &lots, &districts, &[]);
    assert!(!data.roads.is_empty());
    assert!(data.roads.len() <= map.lanes.len());
    assert_eq!(data.buildings.len(), lots.len());
    assert_eq!(data.districts.len(), map.chunks.len());
    assert_eq!(data.roads.len(), 421);
    // The renderer clamps any single frame to this budget and reports
    // `budget_hit`, so the HUD pool can never overflow.
    assert_eq!(engine_render::MINIMAP_VERTEX_BUDGET, 4096);
}
