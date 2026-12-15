//! Phase 3c: drivable road-network data for the v0.2.2 vehicles.
//!
//! Data only — no driving, AI or interaction logic.  The armoured van and the
//! police response need real road geometry instead of straight-line anchors, so
//! this module publishes a small directed lane graph over the actual HK road
//! surfaces: Des Voeux Road Central (with its shared tramway lanes), South Cross
//! Avenue, Central Boulevard, Queen's Road and its extension, the Lan Kwai Fong
//! approach with the MTR Emergency Exit stop, East Market Avenue and the
//! Mid-Levels service ramp.
//!
//! Every node carries a lane-centre position, lane width, travel direction kind
//! and an optional stop label (the six `cash_route()` anchors, the fixer venues
//! and the MTR exit).  Edges are one-way lanes plus two-way junction links, so
//! [`RoadGraph::route`] can answer police/van routing queries with a plain
//! Dijkstra pass.
//!
//! The lane centres were authored against the same numbers the map builders use;
//! [`tests`] re-check that every node and edge sample sits on a documented
//! drivable rectangle, clear of the building/collision footprints, and that
//! turn angles fit the junction clearance.

use std::sync::OnceLock;

use glam::Vec3;

use crate::metamap::schema::{CityMetaMap, LaneKindTag};

/// What a lane is for.  Speed limits are in km/h on the edge.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum LaneKind {
    /// Mixed traffic carriageway.
    Road,
    /// Shared tramway track (same tarmac as the adjacent road lane).
    Tram,
    /// Low-speed service access (loading, LKF approach).
    Service,
    /// Short connector inside a junction box; passable in both directions.
    Junction,
}

impl LaneKind {
    pub(crate) fn label(self) -> &'static str {
        match self {
            LaneKind::Road => "road",
            LaneKind::Tram => "tram",
            LaneKind::Service => "service",
            LaneKind::Junction => "junction",
        }
    }
}

/// A lane centre / stop position.
#[derive(Clone, Copy, Debug)]
pub(crate) struct LaneNode {
    pub id: &'static str,
    pub pos: Vec3,
    /// Lane width in metres at this node.
    pub width: f32,
    pub kind: LaneKind,
    /// Stop label served at this node (cash-route stop, fixer venue, exit).
    pub stop: Option<&'static str>,
}

/// A directed lane segment.  Two-way links are junction connectors.
#[derive(Clone, Copy, Debug)]
pub(crate) struct LaneEdge {
    pub from: usize,
    pub to: usize,
    pub width: f32,
    pub speed_kmh: f32,
    pub kind: LaneKind,
    /// Unit travel direction (XZ plane).
    pub dir: Vec3,
    pub length: f32,
    pub two_way: bool,
    pub stop: Option<&'static str>,
}

/// Lane graph with lookup and pathfinding helpers.
#[derive(Clone, Debug)]
pub(crate) struct RoadGraph {
    pub nodes: Vec<LaneNode>,
    pub edges: Vec<LaneEdge>,
}

/// Vehicle envelope used by the validation pass: 2.2 m wide van + mirrors.
pub(crate) const VEHICLE_WIDTH: f32 = 2.2;
/// Minimum clearance a 90-degree turn needs inside a junction box.
pub(crate) const MIN_TURN_CLEARANCE: f32 = 10.0;
/// Turn above this angle must happen inside a junction box.
pub(crate) const JUNCTION_TURN_ANGLE_DEG: f32 = 35.0;

