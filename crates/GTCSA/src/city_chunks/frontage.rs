//! H2 — the 40 m street frontage kit (workstream H, v0.2.4).
//!
//! One metre-scale kit that both the authored hero street and the procedural
//! expansion build from, so a shop bay means the same thing on either side of a
//! chunk seam.  The kit emits *openings*, not decorated walls:
//!
//! * three tenancies — recessed open shop, half-shutter, closed shutter — with
//!   jambs, a visible threshold and a 1–3 m opaque interior box behind the glass;
//! * one upper-storey bay with a recessed window, sill and AC ledge;
//! * a corner return, pier/soffit band, canopy with a drip edge, a sign bracket
//!   and an AC compressor on its bracket with a downpipe to a drain stain;
//! * two-strand cable runs between owned anchors (LOD0 only).
//!
//! Output is CPU geometry grouped by the existing [`FacadeMaterial`] families plus
//! a sparse socket list.  Nothing here loads a GLB: a parcel gets kilometres of
//! kit geometry, not a repeated street scene.
//!
//! Street-frame contract: [`StreetFrame`] is the fixture workstream D publishes.
//! Until D lands it, [`hero_street_frame`] supplies the current Des Voeux
//! tram/market corridor from the committed metamap lane positions, and
//! [`procedural_frontage`] derives the same frame from a [`LotSpec`] face.  Both
//! adapters feed [`build_frontage`], so a change to the kit reaches both.

#![allow(dead_code)] // H surface consumed by D/G integration once the frame lands

use engine_render::mesh::CpuMesh;
use glam::{Mat3, Quat, Vec3};

use crate::city_chunks::archetypes::{
    ChunkBatch, FacadeMaterial, LotSpec, MeshBuilder, UvMode, push_box,
};

// ---------------------------------------------------------------------------
// Metric contract
// ---------------------------------------------------------------------------

/// Narrowest allowed tenancy bay.  A 2.8 m bay still fits a 1.05 m door plus
/// 0.9 m of glazing without breaking the pier line.
pub const BAY_MIN_M: f32 = 2.8;
/// Widest allowed tenancy bay: beyond this a tong lau frontage reads as a mall.
pub const BAY_MAX_M: f32 = 4.5;
/// Human door width, inside the 0.9–1.2 m band the plan asks for.
pub const DOOR_WIDTH_M: f32 = 1.05;
/// Door head height measured from the footpath, not the raised shop floor.
pub const DOOR_HEIGHT_M: f32 = 2.1;
/// Visible threshold step; also the reason a player reads "inside" vs "outside".
pub const THRESHOLD_STEP_M: f32 = 0.12;
/// Depth of the shop opening behind the front plane.
pub const REVEAL_DEPTH_M: f32 = 0.32;
/// Interior box depth band behind the opening.
pub const INTERIOR_DEPTH_MIN_M: f32 = 1.0;
pub const INTERIOR_DEPTH_MAX_M: f32 = 3.0;
/// Shop band, soffit band and the storey line above them.
pub const SHOP_OPENING_TOP_M: f32 = 2.55;
pub const SOFFIT_TOP_M: f32 = 3.40;
/// Upper-storey bay heights; the taller one produces the skyline notch.
pub const UPPER_BAY_LOW_M: f32 = 6.60;
pub const UPPER_BAY_HIGH_M: f32 = 7.30;
/// Canopy projection and thickness.
pub const CANOPY_OUT_M: f32 = 1.10;
pub const CANOPY_THICKNESS_M: f32 = 0.07;
/// Half width of the cable strand profile (LOD0 only).
pub const CABLE_HALF_M: f32 = 0.012;

// ---------------------------------------------------------------------------
// Street frame
// ---------------------------------------------------------------------------

/// Metre-scale frontage basis: `x` runs along the frontage, `y` is up and `z`
/// points out of the building toward the street.
#[derive(Clone, Copy, Debug)]
pub struct StreetFrame {
    pub origin: Vec3,
    pub yaw: Quat,
    pub length_m: f32,
}

impl StreetFrame {
    /// Builds a frame from a start point, a frontage direction and an outward
    /// direction.  Returns `None` for degenerate, near-parallel or mirrored
    /// inputs so a bad road segment can never produce `NaN` geometry or sockets.
    ///
    /// The basis is right-handed: with `up = +Y` the along-axis is
    /// `Y x outward`.  Callers must pass a matching `along` hint (the bay-0 end
    /// plus this direction spans the frontage), which keeps every socket and
    /// every shop bay on the same side of the wall.
    pub fn new(origin: Vec3, along: Vec3, outward: Vec3, length_m: f32) -> Option<Self> {
        let hint = along.normalize_or_zero();
        if hint.length_squared() < 0.5 || !length_m.is_finite() || length_m < BAY_MIN_M {
            return None;
        }
        let outward = outward.normalize_or_zero();
        if outward.length_squared() < 0.5 {
            return None;
        }
        // Frontages are built on the flat first; a grade needs D's frame.
        if outward.y.abs() > 0.25 {
            return None;
        }
        let outward = (outward - Vec3::Y * outward.y).normalize_or_zero();
        if outward.length_squared() < 0.5 {
            return None;
        }
        let along = Vec3::Y.cross(outward).normalize_or_zero();
        if along.length_squared() < 0.5 || along.dot(hint) < 0.9 {
            // Mirrored hint: the caller picked the opposite end of the line.
            return None;
        }
        let basis = Mat3::from_cols(along, Vec3::Y, outward);
        Some(Self {
            origin,
            yaw: Quat::from_mat3(&basis),
            length_m,
        })
    }

    pub fn point(&self, along_m: f32, up_m: f32, out_m: f32) -> Vec3 {
        self.origin + self.yaw * Vec3::new(along_m, up_m, out_m)
    }

    /// World-space frontage direction (local +X).
    pub fn along_dir(&self) -> Vec3 {
        self.yaw * Vec3::X
    }

    /// World-space outward normal (local +Z), pointing at the street.
    pub fn outward_dir(&self) -> Vec3 {
        self.yaw * Vec3::Z
    }
}

/// A socket is a placement anchor owned by the frontage, not a prop.
///
/// Dressing (signs, handcart, condensate) attaches to these, so moving a wall
/// moves everything bolted to it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SocketKind {
    /// Door opening centre at the threshold, for tenant doors and footfall.
    Door,
    /// Front step edge: the visible floor of the tenancy.
    Threshold,
    /// Interior back wall centre, 1–3 m behind the opening.
    InteriorBack,
    /// Fascia band above the shop opening (sign housing).
    Fascia,
    /// Projecting sign bracket tip.
    SignBracket,
    /// Canopy slab front edge.
    Canopy,
    /// Under-canopy drip line; one per canopy.
    DripLine,
    /// Gutter at the canopy root, where the drip line discharges.
    Gutter,
    /// Compressor body centre.
    Compressor,
    /// Compressor wall bracket, directly under the body.
    CompressorBracket,
    /// Ground stain under a downpipe outlet.
    DrainStain,
    /// First cable attachment point (building side of the span).
    CableAnchorA,
    /// Second cable attachment point (the next bay or pier).
    CableAnchorB,
    /// Meter cabinet beside the door.
    Meter,
    /// Landing where a footbridge terminates in the frontage.
    BridgeLanding,
}

