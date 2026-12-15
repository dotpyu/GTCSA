//! Lane-level traffic intelligence: hierarchical A*, the Intelligent Driver
//! Model and the deterministic ambient traffic pool.
//!
//! **Routing.** A* runs on two tiers. The coarse tier searches the authored road
//! nodes for the *intersection gate* sequence (nodes that are not a plain
//! degree-two pass-through), which is the same trick a city-scale router uses to
//! keep the search space tiny. The fine tier then runs a lane-level A* between
//! consecutive gates with turn-angle penalties, dynamic blockage penalties and
//! lane-change edges (`+4.5 m`) through
//! [`MetaLaneSegment::left_adjacent_lane`] / `right_adjacent_lane`, so a lane
//! blocked by a parked car is overtaken rather than ploughed through. If the
//! coarse tier cannot connect two lane chains, the fine tier runs directly.
//!
//! **Longitudinal control.** [`idm_accel`] is the Intelligent Driver Model,
//! queried against the `18 m` lead gap produced by the spatial index.
//!
//! **Ambient traffic.** [`AmbientTrafficPool`] runs 8 / 16 / 24 vehicles
//! (`Performance` / `Standard` / `Ultra`) inside an `80 m .. 220 m` annulus around
//! the player and never pops one in inside the `85 m` camera frustum. Spawn and
//! recycle decisions use an integer xorshift RNG, so the same seed always yields
//! the same traffic.

use std::cmp::Reverse;
use std::collections::{BTreeSet, BinaryHeap};

use glam::Vec3;

use crate::metamap::schema::{CityMetaMap, LaneKindTag, MetaIntersection, RoadClass, SignalPhase};

/// Cost of moving to an adjacent same-direction lane, in metres of progress.
pub const LANE_CHANGE_COST_M: f32 = 4.5;
/// Turn penalty, in metres of progress per degree of heading change.
pub const TURN_COST_PER_DEGREE_M: f32 = 0.15;
/// Penalty for driving through a lane that is currently blocked.
pub const BLOCKED_LANE_COST_M: f32 = 400.0;
/// Fastest lane in the city; the A* heuristic normalises against it.
pub const MAX_CITY_SPEED_MPS: f32 = 22.2;
/// Best-case cost per metre (fastest lane), used by the A* heuristic.
const MIN_COST_PER_M: f32 = 0.6;
/// Ambient traffic annulus around the player, in metres.
pub const AMBIENT_SPAWN_MIN_M: f32 = 80.0;
pub const AMBIENT_SPAWN_MAX_M: f32 = 220.0;
pub const AMBIENT_DESPAWN_M: f32 = 260.0;
/// Nothing spawns closer than this inside the camera cone.
pub const AMBIENT_FRUSTUM_MIN_M: f32 = 85.0;
/// Half angle of the camera cone used for the pop-in test.
pub const AMBIENT_FRUSTUM_HALF_ANGLE_DEG: f32 = 38.0;
/// Minimum bumper distance between two ambient vehicles on the same lane.
pub const AMBIENT_MIN_SPACING_M: f32 = 14.0;
/// Lead-gap scan distance used by the IDM.
pub const IDM_LOOKAHEAD_M: f32 = 18.0;

// ---------------------------------------------------------------------------
// Lane network
// ---------------------------------------------------------------------------

/// One lane as the traffic layer sees it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct NetLane {
    pub id: u32,
    pub from_node: u32,
    pub to_node: u32,
    pub start: Vec3,
    pub end: Vec3,
    pub length_m: f32,
    pub speed_limit_mps: f32,
    pub class: RoadClass,
    pub lane_kind: LaneKindTag,
    pub is_tram_track: bool,
    pub left: Option<u32>,
    pub right: Option<u32>,
}

impl NetLane {
    pub fn direction(&self) -> Vec3 {
        (self.end - self.start).normalize_or_zero()
    }

    pub fn point_at(&self, distance: f32) -> Vec3 {
        if self.length_m <= 1e-3 {
            return self.start;
        }
        self.start
            .lerp(self.end, (distance / self.length_m).clamp(0.0, 1.0))
    }

    pub fn yaw(&self) -> f32 {
        let direction = self.direction();
        direction.x.atan2(direction.z)
    }
}

/// A planned drive over lane segments.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct LanePath {
    pub lanes: Vec<u32>,
    pub points: Vec<[f32; 3]>,
    pub length_m: f32,
    pub cost: f32,
    pub lane_changes: u32,
}

/// A hierarchical plan: the coarse intersection gates plus the fine lane path.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct HierarchicalRoute {
    pub gates: Vec<u32>,
    pub path: LanePath,
}

impl HierarchicalRoute {
    pub fn lanes(&self) -> &[u32] {
        &self.path.lanes
    }

    pub fn points(&self) -> &[[f32; 3]] {
        &self.path.points
    }

    pub fn length_m(&self) -> f32 {
        self.path.length_m
    }
}

/// Lane graph plus the signal table, built once per metamap document.
#[derive(Clone, Debug, Default)]
pub struct LaneNetwork {
    lanes: Vec<NetLane>,
    slot: Vec<Option<usize>>,
    nodes: Vec<Vec3>,
    outgoing: Vec<Vec<u32>>,
    incoming: Vec<Vec<u32>>,
    is_gate: Vec<bool>,
    signals: Vec<MetaIntersection>,
    lane_signal: Vec<Option<usize>>,
    inferred_links: usize,
}

impl LaneNetwork {
    pub fn from_metamap(map: &CityMetaMap) -> Self {
        let mut network = Self {
            nodes: map.nodes.iter().map(|node| node.position()).collect(),
            outgoing: vec![Vec::new(); map.nodes.len()],
            incoming: vec![Vec::new(); map.nodes.len()],
            is_gate: vec![false; map.nodes.len()],
            signals: map.intersections.clone(),
            ..Self::default()
        };
        let max_lane = map.lanes.iter().map(|lane| lane.id).max().unwrap_or(0) as usize;
        network.slot = vec![None; max_lane + 1];
        network.lane_signal = vec![None; max_lane + 1];
        for lane in &map.lanes {
            let Some((start, end)) = map.lane_ends(lane.id) else {
                continue;
            };
            let net = NetLane {
                id: lane.id,
                from_node: lane.from_node,
                to_node: lane.to_node,
                start,
                end,
                length_m: start.distance(end),
                speed_limit_mps: lane.speed_limit_mps,
                class: lane.class,
                lane_kind: lane.lane_kind,
                is_tram_track: lane.is_tram_track,
                left: lane.left_adjacent_lane,
                right: lane.right_adjacent_lane,
            };
            let signal = map.intersection_for_lane(lane.id).and_then(|signal| {
                network
                    .signals
                    .iter()
                    .position(|candidate| candidate.id == signal.id)
            });
            network.lane_signal[lane.id as usize] = signal;
            network.outgoing[lane.from_node as usize].push(lane.id);
            network.incoming[lane.to_node as usize].push(lane.id);
            network.slot[lane.id as usize] = Some(network.lanes.len());
            network.lanes.push(net);
        }
        network.lanes.sort_by_key(|lane| lane.id);
        // Sorting invalidates the slot cache.
        for (index, lane) in network.lanes.iter().enumerate() {
            network.slot[lane.id as usize] = Some(index);
        }
        network.infer_missing_adjacency();
        network.mark_gates();
        for list in network
            .outgoing
            .iter_mut()
            .chain(network.incoming.iter_mut())
        {
            list.sort_unstable();
        }
        network
    }