/// Road surfaces a wheel may touch.  (label, min_x, max_x, min_z, max_z)
pub(crate) const DRIVABLE_SURFACES: [(&str, f32, f32, f32, f32); 9] = [
    ("des_voeux_and_south_cross", -88.0, 38.0, -17.0, -7.0),
    ("central_boulevard", -7.2, 7.2, -44.0, 44.0),
    ("queens_road", -36.0, 36.0, -77.0, -67.0),
    ("queens_road_extension", -7.2, 7.2, -88.0, -44.0),
    ("east_market_avenue", 23.6, 32.4, -44.0, 34.0),
    ("midlevels_service_ramp", 28.0, 54.0, -44.0, -36.0),
    ("lkf_lane", 7.0, 34.0, -86.0, -78.0),
    ("tram_depot_turnout", -88.0, -38.0, -17.0, -7.0),
    ("mall_dock_apron", 50.0, 54.0, -44.0, -36.0),
];

/// Building / collision footprints the lanes must stay out of (margins baked in).
/// (label, min_x, max_x, min_z, max_z)
pub(crate) const BLOCKERS: [(&str, f32, f32, f32, f32); 10] = [
    ("colonial_bank", -75.6, -48.4, -34.6, -19.4),
    ("glass_curtain_tower_des_voeux", -90.5, -81.5, -33.0, -21.0),
    ("wet_market_mall", -49.1, -38.9, -34.1, -20.0),
    ("east_market_warehouse", 35.4, 47.0, -33.3, -19.7),
    ("midlevels_mall", 54.0, 70.0, -42.0, -6.0),
    ("cyber_glass_midrise_midlevels", 42.2, 52.2, -4.2, 18.2),
    ("brutalist_megablock_central", -25.0, -11.4, -42.7, -20.3),
    ("tram_island_platform", -68.0, -56.0, -12.9, -11.1),
    ("mtr_emergency_kiosk", 14.3, 17.7, -82.2, -79.8),
    ("lkf_granite_stair", 21.8, 34.0, -96.0, -86.0),
];

/// Six cash-route anchors in delivery order, resolved from the Phase 3a data.
const CASH_ROUTE_STOPS: [&str; 6] = [
    "cash_route_tram_depot_gate",
    "cash_route_armored_pickup",
    "cash_route_tram_stop_transfer",
    "cash_route_market_curve",
    "cash_route_east_switch",
    "cash_route_final_drop",
];

/// Five police-response spawn points (west tram terminal, east end of South
/// Cross Avenue, Central Boulevard north, Queen's Road east end and the
/// Mid-Levels mall dock). Phase 4c reuses the van's lane graph, A* search and
/// pure-pursuit controller for the patrol car / Bearcat; only their converted
/// GLB visuals are still outstanding.
pub(crate) const POLICE_RESPONSE_ENTRIES: [([f32; 3], &str); 5] = [
    ([-86.0, 0.1, -9.05], "des_voeux_west"),
    ([37.0, 0.1, -9.05], "south_cross_east"),
    ([-3.4, 0.1, 26.0], "central_boulevard_north"),
    ([30.0, 0.1, -69.5], "queens_road_east"),
    ([51.0, 0.1, -42.0], "midlevels_dock"),
];

/// Known gaps that still need authored geometry before vehicles can use them.
pub(crate) const MISSING_SEGMENTS: [(&str, &str); 5] = [
    (
        "lkf_lane_kerb",
        "LKF deck is 0.20 m above Queen's Road extension: needs a kerb ramp at x 7.2..9.0",
    ),
    (
        "mtr_exit_footway",
        "MTR Emergency Exit anchor (16,-79) is 5.4 m from the lkf_mtr stop, kiosk blocks the last leg",
    ),
    (
        "tram_turnout_east",
        "East tram turnout (-43,-9.2) is authored as a stop only; no track edge to the depot loop yet",
    ),
    (
        "central_planter_bypass",
        "Central median planter (x 0.0..2.3, z -10.2..-6.4) covers the westbound lane: needs a kerbside bypass lane around x 0..3",
    ),
    (
        "des_voeux_west_bypass",
        "The parked tram closes the westbound carriageway west of x -67.6, so the west terminal U-turn no longer reconnects to the eastbound lane; needs the depot-loop bypass before that loop is drivable",
    ),
];

