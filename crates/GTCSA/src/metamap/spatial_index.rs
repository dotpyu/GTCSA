//! `O(1)` 16 m spatial hash grid over the drivable lanes.
//!
//! Every lane is rasterised into the uniform `16 m × 16 m` cells its swept
//! centreline touches, so [`LaneSpatialIndex::nearest_lane`] only scores the
//! handful of lanes near the query instead of the whole city. That is what makes
//! AI recovery, GPS-style snapping and "spawn ambient traffic 80–220 m ahead"
//! affordable on a 1.3 km × 0.8 km map.
//!
//! [`LaneSpatialIndex::update_dynamic_blockages`] turns the moving/parked
//! vehicles into short-lived lane blockages: park a car sideways across Des
//! Voeux Road and the lanes underneath it are marked congested, so A* routes
//! around it (or overtakes through the adjacent-lane links) until the blockage
//! expires.

use std::collections::{BTreeSet, HashMap};

use glam::Vec3;

use crate::metamap::schema::{CityMetaMap, SPATIAL_CELL_SIZE_M};
use crate::metamap::traffic_ai::LaneRun;

/// Uniform grid cell edge in metres (workstream B invariant).
pub const GRID_CELL_M: f32 = SPATIAL_CELL_SIZE_M;

/// Sampled geometry of one drivable lane.
///
/// `start`/`end` stay as the lane endpoints for diagnostics, but every length,
/// pose and projection query goes through [`LaneGeometry::run`], so a curved
/// lane follows its authored `control_points` instead of the endpoint chord.
#[derive(Clone, Debug, PartialEq)]
pub struct LaneGeometry {
    pub id: u32,
    pub start: Vec3,
    pub end: Vec3,
    pub width_m: f32,
    pub speed_limit_mps: f32,
    run: LaneRun,
}

impl LaneGeometry {
    pub fn length(&self) -> f32 {
        self.run.length()
    }

    pub fn direction(&self) -> Vec3 {
        self.run.sample_at(0.0).tangent
    }

    /// Point `t` metres along the lane (clamped to the lane).
    pub fn point_at(&self, t: f32) -> Vec3 {
        self.run.sample_at(t).pos
    }

    pub fn tangent_at(&self, t: f32) -> Vec3 {
        self.run.sample_at(t).tangent
    }

    /// Sampled centreline (polyline and cumulative station table).
    pub fn run(&self) -> &LaneRun {
        &self.run
    }

    pub fn aabb(&self) -> (Vec3, Vec3) {
        let (min, max) = self.run.bounds();
        let half = self.width_m * 0.5;
        let pad = Vec3::new(half, 0.0, half);
        (min - pad, max + pad)
    }

    /// Closest point on the centreline: `(t along the lane, point, distance)`.
    /// The distance is 3D, so a lower lane is not shadowed by a deck above it.
    pub fn closest(&self, pos: Vec3) -> (f32, Vec3, f32) {
        self.run.closest(pos)
    }
}

/// Result of a lane snap.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LaneHit {
    pub lane: u32,
    /// Distance travelled along the lane to [`LaneHit::point`].
    pub t: f32,
    pub point: Vec3,
    /// Unit travel direction of the lane at the hit.
    pub tangent: Vec3,
    pub distance: f32,
}

/// Why a lane is currently treated as obstructed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BlockageKind {
    Parked,
    Stopped,
    Wreck,
}

impl BlockageKind {
    pub const fn label(self) -> &'static str {
        match self {
            Self::Parked => "parked",
            Self::Stopped => "stopped",
            Self::Wreck => "wreck",
        }
    }
}

/// A live lane blockage.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LaneBlockage {
    pub lane: u32,
    pub pos: Vec3,
    pub radius_m: f32,
    pub expires_at: f32,
    pub kind: BlockageKind,
}

/// A vehicle/prop that should block whatever lanes it covers.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LaneObstacle {
    pub pos: Vec3,
    pub radius_m: f32,
    pub ttl_secs: f32,
    pub kind: BlockageKind,
}

impl LaneObstacle {
    /// A parked car is 1.8 m × 4.4 m; sideways across a lane that is a ~2.6 m
    /// radius footprint, refreshed every physics step while it keeps still.
    pub fn parked(pos: Vec3) -> Self {
        Self {
            pos,
            radius_m: 2.6,
            ttl_secs: 0.75,
            kind: BlockageKind::Parked,
        }
    }

