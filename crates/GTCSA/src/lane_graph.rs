//! Road-network driving layer for the GTA vehicles.
//!
//! The lane graph is authored by the Level Designer in
//! [`crate::map_hk_cyberpunk::v022_roads`]: Des Voeux Road Central (both
//! carriageways plus the shared tramway), South Cross Avenue, Central
//! Boulevard, Queen's Road and its extension, the Lan Kwai Fong approach with
//! the MTR exit stop, East Market Avenue and the Mid-Levels service ramp.
//! This module is the only consumer, so [`LaneSource`] stays swappable: a
//! mesh-derived graph can replace [`AuthoredRoadSource`] without touching the
//! A* search, the pure-pursuit controller or the transport rules.

use engine_physics::{HybridPhysicsWorld, RayHit, cast_ray};
use glam::Vec3;

use crate::map_hk_cyberpunk::v022_roads;
use crate::metamap::schema::{CityMetaMap, LaneKindTag};
use crate::metamap::traffic_ai::LaneRun;

/// One drivable rectangle from [`v022_roads::DRIVABLE_SURFACES`], in the XZ
/// plane (`min`/`max` are `(x, z)`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RoadCorridor {
    pub id: &'static str,
    pub min: [f32; 2],
    pub max: [f32; 2],
}

impl RoadCorridor {
    pub fn contains(&self, point: Vec3, margin: f32) -> bool {
        point.x >= self.min[0] - margin
            && point.x <= self.max[0] + margin
            && point.z >= self.min[1] - margin
            && point.z <= self.max[1] + margin
    }
}

/// Swappable graph source: a name, the drivable rectangles for validation and
/// the searchable lane graph itself.
pub trait LaneSource {
    fn name(&self) -> &'static str;
    fn corridors(&self) -> Vec<RoadCorridor>;
    fn graph(&self) -> LaneGraph;
}

/// The Level Designer's authored HK road network (`map_hk_v022_roads`).
///
/// Since v0.2.3 the tables in `map_hk_v022_roads` are derived from the
/// serializable [`CityMetaMap`] fixture, so this source is the v0.2.2 *view* of
/// the metamap rather than a second hardcoded network.
#[derive(Clone, Copy, Debug, Default)]
pub struct AuthoredRoadSource;

impl LaneSource for AuthoredRoadSource {
    fn name(&self) -> &'static str {
        "map_hk_v022_roads"
    }

    fn corridors(&self) -> Vec<RoadCorridor> {
        authored_road_corridors()
    }

    fn graph(&self) -> LaneGraph {
        LaneGraph::from_authored_roads()
    }
}

/// Lane source backed by the city metamap document itself.
///
/// This is the seam workstream C1 and the city-scale traffic use: point it at
/// the final `assets/maps/hk_downtown/metamap.json` and the A* search, pure
/// pursuit and police rules keep working unchanged.
#[derive(Clone, Copy, Debug)]
pub struct MetaMapLaneSource {
    map: &'static CityMetaMap,
}

impl MetaMapLaneSource {
    /// Points the driving layer at any metamap document (C1's city asset).
    #[allow(dead_code)]
    pub fn new(map: &'static CityMetaMap) -> Self {
        Self { map }
    }

    /// The embedded Central hero-block document.
    #[allow(dead_code)]
    pub fn city() -> Self {
        Self {
            map: crate::metamap::schema::central_v022_fixture(),
        }
    }

    /// Document behind this source.
    #[allow(dead_code)]
    pub fn map(&self) -> &'static CityMetaMap {
        self.map
    }
}

impl LaneSource for MetaMapLaneSource {
    fn name(&self) -> &'static str {
        "hk_downtown_metamap"
    }

    fn corridors(&self) -> Vec<RoadCorridor> {
        meta_map_corridors(self.map)
    }

    fn graph(&self) -> LaneGraph {
        LaneGraph::from_metamap(self.map)
    }
}

/// Drivable corridors for a metamap: every lane envelope, labelled by road
/// class. Consecutive lanes of the same class therefore share one corridor id,
/// which is all the route validator needs for "on a drivable surface" checks.
pub fn meta_map_corridors(map: &CityMetaMap) -> Vec<RoadCorridor> {
    map.lanes
        .iter()
        .map(|lane| {
            let run = LaneRun::from_metamap_lane(map, lane);
            let (a, b) = run.bounds();
            let half = lane.width_m * 0.5;
            RoadCorridor {
                id: lane.class.label(),
                min: [a.x.min(b.x) - half, a.z.min(b.z) - half],
                max: [a.x.max(b.x) + half, a.z.max(b.z) + half],
            }
        })
        .collect()
}

/// Converts the authored drivable surfaces into validation corridors.
///
/// The authored data keeps one rectangle per road surface (Des Voeux plus South
/// Cross, Central Boulevard, Queen's Road and extension, East Market, the
/// Mid-Levels ramp, the LKF lane, the tram turnout and the mall dock apron), so
/// "on a drivable surface" is checked against the same numbers the lane nodes
/// were authored from.
pub fn authored_road_corridors() -> Vec<RoadCorridor> {
    v022_roads::DRIVABLE_SURFACES
        .iter()
        .map(|(id, x0, x1, z0, z1)| RoadCorridor {
            id,
            min: [*x0, *z0],
            max: [*x1, *z1],
        })
        .collect()
}

