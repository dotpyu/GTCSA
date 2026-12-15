#!/usr/bin/env python3
"""Generate the CC0 v0.2.2 police officers for the CS3 17-bone character rig.

Both characters are authored procedurally here (no third-party art, CC0 1.0)
and baked into a self-contained GLB that matches the existing CS3 contract
(`crates/GTCSA/src/character_rig.rs`, `tools/retarget_character.py`):

  assets/characters/police/police.glb                    patrol officer
  assets/characters/police/albedo.png                    sRGB palette atlas
  assets/characters/police/rough.png                     ORM (R=AO G=rough B=metal)
  assets/characters/police_tactical/police_tactical.glb  tactical variant (same rig)
  assets/characters/characters_manifest.json             asset manifest entry

Contract enforced by the generator and by `cargo test`:
  * exactly 17 joints (Hips..FootR), identity rest rotations,
  * one mesh, one primitive, one material -> one draw call,
  * 1.80 m tall, feet on y=0, bind pose, +Z front, +X is the character's left,
  * JOINTS_0 (u8) + WEIGHTS_0 (f32, normalised, <=4 influences),
  * a 256x256 palette PBR pair shared by the GLB and `PbrMaterial::from_dir_or_solid`.

The patrol officer follows the GTA/HK reference: navy short-sleeve uniform shirt,
dark navy trousers, peaked cap with a gold badge, shoulder patches, duty belt
with pouches/radio/holster and black boots. The sidearm is holstered on the belt
grip-up so both hands stay free for the existing weapon IK; no gun is modelled
in either hand.

Usage:
  python3 tools/gen_police_character.py
  python3 tools/gen_police_character.py --preview /tmp/police-preview

No third-party Python packages are required.
"""

from __future__ import annotations

import argparse
import json
import math
import os
import struct
import zlib

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
CHAR_DIR = os.path.join(ROOT, "assets", "characters")

TEX = 256
TILE = 64
COLS = TEX // TILE
PAD = 2.0

LICENSE = "CC0-1.0"
AUTHOR = "GTCSA team (procedural)"
TAU = math.pi * 2.0

# ---------------------------------------------------------------------------
# CS3 canonical skeleton (mirrors character_rig.rs BONE_* and rig_character.rs)
# ---------------------------------------------------------------------------
BONE_NAMES = [
    "Hips", "Spine", "Chest", "Neck", "Head",
    "UpperArmL", "ForeArmL", "HandL",
    "UpperArmR", "ForeArmR", "HandR",
    "ThighL", "ShinL", "ThighR", "ShinR", "FootL", "FootR",
]
BONE_PARENT = [
    None, 0, 1, 2, 3,
    2, 5, 6,
    2, 8, 9,
    0, 11, 0, 13,
    12, 14,
]
BONE_POS = [
    (0.0, 0.92, 0.0), (0.0, 1.10, 0.0), (0.0, 1.30, 0.0),
    (0.0, 1.49, 0.0), (0.0, 1.62, 0.01),
    (0.20, 1.40, -0.01), (0.31, 1.12, -0.01), (0.39, 0.85, 0.01),
    (-0.20, 1.40, -0.01), (-0.31, 1.12, -0.01), (-0.39, 0.85, 0.01),
    (0.11, 0.88, 0.0), (0.11, 0.47, 0.0),
    (-0.11, 0.88, 0.0), (-0.11, 0.47, 0.0),
    (0.11, 0.095, 0.0), (-0.11, 0.095, 0.0),
]
BONE_END = [
    (0.0, 1.10, 0.0), (0.0, 1.30, 0.0), (0.0, 1.49, 0.0),
    (0.0, 1.62, 0.01), (0.0, 1.80, 0.01),
    (0.31, 1.12, -0.01), (0.39, 0.85, 0.01), (0.43, 0.72, 0.01),
    (-0.31, 1.12, -0.01), (-0.39, 0.85, 0.01), (-0.43, 0.72, 0.01),
    (0.11, 0.47, 0.0), (0.11, 0.095, 0.0),
    (-0.11, 0.47, 0.0), (-0.11, 0.095, 0.0),
    (0.11, 0.015, 0.14), (-0.11, 0.015, 0.14),
]

# ---------------------------------------------------------------------------
# 256x256 palette atlas (4x4 tiles x 64 px)
# ---------------------------------------------------------------------------
(NAVY_SHIRT, NAVY_TROUSER, SKIN, HAIR, LEATHER, RUBBER, GOLD, SILVER,
 PATCH, CAP_NAVY, SHIRT_BLACK, EYE, POLICE_TEXT, BOOT, VEST, NAMEPLATE) = range(16)

TILE_NAMES = {
    NAVY_SHIRT: "navy_shirt", NAVY_TROUSER: "navy_trouser", SKIN: "skin",
    HAIR: "hair", LEATHER: "black_leather", RUBBER: "rubber",
    GOLD: "gold_trim", SILVER: "silver", PATCH: "shoulder_patch",
    CAP_NAVY: "cap_navy", SHIRT_BLACK: "black_undershirt", EYE: "eye_decal",
    POLICE_TEXT: "police_back_text", BOOT: "boot_leather", VEST: "tactical_vest",
    NAMEPLATE: "nameplate",
}

BASE_PALETTE = {
    NAVY_SHIRT: ((44, 52, 82), 0.88, 0.0),
    NAVY_TROUSER: ((30, 35, 58), 0.90, 0.0),
    SKIN: ((198, 152, 120), 0.60, 0.0),
    HAIR: ((26, 22, 20), 0.74, 0.0),
    LEATHER: ((36, 34, 39), 0.46, 0.02),
    RUBBER: ((20, 21, 24), 0.94, 0.0),
    GOLD: ((198, 160, 78), 0.28, 0.92),
    SILVER: ((184, 190, 198), 0.24, 0.95),
    PATCH: ((38, 46, 74), 0.86, 0.0),
    CAP_NAVY: ((38, 44, 70), 0.78, 0.0),
    SHIRT_BLACK: ((34, 36, 42), 0.86, 0.0),
    EYE: ((198, 152, 120), 0.58, 0.0),
    POLICE_TEXT: ((44, 52, 82), 0.88, 0.0),
    BOOT: ((24, 22, 25), 0.46, 0.02),
    VEST: ((42, 44, 40), 0.84, 0.0),
    NAMEPLATE: ((206, 204, 194), 0.40, 0.22),
}

TACTICAL_PALETTE = dict(BASE_PALETTE)
TACTICAL_PALETTE.update({
    NAVY_SHIRT: ((36, 38, 36), 0.90, 0.0),
    NAVY_TROUSER: ((33, 34, 36), 0.90, 0.0),
    CAP_NAVY: ((26, 27, 28), 0.52, 0.06),
    PATCH: ((28, 30, 34), 0.84, 0.0),
    POLICE_TEXT: ((36, 38, 36), 0.90, 0.0),
})


def clamp8(v):
    return 0 if v < 0 else (255 if v > 255 else int(v))


def mix(c0, c1, t):
    return tuple(c0[i] + (c1[i] - c0[i]) * t for i in range(3))


def hash01(x, y, seed):
    n = (x * 374761393 + y * 668265263 + seed * 1442695040888963407) & 0xFFFFFFFF
    n = ((n ^ (n >> 13)) * 1274126177) & 0xFFFFFFFF
    n ^= n >> 16
    return (n & 0xFFFFFF) / float(0xFFFFFF)


class Canvas:
    def __init__(self, width, height):
        self.w = width
        self.h = height
        self.data = bytearray(width * height * 4)
        for i in range(width * height):
            self.data[i * 4 + 3] = 255

    def set(self, x, y, color):
        if 0 <= x < self.w and 0 <= y < self.h:
            i = (y * self.w + x) * 4
            self.data[i] = clamp8(color[0])
            self.data[i + 1] = clamp8(color[1])
            self.data[i + 2] = clamp8(color[2])

    def get(self, x, y):
        i = (y * self.w + x) * 4
        return self.data[i], self.data[i + 1], self.data[i + 2]

    def rect(self, x0, y0, x1, y1, color):
        for y in range(int(y0), int(y1) + 1):
            for x in range(int(x0), int(x1) + 1):
                self.set(x, y, color)

    def line(self, x0, y0, x1, y1, color, width=0):
        steps = int(max(abs(x1 - x0), abs(y1 - y0))) + 1
        for i in range(steps + 1):
            t = i / steps
            x = int(round(x0 + (x1 - x0) * t))
            y = int(round(y0 + (y1 - y0) * t))
            if width <= 0:
                self.set(x, y, color)
            else:
                for dy in range(-width, width + 1):
                    self.set(x, y + dy, color)

    def disc(self, cx, cy, radius, color):
        r2 = radius * radius
        for y in range(int(cy - radius) - 1, int(cy + radius) + 2):
            for x in range(int(cx - radius) - 1, int(cx + radius) + 2):
                if (x - cx) ** 2 + (y - cy) ** 2 <= r2:
                    self.set(x, y, color)

    def to_png(self):
        raw = bytearray()
        for y in range(self.h):
            raw.append(0)
            raw.extend(self.data[y * self.w * 4:(y + 1) * self.w * 4])
        compressed = zlib.compress(bytes(raw), 9)

        def chunk(tag, payload):
            return (struct.pack(">I", len(payload)) + tag + payload
                    + struct.pack(">I", zlib.crc32(tag + payload) & 0xFFFFFFFF))

        return (b"\x89PNG\r\n\x1a\n"
                + chunk(b"IHDR", struct.pack(">IIBBBBB", self.w, self.h, 8, 6, 0, 0, 0))
                + chunk(b"IDAT", compressed)
                + chunk(b"IEND", b""))