    /// Same-direction parallel lanes without an authored link are linked from
    /// geometry (offset `2.4..4.6 m`, at least `8 m` of overlap, `< 15°` apart).
    /// Deterministic: the closest lane wins, ties break on lane id.
    fn infer_missing_adjacency(&mut self) {
        let count = self.lanes.len();
        if count < 2 {
            return;
        }
        let geometry: Vec<(Vec3, Vec3, f32)> = self
            .lanes
            .iter()
            .map(|lane| (lane.start, lane.end, lane.length_m))
            .collect();
        for i in 0..count {
            if self.lanes[i].left.is_some() || self.lanes[i].right.is_some() {
                continue;
            }
            let (a_start, a_end, a_len) = geometry[i];
            let a_dir = (a_end - a_start).normalize_or_zero();
            if a_dir.length_squared() < 0.5 {
                continue;
            }
            let right = Vec3::new(a_dir.z, 0.0, -a_dir.x);
            let mut best: Option<(f32, usize, bool)> = None;
            for j in 0..count {
                if i == j {
                    continue;
                }
                let (b_start, b_end, b_len) = geometry[j];
                let b_dir = (b_end - b_start).normalize_or_zero();
                if a_dir.dot(b_dir) < 0.966 {
                    continue;
                }
                let delta = b_start - a_start;
                let lateral = delta.dot(right);
                if !(2.4..=4.6).contains(&lateral.abs()) {
                    continue;
                }
                if delta.dot(a_dir).abs() > 6.0 {
                    continue;
                }
                let overlap = a_len.min(b_len) - delta.dot(a_dir).abs();
                if overlap < 8.0 {
                    continue;
                }
                let better = match best {
                    None => true,
                    Some((distance, other, _)) => {
                        lateral.abs() < distance - 1e-3
                            || ((lateral.abs() - distance).abs() <= 1e-3
                                && self.lanes[j].id < self.lanes[other].id)
                    }
                };
                if better {
                    best = Some((lateral.abs(), j, lateral > 0.0));
                }
            }
            if let Some((_, j, on_right)) = best {
                if on_right {
                    self.lanes[i].right = Some(self.lanes[j].id);
                    if self.lanes[j].left.is_none() {
                        self.lanes[j].left = Some(self.lanes[i].id);
                    }
                } else {
                    self.lanes[i].left = Some(self.lanes[j].id);
                    if self.lanes[j].right.is_none() {
                        self.lanes[j].right = Some(self.lanes[i].id);
                    }
                }
                self.inferred_links += 1;
            }
        }
    }

    /// A gate is a node that is not a plain degree-two pass-through: junctions,
    /// terminals and one-way splits all qualify.
    fn mark_gates(&mut self) {
        for node in 0..self.is_gate.len() {
            let out = self.outgoing[node].len();
            let incoming = self.incoming[node].len();
            self.is_gate[node] = out != 1 || incoming != 1 || out + incoming != 2;
        }
    }

    /// Links filled in from geometry instead of being authored.
    pub fn inferred_links(&self) -> usize {
        self.inferred_links
    }

    pub fn lane(&self, id: u32) -> Option<NetLane> {
        self.lanes
            .get(*self.slot.get(id as usize)?.as_ref()?)
            .copied()
    }

    pub fn lanes(&self) -> &[NetLane] {
        &self.lanes
    }

    pub fn node_position(&self, node: u32) -> Option<Vec3> {
        self.nodes.get(node as usize).copied()
    }

    pub fn gate_count(&self) -> usize {
        self.is_gate.iter().filter(|gate| **gate).count()
    }

    pub fn signals(&self) -> &[MetaIntersection] {
        &self.signals
    }

    pub fn point_at(&self, lane: u32, distance: f32) -> Option<Vec3> {
        self.lane(lane).map(|lane| lane.point_at(distance))
    }

    /// Centre of a lane (ambient-traffic candidate test).
    pub fn lane_center(&self, id: u32) -> Option<Vec3> {
        self.lane(id).map(|lane| lane.start.lerp(lane.end, 0.5))
    }

    /// Signal state governing `lane` at `now_secs`.
    pub fn phase_for_lane(&self, lane: u32, now_secs: f32) -> Option<SignalPhase> {
        let signal = self.lane_signal.get(lane as usize).copied().flatten()?;
        let intersection = self.signals.get(signal)?;
        let direction = self.lane(lane)?.direction();
        Some(intersection.phase_for_lane(lane, direction, now_secs))
    }

    /// Nearest lane to a world position (bridge between the spatial index and
    /// ad-hoc queries; the grid is the fast path).
    pub fn nearest_lane(&self, pos: Vec3, max_radius: f32) -> Option<(u32, f32)> {
        let mut best: Option<(u32, f32)> = None;
        for lane in &self.lanes {
            let (_, _, distance) = closest_on_segment(pos, lane.start, lane.end);
            if distance > max_radius {
                continue;
            }
            if best.is_none_or(|(id, current)| {
                distance < current - 1e-4 || ((distance - current).abs() <= 1e-4 && lane.id < id)
            }) {
                best = Some((lane.id, distance));
            }
        }
        best
    }

    /// Outgoing lanes from a lane's end node, straightest first.
    fn onward(&self, lane: &NetLane, blocked: &BTreeSet<u32>) -> Vec<(u32, f32)> {
        let direction = lane.direction();
        let mut candidates: Vec<(u32, f32, f32)> = self.outgoing[lane.to_node as usize]
            .iter()
            .filter_map(|id| self.lane(*id))
            .filter(|next| !blocked.contains(&next.id))
            .map(|next| {
                let angle = direction
                    .dot(next.direction())
                    .clamp(-1.0, 1.0)
                    .acos()
                    .to_degrees();
                (next.id, lane_cost(&next), angle * TURN_COST_PER_DEGREE_M)
            })
            .collect();
        candidates.sort_by(|a, b| a.2.total_cmp(&b.2).then_with(|| a.0.cmp(&b.0)));
        candidates
            .into_iter()
            .map(|(id, cost, turn)| (id, cost + turn))
            .collect()
    }

