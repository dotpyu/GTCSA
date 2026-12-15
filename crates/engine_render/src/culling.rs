//! Frustum extraction, distance tiers and the per-draw visibility decision.
//!
//! Two independent budgets decide whether a world draw survives a frame:
//!
//! * a hard distance budget derived from the draw's world-space extent
//!   (small street props `95 m`, medium props/vehicles `260 m`, buildings and
//!   chunk HLODs `1400 m`), and
//! * the camera (or CSM cascade) frustum, extracted once per frame.
//!
//! Beyond [`CHUNK_HLOD_DIST`] a draw registered with an HLOD mesh resolves to
//! that combined mesh, and chunks whose facade batches all collapse onto the
//! same HLOD instance are de-duplicated by [`InstanceDedup`].
//!
//! Everything here is arithmetic over `Vec3`/`Mat4` and pure data, so the tier
//! logic is unit-testable without a GPU.

use engine_core::Aabb;
use glam::{Mat4, Vec3, Vec4};

use crate::lod::LodRegistry;

/// World-space extent (metres) below which a draw counts as a small street prop.
pub const SMALL_PROP_EXTENT_M: f32 = 1.2;
/// World-space extent (metres) below which a draw counts as a medium prop/vehicle.
pub const MEDIUM_PROP_EXTENT_M: f32 = 7.0;

/// Distance budget for small props (trash bins, cones, litter, paper).
pub const SMALL_PROP_MAX_DIST: f32 = 95.0;
/// Distance budget for medium props and vehicles.
pub const MEDIUM_PROP_MAX_DIST: f32 = 260.0;
/// Buildings and chunk HLODs are never distance-culled inside this radius.
pub const BUILDING_MAX_DIST: f32 = 1400.0;
/// Chunk HLOD switch distance: buildings swap to their combined chunk mesh here.
pub const CHUNK_HLOD_DIST: f32 = 220.0;

/// Medium props stop casting shadows beyond this camera distance.
pub const MEDIUM_PROP_SHADOW_DIST: f32 = 110.0;
/// Small props stop casting shadows beyond this camera distance.
pub const SMALL_PROP_SHADOW_DIST: f32 = 60.0;

/// Visibility class of a draw, derived from its world-space bounding extent.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DistanceTier {
    SmallProp,
    MediumProp,
    Building,
}

impl DistanceTier {
    /// Classifies a draw from its world-space extent (diameter, metres).
    pub fn from_extent(extent_m: f32) -> Self {
        if extent_m < SMALL_PROP_EXTENT_M {
            Self::SmallProp
        } else if extent_m < MEDIUM_PROP_EXTENT_M {
            Self::MediumProp
        } else {
            Self::Building
        }
    }

    /// Distance budget in metres. `lod_bias` (0.70 perf .. 1.35 ultra) scales the
    /// prop budgets only: the building budget is a hard streaming horizon so a
    /// high preset can never ask for geometry the map did not stream in.
    pub fn max_distance(self, lod_bias: f32) -> f32 {
        let bias = if lod_bias.is_finite() && lod_bias > 0.0 {
            lod_bias
        } else {
            1.0
        };
        match self {
            Self::SmallProp => SMALL_PROP_MAX_DIST * bias,
            Self::MediumProp => MEDIUM_PROP_MAX_DIST * bias,
            Self::Building => BUILDING_MAX_DIST,
        }
    }

    /// Camera distance beyond which this tier stops casting CSM shadows.
    pub fn shadow_distance(self) -> f32 {
        match self {
            Self::SmallProp => SMALL_PROP_SHADOW_DIST,
            Self::MediumProp => MEDIUM_PROP_SHADOW_DIST,
            Self::Building => f32::INFINITY,
        }
    }
}

/// Gribb-Hartmann frustum extracted from a view-projection matrix.
pub struct Frustum {
    planes: [Vec4; 6],
}

impl Frustum {
    pub fn from_view_proj(vp: Mat4) -> Self {
        let r0 = vp.row(0);
        let r1 = vp.row(1);
        let r2 = vp.row(2);
        let r3 = vp.row(3);
        let raw = [r3 + r0, r3 - r0, r3 + r1, r3 - r1, r2, r3 - r2];
        let planes = raw.map(|p| {
            let len = Vec3::new(p.x, p.y, p.z).length().max(1e-6);
            p / len
        });
        Self { planes }
    }

    #[inline]
    pub fn intersects_sphere(&self, center: Vec3, radius: f32) -> bool {
        for p in &self.planes {
            if p.x * center.x + p.y * center.y + p.z * center.z + p.w < -radius {
                return false;
            }
        }
        true
    }