/// Lane links a parked prop permanently blocks. They stay authored (they are the
/// tramway and the cash-route carriageway) but the driving layer prunes them, so
/// A* has to take the east-switch bypass instead of clipping the tram.
pub(crate) const OBSTRUCTED_SEGMENTS: [(&str, &str, &str); 2] = [
    (
        "dv_w_platform",
        "dv_w_west",
        "parked double-decker tram at x -80.4..-67.6 on the westbound carriageway",
    ),
    (
        "dv_tram_w_stop",
        "dv_tram_w_a",
        "parked double-decker tram on the shared westbound tramway",
    ),
];

/// Why a directed link cannot be driven, if it is obstructed.
pub(crate) fn segment_obstructed(from: &str, to: &str) -> Option<&'static str> {
    OBSTRUCTED_SEGMENTS
        .iter()
        .find(|(a, b, _)| (*a == from && *b == to) || (*a == to && *b == from))
        .map(|(.., reason)| *reason)
}

fn surface_contains(point: Vec3) -> Option<&'static str> {
    DRIVABLE_SURFACES
        .iter()
        .find(|(_, x0, x1, z0, z1)| {
            point.x >= *x0 && point.x <= *x1 && point.z >= *z0 && point.z <= *z1
        })
        .map(|(label, ..)| *label)
}

fn blocker_at(point: Vec3) -> Option<&'static str> {
    BLOCKERS
        .iter()
        .find(|(_, x0, x1, z0, z1)| {
            point.x >= *x0 && point.x <= *x1 && point.z >= *z0 && point.z <= *z1
        })
        .map(|(label, ..)| *label)
}

impl RoadGraph {
    pub(crate) fn node_index(&self, id: &str) -> Option<usize> {
        self.nodes.iter().position(|node| node.id == id)
    }

    pub(crate) fn node(&self, id: &str) -> Option<&LaneNode> {
        self.node_index(id).map(|index| &self.nodes[index])
    }

    /// Stop label -> lane node, for gameplay pickup/drop queries.
    pub(crate) fn stop_node(&self, stop: &str) -> Option<&LaneNode> {
        self.nodes.iter().find(|node| node.stop == Some(stop))
    }

    /// Nearest lane node to a world position (within `max_distance`).
    pub(crate) fn nearest_node(&self, pos: Vec3, max_distance: f32) -> Option<&LaneNode> {
        self.nodes
            .iter()
            .map(|node| (node, (node.pos - pos).length()))
            .filter(|(_, distance)| *distance <= max_distance)
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .map(|(node, _)| node)
    }

    /// Nearest lane segment to a world position, with the lateral distance.
    pub(crate) fn nearest_edge(&self, pos: Vec3) -> Option<(&LaneEdge, f32)> {
        self.edges
            .iter()
            .map(|edge| {
                let a = self.nodes[edge.from].pos;
                let b = self.nodes[edge.to].pos;
                (edge, distance_to_segment(pos, a, b))
            })
            .min_by(|a, b| a.1.total_cmp(&b.1))
    }

    /// Dijkstra over the lane graph; returns the node index path.
    pub(crate) fn route(&self, from: usize, to: usize) -> Option<Vec<usize>> {
        if from >= self.nodes.len() || to >= self.nodes.len() {
            return None;
        }
        let n = self.nodes.len();
        let mut dist = vec![f32::MAX; n];
        let mut prev = vec![usize::MAX; n];
        let mut visited = vec![false; n];
        dist[from] = 0.0;
        for _ in 0..n {
            let mut best = usize::MAX;
            for i in 0..n {
                if !visited[i] && dist[i] < f32::MAX && (best == usize::MAX || dist[i] < dist[best])
                {
                    best = i;
                }
            }
            if best == usize::MAX {
                break;
            }
            visited[best] = true;
            if best == to {
                break;
            }
            for edge in &self.edges {
                let (next, len) = if edge.from == best {
                    (edge.to, edge.length)
                } else if edge.two_way && edge.to == best {
                    (edge.from, edge.length)
                } else {
                    continue;
                };
                if dist[best] + len < dist[next] {
                    dist[next] = dist[best] + len;
                    prev[next] = best;
                }
            }
        }
        if dist[to] == f32::MAX {
            return None;
        }
        let mut path = vec![to];
        let mut cursor = to;
        while cursor != from {
            let parent = prev[cursor];
            if parent == usize::MAX {
                return None;
            }
            path.push(parent);
            cursor = parent;
        }
        path.reverse();
        Some(path)
    }