    fn successors(&self, lane: &NetLane, blocked: &BTreeSet<u32>) -> Vec<(u32, f32)> {
        let mut out = self.onward(lane, blocked);
        for adjacent in [lane.left, lane.right].into_iter().flatten() {
            let Some(next) = self.lane(adjacent) else {
                continue;
            };
            if blocked.contains(&next.id) {
                continue;
            }
            // A lane change costs the lateral move *and* the travel of the
            // lane being entered, exactly like an onward link.
            out.push((next.id, LANE_CHANGE_COST_M + lane_cost(&next)));
        }
        out.sort_by(|a, b| a.0.cmp(&b.0));
        out
    }

    /// Hierarchical route from one lane to another.
    pub fn plan(&self, from_lane: u32, to_lane: u32, blocked: &[u32]) -> Option<HierarchicalRoute> {
        let from = self.lane(from_lane)?;
        let to = self.lane(to_lane)?;
        let blocked: BTreeSet<u32> = blocked.iter().copied().collect();
        if from_lane == to_lane {
            let mut path = self.single_lane_path(from);
            path.cost += if blocked.contains(&from.id) {
                BLOCKED_LANE_COST_M
            } else {
                0.0
            };
            return Some(HierarchicalRoute {
                gates: vec![from.from_node, from.to_node],
                path,
            });
        }
        let gates = self.coarse_gates(from.to_node, to.from_node, &blocked);
        if let Some(gates) = &gates {
            if let Some(path) = self.fine_path(from_lane, to_lane, gates, &blocked) {
                return Some(HierarchicalRoute {
                    gates: gates.clone(),
                    path,
                });
            }
        }
        // No coarse corridor (or a gate leg the lane graph cannot serve): fall
        // back to a single lane-level search so routing never dead-ends.
        let lanes = self.astar_lanes(from_lane, Goal::Lane(to_lane), &blocked)?;
        let path = self.build_path(&lanes);
        Some(HierarchicalRoute {
            gates: vec![from.to_node, to.to_node],
            path,
        })
    }

    fn fine_path(
        &self,
        from_lane: u32,
        to_lane: u32,
        gates: &[u32],
        blocked: &BTreeSet<u32>,
    ) -> Option<LanePath> {
        let mut lanes: Vec<u32> = vec![from_lane];
        let mut cursor = from_lane;
        for gate in gates.iter().skip(1) {
            let leg = self.astar_lanes(cursor, Goal::Node(*gate), blocked)?;
            // `leg` starts with `cursor`; drop the duplicate when appending.
            lanes.extend(leg.iter().skip(1).copied());
            cursor = *leg.last()?;
        }
        if cursor != to_lane {
            lanes.push(to_lane);
        }
        Some(self.build_path(&lanes))
    }

    /// Coarse A* over road nodes; returns the gate sequence including both ends.
    pub fn coarse_gates(
        &self,
        start_node: u32,
        goal_node: u32,
        blocked: &BTreeSet<u32>,
    ) -> Option<Vec<u32>> {
        if start_node as usize >= self.nodes.len() || goal_node as usize >= self.nodes.len() {
            return None;
        }
        if start_node == goal_node {
            return Some(vec![start_node]);
        }
        let goal_pos = self.nodes[goal_node as usize];
        let count = self.nodes.len();
        let mut g = vec![f32::INFINITY; count];
        let mut came: Vec<Option<u32>> = vec![None; count];
        let mut closed = vec![false; count];
        let mut heap: BinaryHeap<Reverse<(i64, u32)>> = BinaryHeap::new();
        g[start_node as usize] = 0.0;
        heap.push(Reverse((0, start_node)));
        while let Some(Reverse((_, node))) = heap.pop() {
            if closed[node as usize] {
                continue;
            }
            closed[node as usize] = true;
            if node == goal_node {
                let mut path = vec![node];
                let mut cursor = node;
                while let Some(previous) = came[cursor as usize] {
                    path.push(previous);
                    cursor = previous;
                }
                path.reverse();
                return Some(compress_gates(&path, &self.is_gate));
            }
            for lane in self.outgoing[node as usize]
                .iter()
                .filter_map(|id| self.lane(*id))
            {
                let mut step = lane.length_m * cost_weight(lane.speed_limit_mps);
                if blocked.contains(&lane.id) {
                    step += BLOCKED_LANE_COST_M;
                }
                let tentative = g[node as usize] + step;
                let next = lane.to_node;
                if tentative < g[next as usize] - 1e-4 {
                    g[next as usize] = tentative;
                    came[next as usize] = Some(node);
                    let heuristic = self.nodes[next as usize].distance(goal_pos) * MIN_COST_PER_M;
                    heap.push(Reverse((sort_key(tentative + heuristic), next)));
                }
            }
        }
        None
    }

    fn astar_lanes(
        &self,
        start_lane: u32,
        goal: Goal,
        blocked: &BTreeSet<u32>,
    ) -> Option<Vec<u32>> {
        let start_slot = *self.slot.get(start_lane as usize)?.as_ref()?;
        let goal_pos = match goal {
            Goal::Node(node) => *self.nodes.get(node as usize)?,
            Goal::Lane(lane) => self.lane(lane)?.end,
        };
        let count = self.lanes.len();
        let mut g = vec![f32::INFINITY; count];
        let mut came: Vec<Option<usize>> = vec![None; count];
        let mut closed = vec![false; count];
        let mut heap: BinaryHeap<Reverse<(i64, u32)>> = BinaryHeap::new();
        g[start_slot] = 0.0;
        let heuristic = |lane: &NetLane| lane.end.distance(goal_pos) * MIN_COST_PER_M;
        heap.push(Reverse((
            sort_key(heuristic(&self.lanes[start_slot])),
            start_lane,
        )));
        while let Some(Reverse((_, lane_id))) = heap.pop() {
            let Some(slot) = self.slot.get(lane_id as usize).and_then(|slot| *slot) else {
                continue;
            };
            if closed[slot] {
                continue;
            }
            closed[slot] = true;
            let current = self.lanes[slot];
            let reached = match goal {
                Goal::Lane(lane) => lane_id == lane,
                Goal::Node(node) => current.to_node == node,
            };
            if reached {
                return Some(self.reconstruct(&came, slot));
            }
            for (next_id, cost) in self.successors(&current, blocked) {
                let Some(next_slot) = self.slot.get(next_id as usize).and_then(|slot| *slot) else {
                    continue;
                };
                let next = self.lanes[next_slot];
                let mut step = cost;
                if blocked.contains(&next_id) {
                    step += BLOCKED_LANE_COST_M;
                }
                let tentative = g[slot] + step;
                if tentative < g[next_slot] - 1e-4 {
                    g[next_slot] = tentative;
                    came[next_slot] = Some(slot);
                    heap.push(Reverse((sort_key(tentative + heuristic(&next)), next_id)));
                }
            }
        }
        None
    }