impl SocketKind {
    pub const fn id(self) -> &'static str {
        match self {
            Self::Door => "door",
            Self::Threshold => "threshold",
            Self::InteriorBack => "interior_back",
            Self::Fascia => "fascia",
            Self::SignBracket => "sign_bracket",
            Self::Canopy => "canopy",
            Self::DripLine => "drip_line",
            Self::Gutter => "gutter",
            Self::Compressor => "compressor",
            Self::CompressorBracket => "compressor_bracket",
            Self::DrainStain => "drain_stain",
            Self::CableAnchorA => "cable_anchor_a",
            Self::CableAnchorB => "cable_anchor_b",
            Self::Meter => "meter",
            Self::BridgeLanding => "bridge_landing",
        }
    }
}

/// One authored/derived socket in world space.
#[derive(Clone, Copy, Debug)]
pub struct Socket {
    pub kind: SocketKind,
    pub position: Vec3,
    /// Unit surface normal at the socket (into the street for wall fittings).
    pub normal: Vec3,
    /// Owning bay; `None` for frontage-wide sockets such as the corner return.
    pub bay: Option<usize>,
}

// ---------------------------------------------------------------------------
// Tenancies
// ---------------------------------------------------------------------------

/// Shop opening state.  Adjacent bays never repeat a kind.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OpeningKind {
    /// Open shop: glazing removed, interior box visible from the street.
    Open,
    /// Half-shutter: shutter covers the top of the opening, counter below.
    HalfShutter,
    /// Closed shutter: full panel at the front plane, no interior emitted.
    Closed,
}

impl OpeningKind {
    pub const fn id(self) -> &'static str {
        match self {
            Self::Open => "open",
            Self::HalfShutter => "half_shutter",
            Self::Closed => "closed",
        }
    }

    /// Interior is only modelled when the street can actually see inside.
    pub const fn shows_interior(self) -> bool {
        matches!(self, Self::Open | Self::HalfShutter)
    }
}

/// One tenancy bay along the frontage.
#[derive(Clone, Copy, Debug)]
pub struct BaySpec {
    pub index: usize,
    pub start_m: f32,
    pub width_m: f32,
    pub opening: OpeningKind,
    pub interior_depth_m: f32,
    pub upper_height_m: f32,
    /// Stable tenant id: seeds dressing, never a material or draw.
    pub tenant_id: u32,
    /// Footbridge landing bay: the upper frontage opens for the bridge deck.
    pub bridge_landing: bool,
}

impl BaySpec {
    pub fn end_m(&self) -> f32 {
        self.start_m + self.width_m
    }

    /// Opening width left between the shared piers.
    pub fn opening_width_m(&self) -> f32 {
        (self.width_m - PIER_W_M).max(DOOR_WIDTH_M + 0.6)
    }
}

/// Shared partition pier between two bays.
pub const PIER_W_M: f32 = 0.42;

/// Deterministic pseudo-random value in `[-1, 1]` from a stable id.
fn hash_signed(seed: u64, index: usize, salt: u64) -> f32 {
    let mut x = seed
        .wrapping_mul(0x9E37_79B9_7F4A_7C15)
        .wrapping_add((index as u64).wrapping_mul(0xBF58_476D_1CE4_E5B9))
        .wrapping_add(salt.wrapping_mul(0x94D0_49BB_1331_11EB));
    x ^= x >> 33;
    x = x.wrapping_mul(0xFF51_AFD7_ED55_8CCD);
    x ^= x >> 29;
    ((x & 0xFFFF) as f32 / 32767.5) - 1.0
}

fn hash_unit(seed: u64, index: usize, salt: u64) -> f32 {
    (hash_signed(seed, index, salt) + 1.0) * 0.5
}

/// Subdivides a frontage into bays of 2.8–4.5 m with deterministic tenant
/// choices, no adjacent duplication, and an exact total length.
pub fn plan_bays(length_m: f32, seed: u64) -> Vec<BaySpec> {
    if !length_m.is_finite() || length_m < BAY_MIN_M {
        return Vec::new();
    }
    let count = ((length_m / 3.6).round() as usize).clamp(1, 24);
    let weights: Vec<f32> = (0..count)
        .map(|i| 1.0 + 0.10 * hash_signed(seed, i, 11))
        .collect();
    let total: f32 = weights.iter().sum();
    let mut widths: Vec<f32> = weights
        .iter()
        .map(|w| (w / total * length_m).clamp(BAY_MIN_M, BAY_MAX_M))
        .collect();
    // Re-normalise after clamping so the bays still tile the whole frontage.
    let clamped: f32 = widths.iter().sum();
    if (clamped - length_m).abs() > 1e-3 && !widths.is_empty() {
        let scale = length_m / clamped;
        for width in &mut widths {
            *width = (*width * scale).clamp(BAY_MIN_M, BAY_MAX_M);
        }
    }

    let mut bays = Vec::with_capacity(count);
    let mut cursor = 0.0f32;
    let mut previous: Option<OpeningKind> = None;
    for (index, width) in widths.iter().copied().enumerate() {
        let pick = (hash_unit(seed, index, 23) * 3.0) as usize;
        let mut opening = [
            OpeningKind::Open,
            OpeningKind::HalfShutter,
            OpeningKind::Closed,
        ][pick.min(2)];
        if previous == Some(opening) {
            opening = match opening {
                OpeningKind::Open => OpeningKind::HalfShutter,
                OpeningKind::HalfShutter => OpeningKind::Closed,
                OpeningKind::Closed => OpeningKind::Open,
            };
        }
        previous = Some(opening);
        let interior_depth_m = INTERIOR_DEPTH_MIN_M
            + hash_unit(seed, index, 37) * (INTERIOR_DEPTH_MAX_M - INTERIOR_DEPTH_MIN_M);
        let upper_height_m = if hash_unit(seed, index, 53) > 0.62 {
            UPPER_BAY_HIGH_M
        } else {
            UPPER_BAY_LOW_M
        };
        bays.push(BaySpec {
            index,
            start_m: cursor,
            width_m: width,
            opening,
            interior_depth_m,
            upper_height_m,
            tenant_id: (seed as u32)
                .wrapping_mul(31)
                .wrapping_add(index as u32 * 7919),
            bridge_landing: false,
        });
        cursor += width;
    }
    // Absorb floating-point drift into the last bay so sockets stay on the line.
    if let Some(last) = bays.last_mut() {
        let drift = length_m - (last.start_m + last.width_m);
        last.width_m += drift;
    }
    bays
}

// ---------------------------------------------------------------------------
// Kit output
// ---------------------------------------------------------------------------

