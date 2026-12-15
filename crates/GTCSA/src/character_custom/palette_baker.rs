//! Runtime 256x256 / 16-tile palette atlas baker.
//!
//! The offline generators (`tools/gen_fixer_characters.py`,
//! `tools/gen_police_character.py`) paint one atlas per character. This module
//! paints the same tiles on the CPU at load time from a [`CharacterAppearance`],
//! so one 17-bone rig can spawn hundreds of distinct civilians.
//!
//! Tile convention (identical to `assets/characters/characters_manifest.json`):
//!
//! | tile | role | tile | role |
//! |------|------|------|------|
//! | 0 | skin | 8 | chrome |
//! | 1 | stubble | 9 | dark metal |
//! | 2 | hair | 10 | neon cyan |
//! | 3 | eye | 11 | neon magenta |
//! | 4 | garment main | 12 | canvas fabric |
//! | 5 | garment secondary | 13 | trouser / denim |
//! | 6 | garment accent | 14 | rubber |
//! | 7 | leather | 15 | detail trim |
//!
//! Albedo is `Rgba8UnormSrgb`, ORM is `Rgba8Unorm` with `R = AO, G = roughness,
//! B = metallic` — the channel layout `pbr.wgsl` already samples.
//!
//! Uploading is the only GPU-side step and lives behind [`TextureUploader`];
//! `material.rs` / `renderer.rs` are untouched by this workstream.
#![allow(dead_code)] // consumers land with the Coordinator integration merge

use crate::character_custom::CharacterAppearance;
use engine_render::{PbrMaterial, Renderer};
use glam::Vec3;
use std::collections::{HashMap, VecDeque};

/// Atlas edge in pixels.
pub const APPEARANCE_ATLAS_SIZE: u32 = 256;
/// Per-tile edge in pixels (`4 x 4` tiles).
pub const APPEARANCE_TILE_SIZE: u32 = 64;
/// Tiles per atlas.
pub const APPEARANCE_TILE_COUNT: usize = 16;
/// Tiles per atlas row.
pub const TILE_COLS: u32 = APPEARANCE_ATLAS_SIZE / APPEARANCE_TILE_SIZE;
/// Inset per tile edge so bilinear filtering never bleeds across tiles.
pub const TILE_PAD: f32 = 2.0;
/// Cached appearance variants before the least recently used one is dropped.
pub const PALETTE_CACHE_CAP: usize = 128;
/// GPU bytes per cached variant: 256x256 RGBA8 albedo + 256x256 RGBA8 ORM.
pub const GPU_BYTES_PER_VARIANT: usize =
    2 * (APPEARANCE_ATLAS_SIZE * APPEARANCE_ATLAS_SIZE * 4) as usize;

/// Palette tile ids.
pub mod tile {
    /// Skin.
    pub const SKIN: usize = 0;
    /// Beard shadow / neck shading.
    pub const STUBBLE: usize = 1;
    /// Hair.
    pub const HAIR: usize = 2;
    /// Eye decal.
    pub const EYE: usize = 3;
    /// Jacket / shirt body.
    pub const GARMENT_MAIN: usize = 4;
    /// Sleeves / secondary cloth.
    pub const GARMENT_SECONDARY: usize = 5;
    /// Neon trim / badge / tie.
    pub const GARMENT_ACCENT: usize = 6;
    /// Belts, straps, shoes.
    pub const LEATHER: usize = 7;
    /// Mirrors and buckles.
    pub const CHROME: usize = 8;
    /// Weapon metal and helmet shells.
    pub const DARK_METAL: usize = 9;
    /// Cyan neon.
    pub const NEON_CYAN: usize = 10;
    /// Magenta neon.
    pub const NEON_MAGENTA: usize = 11;
    /// Canvas, tarps, backpacks.
    pub const CANVAS_FABRIC: usize = 12;
    /// Trousers / denim.
    pub const TROUSER_DENIM: usize = 13;
    /// Boot soles, helmet padding.
    pub const RUBBER: usize = 14;
    /// Nameplates, badges, labels.
    pub const DETAIL_TRIM: usize = 15;
}

// ---------------------------------------------------------------------------
// Selector tables
// ---------------------------------------------------------------------------

/// Micro-detail pattern painted inside one tile.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Pattern {
    Skin,
    Stubble,
    Hair,
    Eye,
    Weave,
    Padded,
    Tactical,
    Hoodie,
    Denim,
    Leather,
    Canvas,
    Chrome,
    Metal,
    Neon,
    Rubber,
    Label,
}

#[derive(Clone, Copy, Debug)]
struct TilePaint {
    rgb: [u8; 3],
    roughness: f32,
    metallic: f32,
    pattern: Pattern,
}

/// One top colourway with its material family.
#[derive(Clone, Copy, Debug)]
pub struct TopPalette {
    /// Stable key for manifests and debug output.
    pub key: &'static str,
    /// HUD label.
    pub label: &'static str,
    rgb: [u8; 3],
    roughness: f32,
    metallic: f32,
    pattern: Pattern,
}

/// One trouser colourway.
#[derive(Clone, Copy, Debug)]
pub struct BottomPalette {
    /// Stable key.
    pub key: &'static str,
    /// HUD label.
    pub label: &'static str,
    rgb: [u8; 3],
    roughness: f32,
    metallic: f32,
    pattern: Pattern,
}

/// One accent colourway.
#[derive(Clone, Copy, Debug)]
pub struct AccentPalette {
    /// Stable key.
    pub key: &'static str,
    /// HUD label.
    pub label: &'static str,
    rgb: [u8; 3],
    roughness: f32,
    metallic: f32,
    pattern: Pattern,
}

/// Realistic Hong Kong skin tones (`skin_tone_idx 0..=6`, light to deep).
pub const SKIN_TONES: [(&str, [u8; 3], f32); 7] = [
    ("porcelain", [228, 194, 170], 0.70),
    ("fair", [214, 176, 148], 0.72),
    ("medium", [196, 152, 122], 0.74),
    ("warm_olive", [176, 132, 100], 0.76),
    ("tan", [150, 108, 80], 0.78),
    ("brown", [124, 86, 62], 0.80),
    ("deep", [96, 66, 48], 0.82),
];

/// Hair colourways (`hair_color_idx 0..=8`).
pub const HAIR_COLORS: [(&str, [u8; 3]); 9] = [
    ("black", [26, 24, 26]),
    ("dark_brown", [52, 38, 30]),
    ("brown", [88, 60, 38]),
    ("auburn", [118, 62, 40]),
    ("silver", [196, 196, 204]),
    ("bleached", [222, 208, 168]),
    ("neon_cyan", [46, 230, 226]),
    ("magenta", [238, 62, 168]),
    ("violet", [138, 86, 230]),
];

