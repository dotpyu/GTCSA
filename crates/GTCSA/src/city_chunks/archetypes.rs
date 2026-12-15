//! Ten Hong Kong building archetypes and their procedural massing meshes
//! (workstream C2).
//!
//! Every lot in `assets/maps/hk_downtown/building_lots.json` names one of the
//! ten archetypes in [`Archetype`].  [`build_chunk_mesh`] turns a chunk's lots
//! into:
//!
//! * `high_batches` — one bevel-shaded [`CpuMesh`] per facade material, built
//!   from storey-snapped, real-world-scaled UVs and the same rounded edge normals
//!   the v0.2.1 hero geometry uses;
//! * one `hlod` [`CpuMesh`] — every hull in the chunk collapsed into a single
//!   mesh whose faces sample the `4 x 4` facade atlas, budgeted to
//!   `800..=1500` triangles so it renders as one draw call beyond `220 m`.
//!
//! The four C1 hero chunks never reach this module: they are `authored` in the
//! lot document and keep the `map_hk_cyberpunk` geometry byte-for-byte.

#![allow(dead_code)] // public generator surface consumed by phase G / tooling

use engine_core::Aabb;
use engine_render::mesh::{CpuMesh, Vertex, rounded_box_normal};
use glam::{Quat, Vec2, Vec3};

use crate::city_chunks::geography::{CITY_CHUNK_SIZE_M, HERO_ENVELOPE_MAX, HERO_ENVELOPE_MIN};

/// Storey height used to snap facade UVs (the hero block's curtain-wall module).
pub const STOREY_MODULE_M: f32 = 3.6;
/// Far-field triangle floor for one chunk HLOD.
pub const HLOD_MIN_TRIS: usize = 800;
/// Far-field triangle ceiling for one chunk HLOD.
pub const HLOD_MAX_TRIS: usize = 1_500;

// ---------------------------------------------------------------------------
// Facade materials (the 12 CC0 ambientCG packs, atlas tile order)
// ---------------------------------------------------------------------------

/// One of the twelve CC0 facade packs moved to `assets/textures/hk_facades/`.
///
/// The declaration order is the `4 x 4` atlas tile order, and it matches
/// `assets/textures/hk_facades/facades_manifest.json`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum FacadeMaterial {
    CurtainGlassModern,
    CurtainGlassWarm,
    OfficeConcreteGrid,
    BrutalistBoardConcrete,
    HkMosaicTileTeal,
    HkMosaicTileCream,
    TerrazzoPodiumStone,
    CorrugatedRollShutter,
    WeatheredRedBrick,
    GraniteRetainingWall,
    WetHkAsphalt,
    SidewalkPavingBlocks,
}

impl FacadeMaterial {
    pub const ALL: [FacadeMaterial; 12] = [
        Self::CurtainGlassModern,
        Self::CurtainGlassWarm,
        Self::OfficeConcreteGrid,
        Self::BrutalistBoardConcrete,
        Self::HkMosaicTileTeal,
        Self::HkMosaicTileCream,
        Self::TerrazzoPodiumStone,
        Self::CorrugatedRollShutter,
        Self::WeatheredRedBrick,
        Self::GraniteRetainingWall,
        Self::WetHkAsphalt,
        Self::SidewalkPavingBlocks,
    ];

    pub const fn index(self) -> usize {
        self as usize
    }

    pub const fn id(self) -> &'static str {
        match self {
            Self::CurtainGlassModern => "curtain_glass_modern",
            Self::CurtainGlassWarm => "curtain_glass_warm",
            Self::OfficeConcreteGrid => "office_concrete_grid",
            Self::BrutalistBoardConcrete => "brutalist_board_concrete",
            Self::HkMosaicTileTeal => "hk_mosaic_tile_teal",
            Self::HkMosaicTileCream => "hk_mosaic_tile_cream",
            Self::TerrazzoPodiumStone => "terrazzo_podium_stone",
            Self::CorrugatedRollShutter => "corrugated_roll_shutter",
            Self::WeatheredRedBrick => "weathered_red_brick",
            Self::GraniteRetainingWall => "granite_retaining_wall",
            Self::WetHkAsphalt => "wet_hk_asphalt",
            Self::SidewalkPavingBlocks => "sidewalk_paving_blocks",
        }
    }

    /// Texture directory relative to the repository root.
    pub fn dir(self) -> String {
        format!("assets/textures/hk_facades/{}", self.id())
    }

    pub const fn atlas_tile(self) -> u8 {
        self.index() as u8
    }

    /// Fallback albedo used when a texture directory is unavailable.
    pub const fn fallback_rgb(self) -> Vec3 {
        match self {
            Self::CurtainGlassModern => Vec3::new(0.30, 0.44, 0.50),
            Self::CurtainGlassWarm => Vec3::new(0.66, 0.52, 0.34),
            Self::OfficeConcreteGrid => Vec3::new(0.62, 0.62, 0.60),
            Self::BrutalistBoardConcrete => Vec3::new(0.52, 0.51, 0.48),
            Self::HkMosaicTileTeal => Vec3::new(0.36, 0.50, 0.48),
            Self::HkMosaicTileCream => Vec3::new(0.72, 0.65, 0.52),
            Self::TerrazzoPodiumStone => Vec3::new(0.68, 0.66, 0.62),
            Self::CorrugatedRollShutter => Vec3::new(0.46, 0.47, 0.46),
            Self::WeatheredRedBrick => Vec3::new(0.48, 0.30, 0.25),
            Self::GraniteRetainingWall => Vec3::new(0.50, 0.49, 0.46),
            Self::WetHkAsphalt => Vec3::new(0.17, 0.18, 0.19),
            Self::SidewalkPavingBlocks => Vec3::new(0.52, 0.51, 0.48),
        }
    }

    pub const fn roughness(self) -> f32 {
        match self {
            Self::CurtainGlassModern | Self::CurtainGlassWarm => 0.18,
            Self::OfficeConcreteGrid | Self::BrutalistBoardConcrete => 0.72,
            Self::HkMosaicTileTeal | Self::HkMosaicTileCream => 0.42,
            Self::TerrazzoPodiumStone => 0.34,
            Self::CorrugatedRollShutter => 0.48,
            Self::WeatheredRedBrick | Self::GraniteRetainingWall => 0.82,
            Self::WetHkAsphalt => 0.38,
            Self::SidewalkPavingBlocks => 0.68,
        }
    }

    pub const fn metallic(self) -> f32 {
        match self {
            Self::CurtainGlassModern | Self::CurtainGlassWarm => 0.55,
            Self::CorrugatedRollShutter => 0.65,
            Self::OfficeConcreteGrid => 0.12,
            _ => 0.0,
        }
    }
}

// ---------------------------------------------------------------------------
// Non-building content lots (workstream D2)
// ---------------------------------------------------------------------------

/// Street content that is *not* a building lot: parks, civic facilities, open
/// space and transport furniture.
///
/// The editor palette and the GTA anchor queries look these up by
/// [`ContentKind::id`], and [`ContentKind::is_building`] is `false` so the
/// density table, the building envelope colliders and the minimap building layer
/// never count them as occupied floor area.  Each kind samples one existing CC0
/// facade/atlas pack instead of adding a new bitmap: the v0.2.4 asset cap forbids
/// another texture family, and the art guide explicitly asks for a small kit
/// before new scans.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ContentKind {
    PocketPark,
    Plaza,
    TramStop,
    PoliceStation,
    FireStation,
    Clinic,
    PublicToilet,
    PierPromenade,
}

impl ContentKind {
    pub const ALL: [ContentKind; 8] = [
        Self::PocketPark,
        Self::Plaza,
        Self::TramStop,
        Self::PoliceStation,
        Self::FireStation,
        Self::Clinic,
        Self::PublicToilet,
        Self::PierPromenade,
    ];

    pub const fn id(self) -> &'static str {
        match self {
            Self::PocketPark => "pocket_park",
            Self::Plaza => "plaza",
            Self::TramStop => "tram_stop",
            Self::PoliceStation => "police_station",
            Self::FireStation => "fire_station",
            Self::Clinic => "clinic",
            Self::PublicToilet => "public_toilet",
            Self::PierPromenade => "pier_promenade",
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::PocketPark => "Pocket park",
            Self::Plaza => "Market plaza",
            Self::TramStop => "Tram stop",
            Self::PoliceStation => "Police station",
            Self::FireStation => "Fire station",
            Self::Clinic => "Clinic",
            Self::PublicToilet => "Public toilet",
            Self::PierPromenade => "Pier promenade",
        }
    }

    /// Content lots are tagged `kind != "building"` for every consumer.
    pub const fn is_building(self) -> bool {
        false
    }

    /// `kind` column the editor palette and the lot document publish.
    pub const fn kind_tag(self) -> &'static str {
        "facility"
    }

    /// Facade atlas tile the far field samples for this content kind.
    pub const fn primary_material(self) -> FacadeMaterial {
        match self {
            Self::PocketPark => FacadeMaterial::SidewalkPavingBlocks,
            Self::Plaza => FacadeMaterial::HkMosaicTileTeal,
            Self::TramStop => FacadeMaterial::CurtainGlassModern,
            Self::PoliceStation => FacadeMaterial::OfficeConcreteGrid,
            Self::FireStation => FacadeMaterial::WeatheredRedBrick,
            Self::Clinic => FacadeMaterial::HkMosaicTileCream,
            Self::PublicToilet => FacadeMaterial::GraniteRetainingWall,
            Self::PierPromenade => FacadeMaterial::TerrazzoPodiumStone,
        }
    }

    pub const fn atlas_tile(self) -> u8 {
        self.primary_material().atlas_tile()
    }

    /// Open-air lots are ground plane, not massing: the HLOD draws them as a
    /// slab so a park never reads as a building in the far field.
    pub const fn is_open_air(self) -> bool {
        matches!(self, Self::PocketPark | Self::Plaza | Self::PierPromenade)
    }

    /// Nominal structure height, used for collision and the HLOD silhouette.
    pub const fn height_m(self) -> f32 {
        match self {
            Self::PocketPark => 0.9,
            Self::Plaza => 3.4,
            Self::TramStop => 3.2,
            Self::PoliceStation => 9.0,
            Self::FireStation => 9.6,
            Self::Clinic => 11.0,
            Self::PublicToilet => 3.0,
            Self::PierPromenade => 1.2,
        }
    }

    pub fn parse(id: &str) -> Option<Self> {
        Self::ALL.iter().copied().find(|kind| kind.id() == id)
    }
}