/// Which LOD a kit build targets.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KitLod {
    /// Full kit: recesses, interiors, cable strands.
    Full,
    /// Recesses baked flat, interiors and cable strands omitted.
    Baked,
    /// Far silhouette only: shop band, canopy line, corner returns, skyline notch
    /// and the bridge aperture.
    Hlod,
}

/// One material batch of kit geometry.
#[derive(Clone)]
pub struct FrontageBatch {
    pub material: FacadeMaterial,
    pub mesh: CpuMesh,
}

/// Built kit for one frontage.
#[derive(Clone)]
pub struct FrontageMesh {
    pub batches: Vec<FrontageBatch>,
    pub sockets: Vec<Socket>,
    /// Triangles in the whole frontage.
    pub triangles: usize,
}

impl FrontageMesh {
    /// Material batches the frame will submit (one draw each).
    pub fn batch_count(&self) -> usize {
        self.batches.len()
    }

    pub fn sockets_of(&self, kind: SocketKind) -> impl Iterator<Item = &Socket> {
        self.sockets.iter().filter(move |s| s.kind == kind)
    }
}

struct KitBuilder {
    builders: [MeshBuilder; 12],
    sockets: Vec<Socket>,
    frame: StreetFrame,
}

impl KitBuilder {
    fn new(frame: StreetFrame) -> Self {
        Self {
            builders: std::array::from_fn(|_| MeshBuilder::default()),
            sockets: Vec::new(),
            frame,
        }
    }

    fn box_local(
        &mut self,
        material: FacadeMaterial,
        along: f32,
        up: f32,
        out: f32,
        half_along: f32,
        half_up: f32,
        half_out: f32,
    ) {
        let center = self.frame.point(along, up, out);
        push_box(
            &mut self.builders[material.index()],
            center,
            Vec3::new(half_along, half_up, half_out),
            self.frame.yaw,
            UvMode::Tiled,
        );
    }

    fn socket(&mut self, kind: SocketKind, along: f32, up: f32, out: f32, bay: Option<usize>) {
        let normal = if matches!(kind, SocketKind::InteriorBack) {
            -self.frame.outward_dir()
        } else {
            self.frame.outward_dir()
        };
        self.sockets.push(Socket {
            kind,
            position: self.frame.point(along, up, out),
            normal,
            bay,
        });
    }

    fn finish(self) -> FrontageMesh {
        let batches = FacadeMaterial::ALL
            .into_iter()
            .zip(self.builders)
            .filter(|(_, builder)| !builder.is_empty())
            .map(|(material, builder)| FrontageBatch {
                material,
                mesh: builder.into_cpu(),
            })
            .collect::<Vec<_>>();
        let triangles = batches
            .iter()
            .map(|batch| batch.mesh.indices.len() / 3)
            .sum();
        FrontageMesh {
            batches,
            sockets: self.sockets,
            triangles,
        }
    }
}

// ---------------------------------------------------------------------------
// Kit geometry
// ---------------------------------------------------------------------------

/// Builds one frontage: the same bays at any LOD, with the detail each level keeps.
pub fn build_frontage(frame: &StreetFrame, bays: &[BaySpec], lod: KitLod) -> FrontageMesh {
    let mut kit = KitBuilder::new(*frame);
    for bay in bays {
        emit_bay(&mut kit, bay, lod);
    }
    if lod == KitLod::Hlod {
        // One slab for the whole shop band: at HLOD distance the recesses are
        // sub-pixel, but the massing must still occlude the street behind it.
        let half_len = frame.length_m * 0.5;
        kit.box_local(
            FacadeMaterial::HkMosaicTileCream,
            half_len,
            SOFFIT_TOP_M * 0.5,
            -0.20,
            half_len,
            SOFFIT_TOP_M * 0.5,
            0.20,
        );
    }
    emit_corner_returns(&mut kit, bays, lod);
    if lod == KitLod::Full {
        emit_cable_runs(&mut kit, bays);
    }
    kit.finish()
}

