#!/usr/bin/env python3
"""Generate the four v0.2.2 Fixer NPCs as CS3 17-bone rigged GLBs.

The Fixers are authored procedurally here (no third-party art, CC0 1.0) so the
whole cast ships as source and can be re-baked at any time:

  assets/characters/<id>/<id>.glb     single mesh / single primitive / single material
  assets/characters/<id>/albedo.png   sRGB palette atlas (also embedded in the GLB)
  assets/characters/<id>/rough.png    ORM atlas, R=AO G=roughness B=metallic

Rig contract (matches `crates/GTCSA/src/character_rig.rs`):
  * exactly 17 joints in canonical order, identity rest rotations, bind pose,
  * JOINTS_0 (u8) + WEIGHTS_0 (f32) with <=4 influences per vertex,
  * 1.80 m tall, feet on y=0, hips over the origin, +Z forward, +X character-left,
  * one drawn surface: every face samples a tile of the 256x256, 16-tile atlas,
    so the runtime gets one material and one draw call per character.

The sibling `albedo.png` / `rough.png` copies let `PbrMaterial::from_dir_or_solid`
load a Fixer exactly like a weapon folder, while the embedded copies keep
`RiggedCharacter::load` (gltf::import) self-contained.

Usage:
  python3 tools/gen_fixer_characters.py                  # write assets/characters/**
  python3 tools/gen_fixer_characters.py --preview /tmp   # also CPU reference renders
  python3 tools/gen_fixer_characters.py --only zero_nine

No third-party Python packages are required. Texture primitives are shared with
`tools/gen_loot_props.py` (`Canvas`, `tile_uv`, noise helpers).
"""

from __future__ import annotations

import argparse
import json
import math
import os
import struct
import sys
import zlib

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from gen_loot_props import Canvas, hash01, mix, tile_uv  # noqa: E402

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
CHAR_DIR = os.path.join(ROOT, "assets", "characters")

TEX_SIZE = 256
TILE_SIZE = 64
TILE_COLS = TEX_SIZE // TILE_SIZE

LICENSE = "CC0-1.0"
AUTHOR = "GTCSA team (procedural)"
TARGET_HEIGHT = 1.80

# ---------------------------------------------------------------------------
# CS3 canonical skeleton (must match BONE_* constants in character_rig.rs)
# ---------------------------------------------------------------------------
BONE_NAMES = [
    "Hips", "Spine", "Chest", "Neck", "Head",
    "UpperArmL", "ForeArmL", "HandL", "UpperArmR", "ForeArmR", "HandR",
    "ThighL", "ShinL", "ThighR", "ShinR", "FootL", "FootR",
]
BONE_PARENT = [
    None, 0, 1, 2, 3,
    2, 5, 6, 2, 8, 9,
    0, 11, 0, 13, 12, 14,
]
BONE_INDEX = {name: i for i, name in enumerate(BONE_NAMES)}

# ---------------------------------------------------------------------------
# Palette atlas tiles
# ---------------------------------------------------------------------------
(SKIN, SKIN_DARK, HAIR, EYE, CLOTH_MAIN, CLOTH_SECOND, CLOTH_ACCENT,
 LEATHER, METAL, DARK_METAL, NEON_A, NEON_B, FABRIC, TROUSER, RUBBER,
 DETAIL) = range(16)

TILE_NAMES = {
    SKIN: "skin", SKIN_DARK: "stubble", HAIR: "hair", EYE: "eye",
    CLOTH_MAIN: "garment_main", CLOTH_SECOND: "garment_secondary",
    CLOTH_ACCENT: "garment_accent", LEATHER: "leather", METAL: "chrome",
    DARK_METAL: "dark_metal", NEON_A: "neon_cyan", NEON_B: "neon_magenta",
    FABRIC: "canvas_fabric", TROUSER: "trouser_denim", RUBBER: "rubber",
    DETAIL: "detail_trim",
}

# (rgb, roughness, metallic, pattern)
BASE_TILES = {
    SKIN: ((198, 152, 122), 0.74, 0.0, "skin"),
    SKIN_DARK: ((116, 84, 66), 0.80, 0.0, "stubble"),
    HAIR: ((38, 34, 34), 0.62, 0.0, "hair"),
    EYE: ((22, 24, 28), 0.20, 0.0, "eye"),
    CLOTH_MAIN: ((68, 72, 82), 0.86, 0.0, "weave"),
    CLOTH_SECOND: ((44, 46, 54), 0.88, 0.0, "weave"),
    CLOTH_ACCENT: ((142, 58, 68), 0.82, 0.0, "weave"),
    LEATHER: ((44, 36, 30), 0.70, 0.0, "leather"),
    METAL: ((152, 160, 170), 0.22, 1.0, "chrome"),
    DARK_METAL: ((54, 58, 66), 0.42, 0.90, "metal"),
    NEON_A: ((58, 240, 228), 0.30, 0.0, "neon"),
    NEON_B: ((250, 54, 150), 0.32, 0.0, "neon"),
    FABRIC: ((198, 192, 178), 0.86, 0.0, "canvas"),
    TROUSER: ((48, 52, 60), 0.88, 0.0, "denim"),
    RUBBER: ((26, 28, 32), 0.92, 0.0, "rubber"),
    DETAIL: ((172, 142, 74), 0.45, 0.60, "label"),
}


def palette(**overrides):
    """Return a full 16-tile palette with per-character overrides."""
    tiles = dict(BASE_TILES)
    for key, value in overrides.items():
        tiles[globals()[key]] = value
    return tiles