    pub fn stopped(pos: Vec3) -> Self {
        Self {
            pos,
            radius_m: 2.2,
            ttl_secs: 0.5,
            kind: BlockageKind::Stopped,
        }
    }

    pub fn wreck(pos: Vec3) -> Self {
        Self {
            pos,
            radius_m: 3.0,
            ttl_secs: 30.0,
            kind: BlockageKind::Wreck,
        }
    }
}

/// 16 m hash grid over the lane network plus the live blockage table.
#[derive(Clone, Debug, Default)]
pub struct LaneSpatialIndex {
    cell_size: f32,
    cells: HashMap<(i32, i32), Vec<u32>>,
    lanes: Vec<LaneGeometry>,
    blockages: Vec<LaneBlockage>,
    version: u64,
}

impl LaneSpatialIndex {
    /// Builds the index from a metamap document.
    pub fn build(map: &CityMetaMap) -> Self {
        let mut index = Self {
            cell_size: GRID_CELL_M,
            ..Self::default()
        };
        for lane in &map.lanes {
            let Some((start, end)) = map.lane_ends(lane.id) else {
                continue;
            };
            let run = LaneRun::from_metamap_lane(map, lane);
            let geometry = LaneGeometry {
                id: lane.id,
                start,
                end,
                width_m: lane.width_m,
                speed_limit_mps: lane.speed_limit_mps,
                run,
            };
            // Rasterise every sampled piece, not just the endpoint AABB, so the
            // bend's outer cells are indexed too.
            for segment in geometry.run.segments() {
                let half = lane.width_m * 0.5;
                let pad = Vec3::new(half, 0.0, half);
                let (min, max) = (
                    segment.start.min(segment.end) - pad,
                    segment.start.max(segment.end) + pad,
                );
                let (cx0, cz0) = Self::cell_of(min);
                let (cx1, cz1) = Self::cell_of(max);
                for cx in cx0..=cx1 {
                    for cz in cz0..=cz1 {
                        let cell = index.cells.entry((cx, cz)).or_default();
                        if cell.last() != Some(&lane.id) {
                            cell.push(lane.id);
                        }
                    }
                }
            }
            index.lanes.push(geometry);
        }
        index.lanes.sort_by_key(|lane| lane.id);
        index
    }

    /// Cell address of a world position (floor based).
    pub fn cell_of(pos: Vec3) -> (i32, i32) {
        (
            (pos.x / GRID_CELL_M).floor() as i32,
            (pos.z / GRID_CELL_M).floor() as i32,
        )
    }

    pub fn cell_size(&self) -> f32 {
        self.cell_size
    }

    pub fn lane_count(&self) -> usize {
        self.lanes.len()
    }

    /// Number of distinct cells holding at least one lane.
    pub fn occupied_cells(&self) -> usize {
        self.cells.len()
    }

    /// Lanes in one cell; empty when the cell holds none.
    pub fn cell_lanes(&self, cx: i32, cz: i32) -> &[u32] {
        self.cells.get(&(cx, cz)).map(Vec::as_slice).unwrap_or(&[])
    }

    pub fn lane(&self, id: u32) -> Option<&LaneGeometry> {
        self.lanes.iter().find(|lane| lane.id == id)
    }

    pub fn lanes(&self) -> &[LaneGeometry] {
        &self.lanes
    }

    /// Deterministically ordered lane ids within `radius` of `pos`.
    pub fn lanes_near(&self, pos: Vec3, radius: f32) -> Vec<u32> {
        let (cx0, cz0) = Self::cell_of(pos - Vec3::splat(radius));
        let (cx1, cz1) = Self::cell_of(pos + Vec3::splat(radius));
        let mut candidates: BTreeSet<u32> = BTreeSet::new();
        for cx in cx0..=cx1 {
            for cz in cz0..=cz1 {
                candidates.extend(self.cell_lanes(cx, cz).iter().copied());
            }
        }
        candidates
            .into_iter()
            .filter(|lane| {
                self.lane(*lane)
                    .is_some_and(|geometry| geometry.closest(pos).2 <= radius)
            })
            .collect()
    }

    /// Nearest lane centreline within `max_radius`.
    ///
    /// Returns the lane id, the distance travelled along it, the closest point
    /// and the lane tangent. Ties break on lane id so results are deterministic.
    pub fn nearest_lane(&self, pos: Vec3, max_radius: f32) -> Option<LaneHit> {
        self.nearest_matching(pos, max_radius, |_| true)
    }