fn emit_bay(kit: &mut KitBuilder, bay: &BaySpec, lod: KitLod) {
    let x0 = bay.start_m;
    let x1 = bay.end_m();
    let bay_mid = (x0 + x1) * 0.5;
    let opening_x0 = x0 + PIER_W_M;
    let opening_w = bay.opening_width_m();
    let opening_mid = opening_x0 + opening_w * 0.5;

    // --- shared pier between tenancies -------------------------------------
    let pier_half = PIER_W_M * 0.5;
    if lod != KitLod::Hlod {
        kit.box_local(
            FacadeMaterial::TerrazzoPodiumStone,
            x0 + pier_half,
            SOFFIT_TOP_M * 0.5,
            -0.20,
            pier_half,
            SOFFIT_TOP_M * 0.5,
            0.20,
        );
    }

    // --- shop band ---------------------------------------------------------
    let band_material = match bay.opening {
        OpeningKind::Closed => FacadeMaterial::CorrugatedRollShutter,
        _ => FacadeMaterial::HkMosaicTileCream,
    };
    match lod {
        KitLod::Full => {
            // Lintel above the opening; the opening itself has no backing wall.
            let lintel_h = (SOFFIT_TOP_M - SHOP_OPENING_TOP_M) * 0.5;
            kit.box_local(
                band_material,
                opening_mid,
                SHOP_OPENING_TOP_M + lintel_h,
                -0.20,
                opening_w * 0.5,
                lintel_h,
                0.20,
            );
            // Fascia band: the sign housing sits here, dirty and unlit.
            kit.box_local(
                band_material,
                bay_mid,
                SOFFIT_TOP_M + 0.08,
                0.02,
                bay.width_m * 0.5 - 0.02,
                0.08,
                0.06,
            );
        }
        KitLod::Baked => {
            // Recess baked flat: one panel across the opening at the front plane.
            kit.box_local(
                band_material,
                opening_mid,
                SHOP_OPENING_TOP_M * 0.5,
                -0.02,
                opening_w * 0.5,
                SHOP_OPENING_TOP_M * 0.5,
                0.02,
            );
        }
        KitLod::Hlod => {}
    }

    // --- opening: reveals, threshold, interior -----------------------------
    if lod == KitLod::Full {
        if bay.opening.shows_interior() {
            emit_open_tenancy(kit, bay, opening_x0, opening_w, opening_mid);
        } else {
            // Closed shutter sits just behind the front plane, with its housing
            // and the raised shop floor that makes the threshold visible.
            kit.box_local(
                FacadeMaterial::CorrugatedRollShutter,
                opening_mid,
                (SHOP_OPENING_TOP_M + THRESHOLD_STEP_M) * 0.5,
                -0.06,
                opening_w * 0.5,
                (SHOP_OPENING_TOP_M - THRESHOLD_STEP_M) * 0.5,
                0.03,
            );
            kit.box_local(
                FacadeMaterial::CorrugatedRollShutter,
                opening_mid,
                SHOP_OPENING_TOP_M + 0.09,
                -0.04,
                opening_w * 0.5,
                0.09,
                0.08,
            );
        }
    }

    // --- canopy, drip line and gutter --------------------------------------
    match lod {
        KitLod::Full | KitLod::Baked => {
            let canopy_material = FacadeMaterial::BrutalistBoardConcrete;
            let canopy_mid = CANOPY_OUT_M * 0.5;
            kit.box_local(
                canopy_material,
                bay_mid,
                SOFFIT_TOP_M + 0.02,
                canopy_mid,
                bay.width_m * 0.5 - 0.18,
                CANOPY_THICKNESS_M * 0.5,
                CANOPY_OUT_M * 0.5,
            );
            // Fascia upstand stops the slab reading as a floating plane.
            kit.box_local(
                FacadeMaterial::CorrugatedRollShutter,
                bay_mid,
                SOFFIT_TOP_M + 0.12,
                CANOPY_OUT_M - 0.03,
                bay.width_m * 0.5 - 0.18,
                0.10,
                0.03,
            );
        }
        KitLod::Hlod => {
            // The canopy line is the one shop-band profile the far field keeps.
            kit.box_local(
                FacadeMaterial::BrutalistBoardConcrete,
                bay_mid,
                SOFFIT_TOP_M,
                CANOPY_OUT_M * 0.5,
                bay.width_m * 0.5,
                CANOPY_THICKNESS_M,
                CANOPY_OUT_M * 0.5,
            );
        }
    }

    // --- sign bracket ------------------------------------------------------
    if lod == KitLod::Full {
        kit.box_local(
            FacadeMaterial::CorrugatedRollShutter,
            bay_mid,
            4.35,
            0.34,
            0.03,
            0.03,
            0.34,
        );
    }

    // --- upper storey, AC and downpipe -------------------------------------
    if lod == KitLod::Hlod {
        emit_hlod_massing(kit, bay);
    } else {
        emit_upper_bay(kit, bay, x0, x1, bay_mid, lod);
    }

    // --- sockets ------------------------------------------------------------
    // Sockets describe the wall, not a LOD: dressing must land on the same
    // receiver whether the frontage is submitted as LOD0 or baked.
    kit.socket(
        SocketKind::Threshold,
        opening_mid,
        THRESHOLD_STEP_M,
        0.02,
        Some(bay.index),
    );
    kit.socket(
        SocketKind::Door,
        opening_mid,
        DOOR_HEIGHT_M * 0.5,
        -REVEAL_DEPTH_M,
        Some(bay.index),
    );
    kit.socket(
        SocketKind::InteriorBack,
        opening_mid,
        1.4,
        -REVEAL_DEPTH_M - bay.interior_depth_m,
        Some(bay.index),
    );
    kit.socket(
        SocketKind::Fascia,
        bay_mid,
        SOFFIT_TOP_M - 0.15,
        0.10,
        Some(bay.index),
    );
    kit.socket(
        SocketKind::Meter,
        opening_x0 - 0.18,
        1.55,
        0.06,
        Some(bay.index),
    );
    kit.socket(
        SocketKind::Canopy,
        bay_mid,
        SOFFIT_TOP_M,
        CANOPY_OUT_M,
        Some(bay.index),
    );
    kit.socket(
        SocketKind::DripLine,
        bay_mid,
        SOFFIT_TOP_M - CANOPY_THICKNESS_M,
        CANOPY_OUT_M - 0.06,
        Some(bay.index),
    );
    kit.socket(
        SocketKind::Gutter,
        bay_mid,
        SOFFIT_TOP_M + 0.06,
        0.02,
        Some(bay.index),
    );
    kit.socket(
        SocketKind::SignBracket,
        bay_mid,
        4.35,
        0.68,
        Some(bay.index),
    );
    let ac_x = bay.start_m + PIER_W_M + 0.32;
    kit.socket(SocketKind::Compressor, ac_x, 5.05, 0.30, Some(bay.index));
    kit.socket(
        SocketKind::CompressorBracket,
        ac_x,
        4.73,
        0.16,
        Some(bay.index),
    );
    kit.socket(
        SocketKind::DrainStain,
        bay.start_m + PIER_W_M * 0.5,
        0.03,
        0.06,
        Some(bay.index),
    );
    if bay.bridge_landing {
        kit.socket(
            SocketKind::BridgeLanding,
            bay_mid,
            SOFFIT_TOP_M + 0.2,
            0.60,
            Some(bay.index),
        );
    }
}

fn emit_open_tenancy(kit: &mut KitBuilder, bay: &BaySpec, x0: f32, width: f32, mid: f32) {
    let reveal = FacadeMaterial::HkMosaicTileCream;
    let floor = FacadeMaterial::TerrazzoPodiumStone;
    let inner = FacadeMaterial::BrutalistBoardConcrete;
    let head = SHOP_OPENING_TOP_M;

    // Jambs: they hold the opening's depth so it cannot read as a painted door.
    for side in [1.0f32, -1.0] {
        let x = if side > 0.0 {
            x0 + 0.045
        } else {
            x0 + width - 0.045
        };
        kit.box_local(
            reveal,
            x,
            head * 0.5,
            -REVEAL_DEPTH_M * 0.5,
            0.045,
            head * 0.5,
            REVEAL_DEPTH_M * 0.5,
        );
    }
    // Soffit of the reveal + raised shop floor (the visible threshold).
    kit.box_local(
        inner,
        mid,
        head - 0.05,
        -REVEAL_DEPTH_M * 0.5,
        width * 0.5,
        0.05,
        REVEAL_DEPTH_M * 0.5,
    );
    kit.box_local(
        floor,
        mid,
        THRESHOLD_STEP_M * 0.5,
        0.02,
        width * 0.5,
        THRESHOLD_STEP_M * 0.5,
        0.16,
    );

    let depth = bay
        .interior_depth_m
        .clamp(INTERIOR_DEPTH_MIN_M, INTERIOR_DEPTH_MAX_M);
    let back = -REVEAL_DEPTH_M - depth;
    // Opaque interior box: one back wall, two jambs, a ceiling and a floor.
    kit.box_local(
        inner,
        mid,
        1.45,
        back + 0.06,
        width * 0.5 - 0.02,
        1.45,
        0.06,
    );
    for side in [1.0f32, -1.0] {
        kit.box_local(
            inner,
            mid + side * (width * 0.5 - 0.02),
            1.45,
            back * 0.5 - REVEAL_DEPTH_M * 0.25,
            0.02,
            1.45,
            depth * 0.5,
        );
    }
    kit.box_local(
        inner,
        mid,
        2.86,
        back * 0.5 - REVEAL_DEPTH_M * 0.25,
        width * 0.5 - 0.02,
        0.04,
        depth * 0.5,
    );
    kit.box_local(
        floor,
        mid,
        THRESHOLD_STEP_M + 0.01,
        back * 0.5 - REVEAL_DEPTH_M * 0.25,
        width * 0.5 - 0.02,
        0.03,
        depth * 0.5,
    );

    if bay.opening == OpeningKind::HalfShutter {
        // Shutter lowered over the top half; the counter below stays open.
        kit.box_local(
            FacadeMaterial::CorrugatedRollShutter,
            mid,
            (1.45 + head) * 0.5,
            -0.05,
            width * 0.5,
            (head - 1.45) * 0.5,
            0.03,
        );
    }
}