/// One non-building content parcel, positioned like a [`LotSpec`].
#[derive(Clone, Debug, PartialEq)]
pub struct ContentLotSpec {
    pub id: u32,
    pub kind: ContentKind,
    pub center: Vec2,
    pub size: Vec2,
    pub yaw_rad: f32,
}

impl ContentLotSpec {
    fn frame(&self, chunk_origin: Vec3) -> LotFrame {
        LotFrame {
            center: Vec3::new(
                self.center.x - chunk_origin.x,
                0.0,
                self.center.y - chunk_origin.z,
            ),
            yaw: Quat::from_rotation_y(self.yaw_rad),
            half: Vec3::new(self.size.x * 0.5, self.kind.height_m(), self.size.y * 0.5),
        }
    }
}

// ---------------------------------------------------------------------------
// Ten HK archetypes
// ---------------------------------------------------------------------------

/// The ten distinct Hong Kong massing generators (roadmap §3 C3, C2 contract).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Archetype {
    BrutalistFinancialTower,
    TongLauShophouse,
    NeonCyberArcade,
    SteelGlassFootbridge,
    ColonialBankColonnade,
    GlassCurtainWallTower,
    MidRiseResidential,
    ElevatedFlyoverPylon,
    AlleyShophouse,
    WaterfrontWarehouse,
}

impl Archetype {
    pub const ALL: [Archetype; 10] = [
        Self::BrutalistFinancialTower,
        Self::TongLauShophouse,
        Self::NeonCyberArcade,
        Self::SteelGlassFootbridge,
        Self::ColonialBankColonnade,
        Self::GlassCurtainWallTower,
        Self::MidRiseResidential,
        Self::ElevatedFlyoverPylon,
        Self::AlleyShophouse,
        Self::WaterfrontWarehouse,
    ];

    pub const fn id(self) -> &'static str {
        match self {
            Self::BrutalistFinancialTower => "brutalist_financial_tower",
            Self::TongLauShophouse => "tong_lau_shophouse",
            Self::NeonCyberArcade => "neon_cyber_arcade",
            Self::SteelGlassFootbridge => "steel_glass_footbridge",
            Self::ColonialBankColonnade => "colonial_bank_colonnade",
            Self::GlassCurtainWallTower => "glass_curtain_wall_tower",
            Self::MidRiseResidential => "mid_rise_residential",
            Self::ElevatedFlyoverPylon => "elevated_flyover_pylon",
            Self::AlleyShophouse => "alley_shophouse",
            Self::WaterfrontWarehouse => "waterfront_warehouse",
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::BrutalistFinancialTower => "Brutalist financial tower",
            Self::TongLauShophouse => "Tong Lau shophouse",
            Self::NeonCyberArcade => "Neon cyber-arcade / wet market",
            Self::SteelGlassFootbridge => "Steel-glass footbridge tube",
            Self::ColonialBankColonnade => "Colonial bank colonnade",
            Self::GlassCurtainWallTower => "Glass curtain-wall tower",
            Self::MidRiseResidential => "Mid-rise residential mansion",
            Self::ElevatedFlyoverPylon => "Elevated flyover pylons",
            Self::AlleyShophouse => "Alley shophouse",
            Self::WaterfrontWarehouse => "Waterfront warehouse",
        }
    }

    pub fn parse(id: &str) -> Option<Self> {
        Self::ALL
            .iter()
            .copied()
            .find(|archetype| archetype.id() == id)
    }

    /// Primary facade sampled by the chunk HLOD atlas.
    pub const fn primary_material(self) -> FacadeMaterial {
        match self {
            Self::BrutalistFinancialTower => FacadeMaterial::BrutalistBoardConcrete,
            Self::TongLauShophouse => FacadeMaterial::HkMosaicTileCream,
            Self::NeonCyberArcade => FacadeMaterial::CurtainGlassWarm,
            Self::SteelGlassFootbridge => FacadeMaterial::CurtainGlassModern,
            Self::ColonialBankColonnade => FacadeMaterial::WeatheredRedBrick,
            Self::GlassCurtainWallTower => FacadeMaterial::CurtainGlassModern,
            Self::MidRiseResidential => FacadeMaterial::HkMosaicTileTeal,
            Self::ElevatedFlyoverPylon => FacadeMaterial::BrutalistBoardConcrete,
            Self::AlleyShophouse => FacadeMaterial::CorrugatedRollShutter,
            Self::WaterfrontWarehouse => FacadeMaterial::OfficeConcreteGrid,
        }
    }
}

// ---------------------------------------------------------------------------
// Mesh building blocks
// ---------------------------------------------------------------------------

#[derive(Default, Clone)]
struct MeshBuilder {
    verts: Vec<Vertex>,
    indices: Vec<u32>,
}

impl MeshBuilder {
    fn is_empty(&self) -> bool {
        self.indices.is_empty()
    }

    fn tri_count(&self) -> usize {
        self.indices.len() / 3
    }

    fn into_mesh(self) -> CpuMesh {
        CpuMesh {
            verts: self.verts,
            indices: self.indices,
        }
    }

    fn vertex(&mut self, p: Vec3, n: Vec3, uv: Vec2) -> u32 {
        let id = self.verts.len() as u32;
        let n = n.normalize_or_zero();
        self.verts.push(Vertex {
            pos: [p.x, p.y, p.z],
            normal: [n.x, n.y, n.z],
            uv: [uv.x, uv.y],
            tangent: [1.0, 0.0, 0.0, 1.0],
        });
        id
    }

    fn quad(&mut self, points: [Vec3; 4], uvs: [Vec2; 4], normals: [Vec3; 4]) {
        let a = self.vertex(points[0], normals[0], uvs[0]);
        let b = self.vertex(points[1], normals[1], uvs[1]);
        let c = self.vertex(points[2], normals[2], uvs[2]);
        let d = self.vertex(points[3], normals[3], uvs[3]);
        self.indices.extend_from_slice(&[a, b, c, a, c, d]);
    }

    fn tri(&mut self, points: [Vec3; 3], uvs: [Vec2; 3], normal: Vec3) {
        let a = self.vertex(points[0], normal, uvs[0]);
        let b = self.vertex(points[1], normal, uvs[1]);
        let c = self.vertex(points[2], normal, uvs[2]);
        self.indices.extend_from_slice(&[a, b, c]);
    }
}

#[derive(Clone, Copy)]
enum UvMode {
    /// Real-world metres divided by the storey module, so a 3.6 m floor always
    /// lands one tile high on every facade.
    Tiled,
    /// The same storey-snapped mapping compressed into one `4 x 4` atlas cell.
    Atlas(u8),
}

#[inline]
fn atlas_tile(tile: u8) -> (f32, f32, f32) {
    // A 0.5% inset avoids bilinear bleeding between neighbouring atlas cells.
    const GRID: f32 = 4.0;
    const INSET: f32 = 0.005;
    let col = (tile % 4) as f32;
    let row = (tile / 4) as f32;
    (
        col / GRID + INSET,
        row / GRID + INSET,
        1.0 / GRID - INSET * 2.0,
    )
}

#[inline]
fn uv_point(mode: UvMode, base: Vec2) -> Vec2 {
    match mode {
        UvMode::Tiled => Vec2::new(base.x / STOREY_MODULE_M, base.y / STOREY_MODULE_M),
        UvMode::Atlas(tile) => {
            let (u0, v0, span) = atlas_tile(tile);
            Vec2::new(
                u0 + base.x.rem_euclid(4.0) / 4.0 * span,
                v0 + base.y.rem_euclid(4.0) / 4.0 * span,
            )
        }
    }
}