    /// Nearest lane that is not blocked as of `now_secs`.
    pub fn nearest_clear_lane(&self, pos: Vec3, max_radius: f32, now_secs: f32) -> Option<LaneHit> {
        self.nearest_matching(pos, max_radius, |lane| !self.is_blocked(lane, now_secs))
    }

    fn nearest_matching(
        &self,
        pos: Vec3,
        max_radius: f32,
        accept: impl Fn(u32) -> bool,
    ) -> Option<LaneHit> {
        if max_radius <= 0.0 {
            return None;
        }
        let (cx0, cz0) = Self::cell_of(pos - Vec3::splat(max_radius));
        let (cx1, cz1) = Self::cell_of(pos + Vec3::splat(max_radius));
        let mut candidates: BTreeSet<u32> = BTreeSet::new();
        for cx in cx0..=cx1 {
            for cz in cz0..=cz1 {
                candidates.extend(self.cell_lanes(cx, cz).iter().copied());
            }
        }
        let mut best: Option<LaneHit> = None;
        for id in candidates {
            if !accept(id) {
                continue;
            }
            let Some(geometry) = self.lane(id) else {
                continue;
            };
            let (t, point, distance) = geometry.closest(pos);
            if distance > max_radius {
                continue;
            }
            let better = match &best {
                None => true,
                Some(current) => {
                    distance < current.distance - 1e-4
                        || ((distance - current.distance).abs() <= 1e-4 && id < current.lane)
                }
            };
            if better {
                best = Some(LaneHit {
                    lane: id,
                    t,
                    point,
                    tangent: geometry.tangent_at(t),
                    distance,
                });
            }
        }
        best
    }

    /// Records every lane covered by `obstacles`, replacing older blockages on
    /// the same lane. Returns the number of lanes blocked after the update.
    pub fn update_dynamic_blockages(&mut self, obstacles: &[LaneObstacle], now_secs: f32) -> usize {
        self.blockages
            .retain(|blockage| blockage.expires_at > now_secs);
        let mut touched: BTreeSet<u32> = BTreeSet::new();
        for obstacle in obstacles {
            if obstacle.radius_m <= 0.0 || obstacle.ttl_secs <= 0.0 {
                continue;
            }
            let reach = obstacle.radius_m.max(0.5);
            for id in self.lanes_near(obstacle.pos, reach + 4.0) {
                let Some(geometry) = self.lane(id) else {
                    continue;
                };
                let (_, _, distance) = geometry.closest(obstacle.pos);
                let interaction = reach + geometry.width_m * 0.5;
                if distance > interaction {
                    continue;
                }
                if touched.insert(id) {
                    self.blockages.retain(|blockage| blockage.lane != id);
                }
                self.blockages.push(LaneBlockage {
                    lane: id,
                    pos: obstacle.pos,
                    radius_m: obstacle.radius_m,
                    expires_at: now_secs + obstacle.ttl_secs,
                    kind: obstacle.kind,
                });
            }
        }
        self.blockages.sort_by(|a, b| {
            a.lane
                .cmp(&b.lane)
                .then_with(|| a.expires_at.total_cmp(&b.expires_at))
        });
        self.version += 1;
        self.blockages
            .iter()
            .map(|blockage| blockage.lane)
            .collect::<BTreeSet<_>>()
            .len()
    }

    /// Drops every blockage (round reset / map reload).
    pub fn clear_dynamic_blockages(&mut self) {
        if !self.blockages.is_empty() {
            self.blockages.clear();
            self.version += 1;
        }
    }

    pub fn blockages(&self) -> &[LaneBlockage] {
        &self.blockages
    }

    pub fn blockage_count(&self) -> usize {
        self.blockages.len()
    }

    /// Bumped on every blockage change; consumers can cache A* results against it.
    pub fn version(&self) -> u64 {
        self.version
    }

    pub fn is_blocked(&self, lane: u32, now_secs: f32) -> bool {
        self.blockages
            .iter()
            .any(|blockage| blockage.lane == lane && blockage.expires_at > now_secs)
    }

    /// Sorted unique lane ids blocked as of `now_secs`.
    pub fn blocked_lanes(&self, now_secs: f32) -> Vec<u32> {
        self.blockages
            .iter()
            .filter(|blockage| blockage.expires_at > now_secs)
            .map(|blockage| blockage.lane)
            .collect::<BTreeSet<_>>()
            .into_iter()
            .collect()
    }