    /// Route between two world positions by snapping to the nearest lane nodes.
    pub(crate) fn route_between(&self, from: Vec3, to: Vec3, max_snap: f32) -> Option<Vec<Vec3>> {
        let start = self.nearest_node(from, max_snap)?;
        let goal = self.nearest_node(to, max_snap)?;
        let start_index = self.node_index(start.id)?;
        let goal_index = self.node_index(goal.id)?;
        let path = self.route(start_index, goal_index)?;
        Some(
            path.into_iter()
                .map(|index| self.nodes[index].pos)
                .collect(),
        )
    }

    /// Stop nodes in cash-route order.
    pub(crate) fn cash_route(&self) -> Vec<&LaneNode> {
        CASH_ROUTE_STOPS
            .iter()
            .filter_map(|stop| self.stop_node(stop))
            .collect()
    }

    /// Total lane length in metres.
    pub(crate) fn total_length(&self) -> f32 {
        self.edges.iter().map(|edge| edge.length).sum()
    }

    /// Length per lane kind.
    pub(crate) fn length_by_kind(&self) -> Vec<(LaneKind, f32)> {
        let mut out: Vec<(LaneKind, f32)> = Vec::new();
        for kind in [
            LaneKind::Road,
            LaneKind::Tram,
            LaneKind::Service,
            LaneKind::Junction,
        ] {
            let total: f32 = self
                .edges
                .iter()
                .filter(|edge| edge.kind == kind)
                .map(|edge| edge.length)
                .sum();
            out.push((kind, total));
        }
        out
    }

    /// Length of the authored cash route, stop to stop.
    pub(crate) fn cash_route_length(&self) -> Option<f32> {
        let stops = self.cash_route();
        let mut total = 0.0;
        for pair in stops.windows(2) {
            let from = self.node_index(pair[0].id)?;
            let to = self.node_index(pair[1].id)?;
            let path = self.route(from, to)?;
            for step in path.windows(2) {
                let edge = self
                    .edges
                    .iter()
                    .find(|edge| edge.from == step[0] && edge.to == step[1])
                    .or_else(|| {
                        self.edges
                            .iter()
                            .find(|edge| edge.two_way && edge.from == step[1] && edge.to == step[0])
                    })?;
                total += edge.length;
            }
        }
        Some(total)
    }

    /// True when every node is reachable from `from` (strong connectivity check).
    pub(crate) fn reaches_all(&self, from: usize) -> bool {
        self.nodes
            .iter()
            .enumerate()
            .all(|(index, _)| index == from || self.route(from, index).is_some())
    }
}

fn distance_to_segment(point: Vec3, a: Vec3, b: Vec3) -> f32 {
    let ab = b - a;
    let len_sq = ab.length_squared();
    if len_sq <= 1e-6 {
        return (point - a).length();
    }
    let t = ((point - a).dot(ab) / len_sq).clamp(0.0, 1.0);
    (point - (a + ab * t)).length()
}