/// Appends one bevel-shaded box with storey-snapped UVs.
fn push_box(out: &mut MeshBuilder, center: Vec3, half: Vec3, yaw: Quat, mode: UvMode) {
    let h = half.max(Vec3::splat(0.01));
    let corner_normal = |local: Vec3| {
        let rounded = rounded_box_normal(local / h, 1.0, 0.045);
        yaw * rounded
    };
    let xf = |local: Vec3| center + yaw * local;

    // +X / -X
    for sign in [1.0_f32, -1.0] {
        let sx = h.x * sign;
        let p = [
            xf(Vec3::new(sx, -h.y, -h.z)),
            xf(Vec3::new(sx, h.y, -h.z)),
            xf(Vec3::new(sx, h.y, h.z)),
            xf(Vec3::new(sx, -h.y, h.z)),
        ];
        let n = [
            corner_normal(Vec3::new(sx, -h.y, -h.z)),
            corner_normal(Vec3::new(sx, h.y, -h.z)),
            corner_normal(Vec3::new(sx, h.y, h.z)),
            corner_normal(Vec3::new(sx, -h.y, h.z)),
        ];
        let uv = [
            uv_point(mode, Vec2::new(-h.z, -h.y)),
            uv_point(mode, Vec2::new(-h.z, h.y)),
            uv_point(mode, Vec2::new(h.z, h.y)),
            uv_point(mode, Vec2::new(h.z, -h.y)),
        ];
        out.quad(p, uv, n);
    }
    // +Z / -Z
    for sign in [1.0_f32, -1.0] {
        let sz = h.z * sign;
        let p = [
            xf(Vec3::new(-h.x, -h.y, sz)),
            xf(Vec3::new(h.x, -h.y, sz)),
            xf(Vec3::new(h.x, h.y, sz)),
            xf(Vec3::new(-h.x, h.y, sz)),
        ];
        let n = [
            corner_normal(Vec3::new(-h.x, -h.y, sz)),
            corner_normal(Vec3::new(h.x, -h.y, sz)),
            corner_normal(Vec3::new(h.x, h.y, sz)),
            corner_normal(Vec3::new(-h.x, h.y, sz)),
        ];
        let uv = [
            uv_point(mode, Vec2::new(-h.x, -h.y)),
            uv_point(mode, Vec2::new(h.x, -h.y)),
            uv_point(mode, Vec2::new(h.x, h.y)),
            uv_point(mode, Vec2::new(-h.x, h.y)),
        ];
        out.quad(p, uv, n);
    }
    // +Y / -Y
    for sign in [1.0_f32, -1.0] {
        let sy = h.y * sign;
        let p = [
            xf(Vec3::new(-h.x, sy, -h.z)),
            xf(Vec3::new(-h.x, sy, h.z)),
            xf(Vec3::new(h.x, sy, h.z)),
            xf(Vec3::new(h.x, sy, -h.z)),
        ];
        let n = [
            corner_normal(Vec3::new(-h.x, sy, -h.z)),
            corner_normal(Vec3::new(-h.x, sy, h.z)),
            corner_normal(Vec3::new(h.x, sy, h.z)),
            corner_normal(Vec3::new(h.x, sy, -h.z)),
        ];
        let uv = [
            uv_point(mode, Vec2::new(-h.x, -h.z)),
            uv_point(mode, Vec2::new(-h.x, h.z)),
            uv_point(mode, Vec2::new(h.x, h.z)),
            uv_point(mode, Vec2::new(h.x, -h.z)),
        ];
        out.quad(p, uv, n);
    }
}

/// Octagonal prism used only by the HLOD: 28 triangles, chamfered silhouette.
fn push_prism8(out: &mut MeshBuilder, center: Vec3, half: Vec3, mode: UvMode) {
    let hx = half.x.max(0.1);
    let hz = half.z.max(0.1);
    let hy = half.y.max(0.1);
    let cut = (hx.min(hz) * 0.34).min(6.0);
    let ring = [
        Vec2::new(-hx + cut, -hz),
        Vec2::new(hx - cut, -hz),
        Vec2::new(hx, -hz + cut),
        Vec2::new(hx, hz - cut),
        Vec2::new(hx - cut, hz),
        Vec2::new(-hx + cut, hz),
        Vec2::new(-hx, hz - cut),
        Vec2::new(-hx, -hz + cut),
    ];
    let bottom = center.y - hy;
    let top = center.y + hy;
    for slot in 0..8 {
        let a = ring[slot];
        let b = ring[(slot + 1) % 8];
        let n0 = Vec3::new(a.x, 0.0, a.y).normalize_or_zero();
        let n1 = Vec3::new(b.x, 0.0, b.y).normalize_or_zero();
        let p = [
            center + Vec3::new(a.x, -hy, a.y),
            center + Vec3::new(a.x, hy, a.y),
            center + Vec3::new(b.x, hy, b.y),
            center + Vec3::new(b.x, -hy, b.y),
        ];
        let uv = [
            uv_point(mode, Vec2::new(a.x + a.y, bottom)),
            uv_point(mode, Vec2::new(a.x + a.y, top)),
            uv_point(mode, Vec2::new(b.x + b.y, top)),
            uv_point(mode, Vec2::new(b.x + b.y, bottom)),
        ];
        out.quad(p, uv, [n0, n0, n1, n1]);
    }
    for slot in 1..7 {
        let a = ring[0];
        let b = ring[slot];
        let c = ring[slot + 1];
        // The ring is counter-clockwise in XZ, so a +Y fan needs the reversed
        // order and the -Y fan keeps it.
        out.tri(
            [
                center + Vec3::new(a.x, hy - center.y, a.y),
                center + Vec3::new(c.x, hy - center.y, c.y),
                center + Vec3::new(b.x, hy - center.y, b.y),
            ],
            [
                uv_point(mode, Vec2::new(a.x, a.y)),
                uv_point(mode, Vec2::new(c.x, c.y)),
                uv_point(mode, Vec2::new(b.x, b.y)),
            ],
            Vec3::Y,
        );
        out.tri(
            [
                center + Vec3::new(a.x, bottom - center.y, a.y),
                center + Vec3::new(b.x, bottom - center.y, b.y),
                center + Vec3::new(c.x, bottom - center.y, c.y),
            ],
            [
                uv_point(mode, Vec2::new(a.x, a.y)),
                uv_point(mode, Vec2::new(b.x, b.y)),
                uv_point(mode, Vec2::new(c.x, c.y)),
            ],
            -Vec3::Y,
        );
    }
}

// ---------------------------------------------------------------------------
// Lot geometry
// ---------------------------------------------------------------------------

/// One procedural building parcel from `building_lots.json`.
#[derive(Clone, Debug, PartialEq)]
pub struct LotSpec {
    pub id: u32,
    pub archetype: Archetype,
    pub center: Vec2,
    pub size: Vec2,
    pub yaw_rad: f32,
    pub floors: u16,
    pub height_m: f32,
}

impl LotSpec {
    pub fn yaw(&self) -> Quat {
        Quat::from_rotation_y(self.yaw_rad)
    }

    pub fn half(&self) -> Vec3 {
        Vec3::new(self.size.x * 0.5, self.height_m * 0.5, self.size.y * 0.5)
    }
}

/// One material batch of a chunk's street-level geometry.
#[derive(Clone)]
pub struct ChunkBatch {
    pub material: FacadeMaterial,
    pub mesh: CpuMesh,
}

/// CPU meshes for one 128 m chunk.
#[derive(Clone)]
pub struct ChunkMesh {
    pub cx: i16,
    pub cz: i16,
    pub lot_count: usize,
    pub high_batches: Vec<ChunkBatch>,
    pub hlod: CpuMesh,
    pub aabb: Aabb,
}

impl ChunkMesh {
    pub fn hlod_tris(&self) -> usize {
        self.hlod.indices.len() / 3
    }

    pub fn high_tris(&self) -> usize {
        self.high_batches
            .iter()
            .map(|batch| batch.mesh.indices.len() / 3)
            .sum()
    }
}

struct LotMaterials {
    builders: Vec<MeshBuilder>,
}

impl LotMaterials {
    fn new() -> Self {
        Self {
            builders: (0..FacadeMaterial::ALL.len())
                .map(|_| MeshBuilder::default())
                .collect(),
        }
    }

    fn push(
        &mut self,
        material: FacadeMaterial,
        center: Vec3,
        half: Vec3,
        yaw: Quat,
        mode: UvMode,
    ) {
        push_box(
            &mut self.builders[material.index()],
            center,
            half,
            yaw,
            mode,
        );
    }

    fn into_batches(self) -> Vec<ChunkBatch> {
        FacadeMaterial::ALL
            .into_iter()
            .zip(self.builders)
            .filter(|(_, builder)| !builder.is_empty())
            .map(|(material, builder)| ChunkBatch {
                material,
                mesh: builder.into_mesh(),
            })
            .collect()
    }
}

#[derive(Clone, Copy)]
struct LotFrame {
    center: Vec3,
    yaw: Quat,
    half: Vec3,
}

impl LotFrame {
    fn new(lot: &LotSpec, chunk_origin: Vec3) -> Self {
        Self {
            center: Vec3::new(
                lot.center.x - chunk_origin.x,
                0.0,
                lot.center.y - chunk_origin.z,
            ),
            yaw: lot.yaw(),
            half: Vec3::new(lot.size.x * 0.5, lot.height_m, lot.size.y * 0.5),
        }
    }

    fn point(&self, local: Vec3) -> Vec3 {
        self.center + self.yaw * local
    }
}

fn lot_box(
    out: &mut LotMaterials,
    frame: LotFrame,
    material: FacadeMaterial,
    local: Vec3,
    half: Vec3,
    mode: UvMode,
) {
    out.push(material, frame.point(local), half, frame.yaw, mode);
}

fn lot_rotated_box(
    out: &mut LotMaterials,
    frame: LotFrame,
    material: FacadeMaterial,
    local: Vec3,
    half: Vec3,
    spin: Quat,
    mode: UvMode,
) {
    out.push(material, frame.point(local), half, frame.yaw * spin, mode);
}

// ---------------------------------------------------------------------------
// Per-archetype street-level geometry
// ---------------------------------------------------------------------------