/// Top colourways (`top_palette_idx 0..=16`).
pub const TOP_PALETTES: [TopPalette; 17] = [
    TopPalette {
        key: "leather_black",
        label: "Black Leather",
        rgb: [34, 30, 32],
        roughness: 0.62,
        metallic: 0.0,
        pattern: Pattern::Leather,
    },
    TopPalette {
        key: "leather_oxblood",
        label: "Oxblood Leather",
        rgb: [74, 26, 30],
        roughness: 0.58,
        metallic: 0.0,
        pattern: Pattern::Leather,
    },
    TopPalette {
        key: "leather_tan",
        label: "Tan Leather",
        rgb: [128, 94, 60],
        roughness: 0.60,
        metallic: 0.0,
        pattern: Pattern::Leather,
    },
    TopPalette {
        key: "leather_cobalt",
        label: "Cobalt Leather",
        rgb: [38, 52, 92],
        roughness: 0.58,
        metallic: 0.0,
        pattern: Pattern::Leather,
    },
    TopPalette {
        key: "nylon_olive",
        label: "Olive Bomber",
        rgb: [74, 80, 54],
        roughness: 0.80,
        metallic: 0.0,
        pattern: Pattern::Padded,
    },
    TopPalette {
        key: "nylon_navy",
        label: "Navy Bomber",
        rgb: [40, 48, 72],
        roughness: 0.78,
        metallic: 0.0,
        pattern: Pattern::Padded,
    },
    TopPalette {
        key: "nylon_grey",
        label: "Grey Bomber",
        rgb: [88, 90, 96],
        roughness: 0.80,
        metallic: 0.0,
        pattern: Pattern::Padded,
    },
    TopPalette {
        key: "hivis_orange",
        label: "Hi-Vis Orange",
        rgb: [222, 108, 26],
        roughness: 0.70,
        metallic: 0.02,
        pattern: Pattern::Tactical,
    },
    TopPalette {
        key: "cotton_white",
        label: "White Shirt",
        rgb: [214, 212, 204],
        roughness: 0.86,
        metallic: 0.0,
        pattern: Pattern::Weave,
    },
    TopPalette {
        key: "cotton_cream",
        label: "Cream Shirt",
        rgb: [206, 192, 164],
        roughness: 0.86,
        metallic: 0.0,
        pattern: Pattern::Weave,
    },
    TopPalette {
        key: "cotton_teal",
        label: "Teal Shirt",
        rgb: [36, 96, 96],
        roughness: 0.84,
        metallic: 0.0,
        pattern: Pattern::Weave,
    },
    TopPalette {
        key: "cotton_burgundy",
        label: "Burgundy Shirt",
        rgb: [104, 36, 44],
        roughness: 0.84,
        metallic: 0.0,
        pattern: Pattern::Weave,
    },
    TopPalette {
        key: "hivis_lime_vest",
        label: "Lime Vest",
        rgb: [196, 222, 40],
        roughness: 0.68,
        metallic: 0.05,
        pattern: Pattern::Tactical,
    },
    TopPalette {
        key: "tactical_black",
        label: "Tactical Black",
        rgb: [30, 32, 34],
        roughness: 0.82,
        metallic: 0.0,
        pattern: Pattern::Tactical,
    },
    TopPalette {
        key: "denim_jacket",
        label: "Denim Jacket",
        rgb: [62, 82, 116],
        roughness: 0.88,
        metallic: 0.0,
        pattern: Pattern::Denim,
    },
    TopPalette {
        key: "cyber_neon_shell",
        label: "Cyber Shell",
        rgb: [30, 34, 48],
        roughness: 0.52,
        metallic: 0.12,
        pattern: Pattern::Hoodie,
    },
    TopPalette {
        key: "market_print",
        label: "Market Print",
        rgb: [168, 86, 74],
        roughness: 0.86,
        metallic: 0.0,
        pattern: Pattern::Canvas,
    },
];

/// Trouser colourways (`bottom_palette_idx 0..=12`).
pub const BOTTOM_PALETTES: [BottomPalette; 13] = [
    BottomPalette {
        key: "cargo_black",
        label: "Black Cargo",
        rgb: [34, 36, 40],
        roughness: 0.86,
        metallic: 0.0,
        pattern: Pattern::Tactical,
    },
    BottomPalette {
        key: "cargo_charcoal",
        label: "Charcoal Cargo",
        rgb: [52, 54, 58],
        roughness: 0.86,
        metallic: 0.0,
        pattern: Pattern::Tactical,
    },
    BottomPalette {
        key: "denim_indigo",
        label: "Indigo Denim",
        rgb: [46, 62, 96],
        roughness: 0.88,
        metallic: 0.0,
        pattern: Pattern::Denim,
    },
    BottomPalette {
        key: "denim_faded",
        label: "Faded Denim",
        rgb: [92, 110, 136],
        roughness: 0.90,
        metallic: 0.0,
        pattern: Pattern::Denim,
    },
    BottomPalette {
        key: "chino_khaki",
        label: "Khaki Chinos",
        rgb: [146, 130, 98],
        roughness: 0.88,
        metallic: 0.0,
        pattern: Pattern::Weave,
    },
    BottomPalette {
        key: "tactical_olive",
        label: "Olive Tactical",
        rgb: [76, 78, 56],
        roughness: 0.84,
        metallic: 0.0,
        pattern: Pattern::Tactical,
    },
    BottomPalette {
        key: "urban_camo",
        label: "Urban Camo",
        rgb: [70, 74, 66],
        roughness: 0.85,
        metallic: 0.0,
        pattern: Pattern::Tactical,
    },
    BottomPalette {
        key: "slacks_grey",
        label: "Grey Slacks",
        rgb: [86, 88, 92],
        roughness: 0.82,
        metallic: 0.0,
        pattern: Pattern::Weave,
    },
    BottomPalette {
        key: "slacks_navy",
        label: "Navy Slacks",
        rgb: [36, 42, 58],
        roughness: 0.82,
        metallic: 0.0,
        pattern: Pattern::Weave,
    },
    BottomPalette {
        key: "hawker_shorts",
        label: "Hawker Shorts",
        rgb: [168, 150, 112],
        roughness: 0.90,
        metallic: 0.0,
        pattern: Pattern::Canvas,
    },
    BottomPalette {
        key: "runner_leggings",
        label: "Runner Leggings",
        rgb: [26, 30, 40],
        roughness: 0.78,
        metallic: 0.04,
        pattern: Pattern::Denim,
    },
    BottomPalette {
        key: "cream_chinos",
        label: "Cream Chinos",
        rgb: [198, 186, 158],
        roughness: 0.88,
        metallic: 0.0,
        pattern: Pattern::Weave,
    },
    BottomPalette {
        key: "triad_camo",
        label: "Triad Camo",
        rgb: [60, 66, 52],
        roughness: 0.85,
        metallic: 0.0,
        pattern: Pattern::Tactical,
    },
];