    /// Nearest blockage on `lane` ahead of `t` within `lookahead` metres.
    pub fn blockage_ahead(
        &self,
        lane: u32,
        t: f32,
        lookahead: f32,
        now_secs: f32,
    ) -> Option<(f32, LaneBlockage)> {
        let geometry = self.lane(lane)?;
        let mut best: Option<(f32, LaneBlockage)> = None;
        for blockage in &self.blockages {
            if blockage.lane != lane || blockage.expires_at <= now_secs {
                continue;
            }
            let ahead = geometry.closest(blockage.pos).0 - t;
            if !(0.0..=lookahead).contains(&ahead) {
                continue;
            }
            if best.as_ref().is_none_or(|(distance, _)| ahead < *distance) {
                best = Some((ahead, *blockage));
            }
        }
        best
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::metamap::schema::{
        ChunkCoord, CityMetaMap, DistrictId, LaneKindTag, MetaChunk, MetaLaneSegment, MetaRoadNode,
        RoadClass, central_v022_fixture,
    };

    fn index() -> LaneSpatialIndex {
        LaneSpatialIndex::build(central_v022_fixture())
    }

    #[test]
    fn grid_cells_are_sixteen_metres() {
        assert_eq!(GRID_CELL_M, 16.0);
        assert_eq!(LaneSpatialIndex::cell_of(Vec3::new(0.0, 0.0, 0.0)), (0, 0));
        assert_eq!(
            LaneSpatialIndex::cell_of(Vec3::new(15.9, 0.0, -0.1)),
            (0, -1)
        );
        assert_eq!(
            LaneSpatialIndex::cell_of(Vec3::new(-0.1, 0.0, 16.0)),
            (-1, 1)
        );
    }

    #[test]
    fn nearest_lane_snaps_to_the_authored_centreline() {
        let map = central_v022_fixture();
        let index = index();
        assert_eq!(index.lane_count(), map.lanes.len());
        // `dv_e_platform` is a stop on the eastbound Des Voeux lane at x = -62.
        let hit = index
            .nearest_lane(Vec3::new(-62.4, 0.5, -16.3), 6.0)
            .expect("lane hit");
        assert!(hit.distance < 1.6, "distance {:.2}", hit.distance);
        assert!((hit.point.z + 14.95).abs() < 0.2, "hit {:?}", hit.point);
        assert!(
            (hit.tangent.x.abs() - 1.0).abs() < 0.05,
            "tangent {:.2}",
            hit.tangent.x
        );
        let lane = index.lane(hit.lane).expect("geometry");
        assert!(lane.start.distance(hit.point) <= lane.length() + 0.01);
    }

    #[test]
    fn nearest_lane_is_bounded_and_grid_indexed() {
        let index = index();
        assert!(
            index
                .nearest_lane(Vec3::new(0.0, 0.5, 400.0), 20.0)
                .is_none()
        );
        assert!(
            index
                .nearest_lane(Vec3::new(-62.0, 0.5, -14.95), 0.0)
                .is_none()
        );
        // 82 lanes live in a handful of 16 m cells, so a query only sees a few.
        assert!(
            index.occupied_cells() < 200,
            "cells {}",
            index.occupied_cells()
        );
        let cells = index.cell_lanes(0, 0).len();
        assert!(cells < index.lane_count(), "cell should be a subset");
        let near = index.lanes_near(Vec3::new(-62.0, 0.5, -14.95), 3.0);
        assert!(
            (2..=6).contains(&near.len()),
            "expected a handful of lanes, got {near:?}"
        );
    }

    #[test]
    fn sideways_parked_car_blocks_every_lane_it_covers() {
        let mut index = index();
        assert!(index.blocked_lanes(0.0).is_empty());
        // A car parked in the Des Voeux eastbound lane reaches the tram track
        // and stops the lane, while the opposite carriageway stays open.
        let narrow = LaneObstacle {
            pos: Vec3::new(-62.0, 0.1, -14.95),
            radius_m: 1.4,
            ttl_secs: 2.0,
            kind: BlockageKind::Parked,
        };
        let blocked = index.update_dynamic_blockages(&[narrow], 0.0);
        assert!(blocked >= 1, "blocked {blocked} lanes");
        assert_eq!(index.version(), 1);
        let lanes = index.blocked_lanes(0.0);
        assert!(
            lanes.iter().all(|lane| index.is_blocked(*lane, 0.0)),
            "lane table disagrees with query"
        );
        let raw = index
            .nearest_lane(Vec3::new(-62.0, 0.5, -14.95), 6.0)
            .expect("lane");
        assert!(lanes.contains(&raw.lane));
        // The clear-lane snap must skip the blocked lane and take the opposite
        // carriageway instead.
        let clear = index
            .nearest_clear_lane(Vec3::new(-62.0, 0.5, -14.95), 10.0, 0.0)
            .expect("some lane");
        assert!(!lanes.contains(&clear.lane), "clear lane {clear:?}");
        // After the TTL the road is clear again.
        assert!(!index.blocked_lanes(1.0).is_empty());
        assert!(index.blocked_lanes(2.5).is_empty());
        assert_eq!(index.update_dynamic_blockages(&[], 2.5), 0);
        assert!(index.blockages().is_empty());
    }

    #[test]
    fn blockages_are_lane_scoped_and_refreshable() {
        let mut index = index();
        let target = index
            .nearest_lane(Vec3::new(-62.0, 0.5, -14.95), 3.0)
            .expect("lane");
        let count = index.update_dynamic_blockages(
            &[LaneObstacle::stopped(Vec3::new(-62.0, 0.5, -14.95))],
            10.0,
        );
        assert!(count >= 1);
        assert!(index.is_blocked(target.lane, 10.0));
        assert!(index.blockage_ahead(target.lane, 0.0, 30.0, 10.0).is_some());
        // Refreshing the same obstacle does not duplicate its entries.
        let entries = index.blockage_count();
        index.update_dynamic_blockages(
            &[LaneObstacle::stopped(Vec3::new(-62.0, 0.5, -14.95))],
            10.2,
        );
        assert_eq!(index.blockage_count(), entries);
        index.clear_dynamic_blockages();
        assert!(index.blockages().is_empty());
    }

    #[test]
    fn every_authored_lane_is_reachable_through_the_grid() {
        let map: &CityMetaMap = central_v022_fixture();
        let index = index();
        for lane in &map.lanes {
            let (start, end) = map.lane_ends(lane.id).unwrap();
            let mid = start.lerp(end, 0.5);
            let hit = index
                .nearest_lane(mid, 4.0)
                .expect("lane near its own midpoint");
            assert!(
                hit.distance < 1e-3,
                "lane {} midpoint snapped {:.3} m away to lane {}",
                lane.id,
                hit.distance,
                hit.lane
            );
        }
    }

    /// W2 fixture: one 40 m carriageway that bends 16 m sideways.
    ///
    /// `control_points` is the authored centreline the street meshes, lane
    /// graph and traffic all have to share. The two node positions alone only
    /// describe the straight endpoint chord, so anything that samples
    /// `nodes[from]..nodes[to]` drives through the buildings on the inside of
    /// the bend.
    fn curved_lane_fixture() -> CityMetaMap {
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
            schema_version: crate::metamap::schema::CITY_SCHEMA_VERSION,
            chunk_size_m: crate::metamap::schema::CHUNK_SIZE_M,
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
        map.validate().expect("curved fixture is a valid metamap");
        map
    }

    /// W2 failing test: the spatial index must project onto the sampled
    /// centreline, not the endpoint chord.
    ///
    /// Fails today because `LaneGeometry` stores only `start`/`end` from
    /// [`CityMetaMap::lane_ends`], so the bend apex sits 16 m away from every
    /// lane the index knows about: the authored arc is 57.7 m long and the
    /// midpoint pose is 18.2 m off.
    #[test]
    fn w2_curved_lane_uses_the_sampled_centreline() {
        let index = LaneSpatialIndex::build(&curved_lane_fixture());
        let lane = index.lane(0).expect("curve lane");
        assert!(
            (lane.length() - 57.736).abs() < 0.2,
            "lane length {:.3} m is the 40 m endpoint chord, not the authored arc",
            lane.length()
        );
        let mid = lane.point_at(lane.length() * 0.5);
        assert!(
            mid.distance(Vec3::new(20.0, 0.0, 16.0)) < 0.6,
            "mid-run pose {mid:?} is not on the authored bend"
        );
        let hit = index
            .nearest_lane(Vec3::new(20.0, 0.4, 16.0), 2.5)
            .expect("the bend is 0 m from its own centreline");
        assert_eq!(hit.lane, 0);
        assert!(
            hit.distance < 0.5,
            "snap is {:.2} m from the sampled run",
            hit.distance
        );
    }
}