fn paint_high(lot: &LotSpec, chunk_origin: Vec3, out: &mut LotMaterials) {
    let frame = LotFrame::new(lot, chunk_origin);
    let hx = frame.half.x;
    let hz = frame.half.z;
    let h = frame.half.y;
    let tiled = UvMode::Tiled;

    // Every parcel gets a paved apron so the lot reads as a HK street frontage.
    lot_box(
        out,
        frame,
        FacadeMaterial::SidewalkPavingBlocks,
        Vec3::new(0.0, 0.07, 0.0),
        Vec3::new(hx + 1.1, 0.07, hz + 1.1),
        tiled,
    );

    match lot.archetype {
        Archetype::BrutalistFinancialTower => {
            lot_box(
                out,
                frame,
                FacadeMaterial::TerrazzoPodiumStone,
                Vec3::new(0.0, 2.0, 0.0),
                Vec3::new(hx * 1.04, 2.0, hz * 1.04),
                tiled,
            );
            // Split podium leaves a full-height atrium pass-through on the street axis.
            for sign in [1.0_f32, -1.0] {
                lot_box(
                    out,
                    frame,
                    FacadeMaterial::BrutalistBoardConcrete,
                    Vec3::new(sign * hx * 0.62, 7.0, 0.0),
                    Vec3::new(hx * 0.34, 5.0, hz * 0.96),
                    tiled,
                );
            }
            lot_box(
                out,
                frame,
                FacadeMaterial::BrutalistBoardConcrete,
                Vec3::new(0.0, 7.0, -hz * 0.55),
                Vec3::new(hx * 0.62, 5.0, hz * 0.40),
                tiled,
            );
            lot_box(
                out,
                frame,
                FacadeMaterial::BrutalistBoardConcrete,
                Vec3::new(0.0, h * 0.5 + 6.0, 0.0),
                Vec3::new(hx * 0.72, h * 0.5 - 6.0, hz * 0.72),
                tiled,
            );
            lot_box(
                out,
                frame,
                FacadeMaterial::BrutalistBoardConcrete,
                Vec3::new(0.0, h * 0.86, 0.0),
                Vec3::new(hx * 0.62, h * 0.14, hz * 0.62),
                tiled,
            );
            lot_box(
                out,
                frame,
                FacadeMaterial::TerrazzoPodiumStone,
                Vec3::new(0.0, h + 2.0, 0.0),
                Vec3::new(hx * 0.46, 2.0, hz * 0.46),
                tiled,
            );
            // Exterior mega-brace trusses (Bank of China / HSBC reading).
            for sign in [1.0_f32, -1.0] {
                for off in [-0.42_f32, 0.42] {
                    lot_rotated_box(
                        out,
                        frame,
                        FacadeMaterial::BrutalistBoardConcrete,
                        Vec3::new(off * hx, h * 0.56, sign * hz * 0.76),
                        Vec3::new(0.28, h * 0.20, 0.28),
                        Quat::from_rotation_z(sign * off * 0.85),
                        tiled,
                    );
                }
            }
        }
        Archetype::TongLauShophouse => {
            lot_box(
                out,
                frame,
                FacadeMaterial::CorrugatedRollShutter,
                Vec3::new(0.0, 1.7, 0.0),
                Vec3::new(hx * 0.99, 1.7, hz * 0.99),
                tiled,
            );
            lot_box(
                out,
                frame,
                FacadeMaterial::HkMosaicTileCream,
                Vec3::new(0.0, (h + 3.4) * 0.5, 0.0),
                Vec3::new(hx * 0.94, (h - 3.4) * 0.5, hz * 0.94),
                tiled,
            );
            lot_box(
                out,
                frame,
                FacadeMaterial::HkMosaicTileCream,
                Vec3::new(0.0, 4.25, hz + 0.8),
                Vec3::new(hx * 0.62, 0.16, 1.9),
                tiled,
            );
            for slot in 0..4 {
                let x = (slot as f32 - 1.5) * hx * 0.42;
                lot_box(
                    out,
                    frame,
                    FacadeMaterial::HkMosaicTileCream,
                    Vec3::new(x, 2.1, hz + 1.45),
                    Vec3::new(0.18, 2.1, 0.18),
                    tiled,
                );
            }
            // Wrought-iron window cages along the street facade.
            let floors = (lot.floors.max(3) as usize).min(6);
            for floor in 2..floors {
                for slot in 0..3 {
                    let x = (slot as f32 - 1.0) * hx * 0.52;
                    lot_box(
                        out,
                        frame,
                        FacadeMaterial::CorrugatedRollShutter,
                        Vec3::new(x, floor as f32 * 3.1 + 1.5, hz * 0.97),
                        Vec3::new(hx * 0.16, 0.55, 0.20),
                        tiled,
                    );
                }
            }
            lot_box(
                out,
                frame,
                FacadeMaterial::CorrugatedRollShutter,
                Vec3::new(hx * 0.20, h + 1.4, -hz * 0.20),
                Vec3::new(hx * 0.28, 1.4, hz * 0.28),
                tiled,
            );
        }
        Archetype::NeonCyberArcade => {
            lot_box(
                out,
                frame,
                FacadeMaterial::CorrugatedRollShutter,
                Vec3::new(0.0, 2.0, 0.0),
                Vec3::new(hx * 1.0, 2.0, hz * 1.0),
                tiled,
            );
            lot_box(
                out,
                frame,
                FacadeMaterial::CurtainGlassWarm,
                Vec3::new(0.0, (h + 4.0) * 0.5, 0.0),
                Vec3::new(hx * 0.94, (h - 4.0) * 0.5, hz * 0.94),
                tiled,
            );
            for slot in 0..3 {
                let y = 4.0 + slot as f32 * 3.4;
                lot_box(
                    out,
                    frame,
                    FacadeMaterial::CorrugatedRollShutter,
                    Vec3::new(0.0, y, hz + 0.65),
                    Vec3::new(hx * 0.82, 0.14, 1.3),
                    tiled,
                );
            }
            // Cantilevered projecting neon sign frames.
            for slot in 0..5 {
                let x = (slot as f32 - 2.0) * hx * 0.34;
                let y = 6.0 + (slot % 3) as f32 * 2.8;
                lot_box(
                    out,
                    frame,
                    FacadeMaterial::HkMosaicTileTeal,
                    Vec3::new(x, y, hz + 1.15),
                    Vec3::new(0.30, 1.7, 0.16),
                    tiled,
                );
            }
            // Wet-market stalls under the arcade.
            for slot in 0..3 {
                let x = (slot as f32 - 1.0) * hx * 0.55;
                lot_box(
                    out,
                    frame,
                    FacadeMaterial::HkMosaicTileTeal,
                    Vec3::new(x, 1.1, hz + 2.2),
                    Vec3::new(1.05, 1.1, 0.85),
                    tiled,
                );
                lot_box(
                    out,
                    frame,
                    FacadeMaterial::CorrugatedRollShutter,
                    Vec3::new(x, 2.25, hz + 2.2),
                    Vec3::new(1.25, 0.08, 1.05),
                    tiled,
                );
            }
        }
        Archetype::SteelGlassFootbridge => {
            let host_h = (h + 6.0).max(16.0);
            for sign in [1.0_f32, -1.0] {
                lot_box(
                    out,
                    frame,
                    FacadeMaterial::CurtainGlassModern,
                    Vec3::new(sign * hx * 0.72, host_h * 0.5, 0.0),
                    Vec3::new(hx * 0.16, host_h * 0.5, hz * 0.62),
                    tiled,
                );
            }
            lot_box(
                out,
                frame,
                FacadeMaterial::BrutalistBoardConcrete,
                Vec3::new(0.0, 6.0, 0.0),
                Vec3::new(hx * 0.56, 0.35, hz * 0.46),
                tiled,
            );
            lot_box(
                out,
                frame,
                FacadeMaterial::CurtainGlassModern,
                Vec3::new(0.0, 7.4, 0.0),
                Vec3::new(hx * 0.56, 1.3, hz * 0.46),
                tiled,
            );
            lot_box(
                out,
                frame,
                FacadeMaterial::BrutalistBoardConcrete,
                Vec3::new(0.0, 8.85, 0.0),
                Vec3::new(hx * 0.58, 0.18, hz * 0.48),
                tiled,
            );
            for sign in [1.0_f32, -1.0] {
                for step in 0..4 {
                    let t = step as f32;
                    lot_box(
                        out,
                        frame,
                        FacadeMaterial::BrutalistBoardConcrete,
                        Vec3::new(sign * (hx * 0.56 + 0.8 + t * 0.7), 3.9 - t * 1.15, 0.0),
                        Vec3::new(0.35, 0.16, hz * 0.42),
                        tiled,
                    );
                }
            }
        }
        Archetype::ColonialBankColonnade => {
            lot_box(
                out,
                frame,
                FacadeMaterial::GraniteRetainingWall,
                Vec3::new(0.0, 1.1, 0.0),
                Vec3::new(hx * 1.05, 1.1, hz * 1.05),
                tiled,
            );
            lot_box(
                out,
                frame,
                FacadeMaterial::WeatheredRedBrick,
                Vec3::new(0.0, (h + 2.2) * 0.5, 0.0),
                Vec3::new(hx * 0.95, (h - 2.2) * 0.5, hz * 0.95),
                tiled,
            );
            lot_box(
                out,
                frame,
                FacadeMaterial::TerrazzoPodiumStone,
                Vec3::new(0.0, h + 0.6, 0.0),
                Vec3::new(hx * 1.02, 0.6, hz * 1.02),
                tiled,
            );
            for slot in 0..5 {
                let x = (slot as f32 - 2.0) * hx * 0.36;
                lot_box(
                    out,
                    frame,
                    FacadeMaterial::TerrazzoPodiumStone,
                    Vec3::new(x, (h - 2.2) * 0.5 + 2.2, hz + 1.35),
                    Vec3::new(0.32, (h - 2.2) * 0.5, 0.32),
                    tiled,
                );
            }
            lot_box(
                out,
                frame,
                FacadeMaterial::TerrazzoPodiumStone,
                Vec3::new(0.0, h - 0.6, hz + 1.45),
                Vec3::new(hx * 0.92, 0.5, 1.7),
                tiled,
            );
            for slot in 0..3 {
                let x = (slot as f32 - 1.0) * hx * 0.55;
                lot_box(
                    out,
                    frame,
                    FacadeMaterial::WeatheredRedBrick,
                    Vec3::new(x, h + 1.6, hz * 0.55),
                    Vec3::new(hx * 0.14, 1.0, hz * 0.14),
                    tiled,
                );
            }
        }
        Archetype::GlassCurtainWallTower => {
            lot_box(
                out,
                frame,
                FacadeMaterial::OfficeConcreteGrid,
                Vec3::new(0.0, 4.0, 0.0),
                Vec3::new(hx * 1.0, 4.0, hz * 1.0),
                tiled,
            );
            lot_box(
                out,
                frame,
                FacadeMaterial::CurtainGlassModern,
                Vec3::new(0.0, (h + 8.0) * 0.5, 0.0),
                Vec3::new(hx * 0.82, (h - 8.0) * 0.5, hz * 0.82),
                tiled,
            );
            lot_box(
                out,
                frame,
                FacadeMaterial::CurtainGlassModern,
                Vec3::new(0.0, h * 0.83, 0.0),
                Vec3::new(hx * 0.70, h * 0.07, hz * 0.70),
                tiled,
            );
            lot_box(
                out,
                frame,
                FacadeMaterial::CurtainGlassModern,
                Vec3::new(0.0, h * 0.94, 0.0),
                Vec3::new(hx * 0.55, h * 0.06, hz * 0.55),
                tiled,
            );
            lot_box(
                out,
                frame,
                FacadeMaterial::OfficeConcreteGrid,
                Vec3::new(0.0, h + 3.0, 0.0),
                Vec3::new(hx * 0.42, 3.0, hz * 0.42),
                tiled,
            );
            for slot in 0..4 {
                let x = (slot as f32 - 1.5) * hx * 0.38;
                lot_box(
                    out,
                    frame,
                    FacadeMaterial::OfficeConcreteGrid,
                    Vec3::new(x, (h + 8.0) * 0.5, hz * 0.84),
                    Vec3::new(0.12, (h - 8.0) * 0.5, 0.12),
                    tiled,
                );
            }
            lot_box(
                out,
                frame,
                FacadeMaterial::BrutalistBoardConcrete,
                Vec3::new(hx * 0.20, h + 9.0, 0.0),
                Vec3::new(0.14, 6.0, 0.14),
                tiled,
            );
        }
        Archetype::MidRiseResidential => {
            lot_box(
                out,
                frame,
                FacadeMaterial::HkMosaicTileCream,
                Vec3::new(0.0, 2.0, 0.0),
                Vec3::new(hx * 1.02, 2.0, hz * 1.02),
                tiled,
            );
            lot_box(
                out,
                frame,
                FacadeMaterial::HkMosaicTileTeal,
                Vec3::new(0.0, (h + 4.0) * 0.5, 0.0),
                Vec3::new(hx * 0.88, (h - 4.0) * 0.5, hz * 0.88),
                tiled,
            );
            let balcony_floors = (lot.floors / 6).clamp(3, 6) as usize;
            for floor in 0..balcony_floors {
                let y = 6.0 + floor as f32 * ((h - 8.0) / balcony_floors as f32).max(3.0);
                for sign in [1.0_f32, -1.0] {
                    lot_box(
                        out,
                        frame,
                        FacadeMaterial::HkMosaicTileCream,
                        Vec3::new(0.0, y, sign * (hz * 0.90 + 0.6)),
                        Vec3::new(hx * 0.62, 0.14, 0.72),
                        tiled,
                    );
                }
            }
            for slot in 0..8 {
                let x = (slot as f32 - 3.5) * hx * 0.20;
                let y = 8.0 + (slot % 4) as f32 * 5.2;
                lot_box(
                    out,
                    frame,
                    FacadeMaterial::BrutalistBoardConcrete,
                    Vec3::new(x, y, hz * 0.90),
                    Vec3::new(0.34, 0.32, 0.34),
                    tiled,
                );
            }
            lot_box(
                out,
                frame,
                FacadeMaterial::HkMosaicTileCream,
                Vec3::new(-hx * 0.18, h + 1.2, -hz * 0.15),
                Vec3::new(hx * 0.22, 1.2, hz * 0.22),
                tiled,
            );
        }
        Archetype::ElevatedFlyoverPylon => {
            let deck_y = (h + 5.0).max(7.2);
            lot_box(
                out,
                frame,
                FacadeMaterial::WetHkAsphalt,
                Vec3::new(0.0, deck_y, 0.0),
                Vec3::new(hx * 1.0, 0.32, hz * 0.62),
                tiled,
            );
            for sign in [1.0_f32, -1.0] {
                lot_box(
                    out,
                    frame,
                    FacadeMaterial::BrutalistBoardConcrete,
                    Vec3::new(0.0, deck_y + 0.85, sign * hz * 0.60),
                    Vec3::new(hx * 0.98, 0.42, 0.12),
                    tiled,
                );
            }
            for slot in 0..3 {
                let x = (slot as f32 - 1.0) * hx * 0.62;
                lot_box(
                    out,
                    frame,
                    FacadeMaterial::BrutalistBoardConcrete,
                    Vec3::new(x, deck_y * 0.5, 0.0),
                    Vec3::new(0.55, deck_y * 0.5, hz * 0.30),
                    tiled,
                );
            }
            lot_rotated_box(
                out,
                frame,
                FacadeMaterial::WetHkAsphalt,
                Vec3::new(hx * 0.86, deck_y * 0.72, 0.0),
                Vec3::new(hx * 0.18, 0.28, hz * 0.50),
                Quat::from_rotation_z(-0.20),
                tiled,
            );
        }
        Archetype::AlleyShophouse => {
            lot_box(
                out,
                frame,
                FacadeMaterial::CorrugatedRollShutter,
                Vec3::new(0.0, 1.7, 0.0),
                Vec3::new(hx * 1.0, 1.7, hz * 1.0),
                tiled,
            );
            lot_box(
                out,
                frame,
                FacadeMaterial::HkMosaicTileCream,
                Vec3::new(0.0, (h + 3.4) * 0.5, 0.0),
                Vec3::new(hx * 0.92, (h - 3.4) * 0.5, hz * 0.92),
                tiled,
            );
            lot_box(
                out,
                frame,
                FacadeMaterial::CorrugatedRollShutter,
                Vec3::new(0.0, 3.6, hz + 0.75),
                Vec3::new(hx * 0.78, 0.12, 1.2),
                tiled,
            );
            for slot in 0..2 {
                let y = 5.2 + slot as f32 * 2.6;
                lot_box(
                    out,
                    frame,
                    FacadeMaterial::HkMosaicTileTeal,
                    Vec3::new(hx * 0.45, y, hz + 0.55),
                    Vec3::new(0.55, 1.35, 0.12),
                    tiled,
                );
            }
            lot_box(
                out,
                frame,
                FacadeMaterial::CorrugatedRollShutter,
                Vec3::new(-hx * 0.25, h + 0.9, -hz * 0.30),
                Vec3::new(hx * 0.20, 0.9, hz * 0.18),
                tiled,
            );
        }
        Archetype::WaterfrontWarehouse => {
            lot_box(
                out,
                frame,
                FacadeMaterial::SidewalkPavingBlocks,
                Vec3::new(0.0, 0.25, 0.0),
                Vec3::new(hx * 1.18, 0.25, hz * 1.18),
                tiled,
            );
            lot_box(
                out,
                frame,
                FacadeMaterial::OfficeConcreteGrid,
                Vec3::new(0.0, h * 0.35 + 0.4, 0.0),
                Vec3::new(hx * 0.95, h * 0.35, hz * 0.95),
                tiled,
            );
            lot_rotated_box(
                out,
                frame,
                FacadeMaterial::OfficeConcreteGrid,
                Vec3::new(-hx * 0.36, h * 0.82, 0.0),
                Vec3::new(hx * 0.54, 0.16, hz * 0.98),
                Quat::from_rotation_z(0.16),
                tiled,
            );
            lot_rotated_box(
                out,
                frame,
                FacadeMaterial::OfficeConcreteGrid,
                Vec3::new(hx * 0.36, h * 0.82, 0.0),
                Vec3::new(hx * 0.54, 0.16, hz * 0.98),
                Quat::from_rotation_z(-0.16),
                tiled,
            );
            for slot in 0..3 {
                let x = (slot as f32 - 1.0) * hx * 0.55;
                lot_box(
                    out,
                    frame,
                    FacadeMaterial::CorrugatedRollShutter,
                    Vec3::new(x, h * 0.24 + 0.4, hz * 0.96),
                    Vec3::new(hx * 0.18, h * 0.20, 0.14),
                    tiled,
                );
            }
            lot_box(
                out,
                frame,
                FacadeMaterial::CorrugatedRollShutter,
                Vec3::new(0.0, 3.6, hz * 1.10),
                Vec3::new(hx * 0.78, 0.16, 1.1),
                tiled,
            );
            for slot in 0..4 {
                let x = (slot as f32 - 1.5) * hx * 0.52;
                lot_box(
                    out,
                    frame,
                    FacadeMaterial::GraniteRetainingWall,
                    Vec3::new(x, 0.75, hz * 1.18),
                    Vec3::new(0.28, 0.5, 0.28),
                    tiled,
                );
            }
        }
    }
}

