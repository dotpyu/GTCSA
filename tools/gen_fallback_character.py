#!/usr/bin/env python3
"""Generate the v0.2.4 workstream-A3 fallback player mannequin.

A missing / unreadable player rig must never leave an invisible player. This
tool bakes a deliberately plain articulated mannequin into the same CS3
character contract the real rigs use (`crates/GTCSA/src/character_rig.rs`,
`crates/GTCSA/src/bin/rig_character.rs`):

  assets/characters/fallback/fallback_player.glb   one mesh / one primitive /
                                                   one material -> one draw call
  assets/characters/fallback/albedo.png            sRGB atlas (256x256, 2x2)
  assets/characters/fallback/rough.png             ORM (R=AO G=rough B=metal)

Contract enforced here and asserted before anything is written:
  * exactly 17 joints in canonical order (Hips .. FootR),
  * identity rest rotations (translation-only nodes), inverse bind = -joint,
  * JOINTS_0 (u8) + WEIGHTS_0 (f32, <=4 influences, normalised),
  * 1.80 m tall, soles on y = 0, +Z front, +X character-left, pivot bottom-centre,
  * POSITION/NORMAL/TEXCOORD_0 min/max and unit normals that pass
    `python3 tools/validate_glb.py assets/characters/fallback`.

The silhouette is a neutral articulated dummy (grey body, darker joints, dark
chest plate and visor band for orientation) so a screenshot immediately reads
"fallback", not "final character". No third-party art, no randomness: two runs
produce byte-identical output.

Usage:
  python3 tools/gen_fallback_character.py
  python3 tools/gen_fallback_character.py --out /tmp/fallback-preview
"""

from __future__ import annotations

import argparse
import hashlib
import json
import math
import os
import struct
import zlib

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
OUT_DIR = os.path.join(ROOT, "assets", "characters", "fallback")
GLB_NAME = "fallback_player"

LICENSE = "CC0-1.0"
AUTHOR = "GTCSA team (procedural)"
TAU = math.pi * 2.0

# ---------------------------------------------------------------------------
# CS3 canonical skeleton (mirrors character_rig.rs BONE_* / rig_character.rs)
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
# 256x256 / 2x2 atlas: neutral mannequin surfaces only
# ---------------------------------------------------------------------------
TEX = 256
TILE = 128
COLS = TEX // TILE
PAD = 2.0

(BODY, JOINT, PLATE, VISOR) = range(4)

TILE_NAMES = {
    BODY: "mannequin_body",
    JOINT: "mannequin_joint",
    PLATE: "chest_plate",
    VISOR: "visor_glass",
}

# (sRGB albedo, roughness, metallic)
PALETTE = {
    BODY: ((198, 194, 186), 0.62, 0.00),
    JOINT: ((104, 106, 112), 0.42, 0.18),
    PLATE: ((56, 58, 66), 0.34, 0.12),
    VISOR: ((30, 32, 38), 0.12, 0.65),
}


def clamp8(v):
    return 0 if v < 0 else (255 if v > 255 else int(v))


def f32(v):
    """Round-trip a Python float through f32 (what the GLB actually stores)."""
    return struct.unpack("<f", struct.pack("<f", v))[0]


class Canvas:
    def __init__(self, width, height):
        self.w = width
        self.h = height
        self.data = bytearray(width * height * 4)
        for i in range(width * height):
            self.data[i * 4 + 3] = 255

    def rect(self, x0, y0, x1, y1, color):
        for y in range(int(y0), int(y1) + 1):
            for x in range(int(x0), int(x1) + 1):
                if 0 <= x < self.w and 0 <= y < self.h:
                    i = (y * self.w + x) * 4
                    self.data[i] = clamp8(color[0])
                    self.data[i + 1] = clamp8(color[1])
                    self.data[i + 2] = clamp8(color[2])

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


