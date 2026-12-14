//! Phase 4b road-network layer for the GTA driving actors.
//!
//! The graph is derived from the HK map's road corridors (Des Voeux tramway,
//! South Cross Avenue, Central Boulevard, Queen's Road, the LKF lane and the
//! MTR exit plaza).  A future interior/road pass can swap [`MapLaneSource`] for
//! another [`LaneSource`] without touching the driving controller or the
//! transport rules.  Paths are searched with A* and followed with a pure-pursuit
//! controller that respects a minimum turn radius and speed limits.

use engine_physics::{HybridPhysicsWorld, RayHit, cast_ray};
use glam::Vec3;

/// One drivable rectangle derived from a road slab. `half` is `(along, across)`
/// in metres, relative to [`RoadCorridor::axis`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RoadCorridor {
    pub id: &'static str,
    pub center: [f32; 3],
    pub half: [f32; 2],
    pub axis: Axis,
    /// Lateral lane offsets from the centreline, in metres.
    pub lanes: [f32; 2],
    pub speed_limit: f32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Axis {
    X,
    Z,
}

impl RoadCorridor {
    pub fn length(&self) -> f32 {
        self.half[0] * 2.0
    }

    pub fn contains(&self, point: Vec3, margin: f32) -> bool {
        let c = Vec3::from(self.center);
        match self.axis {
            Axis::X => {
                (point.x - c.x).abs() <= self.half[0] + margin
                    && (point.z - c.z).abs() <= self.half[1] + margin
            }
            Axis::Z => {
                (point.z - c.z).abs() <= self.half[0] + margin
                    && (point.x - c.x).abs() <= self.half[1] + margin
            }
        }
    }

    /// True when two road slabs overlap, i.e. a legal junction exists.
    pub fn overlaps(&self, other: &Self) -> bool {
        let a = self.aabb();
        let b = other.aabb();
        a.0.x <= b.1.x && a.1.x >= b.0.x && a.0.z <= b.1.z && a.1.z >= b.0.z
    }

    pub fn aabb(&self) -> (Vec3, Vec3) {
        let c = Vec3::from(self.center);
        match self.axis {
            Axis::X => (
                Vec3::new(c.x - self.half[0], c.y, c.z - self.half[1]),
                Vec3::new(c.x + self.half[0], c.y, c.z + self.half[1]),
            ),
            Axis::Z => (
                Vec3::new(c.x - self.half[1], c.y, c.z - self.half[0]),
                Vec3::new(c.x + self.half[1], c.y, c.z + self.half[0]),
            ),
        }
    }
}

/// Swappable graph source. The Level Designer's `trae/v022-gta-interiors`
/// branch can provide a mesh-derived source implementing the same trait.
pub trait LaneSource {
    fn name(&self) -> &'static str;
    fn corridors(&self) -> Vec<RoadCorridor>;
}

/// Road centreline source derived from the built HK road slabs.
#[derive(Clone, Copy, Debug, Default)]
pub struct MapLaneSource;

impl LaneSource for MapLaneSource {
    fn name(&self) -> &'static str {
        "hk_road_slabs"
    }

    fn corridors(&self) -> Vec<RoadCorridor> {
        map_road_corridors()
    }
}

/// Corridors mirroring the v0.2.1/v0.2.2 road slabs.  Centres, half extents and
/// lane offsets are copied from the map builders (`map_hk_v021.rs` /
/// `map_hk_cyberpunk.rs`), so the graph is derived from the actual road surfaces
/// rather than the six scripted anchors.  Corridors overlap only at real
/// junctions, so graph connectors never cut through a block.
pub fn map_road_corridors() -> Vec<RoadCorridor> {
    vec![
        // Des Voeux Road Central: tramway slab, two tram tracks as lanes.
        RoadCorridor {
            id: "des_voeux_tramway",
            center: [-63.25, 0.016, -12.0],
            half: [24.75, 5.0],
            axis: Axis::X,
            lanes: [-2.8, 2.8],
            speed_limit: 7.5,
        },
        // South Cross Avenue, the east-west connector through Central.
        RoadCorridor {
            id: "south_cross_avenue",
            center: [0.0, 0.018, -12.0],
            half: [38.0, 5.0],
            axis: Axis::X,
            lanes: [-2.5, 2.5],
            speed_limit: 9.0,
        },
        // Central north-south boulevard.
        RoadCorridor {
            id: "central_boulevard",
            center: [0.0, 0.015, 0.0],
            half: [44.0, 7.2],
            axis: Axis::Z,
            lanes: [-2.5, 2.5],
            speed_limit: 10.0,
        },
        // East Market Avenue on the east side of the grid.
        RoadCorridor {
            id: "east_market_avenue",
            center: [28.0, 0.019, 0.0],
            half: [34.0, 4.4],
            axis: Axis::Z,
            lanes: [-1.5, 1.5],
            speed_limit: 6.0,
        },
        // Queen's Road extension south from Central.
        RoadCorridor {
            id: "queens_road",
            center: [0.0, 0.016, -66.0],
            half: [22.0, 7.2],
            axis: Axis::Z,
            lanes: [-2.5, 2.5],
            speed_limit: 8.0,
        },
        // Queen's Road cross street at z = -72.
        RoadCorridor {
            id: "queens_road_cross",
            center: [0.0, 0.017, -72.0],
            half: [36.0, 5.0],
            axis: Axis::X,
            lanes: [-2.5, 2.5],
            speed_limit: 7.0,
        },
        // Lan Kwai Fong lane (pedestrian-grade slab, low limit).  The MTR
        // emergency exit kiosk at (16, -81) sits on this slab.
        RoadCorridor {
            id: "lkf_lane",
            center: [20.75, 0.10, -82.0],
            half: [13.25, 4.0],
            axis: Axis::X,
            lanes: [-1.6, 1.6],
            speed_limit: 4.5,
        },
    ]
}

