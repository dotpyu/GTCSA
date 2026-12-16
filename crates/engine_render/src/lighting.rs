//! Workstream I: lighting, exposure and atmosphere inputs shared by the HDR PBR
//! and post shaders.
//!
//! Everything in this module is plain data so it can be validated without a GPU:
//! - [`AtmosphereSettings`] owns the three mist band edges and the maximum mix.
//! - [`StreetEnvCard`] is a baked local street/sky card projected to an L0+L1
//!   spherical harmonic. It replaces the analytic sky reflection for one region
//!   (three multiplies per pixel, no cubemap fetch, no per-frame recapture).
//! - [`DebugView`] selects the opt-in diagnostic views used to inspect the wet,
//!   emission and cover/roof paths.
//!
//! All three are uploaded in `FrameUniforms` and default to values that keep the
//! pre-workstream appearance: no card, the legacy mist curve and no debug view.

use glam::Vec3;

/// Share of the far mist mix reached at the end of the mid distance band.
/// Kept identical to `MIST_MID_SHARE` in `assets/shaders/pbr.wgsl`.
pub const MIST_MID_SHARE: f32 = 0.60;

/// Band edges (metres) and maximum mix of the atmospheric mist.
///
/// The near band is clear, the mid band only reduces contrast and the far band
/// reaches [`Self::max_mix`] (the previous ramp saturated at ~97 m). The defaults
/// reproduce the previous single ramp (`clamp((z - 22) / 115, 0, 0.65)`) within a
/// few percent while making the two distance bands explicit for the art gate.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AtmosphereSettings {
    /// `[near_end, mid_end, far_end]` in metres.
    pub band_edges_m: [f32; 3],
    pub max_mix: f32,
}

impl Default for AtmosphereSettings {
    fn default() -> Self {
        Self {
            band_edges_m: [22.0, 70.0, 97.0],
            max_mix: 0.65,
        }
    }
}

impl AtmosphereSettings {
    /// Rejects NaN, unordered bands and out-of-range mixes. Bands keep at least a
    /// metre of separation so `smoothstep` never divides by zero.
    pub fn sanitized(self) -> Self {
        let finite = |v: f32, fallback: f32| if v.is_finite() { v } else { fallback };
        let d = Self::default();
        let near = finite(self.band_edges_m[0], d.band_edges_m[0]).max(0.0);
        let mid = finite(self.band_edges_m[1], d.band_edges_m[1]).max(near + 1.0);
        let far = finite(self.band_edges_m[2], d.band_edges_m[2]).max(mid + 1.0);
        Self {
            band_edges_m: [near, mid, far],
            max_mix: finite(self.max_mix, d.max_mix).clamp(0.0, 1.0),
        }
    }

    /// Mist mix reached at the end of the mid band.
    pub fn mid_mix(self) -> f32 {
        self.sanitized().max_mix * MIST_MID_SHARE
    }

    /// CPU mirror of `mist_weight()` in `pbr.wgsl`, used by the unit tests and by
    /// telemetry. The shader reads the same three edges and maximum from the
    /// uniform, so the two cannot disagree on where the bands start.
    pub fn weight(self, view_z: f32) -> f32 {
        let s = self.sanitized();
        let [near, mid, far] = s.band_edges_m;
        let t_mid = smoothstep(near, mid, view_z);
        let t_far = smoothstep(mid, far, view_z);
        let mid_mix = s.max_mix * MIST_MID_SHARE;
        let low = mid_mix * t_mid;
        low + (s.max_mix - low) * t_far
    }
}