/// Accent colourways (`accent_idx 0..=8`).
pub const ACCENT_PALETTES: [AccentPalette; 9] = [
    AccentPalette {
        key: "steel",
        label: "Steel",
        rgb: [120, 124, 130],
        roughness: 0.35,
        metallic: 0.90,
        pattern: Pattern::Metal,
    },
    AccentPalette {
        key: "neon_cyan",
        label: "Neon Cyan",
        rgb: [58, 240, 228],
        roughness: 0.30,
        metallic: 0.0,
        pattern: Pattern::Neon,
    },
    AccentPalette {
        key: "neon_magenta",
        label: "Neon Magenta",
        rgb: [250, 54, 150],
        roughness: 0.32,
        metallic: 0.0,
        pattern: Pattern::Neon,
    },
    AccentPalette {
        key: "gold_trim",
        label: "Gold Trim",
        rgb: [172, 142, 74],
        roughness: 0.45,
        metallic: 0.60,
        pattern: Pattern::Label,
    },
    AccentPalette {
        key: "silver_chrome",
        label: "Silver Chrome",
        rgb: [152, 160, 170],
        roughness: 0.22,
        metallic: 1.0,
        pattern: Pattern::Chrome,
    },
    AccentPalette {
        key: "police_badge",
        label: "Police Badge",
        rgb: [196, 168, 96],
        roughness: 0.40,
        metallic: 0.70,
        pattern: Pattern::Label,
    },
    AccentPalette {
        key: "hivis_lime",
        label: "Hi-Vis Lime",
        rgb: [196, 232, 60],
        roughness: 0.35,
        metallic: 0.0,
        pattern: Pattern::Neon,
    },
    AccentPalette {
        key: "oxblood_tie",
        label: "Oxblood Tie",
        rgb: [104, 26, 34],
        roughness: 0.70,
        metallic: 0.0,
        pattern: Pattern::Weave,
    },
    AccentPalette {
        key: "jade_green",
        label: "Jade Green",
        rgb: [46, 132, 96],
        roughness: 0.50,
        metallic: 0.35,
        pattern: Pattern::Label,
    },
];

// ---------------------------------------------------------------------------
// Bake output
// ---------------------------------------------------------------------------

/// One baked palette: albedo (sRGB) + ORM (linear) at 256x256 RGBA8.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PaletteBake {
    /// `Rgba8UnormSrgb` albedo, `width * height * 4` bytes.
    pub albedo: Vec<u8>,
    /// `Rgba8Unorm` ORM, `width * height * 4` bytes.
    pub orm: Vec<u8>,
    /// Atlas edge in pixels.
    pub width: u32,
    /// Atlas edge in pixels.
    pub height: u32,
}

impl PaletteBake {
    /// CPU bytes for this single bake (albedo + ORM).
    pub fn memory_bytes(&self) -> usize {
        self.albedo.len() + self.orm.len()
    }

    /// Reads one texel of the albedo or ORM atlas.
    pub fn texel(&self, orm: bool, x: u32, y: u32) -> [u8; 4] {
        let src = if orm { &self.orm } else { &self.albedo };
        let index = ((y * self.width + x) * 4) as usize;
        [src[index], src[index + 1], src[index + 2], src[index + 3]]
    }
}

/// Paints atlases and keeps the shared grayscale detail mask.
#[derive(Debug)]
pub struct PaletteBaker {
    detail: Vec<u8>,
}

impl Default for PaletteBaker {
    fn default() -> Self {
        Self::new()
    }
}

impl PaletteBaker {
    /// Builds the baker and its 256x256 detail mask (64 KiB, built once).
    pub fn new() -> Self {
        Self {
            detail: build_detail_mask(),
        }
    }

    /// Shared grayscale detail mask (`224..=255`, 240 = neutral).
    pub fn detail_mask(&self) -> &[u8] {
        &self.detail
    }

    /// Paints one appearance's 16 tiles.
    pub fn bake(&self, appearance: &CharacterAppearance) -> PaletteBake {
        let app = appearance.sanitized();
        let seeds = app.tile_seeds();
        let tiles = palette_for(&app);

        let pixels = (APPEARANCE_ATLAS_SIZE * APPEARANCE_ATLAS_SIZE) as usize;
        let mut bake = PaletteBake {
            albedo: vec![0; pixels * 4],
            orm: vec![0; pixels * 4],
            width: APPEARANCE_ATLAS_SIZE,
            height: APPEARANCE_ATLAS_SIZE,
        };
        for (index, spec) in tiles.iter().enumerate() {
            paint_tile_albedo(&mut bake.albedo, index, spec, seeds[index], &self.detail);
            paint_tile_orm(&mut bake.orm, index, spec, seeds[index]);
        }
        bake
    }
}

/// Convenience wrapper that builds a one-shot baker.
pub fn bake_appearance(appearance: &CharacterAppearance) -> PaletteBake {
    PaletteBaker::new().bake(appearance)
}