# ---------------------------------------------------------------------------
# Palette painting
# ---------------------------------------------------------------------------
FONT_3x5 = {
    "P": ("111", "101", "111", "100", "100"),
    "O": ("111", "101", "101", "101", "111"),
    "L": ("100", "100", "100", "100", "111"),
    "I": ("111", "010", "010", "010", "111"),
    "C": ("111", "100", "100", "100", "111"),
    "E": ("111", "100", "111", "100", "111"),
    "S": ("111", "100", "111", "001", "111"),
    "W": ("101", "101", "101", "111", "101"),
    "A": ("010", "101", "111", "101", "101"),
    "T": ("111", "010", "010", "010", "010"),
    "H": ("101", "101", "111", "101", "101"),
    "K": ("101", "110", "100", "110", "101"),
}


def tile_origin(tile):
    return (tile % COLS) * TILE, (tile // COLS) * TILE


def paint_text(cv, ox, oy, text, color, scale=2, center_x=None):
    widths = [len(g[0]) * scale + scale for g in (FONT_3x5[c] for c in text)]
    total = sum(widths) - scale
    x = ox + (TILE - total) // 2 if center_x is None else center_x
    for ch in text:
        glyph = FONT_3x5[ch]
        for gy, row in enumerate(glyph):
            for gx, bit in enumerate(row):
                if bit == "1":
                    cv.rect(x + gx * scale, oy + gy * scale,
                            x + gx * scale + scale - 1, oy + gy * scale + scale - 1, color)
        x += len(glyph[0]) * scale + scale


def paint_fabric(cv, tile, base, seed, weave=2):
    ox, oy = tile_origin(tile)
    for y in range(TILE):
        for x in range(TILE):
            n = hash01(x // 2, y // 2, seed + tile * 11)
            shade = 1.0 + (n - 0.5) * 0.10
            if (x // weave + y // weave) % 2 == 0:
                shade *= 0.965
            cv.set(ox + x, oy + y,
                   (base[0] * shade, base[1] * shade, base[2] * shade))


def paint_tile_albedo(cv, tile, palette, seed):
    base, _, _ = palette[tile]
    ox, oy = tile_origin(tile)

    if tile == SKIN:
        for y in range(TILE):
            for x in range(TILE):
                n = hash01(x // 3, y // 3, seed + 5)
                shade = 1.0 + (n - 0.5) * 0.07 + (y / TILE - 0.5) * 0.05
                cv.set(ox + x, oy + y, (base[0] * shade, base[1] * shade, base[2] * shade))
        return

    if tile == EYE:
        paint_fabric(cv, tile, BASE_PALETTE[SKIN][0], seed + 3)
        white = (228, 224, 214)
        for x in range(4, 60):
            t = (x - 4) / 55.0
            half = 11.0 * math.sin(t * math.pi) ** 0.5
            for y in range(int(33 - half), int(33 + half) + 1):
                cv.set(ox + x, oy + y, white)
        cv.line(ox + 4, oy + 21, ox + 59, oy + 21, (40, 30, 26), 1)
        cv.disc(ox + 32, oy + 33, 10.0, (72, 50, 34))
        cv.disc(ox + 32, oy + 33, 5.2, (10, 8, 8))
        cv.disc(ox + 36, oy + 29, 1.6, (240, 238, 230))
        return

    if tile == PATCH:
        paint_fabric(cv, tile, base, seed + 9, weave=1)
        gold = (184, 156, 92)
        cv.rect(ox + 2, oy + 2, ox + 61, oy + 61, gold)
        cv.rect(ox + 5, oy + 5, ox + 58, oy + 58, (26, 32, 52))
        for y in range(11, 54):
            half = 17 if y < 40 else 17 - (y - 40) * 0.9
            cv.rect(ox + int(32 - half), oy + y, ox + int(32 + half), oy + y,
                    (230, 228, 218))
        cv.rect(ox + 20, oy + 18, ox + 44, oy + 22, (150, 40, 36))
        cv.rect(ox + 20, oy + 26, ox + 44, oy + 29, (40, 52, 88))
        paint_text(cv, ox, oy + 34, "HK", (40, 52, 88), scale=1, center_x=ox + 22)
        return

    if tile == POLICE_TEXT:
        paint_fabric(cv, tile, base, seed + 13)
        paint_text(cv, ox, oy + 22, "POLICE", (232, 230, 220), scale=2)
        return

    if tile == NAMEPLATE:
        for y in range(TILE):
            for x in range(TILE):
                n = hash01(x // 4, y // 4, seed + 2)
                c = mix(base, (238, 238, 234), n * 0.5)
                cv.set(ox + x, oy + y, c)
        cv.rect(ox + 3, oy + 3, ox + 60, oy + 60, (120, 120, 116))
        cv.rect(ox + 5, oy + 5, ox + 58, oy + 58, (212, 210, 200))
        for i in range(2):
            cv.rect(ox + 9, oy + 22 + i * 10, ox + 54 - i * 12, oy + 25 + i * 10, (46, 46, 48))
        cv.rect(ox + 8, oy + 12, ox + 56, oy + 15, (150, 150, 146))
        return

    if tile == GOLD or tile == SILVER:
        for y in range(TILE):
            for x in range(TILE):
                sheen = 0.55 + 0.45 * math.sin((x * 0.9 + y * 0.5) * 0.16)
                n = hash01(x // 2, y // 2, seed + tile)
                c = mix(base, (255, 250, 226) if tile == GOLD else (244, 248, 252),
                        0.55 * sheen)
                if n > 0.94:
                    c = mix(c, (70, 62, 40) if tile == GOLD else (60, 66, 74), 0.5)
                cv.set(ox + x, oy + y, c)
        return

    if tile == LEATHER:
        paint_fabric(cv, tile, base, seed + 21, weave=3)
        for i in range(5):
            y = 8 + i * 11
            cv.line(ox + 4, oy + y, ox + 59, oy + y + 1, (48, 46, 52))
        return

    if tile == BOOT:
        paint_fabric(cv, tile, base, seed + 31, weave=2)
        for i in range(3):
            y = 14 + i * 16
            cv.line(ox + 6, oy + y, ox + 57, oy + y, (46, 43, 47))
            cv.line(ox + 6, oy + y + 2, ox + 57, oy + y + 2, (34, 32, 35))
        for x in range(10, 56, 7):
            cv.rect(ox + x, oy + 8, ox + x + 2, oy + 10, (58, 54, 58))
        return

    if tile == RUBBER:
        paint_fabric(cv, tile, base, seed + 41, weave=1)
        for y in range(6, 60, 8):
            cv.rect(ox + 4, oy + y, ox + 59, oy + y + 2, (34, 35, 38))
        return

    if tile == VEST:
        paint_fabric(cv, tile, base, seed + 51, weave=2)
        for y in range(8, 60, 10):
            cv.rect(ox + 4, oy + y, ox + 59, oy + y + 2, (30, 31, 29))
            cv.rect(ox + 4, oy + y + 2, ox + 59, oy + y + 3, (56, 58, 52))
        return

    if tile == HAIR:
        paint_fabric(cv, tile, base, seed + 61, weave=1)
        for i in range(26):
            x = (i * 11) % TILE
            cv.line(ox + x, oy + 2, ox + x + 3, oy + 61, (48, 42, 38))
        return

    if tile == NAVY_TROUSER:
        paint_fabric(cv, tile, base, seed + 71, weave=3)
        for y in range(TILE):
            for x in range(TILE):
                if (x + y) % 6 < 1:
                    cv.set(ox + x, oy + y, (base[0] * 1.14, base[1] * 1.14, base[2] * 1.12))
        return

    paint_fabric(cv, tile, base, seed + 81, weave=2)


def paint_orm(cv, tile, palette, seed):
    rough, metal = palette[tile][1], palette[tile][2]
    ox, oy = tile_origin(tile)
    for y in range(TILE):
        for x in range(TILE):
            edge = min(x, y, TILE - 1 - x, TILE - 1 - y)
            ao = 0.74 + 0.26 * min(1.0, edge / 9.0)
            n = (hash01(x // 4, y // 4, seed + tile * 13) - 0.5) * 0.07
            r = max(0.0, min(1.0, rough + n))
            m = max(0.0, min(1.0, metal + n * 0.4))
            cv.set(ox + x, oy + y, (ao * 255.0, r * 255.0, m * 255.0))


def build_textures(tactical, seed):
    palette = TACTICAL_PALETTE if tactical else BASE_PALETTE
    albedo = Canvas(TEX, TEX)
    orm = Canvas(TEX, TEX)
    for tile in range(16):
        paint_tile_albedo(albedo, tile, palette, seed)
        paint_orm(orm, tile, palette, seed)
    return albedo, orm


def tile_rect(tile):
    col, row = tile % COLS, tile // COLS
    u0 = (col * TILE + PAD) / TEX
    u1 = (col * TILE + TILE - PAD) / TEX
    v0 = (row * TILE + PAD) / TEX
    v1 = (row * TILE + TILE - PAD) / TEX
    return u0, v0, u1, v1


# ---------------------------------------------------------------------------
# Vector helpers
# ---------------------------------------------------------------------------
def vadd(a, b):
    return (a[0] + b[0], a[1] + b[1], a[2] + b[2])


def vsub(a, b):
    return (a[0] - b[0], a[1] - b[1], a[2] - b[2])


def vmul(a, s):
    return (a[0] * s, a[1] * s, a[2] * s)


def vcross(a, b):
    return (a[1] * b[2] - a[2] * b[1],
            a[2] * b[0] - a[0] * b[2],
            a[0] * b[1] - a[1] * b[0])


def vdot(a, b):
    return a[0] * b[0] + a[1] * b[1] + a[2] * b[2]


def vlen(a):
    return math.sqrt(vdot(a, a))


def vnorm(a):
    n = vlen(a)
    if n < 1e-9:
        return (0.0, 1.0, 0.0)
    return (a[0] / n, a[1] / n, a[2] / n)


def vneg(a):
    return (-a[0], -a[1], -a[2])


def dist_to_segment(p, a, b):
    ab = vsub(b, a)
    l2 = vdot(ab, ab)
    if l2 < 1e-12:
        return vlen(vsub(p, a))
    t = max(0.0, min(1.0, vdot(vsub(p, a), ab) / l2))
    return vlen(vsub(p, vadd(a, vmul(ab, t))))


def rigid(bone):
    def fn(_p):
        return [bone, 0, 0, 0], [1.0, 0.0, 0.0, 0.0]
    return fn


def weight_candidates(candidates):
    def fn(p):
        scored = []
        for b in candidates:
            d = dist_to_segment(p, BONE_POS[b], BONE_END[b])
            scored.append((1.0 / ((d * d + 0.0006) ** 2), b))
        scored.sort(reverse=True)
        scored = scored[:4]
        total = sum(w for w, _ in scored) or 1.0
        joints = [b for _, b in scored] + [0] * (4 - len(scored))
        weights = [w / total for w, _ in scored] + [0.0] * (4 - len(scored))
        return joints, weights
    return fn


W_TORSO = weight_candidates([0, 1, 2, 3])
W_HEAD = weight_candidates([3, 4])
W_ARM_L = weight_candidates([2, 5, 6, 7])
W_ARM_R = weight_candidates([2, 8, 9, 10])
W_HAND_L = weight_candidates([6, 7])
W_HAND_R = weight_candidates([9, 10])
W_LEG_L = weight_candidates([0, 11, 12, 15])
W_LEG_R = weight_candidates([0, 13, 14, 16])
W_FOOT_L = weight_candidates([12, 15])
W_FOOT_R = weight_candidates([14, 16])
W_HEAD_RIGID = rigid(4)
W_CHEST_RIGID = rigid(2)
W_HIPS_RIGID = rigid(0)
W_PATCH_L = rigid(5)
W_PATCH_R = rigid(8)


# ---------------------------------------------------------------------------
# Skinned mesh builder
# ---------------------------------------------------------------------------
class Mesh:
    def __init__(self):
        self.pos = []
        self.nrm = []
        self.uv = []
        self.jnt = []
        self.wgt = []
        self.idx = []
        self.tile_hist = {}

    def _vert(self, p, n, uv, wfn):
        j, w = wfn(p)
        i = len(self.pos)
        self.pos.append(p)
        self.nrm.append(n)
        self.uv.append(uv)
        self.jnt.append(j)
        self.wgt.append(w)
        return i

    def tri(self, p, nn, tile, wfn, outward):
        fn = vcross(vsub(p[1], p[0]), vsub(p[2], p[0]))
        if vdot(fn, outward) < 0.0:
            p = [p[0], p[2], p[1]]
            nn = [nn[0], nn[2], nn[1]]
        u0, v0, u1, v1 = tile_rect(tile)
        uvs = ((u0, v1), (u1, v0), (u0, v0))
        base = len(self.pos)
        for k in range(3):
            self._vert(p[k], nn[k], uvs[k], wfn)
        self.idx.extend((base, base + 1, base + 2))
        self.tile_hist[tile] = self.tile_hist.get(tile, 0) + 1

    def quad(self, p, nn, tile, wfn, outward):
        fn = vcross(vsub(p[1], p[0]), vsub(p[2], p[0]))
        if vdot(fn, outward) < 0.0:
            p = [p[0], p[3], p[2], p[1]]
            nn = [nn[0], nn[3], nn[2], nn[1]]
        u0, v0, u1, v1 = tile_rect(tile)
        uvs = ((u0, v1), (u1, v1), (u1, v0), (u0, v0))
        base = len(self.pos)
        for k in range(4):
            self._vert(p[k], nn[k], uvs[k], wfn)
        self.idx.extend((base, base + 1, base + 2, base, base + 2, base + 3))
        self.tile_hist[tile] = self.tile_hist.get(tile, 0) + 1

    def loft(self, rings, tiles, wfn, ex=2.2, segs=16, cap_start=None,
             cap_end=None, frames=None, filt=None):
        n = len(rings)
        if isinstance(tiles, int):
            tiles = [tiles] * (n - 1)
        grid = []
        for i, (c, rx, rz) in enumerate(rings):
            right, fwd = frames[i] if frames else ((1.0, 0.0, 0.0), (0.0, 0.0, 1.0))
            row = []
            for k in range(segs + 1):
                a = TAU * k / segs
                cs, sn = math.cos(a), math.sin(a)
                ux = math.copysign(abs(cs) ** (2.0 / ex), cs)
                uz = math.copysign(abs(sn) ** (2.0 / ex), sn)
                row.append((c[0] + right[0] * ux * rx + fwd[0] * uz * rz,
                            c[1] + right[1] * ux * rx + fwd[1] * uz * rz,
                            c[2] + right[2] * ux * rx + fwd[2] * uz * rz))
            grid.append(row)

        normals = []
        for i in range(n):
            row = []
            up_i = min(i + 1, n - 1)
            dn_i = max(i - 1, 0)
            for k in range(segs):
                du = vsub(grid[i][(k + 1) % segs], grid[i][(k - 1) % segs])
                dv = vsub(grid[up_i][k], grid[dn_i][k])
                nn = vcross(dv, du)
                if vdot(nn, vsub(grid[i][k], rings[i][0])) < 0.0:
                    nn = vneg(nn)
                row.append(vnorm(nn))
            normals.append(row)

        for i in range(n - 1):
            tile = tiles[i]
            for k in range(segs):
                p = [grid[i][k], grid[i][k + 1], grid[i + 1][k + 1], grid[i + 1][k]]
                nn = [normals[i][k], normals[i][(k + 1) % segs],
                      normals[i + 1][(k + 1) % segs], normals[i + 1][k]]
                if filt is not None and not filt(p, i, k):
                    continue
                cen = tuple((p[0][c] + p[2][c]) * 0.5 for c in range(3))
                mid = tuple((rings[i][0][c] + rings[i + 1][0][c]) * 0.5 for c in range(3))
                self.quad(p, nn, tile, wfn, vsub(cen, mid))

        if cap_start is not None:
            axis = vnorm(vsub(rings[1][0], rings[0][0]))
            out = vneg(axis)
            for k in range(segs):
                self.tri([rings[0][0], grid[0][(k + 1) % segs], grid[0][k]],
                         [out, out, out], cap_start, wfn, out)
        if cap_end is not None:
            axis = vnorm(vsub(rings[-1][0], rings[-2][0]))
            for k in range(segs):
                self.tri([rings[-1][0], grid[-1][k], grid[-1][(k + 1) % segs]],
                         [axis, axis, axis], cap_end, wfn, axis)

    def chamfer_box(self, center, size, tile, wfn, chamfer=0.0, rot=None,
                    edge_tile=None, corner_tile=None):
        cx, cy, cz = center
        hx, hy, hz = size[0] * 0.5, size[1] * 0.5, size[2] * 0.5
        ch = max(0.0, min(chamfer, min(hx, hy, hz) * 0.9))
        edge_tile = tile if edge_tile is None else edge_tile
        corner_tile = edge_tile if corner_tile is None else corner_tile

        def xf(p):
            x, y, z = p
            if rot is not None:
                x, y, z = (rot[0][0] * x + rot[0][1] * y + rot[0][2] * z,
                           rot[1][0] * x + rot[1][1] * y + rot[1][2] * z,
                           rot[2][0] * x + rot[2][1] * y + rot[2][2] * z)
            return (cx + x, cy + y, cz + z)

        def xd(v):
            if rot is None:
                return v
            return (rot[0][0] * v[0] + rot[0][1] * v[1] + rot[0][2] * v[2],
                    rot[1][0] * v[0] + rot[1][1] * v[1] + rot[1][2] * v[2],
                    rot[2][0] * v[0] + rot[2][1] * v[1] + rot[2][2] * v[2])

        lo = (-hx, -hy, -hz)
        hi = (hx, hy, hz)
        half = (hx, hy, hz)

        for axis in range(3):
            for sign in (-1, 1):
                other = [i for i in range(3) if i != axis]
                pts = []
                for sa, sb in ((-1, -1), (1, -1), (1, 1), (-1, 1)):
                    p = [0.0, 0.0, 0.0]
                    p[axis] = hi[axis] if sign > 0 else lo[axis]
                    p[other[0]] = sa * (half[other[0]] - ch)
                    p[other[1]] = sb * (half[other[1]] - ch)
                    pts.append(xf(p))
                outward = [0.0, 0.0, 0.0]
                outward[axis] = float(sign)
                self.quad(pts, [vnorm(xd(outward))] * 4, tile, wfn, xd(outward))

        if ch <= 1e-6:
            return

        for axis in range(3):
            for axis_b in range(3):
                if axis_b == axis:
                    continue
                axis_c = 3 - axis - axis_b
                for sa in (-1, 1):
                    for sb in (-1, 1):
                        corners = {}
                        for sgn_c in (-1, 1):
                            pa = [0.0, 0.0, 0.0]
                            pa[axis] = hi[axis] if sa > 0 else lo[axis]
                            pa[axis_b] = sb * (half[axis_b] - ch)
                            pa[axis_c] = sgn_c * (half[axis_c] - ch)
                            pb = [0.0, 0.0, 0.0]
                            pb[axis] = sa * (half[axis] - ch)
                            pb[axis_b] = hi[axis_b] if sb > 0 else lo[axis_b]
                            pb[axis_c] = sgn_c * (half[axis_c] - ch)
                            corners[(sgn_c, 0)] = pa
                            corners[(sgn_c, 1)] = pb
                        p = [xf(corners[(-1, 0)]), xf(corners[(1, 0)]),
                             xf(corners[(1, 1)]), xf(corners[(-1, 1)])]
                        outward = [0.0, 0.0, 0.0]
                        outward[axis] = float(sa)
                        outward[axis_b] = float(sb)
                        self.quad(p, [vnorm(xd(outward))] * 4, edge_tile, wfn, xd(outward))

        for sx in (-1, 1):
            for sy in (-1, 1):
                for sz in (-1, 1):
                    p = [xf((sx * hx, sy * (hy - ch), sz * (hz - ch))),
                         xf((sx * (hx - ch), sy * hy, sz * (hz - ch))),
                         xf((sx * (hx - ch), sy * (hy - ch), sz * hz))]
                    outward = (float(sx), float(sy), float(sz))
                    self.tri(p, [vnorm(xd(outward))] * 3, corner_tile, wfn, xd(outward))

    def box(self, center, size, tile, wfn, chamfer=0.0, rot=None):
        self.chamfer_box(center, size, tile, wfn, chamfer, rot)

    def plate(self, center, u, v, w, h, tile, wfn, normal=None):
        u = vnorm(u)
        v = vnorm(v)
        n = vnorm(vcross(u, v)) if normal is None else vnorm(normal)
        p = [vadd(center, vadd(vmul(u, -w * 0.5), vmul(v, -h * 0.5))),
             vadd(center, vadd(vmul(u, w * 0.5), vmul(v, -h * 0.5))),
             vadd(center, vadd(vmul(u, w * 0.5), vmul(v, h * 0.5))),
             vadd(center, vadd(vmul(u, -w * 0.5), vmul(v, h * 0.5)))]
        self.quad(p, [n] * 4, tile, wfn, n)

    def tri_plate(self, p, tile, wfn, normal):
        n = vnorm(normal)
        self.tri(p, [n, n, n], tile, wfn, n)


def path_frames(points):
    frames = []
    for i, p in enumerate(points):
        if i == 0:
            t = vsub(points[1], points[0])
        elif i == len(points) - 1:
            t = vsub(points[-1], points[-2])
        else:
            t = vsub(points[i + 1], points[i - 1])
        t = vnorm(t)
        right = vcross(t, (0.0, 0.0, 1.0))
        if vlen(right) < 1e-4:
            right = (1.0, 0.0, 0.0)
        right = vnorm(right)
        fwd = vnorm(vcross(right, t))
        frames.append((right, fwd))
    return frames


# ---------------------------------------------------------------------------
# Character
# ---------------------------------------------------------------------------
def build_character(tactical=False):
    m = Mesh()

    # --- torso: trousers below the belt line, shirt above -------------------
    torso_rings = [
        ((0.0, 0.845, 0.0), 0.150, 0.098),
        ((0.0, 0.900, 0.0), 0.163, 0.108),
        ((0.0, 0.960, 0.0), 0.160, 0.106),
        ((0.0, 1.000, 0.0), 0.152, 0.100),
        ((0.0, 1.060, 0.0), 0.150, 0.099),
        ((0.0, 1.140, 0.0), 0.162, 0.106),
        ((0.0, 1.220, 0.0), 0.176, 0.114),
        ((0.0, 1.300, 0.0), 0.186, 0.118),
        ((0.0, 1.360, 0.0), 0.193, 0.114),
        ((0.0, 1.405, 0.0), 0.196, 0.106),
        ((0.0, 1.432, 0.0), 0.174, 0.100),
        ((0.0, 1.458, 0.0), 0.128, 0.090),
        ((0.0, 1.478, 0.0), 0.084, 0.078),
    ]
    torso_tiles = [NAVY_TROUSER] * 3 + [NAVY_SHIRT] * 9
    m.loft(torso_rings, torso_tiles, W_TORSO, ex=2.35, segs=24,
           cap_start=NAVY_TROUSER, cap_end=None)

    # --- neck & head --------------------------------------------------------
    neck_rings = [
        ((0.0, 1.430, 0.0), 0.064, 0.064),
        ((0.0, 1.505, 0.0), 0.058, 0.060),
        ((0.0, 1.558, 0.004), 0.056, 0.058),
    ]
    m.loft(neck_rings, SKIN, W_HEAD, ex=2.1, segs=14)

    head_rings = [
        ((0.0, 1.545, 0.010), 0.060, 0.072),
        ((0.0, 1.570, 0.008), 0.072, 0.086),
        ((0.0, 1.605, 0.005), 0.082, 0.094),
        ((0.0, 1.645, 0.004), 0.086, 0.097),
        ((0.0, 1.685, 0.004), 0.084, 0.095),
        ((0.0, 1.715, 0.004), 0.077, 0.087),
        ((0.0, 1.742, 0.004), 0.054, 0.062),
    ]
    m.loft(head_rings, SKIN, W_HEAD, ex=2.3, segs=20, cap_end=SKIN)

    # ears
    for sx in (-1, 1):
        m.box((sx * 0.0865, 1.625, 0.002), (0.012, 0.038, 0.026), SKIN,
              W_HEAD_RIGID, chamfer=0.004)

    # face decals, yawed to hug the cheek/nose curvature
    for sx in (-1, 1):
        yaw = 0.42 * sx
        nx = math.sin(yaw) * sx
        nz = math.cos(yaw)
        u = (nz * sx, 0.0, -nx * sx)
        v = (0.0, 1.0, 0.0)
        nrm = (nx, 0.0, nz)
        m.plate((sx * 0.0345, 1.640, 0.0932), u, v, 0.034, 0.021, EYE,
                W_HEAD_RIGID, nrm)
        m.plate((sx * 0.0352, 1.656, 0.0925), u, v, 0.040, 0.008, HAIR,
                W_HEAD_RIGID, nrm)
    m.box((0.0, 1.632, 0.0925), (0.014, 0.035, 0.016), SKIN, W_HEAD_RIGID, chamfer=0.004)
    m.box((0.0, 1.613, 0.096), (0.026, 0.018, 0.028), SKIN, W_HEAD_RIGID, chamfer=0.006)
    m.plate((0.0, 1.576, 0.0895), (1.0, 0.0, 0.0), (0.0, 1.0, 0.0),
            0.046, 0.011, HAIR, W_HEAD_RIGID)

    # --- hair (back/sides, under the cap) -----------------------------------
    hair_rings = [
        ((0.0, 1.590, 0.004), 0.083, 0.096),
        ((0.0, 1.635, 0.004), 0.088, 0.100),
        ((0.0, 1.680, 0.004), 0.090, 0.101),
        ((0.0, 1.715, 0.004), 0.087, 0.098),
        ((0.0, 1.745, 0.004), 0.072, 0.082),
    ]
    m.loft(hair_rings, HAIR, W_HEAD_RIGID, ex=2.3, segs=20,
           cap_end=HAIR, filt=lambda p, i, k: (p[0][2] + p[1][2] + p[2][2] + p[3][2]) * 0.25 < 0.030)

    # --- arms --------------------------------------------------------------
    for sign, wfn, patch_bone in ((1, W_ARM_L, W_PATCH_L), (-1, W_ARM_R, W_PATCH_R)):
        pts = [(sign * 0.198, 1.442, -0.010),
               (sign * 0.212, 1.415, -0.010),
               (sign * 0.235, 1.365, -0.010),
               (sign * 0.258, 1.280, -0.010),
               (sign * 0.275, 1.235, -0.010),
               (sign * 0.288, 1.190, -0.010),
               (sign * 0.305, 1.120, -0.010),
               (sign * 0.345, 0.985, 0.000),
               (sign * 0.385, 0.860, 0.010)]
        radii = [(0.026, 0.026), (0.052, 0.052), (0.062, 0.062), (0.060, 0.060),
                 (0.058, 0.058), (0.049, 0.049), (0.048, 0.048), (0.044, 0.044),
                 (0.032, 0.032)]
        rings = [(pts[i], radii[i][0], radii[i][1]) for i in range(len(pts))]
        m.loft(rings, [NAVY_SHIRT] * 4 + [SKIN] * 4, wfn, ex=2.0, segs=14,
               frames=path_frames(pts), cap_start=NAVY_SHIRT, cap_end=SKIN)

        hand_w = W_HAND_L if sign > 0 else W_HAND_R
        hand_rings = [
            ((sign * 0.396, 0.858, 0.014), 0.028, 0.038),
            ((sign * 0.396, 0.815, 0.018), 0.034, 0.052),
            ((sign * 0.395, 0.765, 0.020), 0.033, 0.050),
            ((sign * 0.394, 0.716, 0.018), 0.026, 0.038),
        ]
        m.loft(hand_rings, SKIN, hand_w, ex=2.6, segs=12,
               cap_start=SKIN, cap_end=SKIN)
        m.box((sign * 0.373, 0.792, 0.046), (0.022, 0.050, 0.030), SKIN,
              hand_w, chamfer=0.008)

        m.plate((sign * 0.308, 1.322, -0.012), (0.0, 0.0, -sign), (0.0, 1.0, 0.0),
                0.060, 0.078, PATCH, patch_bone)

    # --- legs & boots ------------------------------------------------------
    for sign, wleg, wfoot in ((1, W_LEG_L, W_FOOT_L), (-1, W_LEG_R, W_FOOT_R)):
        leg_rings = [
            ((sign * 0.110, 0.895, 0.000), 0.105, 0.105),
            ((sign * 0.113, 0.760, 0.004), 0.100, 0.100),
            ((sign * 0.112, 0.620, 0.004), 0.092, 0.092),
            ((sign * 0.110, 0.500, 0.004), 0.080, 0.080),
            ((sign * 0.110, 0.400, 0.000), 0.078, 0.078),
            ((sign * 0.110, 0.285, -0.002), 0.080, 0.080),
            ((sign * 0.110, 0.205, -0.004), 0.078, 0.078),
        ]
        m.loft(leg_rings, NAVY_TROUSER, wleg, ex=2.0, segs=14,
               cap_start=NAVY_TROUSER, cap_end=None)

        boot_rings = [
            ((sign * 0.110, 0.212, -0.004), 0.074, 0.074),
            ((sign * 0.110, 0.130, 0.000), 0.070, 0.070),
            ((sign * 0.110, 0.085, 0.008), 0.064, 0.064),
        ]
        m.loft(boot_rings, BOOT, wfoot, ex=2.0, segs=14, cap_end=BOOT)

        foot_rings = [
            ((sign * 0.110, 0.047, -0.075), 0.050, 0.046),
            ((sign * 0.110, 0.050, -0.020), 0.058, 0.050),
            ((sign * 0.110, 0.049, 0.060), 0.060, 0.049),
            ((sign * 0.110, 0.044, 0.130), 0.056, 0.043),
            ((sign * 0.110, 0.036, 0.190), 0.044, 0.031),
        ]
        foot_frames = [((1.0, 0.0, 0.0), (0.0, 1.0, 0.0))] * len(foot_rings)
        m.loft(foot_rings, BOOT, wfoot, ex=2.8, segs=12, frames=foot_frames,
               cap_start=BOOT, cap_end=BOOT)
        m.box((sign * 0.110, 0.016, 0.055), (0.128, 0.032, 0.285), RUBBER,
              wfoot, chamfer=0.008)
        m.box((sign * 0.110, 0.048, 0.155), (0.105, 0.058, 0.095), BOOT,
              wfoot, chamfer=0.016)
        m.plate((sign * 0.110, 0.145, 0.070), (1.0, 0.0, 0.0), (0.0, 1.0, 0.0),
                0.040, 0.080, LEATHER, wfoot)

    # --- duty belt & gear --------------------------------------------------
    m.loft([((0.0, 0.952, 0.0), 0.169, 0.113),
            ((0.0, 1.012, 0.0), 0.165, 0.110)],
           LEATHER, W_HIPS_RIGID, ex=2.35, segs=24, cap_start=LEATHER)
    m.box((0.0, 0.984, 0.114), (0.070, 0.050, 0.018), GOLD, W_HIPS_RIGID, chamfer=0.005)
    m.box((0.0, 0.984, 0.121), (0.036, 0.026, 0.006), SILVER, W_HIPS_RIGID)

    m.box((0.100, 0.962, 0.088), (0.075, 0.085, 0.060), LEATHER, W_HIPS_RIGID, chamfer=0.010)
    m.box((-0.100, 0.962, 0.088), (0.075, 0.085, 0.060), LEATHER, W_HIPS_RIGID, chamfer=0.010)
    m.box((0.090, 0.962, -0.100), (0.080, 0.075, 0.050), LEATHER, W_HIPS_RIGID, chamfer=0.010)
    m.box((-0.090, 0.962, -0.100), (0.065, 0.060, 0.050), LEATHER, W_HIPS_RIGID, chamfer=0.010)
    for sx in (-1, 1):
        m.box((sx * 0.100, 0.998, 0.118), (0.020, 0.014, 0.006), SILVER, W_HIPS_RIGID)

    # radio on the left hip + shoulder mic
    m.box((0.152, 0.985, 0.010), (0.055, 0.100, 0.075), RUBBER, W_HIPS_RIGID, chamfer=0.008)
    m.box((0.156, 1.060, 0.000), (0.012, 0.065, 0.012), RUBBER, W_HIPS_RIGID)
    m.plate((0.152, 0.995, 0.049), (1.0, 0.0, 0.0), (0.0, 1.0, 0.0),
            0.030, 0.030, SILVER, W_HIPS_RIGID)

    # holstered sidearm on the right hip (grip-up, hands stay free)
    m.box((-0.168, 0.905, 0.035), (0.055, 0.145, 0.085), LEATHER, W_HIPS_RIGID, chamfer=0.012)
    m.box((-0.168, 0.985, 0.052), (0.032, 0.055, 0.050), RUBBER, W_HIPS_RIGID, chamfer=0.006)
    m.box((-0.168, 0.962, 0.056), (0.014, 0.028, 0.055), LEATHER, W_HIPS_RIGID)

    # --- shirt details -----------------------------------------------------
    for sx in (-1, 1):
        m.box((sx * 0.085, 1.245, 0.108), (0.075, 0.085, 0.024), NAVY_SHIRT,
              W_CHEST_RIGID, chamfer=0.006)
        m.box((sx * 0.085, 1.283, 0.112), (0.080, 0.024, 0.022), NAVY_SHIRT,
              W_CHEST_RIGID, chamfer=0.005)
        m.box((sx * 0.085, 1.300, 0.126), (0.016, 0.016, 0.012), GOLD, W_CHEST_RIGID)

        m.box((sx * 0.132, 1.432, 0.0), (0.115, 0.014, 0.052), NAVY_SHIRT,
              W_CHEST_RIGID, chamfer=0.004)
        m.box((sx * 0.082, 1.438, 0.0), (0.016, 0.012, 0.016), GOLD, W_CHEST_RIGID)

        m.box((sx * 0.052, 1.468, 0.060), (0.085, 0.028, 0.036), NAVY_SHIRT,
              W_CHEST_RIGID, chamfer=0.006)

    # chest badge (character's left) + nameplate (right)
    m.box((0.080, 1.330, 0.114), (0.050, 0.064, 0.010), GOLD, W_CHEST_RIGID, chamfer=0.004)
    m.box((0.080, 1.334, 0.119), (0.030, 0.040, 0.004), SILVER, W_CHEST_RIGID)
    m.plate((-0.080, 1.330, 0.113), (1.0, 0.0, 0.0), (0.0, 1.0, 0.0),
            0.060, 0.020, NAMEPLATE, W_CHEST_RIGID)

    # shoulder mic + black V undershirt
    m.box((0.052, 1.360, 0.112), (0.022, 0.038, 0.014), RUBBER, W_CHEST_RIGID)
    m.tri_plate(((-0.032, 1.462, 0.096), (0.032, 1.462, 0.096), (0.0, 1.418, 0.104)),
                SHIRT_BLACK, W_CHEST_RIGID, (0.0, 0.0, 1.0))
    m.plate((0.0, 1.315, -0.118), (-1.0, 0.0, 0.0), (0.0, 1.0, 0.0),
            0.150, 0.050, POLICE_TEXT, W_CHEST_RIGID)

    # --- headgear ----------------------------------------------------------
    if tactical:
        # ballistic helmet
        helmet_rings = [
            ((0.0, 1.680, 0.002), 0.103, 0.109),
            ((0.0, 1.704, 0.002), 0.110, 0.116),
            ((0.0, 1.740, 0.002), 0.108, 0.114),
            ((0.0, 1.772, 0.002), 0.094, 0.100),
            ((0.0, 1.800, 0.002), 0.062, 0.068),
        ]
        m.loft(helmet_rings, CAP_NAVY, W_HEAD_RIGID, ex=2.2, segs=20,
               cap_start=CAP_NAVY, cap_end=CAP_NAVY)
        m.box((0.0, 1.690, 0.112), (0.170, 0.016, 0.045), LEATHER, W_HEAD_RIGID, chamfer=0.004)
        for sx in (-1, 1):
            m.box((sx * 0.107, 1.712, 0.005), (0.014, 0.030, 0.100), LEATHER,
                  W_HEAD_RIGID, chamfer=0.004)
        m.box((0.0, 1.762, 0.088), (0.050, 0.032, 0.030), LEATHER, W_HEAD_RIGID, chamfer=0.004)
        for sx in (-1, 1):
            m.box((sx * 0.098, 1.664, 0.002), (0.030, 0.060, 0.070), CAP_NAVY,
                  W_HEAD_RIGID, chamfer=0.010)
        m.box((0.0, 1.668, -0.078), (0.150, 0.060, 0.032), CAP_NAVY,
              W_HEAD_RIGID, chamfer=0.010)
    else:
        # peaked cap: black band, navy crown, gold badge, black visor
        m.loft([((0.0, 1.688, 0.002), 0.095, 0.102),
                ((0.0, 1.722, 0.002), 0.096, 0.103)],
               LEATHER, W_HEAD_RIGID, ex=2.2, segs=24, cap_start=LEATHER)
        m.loft([((0.0, 1.722, 0.002), 0.098, 0.105),
                ((0.0, 1.744, 0.000), 0.107, 0.115),
                ((0.0, 1.765, 0.000), 0.114, 0.122),
                ((0.0, 1.784, 0.000), 0.113, 0.121),
                ((0.0, 1.800, 0.000), 0.096, 0.103)],
               CAP_NAVY, W_HEAD_RIGID, ex=2.2, segs=24, cap_end=CAP_NAVY)

        # visor: elliptical arc, tilted down
        segs = 14
        inner = (0.080, 0.090)
        outer = (0.112, 0.192)
        y_in, y_out, thick = 1.702, 1.688, 0.014
        for k in range(segs):
            a0 = math.radians(-78.0 + 156.0 * k / segs)
            a1 = math.radians(-78.0 + 156.0 * (k + 1) / segs)
            i0 = (inner[0] * math.sin(a0), y_in + thick * 0.5, 0.002 + inner[1] * math.cos(a0))
            i1 = (inner[0] * math.sin(a1), y_in + thick * 0.5, 0.002 + inner[1] * math.cos(a1))
            o0 = (outer[0] * math.sin(a0), y_out + thick * 0.5, 0.002 + outer[1] * math.cos(a0))
            o1 = (outer[0] * math.sin(a1), y_out + thick * 0.5, 0.002 + outer[1] * math.cos(a1))
            b0 = (i0[0], i0[1] - thick, i0[2])
            b1 = (i1[0], i1[1] - thick, i1[2])
            bo0 = (o0[0], o0[1] - thick, o0[2])
            bo1 = (o1[0], o1[1] - thick, o1[2])
            m.quad([i0, i1, o1, o0], [(0.0, 1.0, 0.0)] * 4, LEATHER, W_HEAD_RIGID, (0.0, 1.0, 0.0))
            m.quad([bo0, bo1, b1, b0], [(0.0, -1.0, 0.0)] * 4, LEATHER, W_HEAD_RIGID, (0.0, -1.0, 0.0))
            rim = (o0[0] - inner[0] * math.sin(a0), 0.0, o0[2] - 0.002 - inner[1] * math.cos(a0))
            m.quad([o0, o1, bo1, bo0], [vnorm(rim)] * 4, LEATHER, W_HEAD_RIGID, vnorm(rim))
        for a, flip in ((-78.0, 1), (78.0, -1)):
            ar = math.radians(a)
            i = (inner[0] * math.sin(ar), y_in, 0.002 + inner[1] * math.cos(ar))
            o = (outer[0] * math.sin(ar), y_out, 0.002 + outer[1] * math.cos(ar))
            p = [i, o, (o[0], o[1] - thick, o[2]), (i[0], i[1] - thick, i[2])]
            nrm = (flip * math.cos(ar), 0.0, -flip * math.sin(ar))
            m.quad(p, [nrm] * 4, LEATHER, W_HEAD_RIGID, nrm)

        m.box((0.0, 1.708, 0.106), (0.044, 0.052, 0.012), GOLD, W_HEAD_RIGID, chamfer=0.004)
        m.box((0.0, 1.710, 0.113), (0.026, 0.034, 0.004), SILVER, W_HEAD_RIGID)
        m.box((0.0, 1.695, 0.104), (0.132, 0.007, 0.006), LEATHER, W_HEAD_RIGID)
        for sx in (-1, 1):
            m.box((sx * 0.068, 1.694, 0.102), (0.012, 0.012, 0.010), GOLD, W_HEAD_RIGID)

    # --- tactical plate carrier -------------------------------------------
    if tactical:
        m.box((0.0, 1.270, 0.075), (0.330, 0.330, 0.130), VEST, W_TORSO, chamfer=0.035)
        m.box((0.0, 1.270, -0.075), (0.330, 0.330, 0.130), VEST, W_TORSO, chamfer=0.035)
        for sx in (-1, 1):
            m.box((sx * 0.155, 1.270, 0.0), (0.050, 0.120, 0.160), VEST, W_TORSO, chamfer=0.015)
            m.box((sx * 0.100, 1.435, 0.0), (0.075, 0.030, 0.200), VEST, W_TORSO, chamfer=0.008)
        for i, sx in enumerate((-0.080, 0.0, 0.080)):
            m.box((sx, 1.180, 0.135), (0.070, 0.100, 0.040), VEST, W_CHEST_RIGID, chamfer=0.010)
            m.box((sx, 1.222, 0.140), (0.072, 0.022, 0.044), LEATHER, W_CHEST_RIGID, chamfer=0.005)
        m.plate((0.090, 1.330, 0.141), (1.0, 0.0, 0.0), (0.0, 1.0, 0.0),
                0.070, 0.032, NAMEPLATE, W_CHEST_RIGID)
        m.plate((0.0, 1.320, -0.141), (-1.0, 0.0, 0.0), (0.0, 1.0, 0.0),
                0.130, 0.042, POLICE_TEXT, W_CHEST_RIGID)
        m.box((0.0, 1.290, 0.142), (0.040, 0.050, 0.012), RUBBER, W_CHEST_RIGID, chamfer=0.004)

    return m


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


def write_glb(path, mesh, name, albedo_png, orm_png, description):
    # Enforce the CS3 character contract before anything is written.
    for p, n, uv, joints, weights in zip(mesh.pos, mesh.nrm, mesh.uv, mesh.jnt, mesh.wgt):
        assert abs(sum(weights) - 1.0) < 1e-4, f"{name}: weights must sum to 1"
        assert all(0 <= b < len(BONE_NAMES) for b in joints), f"{name}: joint index out of range"
        assert abs(vlen(n) - 1.0) < 1e-3, f"{name}: non-unit normal"
        assert 0.0 <= uv[0] <= 1.0 and 0.0 <= uv[1] <= 1.0, f"{name}: UV outside the atlas"

    # Ground the feet exactly on y=0 without touching the skeleton.
    min_y = min(p[1] for p in mesh.pos)
    if abs(min_y) > 1e-6:
        mesh.pos = [(p[0], p[1] - min_y, p[2]) for p in mesh.pos]

    xs = [p[0] for p in mesh.pos]
    ys = [p[1] for p in mesh.pos]
    zs = [p[2] for p in mesh.pos]
    bmin = [min(xs), min(ys), min(zs)]
    bmax = [max(xs), max(ys), max(zs)]
    assert abs(bmin[1]) < 1e-6, f"{name}: feet must sit on y=0, got {bmin[1]}"
    assert abs((bmax[1] - bmin[1]) - 1.80) < 0.005, f"{name}: height must be 1.80 m"

    binary = bytearray()
    pos_off, pos_len = append_bytes(binary, b"".join(struct.pack("<3f", *p) for p in mesh.pos))
    nrm_off, nrm_len = append_bytes(binary, b"".join(struct.pack("<3f", *n) for n in mesh.nrm))
    uv_off, uv_len = append_bytes(binary, b"".join(struct.pack("<2f", *uv) for uv in mesh.uv))
    jnt_off, jnt_len = append_bytes(binary, b"".join(struct.pack("<4B", *j) for j in mesh.jnt))
    wgt_off, wgt_len = append_bytes(binary, b"".join(struct.pack("<4f", *w) for w in mesh.wgt))
    idx_off, idx_len = append_bytes(binary, b"".join(struct.pack("<I", i) for i in mesh.idx))
    ibm = b"".join(struct.pack("<16f", 1.0, 0.0, 0.0, 0.0,
                               0.0, 1.0, 0.0, 0.0,
                               0.0, 0.0, 1.0, 0.0,
                               -BONE_POS[i][0], -BONE_POS[i][1], -BONE_POS[i][2], 1.0)
                   for i in range(len(BONE_NAMES)))
    ibm_off, ibm_len = append_bytes(binary, ibm)
    alb_off, alb_len = append_bytes(binary, albedo_png)
    orm_off, orm_len = append_bytes(binary, orm_png)
    align4(binary)

    children = [[] for _ in BONE_NAMES]
    for bone, parent in enumerate(BONE_PARENT):
        if parent is not None:
            children[parent].append(bone + 1)

    nodes = [{"name": f"{name}_rigged", "mesh": 0, "skin": 0}]
    for bone, bone_name in enumerate(BONE_NAMES):
        parent = BONE_PARENT[bone]
        if parent is None:
            rel = BONE_POS[bone]
        else:
            rel = tuple(BONE_POS[bone][i] - BONE_POS[parent][i] for i in range(3))
        node = {"name": bone_name,
                "translation": [round(v, 6) for v in rel]}
        if children[bone]:
            node["children"] = children[bone]
        nodes.append(node)

    vcount = len(mesh.pos)
    accessors = [
        {"bufferView": 0, "componentType": 5126, "count": vcount, "type": "VEC3",
         "min": [round(v, 6) for v in bmin], "max": [round(v, 6) for v in bmax]},
        {"bufferView": 1, "componentType": 5126, "count": vcount, "type": "VEC3"},
        {"bufferView": 2, "componentType": 5126, "count": vcount, "type": "VEC2"},
        {"bufferView": 3, "componentType": 5121, "count": vcount, "type": "VEC4"},
        {"bufferView": 4, "componentType": 5126, "count": vcount, "type": "VEC4"},
        {"bufferView": 5, "componentType": 5125, "count": len(mesh.idx), "type": "SCALAR"},
        {"bufferView": 6, "componentType": 5126, "count": len(BONE_NAMES), "type": "MAT4"},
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
            "generator": "GTCSA character generator (tools/gen_police_character.py)",
            "copyright": "(CC0-1.0) GTCSA team",
        },
        "scene": 0,
        "scenes": [{"name": name, "nodes": [0, 1]}],
        "nodes": nodes,
        "skins": [{
            "name": f"{name}_skeleton",
            "inverseBindMatrices": 6,
            "skeleton": 1,
            "joints": list(range(1, len(BONE_NAMES) + 1)),
        }],
        "meshes": [{
            "name": f"{name}_rigged_mesh",
            "primitives": [{
                "attributes": {"POSITION": 0, "NORMAL": 1, "TEXCOORD_0": 2,
                               "JOINTS_0": 3, "WEIGHTS_0": 4},
                "indices": 5,
                "material": 0,
                "mode": 4,
            }],
        }],
        "materials": [{
            "name": f"{name}_palette_pbr",
            "pbrMetallicRoughness": {
                "baseColorTexture": {"index": 0},
                "metallicRoughnessTexture": {"index": 1},
                "metallicFactor": 1.0,
                "roughnessFactor": 1.0,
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
            "description": description,
            "skeleton": "CS3 17-bone AnimGraph rig",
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

    return {
        "bytes": len(out),
        "vertices": vcount,
        "triangles": len(mesh.idx) // 3,
        "bbox": [round(bmax[i] - bmin[i], 4) for i in range(3)],
        "height": round(bmax[1] - bmin[1], 4),
        "min_y": round(bmin[1], 5),
        "max_y": round(bmax[1], 5),
    }


# ---------------------------------------------------------------------------
# CPU preview (no GPU in this sandbox): orthographic front / 3-4 / back views
# ---------------------------------------------------------------------------
def render_view(mesh, albedo, width, height, azimuth_deg, elevation_deg):
    az = math.radians(azimuth_deg)
    el = math.radians(elevation_deg)
    eye = (math.cos(el) * math.sin(az), math.sin(el), math.cos(el) * math.cos(az))
    view = vnorm(vneg(eye))
    right = vnorm(vcross(view, (0.0, 1.0, 0.0)))
    up = vnorm(vcross(right, view))

    target = (0.0, 0.95, 0.0)
    span = 1.98
    scale = height * 0.94 / span
    cx = width * 0.5
    cy = height * 0.5

    zbuf = [-1e9] * (width * height)
    color = bytearray(width * height * 3)
    for y in range(height):
        t = y / (height - 1)
        bg = (20 + int(16 * t), 22 + int(18 * t), 28 + int(22 * t))
        for x in range(width):
            i = (y * width + x) * 3
            color[i], color[i + 1], color[i + 2] = bg

    proj = []
    for p in mesh.pos:
        d = vsub(p, target)
        proj.append((vdot(d, right) * scale + cx,
                     cy - vdot(d, up) * scale,
                     vdot(d, eye)))

    key = vnorm((0.42, 0.78, 0.46))
    fill = vnorm((-0.55, 0.15, -0.30))
    view_dir = view

    for t in range(0, len(mesh.idx), 3):
        i0, i1, i2 = mesh.idx[t], mesh.idx[t + 1], mesh.idx[t + 2]
        p0, p1, p2 = proj[i0], proj[i1], proj[i2]
        area = (p1[0] - p0[0]) * (p2[1] - p0[1]) - (p2[0] - p0[0]) * (p1[1] - p0[1])
        if area >= 0.0:
            continue
        minx = max(0, int(min(p0[0], p1[0], p2[0])))
        maxx = min(width - 1, int(max(p0[0], p1[0], p2[0])) + 1)
        miny = max(0, int(min(p0[1], p1[1], p2[1])))
        maxy = min(height - 1, int(max(p0[1], p1[1], p2[1])) + 1)
        if minx > maxx or miny > maxy:
            continue
        inv = 1.0 / area
        for py in range(miny, maxy + 1):
            yy = py + 0.5
            for px in range(minx, maxx + 1):
                xx = px + 0.5
                w0 = ((p1[0] - xx) * (p2[1] - yy) - (p2[0] - xx) * (p1[1] - yy)) * inv
                w1 = ((p2[0] - xx) * (p0[1] - yy) - (p0[0] - xx) * (p2[1] - yy)) * inv
                w2 = 1.0 - w0 - w1
                if w0 < 0.0 or w1 < 0.0 or w2 < 0.0:
                    continue
                z = p0[2] * w0 + p1[2] * w1 + p2[2] * w2
                idx = py * width + px
                if z <= zbuf[idx]:
                    continue
                zbuf[idx] = z
                nx = mesh.nrm[i0][0] * w0 + mesh.nrm[i1][0] * w1 + mesh.nrm[i2][0] * w2
                ny = mesh.nrm[i0][1] * w0 + mesh.nrm[i1][1] * w1 + mesh.nrm[i2][1] * w2
                nz = mesh.nrm[i0][2] * w0 + mesh.nrm[i1][2] * w1 + mesh.nrm[i2][2] * w2
                n = vnorm((nx, ny, nz))
                lam = max(0.0, vdot(n, key))
                fil = max(0.0, vdot(n, fill))
                rim = (1.0 - max(0.0, vdot(n, vneg(view_dir)))) ** 3 * 0.22
                half = vnorm(vadd(key, view))
                spec = max(0.0, vdot(n, half)) ** 22 * 0.30
                light = 0.34 + 0.70 * lam + 0.16 * fil + rim

                u = mesh.uv[i0][0] * w0 + mesh.uv[i1][0] * w1 + mesh.uv[i2][0] * w2
                v = mesh.uv[i0][1] * w0 + mesh.uv[i1][1] * w1 + mesh.uv[i2][1] * w2
                tx = min(TEX - 1, max(0, int(u * TEX)))
                ty = min(TEX - 1, max(0, int(v * TEX)))
                alb = albedo.get(tx, ty)
                i = idx * 3
                color[i] = clamp8(alb[0] * light + spec * 255.0)
                color[i + 1] = clamp8(alb[1] * light + spec * 255.0)
                color[i + 2] = clamp8(alb[2] * light + spec * 255.0)

    out = Canvas(width, height)
    for y in range(height):
        for x in range(width):
            i = (y * width + x) * 3
            out.set(x, y, (color[i], color[i + 1], color[i + 2]))
    return out


def build_sheet(views, cell_w, cell_h, gap=8):
    sheet = Canvas(len(views) * cell_w + (len(views) + 1) * gap, cell_h + gap * 2)
    for i in range(sheet.w * sheet.h):
        sheet.data[i * 4] = 14
        sheet.data[i * 4 + 1] = 15
        sheet.data[i * 4 + 2] = 19
    for i, img in enumerate(views):
        ox = gap + i * (cell_w + gap)
        for y in range(cell_h):
            for x in range(cell_w):
                sheet.set(ox + x, gap + y, img.get(x, y))
    return sheet


# ---------------------------------------------------------------------------
def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--out", default=CHAR_DIR)
    parser.add_argument("--preview", default=None,
                        help="directory for CPU preview PNGs (not a runtime asset)")
    args = parser.parse_args()

    specs = [
        ("police", "Police Patrol Officer", False,
         "GTA/HK patrol officer: navy short-sleeve uniform shirt, dark navy trousers, "
         "peaked cap with gold badge, shoulder patches, duty belt with pouches, radio "
         "and a grip-up holstered sidearm, black boots."),
        ("police_tactical", "Police Tactical Officer", True,
         "Tactical variant of the police rig: black BDU shirt, dark trousers, plate "
         "carrier with mag pouches, ballistic helmet with rails and NVG mount."),
    ]

    manifest = {
        "version": "v0.2.2",
        "generated_by": "tools/gen_police_character.py",
        "license": LICENSE,
        "author": AUTHOR,
        "contract": {
            "skeleton": "CS3 17-bone AnimGraph rig (crates/GTCSA/src/character_rig.rs)",
            "bones": BONE_NAMES,
            "height_m": 1.80,
            "feet_y": 0.0,
            "bind_pose": "identity bone rotations, +Z front, +X is the character's left",
            "mesh": "1 mesh / 1 primitive / 1 material = 1 draw call",
            "attributes": ["POSITION", "NORMAL", "TEXCOORD_0", "JOINTS_0 (u8)", "WEIGHTS_0 (f32)"],
            "palette": {
                "size": [TEX, TEX],
                "tiles": {str(k): v for k, v in TILE_NAMES.items()},
                "albedo": "albedo.png (sRGB)",
                "orm": "rough.png (linear, R=AO G=roughness B=metallic)",
            },
        },
        "pipeline": {
            "geometry": "assets/characters/<id>/<id>.glb",
            "material_dir": "assets/characters/<id>/ (albedo.png + rough.png)",
            "engine_load": "RiggedCharacter::load -> gltf::import (embedded palette textures)",
            "units": "metres, +Y up, front +Z, feet on y=0",
        },
        "items": [],
    }

    previews = []
    if args.preview:
        os.makedirs(args.preview, exist_ok=True)
    for cid, label, tactical, description in specs:
        mesh = build_character(tactical)
        albedo, orm = build_textures(tactical, 7 if tactical else 3)
        albedo_png = albedo.to_png()
        orm_png = orm.to_png()

        outdir = os.path.join(args.out, cid)
        os.makedirs(outdir, exist_ok=True)
        glb_path = os.path.join(outdir, cid + ".glb")
        stats = write_glb(glb_path, mesh, cid, albedo_png, orm_png, description)
        with open(os.path.join(outdir, "albedo.png"), "wb") as handle:
            handle.write(albedo_png)
        with open(os.path.join(outdir, "rough.png"), "wb") as handle:
            handle.write(orm_png)

        entry = {
            "id": cid,
            "label": label,
            "glb": os.path.relpath(glb_path, ROOT).replace(os.sep, "/"),
            "material_dir": os.path.relpath(outdir, ROOT).replace(os.sep, "/"),
            "skeleton": "CS3-17",
            "joints": len(BONE_NAMES),
            "mesh_count": 1,
            "primitive_count": 1,
            "material_count": 1,
            "draw_calls": 1,
            "vertices": stats["vertices"],
            "triangles": stats["triangles"],
            "height_m": stats["height"],
            "feet_y": stats["min_y"],
            "bbox_m": stats["bbox"],
            "glb_bytes": stats["bytes"],
            "albedo_bytes": len(albedo_png),
            "orm_bytes": len(orm_png),
            "texture_size": [TEX, TEX],
            "license": LICENSE,
            "source": "procedural, tools/gen_police_character.py (self-authored)",
            "notes": description,
        }
        manifest["items"].append(entry)
        print(f"[police] {cid:<16} verts={stats['vertices']:<6} tris={stats['triangles']:<6} "
              f"glb={stats['bytes'] / 1024:7.1f}KB tex={(len(albedo_png) + len(orm_png)) / 1024:5.1f}KB "
              f"height={stats['height']:.3f}m feet_y={stats['min_y']:.4f}")

        if args.preview:
            views = [render_view(mesh, albedo, 360, 620, az, 6.0)
                     for az in (0.0, 32.0, 180.0)]
            for tag, img in zip(("front", "three_quarter", "back"), views):
                with open(os.path.join(args.preview, f"{cid}_{tag}.png"), "wb") as handle:
                    handle.write(img.to_png())
            previews.append((cid, views))

    # v0.2.3: the police-only `character_manifest.json` was merged into
    # `characters_manifest.json`; upsert these items and keep every other section.
    manifest_path = os.path.join(args.out, "characters_manifest.json")
    if os.path.isfile(manifest_path):
        with open(manifest_path, encoding="utf-8") as handle:
            existing = json.load(handle)
        fresh_ids = {item["id"] for item in manifest["items"]}
        kept = [item for item in existing.get("items", []) if item["id"] not in fresh_ids]
        existing["items"] = kept + manifest["items"]
        manifest = existing
    with open(manifest_path, "w", encoding="utf-8") as handle:
        json.dump(manifest, handle, indent=2)
        handle.write("\n")
    total = sum(i["glb_bytes"] + i["albedo_bytes"] + i["orm_bytes"] for i in manifest["items"])
    print(f"[police] {len(manifest['items'])} characters, total {total / 1024:.1f}KB, "
          f"manifest={os.path.relpath(manifest_path, ROOT)}")

    if args.preview and previews:
        os.makedirs(args.preview, exist_ok=True)
        for cid, views in previews:
            sheet = build_sheet(views, 360, 620)
            path = os.path.join(args.preview, f"{cid}_sheet.png")
            with open(path, "wb") as handle:
                handle.write(sheet.to_png())
            print(f"[police] preview -> {path}")


if __name__ == "__main__":
    main()