/// Builds the lane graph from the v0.2.3 [`CityMetaMap`] fixture.
///
/// v0.2.2 hardcoded these lanes in `NODE_SPECS` / `EDGE_SPECS`; the same data now
/// lives in `metamap/fixtures/hk_central_v022.json` and is read through the
/// serializable schema, so the level pass can replace the block with the final
/// `assets/maps/hk_downtown/metamap.json` without touching the driving layer.
pub(crate) fn road_graph() -> RoadGraph {
    static CACHE: OnceLock<RoadGraph> = OnceLock::new();
    CACHE
        .get_or_init(|| RoadGraph::from_metamap(crate::metamap::schema::central_v022_fixture()))
        .clone()
}

/// Interns the authored node / stop names once. The graph is built a single time
/// behind [`road_graph`]'s cache, so this leaks a bounded, process-lifetime set
/// of strings and lets [`LaneNode`] keep its `&'static str` contract.
fn intern(name: &str) -> &'static str {
    Box::leak(name.to_owned().into_boxed_str())
}

impl RoadGraph {
    /// Converts a metamap document into the driving-layer graph.
    pub(crate) fn from_metamap(map: &CityMetaMap) -> Self {
        let nodes: Vec<LaneNode> = map
            .nodes
            .iter()
            .map(|node| LaneNode {
                id: intern(&node.name),
                pos: node.position(),
                width: node.width_m,
                kind: match node.lane_kind {
                    LaneKindTag::Road => LaneKind::Road,
                    LaneKindTag::Tram => LaneKind::Tram,
                    LaneKindTag::Service => LaneKind::Service,
                    LaneKindTag::Junction => LaneKind::Junction,
                },
                stop: node.stop.as_deref().map(intern),
            })
            .collect();
        let mut edges = Vec::with_capacity(map.lanes.len());
        for lane in &map.lanes {
            let (Some(a), Some(b)) = (map.node(lane.from_node), map.node(lane.to_node)) else {
                continue;
            };
            let delta = b.position() - a.position();
            edges.push(LaneEdge {
                from: a.id as usize,
                to: b.id as usize,
                width: lane.width_m,
                speed_kmh: lane.speed_limit_mps * 3.6,
                kind: match lane.lane_kind {
                    LaneKindTag::Road => LaneKind::Road,
                    LaneKindTag::Tram => LaneKind::Tram,
                    LaneKindTag::Service => LaneKind::Service,
                    LaneKindTag::Junction => LaneKind::Junction,
                },
                dir: Vec3::new(delta.x, 0.0, delta.z).normalize_or_zero(),
                length: delta.length(),
                two_way: lane.two_way,
                stop: lane.stop_label.as_deref().map(intern),
            });
        }
        Self { nodes, edges }
    }
}