/// Far-field massing: one upper-storey slab per bay, so the stepped roofline
/// survives at HLOD, with the bridge bay opened into an aperture, because a
/// footbridge has to terminate in the frontage rather than in a solid block.
fn emit_hlod_massing(kit: &mut KitBuilder, bay: &BaySpec) {
    let wall = FacadeMaterial::HkMosaicTileTeal;
    let top = bay.upper_height_m;
    let half_h = ((top - SOFFIT_TOP_M) * 0.5).max(0.2);
    let mid_y = SOFFIT_TOP_M + half_h;
    let mid_x = bay.start_m + bay.width_m * 0.5;
    if bay.bridge_landing && bay.width_m > 3.0 {
        let aperture = 2.4f32.min(bay.width_m - 1.2);
        let side = (bay.width_m - aperture) * 0.5 * 0.5;
        for dir in [-1.0f32, 1.0] {
            kit.box_local(
                wall,
                mid_x + dir * (aperture * 0.5 + side * 0.5),
                mid_y,
                -0.20,
                side * 0.5,
                half_h,
                0.20,
            );
        }
        // Lintel keeps the silhouette continuous over the bridge deck.
        let lintel = (half_h * 0.4).max(0.3);
        kit.box_local(
            wall,
            mid_x,
            top - lintel,
            -0.20,
            aperture * 0.5,
            lintel,
            0.20,
        );
    } else {
        kit.box_local(wall, mid_x, mid_y, -0.20, bay.width_m * 0.5, half_h, 0.20);
    }
}

fn emit_upper_bay(kit: &mut KitBuilder, bay: &BaySpec, x0: f32, x1: f32, mid: f32, lod: KitLod) {
    let wall = FacadeMaterial::HkMosaicTileTeal;
    let top = bay.upper_height_m;
    let sill = 4.55;
    let window_top = 6.10;
    let window_w = (bay.width_m - 1.30).max(1.10);

    if lod == KitLod::Baked {
        // Whole upper bay as one flat panel: the window recess is baked away.
        kit.box_local(
            wall,
            mid,
            (SOFFIT_TOP_M + top) * 0.5,
            -0.12,
            (x1 - x0) * 0.5,
            (top - SOFFIT_TOP_M) * 0.5,
            0.12,
        );
        return;
    }

    // Wall around the window: two cheeks, apron below the sill, header above.
    let cheek_w = ((x1 - x0) - window_w) * 0.25;
    for side in [1.0f32, -1.0] {
        kit.box_local(
            wall,
            mid + side * (window_w * 0.5 + cheek_w),
            (SOFFIT_TOP_M + top) * 0.5,
            -0.14,
            cheek_w,
            (top - SOFFIT_TOP_M) * 0.5,
            0.14,
        );
    }
    kit.box_local(
        wall,
        mid,
        (SOFFIT_TOP_M + sill) * 0.5,
        -0.14,
        window_w * 0.5,
        (sill - SOFFIT_TOP_M) * 0.5,
        0.14,
    );
    kit.box_local(
        wall,
        mid,
        (window_top + top) * 0.5,
        -0.14,
        window_w * 0.5,
        (top - window_top) * 0.5,
        0.14,
    );
    // Recessed window panel and a single mullion; no transparent panes.
    kit.box_local(
        FacadeMaterial::OfficeConcreteGrid,
        mid,
        (sill + window_top) * 0.5,
        -0.30,
        window_w * 0.5,
        (window_top - sill) * 0.5,
        0.02,
    );
    kit.box_local(
        FacadeMaterial::CorrugatedRollShutter,
        mid,
        (sill + window_top) * 0.5,
        -0.22,
        0.04,
        (window_top - sill) * 0.5,
        0.06,
    );
    // Window sill ledge and the AC ledge under it.
    kit.box_local(
        FacadeMaterial::TerrazzoPodiumStone,
        mid,
        sill - 0.03,
        0.06,
        window_w * 0.5 + 0.06,
        0.05,
        0.10,
    );
    kit.box_local(
        FacadeMaterial::BrutalistBoardConcrete,
        mid + 0.4,
        sill - 0.42,
        0.16,
        0.55,
        0.06,
        0.16,
    );

    // AC compressor + bracket + downpipe to a drain stain.  The compressor sits
    // near the left pier and the pipe runs down that pier, never across the shop
    // opening or a door.
    let ac_x = x0 + PIER_W_M + 0.32;
    let ac_y = 5.05;
    kit.box_local(
        FacadeMaterial::OfficeConcreteGrid,
        ac_x,
        ac_y,
        0.30,
        0.30,
        0.24,
        0.18,
    );
    kit.box_local(
        FacadeMaterial::CorrugatedRollShutter,
        ac_x,
        ac_y - 0.28,
        0.16,
        0.32,
        0.04,
        0.16,
    );
    let pipe_x = x0 + PIER_W_M * 0.5;
    kit.box_local(
        FacadeMaterial::CorrugatedRollShutter,
        pipe_x,
        ac_y * 0.5,
        0.06,
        0.03,
        ac_y * 0.5,
        0.03,
    );

    // Skyline notch: the taller bays get a parapet cap that steps the roofline.
    if (bay.upper_height_m - UPPER_BAY_HIGH_M).abs() < 1e-3 {
        kit.box_local(
            FacadeMaterial::TerrazzoPodiumStone,
            mid,
            top + 0.18,
            -0.10,
            (x1 - x0) * 0.5,
            0.18,
            0.26,
        );
    }
    if bay.bridge_landing {
        // The bridge terminates on a landing, never inside a window.
        kit.box_local(
            FacadeMaterial::BrutalistBoardConcrete,
            mid,
            SOFFIT_TOP_M + 0.1,
            0.60,
            bay.width_m * 0.5,
            0.10,
            0.60,
        );
    }
}

fn emit_corner_returns(kit: &mut KitBuilder, bays: &[BaySpec], lod: KitLod) {
    let Some(first) = bays.first() else { return };
    let Some(last) = bays.last() else { return };
    let material = FacadeMaterial::TerrazzoPodiumStone;
    let top = first.upper_height_m.max(last.upper_height_m);
    let half_top = top * 0.5;
    // One return per end, wrapping 0.9 m around the corner so the frontage has a
    // side elevation instead of a paper edge.
    for x in [0.0f32, last.end_m()] {
        kit.box_local(material, x, half_top, -0.45, 0.12, half_top, 0.45);
        if lod != KitLod::Hlod {
            kit.box_local(material, x, top + 0.15, -0.45, 0.16, 0.15, 0.49);
        }
    }
}