/// Resolves the 16 tile paints for one appearance.
fn palette_for(app: &CharacterAppearance) -> [TilePaint; APPEARANCE_TILE_COUNT] {
    let (_, skin_rgb, skin_rough) =
        SKIN_TONES[(app.skin_tone_idx as usize).min(SKIN_TONES.len() - 1)];
    let (_, hair_rgb) = HAIR_COLORS[(app.hair_color_idx as usize).min(HAIR_COLORS.len() - 1)];
    let top = TOP_PALETTES[(app.top_palette_idx as usize).min(TOP_PALETTES.len() - 1)];
    let bottom = BOTTOM_PALETTES[(app.bottom_palette_idx as usize).min(BOTTOM_PALETTES.len() - 1)];
    let accent = ACCENT_PALETTES[(app.accent_idx as usize).min(ACCENT_PALETTES.len() - 1)];

    let secondary = scale_rgb(top.rgb, 0.78);
    let stubble = scale_rgb(skin_rgb, 0.62);
    let leather = if top.pattern == Pattern::Leather {
        top.rgb
    } else {
        [44, 36, 30]
    };
    let canvas = mix_rgb([198, 192, 178], accent.rgb, 0.18);

    let mut tiles = [TilePaint {
        rgb: [128, 128, 128],
        roughness: 0.8,
        metallic: 0.0,
        pattern: Pattern::Weave,
    }; APPEARANCE_TILE_COUNT];

    tiles[tile::SKIN] = TilePaint {
        rgb: skin_rgb,
        roughness: skin_rough,
        metallic: 0.0,
        pattern: Pattern::Skin,
    };
    tiles[tile::STUBBLE] = TilePaint {
        rgb: stubble,
        roughness: (skin_rough + 0.06).min(1.0),
        metallic: 0.0,
        pattern: Pattern::Stubble,
    };
    tiles[tile::HAIR] = TilePaint {
        rgb: hair_rgb,
        roughness: 0.62,
        metallic: 0.0,
        pattern: Pattern::Hair,
    };
    tiles[tile::EYE] = TilePaint {
        rgb: skin_rgb,
        roughness: 0.20,
        metallic: 0.0,
        pattern: Pattern::Eye,
    };
    tiles[tile::GARMENT_MAIN] = TilePaint {
        rgb: top.rgb,
        roughness: top.roughness,
        metallic: top.metallic,
        pattern: top.pattern,
    };
    tiles[tile::GARMENT_SECONDARY] = TilePaint {
        rgb: secondary,
        roughness: (top.roughness + 0.04).min(1.0),
        metallic: top.metallic,
        pattern: top.pattern,
    };
    tiles[tile::GARMENT_ACCENT] = TilePaint {
        rgb: accent.rgb,
        roughness: accent.roughness,
        metallic: accent.metallic,
        pattern: accent.pattern,
    };
    tiles[tile::LEATHER] = TilePaint {
        rgb: leather,
        roughness: if top.pattern == Pattern::Leather {
            top.roughness
        } else {
            0.70
        },
        metallic: 0.0,
        pattern: Pattern::Leather,
    };
    tiles[tile::CHROME] = TilePaint {
        rgb: [152, 160, 170],
        roughness: 0.22,
        metallic: 1.0,
        pattern: Pattern::Chrome,
    };
    tiles[tile::DARK_METAL] = TilePaint {
        rgb: [54, 58, 66],
        roughness: 0.42,
        metallic: 0.90,
        pattern: Pattern::Metal,
    };
    tiles[tile::NEON_CYAN] = TilePaint {
        rgb: [58, 240, 228],
        roughness: 0.30,
        metallic: 0.0,
        pattern: Pattern::Neon,
    };
    tiles[tile::NEON_MAGENTA] = TilePaint {
        rgb: [250, 54, 150],
        roughness: 0.32,
        metallic: 0.0,
        pattern: Pattern::Neon,
    };
    tiles[tile::CANVAS_FABRIC] = TilePaint {
        rgb: canvas,
        roughness: 0.86,
        metallic: 0.0,
        pattern: Pattern::Canvas,
    };
    tiles[tile::TROUSER_DENIM] = TilePaint {
        rgb: bottom.rgb,
        roughness: bottom.roughness,
        metallic: bottom.metallic,
        pattern: bottom.pattern,
    };
    tiles[tile::RUBBER] = TilePaint {
        rgb: [26, 28, 32],
        roughness: 0.92,
        metallic: 0.0,
        pattern: Pattern::Rubber,
    };
    tiles[tile::DETAIL_TRIM] = TilePaint {
        rgb: accent.rgb,
        roughness: accent.roughness.min(0.55),
        metallic: accent.metallic.max(0.5),
        pattern: Pattern::Label,
    };
    tiles
}

// ---------------------------------------------------------------------------
// Painting
// ---------------------------------------------------------------------------

fn scale_rgb(rgb: [u8; 3], factor: f32) -> [u8; 3] {
    [
        (rgb[0] as f32 * factor).clamp(0.0, 255.0) as u8,
        (rgb[1] as f32 * factor).clamp(0.0, 255.0) as u8,
        (rgb[2] as f32 * factor).clamp(0.0, 255.0) as u8,
    ]
}

fn mix_rgb(a: [u8; 3], b: [u8; 3], t: f32) -> [u8; 3] {
    let t = t.clamp(0.0, 1.0);
    [
        (a[0] as f32 + (b[0] as f32 - a[0] as f32) * t) as u8,
        (a[1] as f32 + (b[1] as f32 - a[1] as f32) * t) as u8,
        (a[2] as f32 + (b[2] as f32 - a[2] as f32) * t) as u8,
    ]
}

fn mix(a: [f32; 3], b: [f32; 3], t: f32) -> [f32; 3] {
    let t = t.clamp(0.0, 1.0);
    [
        a[0] + (b[0] - a[0]) * t,
        a[1] + (b[1] - a[1]) * t,
        a[2] + (b[2] - a[2]) * t,
    ]
}

fn as_f32(rgb: [u8; 3]) -> [f32; 3] {
    [rgb[0] as f32, rgb[1] as f32, rgb[2] as f32]
}

/// Deterministic 0..1 hash (same family as the offline Python generators).
fn hash01(x: u32, y: u32, seed: u32) -> f32 {
    let mut n = x
        .wrapping_mul(374_761_393)
        .wrapping_add(y.wrapping_mul(668_265_263))
        .wrapping_add(seed.wrapping_mul(2_246_822_519));
    n ^= n >> 13;
    n = n.wrapping_mul(1_274_126_177);
    n ^= n >> 16;
    (n & 0x00FF_FFFF) as f32 / 16_777_215.0
}

#[inline]
fn tile_origin(tile: usize) -> (u32, u32) {
    (
        (tile as u32 % TILE_COLS) * APPEARANCE_TILE_SIZE,
        (tile as u32 / TILE_COLS) * APPEARANCE_TILE_SIZE,
    )
}

#[inline]
fn set_px(buf: &mut [u8], tile: usize, x: u32, y: u32, color: [f32; 3]) {
    let (ox, oy) = tile_origin(tile);
    let px = ox + x.min(APPEARANCE_TILE_SIZE - 1);
    let py = oy + y.min(APPEARANCE_TILE_SIZE - 1);
    let index = ((py * APPEARANCE_ATLAS_SIZE + px) * 4) as usize;
    buf[index] = color[0].clamp(0.0, 255.0) as u8;
    buf[index + 1] = color[1].clamp(0.0, 255.0) as u8;
    buf[index + 2] = color[2].clamp(0.0, 255.0) as u8;
    buf[index + 3] = 255;
}

fn hline(buf: &mut [u8], tile: usize, y: u32, x0: u32, x1: u32, color: [f32; 3]) {
    let (lo, hi) = if x0 <= x1 { (x0, x1) } else { (x1, x0) };
    for x in lo..=hi.min(APPEARANCE_TILE_SIZE - 1) {
        set_px(buf, tile, x, y, color);
    }
}

fn vline(buf: &mut [u8], tile: usize, x: u32, y0: u32, y1: u32, color: [f32; 3]) {
    let (lo, hi) = if y0 <= y1 { (y0, y1) } else { (y1, y0) };
    for y in lo..=hi.min(APPEARANCE_TILE_SIZE - 1) {
        set_px(buf, tile, x, y, color);
    }
}

fn fill_rect(buf: &mut [u8], tile: usize, x0: u32, y0: u32, x1: u32, y1: u32, color: [f32; 3]) {
    for y in y0..=y1.min(APPEARANCE_TILE_SIZE - 1) {
        hline(buf, tile, y, x0, x1, color);
    }
}