    fn reconstruct(&self, came: &[Option<usize>], last_slot: usize) -> Vec<u32> {
        let mut lanes = vec![self.lanes[last_slot].id];
        let mut cursor = last_slot;
        let mut guard = 0;
        while let Some(previous) = came[cursor] {
            lanes.push(self.lanes[previous].id);
            cursor = previous;
            guard += 1;
            if guard > 4096 {
                break;
            }
        }
        lanes.reverse();
        lanes
    }

    fn single_lane_path(&self, lane: NetLane) -> LanePath {
        LanePath {
            lanes: vec![lane.id],
            points: vec![lane.start.to_array(), lane.end.to_array()],
            length_m: lane.length_m,
            cost: lane_cost(&lane),
            lane_changes: 0,
        }
    }

    fn build_path(&self, lanes: &[u32]) -> LanePath {
        let mut path = LanePath::default();
        let mut previous: Option<NetLane> = None;
        for id in lanes {
            let Some(lane) = self.lane(*id) else {
                continue;
            };
            if path.lanes.is_empty() {
                path.points.push(lane.start.to_array());
            }
            path.points.push(lane.end.to_array());
            path.length_m += lane.length_m;
            path.cost += lane_cost(&lane);
            if let Some(previous) = &previous {
                let angle = previous
                    .direction()
                    .dot(lane.direction())
                    .clamp(-1.0, 1.0)
                    .acos()
                    .to_degrees();
                path.cost += angle * TURN_COST_PER_DEGREE_M;
                if previous.to_node != lane.from_node {
                    path.cost += LANE_CHANGE_COST_M;
                    path.lane_changes += 1;
                }
            }
            path.lanes.push(lane.id);
            previous = Some(lane);
        }
        path
    }

    /// Deterministic next lane of an ambient vehicle: straightest unblocked
    /// continuation, ties broken by lane id.
    pub fn next_lane(&self, lane: u32, blocked: &BTreeSet<u32>) -> Option<u32> {
        let current = self.lane(lane)?;
        self.onward(&current, blocked).first().map(|(id, _)| *id)
    }
}

#[derive(Clone, Copy, Debug)]
enum Goal {
    Node(u32),
    Lane(u32),
}

fn cost_weight(speed_mps: f32) -> f32 {
    (12.0 / speed_mps.max(3.0)).clamp(MIN_COST_PER_M, 1.8)
}

/// Keeps only the intersection gates plus both endpoints of a coarse node path.
fn compress_gates(path: &[u32], is_gate: &[bool]) -> Vec<u32> {
    let mut gates: Vec<u32> = Vec::new();
    for (index, node) in path.iter().enumerate() {
        let keep = index == 0
            || index + 1 == path.len()
            || is_gate.get(*node as usize).copied().unwrap_or(true);
        if keep && gates.last() != Some(node) {
            gates.push(*node);
        }
    }
    gates
}

fn lane_cost(lane: &NetLane) -> f32 {
    lane.length_m * cost_weight(lane.speed_limit_mps)
}

fn sort_key(cost: f32) -> i64 {
    (cost * 64.0) as i64
}

fn closest_on_segment(point: Vec3, a: Vec3, b: Vec3) -> (f32, Vec3, f32) {
    let delta = b - a;
    let length_sq = delta.length_squared();
    if length_sq <= 1e-6 {
        return (0.0, a, point.distance(a));
    }
    let t = ((point - a).dot(delta) / length_sq).clamp(0.0, 1.0);
    let closest = a + delta * t;
    (t * length_sq.sqrt(), closest, point.distance(closest))
}

// ---------------------------------------------------------------------------
// Intelligent Driver Model
// ---------------------------------------------------------------------------

/// IDM constants. Defaults are the roadmap's comfortable-city values.
#[derive(Clone, Copy, Debug)]
pub struct IdmParams {
    /// Comfortable acceleration, m/s².
    pub a_max: f32,
    /// Comfortable braking, m/s².
    pub b_comf: f32,
    /// Minimum bumper gap at standstill, m.
    pub s0: f32,
    /// Time headway, s.
    pub time_headway: f32,
    /// Free-flow exponent.
    pub delta: u32,
    /// Hard braking clamp, m/s² (negative).
    pub max_brake: f32,
}

impl Default for IdmParams {
    fn default() -> Self {
        Self {
            a_max: 3.8,
            b_comf: 5.2,
            s0: 2.6,
            time_headway: 1.1,
            delta: 4,
            max_brake: -11.0,
        }
    }
}

/// Longitudinal acceleration from the Intelligent Driver Model.
///
/// `gap` is the bumper-to-bumper distance to the lead vehicle, `v_lead` its
/// speed. A gap at or below `s0` brakes hard; an empty road accelerates at
/// `a_max`.
pub fn idm_accel(v: f32, v_desired: f32, gap: f32, v_lead: f32) -> f32 {
    idm_accel_with(&IdmParams::default(), v, v_desired, gap, v_lead)
}

pub fn idm_accel_with(params: &IdmParams, v: f32, v_desired: f32, gap: f32, v_lead: f32) -> f32 {
    let v = v.max(0.0);
    let v_desired = v_desired.max(0.0);
    let delta_v = v - v_lead;
    let interaction = (2.0 * (params.a_max * params.b_comf).sqrt()).max(1e-3);
    let desired_gap =
        (params.s0 + (v * params.time_headway + (v * delta_v) / interaction).max(0.0)).max(0.0);
    let free_term = 1.0 - (v / v_desired.max(1.0)).powi(params.delta as i32);
    let interaction_term = (desired_gap / gap.max(0.25)).powi(2);
    let accel = params.a_max * (free_term - interaction_term);
    accel.clamp(params.max_brake, params.a_max)
}

/// Equilibrium bumper gap for `v` following a leader at `v_lead`.
pub fn idm_steady_gap(v: f32, v_lead: f32) -> f32 {
    idm_steady_gap_with(&IdmParams::default(), v, v_lead)
}

pub fn idm_steady_gap_with(params: &IdmParams, v: f32, v_lead: f32) -> f32 {
    let v = v.max(0.0);
    let delta_v = v - v_lead;
    let interaction = (2.0 * (params.a_max * params.b_comf).sqrt()).max(1e-3);
    params.s0 + (v * params.time_headway + (v * delta_v) / interaction).max(0.0)
}

// ---------------------------------------------------------------------------
// Ambient traffic pool
// ---------------------------------------------------------------------------

/// Quality tier → ambient vehicle budget.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum TrafficQuality {
    Performance,
    #[default]
    Standard,
    Ultra,
}

impl TrafficQuality {
    pub const fn pool_size(self) -> usize {
        match self {
            Self::Performance => 8,
            Self::Standard => 16,
            Self::Ultra => 24,
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Performance => "performance",
            Self::Standard => "standard",
            Self::Ultra => "ultra",
        }
    }
}