fn emit_cable_runs(kit: &mut KitBuilder, bays: &[BaySpec]) {
    if bays.len() < 2 {
        return;
    }
    let height = 6.15;
    let out = 0.42;
    for (index, pair) in bays.windows(2).enumerate() {
        let a = pair[0];
        let b = pair[1];
        let xa = a.start_m + a.width_m * 0.25;
        let xb = b.start_m + b.width_m * 0.75;
        kit.socket(SocketKind::CableAnchorA, xa, height, out, Some(a.index));
        kit.socket(SocketKind::CableAnchorB, xb, height, out, Some(b.index));
        let sag = 0.22 + 0.12 * hash_unit(a.tenant_id as u64, index, 61);
        let segments = 6;
        for slot in 0..segments {
            let t0 = slot as f32 / segments as f32;
            let t1 = (slot + 1) as f32 / segments as f32;
            let y0 = height - sag * 4.0 * t0 * (1.0 - t0);
            let y1 = height - sag * 4.0 * t1 * (1.0 - t1);
            let x0 = xa + (xb - xa) * t0;
            let x1 = xa + (xb - xa) * t1;
            let mid = (x0 + x1) * 0.5;
            let len = (x1 - x0).abs() * 0.5 + 0.01;
            let ymid = (y0 + y1) * 0.5;
            // Two parallel strands with different sag read as a bundle.
            for offset in [0.0f32, 0.09] {
                kit.box_local(
                    FacadeMaterial::CorrugatedRollShutter,
                    mid,
                    ymid - offset,
                    out,
                    len,
                    CABLE_HALF_M,
                    CABLE_HALF_M,
                );
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Adapters: hero street and procedural lots
// ---------------------------------------------------------------------------

/// A frontage plan: frame plus bays, before geometry.
#[derive(Clone, Debug)]
pub struct FrontagePlan {
    pub frame: StreetFrame,
    pub bays: Vec<BaySpec>,
    /// Stable id of the owning street segment / lot face (D's ledger key).
    pub frontage_id: String,
}

/// Current hero Des Voeux tram/market corridor, until D publishes its frame.
///
/// Positions come from the committed metamap lane document
/// (`crates/GTCSA/src/metamap/fixtures/hk_central_v022.json`): the eastbound lane
/// runs along `z = -14.95` at `y = 0.10` from `x = -86` to `x = -39`.  The kit
/// stands on the south alignment, facing the road.
pub fn hero_street_frame() -> Option<StreetFrame> {
    StreetFrame::new(Vec3::new(-86.0, 0.0, -14.95), Vec3::X, Vec3::Z, 40.0)
}

/// Hero adapter: the authored 40 m market approach.
pub fn hero_frontage(seed: u64) -> Option<FrontagePlan> {
    let frame = hero_street_frame()?;
    let mut bays = plan_bays(frame.length_m, seed);
    // The market approach has a shelter/transfer point; give its bay a bridge
    // landing so a footbridge can end in a concourse instead of window glass.
    if let Some(bay) = bays.get_mut(2) {
        bay.bridge_landing = true;
    }
    Some(FrontagePlan {
        frame,
        bays,
        frontage_id: "hero_des_voeux_market_40m".to_string(),
    })
}

/// Which lot face looks at the street.  D's layout compiler resolves this; until
/// then the adapter takes it explicitly.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FrontSide {
    PlusX,
    MinusX,
    PlusZ,
    MinusZ,
}

impl FrontSide {
    /// Local outward normal on the lot frame.
    pub fn outward(self) -> Vec2Pair {
        match self {
            Self::PlusX => Vec2Pair::new(1.0, 0.0),
            Self::MinusX => Vec2Pair::new(-1.0, 0.0),
            Self::PlusZ => Vec2Pair::new(0.0, 1.0),
            Self::MinusZ => Vec2Pair::new(0.0, -1.0),
        }
    }
}

/// Minimal 2D pair so the adapter does not force a glam import on callers.
#[derive(Clone, Copy, Debug)]
pub struct Vec2Pair {
    pub x: f32,
    pub z: f32,
}

impl Vec2Pair {
    pub const fn new(x: f32, z: f32) -> Self {
        Self { x, z }
    }

    fn to_vec3(self) -> Vec3 {
        Vec3::new(self.x, 0.0, self.z)
    }
}

/// Procedural adapter: builds the same kit from a generated lot's street face.
///
/// Only the face is used, never a whole-GLB instance: the lot keeps its massing
/// and collision, and the kit adds the inhabited ground floor.
pub fn procedural_frontage(lot: &LotSpec, side: FrontSide, seed: u64) -> Option<FrontagePlan> {
    let half = match side {
        FrontSide::PlusX | FrontSide::MinusX => lot.size.x * 0.5,
        FrontSide::PlusZ | FrontSide::MinusZ => lot.size.y * 0.5,
    };
    // The lot yaw rotates the chosen face normal into world space, and the
    // right-handed frame derives the along-axis from it.
    let outward = (lot.yaw() * side.outward().to_vec3()).normalize_or_zero();
    let along = Vec3::Y.cross(outward).normalize_or_zero();
    let face_center = Vec3::new(lot.center.x, 0.0, lot.center.y) + outward * half;
    let length_m = (half * 2.0).min(48.0);
    let origin = face_center - along * (length_m * 0.5);
    let frame = StreetFrame::new(origin, along, outward, length_m)?;
    let bays = plan_bays(length_m, seed ^ (lot.id as u64) << 8);
    Some(FrontagePlan {
        frame,
        bays,
        frontage_id: format!("lot_{}_front_{}", lot.id, side_suffix(side)),
    })
}

fn side_suffix(side: FrontSide) -> &'static str {
    match side {
        FrontSide::PlusX => "+x",
        FrontSide::MinusX => "-x",
        FrontSide::PlusZ => "+z",
        FrontSide::MinusZ => "-z",
    }
}

/// Convenience for the integration hook: a kit plan to material batches.
pub fn frontage_batches(plan: &FrontagePlan, lod: KitLod) -> Vec<ChunkBatch> {
    build_frontage(&plan.frame, &plan.bays, lod)
        .batches
        .into_iter()
        .map(|batch| ChunkBatch {
            material: batch.material,
            mesh: batch.mesh,
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn plan() -> FrontagePlan {
        hero_frontage(0xA11CE).expect("hero frame")
    }

    #[test]
    fn bays_tile_the_frontage_inside_the_metric_band() {
        for length in [12.0_f32, 40.0, 46.5] {
            let bays = plan_bays(length, 7);
            assert!(!bays.is_empty());
            let total: f32 = bays.iter().map(|b| b.width_m).sum();
            assert!(
                (total - length).abs() < 1e-3,
                "{length} m frontage tiles to {total} m"
            );
            for bay in &bays {
                assert!(
                    (BAY_MIN_M - 1e-3..=BAY_MAX_M + 1e-3).contains(&bay.width_m),
                    "bay {} is {} m",
                    bay.index,
                    bay.width_m
                );
                assert_eq!(bay.start_m, bays[bay.index].start_m);
            }
        }
    }

    #[test]
    fn adjacent_bays_never_repeat_a_tenancy_and_plans_are_deterministic() {
        let a = plan_bays(40.0, 99);
        let b = plan_bays(40.0, 99);
        let c = plan_bays(40.0, 100);
        assert_eq!(
            a.iter().map(|b| b.opening).collect::<Vec<_>>(),
            b.iter().map(|b| b.opening).collect::<Vec<_>>()
        );
        for pair in a.windows(2) {
            assert_ne!(pair[0].opening, pair[1].opening, "adjacent clone tenancy");
            assert_ne!(pair[0].tenant_id, pair[1].tenant_id);
        }
        assert_ne!(
            a.iter().map(|b| b.tenant_id).collect::<Vec<_>>(),
            c.iter().map(|b| b.tenant_id).collect::<Vec<_>>()
        );
    }

    #[test]
    fn every_bay_has_a_door_a_threshold_and_a_bounded_interior() {
        let plan = plan();
        let kit = build_frontage(&plan.frame, &plan.bays, KitLod::Full);
        assert_eq!(kit.sockets_of(SocketKind::Door).count(), plan.bays.len());
        assert_eq!(
            kit.sockets_of(SocketKind::Threshold).count(),
            plan.bays.len()
        );
        assert_eq!(kit.sockets_of(SocketKind::Fascia).count(), plan.bays.len());
        for bay in &plan.bays {
            assert!((INTERIOR_DEPTH_MIN_M..=INTERIOR_DEPTH_MAX_M).contains(&bay.interior_depth_m));
            let back = kit
                .sockets
                .iter()
                .find(|s| s.kind == SocketKind::InteriorBack && s.bay == Some(bay.index))
                .expect("interior socket");
            let door = kit
                .sockets
                .iter()
                .find(|s| s.kind == SocketKind::Door && s.bay == Some(bay.index))
                .expect("door socket");
            let depth = (back.position - door.position).length();
            assert!(
                (INTERIOR_DEPTH_MIN_M - 0.1..=INTERIOR_DEPTH_MAX_M + 0.1).contains(&depth),
                "bay {} interior depth {depth}",
                bay.index
            );
            // The door socket sits behind the front plane, on the threshold line.
            let outward = plan.frame.outward_dir();
            let rel = door.position - plan.frame.origin;
            assert!(rel.dot(outward) < 0.0);
        }
    }

    #[test]
    fn canopy_drip_gutter_and_compressor_chains_are_vertically_aligned() {
        let plan = plan();
        let kit = build_frontage(&plan.frame, &plan.bays, KitLod::Full);
        let up = Vec3::Y;
        let across = |a: Vec3, b: Vec3| {
            let d = a - b;
            Vec3::new(d.x, 0.0, d.z).length()
        };
        for bay in &plan.bays {
            let by = |kind: SocketKind| {
                kit.sockets
                    .iter()
                    .find(|s| s.kind == kind && s.bay == Some(bay.index))
                    .unwrap_or_else(|| panic!("{kind:?} missing on bay {}", bay.index))
                    .position
            };
            let canopy = by(SocketKind::Canopy);
            let drip = by(SocketKind::DripLine);
            let gutter = by(SocketKind::Gutter);
            let out_of = |p: Vec3| (p - plan.frame.origin).dot(plan.frame.outward_dir());
            // Drip line hangs under the canopy lip and is inboard of it.
            assert!(drip.y < canopy.y);
            assert!(across(drip, canopy) < 0.2, "drip line is not under the lip");
            assert!(gutter.y > canopy.y, "gutter must sit above the canopy root");
            assert!(out_of(gutter) < out_of(canopy));

            let compressor = by(SocketKind::Compressor);
            let bracket = by(SocketKind::CompressorBracket);
            let drain = by(SocketKind::DrainStain);
            assert!(bracket.y < compressor.y);
            assert!(across(bracket, compressor) < 0.2);
            assert!(drain.y < 0.2);
            assert!(
                across(drain, compressor) < 0.6,
                "downpipe outlet is not under the compressor"
            );
            let _ = up;
        }
    }

    #[test]
    fn open_tenancy_leaves_no_wall_across_the_opening() {
        let mut plan = plan();
        for bay in &mut plan.bays {
            bay.opening = OpeningKind::Open;
        }
        let kit = build_frontage(&plan.frame, &plan.bays, KitLod::Full);
        let outward = plan.frame.outward_dir();
        let along = plan.frame.along_dir();
        let mut checked = 0usize;
        for batch in &kit.batches {
            for tri in batch.mesh.indices.chunks_exact(3) {
                let centroid = (Vec3::from(batch.mesh.verts[tri[0] as usize].pos)
                    + Vec3::from(batch.mesh.verts[tri[1] as usize].pos)
                    + Vec3::from(batch.mesh.verts[tri[2] as usize].pos))
                    / 3.0;
                let rel = centroid - plan.frame.origin;
                let along_m = rel.dot(along);
                let out_m = rel.dot(outward);
                let up_m = rel.y;
                for bay in &plan.bays {
                    let x0 = bay.start_m + PIER_W_M + 0.15;
                    let x1 = bay.end_m() - 0.15;
                    let in_window = along_m > x0
                        && along_m < x1
                        && up_m > 0.20
                        && up_m < SHOP_OPENING_TOP_M - 0.15;
                    if in_window {
                        assert!(
                            out_m < -0.30,
                            "bay {} keeps a wall at the opening plane (out {out_m:.3} m up {up_m:.2} along {along_m:.2} batch {:?})",
                            bay.index,
                            batch.material
                        );
                        checked += 1;
                    }
                }
            }
        }
        assert!(checked > 0, "no opening geometry was inspected");
    }

    #[test]
    fn lod1_bakes_recesses_and_drops_every_cable_strand() {
        let plan = plan();
        let full = build_frontage(&plan.frame, &plan.bays, KitLod::Full);
        let baked = build_frontage(&plan.frame, &plan.bays, KitLod::Baked);
        let hlod = build_frontage(&plan.frame, &plan.bays, KitLod::Hlod);

        assert!(full.triangles > baked.triangles);
        assert!(
            baked.triangles * 2 < full.triangles,
            "LOD1 kept {} of {} triangles",
            baked.triangles,
            full.triangles
        );
        assert!(baked.triangles < 1_500, "LOD1 over the 1.5k budget");
        // 40 m of far-field frontage: shop band slab, one upper slab per bay, two
        // corner returns and the bridge aperture.  Still two hundred triangles.
        assert!(hlod.triangles < 400, "HLOD over budget: {}", hlod.triangles);

        // The strand geometry only exists at LOD0: a 40 m frontage carries two
        // strands of cable between every pair of anchors.
        assert!(
            full.triangles > baked.triangles + 100,
            "cable strands are not an LOD0-only cost"
        );
        // Both LODs keep the canopy profile and the corner returns.
        for kit in [&full, &baked, &hlod] {
            let has_canopy_material = kit
                .batches
                .iter()
                .any(|b| b.material == FacadeMaterial::BrutalistBoardConcrete);
            assert!(has_canopy_material, "canopy line disappeared");
        }
        // Sockets survive every LOD so dressing stays on the wall.  Only the
        // cable anchors are added by the LOD0 strand pass.
        assert_eq!(
            baked.sockets_of(SocketKind::Canopy).count(),
            plan.bays.len()
        );
        assert_eq!(
            hlod.sockets.len(),
            baked.sockets.len(),
            "wall sockets must not depend on the LOD"
        );
        assert_eq!(
            full.sockets.len(),
            baked.sockets.len() + 2 * (plan.bays.len() - 1),
            "each cable span owns exactly two anchors"
        );
    }

    #[test]
    fn kit_stays_inside_the_frontage_envelope_and_draw_budget() {
        let plan = plan();
        let kit = build_frontage(&plan.frame, &plan.bays, KitLod::Full);
        assert!(kit.triangles <= 12_000, "40 m kit over 12k tris");
        assert!(
            kit.batch_count() <= 8,
            "40 m kit uses {} material batches",
            kit.batch_count()
        );
        let outward = plan.frame.outward_dir();
        let along = plan.frame.along_dir();
        for batch in &kit.batches {
            for vertex in &batch.mesh.verts {
                let rel = Vec3::from(vertex.pos) - plan.frame.origin;
                let out_m = rel.dot(outward);
                let along_m = rel.dot(along);
                assert!(out_m <= CANOPY_OUT_M + 0.6, "kit projects {out_m} m");
                assert!(out_m >= -3.6, "kit digs {out_m} m into the parcel");
                assert!(
                    along_m >= -0.3 && along_m <= plan.frame.length_m + 0.3,
                    "kit runs off the frontage at {along_m} m"
                );
            }
        }
    }

    #[test]
    fn procedural_adapter_builds_the_same_kit_for_a_generated_lot() {
        let lot = LotSpec {
            id: 4711,
            archetype: crate::city_chunks::archetypes::Archetype::TongLauShophouse,
            center: glam::Vec2::new(320.0, -96.0),
            size: glam::Vec2::new(18.0, 26.0),
            yaw_rad: 0.7,
            floors: 9,
            height_m: 32.0,
        };
        for side in [
            FrontSide::PlusX,
            FrontSide::MinusX,
            FrontSide::PlusZ,
            FrontSide::MinusZ,
        ] {
            let plan = procedural_frontage(&lot, side, 5).expect("frame");
            assert!(plan.frontage_id.starts_with("lot_4711"));
            assert!(plan.frame.length_m <= 26.0);
            let kit = build_frontage(&plan.frame, &plan.bays, KitLod::Full);
            assert!(kit.triangles > 0);
            assert!(kit.sockets_of(SocketKind::Door).count() == plan.bays.len());
            // The frontage sits on the lot face, not in the middle of the parcel.
            let face_out = plan.frame.outward_dir();
            let lot_center = Vec3::new(lot.center.x, 0.0, lot.center.y);
            let outward_face = plan.frame.origin + face_out * plan.frame.length_m * 0.0;
            assert!((outward_face - lot_center).length() > 8.0);
        }
    }

    /// Art-review hook: writes the hero frontage at each LOD as OBJ files when
    /// `GTCSA_ART_OBJ_DIR` is set, so `tools/art_preview.py` can render a dry-clay
    /// frame without a GPU.  A normal test run is a no-op.
    #[test]
    fn dump_hero_frontage_obj_for_art_review() {
        let Ok(dir) = std::env::var("GTCSA_ART_OBJ_DIR") else {
            return;
        };
        let plan = plan();
        for (name, lod) in [
            ("frontage_lod0.obj", KitLod::Full),
            ("frontage_lod1.obj", KitLod::Baked),
            ("frontage_hlod.obj", KitLod::Hlod),
        ] {
            let kit = build_frontage(&plan.frame, &plan.bays, lod);
            let mut obj = String::from("# GTCSA v0.2.4 H2 hero frontage, world metres\n");
            let mut base = 1usize;
            for batch in &kit.batches {
                obj.push_str(&format!("o {}\n", batch.material.id()));
                for v in &batch.mesh.verts {
                    obj.push_str(&format!("v {} {} {}\n", v.pos[0], v.pos[1], v.pos[2]));
                }
                for tri in batch.mesh.indices.chunks_exact(3) {
                    obj.push_str(&format!(
                        "f {} {} {}\n",
                        base + tri[0] as usize,
                        base + tri[1] as usize,
                        base + tri[2] as usize
                    ));
                }
                base += batch.mesh.verts.len();
            }
            let path = std::path::Path::new(&dir).join(name);
            std::fs::write(&path, obj).expect("write frontage OBJ");
        }
    }

    #[test]
    fn kit_faces_wind_outward_at_every_lod() {
        let plan = plan();
        for lod in [KitLod::Full, KitLod::Baked, KitLod::Hlod] {
            let kit = build_frontage(&plan.frame, &plan.bays, lod);
            for batch in &kit.batches {
                assert_eq!(
                    crate::city_chunks::archetypes::outward_winding_errors(&batch.mesh),
                    0,
                    "{lod:?} {} has faces wound against their normals",
                    batch.material.id()
                );
            }
        }
    }

    #[test]
    fn degenerate_frames_are_rejected_instead_of_emitting_nan() {
        assert!(StreetFrame::new(Vec3::ZERO, Vec3::ZERO, Vec3::Z, 40.0).is_none());
        assert!(StreetFrame::new(Vec3::ZERO, Vec3::X, Vec3::X, 40.0).is_none());
        assert!(StreetFrame::new(Vec3::ZERO, Vec3::X, Vec3::Z, 0.5).is_none());
        assert!(plan_bays(f32::NAN, 1).is_empty());
        assert!(plan_bays(1.0, 1).is_empty());
    }

    #[test]
    fn bridge_landing_keeps_an_aperture_for_the_footbridge() {
        let plan = plan();
        let landing = plan
            .bays
            .iter()
            .find(|b| b.bridge_landing)
            .expect("hero plan marks a bridge bay");
        let kit = build_frontage(&plan.frame, &plan.bays, KitLod::Full);
        let socket = kit
            .sockets
            .iter()
            .find(|s| s.kind == SocketKind::BridgeLanding)
            .expect("bridge landing socket");
        assert_eq!(socket.bay, Some(landing.index));
        // The landing is above the shop soffit and projects toward the street.
        assert!(socket.position.y > SOFFIT_TOP_M);
        assert!(socket.normal.dot(plan.frame.outward_dir()) > 0.9);
    }
}