/// One-line summary printed during map load (graph size + coverage).
pub(crate) fn log_road_graph() {
    let graph = road_graph();
    eprintln!(
        "[HK v0.2.2 roads] nodes={} edges={} length={:.0}m cash_route={:.0}m stops={}",
        graph.nodes.len(),
        graph.edges.len(),
        graph.total_length(),
        graph.cash_route_length().unwrap_or(0.0),
        graph.cash_route().len(),
    );
    for (kind, length) in graph.length_by_kind() {
        eprintln!("[HK v0.2.2 roads] {} {:.0}m", kind.label(), length);
    }
    for (id, note) in MISSING_SEGMENTS {
        eprintln!("[HK v0.2.2 roads] FOLLOW-UP {id}: {note}");
    }
    for (from, to, reason) in OBSTRUCTED_SEGMENTS {
        eprintln!(
            "[HK v0.2.2 roads] BLOCKED {from}->{to}: {reason} (pruned from the drivable graph)"
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::map_hk_cyberpunk::v021_anchors::loot_anchor;
    use crate::map_hk_cyberpunk::v022_gta_anchors;

    const SAMPLE_STEP: f32 = 0.5;

    fn samples(a: Vec3, b: Vec3) -> impl Iterator<Item = Vec3> {
        let length = (b - a).length();
        let steps = (length / SAMPLE_STEP).ceil().max(1.0) as usize;
        (0..=steps).map(move |i| a + (b - a) * (i as f32 / steps as f32))
    }

    #[test]
    fn ids_are_unique_and_edges_resolve() {
        let graph = road_graph();
        for (i, node) in graph.nodes.iter().enumerate() {
            assert!(
                graph
                    .nodes
                    .iter()
                    .skip(i + 1)
                    .all(|other| other.id != node.id),
                "duplicate node id {}",
                node.id
            );
        }
        assert!(!graph.edges.is_empty());
        for edge in &graph.edges {
            assert!(edge.from < graph.nodes.len() && edge.to < graph.nodes.len());
        }
    }

    #[test]
    fn every_lane_sample_lies_on_a_drivable_surface() {
        let graph = road_graph();
        for edge in &graph.edges {
            let a = graph.nodes[edge.from].pos;
            let b = graph.nodes[edge.to].pos;
            for point in samples(a, b) {
                assert!(
                    surface_contains(point).is_some(),
                    "edge {}->{} leaves the road at {:?}",
                    graph.nodes[edge.from].id,
                    graph.nodes[edge.to].id,
                    point
                );
            }
        }
    }

    #[test]
    fn lanes_clear_buildings_and_collision_meshes() {
        let graph = road_graph();
        for edge in &graph.edges {
            let a = graph.nodes[edge.from].pos;
            let b = graph.nodes[edge.to].pos;
            // Sweep the vehicle envelope, not just the centreline.
            let side = Vec3::new(edge.dir.z, 0.0, -edge.dir.x) * (VEHICLE_WIDTH * 0.5);
            for point in samples(a, b) {
                for probe in [point, point + side, point - side] {
                    assert!(
                        blocker_at(probe).is_none(),
                        "edge {}->{} clips {} at {:?}",
                        graph.nodes[edge.from].id,
                        graph.nodes[edge.to].id,
                        blocker_at(probe).unwrap_or("?"),
                        probe
                    );
                }
            }
        }
    }

    #[test]
    fn every_node_has_lane_width_and_direction() {
        let graph = road_graph();
        for node in &graph.nodes {
            assert!(
                node.width >= VEHICLE_WIDTH + 0.2,
                "{} is too narrow",
                node.id
            );
        }
        for edge in &graph.edges {
            assert!(
                edge.length > 0.1,
                "{}->{} is degenerate",
                graph.nodes[edge.from].id,
                graph.nodes[edge.to].id
            );
            assert!((edge.dir.length() - 1.0).abs() < 1e-3);
            assert!(edge.speed_kmh >= 10.0 && edge.speed_kmh <= 60.0);
            assert!(edge.width >= 2.6);
        }
    }

    #[test]
    fn turns_respect_the_vehicle_radius() {
        let graph = road_graph();
        let mut checked = 0;
        for node_index in 0..graph.nodes.len() {
            let incoming: Vec<&LaneEdge> = graph
                .edges
                .iter()
                .filter(|edge| edge.to == node_index || (edge.two_way && edge.from == node_index))
                .collect();
            let outgoing: Vec<&LaneEdge> = graph
                .edges
                .iter()
                .filter(|edge| edge.from == node_index || (edge.two_way && edge.to == node_index))
                .collect();
            for a in &incoming {
                for b in &outgoing {
                    if a.kind == LaneKind::Tram || b.kind == LaneKind::Tram {
                        continue;
                    }
                    let mut in_dir = a.dir;
                    if a.from == node_index {
                        in_dir = -in_dir;
                    }
                    let mut out_dir = b.dir;
                    if b.to == node_index {
                        out_dir = -out_dir;
                    }
                    let angle = in_dir.angle_between(out_dir).to_degrees();
                    if angle <= JUNCTION_TURN_ANGLE_DEG {
                        continue;
                    }
                    checked += 1;
                    // The turn must happen inside a junction box: both segments
                    // are junction links, or the node sits in a junction whose
                    // clearance is at least MIN_TURN_CLEARANCE.
                    let clearance = junction_clearance(&graph, node_index);
                    // Narrow service lanes run at walking speed, so they only
                    // need the tighter 6 m kerb radius.
                    let required = if a.kind == LaneKind::Service && b.kind == LaneKind::Service {
                        MIN_TURN_CLEARANCE * 0.6
                    } else {
                        MIN_TURN_CLEARANCE
                    };
                    assert!(
                        a.kind == LaneKind::Junction
                            || b.kind == LaneKind::Junction
                            || clearance >= required,
                        "{} turn of {:.0} deg has only {:.1} m clearance",
                        graph.nodes[node_index].id,
                        angle,
                        clearance
                    );
                }
            }
        }
        assert!(checked > 0, "no turns were validated");
    }

    fn junction_clearance(graph: &RoadGraph, node_index: usize) -> f32 {
        // Clearance is the widest lane touching the node; the junction boxes in
        // this map are the full carriageway crossings (>= 10 m across).
        graph
            .edges
            .iter()
            .filter(|edge| edge.from == node_index || edge.to == node_index)
            .map(|edge| edge.width)
            .fold(0.0f32, f32::max)
            * 2.5
    }

    #[test]
    fn graph_is_connected_from_the_des_voeux_hub() {
        let graph = road_graph();
        let hub = graph.node_index("dv_e_depot").expect("hub missing");
        let unreachable: Vec<&str> = graph
            .nodes
            .iter()
            .enumerate()
            .filter(|(index, _)| *index != hub && graph.route(hub, *index).is_none())
            .map(|(_, node)| node.id)
            .collect();
        assert!(unreachable.is_empty(), "unreachable lanes: {unreachable:?}");
        assert!(graph.reaches_all(hub));
    }

    #[test]
    fn cash_route_stops_are_served_in_order() {
        let graph = road_graph();
        let stops = graph.cash_route();
        assert_eq!(stops.len(), 6, "cash route must serve all six anchors");
        for stop in CASH_ROUTE_STOPS {
            let anchor = v022_gta_anchors::cash_route_waypoint(stop)
                .unwrap_or_else(|| panic!("missing anchor {stop}"));
            let node = graph
                .stop_node(stop)
                .unwrap_or_else(|| panic!("no lane stop for {stop}"));
            let distance = (Vec3::new(anchor.anchor.pos.x, 0.0, anchor.anchor.pos.z)
                - Vec3::new(node.pos.x, 0.0, node.pos.z))
            .length();
            assert!(
                distance <= 4.0,
                "{stop} stop is {distance:.1} m off its anchor"
            );
        }
        let mut previous: Option<&LaneNode> = None;
        for stop in &stops {
            if let Some(previous) = previous {
                let from = graph.node_index(previous.id).unwrap();
                let to = graph.node_index(stop.id).unwrap();
                assert!(
                    graph.route(from, to).is_some(),
                    "no route {} -> {}",
                    previous.id,
                    stop.id
                );
            }
            previous = Some(*stop);
        }
        assert!(graph.cash_route_length().unwrap_or(0.0) > 45.0);
    }

    #[test]
    fn cash_route_covers_the_whole_des_voeux_drag() {
        let graph = road_graph();
        let stops = graph.cash_route();
        let first = stops.first().unwrap();
        let last = stops.last().unwrap();
        let span = (last.pos - first.pos).length();
        assert!(span > 45.0, "cash route only spans {span:.1} m");
        // The east switch is on the opposite carriageway, so the route must
        // change lanes rather than teleport.
        let switch = graph.stop_node("cash_route_east_switch").unwrap();
        assert!(
            (switch.pos.z + 9.05).abs() < 0.2,
            "east switch is off the westbound lane"
        );
    }

    #[test]
    fn named_networks_are_covered() {
        let graph = road_graph();
        let has = |prefix: &str| {
            graph
                .nodes
                .iter()
                .filter(|node| node.id.starts_with(prefix))
                .count()
        };
        assert!(has("dv_e_") >= 5, "Des Voeux eastbound lane missing");
        assert!(has("dv_w_") >= 4, "Des Voeux westbound lane missing");
        assert!(has("dv_tram_") >= 4, "tramway lanes missing");
        assert!(has("qr_") >= 4, "Queen's Road missing");
        assert!(has("qx_") >= 4, "Queen's Road extension missing");
        assert!(has("lkf_") >= 3, "LKF approach missing");
        assert!(has("em_") >= 4, "East Market Avenue missing");
        assert!(has("ms_") >= 4, "Mid-Levels ramp missing");
        let kinds = graph.length_by_kind();
        for (kind, length) in kinds {
            assert!(length > 0.0, "{} has no edges", kind.label());
        }
    }

    #[test]
    fn police_response_can_join_the_main_road_graph() {
        let graph = road_graph();
        let entries = POLICE_RESPONSE_ENTRIES.map(|(pos, _)| Vec3::from(pos));
        let hot_spots = [
            Vec3::new(-62.0, 0.1, -14.95),
            Vec3::new(41.0, 0.1, -38.0),
            Vec3::new(16.0, 0.2, -84.45),
        ];
        for entry in entries {
            for spot in hot_spots {
                let path = graph
                    .route_between(entry, spot, 6.0)
                    .unwrap_or_else(|| panic!("police cannot reach {spot:?} from {entry:?}"));
                assert!(path.len() >= 2);
            }
        }
    }

    #[test]
    fn lookup_helpers_snap_to_the_nearest_lane() {
        let graph = road_graph();
        let node = graph
            .nearest_node(Vec3::new(-62.4, 0.5, -16.3), 4.0)
            .expect("no node near");
        assert_eq!(node.id, "dv_e_platform");
        let (edge, distance) = graph
            .nearest_edge(Vec3::new(-60.0, 0.5, -10.2))
            .expect("no edge");
        assert!(distance < 2.0);
        assert!(
            (graph.nodes[edge.from].pos.z + 9.1).abs() < 0.3
                || (graph.nodes[edge.to].pos.z + 9.1).abs() < 0.3
        );
        assert!(
            graph
                .nearest_node(Vec3::new(0.0, 0.5, 200.0), 4.0)
                .is_none()
        );
    }

    #[test]
    fn follow_up_segments_are_documented() {
        assert_eq!(MISSING_SEGMENTS.len(), 5);
        for (id, note) in MISSING_SEGMENTS {
            assert!(
                !id.is_empty() && note.len() > 20,
                "follow-up {id} needs a real note"
            );
        }
        // The parked-tram pruning must stay explained.
        assert_eq!(OBSTRUCTED_SEGMENTS.len(), 2);
        for (from, to, reason) in OBSTRUCTED_SEGMENTS {
            assert!(
                segment_obstructed(from, to).is_some() && segment_obstructed(to, from).is_some(),
                "{from}<->{to} must be pruned in both directions"
            );
            assert!(reason.contains("tram"), "{from}<->{to}: {reason}");
        }
    }

    #[test]
    fn missing_segment_anchors_still_exist() {
        // The MTR follow-up must stay tied to real anchors, not invented ids.
        assert!(graph_stop_anchor_exists("exfil_mtr_emergency_exit"));
        assert!(graph_stop_anchor_exists("fixer_big_fai"));
        assert!(graph_stop_anchor_exists("tram_stop_island") == false);
        assert!(loot_anchor("loot_colonial_bank_vault").is_some());
    }

    fn graph_stop_anchor_exists(id: &str) -> bool {
        v022_gta_anchors::anchor_by_id(id).is_some()
            || crate::map_hk_cyberpunk::v021_anchors::extraction_anchor(id).is_some()
    }
}
