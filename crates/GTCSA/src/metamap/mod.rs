//! v0.2.3 workstream B — the city metamap, its spatial index and the traffic AI.
//!
//! The v0.2.2 driving layer hardcoded its lane network in
//! [`crate::map_hk_cyberpunk::v022_roads`]. A GTA3-sized downtown cannot live
//! that way, so the road network is now authored as a **serializable**
//! [`schema::CityMetaMap`] (chunks, districts, road classes, lanes with
//! adjacent-lane links, signalised intersections and parked-vehicle spawns) and
//! the driving layer derives its graph from it:
//!
//! * [`schema`] — the `serde` document, validation, signal phasing and the
//!   embedded Central hero-block fixture that replaces the old `NODE_SPECS` /
//!   `EDGE_SPECS` tables.
//! * [`spatial_index`] — a uniform 16 m hash grid over every lane with
//!   `nearest_lane` lookups and dynamic (parked-car) blockage tracking.
//! * [`traffic_ai`] — hierarchical A* over lanes (coarse intersection gates,
//!   fine lane search with lane-change edges), the Intelligent Driver Model and
//!   the deterministic ambient traffic pool.
//!
//! The final city document lives at `assets/maps/hk_downtown/metamap.json` and
//! belongs to workstream C1; the fixture here is the migration target for the
//! existing v0.2.2 network so lane / police / GTA behaviour does not move.

#![allow(dead_code)]

pub mod schema;
pub mod spatial_index;
pub mod traffic_ai;
pub mod w1_import;
pub mod walk_graph;