/// Lane graph node.
#[derive(Clone, Debug, PartialEq)]
pub struct LaneNode {
    pub pos: [f32; 3],
    pub corridor: usize,
    /// Posted limit of the corridor (or the stop approach) in m/s.
    pub speed_limit: f32,
    /// True for one of the six `cash_route()` stop anchors.
    pub stop: bool,
    pub stop_id: Option<&'static str>,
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
}

impl LaneGraph {
    pub fn from_source(source: &impl LaneSource, stops: &[(&'static str, Vec3)]) -> Self {
        build_graph(source.name(), &source.corridors(), stops)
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

fn build_graph(
    source: &'static str,
    corridors: &[RoadCorridor],
    stops: &[(&'static str, Vec3)],
) -> LaneGraph {
    let mut graph = LaneGraph {
        source,
        nodes: Vec::new(),
        edges: Vec::new(),
    };
    // Two authored lane centres per corridor; nodes every 4 m.
    for (corridor_index, corridor) in corridors.iter().enumerate() {
        let c = Vec3::from(corridor.center);
        let mut lane_chain: Vec<Vec<usize>> = Vec::new();
        for lane in corridor.lanes {
            let steps = (corridor.length() / 4.0).floor().max(1.0) as usize;
            let mut chain = Vec::with_capacity(steps + 1);
            for step in 0..=steps {
                let along = -corridor.half[0] + step as f32 * 4.0;
                let pos = match corridor.axis {
                    Axis::X => Vec3::new(c.x + along, c.y, c.z + lane),
                    Axis::Z => Vec3::new(c.x + lane, c.y, c.z + along),
                };
                let node = graph.nodes.len();
                graph.nodes.push(LaneNode {
                    pos: pos.to_array(),
                    corridor: corridor_index,
                    speed_limit: corridor.speed_limit,
                    stop: false,
                    stop_id: None,
                });
                chain.push(node);
                if let Some(&prev) = chain.iter().rev().nth(1) {
                    let speed = corridor.speed_limit;
                    graph.edges.push(LaneEdge {
                        from: prev,
                        to: node,
                        speed_limit: speed,
                    });
                    graph.edges.push(LaneEdge {
                        from: node,
                        to: prev,
                        speed_limit: speed,
                    });
                }
            }
            lane_chain.push(chain);
        }
        // Lane changes: link the two lane chains at matching stations and one
        // station ahead, so a vehicle can weave around a stopped vehicle or
        // change lane over a diagonal instead of a right angle.
        if lane_chain.len() == 2 {
            let speed = corridor.speed_limit.min(4.5);
            let (lane_a, lane_b) = (&lane_chain[0], &lane_chain[1]);
            for index in 0..lane_a.len().min(lane_b.len()) {
                let pairs = [
                    (lane_a[index], lane_b[index]),
                    (lane_b[index], lane_a[index]),
                ];
                for (from, to) in pairs {
                    graph.edges.push(LaneEdge {
                        from,
                        to,
                        speed_limit: speed,
                    });
                }
                if let (Some(&next_a), Some(&next_b)) =
                    (lane_a.get(index + 1), lane_b.get(index + 1))
                {
                    for (from, to) in [
                        (lane_a[index], next_b),
                        (next_b, lane_a[index]),
                        (lane_b[index], next_a),
                        (next_a, lane_b[index]),
                    ] {
                        graph.edges.push(LaneEdge {
                            from,
                            to,
                            speed_limit: speed,
                        });
                    }
                }
            }
        }
    }
    // Junction connectors only between overlapping road slabs, and only when
    // the nodes are already close (so the connector stays on the junction).
    let overlap_pairs: Vec<(usize, usize)> = (0..corridors.len())
        .flat_map(|a| ((a + 1)..corridors.len()).map(move |b| (a, b)))
        .filter(|(a, b)| corridors[*a].overlaps(&corridors[*b]))
        .collect();
    for (a, b) in overlap_pairs {
        let nodes_a: Vec<usize> = graph
            .nodes
            .iter()
            .enumerate()
            .filter(|(_, node)| node.corridor == a)
            .map(|(index, _)| index)
            .collect();
        let nodes_b: Vec<usize> = graph
            .nodes
            .iter()
            .enumerate()
            .filter(|(_, node)| node.corridor == b)
            .map(|(index, _)| index)
            .collect();
        for &na in &nodes_a {
            for &nb in &nodes_b {
                let pa = Vec3::from(graph.nodes[na].pos);
                let pb = Vec3::from(graph.nodes[nb].pos);
                if pa.distance(pb) <= 6.0 {
                    graph.edges.push(LaneEdge {
                        from: na,
                        to: nb,
                        speed_limit: 4.5,
                    });
                    graph.edges.push(LaneEdge {
                        from: nb,
                        to: na,
                        speed_limit: 4.5,
                    });
                }
            }
        }
    }
    // Stop nodes: snap each `cash_route()` anchor onto the nearest lane node so
    // the six beats become explicit graph stops.  An off-lane anchor gets its
    // own node wired to every lane node within 4 m, so the stop can be
    // approached from either direction instead of a one-way spur.
    for (id, anchor) in stops {
        let Some(nearest) = graph.nearest_node(*anchor) else {
            continue;
        };
        let node = if Vec3::from(graph.nodes[nearest].pos).distance(*anchor) <= 1.5 {
            nearest
        } else {
            let index = graph.nodes.len();
            graph.nodes.push(LaneNode {
                pos: anchor.to_array(),
                corridor: graph.nodes[nearest].corridor,
                speed_limit: graph.nodes[nearest].speed_limit.min(4.0),
                stop: false,
                stop_id: None,
            });
            let mut linked = 0usize;
            for (candidate, node) in graph.nodes.iter().enumerate() {
                if candidate == index || node.stop || linked >= 4 {
                    continue;
                }
                if Vec3::from(node.pos).distance(*anchor) <= 4.0 {
                    graph.edges.push(LaneEdge {
                        from: candidate,
                        to: index,
                        speed_limit: 4.0,
                    });
                    graph.edges.push(LaneEdge {
                        from: index,
                        to: candidate,
                        speed_limit: 4.0,
                    });
                    linked += 1;
                }
            }
            if linked == 0 {
                graph.edges.push(LaneEdge {
                    from: nearest,
                    to: index,
                    speed_limit: 4.0,
                });
                graph.edges.push(LaneEdge {
                    from: index,
                    to: nearest,
                    speed_limit: 4.0,
                });
            }
            index
        };
        graph.nodes[node].stop = true;
        graph.nodes[node].stop_id = Some(id);
    }
    graph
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

/// Runs A* between the start and each stop in order and concatenates the
/// resulting lane points.
pub fn plan_lane_route(
    graph: &LaneGraph,
    start: Vec3,
    stops: &[(&'static str, Vec3)],
) -> Option<LaneRoute> {
    let start_node = graph.nearest_node(start)?;
    let mut route = LaneRoute {
        source: graph.source,
        points: vec![start.to_array()],
        speed_limit: 7.5,
        ..LaneRoute::default()
    };
    let mut current = start_node;
    let mut speed_limit = f32::INFINITY;
    for (id, stop_pos) in stops {
        let goal = graph.nearest_node(*stop_pos)?;
        let segment = graph.astar(current, goal)?;
        // Only keep lane nodes that actually close the distance to the stop.
        // The first A* node can sit behind the spawn point, and junction nodes
        // can briefly backtrack; both would make a pure-pursuit controller
        // orbit, so they are dropped here.
        let mut best = route
            .points
            .last()
            .map_or(f32::INFINITY, |last| Vec3::from(*last).distance(*stop_pos));
        for node in segment {
            let pos = graph.nodes[node].pos;
            let remaining = Vec3::from(pos).distance(*stop_pos);
            if remaining >= best - 0.05 {
                continue;
            }
            best = remaining;
            speed_limit = speed_limit.min(graph.nodes[node].speed_limit);
            let duplicate = route
                .points
                .last()
                .is_some_and(|last| Vec3::from(*last).distance(Vec3::from(pos)) < 0.25);
            if duplicate {
                route.nodes.push(node);
            } else {
                route.points.push(pos);
                route.nodes.push(node);
            }
        }
        // Halt exactly on the anchor, even when the nearest lane node is offset.
        if route
            .points
            .last()
            .is_none_or(|last| Vec3::from(*last).distance(*stop_pos) > 0.25)
        {
            route.points.push(stop_pos.to_array());
            route.nodes.push(goal);
        }
        route.stops.push(route.points.len() - 1);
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
    // exactly on their anchors.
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
    let tangent = (radius * half).min(l1 * 0.9).min(l2 * 0.9);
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
    pub violations: Vec<RouteViolation>,
}

impl RouteValidation {
    #[allow(dead_code)]
    pub fn is_ok(&self) -> bool {
        self.violations.is_empty() && self.report.is_some()
    }

    pub fn summary(&self) -> String {
        match (&self.report, self.violations.first()) {
            (Some(report), None) => format!(
                "OK samples={} length={:.1}m max_slope={:.1}deg min_turn_r={:.1}m stops={} corridors={}",
                report.samples,
                report.length,
                report.max_slope_deg,
                report.min_turn_radius,
                report.stops_reached,
                report.corridors_used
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
        if !clear_of_buildings(*sample, static_aabbs) {
            validation.violations.push(RouteViolation {
                sample: sample_count,
                segment,
                reason: String::from("sample intersects a building/collision mesh"),
                pos: sample.to_array(),
            });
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
    let mut min_radius = f32::INFINITY;
    let mut min_radius_at = None;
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
    }
    if min_radius.is_finite() && min_radius < 5.0 {
        let (pos, segment) = min_radius_at.unwrap_or((Vec3::ZERO, 0));
        validation.violations.push(RouteViolation {
            sample: samples.len(),
            segment,
            reason: format!("turn radius {min_radius:.2}m below 5.0m"),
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
        min_turn_radius: if min_radius.is_finite() {
            min_radius
        } else {
            0.0
        },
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
    });
    validation
}

fn ground_hit(world: &HybridPhysicsWorld, sample: Vec3) -> Option<RayHit> {
    cast_ray(world, sample + Vec3::Y * 2.0, -Vec3::Y, 4.0, true)
}

fn clear_of_buildings(sample: Vec3, static_aabbs: &[engine_core::Aabb]) -> bool {
    // Check the chassis centre and both shoulders at bonnet height. Thin road
    // and pavement AABBs are ignored because they never reach 0.7 m.
    let probes = [
        sample + Vec3::Y * 1.0,
        sample + Vec3::Y * 1.0 + Vec3::X * 1.3,
        sample + Vec3::Y * 1.0 - Vec3::X * 1.3,
        sample + Vec3::Y * 1.0 + Vec3::Z * 1.3,
        sample + Vec3::Y * 1.0 - Vec3::Z * 1.3,
    ];
    for probe in probes {
        for aabb in static_aabbs {
            if aabb.max.y - aabb.min.y < 0.7 {
                continue;
            }
            if probe.x >= aabb.min.x - 0.3
                && probe.x <= aabb.max.x + 0.3
                && probe.y >= aabb.min.y
                && probe.y <= aabb.max.y
                && probe.z >= aabb.min.z - 0.3
                && probe.z <= aabb.max.z + 0.3
            {
                return false;
            }
        }
    }
    true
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

    #[test]
    fn map_source_builds_a_connected_lane_graph_with_six_stops() {
        let graph = LaneGraph::from_source(&MapLaneSource, &stops());
        assert_eq!(graph.source, "hk_road_slabs");
        assert!(graph.node_count() > 100);
        assert!(graph.edge_count() > graph.node_count());
        let stop_nodes = graph.nodes.iter().filter(|node| node.stop).count();
        assert_eq!(stop_nodes, 6, "one graph stop per cash-route anchor");
        let start = graph.nearest_node(Vec3::new(-86.0, 0.1, -14.8)).unwrap();
        for (_, anchor) in stops() {
            let goal = graph.nearest_node(anchor).unwrap();
            assert!(
                graph.astar(start, goal).is_some(),
                "A* must reach {anchor:?}"
            );
        }
    }

    #[test]
    fn planned_route_covers_every_cash_anchor() {
        let graph = LaneGraph::from_source(&MapLaneSource, &stops());
        let start = Vec3::new(-86.0, 0.1, -14.8);
        let route = plan_lane_route(&graph, start, &stops()).expect("route");
        assert_eq!(route.stop_ids.len(), 6);
        assert_eq!(route.stops.len(), 6);
        for (id, anchor) in stops() {
            let reached = route
                .points
                .iter()
                .any(|point| Vec3::from(*point).distance(anchor) <= 1.7);
            assert!(reached, "route reaches {id}");
        }
        // The depot gate to the drop-off is ~47 m of Des Voeux asphalt; allow
        // for the lane change, but reject a silly cross-district detour.
        assert!(
            (45.0..90.0).contains(&route.length),
            "route length {:.1}m should stay on Des Voeux",
            route.length
        );
        assert!(route.speed_limit <= 7.5);
    }

    #[test]
    fn a_star_prefers_the_direct_lane_and_avoids_unknown_nodes() {
        let graph = LaneGraph::from_source(&MapLaneSource, &stops());
        let start = graph.nearest_node(Vec3::new(-80.0, 0.1, -14.8)).unwrap();
        let goal = graph.nearest_node(Vec3::new(-50.0, 0.1, -12.0)).unwrap();
        let path = graph.astar(start, goal).expect("path");
        assert_eq!(path.first(), Some(&start));
        assert_eq!(path.last(), Some(&goal));
        assert!(path.len() > 3);
        assert!(graph.astar(start, 99_999).is_none());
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
        let mut previous_yaw = yaw;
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
            previous_yaw = yaw;
        }
        let _ = previous_yaw;
        assert!(
            min_radius >= controller.min_turn_radius - 0.25,
            "min radius {min_radius:.2} must stay near {:.2}",
            controller.min_turn_radius
        );
        assert!(pos.z > 2.0, "controller actually drives the path");
    }

    #[test]
    fn validation_flags_a_route_through_a_block() {
        let corridors = map_road_corridors();
        let route = LaneRoute {
            points: vec![[0.0, 0.1, -12.0], [0.0, 0.1, -30.0]],
            stops: vec![1],
            stop_ids: vec!["test"],
            length: 18.0,
            source: "test",
            nodes: vec![],
            speed_limit: 5.0,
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
    fn planning_routes_across_districts_on_road_slabs() {
        // Queen's Road to Des Voeux has to run up the Queens Road extension,
        // through Central Boulevard and out along South Cross Avenue.  That is
        // longer than a straight line but stays on the modelled road slabs.
        let graph = LaneGraph::from_source(&MapLaneSource, &stops());
        let start = graph.nearest_node(Vec3::new(0.0, 0.1, -60.0)).unwrap();
        let goal = graph.nearest_node(Vec3::new(-60.0, 0.1, -14.8)).unwrap();
        let path = graph.astar(start, goal).expect("path");
        let corridors = map_road_corridors();
        let points: Vec<Vec3> = path
            .iter()
            .map(|node| Vec3::from(graph.nodes[*node].pos))
            .collect();
        let used: std::collections::BTreeSet<usize> = points
            .iter()
            .filter_map(|point| corridors.iter().position(|c| c.contains(*point, 1.2)))
            .collect();
        assert!(
            used.len() >= 3,
            "cross-district route uses several corridors: {used:?}"
        );
        assert_eq!(points.len(), path.len());
        assert!(
            points
                .iter()
                .all(|point| corridors.iter().any(|c| c.contains(*point, 1.2))),
            "every A* node sits on a road corridor"
        );
    }

    #[test]
    fn lkf_lane_stays_a_separate_component_without_a_vehicle_connector() {
        // The LKF slab sits behind the z = -78 retaining wall and has no
        // modelled vehicle ramp, so the graph keeps it separate instead of
        // cutting a connector through the wall.  This is the map data the
        // interiors/road pass still has to supply.
        let graph = LaneGraph::from_source(&MapLaneSource, &stops());
        let corridors = map_road_corridors();
        let queens = graph.nearest_node(Vec3::new(0.0, 0.1, -60.0)).unwrap();
        let lane = graph.nearest_node(Vec3::new(20.0, 0.1, -82.0)).unwrap();
        assert_eq!(corridors[graph.nodes[lane].corridor].id, "lkf_lane");
        assert_ne!(corridors[graph.nodes[queens].corridor].id, "lkf_lane");
        assert!(
            graph.astar(queens, lane).is_none(),
            "no drivable connector is modelled yet"
        );
    }

    #[test]
    fn planned_cash_route_passes_route_validation() {
        let corridors = map_road_corridors();
        let graph = LaneGraph::from_source(&MapLaneSource, &stops());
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
        assert_eq!(report.corridors_used, 1, "cash route stays on Des Voeux");
        assert!(report.samples > 40);
    }
}