fn disc(buf: &mut [u8], tile: usize, cx: f32, cy: f32, radius: f32, color: [f32; 3]) {
    let lo_x = (cx - radius).floor().max(0.0) as u32;
    let hi_x = (cx + radius).ceil().min(APPEARANCE_TILE_SIZE as f32 - 1.0) as u32;
    let lo_y = (cy - radius).floor().max(0.0) as u32;
    let hi_y = (cy + radius).ceil().min(APPEARANCE_TILE_SIZE as f32 - 1.0) as u32;
    for y in lo_y..=hi_y {
        for x in lo_x..=hi_x {
            let dx = x as f32 - cx;
            let dy = y as f32 - cy;
            if dx * dx + dy * dy <= radius * radius {
                set_px(buf, tile, x, y, color);
            }
        }
    }
}

/// Shared structural detail layer: cloth weave, leather grain and seam AO.
fn build_detail_mask() -> Vec<u8> {
    let size = APPEARANCE_ATLAS_SIZE;
    let mut mask = vec![240u8; (size * size) as usize];
    for tile in 0..APPEARANCE_TILE_COUNT {
        let (ox, oy) = tile_origin(tile);
        for y in 0..APPEARANCE_TILE_SIZE {
            for x in 0..APPEARANCE_TILE_SIZE {
                let weave = if (x / 2 + y / 2) % 2 == 0 { 6.0 } else { -4.0 };
                let grain = (hash01(x / 2, y / 2, 977 + tile as u32) - 0.5) * 14.0;
                let edge = x.min(y).min(APPEARANCE_TILE_SIZE - 1 - x);
                let edge = edge.min(APPEARANCE_TILE_SIZE - 1 - y) as f32;
                let seam = -14.0 * (1.0 - (edge / 6.0).min(1.0));
                let value = (240.0 + weave + grain + seam).clamp(224.0, 255.0) as u8;
                mask[((oy + y) * size + ox + x) as usize] = value;
            }
        }
    }
    mask
}

fn paint_tile_albedo(buf: &mut [u8], tile: usize, spec: &TilePaint, seed: u32, detail: &[u8]) {
    let base = as_f32(spec.rgb);
    let tile_seed = seed.wrapping_add(tile as u32 * 7);
    let (ox, oy) = tile_origin(tile);

    for y in 0..APPEARANCE_TILE_SIZE {
        for x in 0..APPEARANCE_TILE_SIZE {
            let noise = hash01(x / 2, y / 2, tile_seed);
            let color = match spec.pattern {
                Pattern::Skin => {
                    let mut c = mix(base, scale_f32(base, 0.90), 0.45 * noise);
                    if hash01(x, y, seed.wrapping_add(5)) > 0.86 {
                        c = mix(c, scale_f32(base, 1.06), 0.5);
                    }
                    c
                }
                Pattern::Stubble => {
                    let mut c = mix(base, scale_f32(base, 0.72), 0.4 + 0.4 * noise);
                    if hash01(x, y, seed.wrapping_add(11)) > 0.62 {
                        c = mix(c, [34.0, 30.0, 30.0], 0.55);
                    }
                    c
                }
                Pattern::Hair => {
                    let streak = 0.5
                        + 0.5 * ((x as f32 * 0.9 + hash01(0, y / 6, seed) * 6.0).sin() + 1.0) * 0.5;
                    let mut c = mix(base, scale_f32(base, 1.45), 0.55 * streak);
                    if hash01(x, y, seed.wrapping_add(31)) > 0.93 {
                        c = mix(c, scale_f32(base, 1.9), 0.5);
                    }
                    c
                }
                Pattern::Eye => {
                    let d =
                        (((x as f32 - 32.0).powi(2) + (y as f32 - 30.0).powi(2)).sqrt()).max(0.001);
                    let mut c = mix([16.0, 17.0, 20.0], [46.0, 40.0, 34.0], (d / 26.0).min(1.0));
                    if d < 10.0 {
                        c = mix(c, base, 0.7);
                    }
                    if d < 3.2 {
                        c = [232.0, 236.0, 240.0];
                    }
                    c
                }
                Pattern::Weave => {
                    let w = if (x / 2 + y / 2) % 2 == 0 { 1.0 } else { 0.94 };
                    let mut c = mix(base, scale_f32(base, w), 0.5);
                    if x % 8 == 0 || y % 8 == 0 {
                        c = mix(c, scale_f32(base, 0.88), 0.35);
                    }
                    c
                }
                Pattern::Padded => {
                    let band = (y / 11) % 2;
                    let mut c = mix(
                        base,
                        scale_f32(base, 0.86),
                        if band == 1 { 0.45 } else { 0.0 },
                    );
                    if y % 11 == 0 {
                        c = mix(c, scale_f32(base, 0.72), 0.7);
                    }
                    if x % 16 == 0 && y % 11 < 3 {
                        c = mix(c, scale_f32(base, 1.18), 0.5);
                    }
                    c
                }
                Pattern::Tactical => {
                    let grid = if x % 9 == 0 || y % 9 == 0 { 0.90 } else { 1.0 };
                    let mut c = mix(base, scale_f32(base, grid), 0.6);
                    if noise > 0.84 {
                        c = mix(c, scale_f32(base, 1.14), 0.4);
                    }
                    c
                }
                Pattern::Hoodie => {
                    let mut c = mix(base, scale_f32(base, 0.85), 0.35 * noise);
                    if (x + y) % 7 == 0 {
                        c = mix(c, [base[0] + 16.0, base[1] + 14.0, base[2] + 20.0], 0.25);
                    }
                    c
                }
                Pattern::Denim => {
                    let twill = if (x + y) % 5 < 2 { 0.92 } else { 1.04 };
                    let mut c = mix(base, scale_f32(base, twill), 0.6);
                    if noise > 0.90 {
                        c = mix(c, scale_f32(base, 1.22), 0.35);
                    }
                    c
                }
                Pattern::Leather => {
                    let mut c = mix(
                        base,
                        [base[0] + 26.0, base[1] + 20.0, base[2] + 16.0],
                        0.35 * noise,
                    );
                    if hash01(x / 6, y / 6, seed.wrapping_add(19)) > 0.88 {
                        c = mix(c, scale_f32(base, 0.82), 0.6);
                    }
                    c
                }
                Pattern::Canvas => {
                    let w = if (x / 3 + y / 3) % 2 == 0 { 1.0 } else { 0.96 };
                    let mut c = mix(base, scale_f32(base, w), 0.5);
                    if noise > 0.87 {
                        c = mix(c, scale_f32(base, 0.86), 0.4);
                    }
                    c
                }
                Pattern::Chrome => {
                    let sheen =
                        0.5 + 0.34 * ((x as f32 * 0.18 + y as f32 * 0.07).sin() + 1.0) * 0.5;
                    let mut c = mix(scale_f32(base, 0.72), base, sheen);
                    if y % 7 == 0 {
                        c = mix(c, scale_f32(base, 1.20), 0.35);
                    }
                    c
                }
                Pattern::Metal => {
                    let mut c = mix(base, scale_f32(base, 1.12), 0.4 * noise);
                    if x % 13 == 0 && hash01(x, y / 4, seed.wrapping_add(29)) > 0.5 {
                        c = mix(c, scale_f32(base, 1.25), 0.4);
                    }
                    c
                }
                Pattern::Neon => {
                    let glow = (1.0 - (y as f32 - 32.0).abs() / 32.0).max(0.0);
                    let mut c = mix(base, [255.0, 255.0, 255.0], 0.34 * glow * glow);
                    if x < 3 || y < 3 || x > 60 || y > 60 {
                        c = mix(c, [10.0, 10.0, 12.0], 0.55);
                    }
                    c
                }
                Pattern::Rubber => {
                    let mut c = mix([18.0, 20.0, 24.0], [40.0, 43.0, 48.0], 0.3 * noise);
                    if y % 8 < 3 {
                        c = mix(c, [12.0, 13.0, 16.0], 0.6);
                    }
                    if x % 8 < 2 && y % 8 >= 3 {
                        c = mix(c, [48.0, 50.0, 56.0], 0.35);
                    }
                    c
                }
                Pattern::Label => {
                    let mut c = mix(base, scale_f32(base, 1.16), 0.5 * noise);
                    if x < 3 || y < 3 || x > 60 || y > 60 {
                        c = mix(c, scale_f32(base, 0.55), 0.7);
                    }
                    if (20..44).contains(&y) && x % 9 < 2 {
                        c = mix(c, [34.0, 36.0, 40.0], 0.7);
                    }
                    c
                }
            };
            if spec.pattern == Pattern::Eye {
                set_px(buf, tile, x, y, color);
                continue;
            }
            let mask = detail[((oy + y) * APPEARANCE_ATLAS_SIZE + ox + x) as usize] as f32;
            let gain = 0.88 + ((mask - 224.0) / 31.0) * 0.18;
            set_px(buf, tile, x, y, scale_f32(color, gain));
        }
    }

    // Per-material detail pass (seams, stitching, label plates).
    match spec.pattern {
        Pattern::Weave | Pattern::Tactical => {
            hline(buf, tile, 18, 4, 59, scale_f32(base, 0.84));
        }
        Pattern::Padded => {
            let mut y = 5;
            while y < 64 {
                hline(buf, tile, y, 3, 60, scale_f32(base, 1.14));
                y += 22;
            }
        }
        Pattern::Canvas => {
            hline(buf, tile, 2, 2, 61, scale_f32(base, 0.72));
            hline(buf, tile, 61, 2, 61, scale_f32(base, 0.72));
        }
        Pattern::Denim => {
            let mut y = 2;
            while y < 64 {
                hline(buf, tile, y, 2, 61, scale_f32(base, 0.90));
                y += 16;
            }
        }
        Pattern::Leather => {
            let mut y = 6;
            while y < 64 {
                hline(buf, tile, y, 2, 61, scale_f32(base, 0.88));
                y += 21;
            }
        }
        Pattern::Neon => {
            hline(buf, tile, 32, 2, 61, [255.0, 255.0, 255.0]);
        }
        Pattern::Label => {
            fill_rect(buf, tile, 6, 8, 57, 10, scale_f32(base, 0.6));
            fill_rect(buf, tile, 6, 8, 8, 40, scale_f32(base, 0.6));
        }
        _ => {}
    }
}