/// Building-free waterfront chunks (C1 `building_lots = 0`) still need a quay,
/// seawall and pier silhouette so the far field has no hole.
fn paint_waterfront_high(out: &mut LotMaterials) {
    let tiled = UvMode::Tiled;
    let frame = LotFrame {
        center: Vec3::new(CITY_CHUNK_SIZE_M * 0.5, 0.0, CITY_CHUNK_SIZE_M * 0.5),
        yaw: Quat::IDENTITY,
        half: Vec3::new(CITY_CHUNK_SIZE_M * 0.5, 4.0, CITY_CHUNK_SIZE_M * 0.5),
    };
    lot_box(
        out,
        frame,
        FacadeMaterial::SidewalkPavingBlocks,
        Vec3::new(0.0, 0.18, 34.0),
        Vec3::new(56.0, 0.18, 26.0),
        tiled,
    );
    lot_box(
        out,
        frame,
        FacadeMaterial::GraniteRetainingWall,
        Vec3::new(0.0, 0.9, 61.0),
        Vec3::new(58.0, 0.9, 1.2),
        tiled,
    );
    for pier in 0..2 {
        let x = (pier as f32 - 0.5) * 36.0;
        lot_box(
            out,
            frame,
            FacadeMaterial::SidewalkPavingBlocks,
            Vec3::new(x, 0.35, 72.0),
            Vec3::new(7.0, 0.35, 16.0),
            tiled,
        );
        for side in [1.0_f32, -1.0] {
            lot_box(
                out,
                frame,
                FacadeMaterial::GraniteRetainingWall,
                Vec3::new(x + side * 6.8, 0.55, 72.0),
                Vec3::new(0.35, 0.55, 16.0),
                tiled,
            );
        }
    }
    for slot in 0..18 {
        let x = (slot as f32 - 8.5) * 6.4;
        lot_box(
            out,
            frame,
            FacadeMaterial::CorrugatedRollShutter,
            Vec3::new(x, 1.1, 34.0),
            Vec3::new(0.09, 0.85, 0.09),
            tiled,
        );
    }
}