# ---------------------------------------------------------------------------
# Atlas painting
# ---------------------------------------------------------------------------
def _pat_noise(x, y, seed, scale=2):
    return hash01(x // scale, y // scale, seed)


def paint_albedo_tile(cv, tile, rgb, pattern, seed):
    ox = (tile % TILE_COLS) * TILE_SIZE
    oy = (tile // TILE_COLS) * TILE_SIZE
    s = TILE_SIZE
    base = tuple(rgb)
    for y in range(s):
        for x in range(s):
            n = _pat_noise(x, y, seed + tile * 7)
            c = base
            if pattern == "skin":
                c = mix(base, (max(0, base[0] - 26), max(0, base[1] - 22), max(0, base[2] - 20)), 0.45 * n)
                if _pat_noise(x, y, seed + 5, 3) > 0.86:
                    c = mix(c, (base[0] + 12, base[1] + 6, base[2] + 4), 0.5)
            elif pattern == "stubble":
                c = mix(base, (max(0, base[0] - 26), max(0, base[1] - 22), max(0, base[2] - 18)), 0.4 + 0.4 * n)
                if hash01(x, y, seed + 11) > 0.62:
                    c = mix(c, (34, 30, 30), 0.55)
            elif pattern == "hair":
                streak = 0.5 + 0.5 * math.sin(x * 0.9 + hash01(0, y // 6, seed) * 6.0)
                c = mix(base, (base[0] + 34, base[1] + 30, base[2] + 28), 0.55 * streak)
                if hash01(x, y, seed + 31) > 0.93:
                    c = mix(c, (base[0] + 56, base[1] + 52, base[2] + 50), 0.5)
            elif pattern == "eye":
                d = math.hypot(x - 32, y - 30)
                c = mix((16, 17, 20), (46, 40, 34), min(1.0, d / 26.0))
                if d < 10:
                    c = mix(c, base, 0.7)
                if d < 3.2:
                    c = (232, 236, 240)
            elif pattern == "weave":
                w = 1.0 if ((x // 2 + y // 2) % 2 == 0) else 0.94
                c = mix(base, (base[0] * w, base[1] * w, base[2] * w), 0.5)
                if x % 8 == 0 or y % 8 == 0:
                    c = mix(c, (base[0] - 10, base[1] - 10, base[2] - 10), 0.35)
            elif pattern == "padded":
                band = (y // 11) % 2
                c = mix(base, (base[0] - 16, base[1] - 14, base[2] - 14), 0.45 if band else 0.0)
                if y % 11 == 0:
                    c = mix(c, (base[0] - 34, base[1] - 30, base[2] - 30), 0.7)
                if x % 16 == 0 and (y % 11) < 3:
                    c = mix(c, (base[0] + 22, base[1] + 20, base[2] + 18), 0.5)
            elif pattern == "tactical":
                grid = 0.9 if (x % 9 == 0 or y % 9 == 0) else 1.0
                c = mix(base, (base[0] * grid, base[1] * grid, base[2] * grid), 0.6)
                if _pat_noise(x, y, seed + 3, 4) > 0.84:
                    c = mix(c, (base[0] + 14, base[1] + 14, base[2] + 12), 0.4)
            elif pattern == "hoodie":
                c = mix(base, (base[0] - 18, base[1] - 16, base[2] - 12), 0.35 * n)
                if (x + y) % 7 == 0:
                    c = mix(c, (base[0] + 16, base[1] + 14, base[2] + 20), 0.25)
            elif pattern == "denim":
                twill = 0.92 if ((x + y) % 5) < 2 else 1.04
                c = mix(base, (base[0] * twill, base[1] * twill, base[2] * twill), 0.6)
                if _pat_noise(x, y, seed + 13, 3) > 0.9:
                    c = mix(c, (base[0] + 22, base[1] + 22, base[2] + 22), 0.35)
            elif pattern == "leather":
                g = _pat_noise(x, y, seed + 17, 2)
                c = mix(base, (base[0] + 26, base[1] + 20, base[2] + 16), 0.35 * g)
                if hash01(x // 6, y // 6, seed + 19) > 0.88:
                    c = mix(c, (base[0] - 12, base[1] - 10, base[2] - 8), 0.6)
            elif pattern == "canvas":
                w = 1.0 if ((x // 3 + y // 3) % 2 == 0) else 0.96
                c = mix(base, (base[0] * w, base[1] * w, base[2] * w), 0.5)
                if _pat_noise(x, y, seed + 23, 5) > 0.87:
                    c = mix(c, (base[0] - 22, base[1] - 20, base[2] - 16), 0.4)
            elif pattern == "chrome":
                sheen = 0.5 + 0.34 * math.sin(x * 0.18 + y * 0.07)
                c = mix((base[0] - 44, base[1] - 44, base[2] - 42), base, sheen)
                if y % 7 == 0:
                    c = mix(c, (base[0] + 40, base[1] + 42, base[2] + 44), 0.35)
            elif pattern == "metal":
                c = mix(base, (base[0] + 16, base[1] + 16, base[2] + 16), 0.4 * n)
                if x % 13 == 0 and hash01(x, y // 4, seed + 29) > 0.5:
                    c = mix(c, (base[0] + 38, base[1] + 38, base[2] + 36), 0.4)
            elif pattern == "neon":
                glow = max(0.0, 1.0 - abs(y - s * 0.5) / (s * 0.5))
                c = mix(base, (255, 255, 255), 0.34 * (glow ** 2))
                if x < 3 or y < 3 or x > s - 4 or y > s - 4:
                    c = mix(c, (10, 10, 12), 0.55)
            elif pattern == "rubber":
                c = mix((18, 20, 24), (40, 43, 48), 0.3 * n)
                if y % 8 < 3:
                    c = mix(c, (12, 13, 16), 0.6)
                if (x % 8 < 2) and (y % 8 >= 3):
                    c = mix(c, (48, 50, 56), 0.35)
            elif pattern == "label":
                c = mix(base, (base[0] + 24, base[1] + 22, base[2] + 18), 0.5 * n)
                if x < 3 or y < 3 or x > s - 4 or y > s - 4:
                    c = mix(c, (base[0] - 60, base[1] - 54, base[2] - 40), 0.7)
                if 20 < y < 44 and x % 9 in (0, 1):
                    c = mix(c, (34, 36, 40), 0.7)
            cv.set(ox + x, oy + y, c)

    # per-tile detail pass
    if pattern == "weave" or pattern == "tactical":
        cv.line(ox + 4, oy + 18, ox + s - 5, oy + 18, (base[0] - 20, base[1] - 20, base[2] - 20))
    elif pattern == "padded":
        for by in range(5, s, 22):
            cv.line(ox + 3, oy + by, ox + s - 4, oy + by, (base[0] + 18, base[1] + 16, base[2] + 16))
    elif pattern == "canvas":
        cv.line(ox + 2, oy + 2, ox + s - 3, oy + 2, (base[0] - 46, base[1] - 44, base[2] - 38))
        cv.line(ox + 2, oy + s - 3, ox + s - 3, oy + s - 3, (base[0] - 46, base[1] - 44, base[2] - 38))
    elif pattern == "denim":
        for sy in range(0, s, 16):
            cv.line(ox + 2, oy + sy + 2, ox + s - 3, oy + sy + 2, (base[0] - 14, base[1] - 14, base[2] - 14))
    elif pattern == "leather":
        for sy in range(6, s, 21):
            cv.line(ox + 2, oy + sy, ox + s - 3, oy + sy + 4, (base[0] - 12, base[1] - 10, base[2] - 8))
    elif pattern == "neon":
        cv.line(ox + 2, oy + s // 2, ox + s - 3, oy + s // 2, (255, 255, 255))
    elif pattern == "label":
        cv.rect(ox + 6, oy + 8, ox + s - 7, oy + 10, (base[0] - 70, base[1] - 62, base[2] - 46))
        cv.rect(ox + 6, oy + 8, ox + 8, oy + 40, (base[0] - 70, base[1] - 62, base[2] - 46))


def paint_orm_tile(cv, tile, rough, metal, seed):
    ox = (tile % TILE_COLS) * TILE_SIZE
    oy = (tile // TILE_COLS) * TILE_SIZE
    s = TILE_SIZE
    for y in range(s):
        for x in range(s):
            edge = min(x, y, s - 1 - x, s - 1 - y)
            ao = 0.70 + 0.30 * min(1.0, edge / 10.0)
            n = (hash01(x // 4, y // 4, seed + tile * 13) - 0.5) * 0.08
            r = max(0.0, min(1.0, rough + n))
            m = max(0.0, min(1.0, metal + n * 0.5))
            cv.set(ox + x, oy + y, (ao * 255.0, r * 255.0, m * 255.0))


def build_textures(palette_tiles, seed):
    albedo = Canvas(TEX_SIZE, TEX_SIZE)
    orm = Canvas(TEX_SIZE, TEX_SIZE)
    for tile in range(16):
        rgb, rough, metal, pattern = palette_tiles[tile]
        paint_albedo_tile(albedo, tile, rgb, pattern, seed)
        paint_orm_tile(orm, tile, rough, metal, seed)
    return albedo, orm


# ---------------------------------------------------------------------------
# Small vector helpers
# ---------------------------------------------------------------------------
def sub(a, b):
    return (a[0] - b[0], a[1] - b[1], a[2] - b[2])


def add(a, b):
    return (a[0] + b[0], a[1] + b[1], a[2] + b[2])


def mul(a, k):
    return (a[0] * k, a[1] * k, a[2] * k)


def dot(a, b):
    return a[0] * b[0] + a[1] * b[1] + a[2] * b[2]


def cross(a, b):
    return (a[1] * b[2] - a[2] * b[1],
            a[2] * b[0] - a[0] * b[2],
            a[0] * b[1] - a[1] * b[0])


def length(v):
    return math.sqrt(dot(v, v))


def norm(v):
    n = length(v)
    if n < 1e-9:
        return (0.0, 1.0, 0.0)
    return (v[0] / n, v[1] / n, v[2] / n)


def lerp(a, b, t):
    return (a[0] + (b[0] - a[0]) * t,
            a[1] + (b[1] - a[1]) * t,
            a[2] + (b[2] - a[2]) * t)


def point_seg_dist(p, a, b):
    ab = sub(b, a)
    denom = dot(ab, ab)
    t = 0.0 if denom < 1e-9 else max(0.0, min(1.0, dot(sub(p, a), ab) / denom))
    return length(sub(p, add(a, mul(ab, t))))


# ---------------------------------------------------------------------------
# Skinned mesh builder (bind-pose space, +Z forward, +X character-left)
# ---------------------------------------------------------------------------
class SkinnedMesh:
    def __init__(self):
        self.verts = []
        self.normals = []
        self.uvs = []
        self.bones = []   # allowed bone names per vertex, resolved to weights later
        self.tris = []    # (i0, i1, i2)

    # -- low level ---------------------------------------------------------
    def _push(self, p, n, uv, bones):
        self.verts.append(p)
        self.normals.append(n)
        self.uvs.append(uv)
        self.bones.append(bones)
        return len(self.verts) - 1

    def _face(self, corners, tile, bones, outward):
        """corners: [(pos, normal)] in 3 or 4 points; winding fixed by `outward`."""
        if len(corners) >= 3:
            geo = cross(sub(corners[1][0], corners[0][0]),
                        sub(corners[-1][0], corners[0][0]))
            if dot(geo, outward) < 0.0:
                corners = [corners[0]] + list(reversed(corners[1:]))
        uv_corners = ([(0.0, 0.0), (1.0, 0.0), (1.0, 1.0)] if len(corners) == 3
                      else [(0.0, 0.0), (1.0, 0.0), (1.0, 1.0), (0.0, 1.0)])
        ids = [self._push(p, n, tile_uv(tile, u, v), bones)
               for (p, n), (u, v) in zip(corners, uv_corners)]
        for k in range(1, len(ids) - 1):
            self.tris.append((ids[0], ids[k], ids[k + 1]))

    def flat_quad(self, a, b, c, d, tile, bones, outward):
        n = norm(cross(sub(b, a), sub(d, a)))
        if dot(n, outward) < 0.0:
            n = mul(n, -1.0)
        self._face([(a, n), (b, n), (c, n), (d, n)], tile, bones, outward)

    def flat_tri(self, a, b, c, tile, bones, outward):
        n = norm(cross(sub(b, a), sub(c, a)))
        if dot(n, outward) < 0.0:
            n = mul(n, -1.0)
        self._face([(a, n), (b, n), (c, n)], tile, bones, outward)

    # -- primitives --------------------------------------------------------
    def box(self, center, size, tile, bones, tile_top=None, tile_bottom=None):
        cx, cy, cz = center
        hx, hy, hz = size[0] * 0.5, size[1] * 0.5, size[2] * 0.5
        top = tile if tile_top is None else tile_top
        bottom = tile if tile_bottom is None else tile_bottom
        self.flat_quad((cx - hx, cy + hy, cz - hz), (cx + hx, cy + hy, cz - hz),
                       (cx + hx, cy + hy, cz + hz), (cx - hx, cy + hy, cz + hz),
                       top, bones, (0.0, 1.0, 0.0))
        self.flat_quad((cx - hx, cy - hy, cz - hz), (cx + hx, cy - hy, cz - hz),
                       (cx + hx, cy - hy, cz + hz), (cx - hx, cy - hy, cz + hz),
                       bottom, bones, (0.0, -1.0, 0.0))
        self.flat_quad((cx - hx, cy - hy, cz + hz), (cx + hx, cy - hy, cz + hz),
                       (cx + hx, cy + hy, cz + hz), (cx - hx, cy + hy, cz + hz),
                       tile, bones, (0.0, 0.0, 1.0))
        self.flat_quad((cx - hx, cy - hy, cz - hz), (cx + hx, cy - hy, cz - hz),
                       (cx + hx, cy + hy, cz - hz), (cx - hx, cy + hy, cz - hz),
                       tile, bones, (0.0, 0.0, -1.0))
        self.flat_quad((cx - hx, cy - hy, cz - hz), (cx - hx, cy - hy, cz + hz),
                       (cx - hx, cy + hy, cz + hz), (cx - hx, cy + hy, cz - hz),
                       tile, bones, (-1.0, 0.0, 0.0))
        self.flat_quad((cx + hx, cy - hy, cz - hz), (cx + hx, cy - hy, cz + hz),
                       (cx + hx, cy + hy, cz + hz), (cx + hx, cy + hy, cz - hz),
                       tile, bones, (1.0, 0.0, 0.0))

    def taper(self, x, z, y0, y1, w0, d0, w1, d1, tile, bones,
              tile_top=None, tile_bottom=None, top_offset=(0.0, 0.0)):
        """Frustum box: rectangular cross-section changing with height."""
        top = tile if tile_top is None else tile_top
        bottom = tile if tile_bottom is None else tile_bottom
        x1 = x + top_offset[0]
        z1 = z + top_offset[1]
        b = [(x - w0 * 0.5, y0, z - d0 * 0.5), (x + w0 * 0.5, y0, z - d0 * 0.5),
             (x + w0 * 0.5, y0, z + d0 * 0.5), (x - w0 * 0.5, y0, z + d0 * 0.5)]
        t = [(x1 - w1 * 0.5, y1, z1 - d1 * 0.5), (x1 + w1 * 0.5, y1, z1 - d1 * 0.5),
             (x1 + w1 * 0.5, y1, z1 + d1 * 0.5), (x1 - w1 * 0.5, y1, z1 + d1 * 0.5)]
        self.flat_quad(b[0], b[1], b[2], b[3], bottom, bones, (0.0, -1.0, 0.0))
        self.flat_quad(t[0], t[1], t[2], t[3], top, bones, (0.0, 1.0, 0.0))
        self.flat_quad(b[3], b[2], t[2], t[3], tile, bones, (0.0, 0.0, 1.0))
        self.flat_quad(b[0], b[1], t[1], t[0], tile, bones, (0.0, 0.0, -1.0))
        self.flat_quad(b[1], b[2], t[2], t[1], tile, bones, (1.0, 0.0, 0.0))
        self.flat_quad(b[0], b[3], t[3], t[0], tile, bones, (-1.0, 0.0, 0.0))

    def tube(self, points, radii, tile, bones, segments=9, squash=(1.0, 1.0),
             cap_start=True, cap_end=True, closed=False):
        """Round (optionally elliptical) tube through a polyline."""
        n_pts = len(points)
        tangents = []
        for i in range(n_pts):
            if closed:
                prev_p = points[(i - 1) % n_pts]
                next_p = points[(i + 1) % n_pts]
                t = norm(sub(next_p, prev_p))
            elif i == 0:
                t = norm(sub(points[1], points[0]))
            elif i == n_pts - 1:
                t = norm(sub(points[-1], points[-2]))
            else:
                t = norm(add(norm(sub(points[i], points[i - 1])),
                             norm(sub(points[i + 1], points[i]))))
            tangents.append(t)

        rings = []
        for i, (p, r) in enumerate(zip(points, radii)):
            t = tangents[i]
            ref = (0.0, 1.0, 0.0) if abs(t[1]) < 0.92 else (1.0, 0.0, 0.0)
            right = norm(cross(ref, t))
            up = norm(cross(t, right))
            ring = []
            for j in range(segments):
                a = 2.0 * math.pi * j / segments
                ca, sa = math.cos(a), math.sin(a)
                off = add(mul(right, ca * r * squash[0]), mul(up, sa * r * squash[1]))
                n = norm(add(mul(right, ca / max(squash[0], 1e-3)),
                             mul(up, sa / max(squash[1], 1e-3))))
                ring.append((add(p, off), n))
            rings.append(ring)

        spans = n_pts if closed else n_pts - 1
        for i in range(spans):
            r0 = rings[i]
            r1 = rings[(i + 1) % n_pts]
            for j in range(segments):
                j2 = (j + 1) % segments
                outward = norm(add(r0[j][1], r1[j2][1]))
                self._face([r0[j], r0[j2], r1[j2], r1[j]], tile, bones, outward)

        if not closed and cap_start:
            c = points[0]
            n = mul(tangents[0], -1.0)
            ring = rings[0]
            for j in range(segments):
                j2 = (j + 1) % segments
                self._face([(c, n), ring[j], ring[j2]], tile, bones, n)
        if not closed and cap_end:
            c = points[-1]
            n = tangents[-1]
            ring = rings[-1]
            for j in range(segments):
                j2 = (j + 1) % segments
                self._face([(c, n), ring[j], ring[j2]], tile, bones, n)

    def ellipsoid(self, center, radii, tile, bones, rings=7, segments=12):
        cx, cy, cz = center
        rx, ry, rz = radii
        rows = []
        for i in range(1, rings):
            theta = math.pi * i / rings
            row = []
            for j in range(segments):
                phi = 2.0 * math.pi * j / segments
                sx, sy, sz = math.sin(theta) * math.cos(phi), math.cos(theta), math.sin(theta) * math.sin(phi)
                p = (cx + rx * sx, cy + ry * sy, cz + rz * sz)
                n = norm((sx / rx, sy / ry, sz / rz))
                row.append((p, n))
            rows.append(row)
        top = ((cx, cy + ry, cz), (0.0, 1.0, 0.0))
        bot = ((cx, cy - ry, cz), (0.0, -1.0, 0.0))
        for j in range(segments):
            j2 = (j + 1) % segments
            mid = mul(add(add(rows[0][j][0], rows[0][j2][0]), add(top[0], top[0])), 0.25)
            self._face([top, rows[0][j], rows[0][j2]], tile, bones, norm(sub(mid, center)))
        for i in range(len(rows) - 1):
            for j in range(segments):
                j2 = (j + 1) % segments
                a, b = rows[i][j], rows[i][j2]
                c, d = rows[i + 1][j2], rows[i + 1][j]
                mid = mul(add(add(a[0], b[0]), add(c[0], d[0])), 0.25)
                self._face([a, b, c, d], tile, bones, norm(sub(mid, center)))
        last = rows[-1]
        for j in range(segments):
            j2 = (j + 1) % segments
            mid = mul(add(add(last[j][0], last[j2][0]), add(bot[0], bot[0])), 0.25)
            self._face([bot, last[j2], last[j]], tile, bones, norm(sub(mid, center)))

    def ellipsoid_cap(self, center, radii, tile, bones, rings=5, segments=14,
                      theta_front=1.05, theta_back=2.05):
        """Ellipsoid shell with a per-column haircut: short at +Z, long at -Z."""
        cx, cy, cz = center
        rx, ry, rz = radii
        top = ((cx, cy + ry, cz), (0.0, 1.0, 0.0))
        cols = []
        for j in range(segments):
            phi = 2.0 * math.pi * j / segments
            w = max(0.0, min(1.0, 0.5 - 0.5 * math.sin(phi)))
            theta_max = theta_front + (theta_back - theta_front) * (w ** 0.8)
            col = []
            for i in range(1, rings + 1):
                theta = theta_max * i / rings
                sx, sy, sz = (math.sin(theta) * math.cos(phi), math.cos(theta),
                              math.sin(theta) * math.sin(phi))
                p = (cx + rx * sx, cy + ry * sy, cz + rz * sz)
                col.append((p, norm((sx / rx, sy / ry, sz / rz))))
            cols.append(col)
        for j in range(segments):
            j2 = (j + 1) % segments
            a, b = cols[j][0], cols[j2][0]
            mid = mul(add(add(a[0], b[0]), add(top[0], top[0])), 0.25)
            self._face([top, a, b], tile, bones, norm(sub(mid, center)))
        for i in range(rings - 1):
            for j in range(segments):
                j2 = (j + 1) % segments
                a, b = cols[j][i], cols[j2][i]
                c, d = cols[j2][i + 1], cols[j][i + 1]
                mid = mul(add(add(a[0], b[0]), add(c[0], d[0])), 0.25)
                self._face([a, b, c, d], tile, bones, norm(sub(mid, center)))

    def band(self, center, rx, rz, tube_r, tile, bones, segments=14,
             squash=(1.0, 1.0), y_arc=0.0):
        """Closed tube ring (collars, cuffs, hems, belts) in the XZ plane."""
        cx, cy, cz = center
        pts = []
        for j in range(segments):
            a = 2.0 * math.pi * j / segments
            pts.append((cx + rx * math.cos(a),
                        cy + y_arc * math.sin(a * 1.0) * 0.0,
                        cz + rz * math.sin(a)))
        self.tube(pts, [tube_r] * segments, tile, bones, segments=6,
                  squash=squash, closed=True)


# ---------------------------------------------------------------------------
# Skeleton
# ---------------------------------------------------------------------------
def make_skeleton(shoulder_x=0.185, shoulder_y=1.418, hip_x=0.095,
                  knee_y=0.505, ankle_y=0.098, neck_y=1.446, head_y=1.522,
                  upper_arm=0.288, fore_arm=0.255):
    elb_dir = norm((0.40, -0.91, 0.05))
    fore_dir = norm((0.21, -0.95, 0.09))
    joints = {
        "Hips": (0.0, 0.965, 0.0),
        "Spine": (0.0, 1.085, 0.0),
        "Chest": (0.0, 1.265, 0.0),
        "Neck": (0.0, neck_y, 0.0),
        "Head": (0.0, head_y, 0.005),
    }
    for side, sx in (("L", 1.0), ("R", -1.0)):
        shoulder = (sx * shoulder_x, shoulder_y, 0.0)
        elbow = add(shoulder, mul((elb_dir[0] * sx, elb_dir[1], elb_dir[2]), upper_arm))
        wrist = add(elbow, mul((fore_dir[0] * sx, fore_dir[1], fore_dir[2]), fore_arm))
        joints[f"UpperArm{side}"] = shoulder
        joints[f"ForeArm{side}"] = elbow
        joints[f"Hand{side}"] = wrist
        joints[f"Thigh{side}"] = (sx * hip_x, 0.935, 0.0)
        joints[f"Shin{side}"] = (sx * (hip_x + 0.006), knee_y, 0.006)
        joints[f"Foot{side}"] = (sx * (hip_x + 0.006), ankle_y, 0.012)
    return joints


def bone_segments(joints):
    segs = {
        "Hips": (joints["Hips"], joints["Spine"]),
        "Spine": (joints["Spine"], joints["Chest"]),
        "Chest": (joints["Chest"], joints["Neck"]),
        "Neck": (joints["Neck"], joints["Head"]),
        "Head": (joints["Head"], add(joints["Head"], (0.0, 0.165, 0.012))),
    }
    for side in ("L", "R"):
        hand_dir = norm(sub(joints[f"Hand{side}"], joints[f"ForeArm{side}"]))
        segs[f"UpperArm{side}"] = (joints[f"UpperArm{side}"], joints[f"ForeArm{side}"])
        segs[f"ForeArm{side}"] = (joints[f"ForeArm{side}"], joints[f"Hand{side}"])
        segs[f"Hand{side}"] = (joints[f"Hand{side}"],
                               add(joints[f"Hand{side}"], mul(hand_dir, 0.105)))
        segs[f"Thigh{side}"] = (joints[f"Thigh{side}"], joints[f"Shin{side}"])
        segs[f"Shin{side}"] = (joints[f"Shin{side}"], joints[f"Foot{side}"])
        segs[f"Foot{side}"] = (joints[f"Foot{side}"],
                               (joints[f"Foot{side}"][0], 0.02, joints[f"Foot{side}"][2] + 0.155))
    return segs


def solve_weights(p, allowed, segs, power=2.8, eps=0.014, max_infl=3):
    scored = []
    for name in allowed:
        h, t = segs[name]
        scored.append((BONE_INDEX[name], 1.0 / (point_seg_dist(p, h, t) + eps) ** power))
    scored.sort(key=lambda kv: kv[1], reverse=True)
    top = scored[:max_infl]
    total = sum(w for _, w in top) or 1.0
    picked = [(idx, w / total) for idx, w in top if w / total >= 0.045]
    total = sum(w for _, w in picked) or 1.0
    return [(idx, w / total) for idx, w in picked][:4]


# ---------------------------------------------------------------------------
# Shared body parts
# ---------------------------------------------------------------------------
TORSO = ("Hips", "Spine", "Chest", "Neck")
HEAD_BONES = ("Neck", "Head")


def arm_bones(side):
    return ("Chest", f"UpperArm{side}", f"ForeArm{side}", f"Hand{side}")


def leg_bones(side):
    return ("Hips", f"Thigh{side}", f"Shin{side}", f"Foot{side}")


def _surface_z(center, radii, dy):
    t = min(0.96, abs(dy) / radii[1])
    return center[2] + radii[2] * math.sqrt(max(0.0, 1.0 - t * t))


def add_head(m, joints, skin=SKIN, stubble=False, neck_r=0.052,
             head_scale=1.0, jaw=1.0):
    neck_base = (0.0, joints["Neck"][1] - 0.03, 0.006)
    neck_top = joints["Head"][1] + 0.03
    m.tube([neck_base, (0.0, neck_top, 0.006)],
           [neck_r, neck_r * 0.94], skin, HEAD_BONES, segments=9)
    hx, hy, hz = 0.090 * head_scale, 0.106 * head_scale, 0.099 * head_scale
    center = (0.0, joints["Head"][1] + 0.095 * head_scale, 0.006)
    m.ellipsoid(center, (hx, hy, hz), skin, ("Head",), rings=8, segments=14)
    # jaw / chin taper so the skull is not a plain ball
    m.ellipsoid((0.0, center[1] - 0.072 * jaw, center[2] - 0.004),
                (hx * 0.66, 0.05 * jaw, hz * 0.62), skin, ("Head",),
                rings=5, segments=12)
    # ears
    for s in (-1.0, 1.0):
        m.ellipsoid((s * (hx - 0.002), center[1] - 0.008, center[2] - 0.008),
                    (0.015, 0.03, 0.021), skin, ("Head",), rings=5, segments=8)
    # nose
    z = _surface_z(center, (hx, hy, hz), -0.012) - 0.008
    m.ellipsoid((0.0, center[1] - 0.014, z), (0.016, 0.024, 0.022),
                skin, ("Head",), rings=5, segments=8)
    # brow ridge
    z = _surface_z(center, (hx, hy, hz), 0.047) - 0.006
    m.box((0.0, center[1] + 0.047, z), (0.118, 0.014, 0.018), skin, ("Head",))
    # eyes, sunk just under the brow
    z = _surface_z(center, (hx, hy, hz), 0.018) - 0.004
    for s in (-1.0, 1.0):
        m.box((s * 0.033, center[1] + 0.018, z), (0.03, 0.013, 0.014), EYE, ("Head",))
    # mouth line
    z = _surface_z(center, (hx, hy, hz), -0.056) - 0.004
    m.box((0.0, center[1] - 0.056 * jaw, z), (0.04, 0.008, 0.012),
          SKIN_DARK if not stubble else HAIR, ("Head",))
    if stubble:
        m.ellipsoid((0.0, center[1] - 0.062, 0.036 * head_scale),
                    (hx * 0.82, 0.05, 0.062 * head_scale), HAIR, ("Head",),
                    rings=6, segments=12)
    return center


def add_hair_cap(m, head_center, head_scale=1.0, tile=HAIR,
                 theta_front=1.12, theta_back=2.12, flatten=0.96):
    hx, hy, hz = 0.090 * head_scale, 0.106 * head_scale, 0.099 * head_scale
    m.ellipsoid_cap((head_center[0], head_center[1] + 0.012, head_center[2] - 0.012),
                    (hx * 1.03, hy * flatten, hz * 1.05), tile, ("Head",),
                    rings=6, segments=24,
                    theta_front=theta_front, theta_back=theta_back)


def add_hands(m, joints, side, tile=SKIN, radius=0.041):
    wrist = joints[f"Hand{side}"]
    elbow = joints[f"ForeArm{side}"]
    d = norm(sub(wrist, elbow))
    tip = add(wrist, mul(d, 0.10))
    m.tube([wrist, lerp(wrist, tip, 0.55), tip],
           [radius, radius * 0.95, radius * 0.66], tile,
           (f"ForeArm{side}", f"Hand{side}"), segments=8, squash=(0.85, 1.0))
    # thumb
    thumb_base = lerp(wrist, tip, 0.30)
    side_dir = norm(cross(d, (0.0, 0.0, 1.0)))
    thumb_tip = add(thumb_base, add(mul(side_dir, -0.035), mul(d, 0.045)))
    m.tube([thumb_base, thumb_tip], [0.017, 0.013], tile,
           (f"ForeArm{side}", f"Hand{side}"), segments=6)


def add_arm(m, joints, side, upper_tile, fore_tile=None, hand_tile=SKIN,
            radii=(0.068, 0.055, 0.044), sleeve_cuff=None, cuff_tile=CLOTH_SECOND,
            glove=False):
    fore_tile = upper_tile if fore_tile is None else fore_tile
    sh = joints[f"UpperArm{side}"]
    el = joints[f"ForeArm{side}"]
    wr = joints[f"Hand{side}"]
    bones = arm_bones(side)
    mid_u = lerp(sh, el, 0.55)
    mid_f = lerp(el, wr, 0.55)
    # lower sleeve follows fore_tile: split the tube at the elbow
    m.tube([sh, mid_u, el], [radii[0], radii[1] * 1.04, radii[1]], upper_tile, bones, segments=9)
    m.tube([el, mid_f, wr], [radii[1] * 0.99, radii[2] * 1.03, radii[2]], fore_tile, bones, segments=9)
    if sleeve_cuff:
        m.band((wr[0], wr[1] + 0.035, wr[2]), 0.052, 0.05, 0.014, cuff_tile, bones, segments=12)
    add_hands(m, joints, side, hand_tile, radius=radii[2] * 0.95)


def add_leg(m, joints, side, thigh_tile, shin_tile=None, ankle_tile=None,
            radii=(0.088, 0.064, 0.052), boot=None):
    shin_tile = thigh_tile if shin_tile is None else shin_tile
    ankle_tile = shin_tile if ankle_tile is None else ankle_tile
    hip = joints[f"Thigh{side}"]
    knee = joints[f"Shin{side}"]
    ankle = joints[f"Foot{side}"]
    bones = leg_bones(side)
    m.tube([hip, lerp(hip, knee, 0.5), knee], [radii[0], radii[1] * 1.08, radii[1]],
           thigh_tile, bones, segments=9)
    # trousers run past the ankle so the boot shaft always overlaps them
    cuff_y = ankle[1] + 0.075
    m.tube([knee, lerp(knee, (ankle[0], cuff_y, ankle[2]), 0.55),
            (ankle[0], cuff_y, ankle[2])],
           [radii[1] * 0.98, radii[2] * 1.14, radii[2] * 1.12], ankle_tile, bones, segments=9)
    if boot:
        add_boot(m, joints, side, **boot)


def add_boot(m, joints, side, height=0.155, length=0.245, width=0.112,
             sole_tile=RUBBER, upper_tile=LEATHER, toe_tile=None, cuff=None):
    ankle = joints[f"Foot{side}"]
    toe_tile = upper_tile if toe_tile is None else toe_tile
    bones = (f"Shin{side}", f"Foot{side}")
    z_center = ankle[2] + 0.032
    m.taper(ankle[0], z_center, 0.026, height, width * 0.97, length * 0.92,
            width, length * 0.70, upper_tile, bones, tile_top=toe_tile)
    m.taper(ankle[0], z_center, 0.0, 0.026, width * 1.04, length, width * 0.97,
            length * 0.92, sole_tile, bones)
    # heel block + toe cap keep the silhouette from reading as a plain brick
    m.box((ankle[0], 0.05, z_center - length * 0.36), (width * 0.92, 0.05, 0.055),
          sole_tile, bones)
    m.taper(ankle[0], z_center + length * 0.28, 0.026, 0.075, width * 0.9, length * 0.3,
            width * 0.84, length * 0.24, toe_tile, bones)
    if cuff:
        m.band((ankle[0], height + 0.012, ankle[2] + 0.004), width * 0.55, 0.058, 0.013,
               cuff, bones, segments=12)


def add_hip_block(m, joints, tile, radii=(0.155, 0.108, 0.118), bones=("Hips", "Spine")):
    m.ellipsoid((0.0, joints["Hips"][1] - 0.012, 0.0), radii, tile, bones,
                rings=6, segments=14)


def add_torso_shell(m, joints, tile, bottom_y, top_y, hip_r, waist_r, chest_r,
                    depth=0.66, bones=TORSO, segments=14):
    """Rounded torso: a vertical tube with an elliptical (wide, shallow) section."""
    span = top_y - bottom_y
    pts = [(0.0, bottom_y, 0.002),
           (0.0, bottom_y + span * 0.26, 0.006),
           (0.0, bottom_y + span * 0.60, 0.008),
           (0.0, bottom_y + span * 0.86, 0.006),
           (0.0, top_y, 0.002)]
    radii = [hip_r, waist_r, chest_r * 0.99, chest_r, chest_r * 0.92]
    m.tube(pts, radii, tile, bones, segments=segments, squash=(depth, 1.0))



# ---------------------------------------------------------------------------
# Characters
# ---------------------------------------------------------------------------
def build_auntie_mei():
    """Older HK street vendor: padded jacket, canvas apron, short grey hair."""
    joints = make_skeleton(shoulder_x=0.172, hip_x=0.092, head_y=1.518,
                           upper_arm=0.278, fore_arm=0.248)
    m = SkinnedMesh()
    torso = TORSO

    add_hip_block(m, joints, TROUSER, radii=(0.148, 0.104, 0.112))
    for side in ("L", "R"):
        add_leg(m, joints, side, TROUSER, TROUSER, radii=(0.083, 0.061, 0.05),
                boot=dict(height=0.135, length=0.215, width=0.098,
                          upper_tile=LEATHER, sole_tile=RUBBER, toe_tile=LEATHER))

    # padded jacket: rounded shell, quilted chest bands, ribbed hem
    add_torso_shell(m, joints, CLOTH_MAIN, 0.885, 1.442, 0.168, 0.163, 0.178,
                    depth=0.66)
    m.band((0.0, 0.898, 0.006), 0.169, 0.112, 0.019, CLOTH_SECOND,
           ("Hips", "Spine"), segments=16)
    for s in (-1.0, 1.0):
        m.ellipsoid((s * 0.147, 1.402, 0.0), (0.08, 0.074, 0.084),
                    CLOTH_MAIN, ("Chest", f"UpperArm{'L' if s > 0 else 'R'}"),
                    rings=6, segments=10)
    for i, y in enumerate((1.152, 1.238, 1.322)):
        m.box((0.0, y, 0.106), (0.288 - i * 0.012, 0.05, 0.026), CLOTH_MAIN, torso)
    # knit collar
    m.band((0.0, 1.452, 0.004), 0.078, 0.066, 0.024, CLOTH_ACCENT,
           ("Neck", "Chest"), segments=14)
    # canvas apron: front panel, waist tie, cross-back straps, pocket, buttons
    m.taper(0.0, 0.132, 0.60, 1.175, 0.30, 0.018, 0.256, 0.018, FABRIC,
            ("Hips", "Spine"))
    m.box((0.0, 1.138, 0.108), (0.335, 0.032, 0.058), CLOTH_ACCENT, ("Hips", "Spine"))
    for s in (-1.0, 1.0):
        m.box((s * 0.064, 1.302, 0.108), (0.028, 0.145, 0.016), FABRIC,
              ("Chest", "Spine"))
    m.box((0.0, 0.885, 0.145), (0.168, 0.11, 0.012), FABRIC, ("Hips", "Spine"))
    for y in (1.288, 1.352):
        m.box((0.0, y, 0.118), (0.017, 0.017, 0.014), DETAIL, ("Chest",))

    for side in ("L", "R"):
        add_arm(m, joints, side, CLOTH_MAIN, CLOTH_MAIN,
                radii=(0.063, 0.052, 0.043), sleeve_cuff=True, cuff_tile=CLOTH_SECOND)

    head = add_head(m, joints, skin=SKIN, jaw=1.0)
    add_hair_cap(m, head, theta_front=1.16, theta_back=2.18)
    # nape bun
    m.ellipsoid((0.0, head[1] - 0.036, head[2] - 0.108), (0.042, 0.036, 0.04),
                HAIR, ("Head",), rings=5, segments=10)
    return joints, m


def build_kieran_vance():
    """Ex-SecOps contractor: ballistic vest over a long tactical coat, short beard."""
    joints = make_skeleton(shoulder_x=0.192, hip_x=0.098)
    m = SkinnedMesh()
    torso = TORSO

    add_hip_block(m, joints, TROUSER, radii=(0.156, 0.11, 0.118))
    for side in ("L", "R"):
        add_leg(m, joints, side, TROUSER, TROUSER, radii=(0.088, 0.062, 0.052),
                boot=dict(height=0.19, length=0.25, width=0.114,
                          upper_tile=LEATHER, sole_tile=RUBBER,
                          toe_tile=DARK_METAL, cuff=DARK_METAL))
        knee = joints[f"Shin{side}"]
        m.box((knee[0], knee[1] + 0.008, 0.056), (0.088, 0.09, 0.05), DARK_METAL,
              (f"Thigh{side}", f"Shin{side}"))

    # long coat body + skirt panels
    add_torso_shell(m, joints, CLOTH_MAIN, 0.86, 1.442, 0.178, 0.172, 0.196,
                    depth=0.62)
    for s in (-1.0, 1.0):
        m.taper(s * 0.11, 0.122, 0.52, 0.90, 0.17, 0.02, 0.178, 0.022,
                CLOTH_MAIN, ("Hips", "Spine"))
        m.taper(s * 0.176, 0.0, 0.46, 0.90, 0.024, 0.235, 0.026, 0.242,
                CLOTH_MAIN, ("Hips", "Spine"))
    m.taper(0.0, -0.132, 0.42, 0.90, 0.34, 0.024, 0.362, 0.026,
            CLOTH_MAIN, ("Hips", "Spine"))
    # ballistic vest: bulkier shell, hard plate, mag pouches, chest rig
    add_torso_shell(m, joints, CLOTH_SECOND, 1.06, 1.412, 0.196, 0.196, 0.202,
                    depth=0.68, segments=14)
    m.box((0.0, 1.258, 0.14), (0.248, 0.238, 0.034), DARK_METAL, torso)
    for x in (-0.086, 0.0, 0.086):
        m.box((x, 1.148, 0.158), (0.07, 0.098, 0.046), CLOTH_MAIN, torso)
    m.box((0.0, 1.35, 0.143), (0.198, 0.046, 0.038), DETAIL, torso)
    for s in (-1.0, 1.0):
        m.ellipsoid((s * 0.178, 1.402, 0.0), (0.082, 0.056, 0.09), CLOTH_SECOND,
                    ("Chest", f"UpperArm{'L' if s > 0 else 'R'}"), rings=6, segments=10)
        m.box((s * 0.10, 1.398, 0.104), (0.044, 0.10, 0.03), CLOTH_MAIN, torso)
    # raised coat collar
    m.taper(0.0, 0.006, 1.432, 1.52, 0.19, 0.165, 0.148, 0.132, CLOTH_MAIN,
            ("Neck", "Chest"))

    for side in ("L", "R"):
        add_arm(m, joints, side, CLOTH_MAIN, CLOTH_MAIN,
                radii=(0.071, 0.057, 0.046), sleeve_cuff=True, cuff_tile=CLOTH_SECOND,
                hand_tile=LEATHER)

    head = add_head(m, joints, skin=SKIN, stubble=True)
    add_hair_cap(m, head, theta_front=1.24, theta_back=2.02, flatten=0.9)
    return joints, m


def build_zero_nine():
    """Netrunner: oversized hoodie, tech visor, face wrap, neon accents."""
    joints = make_skeleton(shoulder_x=0.183, hip_x=0.094)
    m = SkinnedMesh()
    torso = TORSO

    add_hip_block(m, joints, TROUSER, radii=(0.158, 0.112, 0.12))
    for side in ("L", "R"):
        add_leg(m, joints, side, TROUSER, TROUSER, radii=(0.095, 0.082, 0.072),
                boot=dict(height=0.11, length=0.25, width=0.108,
                          upper_tile=FABRIC, sole_tile=NEON_A, toe_tile=FABRIC))
    # oversized hoodie: wide rounded shell, ribbed hem and cuffs, kangaroo pocket
    add_torso_shell(m, joints, CLOTH_MAIN, 0.84, 1.448, 0.21, 0.206, 0.236,
                    depth=0.66, segments=16)
    m.band((0.0, 0.852, 0.008), 0.212, 0.14, 0.019, CLOTH_SECOND,
           ("Hips", "Spine"), segments=16)
    m.band((0.0, 1.444, 0.008), 0.238, 0.157, 0.021, CLOTH_SECOND,
           ("Chest", "Neck"), segments=16)
    m.box((0.0, 1.09, 0.152), (0.245, 0.135, 0.02), CLOTH_SECOND, torso)
    for s in (-1.0, 1.0):
        m.box((s * 0.043, 1.31, 0.158), (0.014, 0.13, 0.014), NEON_B, ("Chest",))
        m.ellipsoid((s * 0.204, 1.408, 0.0), (0.098, 0.084, 0.098), CLOTH_MAIN,
                    ("Chest", f"UpperArm{'L' if s > 0 else 'R'}"), rings=6, segments=10)
        m.box((s * 0.212, 1.452, 0.0), (0.032, 0.016, 0.14), NEON_A,
              ("Chest", f"UpperArm{'L' if s > 0 else 'R'}"))

    for side in ("L", "R"):
        add_arm(m, joints, side, CLOTH_MAIN, CLOTH_MAIN,
                radii=(0.098, 0.088, 0.076), sleeve_cuff=True, cuff_tile=NEON_B)
        lower = lerp(joints[f"ForeArm{side}"], joints[f"Hand{side}"], 0.32)
        m.band((lower[0], lower[1], lower[2]), 0.082, 0.08, 0.012, NEON_A,
               (f"ForeArm{side}", f"Hand{side}"), segments=12)

    head = add_head(m, joints, skin=SKIN)
    # hood shell behind the head + rim around the face opening
    m.ellipsoid((0.0, head[1] + 0.056, -0.112), (0.158, 0.158, 0.126), CLOTH_MAIN,
                ("Head", "Neck"), rings=8, segments=16)
    m.band((0.0, head[1] + 0.012, 0.028), 0.14, 0.132, 0.028, CLOTH_MAIN,
           ("Head",), segments=16)
    # tech visor + glow strip + face wrap
    m.box((0.0, head[1] + 0.03, 0.088), (0.172, 0.046, 0.034), DARK_METAL, ("Head",))
    m.box((0.0, head[1] + 0.03, 0.107), (0.138, 0.016, 0.01), NEON_A, ("Head",))
    m.ellipsoid((0.0, head[1] - 0.062, 0.046), (0.08, 0.058, 0.064), CLOTH_SECOND,
                ("Head",), rings=6, segments=12)
    for s in (-1.0, 1.0):
        m.ellipsoid((s * 0.098, head[1] + 0.014, 0.0), (0.022, 0.038, 0.034),
                    DARK_METAL, ("Head",), rings=5, segments=9)
    return joints, m


def build_big_fai():
    """Black-market weapons modder: heavy build, tank top, chrome prosthetic forearm."""
    joints = make_skeleton(shoulder_x=0.205, hip_x=0.112, shoulder_y=1.422,
                           upper_arm=0.30, fore_arm=0.265)
    m = SkinnedMesh()
    torso = TORSO

    add_hip_block(m, joints, TROUSER, radii=(0.196, 0.128, 0.142))
    for side in ("L", "R"):
        add_leg(m, joints, side, TROUSER, TROUSER, radii=(0.115, 0.088, 0.074),
                boot=dict(height=0.175, length=0.27, width=0.128,
                          upper_tile=LEATHER, sole_tile=RUBBER, toe_tile=DARK_METAL))
    # coveralls lower, heavy belly, tank-top chest
    m.taper(0.0, 0.012, 0.78, 1.0, 0.44, 0.318, 0.466, 0.338, CLOTH_SECOND,
            ("Hips", "Spine"))
    m.ellipsoid((0.0, 1.038, 0.042), (0.214, 0.148, 0.186), CLOTH_MAIN,
                ("Hips", "Spine"), rings=7, segments=16)
    add_torso_shell(m, joints, CLOTH_MAIN, 1.14, 1.458, 0.224, 0.23, 0.222,
                    depth=0.7, segments=16)
    # coverall bib + straps
    m.box((0.0, 1.238, 0.176), (0.3, 0.2, 0.024), CLOTH_SECOND, torso)
    for s in (-1.0, 1.0):
        m.box((s * 0.108, 1.372, 0.18), (0.064, 0.15, 0.024), CLOTH_SECOND, torso)
    m.box((0.0, 1.288, 0.192), (0.10, 0.112, 0.016), DETAIL, torso)
    # tool belt + buckle
    m.band((0.0, 0.995, 0.01), 0.232, 0.168, 0.026, LEATHER, ("Hips", "Spine"),
           segments=16)
    m.box((0.0, 1.0, 0.174), (0.104, 0.062, 0.03), METAL, ("Hips", "Spine"))
    for s in (-1.0, 1.0):
        m.ellipsoid((s * 0.206, 1.402, 0.0), (0.092, 0.088, 0.1), CLOTH_MAIN,
                    ("Chest", f"UpperArm{'L' if s > 0 else 'R'}"), rings=6, segments=10)

    # left arm bare, right arm chrome from the elbow down (tank top leaves both
    # upper arms exposed; only the shoulder caps of the top are cloth)
    add_arm(m, joints, "L", SKIN, SKIN, hand_tile=CLOTH_ACCENT,
            radii=(0.098, 0.084, 0.062), sleeve_cuff=True, cuff_tile=CLOTH_ACCENT)
    add_arm(m, joints, "R", SKIN, METAL, hand_tile=DARK_METAL,
            radii=(0.1, 0.072, 0.052))
    el = joints["ForeArmR"]
    m.band((el[0], el[1], el[2]), 0.066, 0.064, 0.015, DARK_METAL, ("ForeArmR",),
           segments=12)
    wr = joints["HandR"]
    m.band((wr[0], wr[1] + 0.032, wr[2]), 0.054, 0.052, 0.013, METAL,
           ("ForeArmR", "HandR"), segments=12)

    head = add_head(m, joints, skin=SKIN, neck_r=0.068, head_scale=1.05, stubble=True)
    m.ellipsoid_cap((head[0], head[1] + 0.012, head[2] - 0.012),
                    (0.096, 0.104, 0.104), HAIR, ("Head",), rings=4, segments=16,
                    theta_front=1.28, theta_back=2.0)
    return joints, m



SPECS = [
    {
        "id": "auntie_mei",
        "label": "Auntie Mei",
        "role": "Street vendor fixer (Hong Kong market)",
        "builder": build_auntie_mei,
        "seed": 211,
        "notes": "Padded jacket with quilting, canvas apron, short grey hair and a nape bun.",
        "palette": palette(
            SKIN=((184, 138, 108), 0.76, 0.0, "skin"),
            SKIN_DARK=((104, 74, 58), 0.80, 0.0, "stubble"),
            HAIR=((122, 118, 112), 0.60, 0.0, "hair"),
            CLOTH_MAIN=((112, 44, 50), 0.88, 0.0, "padded"),
            CLOTH_SECOND=((58, 40, 42), 0.90, 0.0, "weave"),
            CLOTH_ACCENT=((38, 84, 80), 0.84, 0.0, "weave"),
            FABRIC=((204, 190, 166), 0.88, 0.0, "canvas"),
            TROUSER=((66, 60, 54), 0.90, 0.0, "denim"),
            LEATHER=((52, 40, 32), 0.72, 0.0, "leather"),
            DETAIL=((170, 140, 70), 0.45, 0.6, "label"),
        ),
    },
    {
        "id": "kieran_vance",
        "label": "Kieran Vance",
        "role": "Ex-SecOps corporate security fixer",
        "builder": build_kieran_vance,
        "seed": 233,
        "notes": "Long tactical coat with skirt panels, ballistic vest and mag pouches, short beard.",
        "palette": palette(
            SKIN=((198, 154, 128), 0.72, 0.0, "skin"),
            SKIN_DARK=((96, 70, 58), 0.78, 0.0, "stubble"),
            HAIR=((58, 48, 42), 0.62, 0.0, "hair"),
            CLOTH_MAIN=((46, 48, 54), 0.88, 0.0, "tactical"),
            CLOTH_SECOND=((70, 74, 58), 0.84, 0.0, "tactical"),
            CLOTH_ACCENT=((30, 32, 38), 0.90, 0.0, "weave"),
            LEATHER=((36, 32, 28), 0.68, 0.0, "leather"),
            TROUSER=((40, 42, 48), 0.90, 0.0, "denim"),
            DARK_METAL=((48, 52, 58), 0.44, 0.85, "metal"),
            DETAIL=((150, 122, 62), 0.42, 0.7, "label"),
        ),
    },
    {
        "id": "zero_nine",
        "label": "Zero-Nine",
        "role": "Netrunner fixer (icebreaker / data broker)",
        "builder": build_zero_nine,
        "seed": 257,
        "notes": "Oversized hoodie with hood shell, tech visor with cyan strip, face wrap, neon trims.",
        "palette": palette(
            SKIN=((180, 142, 120), 0.74, 0.0, "skin"),
            CLOTH_MAIN=((60, 54, 78), 0.90, 0.0, "hoodie"),
            CLOTH_SECOND=((30, 30, 40), 0.90, 0.0, "weave"),
            CLOTH_ACCENT=((44, 44, 58), 0.88, 0.0, "weave"),
            NEON_A=((56, 244, 232), 0.28, 0.0, "neon"),
            NEON_B=((252, 52, 148), 0.30, 0.0, "neon"),
            FABRIC=((196, 198, 202), 0.86, 0.0, "canvas"),
            TROUSER=((34, 36, 46), 0.90, 0.0, "denim"),
            DARK_METAL=((38, 42, 50), 0.38, 0.8, "metal"),
            LEATHER=((30, 30, 36), 0.70, 0.0, "leather"),
        ),
    },
    {
        "id": "big_fai",
        "label": "Big Fai",
        "role": "Black-market weapons modder fixer",
        "builder": build_big_fai,
        "seed": 283,
        "notes": "Heavy silhouette, tank top over coveralls, chrome prosthetic right forearm, buzz cut.",
        "palette": palette(
            SKIN=((174, 128, 98), 0.74, 0.0, "skin"),
            SKIN_DARK=((92, 66, 50), 0.80, 0.0, "stubble"),
            HAIR=((42, 38, 36), 0.64, 0.0, "hair"),
            CLOTH_MAIN=((184, 180, 168), 0.88, 0.0, "weave"),
            CLOTH_SECOND=((48, 60, 84), 0.90, 0.0, "weave"),
            CLOTH_ACCENT=((150, 62, 40), 0.78, 0.0, "leather"),
            LEATHER=((44, 36, 30), 0.70, 0.0, "leather"),
            TROUSER=((50, 56, 66), 0.90, 0.0, "denim"),
            METAL=((172, 180, 192), 0.20, 1.0, "chrome"),
            DARK_METAL=((58, 62, 70), 0.40, 0.9, "metal"),
            DETAIL=((176, 148, 80), 0.44, 0.6, "label"),
        ),
    },
]


# ---------------------------------------------------------------------------
# GLB writing
# ---------------------------------------------------------------------------
def align4(buf):
    while len(buf) % 4:
        buf.append(0)


def append_bytes(binary, data):
    align4(binary)
    offset = len(binary)
    binary.extend(data)
    return offset, len(data)


def write_glb(path, spec_id, label, joints, mesh, albedo_png, orm_png):
    # Normalise: exactly 1.80 m tall, soles at y=0, hips over the origin.
    min_y = min(p[1] for p in mesh.verts)
    max_y = max(p[1] for p in mesh.verts)
    scale = TARGET_HEIGHT / max(max_y - min_y, 1e-4)
    ox, oz = joints["Hips"][0], joints["Hips"][2]

    def xf(p):
        return ((p[0] - ox) * scale, (p[1] - min_y) * scale, (p[2] - oz) * scale)

    verts = [xf(p) for p in mesh.verts]
    world = {name: xf(pos) for name, pos in joints.items()}
    segs = bone_segments(world)

    joints_out = []
    weights_out = []
    for p, allowed in zip(verts, mesh.bones):
        pairs = solve_weights(p, allowed, segs)
        padded = pairs + [(0, 0.0)] * (4 - len(pairs))
        joints_out.append([idx for idx, _ in padded])
        weights_out.append([w for _, w in padded])

    bmin = [min(p[i] for p in verts) for i in range(3)]
    bmax = [max(p[i] for p in verts) for i in range(3)]

    local_translations = []
    for i, name in enumerate(BONE_NAMES):
        parent = BONE_PARENT[i]
        pos = world[name]
        if parent is None:
            local_translations.append(list(pos))
        else:
            ppos = world[BONE_NAMES[parent]]
            local_translations.append([pos[c] - ppos[c] for c in range(3)])

    binary = bytearray()
    pos_bytes = b"".join(struct.pack("<3f", *p) for p in verts)
    nrm_bytes = b"".join(struct.pack("<3f", *n) for n in mesh.normals)
    uv_bytes = b"".join(struct.pack("<2f", *uv) for uv in mesh.uvs)
    jnt_bytes = b"".join(struct.pack("<4B", *j) for j in joints_out)
    wgt_bytes = b"".join(struct.pack("<4f", *w) for w in weights_out)
    idx_bytes = b"".join(struct.pack("<I", i) for tri in mesh.tris for i in tri)
    ibm_bytes = b"".join(
        struct.pack("<16f", 1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1, 0,
                    -world[name][0], -world[name][1], -world[name][2], 1)
        for name in BONE_NAMES)

    alb_off, alb_len = append_bytes(binary, albedo_png)
    orm_off, orm_len = append_bytes(binary, orm_png)
    pos_off, pos_len = append_bytes(binary, pos_bytes)
    nrm_off, nrm_len = append_bytes(binary, nrm_bytes)
    uv_off, uv_len = append_bytes(binary, uv_bytes)
    jnt_off, jnt_len = append_bytes(binary, jnt_bytes)
    wgt_off, wgt_len = append_bytes(binary, wgt_bytes)
    idx_off, idx_len = append_bytes(binary, idx_bytes)
    ibm_off, ibm_len = append_bytes(binary, ibm_bytes)
    align4(binary)

    children = [[] for _ in BONE_NAMES]
    for i, parent in enumerate(BONE_PARENT):
        if parent is not None:
            children[parent].append(i + 1)
    nodes = [{"name": f"{spec_id}_rigged", "mesh": 0, "skin": 0}]
    for i, name in enumerate(BONE_NAMES):
        node = {"name": name, "translation": [round(v, 6) for v in local_translations[i]]}
        if children[i]:
            node["children"] = children[i]
        nodes.append(node)

    vertex_count = len(verts)
    index_count = len(mesh.tris) * 3
    accessors = [
        {"bufferView": 0, "byteOffset": 0, "componentType": 5126, "count": vertex_count,
         "type": "VEC3", "min": bmin, "max": bmax},
        {"bufferView": 1, "byteOffset": 0, "componentType": 5126, "count": vertex_count,
         "type": "VEC3"},
        {"bufferView": 2, "byteOffset": 0, "componentType": 5126, "count": vertex_count,
         "type": "VEC2"},
        {"bufferView": 3, "byteOffset": 0, "componentType": 5121, "count": vertex_count,
         "type": "VEC4"},
        {"bufferView": 4, "byteOffset": 0, "componentType": 5126, "count": vertex_count,
         "type": "VEC4"},
        {"bufferView": 5, "byteOffset": 0, "componentType": 5125, "count": index_count,
         "type": "SCALAR"},
        {"bufferView": 6, "byteOffset": 0, "componentType": 5126, "count": len(BONE_NAMES),
         "type": "MAT4"},
    ]
    buffer_views = [
        {"buffer": 0, "byteOffset": pos_off, "byteLength": pos_len, "target": 34962},
        {"buffer": 0, "byteOffset": nrm_off, "byteLength": nrm_len, "target": 34962},
        {"buffer": 0, "byteOffset": uv_off, "byteLength": uv_len, "target": 34962},
        {"buffer": 0, "byteOffset": jnt_off, "byteLength": jnt_len, "target": 34962},
        {"buffer": 0, "byteOffset": wgt_off, "byteLength": wgt_len, "target": 34962},
        {"buffer": 0, "byteOffset": idx_off, "byteLength": idx_len, "target": 34963},
        {"buffer": 0, "byteOffset": ibm_off, "byteLength": ibm_len},
        {"buffer": 0, "byteOffset": alb_off, "byteLength": alb_len},
        {"buffer": 0, "byteOffset": orm_off, "byteLength": orm_len},
    ]

    doc = {
        "asset": {
            "version": "2.0",
            "generator": "GTCSA fixer generator (tools/gen_fixer_characters.py)",
            "copyright": "(CC0-1.0) GTCSA team",
        },
        "scene": 0,
        "scenes": [{"name": spec_id, "nodes": [0, 1]}],
        "nodes": nodes,
        "meshes": [{
            "name": f"{spec_id}_rigged_mesh",
            "primitives": [{
                "attributes": {"POSITION": 0, "NORMAL": 1, "TEXCOORD_0": 2,
                               "JOINTS_0": 3, "WEIGHTS_0": 4},
                "indices": 5,
                "material": 0,
                "mode": 4,
            }],
        }],
        "skins": [{
            "name": f"{spec_id}_cs3_17",
            "inverseBindMatrices": 6,
            "skeleton": 1,
            "joints": list(range(1, len(BONE_NAMES) + 1)),
        }],
        "materials": [{
            "name": f"{spec_id}_palette",
            "pbrMetallicRoughness": {
                "baseColorFactor": [1.0, 1.0, 1.0, 1.0],
                "baseColorTexture": {"index": 0},
                "metallicFactor": 1.0,
                "roughnessFactor": 1.0,
                "metallicRoughnessTexture": {"index": 1},
            },
            "doubleSided": False,
            "extras": {"license": LICENSE, "author": AUTHOR, "source": "procedural"},
        }],
        "textures": [{"sampler": 0, "source": 0}, {"sampler": 0, "source": 1}],
        "samplers": [{"magFilter": 9729, "minFilter": 9987,
                      "wrapS": 33071, "wrapT": 33071}],
        "images": [
            {"bufferView": 7, "mimeType": "image/png", "name": "albedo"},
            {"bufferView": 8, "mimeType": "image/png", "name": "orm"},
        ],
        "accessors": accessors,
        "bufferViews": buffer_views,
        "buffers": [{"byteLength": len(binary)}],
        "extras": {
            "license": LICENSE,
            "author": AUTHOR,
            "character": spec_id,
            "label": label,
            "bones": BONE_NAMES,
            "atlas": "256x256, 16 tiles of 64x64; albedo sRGB, ORM R=AO G=rough B=metal",
            "paletteTiles": {str(k): v for k, v in TILE_NAMES.items()},
        },
    }

    json_bytes = bytearray(json.dumps(doc, separators=(",", ":")).encode("utf-8"))
    while len(json_bytes) % 4:
        json_bytes.append(0x20)
    total = 12 + 8 + len(json_bytes) + 8 + len(binary)
    out = bytearray()
    out.extend(struct.pack("<III", 0x46546C67, 2, total))
    out.extend(struct.pack("<II", len(json_bytes), 0x4E4F534A))
    out.extend(json_bytes)
    out.extend(struct.pack("<II", len(binary), 0x004E4942))
    out.extend(binary)
    with open(path, "wb") as handle:
        handle.write(out)

    height = bmax[1] - bmin[1]
    print(f"[fixer] {os.path.relpath(path, ROOT)}  verts={vertex_count} tris={len(mesh.tris)} "
          f"height={height:.3f}m feet_y={bmin[1]:.4f} size={len(out) / 1e6:.2f}MB")
    return {
        "bytes": len(out),
        "vertices": vertex_count,
        "triangles": len(mesh.tris),
        "bbox": [round(bmax[i] - bmin[i], 4) for i in range(3)],
        "feet_y": round(bmin[1], 5),
        "height": round(height, 4),
    }


# ---------------------------------------------------------------------------
# CPU preview (no GPU in CI): front and three-quarter orthographic renders
# ---------------------------------------------------------------------------
def render_character(mesh, albedo, azimuth_deg, size=300):
    ss = 2
    w = h = size * ss
    color = bytearray(w * h * 3)
    zbuf = [-1e9] * (w * h)
    for y in range(h):
        t = y / (h - 1)
        bg = (18 + int(16 * t), 19 + int(18 * t), 26 + int(22 * t))
        for x in range(w):
            i = (y * w + x) * 3
            color[i], color[i + 1], color[i + 2] = bg

    az = math.radians(azimuth_deg)
    el = math.radians(10.0)
    view = (math.cos(el) * math.sin(az), math.sin(el), math.cos(el) * math.cos(az))
    right = norm(cross((0.0, 1.0, 0.0), view))
    up = cross(view, right)
    cx = 0.0
    cy = (min(p[1] for p in mesh.verts) + max(p[1] for p in mesh.verts)) * 0.5
    cz = 0.0
    center = (cx, cy, cz)

    proj = []
    for p in mesh.verts:
        d = sub(p, center)
        proj.append((dot(d, right), dot(d, up), dot(d, view)))
    span = max(max(abs(p[0]) for p in proj), max(abs(p[1]) for p in proj)) * 2.0
    scale = (w * 0.86) / max(span, 1e-6)

    light = norm((-0.45, 0.78, 0.44))
    for i0, i1, i2 in mesh.tris:
        pa, pb, pc = mesh.verts[i0], mesh.verts[i1], mesh.verts[i2]
        n = norm(cross(sub(pb, pa), sub(pc, pa)))
        facing = dot(n, view)
        if facing <= 0.0:
            continue
        lam = max(0.0, dot(n, light))
        sky = 0.5 + 0.5 * n[1]
        hv = norm((light[0] + view[0], light[1] + view[1], light[2] + view[2]))
        spec = max(0.0, dot(n, hv)) ** 20 * 0.25
        light_col = 0.42 + 0.55 * lam + 0.14 * sky

        p0, p1, p2 = proj[i0], proj[i1], proj[i2]
        uv0, uv1, uv2 = mesh.uvs[i0], mesh.uvs[i1], mesh.uvs[i2]
        sx0 = w * 0.5 + p0[0] * scale
        sy0 = h * 0.5 - p0[1] * scale
        sx1 = w * 0.5 + p1[0] * scale
        sy1 = h * 0.5 - p1[1] * scale
        sx2 = w * 0.5 + p2[0] * scale
        sy2 = h * 0.5 - p2[1] * scale
        minx = max(0, int(min(sx0, sx1, sx2)))
        maxx = min(w - 1, int(max(sx0, sx1, sx2)) + 1)
        miny = max(0, int(min(sy0, sy1, sy2)))
        maxy = min(h - 1, int(max(sy0, sy1, sy2)) + 1)
        area = (sx1 - sx0) * (sy2 - sy0) - (sx2 - sx0) * (sy1 - sy0)
        if abs(area) < 1e-9:
            continue
        inv = 1.0 / area
        for py in range(miny, maxy + 1):
            for px in range(minx, maxx + 1):
                x = px + 0.5
                y = py + 0.5
                b0 = ((sx1 - x) * (sy2 - y) - (sx2 - x) * (sy1 - y)) * inv
                b1 = ((sx2 - x) * (sy0 - y) - (sx0 - x) * (sy2 - y)) * inv
                b2 = 1.0 - b0 - b1
                if b0 < 0 or b1 < 0 or b2 < 0:
                    continue
                z = p0[2] * b0 + p1[2] * b1 + p2[2] * b2
                idx = py * w + px
                if z <= zbuf[idx]:
                    continue
                zbuf[idx] = z
                u = uv0[0] * b0 + uv1[0] * b1 + uv2[0] * b2
                v = uv0[1] * b0 + uv1[1] * b1 + uv2[1] * b2
                tx = min(TEX_SIZE - 1, max(0, int(u * TEX_SIZE)))
                ty = min(TEX_SIZE - 1, max(0, int(v * TEX_SIZE)))
                alb = albedo.get(tx, ty)
                i = idx * 3
                color[i] = max(0, min(255, int(alb[0] * light_col + spec * 255.0)))
                color[i + 1] = max(0, min(255, int(alb[1] * light_col + spec * 255.0)))
                color[i + 2] = max(0, min(255, int(alb[2] * light_col + spec * 255.0)))

    out = Canvas(size, size)
    for y in range(size):
        for x in range(size):
            r = g = b = 0
            for oy in range(ss):
                for ox in range(ss):
                    i = ((y * ss + oy) * w + (x * ss + ox)) * 3
                    r += color[i]
                    g += color[i + 1]
                    b += color[i + 2]
            n = ss * ss
            out.set(x, y, (r / n, g / n, b / n))
    return out


def build_contact_sheet(cells, cell=300, gap=10, cols=4):
    rows = (len(cells) + cols - 1) // cols
    sheet = Canvas(cols * cell + (cols + 1) * gap, rows * cell + (rows + 1) * gap)
    for i in range(sheet.w * sheet.h):
        sheet.data[i * 4] = 14
        sheet.data[i * 4 + 1] = 15
        sheet.data[i * 4 + 2] = 20
    for i, img in enumerate(cells):
        ox = gap + (i % cols) * (cell + gap)
        oy = gap + (i // cols) * (cell + gap)
        for y in range(cell):
            for x in range(cell):
                sheet.set(ox + x, oy + y, img.get(x, y))
    return sheet


# ---------------------------------------------------------------------------
def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--out", default=CHAR_DIR)
    parser.add_argument("--preview", default=None,
                        help="directory for CPU reference renders (not committed)")
    parser.add_argument("--only", action="append", default=[],
                        help="build only the given character id(s)")
    args = parser.parse_args()

    os.makedirs(args.out, exist_ok=True)
    manifest = {
        "version": "v0.2.2",
        "generated_by": "tools/gen_fixer_characters.py",
        "license": LICENSE,
        "author": AUTHOR,
        "rig": {
            "bones": BONE_NAMES,
            "bone_count": len(BONE_NAMES),
            "height_m": TARGET_HEIGHT,
            "feet_y": 0.0,
            "bind_pose": "identity rest rotations, inverse bind = translate(-joint)",
            "weights": "JOINTS_0 u8 + WEIGHTS_0 f32, max 4 influences, normalised",
        },
        "atlas": {
            "size": [TEX_SIZE, TEX_SIZE],
            "tile_size": TILE_SIZE,
            "tiles": {str(k): v for k, v in TILE_NAMES.items()},
            "albedo": "albedo.png (sRGB)",
            "orm": "rough.png (linear, R=AO G=roughness B=metallic)",
        },
        "pipeline": {
            "geometry": "assets/characters/<id>/<id>.glb (1 mesh / 1 primitive / 1 material)",
            "material_dir": "assets/characters/<id>/ (albedo.png + rough.png for PbrMaterial::from_dir_or_solid)",
            "engine_load": "RiggedCharacter::load -> gltf::import",
            "units": "metres, +Y up, front +Z, +X character-left, pivot bottom-centre",
        },
        "items": [],
    }

    previews = []
    for spec in SPECS:
        if args.only and spec["id"] not in args.only:
            continue
        joints, mesh = spec["builder"]()
        albedo, orm = build_textures(spec["palette"], spec["seed"])
        albedo_png = albedo.to_png(0xF8)
        orm_png = orm.to_png(0xF8)

        char_dir = os.path.join(args.out, spec["id"])
        os.makedirs(char_dir, exist_ok=True)
        with open(os.path.join(char_dir, "albedo.png"), "wb") as handle:
            handle.write(albedo_png)
        with open(os.path.join(char_dir, "rough.png"), "wb") as handle:
            handle.write(orm_png)

        glb_path = os.path.join(char_dir, spec["id"] + ".glb")
        stats = write_glb(glb_path, spec["id"], spec["label"], joints, mesh,
                          albedo_png, orm_png)
        stats.update({
            "id": spec["id"],
            "label": spec["label"],
            "role": spec["role"],
            "glb": os.path.relpath(glb_path, ROOT).replace(os.sep, "/"),
            "glb_bytes": stats["bytes"],
            "draw_calls": 1,
            "bones": len(BONE_NAMES),
            "materials": 1,
            "textures": {
                "albedo": os.path.relpath(os.path.join(char_dir, "albedo.png"), ROOT).replace(os.sep, "/"),
                "orm": os.path.relpath(os.path.join(char_dir, "rough.png"), ROOT).replace(os.sep, "/"),
                "size": [TEX_SIZE, TEX_SIZE],
            },
            "license": LICENSE,
            "source": "procedural (tools/gen_fixer_characters.py)",
            "notes": spec["notes"],
        })
        stats.pop("bytes")
        manifest["items"].append(stats)

        if args.preview:
            os.makedirs(args.preview, exist_ok=True)
            for az, tag in ((0, "front"), (34, "threequarter")):
                img = render_character(mesh, albedo, az)
                img.to_png()
                path = os.path.join(args.preview, f"{spec['id']}_{tag}.png")
                with open(path, "wb") as handle:
                    handle.write(img.to_png())
                previews.append(img)
                print(f"  preview {path}")

    manifest_path = os.path.join(args.out, "characters_manifest.json")
    # v0.2.3: `characters_manifest.json` is the single character manifest. Keep
    # the sections and items owned by the police/attachment generators so a
    # fixer re-run never drops them.
    if os.path.isfile(manifest_path):
        with open(manifest_path, encoding="utf-8") as handle:
            existing = json.load(handle)
        fresh_ids = {item["id"] for item in manifest["items"]}
        kept = [item for item in existing.get("items", []) if item["id"] not in fresh_ids]
        manifest["items"] = kept + manifest["items"]
        for key in ("base_rigs", "appearance", "attachments", "single_source_of_truth"):
            if key in existing:
                manifest[key] = existing[key]
        if "version" in existing:
            manifest["version"] = existing["version"]
        manifest["generated_by"] = (existing.get("generated_by") or "") + \
            ("" if "gen_fixer_characters.py" in (existing.get("generated_by") or "")
             else " + tools/gen_fixer_characters.py")
    with open(manifest_path, "w", encoding="utf-8") as handle:
        json.dump(manifest, handle, indent=2)
        handle.write("\n")
    print(f"[fixer] wrote {os.path.relpath(manifest_path, ROOT)} "
          f"({len(manifest['items'])} characters)")

    if previews:
        sheet = build_contact_sheet(previews)
        sheet_path = os.path.join(args.preview, "fixers_contact_sheet.png")
        with open(sheet_path, "wb") as handle:
            handle.write(sheet.to_png())
        print(f"[fixer] contact sheet {sheet_path}")


if __name__ == "__main__":
    main()