    pub fn intersects_aabb(&self, aabb: &Aabb) -> bool {
        for p in &self.planes {
            // Farthest corner along the plane normal; if even that is behind the
            // plane the whole box is outside.
            let far = Vec3::new(
                if p.x >= 0.0 { aabb.max.x } else { aabb.min.x },
                if p.y >= 0.0 { aabb.max.y } else { aabb.min.y },
                if p.z >= 0.0 { aabb.max.z } else { aabb.min.z },
            );
            if p.x * far.x + p.y * far.y + p.z * far.z + p.w < 0.0 {
                return false;
            }
        }
        true
    }

    pub fn planes(&self) -> &[Vec4; 6] {
        &self.planes
    }
}

/// Result of the distance-tier + frustum test for one world draw.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DrawVisibility {
    pub tier: DistanceTier,
    pub distance: f32,
    /// Mesh actually submitted after LOD/HLOD resolution.
    pub mesh_id: usize,
    /// `true` when the draw resolved to its chunk HLOD mesh and duplicates of the
    /// same instance should be collapsed by [`InstanceDedup`].
    pub hlod: bool,
}

/// Distance-only part of the visibility test (no frustum, no LOD resolution).
///
/// Split out because the CSM pass evaluates shadows for draws the camera may
/// already have rejected and only needs the tier budget.
#[inline]
pub fn distance_allows(
    cam_pos: Vec3,
    world_center: Vec3,
    world_radius: f32,
    lod_bias: f32,
) -> Option<(DistanceTier, f32)> {
    let tier = DistanceTier::from_extent(world_radius * 2.0);
    let distance = cam_pos.distance(world_center);
    if distance > tier.max_distance(lod_bias) {
        return None;
    }
    Some((tier, distance))
}

/// Full visibility decision for one world draw: tier budget, camera frustum and
/// LOD/HLOD mesh resolution, in that order (cheapest first).
#[inline]
pub fn resolve_world_draw(
    cam_pos: Vec3,
    frustum: &Frustum,
    cmd_mesh_id: usize,
    world_center: Vec3,
    world_radius: f32,
    lod_bias: f32,
    lods: &LodRegistry,
) -> Option<DrawVisibility> {
    let (tier, distance) = distance_allows(cam_pos, world_center, world_radius, lod_bias)?;
    if !frustum.intersects_sphere(world_center, world_radius) {
        return None;
    }
    let resolved = lods.resolve(cmd_mesh_id, distance, lod_bias)?;
    Some(DrawVisibility {
        tier,
        distance,
        mesh_id: resolved.mesh_id,
        hlod: resolved.hlod,
    })
}

/// Shadow-cascade visibility for an already accepted draw.
#[inline]
pub fn casts_shadow_in_cascade(
    cull: &DrawVisibility,
    cascade: &Frustum,
    world_center: Vec3,
    world_radius: f32,
) -> bool {
    cull.distance <= cull.tier.shadow_distance()
        && cascade.intersects_sphere(world_center, world_radius)
}

/// Collapses draws that resolved onto the same `(mesh, material, transform)`
/// instance. A chunk whose facade batches all switch to the same combined HLOD
/// mesh (identical chunk transform) submits a single instance instead of one per
/// batch, which is what keeps the rooftop budget inside `950` draws.
#[derive(Default)]
pub struct InstanceDedup {
    seen: std::collections::HashSet<(usize, usize, [u32; 16])>,
}

impl InstanceDedup {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn clear(&mut self) {
        self.seen.clear();
    }