fn smoothstep(edge0: f32, edge1: f32, x: f32) -> f32 {
    if edge1 <= edge0 {
        return if x < edge0 { 0.0 } else { 1.0 };
    }
    let t = ((x - edge0) / (edge1 - edge0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Face order used by [`StreetEnvCard::faces`].
pub const ENV_FACE_POS_X: usize = 0;
pub const ENV_FACE_NEG_X: usize = 1;
pub const ENV_FACE_POS_Y: usize = 2;
pub const ENV_FACE_NEG_Y: usize = 3;
pub const ENV_FACE_POS_Z: usize = 4;
pub const ENV_FACE_NEG_Z: usize = 5;

/// A baked, per-region street/sky environment card.
///
/// Six face colours are enough to describe "warm shelter on the left, cool sky
/// above, dark shopfronts below" without shipping a cubemap: the card is
/// projected to L0+L1 on the CPU ([`Self::bake_sh`]) and evaluated with three
/// multiplies in the shader. A region without a card leaves the uniform at zero,
/// which keeps the analytic sky reflection and is the only path the game uses
/// until art supplies district cards.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct StreetEnvCard {
    pub faces: [Vec3; 6],
    /// Linear multiplier applied to every face (baked exposure of the card).
    pub intensity: f32,
}

impl StreetEnvCard {
    pub fn new(faces: [Vec3; 6], intensity: f32) -> Self {
        Self { faces, intensity }.sanitized()
    }

    /// Clamps NaN/negative radiance and the intensity range.
    pub fn sanitized(self) -> Self {
        let clean = |c: Vec3| {
            if c.is_finite() {
                c.max(Vec3::ZERO)
            } else {
                Vec3::ZERO
            }
        };
        Self {
            faces: self.faces.map(clean),
            intensity: if self.intensity.is_finite() {
                self.intensity.clamp(0.0, 4.0)
            } else {
                0.0
            },
        }
    }

    /// Projects the card to `[L0, L1_x, L1_y, L1_z]` RGB coefficients, stored as
    /// four `vec4` rows for the shader.
    pub fn bake_sh(self) -> [[f32; 4]; 4] {
        let c = self.sanitized();
        let i = c.intensity;
        let [px, nx, py, ny, pz, nz] = c.faces;
        let avg = (px + nx + py + ny + pz + nz) / 6.0;
        let l0 = avg * i;
        let lx = (px - nx) * 0.5 * i;
        let ly = (py - ny) * 0.5 * i;
        let lz = (pz - nz) * 0.5 * i;
        [
            [l0.x, l0.y, l0.z, 0.0],
            [lx.x, lx.y, lx.z, 0.0],
            [ly.x, ly.y, ly.z, 0.0],
            [lz.x, lz.y, lz.z, 0.0],
        ]
    }

    /// CPU evaluation of the baked card (same form as `eval_street_env`).
    pub fn eval(self, dir: Vec3) -> Vec3 {
        let sh = self.bake_sh();
        let l0 = Vec3::new(sh[0][0], sh[0][1], sh[0][2]);
        let lx = Vec3::new(sh[1][0], sh[1][1], sh[1][2]);
        let ly = Vec3::new(sh[2][0], sh[2][1], sh[2][2]);
        let lz = Vec3::new(sh[3][0], sh[3][1], sh[3][2]);
        (l0 + lx * dir.x + ly * dir.y + lz * dir.z).max(Vec3::ZERO)
    }
}

/// Opt-in diagnostic views (workstream I). Codes match `debug_params.x` in the
/// shaders; the composite pass skips tonemapping while one is active so the raw
/// shading input is visible.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum DebugView {
    #[default]
    Off,
    /// Surface roughness after grime/wet/parallax adjustments.
    Roughness,
    /// Masked emission only (letters, no housing).
    Emission,
    /// Shelter/cover: packed mask G combined with the roof occlusion map.
    Cover,
    /// Wet pool weight actually used for roughness/ripple mixing.
    WetPool,
    /// RGB = (geometric up, basin, cover).
    GeometricUp,
    /// Baked street environment card evaluated along the shading normal.
    StreetEnv,
}

impl DebugView {
    pub const ALL: [DebugView; 7] = [
        Self::Off,
        Self::Roughness,
        Self::Emission,
        Self::Cover,
        Self::WetPool,
        Self::GeometricUp,
        Self::StreetEnv,
    ];

    /// Value uploaded in `FrameUniforms.debug_params.x`.
    pub fn code(self) -> f32 {
        match self {
            Self::Off => 0.0,
            Self::Roughness => 1.0,
            Self::Emission => 2.0,
            Self::Cover => 3.0,
            Self::WetPool => 4.0,
            Self::GeometricUp => 5.0,
            Self::StreetEnv => 6.0,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Off => "OFF",
            Self::Roughness => "ROUGHNESS",
            Self::Emission => "EMISSION",
            Self::Cover => "COVER",
            Self::WetPool => "WET POOL",
            Self::GeometricUp => "GEOMETRIC UP / BASIN",
            Self::StreetEnv => "STREET ENV",
        }
    }

    /// Parses a CLI/menu id. Unknown ids are rejected instead of silently
    /// switching the game into a debug view.
    pub fn from_id(id: &str) -> Option<Self> {
        match id.trim().to_ascii_lowercase().as_str() {
            "" | "off" | "none" | "0" => Some(Self::Off),
            "rough" | "roughness" | "1" => Some(Self::Roughness),
            "emission" | "emit" | "sign" | "2" => Some(Self::Emission),
            "cover" | "shelter" | "roof" | "3" => Some(Self::Cover),
            "pool" | "wet" | "wetpool" | "4" => Some(Self::WetPool),
            "up" | "basin" | "geometric-up" | "5" => Some(Self::GeometricUp),
            "env" | "card" | "street-env" | "6" => Some(Self::StreetEnv),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn atmosphere_defaults_match_the_legacy_ramp() {
        let a = AtmosphereSettings::default();
        assert_eq!(a.weight(0.0), 0.0);
        assert_eq!(a.weight(a.band_edges_m[0]), 0.0);
        assert!((a.weight(a.band_edges_m[2]) - 0.65).abs() < 1e-6);
        // Compared with the previous single ramp at three distances.
        for z in [45.0f32, 100.0, 130.0] {
            let legacy = ((z - 22.0) / 115.0).clamp(0.0, 0.65);
            assert!(
                (a.weight(z) - legacy).abs() < 0.03,
                "mist at {z} m: {} vs legacy {legacy}",
                a.weight(z)
            );
        }
        // Monotonic and bounded.
        let mut last = 0.0;
        for i in 0..200 {
            let w = a.weight(i as f32);
            assert!(w >= last - 1e-6 && w <= 0.65 + 1e-6);
            last = w;
        }
    }

    #[test]
    fn atmosphere_sanitises_unordered_bands() {
        let junk = AtmosphereSettings {
            band_edges_m: [80.0, 10.0, f32::NAN],
            max_mix: 9.0,
        }
        .sanitized();
        assert_eq!(junk.band_edges_m, [80.0, 81.0, 97.0]);
        assert_eq!(junk.max_mix, 1.0);
        assert!(junk.weight(200.0) <= 1.0);
        assert_eq!(junk.mid_mix(), MIST_MID_SHARE);
    }

    #[test]
    fn street_card_bake_is_linear_and_directional() {
        let uniform = StreetEnvCard::new([Vec3::splat(0.4); 6], 1.0);
        let sh = uniform.bake_sh();
        assert!((sh[0][0] - 0.4).abs() < 1e-6);
        for row in &sh[1..] {
            assert_eq!(&row[..3], &[0.0, 0.0, 0.0]);
        }

        let mut faces = [Vec3::splat(0.2); 6];
        faces[ENV_FACE_POS_Y] = Vec3::splat(1.0);
        let card = StreetEnvCard::new(faces, 1.0);
        assert!(card.eval(Vec3::Y).y > card.eval(Vec3::NEG_Y).y);

        let dim = StreetEnvCard::new(faces, 0.5);
        assert!((dim.eval(Vec3::Y).y - card.eval(Vec3::Y).y * 0.5).abs() < 1e-5);
        assert_eq!(StreetEnvCard::new(faces, f32::NAN).intensity, 0.0);
    }

    #[test]
    fn debug_views_round_trip_and_default_off() {
        assert_eq!(DebugView::default(), DebugView::Off);
        assert_eq!(DebugView::Off.code(), 0.0);
        for (i, view) in DebugView::ALL.iter().enumerate() {
            assert_eq!(view.code(), i as f32);
        }
        assert_eq!(DebugView::from_id("off"), Some(DebugView::Off));
        assert_eq!(DebugView::from_id(" 4 "), Some(DebugView::WetPool));
        assert_eq!(DebugView::from_id("street-env"), Some(DebugView::StreetEnv));
        assert_eq!(DebugView::from_id("bloom"), None);
    }

    #[test]
    fn shaders_read_the_workstream_i_uniforms() {
        let common = include_str!("../../../assets/shaders/common.wgsl");
        for token in ["atmosphere", "debug_params", "street_env_sh"] {
            assert!(common.contains(token), "common.wgsl is missing {token}");
        }
        let pbr = include_str!("../../../assets/shaders/pbr.wgsl");
        for token in [
            "t_surface_mask",
            "emission_mask",
            "geo_up",
            "mist_weight(",
            "eval_street_env(",
            "MIST_MID_SHARE",
        ] {
            assert!(pbr.contains(token), "pbr.wgsl is missing {token}");
        }
        let composite = include_str!("../../../assets/shaders/post_tonemap_fxaa.wgsl");
        assert!(composite.contains("debug_params.x"));
        let grade = include_str!("../../../assets/shaders/post_grade.wgsl");
        assert!(grade.contains("debug_params.w"));
    }
}