def tile_origin(tile):
    return (tile % COLS) * TILE, (tile // COLS) * TILE


def tile_rect(tile):
    """UV bounds of one atlas tile, inset by PAD texels on every side."""
    ox, oy = tile_origin(tile)
    return ((ox + PAD) / TEX, (oy + PAD) / TEX,
            (ox + TILE - PAD) / TEX, (oy + TILE - PAD) / TEX)


def build_textures():
    albedo = Canvas(TEX, TEX)
    orm = Canvas(TEX, TEX)
    for tile in range(COLS * COLS):
        color, rough, metal = PALETTE.get(tile, ((128, 128, 128), 0.7, 0.0))
        ox, oy = tile_origin(tile)
        albedo.rect(ox, oy, ox + TILE - 1, oy + TILE - 1, color)
        # R = AO, G = roughness, B = metallic (linear data, see ASSETS_LICENSES)
        orm.rect(ox, oy, ox + TILE - 1, oy + TILE - 1,
                 (255, round(rough * 255.0), round(metal * 255.0)))
    return albedo.to_png(), orm.to_png()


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
    """Inverse-distance weights against the candidate bone segments."""
    def fn(p):
        scored = []
        for b in candidates:
            d = dist_to_segment(p, BONE_POS[b], BONE_END[b])
            scored.append((1.0 / ((d * d + 0.0008) ** 2), b))
        scored.sort(reverse=True)
        scored = scored[:4]
        total = sum(w for w, _ in scored) or 1.0
        joints = [b for _, b in scored] + [0] * (4 - len(scored))
        weights = [w / total for w, _ in scored] + [0.0] * (4 - len(scored))
        # exactly-normalised first influence so the f32 pair sums to 1.0
        weights[0] = 1.0 - sum(weights[1:])
        return joints, weights
    return fn


W_TORSO = weight_candidates([0, 1, 2, 3])
W_NECK = weight_candidates([2, 3, 4])
W_HEAD = weight_candidates([3, 4])
W_ARM_L = weight_candidates([2, 5, 6, 7])
W_ARM_R = weight_candidates([2, 8, 9, 10])
W_HAND_L = weight_candidates([6, 7])
W_HAND_R = weight_candidates([9, 10])
W_LEG_L = weight_candidates([0, 11, 12, 15])
W_LEG_R = weight_candidates([0, 13, 14, 16])
W_FOOT_L = rigid(15)
W_FOOT_R = rigid(16)
W_CHEST = rigid(2)
W_HEAD_RIGID = rigid(4)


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
        uvs = ((u0, v0), (u1, v0), (u0, v1))
        base = len(self.pos)
        for k in range(3):
            self._vert(p[k], nn[k], uvs[k], wfn)
        self.idx.extend((base, base + 1, base + 2))

    def quad(self, p, nn, tile, wfn, outward):
        fn = vcross(vsub(p[1], p[0]), vsub(p[2], p[0]))
        if vdot(fn, outward) < 0.0:
            p = [p[0], p[3], p[2], p[1]]
            nn = [nn[0], nn[3], nn[2], nn[1]]
        u0, v0, u1, v1 = tile_rect(tile)
        uvs = ((u0, v0), (u1, v0), (u1, v1), (u0, v1))
        base = len(self.pos)
        for k in range(4):
            self._vert(p[k], nn[k], uvs[k], wfn)
        self.idx.extend((base, base + 1, base + 2, base, base + 2, base + 3))

    def lathe(self, spine, tile, wfn, segs=16, cap_start=False, cap_end=False):
        """Sweep an elliptical ring along ``spine`` = [(center, rx, rz), ...]."""
        n = len(spine)
        frames = []
        for i in range(n):
            if i == 0:
                d = vsub(spine[1][0], spine[0][0])
            elif i == n - 1:
                d = vsub(spine[-1][0], spine[-2][0])
            else:
                d = vsub(spine[i + 1][0], spine[i - 1][0])
            d = vnorm(d)
            u = vcross((0.0, 0.0, 1.0), d)
            if vlen(u) < 1e-4:
                u = vcross((0.0, 1.0, 0.0), d)
            u = vnorm(u)
            v = vnorm(vcross(d, u))
            frames.append((d, u, v))

        grid = []
        for i, (c, rx, rz) in enumerate(spine):
            _, u, v = frames[i]
            row = []
            for k in range(segs):
                a = TAU * k / segs
                row.append(vadd(c, vadd(vmul(u, math.cos(a) * rx),
                                        vmul(v, math.sin(a) * rz))))
            grid.append(row)

        normals = []
        for i in range(n):
            dn = max(i - 1, 0)
            up = min(i + 1, n - 1)
            row = []
            for k in range(segs):
                du = vsub(grid[i][(k + 1) % segs], grid[i][(k - 1) % segs])
                dv = vsub(grid[up][k], grid[dn][k])
                nn = vnorm(vcross(dv, du))
                if vdot(nn, vsub(grid[i][k], spine[i][0])) < 0.0:
                    nn = vneg(nn)
                row.append(nn)
            normals.append(row)

        for i in range(n - 1):
            for k in range(segs):
                k2 = (k + 1) % segs
                p = [grid[i][k], grid[i][k2], grid[i + 1][k2], grid[i + 1][k]]
                nn = [normals[i][k], normals[i][k2], normals[i + 1][k2], normals[i + 1][k]]
                outward = vadd(vadd(nn[0], nn[1]), vadd(nn[2], nn[3]))
                self.quad(p, nn, tile, wfn, outward)

        if cap_start:
            axis = vnorm(vsub(spine[1][0], spine[0][0]))
            out = vneg(axis)
            for k in range(segs):
                self.tri([spine[0][0], grid[0][(k + 1) % segs], grid[0][k]],
                         [out, out, out], tile, wfn, out)
        if cap_end:
            axis = vnorm(vsub(spine[-1][0], spine[-2][0]))
            for k in range(segs):
                self.tri([spine[-1][0], grid[-1][k], grid[-1][(k + 1) % segs]],
                         [axis, axis, axis], tile, wfn, axis)

    def box(self, center, size, tile, wfn):
        half = (size[0] * 0.5, size[1] * 0.5, size[2] * 0.5)
        for axis in range(3):
            for sign in (-1, 1):
                other = [i for i in range(3) if i != axis]
                pts = []
                for sa, sb in ((-1, -1), (1, -1), (1, 1), (-1, 1)):
                    p = [0.0, 0.0, 0.0]
                    p[axis] = sign * half[axis]
                    p[other[0]] = sa * half[other[0]]
                    p[other[1]] = sb * half[other[1]]
                    pts.append((center[0] + p[0], center[1] + p[1], center[2] + p[2]))
                outward = [0.0, 0.0, 0.0]
                outward[axis] = float(sign)
                outward = (outward[0], outward[1], outward[2])
                self.quad(pts, [outward] * 4, tile, wfn, outward)


# ---------------------------------------------------------------------------
# Mannequin silhouette
# ---------------------------------------------------------------------------
def build_mannequin():
    mesh = Mesh()

    # Torso: pelvis -> waist -> chest -> shoulder taper, one smooth loft.
    torso = [
        ((0.0, 0.855, 0.0), 0.130, 0.082),
        ((0.0, 0.905, 0.0), 0.152, 0.096),
        ((0.0, 0.995, 0.0), 0.140, 0.090),
        ((0.0, 1.090, 0.0), 0.132, 0.086),
        ((0.0, 1.185, 0.0), 0.148, 0.096),
        ((0.0, 1.285, 0.0), 0.168, 0.106),
        ((0.0, 1.370, 0.0), 0.172, 0.104),
        ((0.0, 1.435, 0.0), 0.150, 0.094),
        ((0.0, 1.475, 0.0), 0.092, 0.074),
    ]
    mesh.lathe(torso, BODY, W_TORSO, cap_start=True, cap_end=True)

    # Neck: hidden inside the torso top and the head base.
    mesh.lathe([((0.0, 1.450, 0.0), 0.052, 0.052),
                ((0.0, 1.600, 0.005), 0.045, 0.045)],
               BODY, W_NECK, cap_start=True, cap_end=True)

    # Head: ellipsoid-ish, top ring exactly at y = 1.80.
    head = [
        ((0.0, 1.575, 0.012), 0.048, 0.048),
        ((0.0, 1.600, 0.012), 0.066, 0.066),
        ((0.0, 1.628, 0.012), 0.080, 0.080),
        ((0.0, 1.658, 0.012), 0.087, 0.087),
        ((0.0, 1.692, 0.012), 0.090, 0.090),
        ((0.0, 1.726, 0.012), 0.088, 0.088),
        ((0.0, 1.756, 0.012), 0.080, 0.080),
        ((0.0, 1.778, 0.012), 0.064, 0.064),
        ((0.0, 1.793, 0.012), 0.042, 0.042),
        ((0.0, 1.800, 0.012), 0.016, 0.016),
    ]
    mesh.lathe(head, BODY, W_HEAD, segs=20, cap_start=True, cap_end=True)

    # Shoulder dome + arm, then a flattened hand paddle.
    for side, w_arm, w_hand in ((1.0, W_ARM_L, W_HAND_L), (-1.0, W_ARM_R, W_HAND_R)):
        def mx(x):
            return x * side

        arm = [
            ((mx(0.161), 1.465, -0.01), 0.022, 0.022),
            ((mx(0.173), 1.437, -0.01), 0.048, 0.048),
            ((mx(0.185), 1.410, -0.01), 0.062, 0.062),
            ((mx(0.245), 1.265, -0.01), 0.053, 0.053),
            ((mx(0.310), 1.120, -0.01), 0.047, 0.047),
            ((mx(0.350), 0.985, 0.000), 0.043, 0.043),
            ((mx(0.390), 0.850, 0.010), 0.038, 0.038),
        ]
        mesh.lathe(arm, BODY, w_arm, cap_start=True)

        hand = [
            ((mx(0.390), 0.855, 0.010), 0.040, 0.030),
            ((mx(0.410), 0.790, 0.010), 0.045, 0.028),
            ((mx(0.430), 0.730, 0.010), 0.036, 0.024),
        ]
        mesh.lathe(hand, JOINT, w_hand, segs=12, cap_start=True, cap_end=True)

    # Leg: hip inside the pelvis -> knee -> ankle.
    for side, w_leg, w_foot in ((1.0, W_LEG_L, W_FOOT_L), (-1.0, W_LEG_R, W_FOOT_R)):
        def mx(x):
            return x * side

        leg = [
            ((mx(0.110), 0.940, 0.000), 0.048, 0.048),
            ((mx(0.110), 0.900, 0.000), 0.075, 0.075),
            ((mx(0.110), 0.700, 0.000), 0.070, 0.070),
            ((mx(0.110), 0.470, 0.000), 0.062, 0.062),
            ((mx(0.110), 0.285, 0.003), 0.053, 0.053),
            ((mx(0.110), 0.105, 0.006), 0.045, 0.045),
        ]
        mesh.lathe(leg, BODY, w_leg, cap_start=True, cap_end=True)

        # Flat-soled foot block, sole exactly on y = 0.
        mesh.box((mx(0.110), 0.045, 0.045), (0.098, 0.090, 0.235), JOINT, w_foot)

    # Neutral front markers so the mannequin reads as facing +Z.
    mesh.box((0.0, 1.315, 0.100), (0.175, 0.115, 0.030), PLATE, W_CHEST)
    mesh.box((0.0, 1.702, 0.092), (0.150, 0.036, 0.028), VISOR, W_HEAD_RIGID)

    return mesh


# ---------------------------------------------------------------------------
# GLB writer (same container layout as tools/gen_police_character.py)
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
    for p, n, uv, joints, weights in zip(mesh.pos, mesh.nrm, mesh.uv, mesh.jnt, mesh.wgt):
        assert abs(sum(weights) - 1.0) < 1e-4, f"{name}: weights must sum to 1"
        assert all(0 <= b < len(BONE_NAMES) for b in joints), f"{name}: joint index out of range"
        assert abs(vlen(n) - 1.0) < 1e-3, f"{name}: non-unit normal"
        assert 0.0 <= uv[0] <= 1.0 and 0.0 <= uv[1] <= 1.0, f"{name}: UV outside the atlas"

    min_y = min(p[1] for p in mesh.pos)
    if abs(min_y) > 1e-6:
        mesh.pos = [(p[0], p[1] - min_y, p[2]) for p in mesh.pos]

    xs = [f32(p[0]) for p in mesh.pos]
    ys = [f32(p[1]) for p in mesh.pos]
    zs = [f32(p[2]) for p in mesh.pos]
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
        node = {"name": bone_name, "translation": [round(v, 6) for v in rel]}
        if children[bone]:
            node["children"] = children[bone]
        nodes.append(node)

    vcount = len(mesh.pos)
    accessors = [
        {"bufferView": 0, "componentType": 5126, "count": vcount, "type": "VEC3",
         "min": bmin, "max": bmax},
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
            "generator": "GTCSA character generator (tools/gen_fallback_character.py)",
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
        "glb": os.path.relpath(path, ROOT).replace(os.sep, "/"),
        "bytes": len(out),
        "sha256": hashlib.sha256(bytes(out)).hexdigest(),
        "vertices": vcount,
        "triangles": len(mesh.idx) // 3,
        "draw_calls": 1,
        "bones": len(BONE_NAMES),
        "bbox": [round(bmax[i] - bmin[i], 4) for i in range(3)],
        "height": round(bmax[1] - bmin[1], 4),
        "feet_y": round(bmin[1], 5),
    }


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--out", default=OUT_DIR, help="output directory")
    args = parser.parse_args()

    os.makedirs(args.out, exist_ok=True)
    albedo_png, orm_png = build_textures()
    mesh = build_mannequin()
    glb_path = os.path.join(args.out, GLB_NAME + ".glb")
    stats = write_glb(
        glb_path, mesh, GLB_NAME, albedo_png, orm_png,
        "Neutral 17-bone fallback player mannequin (v0.2.4 workstream A3). "
        "Grey articulated dummy used when the selected player rig cannot be "
        "loaded, so a missing rig shows a visible, animatable body instead of "
        "an invisible player.",
    )
    with open(os.path.join(args.out, "albedo.png"), "wb") as handle:
        handle.write(albedo_png)
    with open(os.path.join(args.out, "rough.png"), "wb") as handle:
        handle.write(orm_png)
    print(json.dumps(stats, indent=2, sort_keys=True))


if __name__ == "__main__":
    main()