// ---------------------------------------------------------------------------
// Non-building content geometry (workstream D2)
// ---------------------------------------------------------------------------

/// Street-level geometry for one non-building content parcel.
///
/// These are deliberately cheap boxes and plates: the v0.2.4 slice proves the
/// *type* exists, is queryable and renders at street scale.  Workstream H owns
/// the kit that replaces the massing with real shopfronts, stalls and shelters.
fn paint_content(lot: &ContentLotSpec, chunk_origin: Vec3, out: &mut LotMaterials) {
    let frame = lot.frame(chunk_origin);
    let hx = frame.half.x;
    let hz = frame.half.z;
    let h = lot.kind.height_m();
    let tiled = UvMode::Tiled;
    let paving = FacadeMaterial::SidewalkPavingBlocks;
    let granite = FacadeMaterial::GraniteRetainingWall;

    // Every content parcel keeps a paved apron so it reads as public ground.
    lot_box(
        out,
        frame,
        paving,
        Vec3::new(0.0, 0.08, 0.0),
        Vec3::new(hx + 0.6, 0.08, hz + 0.6),
        tiled,
    );

    match lot.kind {
        ContentKind::PocketPark => {
            for slot in 0..3 {
                let x = (slot as f32 - 1.0) * hx * 0.55;
                lot_box(
                    out,
                    frame,
                    granite,
                    Vec3::new(x, 0.45, -hz * 0.35),
                    Vec3::new(0.7, 0.35, 0.7),
                    tiled,
                );
                lot_box(
                    out,
                    frame,
                    FacadeMaterial::WeatheredRedBrick,
                    Vec3::new(x, 1.25, -hz * 0.35),
                    Vec3::new(0.14, 0.8, 0.14),
                    tiled,
                );
                lot_box(
                    out,
                    frame,
                    FacadeMaterial::HkMosaicTileTeal,
                    Vec3::new(x, 2.5, -hz * 0.35),
                    Vec3::new(0.9, 0.8, 0.9),
                    tiled,
                );
            }
            for slot in 0..2 {
                let x = (slot as f32 - 0.5) * hx * 0.8;
                lot_box(
                    out,
                    frame,
                    FacadeMaterial::HkMosaicTileCream,
                    Vec3::new(x, 0.42, hz * 0.55),
                    Vec3::new(0.95, 0.12, 0.28),
                    tiled,
                );
            }
        }
        ContentKind::Plaza => {
            for slot in 0..4 {
                let x = (slot as f32 - 1.5) * hx * 0.42;
                let z = -hz * 0.45;
                lot_box(
                    out,
                    frame,
                    FacadeMaterial::HkMosaicTileTeal,
                    Vec3::new(x, 0.55, z),
                    Vec3::new(1.1, 0.45, 0.55),
                    tiled,
                );
                lot_box(
                    out,
                    frame,
                    FacadeMaterial::CorrugatedRollShutter,
                    Vec3::new(x, 2.35, z),
                    Vec3::new(1.35, 0.06, 0.85),
                    tiled,
                );
                for side in [1.0_f32, -1.0] {
                    lot_box(
                        out,
                        frame,
                        FacadeMaterial::HkMosaicTileTeal,
                        Vec3::new(x + side * 1.15, 1.2, z + 0.6),
                        Vec3::new(0.06, 1.2, 0.06),
                        tiled,
                    );
                }
            }
            // Market gate frame on the street edge.
            for side in [1.0_f32, -1.0] {
                lot_box(
                    out,
                    frame,
                    FacadeMaterial::WeatheredRedBrick,
                    Vec3::new(side * hx * 0.55, 1.9, hz * 0.72),
                    Vec3::new(0.22, 1.9, 0.22),
                    tiled,
                );
            }
            lot_box(
                out,
                frame,
                FacadeMaterial::WeatheredRedBrick,
                Vec3::new(0.0, 3.95, hz * 0.72),
                Vec3::new(hx * 0.62, 0.28, 0.28),
                tiled,
            );
        }
        ContentKind::TramStop => {
            lot_box(
                out,
                frame,
                granite,
                Vec3::new(0.0, 0.19, 0.0),
                Vec3::new(hx * 0.98, 0.19, hz * 0.98),
                tiled,
            );
            for slot in 0..4 {
                let x = (slot as f32 - 1.5) * hx * 0.45;
                lot_box(
                    out,
                    frame,
                    FacadeMaterial::CurtainGlassModern,
                    Vec3::new(x, 1.45, -hz * 0.30),
                    Vec3::new(0.05, 1.45, 0.05),
                    tiled,
                );
            }
            lot_box(
                out,
                frame,
                FacadeMaterial::CurtainGlassModern,
                Vec3::new(0.0, 2.9, -hz * 0.30),
                Vec3::new(hx * 0.92, 0.08, hz * 0.55),
                tiled,
            );
            lot_box(
                out,
                frame,
                FacadeMaterial::HkMosaicTileTeal,
                Vec3::new(hx * 0.60, 1.2, -hz * 0.30),
                Vec3::new(0.22, 0.75, 0.10),
                tiled,
            );
        }
        ContentKind::PoliceStation => {
            lot_box(
                out,
                frame,
                FacadeMaterial::OfficeConcreteGrid,
                Vec3::new(0.0, 2.2, 0.0),
                Vec3::new(hx * 0.98, 2.2, hz * 0.98),
                tiled,
            );
            lot_box(
                out,
                frame,
                FacadeMaterial::OfficeConcreteGrid,
                Vec3::new(0.0, h * 0.5 + 2.2, 0.0),
                Vec3::new(hx * 0.72, h * 0.5 - 2.2, hz * 0.72),
                tiled,
            );
            lot_box(
                out,
                frame,
                FacadeMaterial::CurtainGlassModern,
                Vec3::new(0.0, 1.4, hz * 0.99),
                Vec3::new(hx * 0.30, 1.4, 0.06),
                tiled,
            );
            lot_box(
                out,
                frame,
                FacadeMaterial::BrutalistBoardConcrete,
                Vec3::new(0.0, 4.6, hz + 0.8),
                Vec3::new(hx * 0.55, 0.16, 1.0),
                tiled,
            );
            for side in [1.0_f32, -1.0] {
                lot_box(
                    out,
                    frame,
                    FacadeMaterial::BrutalistBoardConcrete,
                    Vec3::new(side * hx * 0.45, 2.3, hz + 1.6),
                    Vec3::new(0.16, 2.3, 0.16),
                    tiled,
                );
            }
            lot_box(
                out,
                frame,
                FacadeMaterial::BrutalistBoardConcrete,
                Vec3::new(hx * 0.30, h + 0.9, 0.0),
                Vec3::new(0.10, 0.9, 0.10),
                tiled,
            );
        }
        ContentKind::FireStation => {
            lot_box(
                out,
                frame,
                FacadeMaterial::WeatheredRedBrick,
                Vec3::new(0.0, 2.6, 0.0),
                Vec3::new(hx * 0.98, 2.6, hz * 0.98),
                tiled,
            );
            lot_box(
                out,
                frame,
                FacadeMaterial::WeatheredRedBrick,
                Vec3::new(0.0, h * 0.5 + 2.6, 0.0),
                Vec3::new(hx * 0.70, h * 0.5 - 2.6, hz * 0.70),
                tiled,
            );
            for slot in 0..2 {
                let x = (slot as f32 - 0.5) * hx * 0.72;
                lot_box(
                    out,
                    frame,
                    FacadeMaterial::CorrugatedRollShutter,
                    Vec3::new(x, 1.9, hz * 0.995),
                    Vec3::new(hx * 0.28, 1.9, 0.05),
                    tiled,
                );
            }
            lot_box(
                out,
                frame,
                FacadeMaterial::GraniteRetainingWall,
                Vec3::new(-hx * 0.72, h * 0.5, -hz * 0.5),
                Vec3::new(0.9, h * 0.5, 0.9),
                tiled,
            );
        }
        ContentKind::Clinic => {
            lot_box(
                out,
                frame,
                FacadeMaterial::HkMosaicTileCream,
                Vec3::new(0.0, 1.8, 0.0),
                Vec3::new(hx * 0.96, 1.8, hz * 0.96),
                tiled,
            );
            lot_box(
                out,
                frame,
                FacadeMaterial::HkMosaicTileCream,
                Vec3::new(0.0, h * 0.5 + 1.8, 0.0),
                Vec3::new(hx * 0.78, h * 0.5 - 1.8, hz * 0.78),
                tiled,
            );
            lot_box(
                out,
                frame,
                FacadeMaterial::HkMosaicTileTeal,
                Vec3::new(hx * 0.55, 3.4, hz + 0.65),
                Vec3::new(0.28, 0.8, 0.10),
                tiled,
            );
            lot_box(
                out,
                frame,
                FacadeMaterial::CurtainGlassModern,
                Vec3::new(0.0, 3.1, hz + 0.7),
                Vec3::new(hx * 0.42, 0.12, 0.7),
                tiled,
            );
            for slot in 0..4 {
                let x = (slot as f32 - 1.5) * hx * 0.42;
                lot_box(
                    out,
                    frame,
                    FacadeMaterial::BrutalistBoardConcrete,
                    Vec3::new(x, 6.2, hz * 0.82),
                    Vec3::new(0.34, 0.30, 0.34),
                    tiled,
                );
            }
        }
        ContentKind::PublicToilet => {
            lot_box(
                out,
                frame,
                FacadeMaterial::GraniteRetainingWall,
                Vec3::new(0.0, h * 0.5, 0.0),
                Vec3::new(hx * 0.92, h * 0.5, hz * 0.92),
                tiled,
            );
            lot_box(
                out,
                frame,
                FacadeMaterial::SidewalkPavingBlocks,
                Vec3::new(0.0, h + 0.15, 0.0),
                Vec3::new(hx * 0.98, 0.15, hz * 0.98),
                tiled,
            );
            for side in [1.0_f32, -1.0] {
                lot_box(
                    out,
                    frame,
                    FacadeMaterial::HkMosaicTileTeal,
                    Vec3::new(side * hx * 0.35, 1.05, hz * 0.93),
                    Vec3::new(0.42, 1.05, 0.04),
                    tiled,
                );
            }
            lot_box(
                out,
                frame,
                FacadeMaterial::BrutalistBoardConcrete,
                Vec3::new(hx * 0.55, h + 0.9, -hz * 0.4),
                Vec3::new(0.16, 0.9, 0.16),
                tiled,
            );
        }
        ContentKind::PierPromenade => {
            lot_box(
                out,
                frame,
                FacadeMaterial::SidewalkPavingBlocks,
                Vec3::new(0.0, 0.22, 0.0),
                Vec3::new(hx, 0.22, hz),
                tiled,
            );
            let posts = 12usize;
            for slot in 0..posts {
                let x = (slot as f32 / (posts as f32 - 1.0) - 0.5) * hx * 1.94;
                for side in [1.0_f32, -1.0] {
                    lot_box(
                        out,
                        frame,
                        FacadeMaterial::GraniteRetainingWall,
                        Vec3::new(x, 0.9, side * hz * 0.94),
                        Vec3::new(0.09, 0.7, 0.09),
                        tiled,
                    );
                }
            }
            for slot in 0..2 {
                let x = (slot as f32 - 0.5) * hx * 0.9;
                lot_box(
                    out,
                    frame,
                    FacadeMaterial::TerrazzoPodiumStone,
                    Vec3::new(x, 1.2, 0.0),
                    Vec3::new(0.9, 0.12, hz * 0.36),
                    tiled,
                );
                for side in [1.0_f32, -1.0] {
                    lot_box(
                        out,
                        frame,
                        FacadeMaterial::GraniteRetainingWall,
                        Vec3::new(x + side * 0.8, 0.65, 0.0),
                        Vec3::new(0.08, 0.65, 0.08),
                        tiled,
                    );
                }
            }
        }
    }
}