/// Ambient vehicle archetype (asset ids owned by the drivable-vehicle workstream).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AmbientArchetype {
    Taxi,
    MinibusRed,
    CyberCoupe,
    DeliveryVan,
}

impl AmbientArchetype {
    pub const ALL: [Self; 4] = [
        Self::Taxi,
        Self::MinibusRed,
        Self::CyberCoupe,
        Self::DeliveryVan,
    ];

    pub const fn asset(self) -> &'static str {
        match self {
            Self::Taxi => "hk_taxi",
            Self::MinibusRed => "minibus_red",
            Self::CyberCoupe => "cyber_coupe",
            Self::DeliveryVan => "delivery_van",
        }
    }

    /// Bumper-to-bumper length, used for spacing.
    pub const fn length_m(self) -> f32 {
        match self {
            Self::Taxi => 4.6,
            Self::MinibusRed => 6.7,
            Self::CyberCoupe => 4.4,
            Self::DeliveryVan => 5.4,
        }
    }

    /// Free-flow cruise speed in m/s.
    pub const fn cruise_mps(self) -> f32 {
        match self {
            Self::Taxi => 11.5,
            Self::MinibusRed => 12.8,
            Self::CyberCoupe => 14.5,
            Self::DeliveryVan => 9.6,
        }
    }
}

/// One live ambient vehicle.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AmbientVehicle {
    pub id: u64,
    pub lane: u32,
    /// Metres travelled into [`AmbientVehicle::lane`].
    pub distance_along_m: f32,
    pub speed_mps: f32,
    pub archetype: AmbientArchetype,
    pub spawned_at_secs: f32,
}

/// Per-frame input for the pool.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AmbientContext {
    pub player: Vec3,
    /// Camera / player forward, flattened to XZ.
    pub forward: Vec3,
    pub now_secs: f32,
    pub dt: f32,
}

impl AmbientContext {
    pub fn new(player: Vec3, forward: Vec3, now_secs: f32, dt: f32) -> Self {
        Self {
            player,
            forward: Vec3::new(forward.x, 0.0, forward.z).normalize_or_zero(),
            now_secs,
            dt: dt.max(0.0),
        }
    }
}

/// What one pool update did.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct AmbientUpdate {
    pub spawned: Vec<u64>,
    pub removed: Vec<u64>,
}

impl AmbientUpdate {
    pub fn recycled(&self) -> usize {
        self.removed.len()
    }
}

/// Deterministic integer RNG (xorshift64*), so traffic is reproducible in tests
/// and across machines without depending on the `rand` version.
#[derive(Clone, Debug)]
pub struct DeterministicRng {
    state: u64,
}

impl DeterministicRng {
    pub fn new(seed: u64) -> Self {
        Self {
            state: (seed ^ 0x9E37_79B9_7F4A_7C15) | 1,
        }
    }

    pub fn next_u32(&mut self) -> u32 {
        let mut state = self.state;
        state ^= state >> 12;
        state ^= state << 25;
        state ^= state >> 27;
        self.state = state;
        (state.wrapping_mul(0x2545_F491_4F6C_DD1D) >> 32) as u32
    }

    /// Uniform `[0, 1)`.
    pub fn next_unit(&mut self) -> f32 {
        (self.next_u32() >> 8) as f32 / 16_777_216.0
    }

    pub fn range(&mut self, low: f32, high: f32) -> f32 {
        if high <= low {
            return low;
        }
        low + self.next_unit() * (high - low)
    }

    pub fn index(&mut self, len: usize) -> usize {
        if len == 0 {
            return 0;
        }
        self.next_u32() as usize % len
    }
}

/// Recycled ambient traffic pool.
#[derive(Clone, Debug)]
pub struct AmbientTrafficPool {
    quality: TrafficQuality,
    capacity: usize,
    rng: DeterministicRng,
    vehicles: Vec<AmbientVehicle>,
    next_id: u64,
    spawn_min_m: f32,
    spawn_max_m: f32,
    despawn_m: f32,
    frustum_min_m: f32,
    frustum_cos: f32,
    spawned_total: u64,
    recycled_total: u64,
}

impl AmbientTrafficPool {
    pub fn new(quality: TrafficQuality, seed: u64) -> Self {
        Self {
            quality,
            capacity: quality.pool_size(),
            rng: DeterministicRng::new(seed),
            vehicles: Vec::new(),
            next_id: 1,
            spawn_min_m: AMBIENT_SPAWN_MIN_M,
            spawn_max_m: AMBIENT_SPAWN_MAX_M,
            despawn_m: AMBIENT_DESPAWN_M,
            frustum_min_m: AMBIENT_FRUSTUM_MIN_M,
            frustum_cos: AMBIENT_FRUSTUM_HALF_ANGLE_DEG.to_radians().cos(),
            spawned_total: 0,
            recycled_total: 0,
        }
    }

    pub fn quality(&self) -> TrafficQuality {
        self.quality
    }

    pub fn capacity(&self) -> usize {
        self.capacity
    }

    pub fn vehicles(&self) -> &[AmbientVehicle] {
        &self.vehicles
    }

    pub fn spawned_total(&self) -> u64 {
        self.spawned_total
    }

    pub fn recycled_total(&self) -> u64 {
        self.recycled_total
    }

    pub fn vehicle_position(&self, net: &LaneNetwork, vehicle: &AmbientVehicle) -> Option<Vec3> {
        net.point_at(vehicle.lane, vehicle.distance_along_m)
    }

    /// True when a spawn point at `pos` would pop in view of the player.
    pub fn spawn_point_is_culled(&self, pos: Vec3, player: Vec3, forward: Vec3) -> bool {
        let delta = pos - player;
        let distance = delta.length();
        if distance >= self.frustum_min_m {
            return true;
        }
        if distance < 1e-3 {
            return false;
        }
        delta.dot(forward) / distance < self.frustum_cos
    }