fn scale_f32(rgb: [f32; 3], factor: f32) -> [f32; 3] {
    [rgb[0] * factor, rgb[1] * factor, rgb[2] * factor]
}

fn paint_tile_orm(buf: &mut [u8], tile: usize, spec: &TilePaint, seed: u32) {
    let tile_seed = seed.wrapping_add(tile as u32 * 13);
    for y in 0..APPEARANCE_TILE_SIZE {
        for x in 0..APPEARANCE_TILE_SIZE {
            let edge = x
                .min(y)
                .min(APPEARANCE_TILE_SIZE - 1 - x)
                .min(APPEARANCE_TILE_SIZE - 1 - y) as f32;
            let ao = 0.70 + 0.30 * (edge / 10.0).min(1.0);
            let noise = (hash01(x / 4, y / 4, tile_seed) - 0.5) * 0.08;
            let rough = (spec.roughness + noise).clamp(0.0, 1.0);
            let metal = (spec.metallic + noise * 0.5).clamp(0.0, 1.0);
            set_px(buf, tile, x, y, [ao * 255.0, rough * 255.0, metal * 255.0]);
        }
    }
}

// ---------------------------------------------------------------------------
// Material cache + upload seam
// ---------------------------------------------------------------------------

/// Uploads one baked palette and returns its `Renderer` material id.
///
/// This is the single integration point for the renderer workstream: the
/// production adapter is [`RendererTextureUploader`]; a test double only has to
/// hand back monotonically increasing ids.
pub trait TextureUploader {
    /// Creates the PBR material for `appearance` from `bake` and returns its id.
    fn upload_appearance_material(
        &mut self,
        appearance: &CharacterAppearance,
        bake: &PaletteBake,
    ) -> usize;
}

/// `TextureUploader` over the existing `Renderer` / `PbrMaterial` API.
///
/// The albedo goes up as sRGB RGBA and the ORM as linear RGBA, exactly like
/// `PbrMaterial::from_rgba_images` does for the baked character atlases. If the
/// rendering workstream lands a dedicated `Renderer::upload_appearance_atlas`
/// helper, only this adapter body changes.
pub struct RendererTextureUploader<'a> {
    renderer: &'a mut Renderer,
}

impl<'a> RendererTextureUploader<'a> {
    /// Borrows a renderer for the duration of one cache miss.
    pub fn new(renderer: &'a mut Renderer) -> Self {
        Self { renderer }
    }
}

impl TextureUploader for RendererTextureUploader<'_> {
    fn upload_appearance_material(
        &mut self,
        _appearance: &CharacterAppearance,
        bake: &PaletteBake,
    ) -> usize {
        let material = PbrMaterial::from_rgba_images(
            &self.renderer.ctx.device,
            &self.renderer.ctx.queue,
            &self.renderer.mat_layout,
            Some((bake.width, bake.height, bake.albedo.as_slice())),
            None,
            Some((bake.width, bake.height, bake.orm.as_slice())),
            Vec3::ONE,
            1.0,
            0.0,
        );
        self.renderer.add_material(material)
    }
}

/// `CharacterAppearance -> material_id` cache with a hard 128 variant cap.
///
/// Lookups are exact (the key is the sanitised appearance), so the same civilian
/// spawning twice shares one atlas. A miss bakes a fresh 512 KiB palette, uploads
/// it and evicts the least recently used variant when the cap is reached.
#[derive(Debug)]
pub struct AppearanceMaterialCache {
    capacity: usize,
    ids: HashMap<CharacterAppearance, usize>,
    lru: VecDeque<CharacterAppearance>,
    evictions: u64,
    uploads: u64,
    baker: PaletteBaker,
}