    /// Returns `true` when this instance should be submitted.
    pub fn admit(&mut self, mesh_id: usize, material_id: usize, model: &Mat4) -> bool {
        let mut key = [0u32; 16];
        for (slot, value) in key.iter_mut().zip(model.to_cols_array().iter()) {
            *slot = value.to_bits();
        }
        self.seen.insert((mesh_id, material_id, key))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lod::{CHUNK_SIZE_M, LodGroup};

    fn camera(pos: Vec3, dir: Vec3) -> Mat4 {
        // 74° vertical FOV at 16:9, the Standard gameplay camera.
        let proj = glam::camera::rh::proj::vulkan::perspective(
            74f32.to_radians(),
            16.0 / 9.0,
            0.1,
            2000.0,
        );
        let view = glam::camera::rh::view::look_at_mat4(pos, pos + dir.normalize(), Vec3::Y);
        proj * view
    }

    fn row(pos: Vec3, dir: Vec3) -> (Frustum, Vec3) {
        (Frustum::from_view_proj(camera(pos, dir)), pos)
    }

    #[test]
    fn frustum_rejects_geometry_behind_the_camera() {
        let (f, pos) = row(Vec3::ZERO, Vec3::Z);
        assert!(f.intersects_sphere(Vec3::new(0.0, 0.0, 20.0), 1.0));
        assert!(!f.intersects_sphere(Vec3::new(0.0, 0.0, -20.0), 1.0));
        assert!(f.intersects_aabb(&Aabb::from_center_half(
            Vec3::new(0.0, 0.0, 40.0),
            Vec3::splat(5.0)
        )));
        assert!(!f.intersects_aabb(&Aabb::from_center_half(
            Vec3::new(0.0, 0.0, -40.0),
            Vec3::splat(5.0)
        )));
        // A very large box straddling the camera is always visible.
        assert!(f.intersects_aabb(&Aabb::from_center_half(pos, Vec3::splat(500.0))));
    }

    #[test]
    fn tiers_cut_at_ninety_five_two_sixty_and_fourteen_hundred_metres() {
        let cam = Vec3::ZERO;
        let small = 0.55; // 1.1 m extent => SmallProp
        let medium = 3.4; // 6.8 m extent => MediumProp

        let small_in = distance_allows(cam, Vec3::new(0.0, 0.0, 94.0), small, 1.0).unwrap();
        assert_eq!(small_in.0, DistanceTier::SmallProp);
        assert!(distance_allows(cam, Vec3::new(0.0, 0.0, 96.0), small, 1.0).is_none());

        let medium_in = distance_allows(cam, Vec3::new(0.0, 0.0, 259.0), medium, 1.0).unwrap();
        assert_eq!(medium_in.0, DistanceTier::MediumProp);
        assert!(distance_allows(cam, Vec3::new(0.0, 0.0, 261.0), medium, 1.0).is_none());

        let building = 40.0;
        assert!(distance_allows(cam, Vec3::new(0.0, 0.0, 1399.0), building, 1.0).is_some());
        assert!(distance_allows(cam, Vec3::new(0.0, 0.0, 1401.0), building, 1.0).is_none());
    }

    #[test]
    fn lod_bias_scales_prop_budgets_but_not_the_building_horizon() {
        let cam = Vec3::ZERO;
        let small = 0.55;
        // Performance bias 0.70 puts the small-prop cut at 66.5 m.
        assert!(distance_allows(cam, Vec3::new(0.0, 0.0, 66.0), small, 0.70).is_some());
        assert!(distance_allows(cam, Vec3::new(0.0, 0.0, 67.0), small, 0.70).is_none());
        // Ultra bias 1.35 pushes it out to 128.25 m.
        assert!(distance_allows(cam, Vec3::new(0.0, 0.0, 128.0), small, 1.35).is_some());
        assert!(distance_allows(cam, Vec3::new(0.0, 0.0, 129.0), small, 1.35).is_none());
        // Buildings ignore the bias.
        assert!(distance_allows(cam, Vec3::new(0.0, 0.0, 1390.0), 40.0, 1.35).is_some());
        assert!(distance_allows(cam, Vec3::new(0.0, 0.0, 1410.0), 40.0, 1.35).is_none());
    }

    #[test]
    fn shadow_tiers_stop_at_sixty_and_one_hundred_ten_metres() {
        assert_eq!(DistanceTier::SmallProp.shadow_distance(), 60.0);
        assert_eq!(DistanceTier::MediumProp.shadow_distance(), 110.0);
        assert!(DistanceTier::Building.shadow_distance().is_infinite());
    }

    /// One synthetic `10 x 6` chunk downtown (1,280 m x 768 m) with facade
    /// batches, a chunk HLOD per block, street props and vehicles. This reproduces
    /// the renderer's exact visibility path (`resolve_world_draw` + HLOD dedup)
    /// without a GPU or the Workstream C map.
    struct FakeCity {
        draws: Vec<(usize, usize, Vec3, f32, Mat4)>,
        lods: LodRegistry,
    }

    const FACADE_BATCHES_PER_CHUNK: usize = 6;
    const SMALL_PROPS_PER_CHUNK: usize = 40;
    const MEDIUM_PROPS_PER_CHUNK: usize = 6;
    const HLOD_MESH: usize = 0;
    const FACADE_MESH: usize = 1;
    const SMALL_MESH: usize = 2;
    const MEDIUM_MESH: usize = 3;
    const MATERIALS: usize = 6;

    fn fake_city() -> FakeCity {
        let mut lods = LodRegistry::new();
        // Facade batches collapse onto the shared chunk HLOD mesh beyond 220 m.
        lods.set(
            FACADE_MESH,
            LodGroup {
                lod0: FACADE_MESH,
                lod1: FACADE_MESH,
                lod2: HLOD_MESH,
                lod2_is_hlod: true,
                d1: 60.0,
                d2: CHUNK_HLOD_DIST,
                max_dist: BUILDING_MAX_DIST,
                local_aabb: Aabb::from_center_half(Vec3::ZERO, Vec3::splat(45.0)),
            },
        );

        let mut draws = Vec::new();
        let mut seed = 0x2f6e_2b6d_u32;
        let mut rand01 = || {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            (seed >> 8) as f32 / (1u32 << 24) as f32
        };

        for cz in 0..6 {
            for cx in 0..10 {
                let center = Vec3::new(
                    (cx as f32 - 4.5) * CHUNK_SIZE_M,
                    0.0,
                    (cz as f32 - 2.5) * CHUNK_SIZE_M,
                );
                let chunk_model = Mat4::from_translation(center);
                // 1) Combined chunk HLOD (one draw call, wide bounds).
                draws.push((HLOD_MESH, 0, center + Vec3::Y * 24.0, 84.0, chunk_model));
                // 2) Street-level facade batches of the same chunk, each anchored
                //    at the chunk transform so the HLOD collapse can de-duplicate.
                for b in 0..FACADE_BATCHES_PER_CHUNK {
                    let ang = b as f32 * std::f32::consts::TAU / FACADE_BATCHES_PER_CHUNK as f32;
                    let offset = Vec3::new(ang.cos() * 46.0, 18.0, ang.sin() * 46.0);
                    draws.push((
                        FACADE_MESH,
                        1 + (b % MATERIALS),
                        center + offset,
                        22.0,
                        chunk_model,
                    ));
                }
                // 3) Street furniture (bins, cones, crates, signs).
                for _ in 0..SMALL_PROPS_PER_CHUNK {
                    let pos = center
                        + Vec3::new(
                            (rand01() - 0.5) * CHUNK_SIZE_M,
                            0.4,
                            (rand01() - 0.5) * CHUNK_SIZE_M,
                        );
                    draws.push((SMALL_MESH, 2, pos, 0.4, Mat4::from_translation(pos)));
                }
                // 4) Medium props and parked vehicles.
                for _ in 0..MEDIUM_PROPS_PER_CHUNK {
                    let pos = center
                        + Vec3::new(
                            (rand01() - 0.5) * CHUNK_SIZE_M,
                            1.0,
                            (rand01() - 0.5) * CHUNK_SIZE_M,
                        );
                    draws.push((MEDIUM_MESH, 3, pos, 2.0, Mat4::from_translation(pos)));
                }
            }
        }
        FakeCity { draws, lods }
    }

    fn count_visible(city: &FakeCity, cam_pos: Vec3, dir: Vec3) -> (usize, usize) {
        let frustum = Frustum::from_view_proj(camera(cam_pos, dir));
        let mut dedup = InstanceDedup::new();
        let mut submitted = 0usize;
        let mut hlod = 0usize;
        for &(mesh_id, material_id, center, radius, model) in &city.draws {
            let Some(cull) =
                resolve_world_draw(cam_pos, &frustum, mesh_id, center, radius, 1.0, &city.lods)
            else {
                continue;
            };
            if cull.hlod {
                hlod += 1;
                if !dedup.admit(cull.mesh_id, material_id, &model) {
                    continue;
                }
            }
            submitted += 1;
        }
        (submitted, hlod)
    }

    #[test]
    fn street_level_draws_stay_under_six_hundred_fifty_on_ten_by_six_city() {
        let city = fake_city();
        // Des Voeux Road level, looking east down the tram spine.
        let (submitted, hlod) = count_visible(
            &city,
            Vec3::new(-520.0, 1.7, -20.0),
            Vec3::new(1.0, 0.0, 0.05),
        );
        println!(
            "[draw-count] street submitted={submitted} hlod_collapsed={hlod} submitted_total={}",
            city.draws.len()
        );
        assert!(
            submitted <= 650,
            "street-level visible draws {submitted} exceeded the 650 budget ({hlod} HLOD, {} total draws)",
            city.draws.len()
        );
        assert!(submitted > 0);
    }

    #[test]
    fn rooftop_draws_stay_under_nine_hundred_fifty_on_ten_by_six_city() {
        let city = fake_city();
        // Mid-Levels rooftop looking down over Central towards the harbour.
        let (submitted, hlod) = count_visible(
            &city,
            Vec3::new(-360.0, 54.0, 210.0),
            Vec3::new(0.9, -0.35, -0.35),
        );
        println!(
            "[draw-count] rooftop submitted={submitted} hlod_collapsed={hlod} submitted_total={}",
            city.draws.len()
        );
        assert!(
            submitted <= 950,
            "rooftop visible draws {submitted} exceeded the 950 budget ({hlod} HLOD, {} total draws)",
            city.draws.len()
        );
        assert!(submitted > 0);
    }
}