/// Lane graph node.
#[derive(Clone, Debug, PartialEq)]
pub struct LaneNode {
    pub pos: [f32; 3],
    /// Index into [`RouteReport`]-style corridor lists (diagnostics only).
    pub corridor: usize,
    /// Posted limit leaving this node in m/s.
    pub speed_limit: f32,
    /// True for an authored stop (cash-route beat, fixer venue or MTR exit).
    pub stop: bool,
    pub stop_id: Option<String>,
    /// Touches a junction link, so the graph permits a tight turn here.
    pub junction: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LaneEdge {
    pub from: usize,
    pub to: usize,
    pub speed_limit: f32,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct LaneGraph {
    pub source: &'static str,
    pub nodes: Vec<LaneNode>,
    pub edges: Vec<LaneEdge>,
    /// Sampled centreline of each directed edge, parallel to `edges`.
    pub edge_runs: Vec<LaneRun>,
    /// Authored links pruned because a parked prop blocks them (`from`, `to`,
    /// reason). Logged at boot so the level pass can author a bypass.
    pub blocked: Vec<(&'static str, &'static str, &'static str)>,
}

impl LaneGraph {
    pub fn from_source(source: &impl LaneSource) -> Self {
        let mut graph = source.graph();
        graph.source = source.name();
        graph
    }

    /// Converts the Level Designer's authored [`v022_roads::road_graph`] into
    /// the searchable lane graph. Two-way junction links become a pair of
    /// directed edges so A* never drives the wrong way up a carriageway.
    pub fn from_authored_roads() -> Self {
        let authored = v022_roads::road_graph();
        let corridors = authored_road_corridors();
        let corridor_of = |pos: Vec3| {
            corridors
                .iter()
                .position(|corridor| corridor.contains(pos, 0.0))
                .unwrap_or(0)
        };
        let mut junction = vec![false; authored.nodes.len()];
        for edge in &authored.edges {
            if edge.two_way || edge.kind == v022_roads::LaneKind::Junction {
                junction[edge.from] = true;
                junction[edge.to] = true;
            }
        }
        let nodes: Vec<LaneNode> = authored
            .nodes
            .iter()
            .enumerate()
            .map(|(index, node)| {
                // Posted limit: the fastest incident carriageway edge. Junction
                // links and the tram tracks are slow manoeuvres, not the limit.
                let posted = |kinds: bool| {
                    authored
                        .edges
                        .iter()
                        .filter(|edge| {
                            (edge.from == index || (edge.two_way && edge.to == index))
                                && (!kinds || edge.kind == v022_roads::LaneKind::Road)
                        })
                        .map(|edge| edge.speed_kmh / 3.6)
                        .fold(0.0f32, f32::max)
                };
                let speed_limit = if posted(true) > 0.0 {
                    posted(true)
                } else if posted(false) > 0.0 {
                    posted(false)
                } else {
                    5.0
                };
                LaneNode {
                    pos: node.pos.to_array(),
                    corridor: corridor_of(node.pos),
                    speed_limit,
                    stop: node.stop.is_some(),
                    stop_id: node.stop.map(str::to_owned),
                    junction: junction[index],
                }
            })
            .collect();
        let mut edges = Vec::with_capacity(authored.edges.len() * 2);
        let mut edge_runs: Vec<LaneRun> = Vec::with_capacity(authored.edges.len() * 2);
        let mut blocked: Vec<(&'static str, &'static str, &'static str)> = Vec::new();
        for edge in &authored.edges {
            let from_id = authored.nodes[edge.from].id;
            let to_id = authored.nodes[edge.to].id;
            if let Some(reason) = v022_roads::segment_obstructed(from_id, to_id) {
                blocked.push((from_id, to_id, reason));
                continue;
            }
            let speed_limit = edge.speed_kmh / 3.6;
            let a = authored.nodes[edge.from].pos;
            let b = authored.nodes[edge.to].pos;
            edges.push(LaneEdge {
                from: edge.from,
                to: edge.to,
                speed_limit,
            });
            edge_runs.push(LaneRun::from_polyline(vec![a, b], from_id));
            if edge.two_way {
                edges.push(LaneEdge {
                    from: edge.to,
                    to: edge.from,
                    speed_limit,
                });
                edge_runs.push(LaneRun::from_polyline(vec![b, a], to_id));
            }
        }
        Self {
            source: "map_hk_v022_roads",
            nodes,
            edges,
            edge_runs,
            blocked,
        }
    }

    /// Authored stop node for a cash-route / fixer / exit label.
    pub fn stop_node(&self, id: &str) -> Option<usize> {
        self.nodes
            .iter()
            .position(|node| node.stop_id.as_deref() == Some(id))
    }

    /// Builds the searchable graph straight from a metamap document.
    ///
    /// The metamap keeps every authored lane (dynamic blockages are applied by
    /// [`crate::metamap::spatial_index`] / [`crate::metamap::traffic_ai`]), and
    /// the posted limit and junction flags come from the document's lane tags.
    /// This is the source the city-scale traffic and workstream C1 use; the
    /// v0.2.2 callers still go through [`AuthoredRoadSource`], which layers the
    /// level designer's permanent obstruction list on top.
    pub fn from_metamap(map: &CityMetaMap) -> Self {
        let corridors = meta_map_corridors(map);
        let corridor_of = |pos: Vec3| {
            corridors
                .iter()
                .position(|corridor| corridor.contains(pos, 0.0))
                .unwrap_or(0)
        };
        let mut junction = vec![false; map.nodes.len()];
        for lane in &map.lanes {
            if lane.two_way || lane.lane_kind == LaneKindTag::Junction {
                junction[lane.from_node as usize] = true;
                junction[lane.to_node as usize] = true;
            }
        }
        let nodes: Vec<LaneNode> = map
            .nodes
            .iter()
            .map(|node| {
                let posted = |carriageway_only: bool| {
                    map.lanes
                        .iter()
                        .filter(|lane| {
                            lane.from_node == node.id || (lane.two_way && lane.to_node == node.id)
                        })
                        .filter(|lane| !carriageway_only || lane.lane_kind == LaneKindTag::Road)
                        .map(|lane| lane.speed_limit_mps)
                        .fold(0.0f32, f32::max)
                };
                let speed_limit = if posted(true) > 0.0 {
                    posted(true)
                } else if posted(false) > 0.0 {
                    posted(false)
                } else {
                    5.0
                };
                LaneNode {
                    pos: node.pos,
                    corridor: corridor_of(node.position()),
                    speed_limit,
                    stop: node.stop.is_some(),
                    stop_id: node.stop.clone(),
                    junction: junction[node.id as usize],
                }
            })
            .collect();
        let mut edges = Vec::with_capacity(map.lanes.len() * 2);
        let mut edge_runs: Vec<LaneRun> = Vec::with_capacity(map.lanes.len() * 2);
        for lane in &map.lanes {
            let run = LaneRun::from_metamap_lane(map, lane);
            edges.push(LaneEdge {
                from: lane.from_node as usize,
                to: lane.to_node as usize,
                speed_limit: lane.speed_limit_mps,
            });
            edge_runs.push(run.clone());
            if lane.two_way {
                let mut reversed: Vec<Vec3> = run.points().iter().rev().copied().collect();
                if reversed.len() < 2 {
                    reversed = vec![run.end(), run.start()];
                }
                edges.push(LaneEdge {
                    from: lane.to_node as usize,
                    to: lane.from_node as usize,
                    speed_limit: lane.speed_limit_mps,
                });
                edge_runs.push(LaneRun::from_polyline(reversed, &lane.street_name));
            }
        }
        Self {
            source: "hk_downtown_metamap",
            nodes,
            edges,
            edge_runs,
            blocked: Vec::new(),
        }
    }

    /// Sampled centreline for one directed edge, if it is in the graph.
    pub fn edge_run(&self, from: usize, to: usize) -> Option<&LaneRun> {
        self.edges
            .iter()
            .position(|edge| edge.from == from && edge.to == to)
            .and_then(|index| self.edge_runs.get(index))
    }

    #[allow(dead_code)]
    pub fn node_count(&self) -> usize {
        self.nodes.len()
    }

    #[allow(dead_code)]
    pub fn edge_count(&self) -> usize {
        self.edges.len()
    }

    pub fn neighbours(&self, node: usize) -> impl Iterator<Item = &LaneEdge> {
        self.edges.iter().filter(move |edge| edge.from == node)
    }

    pub fn nearest_node(&self, pos: Vec3) -> Option<usize> {
        self.nodes
            .iter()
            .enumerate()
            .min_by(|a, b| {
                Vec3::from(a.1.pos)
                    .distance_squared(pos)
                    .total_cmp(&Vec3::from(b.1.pos).distance_squared(pos))
            })
            .map(|(index, _)| index)
    }

    /// Deterministic A* over the directed lane edges.
    pub fn astar(&self, start: usize, goal: usize) -> Option<Vec<usize>> {
        if start >= self.nodes.len() || goal >= self.nodes.len() {
            return None;
        }
        let goal_pos = Vec3::from(self.nodes[goal].pos);
        let heuristic = |node: usize| Vec3::from(self.nodes[node].pos).distance(goal_pos);
        let mut open = vec![start];
        let mut g_score = vec![f32::INFINITY; self.nodes.len()];
        let mut f_score = vec![f32::INFINITY; self.nodes.len()];
        let mut came_from = vec![None; self.nodes.len()];
        g_score[start] = 0.0;
        f_score[start] = heuristic(start);
        while !open.is_empty() {
            open.sort_by(|a, b| f_score[*a].total_cmp(&f_score[*b]));
            let current = open.remove(0);
            if current == goal {
                let mut path = vec![goal];
                let mut cursor = goal;
                while let Some(prev) = came_from[cursor] {
                    path.push(prev);
                    cursor = prev;
                }
                path.reverse();
                return Some(path);
            }
            for edge in self.neighbours(current) {
                let step = Vec3::from(self.nodes[current].pos)
                    .distance(Vec3::from(self.nodes[edge.to].pos));
                let speed_penalty = 8.0 / edge.speed_limit.max(1.0);
                let tentative = g_score[current] + step * speed_penalty;
                if tentative < g_score[edge.to] {
                    came_from[edge.to] = Some(current);
                    g_score[edge.to] = tentative;
                    f_score[edge.to] = tentative + heuristic(edge.to);
                    if !open.contains(&edge.to) {
                        open.push(edge.to);
                    }
                }
            }
        }
        None
    }
}

/// A searchable, validated drive from a start position through every stop.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct LaneRoute {
    pub source: &'static str,
    pub nodes: Vec<usize>,
    pub points: Vec<[f32; 3]>,
    /// Indices into [`LaneRoute::points`] for each reached stop.
    pub stops: Vec<usize>,
    pub stop_ids: Vec<&'static str>,
    pub length: f32,
    pub speed_limit: f32,
    /// Junction nodes on the route. A lane-to-lane hairpin (the Des Voeux east
    /// U-turn, the Mid-Levels apron loop) is legal inside a junction box, so the
    /// validator exempts those samples from the minimum-radius check.
    pub turn_exempt: Vec<[f32; 3]>,
}

impl LaneRoute {
    pub fn start(&self) -> Option<Vec3> {
        self.points.first().map(|p| Vec3::from(*p))
    }

    pub fn end(&self) -> Option<Vec3> {
        self.points.last().map(|p| Vec3::from(*p))
    }

    pub fn point(&self, index: usize) -> Option<Vec3> {
        self.points.get(index).map(|p| Vec3::from(*p))
    }
}

/// Runs A* from the node nearest `start` to the node nearest `goal` and smooths
/// the corners. Used by the police response, which has no authored stop labels:
/// the patrol car and the Bearcat simply drive from their entry to the player.
pub fn plan_lane_path(graph: &LaneGraph, start: Vec3, goal: Vec3) -> Option<LaneRoute> {
    let start_node = graph.nearest_node(start)?;
    let goal_node = graph.nearest_node(goal)?;
    if start_node == goal_node {
        return None;
    }
    let segment = graph.astar(start_node, goal_node)?;
    let mut route = LaneRoute {
        source: graph.source,
        nodes: Vec::with_capacity(segment.len()),
        points: Vec::with_capacity(segment.len()),
        speed_limit: f32::INFINITY,
        ..LaneRoute::default()
    };
    let mut previous_node: Option<usize> = None;
    for node in segment {
        let pos = graph.nodes[node].pos;
        route.speed_limit = route.speed_limit.min(graph.nodes[node].speed_limit);
        if graph.nodes[node].junction && !route.turn_exempt.contains(&pos) {
            route.turn_exempt.push(pos);
        }
        if let Some(previous) = previous_node {
            // Follow the authored edge centreline, so a control-point bend never
            // collapses back to the endpoint chord.
            if let Some(run) = graph.edge_run(previous, node) {
                for point in run.points() {
                    push_route_point(&mut route.points, point.to_array());
                }
            } else {
                push_route_point(&mut route.points, pos);
            }
        } else {
            push_route_point(&mut route.points, pos);
        }
        route.nodes.push(node);
        previous_node = Some(node);
    }
    route.speed_limit = if route.speed_limit.is_finite() {
        route.speed_limit.clamp(3.0, 14.0)
    } else {
        5.0
    };
    let (points, _) = smooth_route(&route.points, &[], 5.5);
    route.points = points;
    route.length = route
        .points
        .windows(2)
        .map(|pair| Vec3::from(pair[0]).distance(Vec3::from(pair[1])))
        .sum();
    if route.points.len() < 2 {
        return None;
    }
    Some(route)
}

/// Runs A* between the start and each stop in order and concatenates the
/// resulting lane points.
///
/// Stop goals come from the authored stop labels, not from a nearest-point snap:
/// a cash anchor can sit mid-carriageway (the tram-stop transfer and the final
/// drop are both 3 m off a lane centre), and snapping there would put the goal
/// on the wrong carriageway or the tram track.
pub fn plan_lane_route(
    graph: &LaneGraph,
    start: Vec3,
    stops: &[(&'static str, Vec3)],
) -> Option<LaneRoute> {
    let start_node = stops
        .first()
        .and_then(|(id, _)| graph.stop_node(id))
        .or_else(|| graph.nearest_node(start))?;
    let mut route = LaneRoute {
        source: graph.source,
        nodes: vec![start_node],
        points: vec![graph.nodes[start_node].pos],
        speed_limit: 7.5,
        ..LaneRoute::default()
    };
    let mut current = start_node;
    let mut speed_limit = f32::INFINITY;
    for (id, anchor) in stops {
        let goal = graph
            .stop_node(id)
            .or_else(|| graph.nearest_node(*anchor))?;
        let segment = graph.astar(current, goal)?;
        let mut previous = current;
        for node in segment {
            let pos = graph.nodes[node].pos;
            speed_limit = speed_limit.min(graph.nodes[node].speed_limit);
            if graph.nodes[node].junction && !route.turn_exempt.contains(&pos) {
                route.turn_exempt.push(pos);
            }
            if node != previous {
                if let Some(run) = graph.edge_run(previous, node) {
                    for point in run.points() {
                        push_route_point(&mut route.points, point.to_array());
                    }
                } else {
                    push_route_point(&mut route.points, pos);
                }
            }
            route.nodes.push(node);
            previous = node;
        }
        route.stops.push(route.points.len().saturating_sub(1));
        route.stop_ids.push(*id);
        current = goal;
    }
    route.speed_limit = if speed_limit.is_finite() {
        speed_limit.clamp(3.0, 12.0)
    } else {
        5.0
    };
    // Round the planned corners to the controller's minimum turn radius so the
    // lane polyline is drivable instead of a chain of right angles.  Stops stay
    // exactly where the authored lane put them.
    let (points, stops) = smooth_route(&route.points, &route.stops, 5.5);
    route.points = points;
    route.stops = stops;
    route.length = route
        .points
        .windows(2)
        .map(|pair| Vec3::from(pair[0]).distance(Vec3::from(pair[1])))
        .sum();
    Some(route)
}

/// Appends a route point unless it duplicates the previous one. Keeping the
/// dedupe here means sampled runs and authored node fallbacks behave alike.
fn push_route_point(points: &mut Vec<[f32; 3]>, point: [f32; 3]) {
    let duplicate = points
        .last()
        .is_some_and(|last| Vec3::from(*last).distance(Vec3::from(point)) < 0.25);
    if !duplicate {
        points.push(point);
    }
}

/// Replaces every non-stop corner with a circular arc of `radius`, sampling the
/// arc about once per metre.  Stop vertices are emitted verbatim so the six
/// `cash_route()` anchors stay on the route.
fn smooth_route(raw: &[[f32; 3]], stops: &[usize], radius: f32) -> (Vec<[f32; 3]>, Vec<usize>) {
    let mut out: Vec<Vec3> = Vec::new();
    let mut out_stops: Vec<usize> = Vec::new();
    let Some(first) = raw.first() else {
        return (Vec::new(), Vec::new());
    };
    let last_index = raw.len() - 1;
    out.push(Vec3::from(*first));
    if stops.contains(&0) {
        out_stops.push(0);
    }
    for index in 1..last_index {
        let vertex = Vec3::from(raw[index]);
        if stops.contains(&index) {
            out.push(vertex);
            out_stops.push(out.len() - 1);
            continue;
        }
        let prev = Vec3::from(raw[index - 1]);
        let next = Vec3::from(raw[index + 1]);
        round_corner(prev, vertex, next, radius, &mut out);
    }
    out.push(Vec3::from(raw[last_index]));
    if stops.contains(&last_index) {
        out_stops.push(out.len() - 1);
    }
    (
        out.iter().map(|point| point.to_array()).collect(),
        out_stops,
    )
}

fn round_corner(prev: Vec3, vertex: Vec3, next: Vec3, radius: f32, out: &mut Vec<Vec3>) {
    let d1 = vertex - prev;
    let d2 = next - vertex;
    let l1 = d1.length();
    let l2 = d2.length();
    if l1 < 0.2 || l2 < 0.2 {
        out.push(vertex);
        return;
    }
    let u1 = d1 / l1;
    let u2 = d2 / l2;
    let theta = u1.dot(u2).clamp(-1.0, 1.0).acos();
    if !(0.14..=2.6).contains(&theta) {
        out.push(vertex);
        return;
    }
    let half = (theta * 0.5).tan();
    // Filleting a corner between short legs (the authored junction zigzags are
    // 3-5 m) overshoots the next vertex and tears the polyline, so those stay
    // as authored and the controller cuts them at low speed.
    if l1 < radius * 2.5 || l2 < radius * 2.5 {
        out.push(vertex);
        return;
    }
    let tangent = (radius * half).min(l1 * 0.75).min(l2 * 0.75);
    if tangent < 0.1 {
        out.push(vertex);
        return;
    }
    let arc_radius = tangent / half;
    let normal = (u2 - u1 * u1.dot(u2)).normalize_or_zero();
    if normal.length_squared() < 0.5 {
        out.push(vertex);
        return;
    }
    let start = vertex - u1 * tangent;
    let end = vertex + u2 * tangent;
    let center = start + normal * arc_radius;
    let start_vec = start - center;
    let end_vec = end - center;
    let angle0 = start_vec.z.atan2(start_vec.x);
    let angle1 = end_vec.z.atan2(end_vec.x);
    let sweep = wrap_angle(angle1 - angle0);
    if sweep.abs() < 0.001 {
        out.push(vertex);
        return;
    }
    let steps = ((sweep.abs() * arc_radius).ceil() as usize).max(2);
    out.push(start);
    for step in 1..=steps {
        let angle = angle0 + sweep * step as f32 / steps as f32;
        let point = center + Vec3::new(angle.cos() * arc_radius, 0.0, angle.sin() * arc_radius);
        let y = start.lerp(end, step as f32 / steps as f32).y;
        out.push(Vec3::new(point.x, y, point.z));
    }
}

/// Steering command produced by [`PurePursuit`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DriveCommand {
    /// Signed yaw rate in rad/s, clamped by `speed / min_turn_radius`.
    pub yaw_rate: f32,
    pub speed: f32,
    pub target_yaw: f32,
}

/// Pure-pursuit path follower. The same controller is used by the armoured van
/// today and can drive the police car / Bearcat later.
#[derive(Clone, Copy, Debug)]
pub struct PurePursuit {
    pub lookahead: f32,
    pub min_turn_radius: f32,
    pub max_accel: f32,
}

impl Default for PurePursuit {
    fn default() -> Self {
        Self {
            lookahead: 6.0,
            min_turn_radius: 5.5,
            max_accel: 4.0,
        }
    }
}

impl PurePursuit {
    /// `obstacle` is the distance to the nearest forward obstruction, if any.
    pub fn steer(
        &self,
        pos: Vec3,
        yaw: f32,
        path: &[Vec3],
        cursor: usize,
        speed_limit: f32,
        obstacle: Option<f32>,
        current_speed: f32,
        dt: f32,
    ) -> DriveCommand {
        let lookahead_point = lookahead_point(pos, path, cursor, self.lookahead);
        let forward = Vec3::new(yaw.sin(), 0.0, yaw.cos());
        let to_target = lookahead_point - pos;
        let target_yaw = to_target.x.atan2(to_target.z);
        let mut angle = wrap_angle(target_yaw - yaw);
        // Pure-pursuit curvature, clamped to the minimum turn radius.
        let distance = to_target.length().max(0.5);
        let curvature = 2.0 * angle.sin() / distance;
        let max_curvature = 1.0 / self.min_turn_radius.max(0.5);
        let clamped = curvature.clamp(-max_curvature, max_curvature);
        angle = (clamped * distance / 2.0).asin().clamp(-1.2, 1.2);
        let mut desired_speed = speed_limit * (1.0 - 0.35 * (angle.abs() / 1.2));
        if let Some(distance) = obstacle {
            if distance < 10.0 {
                desired_speed = desired_speed.min((distance / 10.0).max(0.0) * speed_limit);
            }
        }
        let speed = approach(current_speed, desired_speed.max(0.0), self.max_accel * dt);
        let yaw_rate_limit = speed / self.min_turn_radius.max(0.5);
        let yaw_rate = (angle * 2.0).clamp(-yaw_rate_limit, yaw_rate_limit);
        let _ = forward;
        DriveCommand {
            yaw_rate,
            speed,
            target_yaw,
        }
    }
}

fn lookahead_point(pos: Vec3, path: &[Vec3], cursor: usize, lookahead: f32) -> Vec3 {
    let mut remaining = lookahead;
    let mut previous = pos;
    for point in path.iter().skip(cursor) {
        let distance = previous.distance(*point);
        if distance >= remaining {
            let t = remaining / distance.max(0.001);
            return previous.lerp(*point, t);
        }
        remaining -= distance;
        previous = *point;
    }
    previous
}

fn approach(current: f32, target: f32, max_delta: f32) -> f32 {
    if current < target {
        (current + max_delta).min(target)
    } else {
        (current - max_delta).max(target)
    }
}

fn wrap_angle(angle: f32) -> f32 {
    (angle + std::f32::consts::PI).rem_euclid(std::f32::consts::TAU) - std::f32::consts::PI
}

// ---------------------------------------------------------------------------
// Route validation
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq)]
pub struct RouteReport {
    pub samples: usize,
    pub length: f32,
    pub max_slope_deg: f32,
    pub min_turn_radius: f32,
    pub stops_reached: usize,
    pub corridors_used: usize,
    /// Junction hairpins the authored graph allows (exempt from 5 m radius).
    pub junction_turns: usize,
}

#[derive(Clone, Debug, PartialEq)]
pub struct RouteViolation {
    pub sample: usize,
    pub segment: usize,
    pub reason: String,
    pub pos: [f32; 3],
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct RouteValidation {
    pub report: Option<RouteReport>,
    /// Hard failures: off-surface, structure collision, slope, turn radius or a
    /// missed cash-route stop.
    pub violations: Vec<RouteViolation>,
    /// Low obstructions that sit on an authored lane (the parked tram on the
    /// Des Voeux westbound track, kiosks, street furniture). They are logged
    /// with the offending segment so the level pass can author around them, but
    /// they are vehicles/props rather than buildings.
    pub warnings: Vec<RouteViolation>,
}

impl RouteValidation {
    #[allow(dead_code)]
    pub fn is_ok(&self) -> bool {
        self.violations.is_empty() && self.report.is_some()
    }

    pub fn summary(&self) -> String {
        match (&self.report, self.violations.first()) {
            (Some(report), None) => format!(
                "OK samples={} length={:.1}m max_slope={:.1}deg min_turn_r={} stops={} corridors={} junction_turns={} warnings={}",
                report.samples,
                report.length,
                report.max_slope_deg,
                if report.min_turn_radius.is_finite() {
                    format!("{:.1}m", report.min_turn_radius)
                } else {
                    String::from("none")
                },
                report.stops_reached,
                report.corridors_used,
                report.junction_turns,
                self.warnings.len()
            ),
            (_, Some(violation)) => format!(
                "FAIL sample={} segment={} at {:?}: {}",
                violation.sample, violation.segment, violation.pos, violation.reason
            ),
            _ => "FAIL no route".to_string(),
        }
    }
}

/// Samples the route every metre and checks driveability, clearance, slope,
/// turn radius and that all six `cash_route()` anchors are reached.
pub fn validate_route(
    route: &LaneRoute,
    corridors: &[RoadCorridor],
    world: &HybridPhysicsWorld,
    static_aabbs: &[engine_core::Aabb],
) -> RouteValidation {
    let mut validation = RouteValidation::default();
    if route.points.len() < 2 {
        validation.violations.push(RouteViolation {
            sample: 0,
            segment: 0,
            reason: String::from("route has fewer than two points"),
            pos: [0.0; 3],
        });
        return validation;
    }
    let mut samples: Vec<Vec3> = vec![Vec3::from(route.points[0])];
    let mut segments: Vec<usize> = vec![0];
    for (segment, pair) in route.points.windows(2).enumerate() {
        let a = Vec3::from(pair[0]);
        let b = Vec3::from(pair[1]);
        let distance = a.distance(b);
        if distance < 0.01 {
            continue;
        }
        let steps = (distance / 1.0).ceil().max(1.0) as usize;
        for step in 1..=steps {
            let t = step as f32 / steps as f32;
            samples.push(a.lerp(b, t));
            segments.push(segment);
        }
    }
    let stop_points: Vec<Vec3> = route
        .stops
        .iter()
        .filter_map(|index| route.points.get(*index).map(|p| Vec3::from(*p)))
        .collect();
    let mut max_slope = 0.0f32;
    for (index, sample) in samples.iter().enumerate() {
        let sample_count = index + 1;
        let segment = segments[index];
        if !corridors
            .iter()
            .any(|corridor| corridor.contains(*sample, 1.2))
        {
            validation.violations.push(RouteViolation {
                sample: sample_count,
                segment,
                reason: String::from("sample is outside every road corridor"),
                pos: sample.to_array(),
            });
        }
        if let Some((blocker, structure)) = blocking_aabb(*sample, static_aabbs) {
            let violation = RouteViolation {
                sample: sample_count,
                segment,
                reason: format!(
                    "{} at x {:.1}..{:.1} z {:.1}..{:.1} (y {:.1}..{:.1})",
                    if structure {
                        "sample intersects a building/collision mesh"
                    } else {
                        "sample intersects a low obstruction (vehicle/prop)"
                    },
                    blocker.min.x,
                    blocker.max.x,
                    blocker.min.z,
                    blocker.max.z,
                    blocker.min.y,
                    blocker.max.y
                ),
                pos: sample.to_array(),
            };
            if structure {
                validation.violations.push(violation);
            } else {
                validation.warnings.push(violation);
            }
        }
        if let Some(hit) = ground_hit(world, *sample) {
            let slope = hit.normal.y.clamp(-1.0, 1.0).acos().to_degrees();
            max_slope = max_slope.max(slope);
            if slope > 12.0 {
                validation.violations.push(RouteViolation {
                    sample: sample_count,
                    segment,
                    reason: format!("slope {slope:.1}deg exceeds 12deg"),
                    pos: sample.to_array(),
                });
            }
            if (hit.pos.y - sample.y).abs() > 0.75 {
                validation.violations.push(RouteViolation {
                    sample: sample_count,
                    segment,
                    reason: format!("surface {:.2}m from the lane height", hit.pos.y - sample.y),
                    pos: sample.to_array(),
                });
            }
        } else if index > 0 {
            let dy = (sample.y - samples[index - 1].y).abs();
            let run = sample.distance(samples[index - 1]).max(0.01);
            let slope = (dy / run).atan().to_degrees();
            max_slope = max_slope.max(slope);
            if slope > 12.0 {
                validation.violations.push(RouteViolation {
                    sample: sample_count,
                    segment,
                    reason: format!("lane gradient {slope:.1}deg exceeds 12deg"),
                    pos: sample.to_array(),
                });
            }
        }
    }
    // Curvature from the circumradius of three consecutive samples.  Approach
    // stubs into a stop are exempt: the van is slowing to a halt there, and a
    // tight pull-in is expected rather than a high-speed corner.
    let near_stop = |point: Vec3| stop_points.iter().any(|stop| point.distance(*stop) <= 5.0);
    // Junctions allow a low-speed hairpin between opposite carriageways (the
    // authored Des Voeux east U-turn is 5.9 m across), so those samples are
    // exempt from the cruising minimum-radius check.
    let near_junction = |point: Vec3| {
        route
            .turn_exempt
            .iter()
            .any(|node| point.distance(Vec3::from(*node)) <= 6.5)
    };
    let mut min_radius = f32::INFINITY;
    let mut min_radius_at = None;
    let mut tightest_cruise = f32::INFINITY;
    for window in samples.windows(3) {
        let (a, b, c) = (window[0], window[1], window[2]);
        if near_stop(b) || near_stop(c) {
            continue;
        }
        let ab = a.distance(b);
        let bc = b.distance(c);
        let ca = c.distance(a);
        let area2 = (b - a).cross(c - a).length();
        if area2 < 1e-4 {
            continue;
        }
        let radius = ab * bc * ca / (2.0 * area2);
        if radius < min_radius {
            min_radius = radius;
            min_radius_at = Some((b, segments[1]));
        }
        if near_junction(b) || near_junction(c) {
            continue;
        }
        if radius < tightest_cruise {
            tightest_cruise = radius;
        }
    }
    if tightest_cruise.is_finite() && tightest_cruise < 5.0 {
        let (pos, segment) = min_radius_at.unwrap_or((Vec3::ZERO, 0));
        validation.violations.push(RouteViolation {
            sample: samples.len(),
            segment,
            reason: format!("turn radius {tightest_cruise:.2}m below 5.0m"),
            pos: pos.to_array(),
        });
    }
    let stops_reached = route
        .stops
        .iter()
        .filter(|index| **index < route.points.len())
        .count();
    if stops_reached < route.stop_ids.len() {
        validation.violations.push(RouteViolation {
            sample: samples.len(),
            segment: route.points.len().saturating_sub(1),
            reason: format!(
                "only {stops_reached}/{} cash-route stops reached",
                route.stop_ids.len()
            ),
            pos: *route.points.last().unwrap_or(&[0.0; 3]),
        });
    }
    validation.report = Some(RouteReport {
        samples: samples.len(),
        length: route.length,
        max_slope_deg: max_slope,
        // Tightest *cruising* turn; junction hairpins and stop pull-ins are
        // recorded separately instead of being reported as a bad radius.
        min_turn_radius: tightest_cruise,
        stops_reached,
        corridors_used: route
            .points
            .iter()
            .filter_map(|p| {
                corridors
                    .iter()
                    .position(|corridor| corridor.contains(Vec3::from(*p), 0.1))
            })
            .collect::<std::collections::BTreeSet<_>>()
            .len(),
        junction_turns: route.turn_exempt.len(),
    });
    validation
}

fn ground_hit(world: &HybridPhysicsWorld, sample: Vec3) -> Option<RayHit> {
    cast_ray(world, sample + Vec3::Y * 2.0, -Vec3::Y, 4.0, true)
}

/// Height above which an obstruction counts as a building/structure rather
/// than a parked vehicle or street furniture.
const STRUCTURE_HEIGHT: f32 = 4.0;

fn blocking_aabb(
    sample: Vec3,
    static_aabbs: &[engine_core::Aabb],
) -> Option<(engine_core::Aabb, bool)> {
    // Check the chassis centre and both shoulders at bonnet height. The probe
    // half-width is the authored 2.2 m vehicle envelope (1.1 m) plus 0.15 m of
    // mirror clearance, so a lane that just clears the tram island is legal
    // rather than a false positive. Thin road and pavement AABBs are skipped
    // because they never reach 0.7 m.
    let reach = 1.1;
    let probes = [
        sample + Vec3::Y * 1.0,
        sample + Vec3::Y * 1.0 + Vec3::X * reach,
        sample + Vec3::Y * 1.0 - Vec3::X * reach,
        sample + Vec3::Y * 1.0 + Vec3::Z * reach,
        sample + Vec3::Y * 1.0 - Vec3::Z * reach,
    ];
    for probe in probes {
        for aabb in static_aabbs {
            if aabb.max.y - aabb.min.y < 0.7 {
                continue;
            }
            if probe.x >= aabb.min.x - 0.15
                && probe.x <= aabb.max.x + 0.15
                && probe.y >= aabb.min.y
                && probe.y <= aabb.max.y
                && probe.z >= aabb.min.z - 0.15
                && probe.z <= aabb.max.z + 0.15
            {
                return Some((*aabb, aabb.max.y - aabb.min.y >= STRUCTURE_HEIGHT));
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn stops() -> Vec<(&'static str, Vec3)> {
        crate::map_hk_cyberpunk::v022_gta_anchors::cash_route_waypoints()
            .iter()
            .map(|waypoint| (waypoint.anchor.id, waypoint.anchor.pos))
            .collect()
    }

    fn authored() -> v022_roads::RoadGraph {
        v022_roads::road_graph()
    }

    #[test]
    fn authored_graph_is_the_single_lane_source() {
        let graph = LaneGraph::from_source(&AuthoredRoadSource);
        assert_eq!(graph.source, "map_hk_v022_roads");
        let source = authored();
        assert_eq!(graph.nodes.len(), source.nodes.len());
        // Two-way junction links expand into a pair of directed edges.
        assert!(graph.edges.len() >= source.edges.len());
        assert_eq!(graph.nodes.len(), 60, "authored node count");
        assert!(graph.edges.len() >= 80, "authored edge count");
        // Every lane node sits on one of the authored drivable surfaces.
        let corridors = authored_road_corridors();
        for node in &graph.nodes {
            assert!(
                corridors
                    .iter()
                    .any(|corridor| corridor.contains(Vec3::from(node.pos), 0.01)),
                "node {:?} is off every drivable surface",
                node.pos
            );
        }
        // Six cash-route stops resolve by label, not by nearest-point snapping.
        let cash: Vec<usize> = stops()
            .iter()
            .filter_map(|(id, _)| graph.stop_node(id))
            .collect();
        assert_eq!(cash.len(), 6, "one lane stop per cash-route anchor");
        for (id, anchor) in stops() {
            let node = graph.stop_node(id).expect("authored stop node");
            let distance = Vec3::from(graph.nodes[node].pos).distance(anchor);
            assert!(
                distance <= 3.0,
                "{id} lane stop is {distance:.2} m off its anchor"
            );
        }
    }

    #[test]
    fn planned_cash_route_follows_the_authored_route() {
        let graph = LaneGraph::from_source(&AuthoredRoadSource);
        let route = plan_lane_route(&graph, Vec3::new(-86.0, 0.1, -14.8), &stops()).expect("route");
        assert_eq!(route.source, "map_hk_v022_roads");
        assert_eq!(route.stop_ids.len(), 6);
        assert_eq!(route.stops.len(), 6);
        for (id, anchor) in stops() {
            let stop =
                route.points[route.stops[route.stop_ids.iter().position(|s| *s == id).unwrap()]];
            let distance = Vec3::from(stop).distance(anchor);
            assert!(
                distance <= 3.0,
                "{id} stop is {distance:.2} m off its anchor"
            );
        }
        let corridors = authored_road_corridors();
        let used: std::collections::BTreeSet<&str> = route
            .points
            .iter()
            .filter_map(|point| {
                corridors
                    .iter()
                    .find(|corridor| corridor.contains(Vec3::from(*point), 1.2))
                    .map(|corridor| corridor.id)
            })
            .collect();
        assert_eq!(
            used.iter().copied().collect::<Vec<_>>(),
            vec!["des_voeux_and_south_cross"],
            "the authored cash route stays on the Des Voeux / South Cross surface"
        );
        // Longer than the old 47 m straight-line drag: it doubles back to the
        // westbound lane at the east switch instead of teleporting across. The
        // east-switch junction edge (authored in `map_hk_v022_roads`) keeps it
        // at ~60 m instead of the 236 m detour via the west terminal.
        assert!(
            (45.0..90.0).contains(&route.length),
            "authored cash route is {:.1} m",
            route.length
        );
        assert!(
            !route.turn_exempt.is_empty(),
            "the route records its legal junction turns"
        );
    }

    #[test]
    fn a_star_prefers_the_direct_lane_and_avoids_unknown_nodes() {
        let graph = LaneGraph::from_source(&AuthoredRoadSource);
        let start = graph.stop_node("cash_route_tram_depot_gate").unwrap();
        let goal = graph.stop_node("cash_route_market_curve").unwrap();
        let path = graph.astar(start, goal).expect("path");
        assert_eq!(path.first(), Some(&start));
        assert_eq!(path.last(), Some(&goal));
        assert!(path.len() > 2);
        assert!(graph.astar(start, 99_999).is_none());
        // A* never runs the wrong way up the eastbound carriageway.
        let east: Vec<&str> = path.iter().map(|node| authored().nodes[*node].id).collect();
        assert!(
            east.iter().all(|id| id.starts_with("dv_e_")),
            "path {east:?} stays on the eastbound lane"
        );
    }

    #[test]
    fn pure_pursuit_respects_minimum_turn_radius() {
        let controller = PurePursuit::default();
        let mut pos = Vec3::new(0.0, 0.0, 0.0);
        let mut yaw = 0.0;
        let mut speed = 0.0;
        // A right-angle corner: north then east.
        let path = vec![
            Vec3::new(0.0, 0.0, 0.0),
            Vec3::new(0.0, 0.0, 4.0),
            Vec3::new(4.0, 0.0, 4.0),
            Vec3::new(8.0, 0.0, 4.0),
        ];
        let mut min_radius = f32::INFINITY;
        let mut cursor = 1;
        for _ in 0..240 {
            let command = controller.steer(pos, yaw, &path, cursor, 6.0, None, speed, 0.05);
            let delta_yaw = command.yaw_rate * 0.05;
            yaw += delta_yaw;
            speed = command.speed;
            pos += Vec3::new(yaw.sin(), 0.0, yaw.cos()) * speed * 0.05;
            if delta_yaw.abs() > 0.0005 {
                let radius = speed / (delta_yaw.abs() / 0.05);
                min_radius = min_radius.min(radius);
            }
            while cursor < path.len() - 1 && pos.distance(path[cursor]) < 1.5 {
                cursor += 1;
            }
        }
        assert!(
            min_radius >= controller.min_turn_radius - 0.25,
            "min radius {min_radius:.2} must stay near {:.2}",
            controller.min_turn_radius
        );
        assert!(pos.z > 2.0, "controller actually drives the path");
    }

    #[test]
    fn validation_flags_a_route_through_a_block() {
        let corridors = authored_road_corridors();
        let route = LaneRoute {
            points: vec![[0.0, 0.1, -12.0], [0.0, 0.1, -30.0]],
            stops: vec![1],
            stop_ids: vec!["test"],
            length: 18.0,
            source: "test",
            nodes: vec![],
            speed_limit: 5.0,
            turn_exempt: Vec::new(),
        };
        let world = HybridPhysicsWorld::new(1.0 / 128.0);
        let aabbs = vec![engine_core::Aabb {
            min: Vec3::new(-6.0, 0.0, -22.0),
            max: Vec3::new(6.0, 6.0, -18.0),
        }];
        let validation = validate_route(&route, &corridors, &world, &aabbs);
        assert!(!validation.is_ok());
        assert!(
            validation
                .violations
                .iter()
                .any(|violation| violation.reason.contains("building")),
            "block crossing must be reported: {}",
            validation.summary()
        );
    }

    #[test]
    fn parked_tram_is_logged_as_a_map_data_warning() {
        // The parked double-decker tram sits on the Des Voeux westbound track
        // (map_hk_v021: double_decker_tram at -74,-9.2). The authored westbound
        // lane runs through it, so the validator must name that segment without
        // flagging the rest of the lane, and the level pass has to author the
        // east turnout bypass.
        let corridors = authored_road_corridors();
        let graph = LaneGraph::from_source(&AuthoredRoadSource);
        let from = graph.nearest_node(Vec3::new(-62.0, 0.1, -9.05)).unwrap();
        let to = graph.nearest_node(Vec3::new(-87.0, 0.1, -9.05)).unwrap();
        let route = LaneRoute {
            points: vec![graph.nodes[from].pos, graph.nodes[to].pos],
            length: 25.0,
            source: graph.source,
            stops: vec![1],
            stop_ids: vec!["cash_route_east_switch"],
            nodes: vec![],
            speed_limit: 5.0,
            turn_exempt: Vec::new(),
        };
        let tram = engine_core::Aabb {
            min: Vec3::new(-80.4, 0.5, -10.4),
            max: Vec3::new(-67.6, 3.0, -8.0),
        };
        let world = HybridPhysicsWorld::new(1.0 / 128.0);
        let validation = validate_route(&route, &corridors, &world, &[tram]);
        assert!(
            validation.is_ok(),
            "a parked vehicle is a warning, not a blocker: {}",
            validation.summary()
        );
        assert!(
            !validation.warnings.is_empty(),
            "the parked tram must be reported: {}",
            validation.summary()
        );
        assert!(
            validation
                .warnings
                .iter()
                .all(|warning| warning.reason.contains("-80.4")),
            "every warning names the tram: {:?}",
            validation.warnings
        );
        assert!(validation.summary().contains("warnings="));
    }

    #[test]
    fn planned_cash_route_passes_route_validation() {
        let corridors = authored_road_corridors();
        let graph = LaneGraph::from_source(&AuthoredRoadSource);
        let route = plan_lane_route(&graph, Vec3::new(-86.0, 0.1, -14.8), &stops()).expect("route");
        let world = HybridPhysicsWorld::new(1.0 / 128.0);
        let validation = validate_route(&route, &corridors, &world, &[]);
        assert!(
            validation.is_ok(),
            "planned cash route must validate: {}",
            validation.summary()
        );
        let report = validation.report.expect("report");
        assert_eq!(report.stops_reached, 6);
        assert_eq!(
            report.corridors_used, 1,
            "authored route uses the Des Voeux / South Cross surface"
        );
        assert!(report.samples > 40);
        assert!(report.max_slope_deg <= 12.0);
        // Every tight turn on the authored route is a legal junction hairpin
        // (east and west carriageway U-turns plus the Central jog); there is no
        // cruising corner under the 5 m minimum radius.
        assert!(
            report.junction_turns >= 2,
            "junction hairpins recorded: {}",
            report.junction_turns
        );
        assert!(
            !report.min_turn_radius.is_finite() || report.min_turn_radius >= 5.0,
            "cruising turn radius {:.2} m is below 5 m",
            report.min_turn_radius
        );
    }

    #[test]
    fn metamap_source_reproduces_the_authored_driving_graph() {
        // The v0.2.3 migration moved the lane tables into the serializable
        // metamap fixture; the driving graph must stay bit-for-bit identifiable.
        let authored = LaneGraph::from_source(&AuthoredRoadSource);
        let source = MetaMapLaneSource::city();
        assert_eq!(source.name(), "hk_downtown_metamap");
        let graph = LaneGraph::from_source(&source);
        assert_eq!(graph.source, "hk_downtown_metamap");
        assert_eq!(graph.nodes.len(), authored.nodes.len());
        for (authored, metamap) in authored.nodes.iter().zip(&graph.nodes) {
            assert_eq!(authored.pos, metamap.pos);
            assert_eq!(authored.stop, metamap.stop);
            assert_eq!(authored.junction, metamap.junction);
            assert!(
                (authored.speed_limit - metamap.speed_limit).abs() < 1e-4,
                "{} posted {:.2} vs {:.2}",
                authored.pos[0],
                authored.speed_limit,
                metamap.speed_limit
            );
        }
        // The only difference is the level designer's permanently pruned tram
        // links, which the authored source drops and the raw document keeps.
        assert_eq!(
            graph.edges.len(),
            authored.edges.len() + authored.blocked.len()
        );
        for edge in &authored.edges {
            assert!(
                graph
                    .edges
                    .iter()
                    .any(|other| other.from == edge.from && other.to == edge.to),
                "metamap graph lost edge {}->{}",
                edge.from,
                edge.to
            );
        }
        let corridors = source.corridors();
        for node in &graph.nodes {
            assert!(
                corridors
                    .iter()
                    .any(|corridor| corridor.contains(Vec3::from(node.pos), 1.5)),
                "node {:?} is off the metamap corridors",
                node.pos
            );
        }
        assert!(
            plan_lane_path(
                &graph,
                Vec3::new(-86.0, 0.1, -9.05),
                Vec3::new(-62.0, 0.1, -14.95)
            )
            .is_some(),
            "metamap source must answer police routing"
        );
    }

    #[test]
    fn police_response_entries_share_the_vehicle_controller() {
        // The five authored police entry points feed the same lane graph, A* and
        // pure-pursuit controller the van uses, so the patrol car and the Bearcat
        // can be dispatched from any of them.
        let graph = LaneGraph::from_source(&AuthoredRoadSource);
        let hot_spots = [
            Vec3::new(-62.0, 0.1, -14.95),
            Vec3::new(41.0, 0.1, -38.0),
            Vec3::new(16.0, 0.2, -84.45),
        ];
        assert_eq!(v022_roads::POLICE_RESPONSE_ENTRIES.len(), 5);
        let mut reachable_from_somewhere = vec![false; hot_spots.len()];
        for (pos, label) in v022_roads::POLICE_RESPONSE_ENTRIES {
            let entry = Vec3::from(pos);
            let start = graph.nearest_node(entry).expect("lane near police entry");
            assert!(
                Vec3::from(graph.nodes[start].pos).distance(entry) <= 2.0,
                "{label} entry does not snap to a lane"
            );
            let mut reachable = 0;
            for (index, spot) in hot_spots.iter().enumerate() {
                let goal = graph.nearest_node(*spot).unwrap();
                if graph.astar(start, goal).is_some() {
                    reachable += 1;
                    reachable_from_somewhere[index] = true;
                }
            }
            // The parked tram closes the Des Voeux west terminal loop, so the
            // east-end South Cross entry cannot double back onto the eastbound
            // carriageway. It still covers the rest of the grid; the gap is
            // tracked as the `des_voeux_west_bypass` follow-up instead of being
            // forced with a fake edge.
            assert!(
                reachable >= hot_spots.len() - 1,
                "{label} reaches only {reachable}/{} hot spots",
                hot_spots.len()
            );
        }
        assert!(
            reachable_from_somewhere.iter().all(|reachable| *reachable),
            "every hot spot needs at least one response entry that can drive there"
        );
    }

    #[test]
    fn parked_obstructions_are_pruned_from_the_drivable_graph() {
        // The parked double-decker tram is authored data, but the driving layer
        // must not plan through it: the blocked links are reported instead.
        let graph = LaneGraph::from_source(&AuthoredRoadSource);
        assert_eq!(graph.blocked.len(), 2, "blocked links: {:?}", graph.blocked);
        for (from, to, reason) in &graph.blocked {
            assert!(reason.contains("tram"), "{from}->{to}: {reason}");
            let from_node = graph
                .nodes
                .iter()
                .position(|node| {
                    v022_roads::road_graph()
                        .nodes
                        .iter()
                        .any(|raw| raw.id == *from && raw.pos.to_array() == node.pos)
                })
                .expect("blocked from node");
            let to_node = graph
                .nodes
                .iter()
                .position(|node| {
                    v022_roads::road_graph()
                        .nodes
                        .iter()
                        .any(|raw| raw.id == *to && raw.pos.to_array() == node.pos)
                })
                .expect("blocked to node");
            assert!(
                !graph
                    .edges
                    .iter()
                    .any(|edge| edge.from == from_node && edge.to == to_node),
                "pruned link {from}->{to} still exists in the graph"
            );
        }
    }

    /// W2 fixture: one metamap lane whose authored `control_points` bend 16 m
    /// sideways between two nodes 40 m apart.
    fn curved_map() -> crate::metamap::schema::CityMetaMap {
        use crate::metamap::schema::{
            CHUNK_SIZE_M, CITY_SCHEMA_VERSION, ChunkCoord, CityMetaMap, DistrictId, LaneKindTag,
            MetaChunk, MetaLaneSegment, MetaRoadNode, RoadClass,
        };
        let nodes = vec![
            MetaRoadNode {
                id: 0,
                name: String::from("bend_in"),
                pos: [0.0, 0.0, 0.0],
                junction_id: None,
                width_m: 4.0,
                lane_kind: LaneKindTag::Road,
                stop: None,
            },
            MetaRoadNode {
                id: 1,
                name: String::from("bend_out"),
                pos: [40.0, 0.0, 0.0],
                junction_id: None,
                width_m: 4.0,
                lane_kind: LaneKindTag::Road,
                stop: None,
            },
        ];
        let lanes = vec![MetaLaneSegment {
            id: 0,
            street_name: String::from("Bend Road"),
            district: DistrictId::Central,
            class: RoadClass::UrbanMain,
            from_node: 0,
            to_node: 1,
            left_adjacent_lane: None,
            right_adjacent_lane: None,
            width_m: 4.0,
            speed_limit_mps: 13.9,
            is_tram_track: false,
            control_points: vec![
                [0.0, 0.0, 0.0],
                [10.0, 0.0, 16.0],
                [20.0, 0.0, 16.0],
                [30.0, 0.0, 16.0],
                [40.0, 0.0, 0.0],
            ],
            lane_kind: LaneKindTag::Road,
            two_way: false,
            stop_label: None,
            lanes_total: 1,
            bridge: false,
            tunnel: false,
        }];
        let map = CityMetaMap {
            schema_version: CITY_SCHEMA_VERSION,
            chunk_size_m: CHUNK_SIZE_M,
            chunks: vec![MetaChunk {
                coord: ChunkCoord::new(0, 0),
                district: DistrictId::Central,
                lane_count: 1,
                building_lots: 0,
            }],
            nodes,
            lanes,
            intersections: Vec::new(),
            parked_vehicles: Vec::new(),
        };
        map.validate().expect("curved fixture is valid");
        map
    }

    /// W2 failing test: the planned route has to follow the authored bend.
    ///
    /// Fails today because [`plan_lane_path`] only concatenates lane **nodes**:
    /// the 57.7 m curve becomes a 40 m straight chord through the block on the
    /// inside of the corner.
    #[test]
    fn w2_planned_route_follows_the_authored_bend() {
        let graph = LaneGraph::from_metamap(&curved_map());
        let route = plan_lane_path(&graph, Vec3::new(0.0, 0.0, 0.0), Vec3::new(40.0, 0.0, 0.0))
            .expect("route across the bend");
        let apex = Vec3::new(20.0, 0.0, 16.0);
        let closest = route
            .points
            .iter()
            .map(|point| Vec3::from(*point).distance(apex))
            .fold(f32::INFINITY, f32::min);
        assert!(
            closest < 2.0,
            "route runs the endpoint chord, {closest:.2} m off the authored bend"
        );
        assert!(
            route.length > 55.0,
            "route length {:.2} m is the chord, not the 57.7 m curve",
            route.length
        );
    }
}