/// Cheap HLOD massing for a content parcel: one low prism in the atlas.
///
/// Content lots share the chunk budget with the buildings, so they contribute a
/// single prism instead of a full block.
fn paint_hlod_content(lot: &ContentLotSpec, chunk_origin: Vec3, out: &mut MeshBuilder) {
    let frame = lot.frame(chunk_origin);
    let mode = UvMode::Atlas(lot.kind.atlas_tile());
    if lot.kind.is_open_air() {
        // 2-triangle pad: the far field must not read a park or pier as massing.
        push_box(
            out,
            frame.center + Vec3::new(0.0, 0.15, 0.0),
            Vec3::new(frame.half.x, 0.15, frame.half.z),
            Quat::IDENTITY,
            mode,
        );
        return;
    }
    let h = lot.kind.height_m().max(0.6);
    push_prism8(
        out,
        frame.center + Vec3::new(0.0, h * 0.5, 0.0),
        Vec3::new(frame.half.x, h * 0.5, frame.half.z),
        mode,
    );
}

// ---------------------------------------------------------------------------
// Chunk HLOD: one mesh, one atlas, 800..=1500 triangles
// ---------------------------------------------------------------------------

fn paint_hlod_lot(lot: &LotSpec, chunk_origin: Vec3, lot_count: usize, out: &mut MeshBuilder) {
    let frame = LotFrame::new(lot, chunk_origin);
    let tile = lot.archetype.primary_material().atlas_tile();
    let mode = UvMode::Atlas(tile);
    let hx = frame.half.x;
    let hz = frame.half.z;
    let h = frame.half.y;
    let center = frame.center;

    // One chamfered massing prism plus a mechanical crown keeps the HK skyline
    // silhouette at 28 + 12 triangles per parcel.
    push_prism8(
        out,
        center + Vec3::new(0.0, h * 0.5, 0.0),
        Vec3::new(hx, h * 0.5, hz),
        mode,
    );
    push_box(
        out,
        center + Vec3::new(0.0, h + 0.5, 0.0),
        Vec3::new(hx * 0.82, 0.5, hz * 0.82),
        Quat::IDENTITY,
        mode,
    );
    // Street podium and projecting sign fin.
    push_box(
        out,
        center + Vec3::new(0.0, 2.0, 0.0),
        Vec3::new(hx * 1.02, 2.0, hz * 1.02),
        Quat::IDENTITY,
        mode,
    );
    push_box(
        out,
        center + Vec3::new(0.0, 5.5, hz + 0.4),
        Vec3::new(hx * 0.28, 1.4, 0.16),
        Quat::IDENTITY,
        mode,
    );

    // Facade fins restore vertical rhythm without a texture read per building.
    let fins = (10usize.saturating_sub(lot_count)).clamp(2, 6);
    for slot in 0..fins {
        let t = (slot as f32 + 1.0) / (fins as f32 + 1.0);
        let x = (t - 0.5) * hx * 1.5;
        push_box(
            out,
            center + Vec3::new(x, h * 0.55, hz * 0.94),
            Vec3::new(0.12, h * 0.42, 0.12),
            Quat::IDENTITY,
            mode,
        );
    }
}

/// One flat paving plate covering the city envelope minus the authored playable
/// block (which it overlaps by two metres), as a single draw.
///
/// The collision surface sits at `y = 0`; the visual plate is dropped five
/// centimetres so it can never z-fight with the authored Central roads it meets.
/// The chunk HLOD owns a block-scale ground plate too, but that plate is culled
/// inside the high-detail radius - without this mesh the expansion reads as
/// buildings floating over void at street level next to the generated lots.
pub fn build_expansion_ground_mesh() -> CpuMesh {
    let mut out = MeshBuilder::default();
    let paving = UvMode::Atlas(FacadeMaterial::SidewalkPavingBlocks.atlas_tile());
    for (center, half) in crate::city_chunks::geography::city_ground_rects() {
        push_box(
            &mut out,
            center - Vec3::Y * 0.05,
            half,
            Quat::IDENTITY,
            paving,
        );
    }
    out.into_mesh()
}

fn paint_hlod_context(waterfront: bool, out: &mut MeshBuilder) {
    let sidewalk = UvMode::Atlas(FacadeMaterial::SidewalkPavingBlocks.atlas_tile());
    let asphalt = UvMode::Atlas(FacadeMaterial::WetHkAsphalt.atlas_tile());
    let granite = UvMode::Atlas(FacadeMaterial::GraniteRetainingWall.atlas_tile());
    let base = Vec3::new(CITY_CHUNK_SIZE_M * 0.5, 0.0, CITY_CHUNK_SIZE_M * 0.5);
    // One block-scale ground plate + two kerb strips.
    push_box(
        out,
        base + Vec3::new(0.0, 0.12, 0.0),
        Vec3::new(61.0, 0.12, 61.0),
        Quat::IDENTITY,
        sidewalk,
    );
    for sign in [1.0_f32, -1.0] {
        push_box(
            out,
            base + Vec3::new(0.0, 0.28, sign * 54.0),
            Vec3::new(56.0, 0.16, 2.4),
            Quat::IDENTITY,
            asphalt,
        );
    }
    if waterfront {
        push_box(
            out,
            base + Vec3::new(0.0, 0.9, 57.0),
            Vec3::new(58.0, 0.9, 1.1),
            Quat::IDENTITY,
            granite,
        );
        for pier in 0..2 {
            let x = (pier as f32 - 0.5) * 36.0;
            push_box(
                out,
                base + Vec3::new(x, 0.35, 68.0),
                Vec3::new(7.0, 0.35, 14.0),
                Quat::IDENTITY,
                sidewalk,
            );
            push_box(
                out,
                base + Vec3::new(x, 1.2, 68.0),
                Vec3::new(6.6, 0.5, 13.6),
                Quat::IDENTITY,
                asphalt,
            );
        }
    }
    // Street lamps / bollards anchored to the chunk transform.
    for slot in 0..8 {
        let x = (slot as f32 - 3.5) * 14.0;
        push_box(
            out,
            base + Vec3::new(x, 2.8, -58.0),
            Vec3::new(0.11, 2.8, 0.11),
            Quat::IDENTITY,
            granite,
        );
    }
    for slot in 0..4 {
        let z = (slot as f32 - 1.5) * 22.0;
        push_box(
            out,
            base + Vec3::new(-58.0, 0.55, z),
            Vec3::new(0.16, 0.55, 0.16),
            Quat::IDENTITY,
            granite,
        );
    }
}