    /// Advances the pool one frame: drive, recycle out-of-range vehicles, then
    /// refill from lanes inside the annulus and outside the camera cone.
    pub fn update(
        &mut self,
        net: &LaneNetwork,
        ctx: AmbientContext,
        blocked: &[u32],
    ) -> AmbientUpdate {
        let blocked: BTreeSet<u32> = blocked.iter().copied().collect();
        let mut update = AmbientUpdate::default();
        let mut kept: Vec<AmbientVehicle> = Vec::with_capacity(self.vehicles.len());
        for mut vehicle in std::mem::take(&mut self.vehicles) {
            let Some(position) = self.vehicle_position(net, &vehicle) else {
                update.removed.push(vehicle.id);
                continue;
            };
            if position.distance(ctx.player) > self.despawn_m {
                update.removed.push(vehicle.id);
                continue;
            }
            let desired = self.desired_speed(net, &vehicle, ctx.now_secs);
            let (gap, lead_speed) = self.lead_gap(&kept, &vehicle);
            let accel = idm_accel(vehicle.speed_mps, desired, gap, lead_speed);
            vehicle.speed_mps = (vehicle.speed_mps + accel * ctx.dt).clamp(0.0, 30.0);
            let mut travel = vehicle.speed_mps * ctx.dt;
            let mut guard = 0;
            while travel > 0.0 && guard < 8 {
                guard += 1;
                let Some(lane) = net.lane(vehicle.lane) else {
                    break;
                };
                let remaining = lane.length_m - vehicle.distance_along_m;
                if travel < remaining {
                    vehicle.distance_along_m += travel;
                    break;
                }
                travel -= remaining.max(0.0);
                match net.next_lane(vehicle.lane, &blocked) {
                    Some(next) => {
                        vehicle.lane = next;
                        vehicle.distance_along_m = 0.0;
                    }
                    None => {
                        vehicle.distance_along_m = lane.length_m;
                        break;
                    }
                }
            }
            kept.push(vehicle);
        }
        self.vehicles = kept;
        self.recycled_total += update.removed.len() as u64;

        let mut attempts = 0;
        while self.vehicles.len() < self.capacity && attempts < self.capacity * 16 {
            attempts += 1;
            let Some(vehicle) = self.try_spawn(net, &ctx, &blocked) else {
                continue;
            };
            update.spawned.push(vehicle.id);
            self.vehicles.push(vehicle);
        }
        update
    }

    fn desired_speed(&self, net: &LaneNetwork, vehicle: &AmbientVehicle, now_secs: f32) -> f32 {
        let Some(lane) = net.lane(vehicle.lane) else {
            return 0.0;
        };
        let mut desired = vehicle.archetype.cruise_mps().min(lane.speed_limit_mps);
        if let Some(phase) = net.phase_for_lane(vehicle.lane, now_secs) {
            let remaining = (lane.length_m - vehicle.distance_along_m).max(0.0);
            // Virtual stop line 6 m before the junction.
            let stop_gap = 6.0;
            let ability = ((remaining - stop_gap) / IDM_LOOKAHEAD_M).clamp(0.0, 1.0);
            desired = match phase {
                SignalPhase::Red => desired * ability,
                SignalPhase::Amber => desired * ability * 0.6,
                SignalPhase::Green | SignalPhase::Uncontrolled => desired,
            };
        }
        desired.max(0.0)
    }

    fn lead_gap(&self, kept: &[AmbientVehicle], vehicle: &AmbientVehicle) -> (f32, f32) {
        let mut best: Option<(f32, f32)> = None;
        for other in kept {
            if other.lane != vehicle.lane || other.id == vehicle.id {
                continue;
            }
            let ahead = other.distance_along_m - vehicle.distance_along_m;
            if !(0.0..=IDM_LOOKAHEAD_M).contains(&ahead) {
                continue;
            }
            let gap = ahead - other.archetype.length_m() * 0.5 - vehicle.archetype.length_m() * 0.5;
            let gap = gap.max(0.25);
            if best.is_none_or(|(current, _)| gap < current) {
                best = Some((gap, other.speed_mps));
            }
        }
        // A red light acts as a stationary leader at the lane end; the desired
        // speed already drops to zero there, so no virtual gap is needed.
        best.unwrap_or((f32::INFINITY, 0.0))
    }