impl Default for AppearanceMaterialCache {
    fn default() -> Self {
        Self::new(PALETTE_CACHE_CAP)
    }
}

impl AppearanceMaterialCache {
    /// Creates a cache holding at most `capacity` variants.
    pub fn new(capacity: usize) -> Self {
        Self {
            capacity: capacity.max(1),
            ids: HashMap::new(),
            lru: VecDeque::new(),
            evictions: 0,
            uploads: 0,
            baker: PaletteBaker::new(),
        }
    }

    /// Material id for `appearance`, baking and uploading on a miss.
    pub fn material_for<U: TextureUploader>(
        &mut self,
        appearance: &CharacterAppearance,
        uploader: &mut U,
    ) -> usize {
        let key = appearance.sanitized();
        if let Some(id) = self.ids.get(&key).copied() {
            self.touch(key);
            return id;
        }
        let bake = self.baker.bake(&key);
        let id = uploader.upload_appearance_material(&key, &bake);
        self.uploads += 1;
        if self.ids.len() >= self.capacity {
            if let Some(evicted) = self.lru.pop_front() {
                self.ids.remove(&evicted);
                self.evictions += 1;
            }
        }
        self.ids.insert(key, id);
        self.lru.push_back(key);
        id
    }

    /// Cached material id without baking anything.
    pub fn cached(&self, appearance: &CharacterAppearance) -> Option<usize> {
        self.ids.get(&appearance.sanitized()).copied()
    }

    /// Cached variant count.
    pub fn len(&self) -> usize {
        self.ids.len()
    }

    /// True when nothing has been baked yet.
    pub fn is_empty(&self) -> bool {
        self.ids.is_empty()
    }

    /// Hard cap on cached variants.
    pub fn capacity(&self) -> usize {
        self.capacity
    }

    /// Evicted variant count.
    pub fn evictions(&self) -> u64 {
        self.evictions
    }

    /// Successful upload count.
    pub fn uploads(&self) -> u64 {
        self.uploads
    }

    /// GPU bytes held by the cached variants (albedo + ORM, no mip chain).
    pub fn texture_bytes(&self) -> usize {
        self.ids.len() * GPU_BYTES_PER_VARIANT
    }

    /// Drops every mapping (the renderer keeps the uploaded materials alive).
    pub fn clear(&mut self) {
        self.ids.clear();
        self.lru.clear();
    }