fn pad_hlod_budget(out: &mut MeshBuilder) {
    let base = Vec3::new(CITY_CHUNK_SIZE_M * 0.5, 0.0, CITY_CHUNK_SIZE_M * 0.5);
    let granite = UvMode::Atlas(FacadeMaterial::GraniteRetainingWall.atlas_tile());
    let mut slot = 0usize;
    while out.tri_count() < HLOD_MIN_TRIS && slot < 96 {
        let ring = slot / 12;
        let along = (slot % 12) as f32 - 5.5;
        let (x, z) = match ring % 4 {
            0 => (along * 9.0, 59.0),
            1 => (along * 9.0, -59.0),
            2 => (59.0, along * 9.0),
            _ => (-59.0, along * 9.0),
        };
        // A waist-high railing post / bollard is a plausible 12-tri filler.
        push_box(
            out,
            base + Vec3::new(x, 0.55, z),
            Vec3::new(0.09, 0.55, 0.09),
            Quat::IDENTITY,
            granite,
        );
        slot += 1;
    }
}

// ---------------------------------------------------------------------------
// Public chunk builder
// ---------------------------------------------------------------------------

/// Builds one chunk's `high_batches` and combined HLOD from building lots only.
pub fn build_chunk_mesh(cx: i16, cz: i16, lots: &[LotSpec], waterfront: bool) -> ChunkMesh {
    build_chunk_mesh_with_content(cx, cz, lots, &[], waterfront)
}

/// Builds one chunk's `high_batches` and combined HLOD, including the
/// non-building content parcels (workstream D2).
pub fn build_chunk_mesh_with_content(
    cx: i16,
    cz: i16,
    lots: &[LotSpec],
    content: &[ContentLotSpec],
    waterfront: bool,
) -> ChunkMesh {
    let chunk_origin = Vec3::new(
        cx as f32 * CITY_CHUNK_SIZE_M,
        0.0,
        cz as f32 * CITY_CHUNK_SIZE_M,
    );
    let mut materials = LotMaterials::new();

    if lots.is_empty() && waterfront {
        paint_waterfront_high(&mut materials);
    }
    for lot in lots {
        paint_high(lot, chunk_origin, &mut materials);
    }
    for lot in content {
        paint_content(lot, chunk_origin, &mut materials);
    }

    let mut hlod = MeshBuilder::default();
    for lot in lots {
        paint_hlod_lot(lot, chunk_origin, lots.len(), &mut hlod);
    }
    for lot in content {
        paint_hlod_content(lot, chunk_origin, &mut hlod);
    }
    paint_hlod_context(waterfront, &mut hlod);
    pad_hlod_budget(&mut hlod);

    let high_batches = materials.into_batches();
    let hlod = hlod.into_mesh();
    let mut min = Vec3::splat(f32::MAX);
    let mut max = Vec3::splat(f32::MIN);
    let mut include = |mesh: &CpuMesh| {
        for vertex in &mesh.verts {
            let p = Vec3::from(vertex.pos);
            min = min.min(p);
            max = max.max(p);
        }
    };
    for batch in &high_batches {
        include(&batch.mesh);
    }
    include(&hlod);
    if min.x > max.x {
        min = Vec3::new(0.0, 0.0, 0.0);
        max = Vec3::new(CITY_CHUNK_SIZE_M, 1.0, CITY_CHUNK_SIZE_M);
    }
    let aabb = Aabb { min, max };

    ChunkMesh {
        cx,
        cz,
        lot_count: lots.len(),
        high_batches,
        hlod,
        aabb,
    }
}

/// The four authored hero chunks, kept byte-identical to `map_hk_cyberpunk`.
pub fn is_hero_chunk(cx: i16, cz: i16) -> bool {
    let min_x = HERO_ENVELOPE_MIN.x;
    let max_x = HERO_ENVELOPE_MAX.x;
    let min_z = HERO_ENVELOPE_MIN.z;
    let max_z = HERO_ENVELOPE_MAX.z;
    let origin_x = cx as f32 * CITY_CHUNK_SIZE_M;
    let origin_z = cz as f32 * CITY_CHUNK_SIZE_M;
    origin_x >= min_x && origin_x < max_x && origin_z >= min_z && origin_z < max_z
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lot(archetype: Archetype, height: f32) -> LotSpec {
        LotSpec {
            id: 0,
            archetype,
            center: Vec2::new(64.0, 64.0),
            size: Vec2::new(22.0, 18.0),
            yaw_rad: 0.0,
            floors: 8,
            height_m: height,
        }
    }

    #[test]
    fn ten_archetypes_are_distinct_and_parse_round_trip() {
        assert_eq!(Archetype::ALL.len(), 10);
        let ids: std::collections::HashSet<_> = Archetype::ALL
            .iter()
            .map(|archetype| archetype.id())
            .collect();
        assert_eq!(ids.len(), 10);
        for archetype in Archetype::ALL {
            assert_eq!(Archetype::parse(archetype.id()), Some(archetype));
            assert!(!archetype.label().is_empty());
        }
        assert_eq!(FacadeMaterial::ALL.len(), 12);
        assert_eq!(
            FacadeMaterial::ALL
                .iter()
                .map(|material| material.id())
                .collect::<Vec<_>>()
                .len(),
            12
        );
    }

    #[test]
    fn every_archetype_emits_a_nontrivial_massing_and_a_budgeted_hlod() {
        for archetype in Archetype::ALL {
            let lots = vec![lot(archetype, 90.0)];
            let mesh = build_chunk_mesh(0, 0, &lots, false);
            assert!(
                !mesh.high_batches.is_empty(),
                "{} has no high batches",
                archetype.id()
            );
            assert!(
                mesh.high_tris() > 40,
                "{} massing is too thin",
                archetype.id()
            );
            assert!(
                (HLOD_MIN_TRIS..=HLOD_MAX_TRIS).contains(&mesh.hlod_tris()),
                "{} HLOD tris {} outside {HLOD_MIN_TRIS}..={HLOD_MAX_TRIS}",
                archetype.id(),
                mesh.hlod_tris()
            );
        }
    }

    #[test]
    fn hero_envelope_resolves_to_the_four_authored_chunks() {
        let hero: Vec<_> = (-2..=2)
            .flat_map(|cx| (-2..=2).map(move |cz| (cx, cz)))
            .filter(|(cx, cz)| is_hero_chunk(*cx, *cz))
            .collect();
        assert_eq!(hero, vec![(-1, -1), (-1, 0), (0, -1), (0, 0)]);
    }

    fn content_lot(kind: ContentKind) -> ContentLotSpec {
        ContentLotSpec {
            id: 100,
            kind,
            center: Vec2::new(64.0, 64.0),
            size: Vec2::new(18.0, 12.0),
            yaw_rad: 0.0,
        }
    }

    #[test]
    fn eight_content_kinds_are_tagged_non_building_with_atlas_tiles() {
        assert_eq!(ContentKind::ALL.len(), 8);
        let ids: std::collections::HashSet<_> =
            ContentKind::ALL.iter().map(|kind| kind.id()).collect();
        assert_eq!(ids.len(), 8, "content kind ids must be unique");
        for kind in ContentKind::ALL {
            assert_eq!(ContentKind::parse(kind.id()), Some(kind));
            assert!(
                !kind.is_building(),
                "{} must not count as a building",
                kind.id()
            );
            assert_eq!(kind.kind_tag(), "facility");
            assert!(!kind.label().is_empty());
            assert!(
                (kind.atlas_tile() as usize) < 16,
                "{} has no atlas cell",
                kind.id()
            );
            assert_eq!(kind.atlas_tile(), kind.primary_material().atlas_tile());
            assert!(kind.height_m() > 0.0);
        }
    }

    #[test]
    fn content_lots_render_at_street_scale_and_stay_inside_the_hlod_budget() {
        for kind in ContentKind::ALL {
            let content = [content_lot(kind)];
            let mesh = build_chunk_mesh_with_content(0, 0, &[], &content, false);
            assert!(
                !mesh.high_batches.is_empty(),
                "{} emits no street geometry",
                kind.id()
            );
            assert!(mesh.high_tris() > 20, "{} massing is too thin", kind.id());
            assert!(
                (HLOD_MIN_TRIS..=HLOD_MAX_TRIS).contains(&mesh.hlod_tris()),
                "{} HLOD tris {} outside {HLOD_MIN_TRIS}..={HLOD_MAX_TRIS}",
                kind.id(),
                mesh.hlod_tris()
            );
            // Content never contributes a solid full-height envelope block.
            let tallest = mesh
                .high_batches
                .iter()
                .flat_map(|batch| batch.mesh.verts.iter())
                .map(|vertex| vertex.pos[1])
                .fold(0.0_f32, f32::max);
            assert!(
                tallest <= kind.height_m() + 3.0,
                "{} reaches {tallest} m",
                kind.id()
            );
        }
    }
}