    fn try_spawn(
        &mut self,
        net: &LaneNetwork,
        ctx: &AmbientContext,
        blocked: &BTreeSet<u32>,
    ) -> Option<AmbientVehicle> {
        let mut candidates: Vec<u32> = Vec::new();
        for lane in net.lanes() {
            if blocked.contains(&lane.id) || lane.is_tram_track {
                continue;
            }
            let Some(center) = net.lane_center(lane.id) else {
                continue;
            };
            let distance = center.distance(ctx.player);
            if (self.spawn_min_m..=self.spawn_max_m).contains(&distance) {
                candidates.push(lane.id);
            }
        }
        if candidates.is_empty() {
            return None;
        }
        for _ in 0..6 {
            let lane_id = candidates[self.rng.index(candidates.len())];
            let lane = net.lane(lane_id)?;
            let distance = self.rng.range(0.15, 0.85) * lane.length_m;
            let position = lane.point_at(distance);
            let to_player = position.distance(ctx.player);
            if !(self.spawn_min_m..=self.spawn_max_m).contains(&to_player) {
                continue;
            }
            if !self.spawn_point_is_culled(position, ctx.player, ctx.forward) {
                continue;
            }
            if self.vehicles.iter().any(|other| {
                other.lane == lane_id
                    && (other.distance_along_m - distance).abs() < AMBIENT_MIN_SPACING_M
            }) {
                continue;
            }
            let archetype = AmbientArchetype::ALL[self.rng.index(AmbientArchetype::ALL.len())];
            let id = self.next_id;
            self.next_id += 1;
            self.spawned_total += 1;
            return Some(AmbientVehicle {
                id,
                lane: lane_id,
                distance_along_m: distance,
                speed_mps: archetype.cruise_mps().min(lane.speed_limit_mps),
                archetype,
                spawned_at_secs: ctx.now_secs,
            });
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::metamap::schema::{
        ChunkCoord, CityMetaMap, DistrictId, MetaChunk, MetaLaneSegment, MetaRoadNode,
    };

    fn node(id: u32, name: &str, pos: [f32; 3]) -> MetaRoadNode {
        MetaRoadNode {
            id,
            name: String::from(name),
            pos,
            junction_id: None,
            width_m: 3.5,
            lane_kind: LaneKindTag::Road,
            stop: None,
        }
    }

    fn lane(
        id: u32,
        from: u32,
        to: u32,
        class: RoadClass,
        left: Option<u32>,
        right: Option<u32>,
    ) -> MetaLaneSegment {
        MetaLaneSegment {
            id,
            street_name: String::from("Test Avenue"),
            district: DistrictId::Central,
            class,
            from_node: from,
            to_node: to,
            left_adjacent_lane: left,
            right_adjacent_lane: right,
            width_m: 3.5,
            speed_limit_mps: class.default_speed_mps(),
            is_tram_track: false,
            control_points: Vec::new(),
            lane_kind: LaneKindTag::Road,
            two_way: false,
            stop_label: None,
        }
    }

    fn map(nodes: Vec<MetaRoadNode>, lanes: Vec<MetaLaneSegment>) -> CityMetaMap {
        CityMetaMap {
            schema_version: crate::metamap::schema::CITY_SCHEMA_VERSION,
            chunk_size_m: crate::metamap::schema::CHUNK_SIZE_M,
            chunks: vec![MetaChunk {
                coord: ChunkCoord::new(0, 0),
                district: DistrictId::Central,
                lane_count: lanes.len() as u32,
                building_lots: 0,
            }],
            nodes,
            lanes,
            intersections: Vec::new(),
            parked_vehicles: Vec::new(),
        }
    }

    /// Two-lane avenue with an overtaking pair: lane 1 is the straight
    /// continuation and lane 3 the parallel overtaking lane.
    fn overtaking_network() -> LaneNetwork {
        let nodes = vec![
            node(0, "a", [0.0, 0.0, 0.0]),
            node(1, "b", [40.0, 0.0, 0.0]),
            node(2, "c", [80.0, 0.0, 0.0]),
            node(3, "a2", [0.0, 0.0, 3.5]),
            node(4, "b2", [40.0, 0.0, 3.5]),
            node(5, "c2", [80.0, 0.0, 3.5]),
        ];
        let lanes = vec![
            lane(0, 0, 1, RoadClass::UrbanMain, None, Some(2)),
            lane(1, 1, 2, RoadClass::UrbanMain, None, Some(3)),
            lane(2, 3, 4, RoadClass::UrbanMain, Some(0), None),
            lane(3, 4, 5, RoadClass::UrbanMain, Some(1), None),
        ];
        let map = map(nodes, lanes);
        map.validate().expect("synthetic map is valid");
        LaneNetwork::from_metamap(&map)
    }

    /// Three parallel chains of 20 m lanes, long enough to fill the ambient
    /// annulus around the middle of the avenue.
    fn long_avenue() -> LaneNetwork {
        let chains = 3;
        let segments = 49;
        let step = 20.0f32;
        let mut nodes = Vec::new();
        let mut lanes = Vec::new();
        for chain in 0..chains {
            for index in 0..=segments {
                let id = (chain * (segments + 1) + index) as u32;
                nodes.push(node(
                    id,
                    &format!("n{chain}_{index}"),
                    [index as f32 * step, 0.0, chain as f32 * 3.5],
                ));
            }
        }
        for chain in 0..chains {
            for index in 0..segments {
                let from = (chain * (segments + 1) + index) as u32;
                let to = from + 1;
                let id = lanes.len() as u32;
                // Adjacent same-segment lanes overtake each other.
                let left = if chain > 0 {
                    Some(id - segments as u32)
                } else {
                    None
                };
                let right = if chain + 1 < chains {
                    Some(id + segments as u32)
                } else {
                    None
                };
                lanes.push(lane(id, from, to, RoadClass::UrbanMain, left, right));
            }
        }
        let map = map(nodes, lanes);
        map.validate().expect("avenue is valid");
        LaneNetwork::from_metamap(&map)
    }

    #[test]
    fn coarse_tier_collapses_pass_through_nodes() {
        let network = overtaking_network();
        // Degree-two nodes are not gates; the ends and the split are.
        assert!(network.gate_count() >= 2);
        let gates = network.coarse_gates(0, 2, &BTreeSet::new()).expect("gates");
        assert_eq!(gates.first(), Some(&0));
        assert_eq!(gates.last(), Some(&2));
        assert!(gates.len() <= 3, "gates {gates:?}");
    }

    #[test]
    fn astar_routes_around_a_parked_car() {
        let network = overtaking_network();
        let clear = network.plan(0, 3, &[]).expect("clear route");
        assert_eq!(clear.lanes().first(), Some(&0));
        assert_eq!(clear.lanes().last(), Some(&3));
        assert!(
            clear.lanes().contains(&1),
            "the clear route uses the straight lane: {:?}",
            clear.lanes()
        );
        assert!(clear.path.lane_changes >= 1, "goal lane needs one change");

        let blocked = network.plan(0, 3, &[1]).expect("blocked route");
        assert_eq!(blocked.lanes().first(), Some(&0));
        assert_eq!(blocked.lanes().last(), Some(&3));
        assert!(
            !blocked.lanes().contains(&1),
            "parked car lane must be avoided: {:?}",
            blocked.lanes()
        );
        assert_eq!(
            blocked.path.lane_changes, 1,
            "route uses the overtaking lane"
        );
        assert!(blocked.path.points.len() >= 3);
        assert!(blocked.path.length_m > 100.0);
        assert!(blocked.path.cost >= clear.path.cost);
    }

    #[test]
    fn lane_change_links_are_inferred_from_geometry_when_unwritten() {
        let nodes = vec![
            node(0, "a", [0.0, 0.0, 0.0]),
            node(1, "b", [40.0, 0.0, 0.0]),
            node(2, "a2", [0.0, 0.0, 3.2]),
            node(3, "b2", [40.0, 0.0, 3.2]),
        ];
        let lanes = vec![
            lane(0, 0, 1, RoadClass::UrbanMain, None, None),
            lane(1, 2, 3, RoadClass::UrbanMain, None, None),
        ];
        let map = map(nodes, lanes);
        map.validate().expect("valid");
        let network = LaneNetwork::from_metamap(&map);
        assert_eq!(network.inferred_links(), 1);
        let first = network.lane(0).unwrap();
        assert!(first.right == Some(1) || first.left == Some(1));
        assert!(network.lane(1).unwrap().is_symmetric(first));
    }

    #[test]
    fn hierarchical_route_crosses_the_central_fixture() {
        let map = crate::metamap::schema::central_v022_fixture();
        let network = LaneNetwork::from_metamap(map);
        let start = map.stop_lane("cash_route_tram_depot_gate").unwrap();
        let goal = map.stop_lane("cash_route_final_drop").unwrap();
        let route = network.plan(start, goal, &[]).expect("route");
        assert_eq!(route.lanes().first(), Some(&start));
        assert_eq!(route.lanes().last(), Some(&goal));
        assert!(route.length_m() > 40.0);
        assert!(!route.gates.is_empty());
        // Blocking the direct stops must not crash routing; it either detours
        // or reports no route, but it never panics.
        let blocked = vec![goal];
        let detour = network.plan(start, goal, &blocked);
        if let Some(detour) = detour {
            assert_eq!(detour.lanes().last(), Some(&goal));
        }
    }

    #[test]
    fn idm_matches_the_roadmap_curve() {
        let params = IdmParams::default();
        assert!((params.a_max - 3.8).abs() < 1e-6);
        assert!((params.b_comf - 5.2).abs() < 1e-6);
        assert!((params.s0 - 2.6).abs() < 1e-6);
        assert!((params.time_headway - 1.1).abs() < 1e-6);
        // Free road: accelerate, capped at a_max.
        let free = idm_accel(0.0, 12.0, 200.0, 0.0);
        assert!(free > 3.0, "free acceleration {free:.2}");
        assert!(free <= params.a_max + 1e-4);
        // Stopped at the minimum gap: neutral.
        assert!(idm_accel(0.0, 12.0, 2.6, 0.0).abs() < 1e-3);
        // Closing fast on a stopped car: brake hard but never below the clamp.
        let brake = idm_accel(14.0, 14.0, 6.0, 0.0);
        assert!(brake < -3.0, "braking {brake:.2}");
        assert!(brake >= params.max_brake);
        // Equilibrium: IDM settles where `1 - (v/v0)^4 == (s*/s)^2`, i.e. a
        // little wider than the free-flow `s*` whenever the car cruises below
        // its desired speed.
        let desired = 14.0f32;
        for speed in [4.0f32, 8.0, 11.0] {
            let s_star = idm_steady_gap(speed, speed);
            let equilibrium = s_star / (1.0 - (speed / desired).powi(4)).sqrt();
            assert!(
                idm_accel(speed, desired, equilibrium, speed).abs() < 0.05,
                "not settled at speed {speed} ({:.3})",
                idm_accel(speed, desired, equilibrium, speed)
            );
            assert!(equilibrium >= s_star);
            assert!(
                idm_accel(speed, desired, s_star * 0.5, speed) < -3.0,
                "half the steady gap must brake hard"
            );
        }
        // Faster traffic keeps a longer gap.
        assert!(idm_steady_gap(14.0, 14.0) > idm_steady_gap(4.0, 4.0) + 5.0);
    }

    #[test]
    fn pool_budget_matches_the_quality_tier() {
        assert_eq!(TrafficQuality::Performance.pool_size(), 8);
        assert_eq!(TrafficQuality::Standard.pool_size(), 16);
        assert_eq!(TrafficQuality::Ultra.pool_size(), 24);
        for quality in [
            TrafficQuality::Performance,
            TrafficQuality::Standard,
            TrafficQuality::Ultra,
        ] {
            let pool = AmbientTrafficPool::new(quality, 3);
            assert_eq!(pool.capacity(), quality.pool_size());
            assert_eq!(pool.vehicles().len(), 0);
        }
    }

    #[test]
    fn ambient_traffic_spawns_inside_the_annulus_and_outside_the_frustum() {
        let network = long_avenue();
        let mut pool = AmbientTrafficPool::new(TrafficQuality::Standard, 11);
        let mut player = Vec3::new(200.0, 0.0, 3.5);
        let forward = Vec3::new(1.0, 0.0, 0.0);
        let mut spawned = 0;
        for step in 0..200 {
            if step == 60 {
                player = Vec3::new(500.0, 0.0, 3.5);
            }
            if step == 120 {
                player = Vec3::new(800.0, 0.0, 3.5);
            }
            let ctx = AmbientContext::new(player, forward, step as f32 * 0.05, 0.05);
            let update = pool.update(&network, ctx, &[]);
            spawned += update.spawned.len();
            for id in &update.spawned {
                let vehicle = pool
                    .vehicles()
                    .iter()
                    .find(|vehicle| vehicle.id == *id)
                    .expect("spawned vehicle is live");
                let position = pool.vehicle_position(&network, vehicle).expect("position");
                let distance = position.distance(player);
                assert!(
                    (AMBIENT_SPAWN_MIN_M..=AMBIENT_SPAWN_MAX_M).contains(&distance),
                    "spawned {distance:.1} m from the player"
                );
                assert!(
                    pool.spawn_point_is_culled(position, player, forward),
                    "spawn popped in inside the 85 m frustum"
                );
            }
        }
        assert!(spawned > 20, "only {spawned} spawns");
        assert!(
            pool.recycled_total() > 0,
            "recycled {}",
            pool.recycled_total()
        );
        assert!(
            pool.vehicles().len() >= pool.capacity() / 2,
            "pool only refilled to {} of {}",
            pool.vehicles().len(),
            pool.capacity()
        );
    }

    #[test]
    fn ambient_traffic_is_deterministic_and_recycles() {
        let network = long_avenue();
        let forward = Vec3::new(1.0, 0.0, 0.0);
        let run = |seed: u64| {
            let mut pool = AmbientTrafficPool::new(TrafficQuality::Performance, seed);
            let mut log = Vec::new();
            for step in 0..120 {
                let player = Vec3::new(300.0 + step as f32 * 2.0, 0.0, 3.5);
                let ctx = AmbientContext::new(player, forward, step as f32 * 0.05, 0.05);
                pool.update(&network, ctx, &[]);
                log.push(
                    pool.vehicles()
                        .iter()
                        .map(|vehicle| (vehicle.id, vehicle.lane, vehicle.speed_mps.to_bits()))
                        .collect::<Vec<_>>(),
                );
            }
            (pool, log)
        };
        let (pool_a, log_a) = run(99);
        let (pool_b, log_b) = run(99);
        assert_eq!(log_a, log_b, "same seed must replay identically");
        assert_eq!(pool_a.vehicles(), pool_b.vehicles());
        assert_eq!(pool_a.spawned_total(), pool_b.spawned_total());
        assert_eq!(pool_a.recycled_total(), pool_b.recycled_total());
        let (pool_c, _) = run(100);
        assert_ne!(
            pool_a.vehicles(),
            pool_c.vehicles(),
            "a different seed must produce different traffic"
        );
        // Every vehicle sits on a live lane and keeps a legal speed.
        for vehicle in pool_a.vehicles() {
            assert!(vehicle.speed_mps >= 0.0 && vehicle.speed_mps <= 30.0);
            assert!(network.lane(vehicle.lane).is_some());
        }
    }

    #[test]
    fn ambient_pool_never_stacks_vehicles_on_one_lane() {
        let network = long_avenue();
        let mut pool = AmbientTrafficPool::new(TrafficQuality::Ultra, 5);
        let ctx = AmbientContext::new(Vec3::new(500.0, 0.0, 3.5), Vec3::X, 0.0, 0.05);
        pool.update(&network, ctx, &[]);
        for step in 0..400 {
            let ctx = AmbientContext::new(
                Vec3::new(500.0, 0.0, 3.5),
                Vec3::X,
                step as f32 * 0.05,
                0.05,
            );
            pool.update(&network, ctx, &[]);
        }
        let mut by_lane: std::collections::BTreeMap<u32, Vec<f32>> = Default::default();
        for vehicle in pool.vehicles() {
            by_lane
                .entry(vehicle.lane)
                .or_default()
                .push(vehicle.distance_along_m);
        }
        let mut shared_lanes = 0;
        for (lane, mut distances) in by_lane {
            if distances.len() > 1 {
                shared_lanes += 1;
            }
            distances.sort_by(f32::total_cmp);
            for pair in distances.windows(2) {
                let gap = pair[1] - pair[0];
                assert!(gap >= 6.0, "lane {lane} vehicles only {gap:.1} m apart");
            }
        }
        assert!(shared_lanes > 0, "no lane carried two vehicles");
    }

    impl NetLane {
        fn is_symmetric(&self, other: NetLane) -> bool {
            other.left == Some(self.id) || other.right == Some(self.id)
        }
    }
}