    fn touch(&mut self, key: CharacterAppearance) {
        if let Some(pos) = self.lru.iter().position(|entry| *entry == key) {
            self.lru.remove(pos);
        }
        self.lru.push_back(key);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Default)]
    struct MockUploader {
        calls: usize,
        seen: Vec<CharacterAppearance>,
    }

    impl TextureUploader for MockUploader {
        fn upload_appearance_material(
            &mut self,
            appearance: &CharacterAppearance,
            bake: &PaletteBake,
        ) -> usize {
            assert_eq!(bake.albedo.len(), GPU_BYTES_PER_VARIANT / 2);
            assert_eq!(bake.orm.len(), GPU_BYTES_PER_VARIANT / 2);
            self.calls += 1;
            self.seen.push(*appearance);
            1000 + self.calls
        }
    }

    #[test]
    fn bake_is_256x256_with_sixteen_tiles_of_detail() {
        let bake = bake_appearance(&CharacterAppearance::DEFAULT);
        assert_eq!(bake.width, 256);
        assert_eq!(bake.height, 256);
        assert_eq!(bake.albedo.len(), 256 * 256 * 4);
        assert_eq!(bake.orm.len(), 256 * 256 * 4);
        assert_eq!(bake.memory_bytes(), 524_288);
        assert!(bake.albedo.chunks_exact(4).all(|px| px[3] == 255));

        // Every one of the 16 tiles carries grain (more than one colour) so the
        // palette never collapses into flat blocks.
        for tile in 0..APPEARANCE_TILE_COUNT {
            let (ox, oy) = tile_origin(tile);
            let first = bake.texel(false, ox + 4, oy + 4);
            let mut varied = false;
            for y in (0..APPEARANCE_TILE_SIZE).step_by(7) {
                for x in (0..APPEARANCE_TILE_SIZE).step_by(7) {
                    if bake.texel(false, ox + x, oy + y) != first {
                        varied = true;
                    }
                }
            }
            assert!(varied, "tile {tile} is flat");
        }
    }

    #[test]
    fn bake_is_deterministic_per_appearance() {
        let app = CharacterAppearance {
            base_rig_id: 3,
            skin_tone_idx: 4,
            hair_color_idx: 6,
            top_palette_idx: 12,
            bottom_palette_idx: 5,
            accent_idx: 2,
            headwear_id: 2,
            back_gear_id: 1,
            build_preset: 2,
        };
        let baker = PaletteBaker::new();
        assert_eq!(baker.bake(&app), baker.bake(&app));
        assert_eq!(baker.bake(&app), bake_appearance(&app));
    }

    #[test]
    fn selectors_repaint_the_matching_tiles_only() {
        let base = bake_appearance(&CharacterAppearance::DEFAULT);
        let tile_center = |bake: &PaletteBake, tile: usize| {
            let (ox, oy) = tile_origin(tile);
            bake.texel(false, ox + 32, oy + 32)
        };

        let deep_skin = CharacterAppearance {
            skin_tone_idx: 6,
            ..CharacterAppearance::DEFAULT
        };
        let bake = bake_appearance(&deep_skin);
        assert_ne!(
            tile_center(&base, tile::SKIN),
            tile_center(&bake, tile::SKIN),
            "skin selector repaints tile 0"
        );
        assert_eq!(
            tile_center(&base, tile::GARMENT_MAIN),
            tile_center(&bake, tile::GARMENT_MAIN),
            "skin selector leaves the garment tile alone"
        );

        let silver_hair = CharacterAppearance {
            hair_color_idx: 4,
            ..CharacterAppearance::DEFAULT
        };
        let bake = bake_appearance(&silver_hair);
        assert_ne!(
            tile_center(&base, tile::HAIR),
            tile_center(&bake, tile::HAIR),
            "hair selector repaints tile 2"
        );

        let jeans = CharacterAppearance {
            bottom_palette_idx: 3,
            ..CharacterAppearance::DEFAULT
        };
        let bake = bake_appearance(&jeans);
        assert_ne!(
            tile_center(&base, tile::TROUSER_DENIM),
            tile_center(&bake, tile::TROUSER_DENIM),
            "bottom selector repaints tile 13"
        );

        let neon = CharacterAppearance {
            accent_idx: 2,
            ..CharacterAppearance::DEFAULT
        };
        let bake = bake_appearance(&neon);
        assert_ne!(
            tile_center(&base, tile::GARMENT_ACCENT),
            tile_center(&bake, tile::GARMENT_ACCENT),
            "accent selector repaints tile 6"
        );
    }

    #[test]
    fn orm_channels_stay_in_range_and_follow_the_material_family() {
        let bake = bake_appearance(&CharacterAppearance::DEFAULT);
        let (ox, oy) = tile_origin(tile::SKIN);
        let skin = bake.texel(true, ox + 32, oy + 32);
        assert!(skin[1] > 150, "skin roughness should be high: {skin:?}");
        assert!(skin[2] < 8, "skin is dielectric: {skin:?}");

        let (cx, cy) = tile_origin(tile::CHROME);
        let chrome = bake.texel(true, cx + 32, cy + 32);
        assert!(chrome[2] > 200, "chrome is metallic: {chrome:?}");
        assert!(chrome[1] < 80, "chrome is smooth: {chrome:?}");

        // Seam AO: the tile border is darker than the tile centre.
        let (px, py) = tile_origin(tile::GARMENT_MAIN);
        let border = bake.texel(true, px, py + 32)[0];
        let center = bake.texel(true, px + 32, py + 32)[0];
        assert!(border < center, "tile seam AO {border} < {center}");
        assert!(center >= 240, "flat tile AO should be near white: {center}");
    }

    #[test]
    fn detail_mask_is_shared_and_256_square() {
        let baker = PaletteBaker::new();
        assert_eq!(baker.detail_mask().len(), 256 * 256);
        assert!(baker.detail_mask().iter().all(|v| (224..=255).contains(v)));
        // Reuses one mask for every bake so 128 variants only cost one 64 KiB layer.
        let a = baker.bake(&CharacterAppearance::DEFAULT);
        let b = baker.bake(&CharacterAppearance {
            skin_tone_idx: 5,
            ..CharacterAppearance::DEFAULT
        });
        assert_ne!(a.albedo, b.albedo);
    }

    #[test]
    fn cache_serves_repeats_without_rebaking() {
        let mut cache = AppearanceMaterialCache::new(PALETTE_CACHE_CAP);
        let mut uploader = MockUploader::default();
        let app = CharacterAppearance::DEFAULT;
        let first = cache.material_for(&app, &mut uploader);
        let second = cache.material_for(&app, &mut uploader);
        assert_eq!(first, second);
        assert_eq!(uploader.calls, 1);
        assert_eq!(cache.len(), 1);
        assert_eq!(cache.evictions(), 0);
        assert_eq!(cache.uploads(), 1);
        assert_eq!(cache.cached(&app), Some(first));

        // Attachment switches do not repaint, but they are distinct keys.
        let hatted = CharacterAppearance {
            headwear_id: 4,
            ..CharacterAppearance::DEFAULT
        };
        assert_ne!(cache.material_for(&hatted, &mut uploader), first);
        assert_eq!(uploader.calls, 2);
        assert_eq!(cache.len(), 2);
    }

    #[test]
    fn cache_caps_at_128_variants_and_evicts_the_oldest() {
        let mut cache = AppearanceMaterialCache::new(PALETTE_CACHE_CAP);
        let mut uploader = MockUploader::default();
        let mut appearances = Vec::new();
        for index in 0..200u32 {
            let app = CharacterAppearance {
                base_rig_id: 0,
                skin_tone_idx: (index % 7) as u8,
                hair_color_idx: (index / 7 % 9) as u8,
                top_palette_idx: (index / 63 % 17) as u8,
                bottom_palette_idx: 0,
                accent_idx: 0,
                headwear_id: 0,
                back_gear_id: 0,
                build_preset: 0,
            };
            appearances.push(app);
            cache.material_for(&app, &mut uploader);
        }
        assert_eq!(cache.len(), PALETTE_CACHE_CAP);
        assert_eq!(cache.uploads(), 200);
        assert_eq!(cache.evictions(), 200 - PALETTE_CACHE_CAP as u64);
        assert_eq!(
            cache.texture_bytes(),
            PALETTE_CACHE_CAP * GPU_BYTES_PER_VARIANT
        );
        assert_eq!(cache.texture_bytes(), 64 * 1024 * 1024);
        // The oldest variant was dropped, the newest is resident.
        assert_eq!(cache.cached(&appearances[0]), None);
        assert!(cache.cached(appearances.last().unwrap()).is_some());
    }

    #[test]
    fn cache_keys_on_the_sanitised_appearance() {
        let mut cache = AppearanceMaterialCache::new(8);
        let mut uploader = MockUploader::default();
        let valid = CharacterAppearance::DEFAULT;
        let hostile = CharacterAppearance {
            base_rig_id: 200,
            skin_tone_idx: 200,
            hair_color_idx: 200,
            top_palette_idx: 200,
            bottom_palette_idx: 200,
            accent_idx: 200,
            headwear_id: 200,
            back_gear_id: 200,
            build_preset: 200,
        };
        let a = cache.material_for(&valid, &mut uploader);
        let b = cache.material_for(&hostile, &mut uploader);
        assert_ne!(a, b, "clamped selectors produce a different look");
        assert_eq!(uploader.seen.len(), 2);
        assert!(uploader.seen.iter().all(|app| app.is_valid()));
        assert_eq!(cache.len(), 2);
    }

    #[test]
    fn palette_tables_cover_every_selector_value() {
        assert_eq!(
            SKIN_TONES.len(),
            crate::character_custom::SKIN_TONE_COUNT as usize
        );
        assert_eq!(
            HAIR_COLORS.len(),
            crate::character_custom::HAIR_COLOR_COUNT as usize
        );
        assert_eq!(
            TOP_PALETTES.len(),
            crate::character_custom::TOP_PALETTE_COUNT as usize
        );
        assert_eq!(
            BOTTOM_PALETTES.len(),
            crate::character_custom::BOTTOM_PALETTE_COUNT as usize
        );
        assert_eq!(
            ACCENT_PALETTES.len(),
            crate::character_custom::ACCENT_COUNT as usize
        );
        // Every selector value paints the garment tile differently.
        let garment = |top: u8| {
            let bake = bake_appearance(&CharacterAppearance {
                top_palette_idx: top,
                ..CharacterAppearance::DEFAULT
            });
            let (ox, oy) = tile_origin(tile::GARMENT_MAIN);
            bake.texel(false, ox + 32, oy + 32)
        };
        let mut seen = Vec::new();
        for top in 0..crate::character_custom::TOP_PALETTE_COUNT {
            seen.push(garment(top));
        }
        for (index, color) in seen.iter().enumerate() {
            assert!(
                !seen[..index].contains(color),
                "top palette {index} duplicates an earlier colourway"
            );
        }
    }
}
