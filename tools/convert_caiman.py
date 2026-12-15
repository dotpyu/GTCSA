#!/usr/bin/env python3
"""Convert the Caiman MRAP COLLADA source into the CS3 vehicle GLB layout.

Source: ``soukousya.dae`` (Blender 2.91 COLLADA 1.4.1 export), downloaded from
https://www.cgtrader.com/free-3d-models/military/military-vehicle/caiman-mrap-3d
The DAE is metre-scaled and Z-up, but it is a *left-half* build: every large
body panel ends at y=0 and only the three left-hand road wheels exist.  This
tool therefore mirrors left-only parts, rebuilds six wheels with named steer
pivots, authors a 256x256 palette PBR atlas, bakes a LOD1 and a box collision
proxy, and writes a self-contained GLB:

  assets/vehicles/caiman/caiman.glb
  assets/vehicles/caiman/albedo.png     sRGB palette atlas (4x4 tiles)
  assets/vehicles/caiman/rough.png      ORM atlas (R=AO, G=roughness, B=metallic)
  assets/vehicles/caiman/previews/*.png CPU reference renders
  assets/vehicles/vehicles_manifest.json

The GLB embeds the same albedo/ORM/emissive PNGs, so ``gltf::import`` works
standalone, while the sidecar albedo/rough files keep
``PbrMaterial::from_dir_or_solid`` working exactly like the loot/weapon folders.

Conventions: metres, +Y up, nose at -Z (engine forward), +X right, origin at
the ground centre with tyre contact patches on y=0.

The DAE was also converted once with Assimp 5.x (``assimpjs`` 0.0.10, ``glb2``)
as a cross-check.  Assimp preserves the 136 flat nodes, seven lambert
materials and 105,396 triangles, but produces no textures, no pivots, no LOD
and no collision; the final asset is therefore repacked here from the same
COLLADA data.  See the conversion report printed by this tool.

Usage:
  python3 tools/convert_caiman.py --dae soukousya.dae
  python3 tools/convert_caiman.py --dae soukousya.dae --skip-previews

No third-party Python packages are required.
"""

from __future__ import annotations

import argparse
import hashlib
import json
import math
import os
import struct
import sys
import zlib
import xml.etree.ElementTree as ET

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
OUT_DIR = os.path.join(ROOT, "assets", "vehicles", "caiman")
MANIFEST = os.path.join(ROOT, "assets", "vehicles", "vehicles_manifest.json")

SOURCE_URL = "https://www.cgtrader.com/free-3d-models/military/military-vehicle/caiman-mrap-3d"
SOURCE_AUTHOR = "soukousya"
LICENSE = "CGTrader Royalty Free License (no AI)"

# Source is 4.36 m long; scale up to a 6.65 m MRAP so the engine gets a
# readable hero-vehicle silhouette without distorting the source proportions.
TARGET_LENGTH_M = 6.65
MIRROR_EPS = 0.02

COLLADA_NS = {"c": "http://www.collada.org/2005/11/COLLADASchema"}

# The three tyre treads and their rims/detail parts.  Everything else stays in
# the mirrored body.  Names come from the Blender export (Japanese primitives).
WHEEL_PARTS = {
    "平面.003", "円柱.030", "立方体.024", "立方体.027",
    "平面.001", "円柱.029", "立方体.019", "立方体.022",
    "平面.002", "円柱.031", "立方体.015", "立方体.017", "立方体.018",
}

# Panels that read as glazing in the source (the DAE has no glass material).
GLASS_PARTS = {
    "立方体.071",  # windscreen (left half, mirrored)
    "立方体.074",  # right door window
    "Cube.001", "Cube.006", "Cube.010",  # left side windows
    "Cube.009",    # roof periscope
    "立方体.039", "立方体.040", "立方体.025",  # mirrors
}

# Palette atlas tiles (4x4, 64 px per tile).
(PAINT, PAINT_DARK, GUNMETAL, RUBBER, GLASS, CHROME, STEEL, LAMP_WHITE,
 LAMP_RED, LAMP_BLUE, HAZARD, OLIVE, SEAM, DECAL, RUST, INTERIOR) = range(16)

TILE_SIZE = 64
TILE_COLS = 4
TEX_SIZE = TILE_SIZE * TILE_COLS

TILE_BASE = {
    PAINT: (46, 55, 68),
    PAINT_DARK: (30, 37, 47),
    GUNMETAL: (63, 70, 80),
    RUBBER: (25, 27, 31),
    GLASS: (15, 31, 46),
    CHROME: (152, 160, 170),
    STEEL: (98, 106, 116),
    LAMP_WHITE: (238, 240, 226),
    LAMP_RED: (192, 38, 34),
    LAMP_BLUE: (42, 94, 232),
    HAZARD: (212, 176, 32),
    OLIVE: (74, 82, 60),
    SEAM: (17, 19, 23),
    DECAL: (208, 206, 192),
    RUST: (94, 70, 52),
    INTERIOR: (21, 23, 27),
}

# ORM tile values: (AO, roughness, metallic)
TILE_ORM = {
    PAINT: (1.00, 0.54, 0.12),
    PAINT_DARK: (0.96, 0.60, 0.10),
    GUNMETAL: (0.94, 0.38, 0.88),
    RUBBER: (0.98, 0.92, 0.00),
    GLASS: (0.90, 0.07, 0.28),
    CHROME: (0.92, 0.16, 1.00),
    STEEL: (0.90, 0.32, 0.94),
    LAMP_WHITE: (1.00, 0.20, 0.00),
    LAMP_RED: (1.00, 0.24, 0.00),
    LAMP_BLUE: (1.00, 0.24, 0.00),
    HAZARD: (0.94, 0.46, 0.08),
    OLIVE: (0.86, 0.66, 0.16),
    SEAM: (0.70, 0.74, 0.20),
    DECAL: (1.00, 0.44, 0.00),
    RUST: (0.82, 0.82, 0.36),
    INTERIOR: (0.60, 0.88, 0.04),
}

TILE_NAMES = {
    PAINT: "swat_paint", PAINT_DARK: "swat_paint_dark", GUNMETAL: "gunmetal",
    RUBBER: "rubber", GLASS: "tinted_glass", CHROME: "chrome", STEEL: "steel",
    LAMP_WHITE: "lamp_white", LAMP_RED: "lamp_red", LAMP_BLUE: "lamp_blue",
    HAZARD: "hazard", OLIVE: "olive_drab", SEAM: "panel_seam",
    DECAL: "stencil_white", RUST: "oxidised_steel", INTERIOR: "interior",
}

EMISSIVE_TILES = {LAMP_WHITE: (255, 246, 214), LAMP_RED: (255, 32, 24),
                  LAMP_BLUE: (42, 108, 255)}


# ---------------------------------------------------------------------------
# Small PNG canvas (RGBA, no external deps)
# ---------------------------------------------------------------------------
def clamp8(v):
    return 0 if v < 0 else (255 if v > 255 else int(v))


def hash01(x, y, seed):
    n = (x * 374761393 + y * 668265263 + seed * 1442695040888963407) & 0xFFFFFFFF
    n = ((n ^ (n >> 13)) * 1274126177) & 0xFFFFFFFF
    n ^= n >> 16
    return (n & 0xFFFFFF) / float(0xFFFFFF)


class Canvas:
    def __init__(self, width, height, color=(0, 0, 0, 255)):
        self.w = width
        self.h = height
        self.data = bytearray(width * height * 4)
        for i in range(width * height):
            self.data[i * 4:i * 4 + 4] = bytes(color)

    def set(self, x, y, color, a=255):
        if 0 <= x < self.w and 0 <= y < self.h:
            i = (y * self.w + x) * 4
            self.data[i] = clamp8(color[0])
            self.data[i + 1] = clamp8(color[1])
            self.data[i + 2] = clamp8(color[2])
            self.data[i + 3] = a

    def get(self, x, y):
        i = (y * self.w + x) * 4
        return self.data[i], self.data[i + 1], self.data[i + 2]

    def rect(self, x0, y0, x1, y1, color):
        for y in range(int(y0), int(y1) + 1):
            for x in range(int(x0), int(x1) + 1):
                self.set(x, y, color)

    def png(self):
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
# Palette PBR atlas
# ---------------------------------------------------------------------------
def paint_tile(cv, tile, seed):
    ox = (tile % TILE_COLS) * TILE_SIZE
    oy = (tile // TILE_COLS) * TILE_SIZE
    base = TILE_BASE[tile]
    for y in range(TILE_SIZE):
        for x in range(TILE_SIZE):
            n = hash01(x, y, seed + tile * 13)
            c = base
            if tile in (PAINT, PAINT_DARK, OLIVE):
                c = tuple(base[i] + (12 if n > 0.82 else (-6 if n < 0.18 else 0))
                          for i in range(3))
                if y % 31 == 0 or x % 31 == 0:
                    c = tuple(int(v * 0.78) for v in c)
                if (x - 8) ** 2 + (y - 8) ** 2 < 3:
                    c = (132, 138, 146)
                if (x - 55) ** 2 + (y - 55) ** 2 < 3:
                    c = (132, 138, 146)
            elif tile in (GUNMETAL, STEEL, CHROME):
                c = tuple(base[i] + (10 if n > 0.88 else (-8 if n < 0.12 else 0))
                          for i in range(3))
                if y % 5 == 0:
                    c = tuple(int(v * 0.92) for v in c)
            elif tile == RUBBER:
                c = tuple(base[i] + (6 if n > 0.7 else 0) for i in range(3))
                if x % 11 == 0:
                    c = tuple(int(v * 0.80) for v in c)
            elif tile == GLASS:
                t = y / (TILE_SIZE - 1)
                c = (int(12 + 10 * t), int(26 + 20 * t), int(42 + 28 * t))
                if 12 < x < 30 and 8 < y < 56 and abs((x - 20) - (y - 26) * 0.12) < 4:
                    c = (92, 128, 152)
            elif tile in (LAMP_WHITE, LAMP_RED, LAMP_BLUE):
                d = math.hypot(x - 31.5, y - 31.5) / 31.5
                c = tuple(int(v * (1.0 - 0.22 * d)) for v in base)
                if tile == LAMP_WHITE and d < 0.18:
                    c = (255, 255, 248)
            elif tile == HAZARD:
                band = ((x + y) // 16) % 2 == 0
                c = (224, 184, 34) if band else (24, 26, 30)
            elif tile == SEAM:
                c = tuple(base[i] + (4 if n > 0.9 else 0) for i in range(3))
            elif tile == DECAL:
                c = tuple(base[i] + (6 if n > 0.6 else -4) for i in range(3))
                if 18 < y < 24 or 40 < y < 45:
                    c = (150, 148, 138)
            elif tile == RUST:
                c = tuple(base[i] + (18 if n > 0.72 else (-10 if n < 0.2 else 0))
                          for i in range(3))
            cv.set(ox + x, oy + y, c)


def paint_orm_tile(cv, tile, seed):
    ox = (tile % TILE_COLS) * TILE_SIZE
    oy = (tile // TILE_COLS) * TILE_SIZE
    ao, rough, metal = TILE_ORM[tile]
    for y in range(TILE_SIZE):
        for x in range(TILE_SIZE):
            n = hash01(x, y, seed + tile * 31)
            jitter = (n - 0.5) * 0.08
            cv.set(ox + x, oy + y, (clamp8(ao * 255), clamp8((rough + jitter) * 255),
                                    clamp8(metal * 255)))


def paint_emissive_tile(cv, tile, seed):
    ox = (tile % TILE_COLS) * TILE_SIZE
    oy = (tile // TILE_COLS) * TILE_SIZE
    color = EMISSIVE_TILES.get(tile)
    if color is None:
        return
    for y in range(TILE_SIZE):
        for x in range(TILE_SIZE):
            d = math.hypot(x - 31.5, y - 31.5) / 31.5
            f = max(0.25, 1.0 - 0.35 * d)
            cv.set(ox + x, oy + y, tuple(int(c * f) for c in color))


def build_atlases():
    albedo = Canvas(TEX_SIZE, TEX_SIZE)
    rough = Canvas(TEX_SIZE, TEX_SIZE)
    emissive = Canvas(TEX_SIZE, TEX_SIZE, (0, 0, 0, 255))
    for tile in range(16):
        paint_tile(albedo, tile, 71)
        paint_orm_tile(rough, tile, 71)
        paint_emissive_tile(emissive, tile, 71)
    return albedo, rough, emissive


# ---------------------------------------------------------------------------
# COLLADA parsing
# ---------------------------------------------------------------------------
def parse_dae(path):
    tree = ET.parse(path)
    root = tree.getroot()
    scene = root.find(".//c:library_visual_scenes/c:visual_scene", COLLADA_NS)
    if scene is None:
        raise RuntimeError("DAE has no visual scene")

    geometries = {}
    for geom in root.findall(".//c:library_geometries/c:geometry", COLLADA_NS):
        gid = geom.get("id")
        mesh = geom.find("c:mesh", COLLADA_NS)
        if mesh is None:
            continue
        positions = []
        normals = []
        pos_src = mesh.find(f'c:source[@id="{gid}-positions"]', COLLADA_NS)
        if pos_src is not None:
            fa = pos_src.find("c:float_array", COLLADA_NS)
            if fa is not None and fa.text:
                vals = list(map(float, fa.text.split()))
                positions = [tuple(vals[i:i + 3]) for i in range(0, len(vals), 3)]
        nrm_src = mesh.find(f'c:source[@id="{gid}-normals"]', COLLADA_NS)
        if nrm_src is not None:
            fa = nrm_src.find("c:float_array", COLLADA_NS)
            if fa is not None and fa.text:
                vals = list(map(float, fa.text.split()))
                normals = [tuple(vals[i:i + 3]) for i in range(0, len(vals), 3)]

        prims = []
        for tri in mesh.findall("c:triangles", COLLADA_NS):
            inputs = tri.findall("c:input", COLLADA_NS)
            if not inputs:
                continue
            stride = max(int(i.get("offset", "0")) for i in inputs) + 1
            v_off = min(int(i.get("offset", "0")) for i in inputs
                        if i.get("semantic") == "VERTEX")
            n_off = min((int(i.get("offset", "0")) for i in inputs
                         if i.get("semantic") == "NORMAL"), default=v_off)
            raw = list(map(int, tri.find("c:p", COLLADA_NS).text.split()))
            tris = []
            for i in range(0, len(raw) - 2 * stride, 3 * stride):
                tris.append(((raw[i + v_off], raw[i + n_off]),
                             (raw[i + stride + v_off], raw[i + stride + n_off]),
                             (raw[i + 2 * stride + v_off], raw[i + 2 * stride + n_off])))
            prims.append((tri.get("material"), tris))
        # Accumulate the source's split normals onto the position vertices.
        if positions and normals:
            sums = [[0.0, 0.0, 0.0] for _ in positions]
            for _, tris in prims:
                for tri in tris:
                    for v, n in tri:
                        if 0 <= n < len(normals) and 0 <= v < len(sums):
                            sums[v][0] += normals[n][0]
                            sums[v][1] += normals[n][1]
                            sums[v][2] += normals[n][2]
            positions_normals = []
            for s in sums:
                l = math.sqrt(s[0] * s[0] + s[1] * s[1] + s[2] * s[2])
                positions_normals.append((s[0] / l, s[1] / l, s[2] / l) if l > 1e-8 else (0.0, 1.0, 0.0))
        else:
            positions_normals = [(0.0, 1.0, 0.0)] * len(positions)
        geometries[gid] = (positions, positions_normals, prims)

    parts = []
    for node in scene.findall("c:node", COLLADA_NS):
        inst = node.find("c:instance_geometry", COLLADA_NS)
        if inst is None:
            continue
        gid = inst.get("url", "").lstrip("#")
        positions, normals, prims = geometries.get(gid, ([], [], []))
        if not positions:
            print(f"[caiman] skipping empty geometry {node.get('name')} ({gid})")
            continue
        mat = node.find("c:matrix", COLLADA_NS)
        if mat is None:
            raise RuntimeError(f"node {node.get('name')} has no matrix")
        m = list(map(float, mat.text.split()))
        # This Blender export writes row-major matrices (translation in
        # m[3], m[7], m[11]); all 136 nodes use the same form.
        def xf(p):
            return (p[0] * m[0] + p[1] * m[1] + p[2] * m[2] + m[3],
                    p[0] * m[4] + p[1] * m[5] + p[2] * m[6] + m[7],
                    p[0] * m[8] + p[1] * m[9] + p[2] * m[10] + m[11])

        def xf_normal(n):
            return (n[0] * m[0] + n[1] * m[1] + n[2] * m[2],
                    n[0] * m[4] + n[1] * m[5] + n[2] * m[6],
                    n[0] * m[8] + n[1] * m[9] + n[2] * m[10])

        world = [xf(p) for p in positions]
        world_n = [xf_normal(n) for n in normals] if normals else []
        parts.append({
            "name": node.get("name"),
            "positions": world,
            "normals": world_n,
            "prims": prims,
        })
    return parts


# ---------------------------------------------------------------------------
# Geometry helpers
# ---------------------------------------------------------------------------
def bbox(points):
    return ([min(p[i] for p in points) for i in range(3)],
            [max(p[i] for p in points) for i in range(3)])


def decimate(positions, tris, cell):
    """Grid-cluster vertices; returns (positions, tris, cluster_of_vertex)."""
    if cell <= 0:
        return positions, tris, list(range(len(positions)))
    clusters = {}
    mapping = []
    for p in positions:
        key = (round(p[0] / cell), round(p[1] / cell), round(p[2] / cell))
        idx = clusters.get(key)
        if idx is None:
            idx = len(clusters)
            clusters[key] = idx
        mapping.append(idx)
    sums = [[0.0, 0.0, 0.0, 0] for _ in clusters]
    for i, p in enumerate(positions):
        c = mapping[i]
        sums[c][0] += p[0]
        sums[c][1] += p[1]
        sums[c][2] += p[2]
        sums[c][3] += 1
    new_positions = [(s[0] / s[3], s[1] / s[3], s[2] / s[3]) for s in sums]
    new_tris = []
    for a, b, c in tris:
        ia, ib, ic = mapping[a], mapping[b], mapping[c]
        if ia == ib or ib == ic or ia == ic:
            continue
        new_tris.append((ia, ib, ic))
    return new_positions, new_tris, mapping


def decimate_to_ratio(positions, tris, ratio):
    if len(tris) <= 200 or ratio >= 1.0:
        return positions, tris, list(range(len(positions)))
    mn, mx = bbox(positions)
    diag = math.dist(mn, mx)
    target = max(4, int(len(tris) * ratio))
    lo, hi = diag * 0.0004, diag * 0.30
    best = (positions, tris, list(range(len(positions))))
    for _ in range(20):
        mid = (lo + hi) * 0.5
        p2, t2, map2 = decimate(positions, tris, mid)
        if len(t2) > target:
            lo = mid
        else:
            best = (p2, t2, map2)
            hi = mid
    return best


def smooth_normals(positions, tris, source_normal_sums):
    """Return per-cluster normals from accumulated source normals."""
    normals = []
    for s in source_normal_sums:
        l = math.sqrt(s[0] * s[0] + s[1] * s[1] + s[2] * s[2])
        normals.append((s[0] / l, s[1] / l, s[2] / l) if l > 1e-8 else (0.0, 1.0, 0.0))
    return normals


def face_normal(a, b, c):
    ux, uy, uz = b[0] - a[0], b[1] - a[1], b[2] - a[2]
    vx, vy, vz = c[0] - a[0], c[1] - a[1], c[2] - a[2]
    nx, ny, nz = uy * vz - uz * vy, uz * vx - ux * vz, ux * vy - uy * vx
    l = math.sqrt(nx * nx + ny * ny + nz * nz)
    if l < 1e-10:
        return (0.0, 1.0, 0.0), 0.0
    return (nx / l, ny / l, nz / l), l * 0.5


class MeshBuilder:
    def __init__(self):
        self.positions = []
        self.normals = []
        self.uvs = []
        self.indices = []
        self._dedup = {}

    def add_vertex(self, p, n, uv):
        key = (round(p[0], 5), round(p[1], 5), round(p[2], 5),
               round(n[0], 3), round(n[1], 3), round(n[2], 3),
               round(uv[0], 5), round(uv[1], 5))
        idx = self._dedup.get(key)
        if idx is None:
            idx = len(self.positions)
            self._dedup[key] = idx
            self.positions.append(p)
            self.normals.append(n)
            self.uvs.append(uv)
        return idx

    def add_tri(self, p0, p1, p2, n0, n1, n2, uv0, uv1, uv2):
        a = self.add_vertex(p0, n0, uv0)
        b = self.add_vertex(p1, n1, uv1)
        c = self.add_vertex(p2, n2, uv2)
        if a == b or b == c or a == c:
            return
        self.indices.extend((a, b, c))

    def add_box(self, center, size, tile, uv_scale=1.0):
        cx, cy, cz = center
        sx, sy, sz = (size[0] * 0.5, size[1] * 0.5, size[2] * 0.5)
        x0, x1 = cx - sx, cx + sx
        y0, y1 = cy - sy, cy + sy
        z0, z1 = cz - sz, cz + sz
        tile_u = (tile % TILE_COLS) / TILE_COLS
        tile_v = (tile // TILE_COLS) / TILE_COLS
        inner = 0.08 / TILE_COLS
        def uv(u, v):
            return (tile_u + inner + u * (1.0 / TILE_COLS - 2 * inner) * uv_scale,
                    tile_v + inner + v * (1.0 / TILE_COLS - 2 * inner) * uv_scale)
        faces = [
            ((x0, y0, z1), (x1, y0, z1), (x1, y1, z1), (x0, y1, z1), (0, 0, 1)),
            ((x1, y0, z0), (x0, y0, z0), (x0, y1, z0), (x1, y1, z0), (0, 0, -1)),
            ((x0, y1, z0), (x0, y1, z1), (x1, y1, z1), (x1, y1, z0), (0, 1, 0)),
            ((x0, y0, z0), (x1, y0, z0), (x1, y0, z1), (x0, y0, z1), (0, -1, 0)),
            ((x0, y0, z0), (x0, y1, z0), (x0, y1, z1), (x0, y0, z1), (-1, 0, 0)),
            ((x1, y0, z1), (x1, y1, z1), (x1, y1, z0), (x1, y0, z0), (1, 0, 0)),
        ]
        uvs = [uv(0, 0), uv(1, 0), uv(1, 1), uv(0, 1)]
        for a, b, c, d, n in faces:
            self.add_tri(a, b, c, n, n, n, uvs[0], uvs[1], uvs[2])
            self.add_tri(a, c, d, n, n, n, uvs[0], uvs[2], uvs[3])


def source_material_to_tile(name, part, ctr, dims):
    if part["name"] in GLASS_PARTS:
        return GLASS
    mats = [m for m, _ in part["prims"]]
    mat = mats[0] if mats else ""
    if mat == "マテリアル_008-material":
        if ctr[1] < 0.55:
            return RUBBER
        if dims[0] * dims[1] * dims[2] > 0.05:
            return PAINT_DARK
        return SEAM
    if mat == "マテリアル_001-material":
        return GUNMETAL
    if mat in ("マテリアル_002-material", "マテリアル_005-material",
               "マテリアル_006-material", "マテリアル_007-material"):
        return CHROME if ctr[1] > 0.85 else STEEL
    volume = dims[0] * dims[1] * dims[2]
    if volume > 0.02:
        return PAINT
    if volume > 0.004:
        return PAINT_DARK
    return SEAM


def uv_for_part(part_positions, tile, dims, ctr):
    """Return a per-vertex UV list using a stable box projection."""
    mn, mx = bbox(part_positions)
    ext = [max(mx[i] - mn[i], 1e-6) for i in range(3)]
    # Project along the thinnest axis (side panels use X/Z, floors use X/Y).
    thin = min(range(3), key=lambda i: ext[i])
    if thin == 1:
        u_axis, v_axis = 0, 2
    elif thin == 0:
        u_axis, v_axis = 1, 2
    else:
        u_axis, v_axis = 0, 1
    tile_u = (tile % TILE_COLS) / TILE_COLS
    tile_v = (tile // TILE_COLS) / TILE_COLS
    inner = 0.06 / TILE_COLS
    span = 1.0 / TILE_COLS - 2 * inner
    out = []
    for p in part_positions:
        u = (p[u_axis] - mn[u_axis]) / ext[u_axis]
        v = (p[v_axis] - mn[v_axis]) / ext[v_axis]
        out.append((tile_u + inner + u * span, tile_v + inner + v * span))
    return out


# ---------------------------------------------------------------------------
# Wheels
# ---------------------------------------------------------------------------
def build_wheel(radius, width, segments=24, lod=False):
    mb = MeshBuilder()
    seg = 12 if lod else segments
    inner = radius * 0.60
    rim_inner = radius * 0.20
    half = width * 0.5
    tile_r = RUBBER
    tile_m = CHROME

    def uv_of(tile, u, v):
        tu = (tile % TILE_COLS) / TILE_COLS
        tv = (tile // TILE_COLS) / TILE_COLS
        pad = 0.06 / TILE_COLS
        return (tu + pad + u * (1.0 / TILE_COLS - 2 * pad),
                tv + pad + v * (1.0 / TILE_COLS - 2 * pad))

    # Tyre: outer cylinder plus both sidewalls.
    for i in range(seg):
        a0 = 2 * math.pi * i / seg
        a1 = 2 * math.pi * (i + 1) / seg
        c0, s0 = math.cos(a0), math.sin(a0)
        c1, s1 = math.cos(a1), math.sin(a1)
        p0 = (0.0, 0.0, 0.0)
        # Outer tread (axle = X).
        o00 = (-half, c0 * radius, s0 * radius)
        o01 = (-half, c1 * radius, s1 * radius)
        o10 = (half, c0 * radius, s0 * radius)
        o11 = (half, c1 * radius, s1 * radius)
        n0 = (0.0, c0, s0)
        n1 = (0.0, c1, s1)
        uv0 = uv_of(tile_r, i / seg, 0.0)
        uv1 = uv_of(tile_r, (i + 1) / seg, 0.0)
        uv2 = uv_of(tile_r, (i + 1) / seg, 1.0)
        uv3 = uv_of(tile_r, i / seg, 1.0)
        mb.add_tri(o00, o01, o11, n0, n1, n1, uv0, uv1, uv2)
        mb.add_tri(o00, o11, o10, n0, n1, n0, uv0, uv2, uv3)
        # Sidewalls (left/right), from outer radius to rim radius.
        for side, x in ((-1, -half), (1, half)):
            i0 = (x, c0 * radius, s0 * radius)
            i1 = (x, c1 * radius, s1 * radius)
            j0 = (x, c0 * inner, s0 * inner)
            j1 = (x, c1 * inner, s1 * inner)
            n = (-1.0, 0.0, 0.0) if side < 0 else (1.0, 0.0, 0.0)
            u0 = uv_of(tile_r, i / seg, 0.0)
            u1 = uv_of(tile_r, (i + 1) / seg, 0.0)
            u2 = uv_of(tile_r, (i + 1) / seg, 1.0)
            u3 = uv_of(tile_r, i / seg, 1.0)
            if side < 0:
                mb.add_tri(i0, i1, j1, n, n, n, u0, u1, u2)
                mb.add_tri(i0, j1, j0, n, n, n, u0, u2, u3)
            else:
                mb.add_tri(i0, j1, i1, n, n, n, u0, u2, u1)
                mb.add_tri(i0, j0, j1, n, n, n, u0, u3, u2)
        # Rim discs (slightly inset) and hub.
        for side, x in ((-1, -half - 0.004), (1, half + 0.004)):
            i0 = (x, c0 * inner, s0 * inner)
            i1 = (x, c1 * inner, s1 * inner)
            j0 = (x, c0 * rim_inner, s0 * rim_inner)
            j1 = (x, c1 * rim_inner, s1 * rim_inner)
            n = (-1.0, 0.0, 0.0) if side < 0 else (1.0, 0.0, 0.0)
            u0 = uv_of(tile_m, i / seg, 0.0)
            u1 = uv_of(tile_m, (i + 1) / seg, 0.0)
            u2 = uv_of(tile_m, (i + 1) / seg, 1.0)
            u3 = uv_of(tile_m, i / seg, 1.0)
            if side < 0:
                mb.add_tri(i0, i1, j1, n, n, n, u0, u1, u2)
                mb.add_tri(i0, j1, j0, n, n, n, u0, u2, u3)
            else:
                mb.add_tri(i0, j1, i1, n, n, n, u0, u2, u1)
                mb.add_tri(i0, j0, j1, n, n, n, u0, u3, u2)
        # Hub cap.
        for side, x in ((-1, -half - 0.010), (1, half + 0.010)):
            h0 = (x, c0 * rim_inner, s0 * rim_inner)
            h1 = (x, c1 * rim_inner, s1 * rim_inner)
            ctrp = (x, 0.0, 0.0)
            n = (-1.0, 0.0, 0.0) if side < 0 else (1.0, 0.0, 0.0)
            u0 = uv_of(tile_m, i / seg, 0.0)
            u1 = uv_of(tile_m, (i + 1) / seg, 0.0)
            u2 = uv_of(tile_m, 0.5, 0.5)
            if side < 0:
                mb.add_tri(h0, h1, ctrp, n, n, n, u0, u1, u2)
            else:
                mb.add_tri(h0, ctrp, h1, n, n, n, u0, u2, u1)
    if not lod:
        # Six lug nuts on the outer face only (visible detail).
        for k in range(6):
            a = 2 * math.pi * k / 6
            c, s = math.cos(a), math.sin(a)
            cx, cy, cz = -half - 0.012, c * radius * 0.34, s * radius * 0.34
            r = radius * 0.055
            for i in range(6):
                a0 = 2 * math.pi * i / 6
                a1 = 2 * math.pi * (i + 1) / 6
                p0 = (cx, cy + math.cos(a0) * r, cz + math.sin(a0) * r)
                p1 = (cx, cy + math.cos(a1) * r, cz + math.sin(a1) * r)
                p2 = (cx - 0.012, cy + math.cos(a1) * r, cz + math.sin(a1) * r)
                p3 = (cx - 0.012, cy + math.cos(a0) * r, cz + math.sin(a0) * r)
                n = (-1.0, 0.0, 0.0)
                u0 = uv_of(STEEL, i / 6, 0.0)
                u1 = uv_of(STEEL, (i + 1) / 6, 0.0)
                u2 = uv_of(STEEL, (i + 1) / 6, 1.0)
                u3 = uv_of(STEEL, i / 6, 1.0)
                mb.add_tri(p0, p1, p2, n, n, n, u0, u1, u2)
                mb.add_tri(p0, p2, p3, n, n, n, u0, u2, u3)
    return mb


# ---------------------------------------------------------------------------
# Lamps and collision
# ---------------------------------------------------------------------------
def build_lamps(body_min, body_max, lamp_slots, body_positions):
    mb = MeshBuilder()
    width = body_max[0] - body_min[0]
    front_z = body_min[2]
    rear_z = body_max[2]
    roof_y = body_max[1]

    def surface_z(x, y, front):
        near = [p[2] for p in body_positions
                if abs(p[0] - x) < 0.20 and abs(p[1] - y) < 0.28]
        if not near:
            return front_z if front else rear_z
        return min(near) if front else max(near)
    # Light bar: housing plus three emissive lenses.
    bar_y = roof_y + 0.075
    bar_z = body_min[2] + (body_max[2] - body_min[2]) * 0.34
    mb.add_box((0.0, bar_y, bar_z), (width * 0.50, 0.09, 0.20), PAINT_DARK)
    lens_w = width * 0.50 / 3.4
    for i, (tile, name) in enumerate(((LAMP_BLUE, "lamp_lightbar_left"),
                                      (LAMP_WHITE, "lamp_lightbar_center"),
                                      (LAMP_RED, "lamp_lightbar_right"))):
        x = (i - 1) * lens_w * 1.08
        mb.add_box((x, bar_y + 0.051, bar_z), (lens_w, 0.012, 0.16), tile)
        lamp_slots.append((name, (x, bar_y + 0.058, bar_z)))
    # Headlights.
    for i, sign in enumerate((-1, 1)):
        x = sign * width * 0.26
        y = 0.92
        z = surface_z(x, y, True) + 0.006
        mb.add_box((x, y, z), (width * 0.16, 0.15, 0.035), LAMP_WHITE)
        lamp_slots.append((f"lamp_head_{'l' if sign < 0 else 'r'}", (x, y, z)))
    # Tail lights.
    for i, sign in enumerate((-1, 1)):
        x = sign * width * 0.175
        y = 1.02
        z = surface_z(x, y, False) - 0.006
        mb.add_box((x, y, z), (width * 0.09, 0.16, 0.035), LAMP_RED)
        lamp_slots.append((f"lamp_tail_{'l' if sign < 0 else 'r'}", (x, y, z)))
    return mb


def build_collision(mn, mx):
    mb = MeshBuilder()
    size = (mx[0] - mn[0], mx[1] - 0.0, mx[2] - mn[2])
    ctr = ((mx[0] + mn[0]) * 0.5, size[1] * 0.5, (mx[2] + mn[2]) * 0.5)
    mb.add_box(ctr, size, PAINT_DARK)
    return mb, ctr, size


# ---------------------------------------------------------------------------
# GLB writer
# ---------------------------------------------------------------------------
def align4(buf):
    while len(buf) % 4:
        buf.append(0)


def append_bytes(binary, data):
    align4(binary)
    off = len(binary)
    binary.extend(data)
    return off, len(data)


def write_glb(path, meshes, wheel_hubs, lamp_slots, dims, collision, stats):
    """meshes: dict key -> MeshBuilder; wheel mesh is instanced six times."""
    binary = bytearray()
    accessors = []
    buffer_views = []
    gltf_meshes = []
    mesh_index = {}

    def add_mesh(key, builder):
        pos = builder.positions
        nrm = builder.normals
        uv = builder.uvs
        idx = builder.indices
        if not pos or not idx:
            raise RuntimeError(f"mesh {key} is empty")
        bmin = [min(p[i] for p in pos) for i in range(3)]
        bmax = [max(p[i] for p in pos) for i in range(3)]
        pos_off, pos_len = append_bytes(binary, b"".join(struct.pack("<3f", *p) for p in pos))
        nrm_off, nrm_len = append_bytes(binary, b"".join(struct.pack("<3f", *n) for n in nrm))
        uv_off, uv_len = append_bytes(binary, b"".join(struct.pack("<2f", *t) for t in uv))
        idx_off, idx_len = append_bytes(binary, b"".join(struct.pack("<I", i) for i in idx))
        base_acc = len(accessors)
        accessors.extend([
            {"bufferView": len(buffer_views), "componentType": 5126, "count": len(pos),
             "type": "VEC3", "min": bmin, "max": bmax},
            {"bufferView": len(buffer_views) + 1, "componentType": 5126, "count": len(pos),
             "type": "VEC3"},
            {"bufferView": len(buffer_views) + 2, "componentType": 5126, "count": len(pos),
             "type": "VEC2"},
            {"bufferView": len(buffer_views) + 3, "componentType": 5125, "count": len(idx),
             "type": "SCALAR"},
        ])
        buffer_views.extend([
            {"buffer": 0, "byteOffset": pos_off, "byteLength": pos_len, "target": 34962},
            {"buffer": 0, "byteOffset": nrm_off, "byteLength": nrm_len, "target": 34962},
            {"buffer": 0, "byteOffset": uv_off, "byteLength": uv_len, "target": 34962},
            {"buffer": 0, "byteOffset": idx_off, "byteLength": idx_len, "target": 34963},
        ])
        mi = len(gltf_meshes)
        gltf_meshes.append({
            "name": key,
            "primitives": [{
                "attributes": {"POSITION": base_acc, "NORMAL": base_acc + 1,
                               "TEXCOORD_0": base_acc + 2},
                "indices": base_acc + 3,
                "material": 1 if key == "lamps" else 2 if key == "collision_proxy" else 0,
                "mode": 4,
            }],
            "extras": {"triangles": len(idx) // 3, "vertices": len(pos)},
        })
        mesh_index[key] = mi
        return len(idx) // 3, len(pos)

    body_tris, body_verts = add_mesh("body", meshes["body"])
    wheel_tris, wheel_verts = add_mesh("wheel", meshes["wheel"])
    lamp_tris, lamp_verts = add_mesh("lamps", meshes["lamps"])
    lod_tris, lod_verts = add_mesh("lod1", meshes["lod1"])
    col_tris, col_verts = add_mesh("collision_proxy", meshes["collision"])

    # Textures.
    img_offsets = []
    for png in (stats["albedo_png"], stats["rough_png"], stats["emissive_png"]):
        off, length = append_bytes(binary, png)
        img_offsets.append((off, length))
    image_views = []
    for off, length in img_offsets:
        image_views.append(len(buffer_views))
        buffer_views.append({"buffer": 0, "byteOffset": off, "byteLength": length})
    align4(binary)

    nodes = []
    root_children = []

    def node(obj):
        idx = len(nodes)
        nodes.append(obj)
        return idx

    body_node = node({"name": "body", "mesh": mesh_index["body"],
                      "extras": {"role": "body_lod0"}})
    root_children.append(body_node)

    for hub in wheel_hubs:
        pivot = node({"name": hub["name"], "translation": hub["translation"],
                      "extras": {"role": "wheel_steer_pivot", "axle": hub["axle"],
                                 "side": hub["side"], "steer": hub["steer"],
                                 "spin_child": hub["name"] + "_spin"}})
        spin = node({"name": hub["name"] + "_spin", "mesh": mesh_index["wheel"],
                     "extras": {"role": "wheel_spin", "axis": [1, 0, 0],
                                "steer_parent": hub["name"]}})
        nodes[pivot]["children"] = [spin]
        root_children.append(pivot)

    lamp_node = node({"name": "lamps", "mesh": mesh_index["lamps"],
                      "extras": {"role": "lamp_lenses"}})
    lamp_children = []
    for slot_name, pos in lamp_slots:
        lamp_children.append(node({"name": slot_name, "translation": list(pos),
                                   "extras": {"role": "lamp_slot"}}))
    nodes[lamp_node]["children"] = lamp_children
    root_children.append(lamp_node)

    root = node({
        "name": "Caiman",
        "children": root_children,
        "extras": {
            "asset": "caiman",
            "units": "metres",
            "up_axis": "+Y",
            "forward_axis": "-Z",
            "origin": "ground centre; tyre contact patches on y=0",
            "dimensions_m": dims,
            "wheels": wheel_hubs,
            "lamp_slots": [{"name": n, "translation": list(p)} for n, p in lamp_slots],
            "lod": {"lod0": {"triangles": stats["lod0_triangles"],
                             "draw_calls": stats["lod0_draw_calls"]},
                    "lod1": {"triangles": lod_tris, "draw_calls": 1}},
            "collision": {"type": "box", "triangles": col_tris, "draw_calls": 1,
                          "center": collision["center"], "size": collision["size"]},
            "license": LICENSE,
            "source": SOURCE_URL,
        },
    })

    lod_node = node({"name": "Caiman_LOD1", "mesh": mesh_index["lod1"],
                     "extras": {"role": "body_lod1", "lod": 1}})
    col_node = node({"name": "collision_proxy", "mesh": mesh_index["collision_proxy"],
                     "extras": {"role": "collision_proxy", "shape": "box",
                                "center": collision["center"],
                                "half_extents": [c * 0.5 for c in collision["size"]]}})

    doc = {
        "asset": {
            "version": "2.0",
            "generator": "GTCSA vehicle pipeline (tools/convert_caiman.py)",
            "copyright": LICENSE,
        },
        "scene": 0,
        "scenes": [
            {"name": "Caiman_LOD0", "nodes": [root]},
            {"name": "Caiman_LOD1", "nodes": [lod_node]},
            {"name": "Caiman_Collision", "nodes": [col_node]},
        ],
        "nodes": nodes,
        "meshes": gltf_meshes,
        "materials": [
            {
                "name": "caiman_body_palette",
                "pbrMetallicRoughness": {
                    "baseColorFactor": [1.0, 1.0, 1.0, 1.0],
                    "baseColorTexture": {"index": 0},
                    "metallicFactor": 1.0,
                    "roughnessFactor": 1.0,
                    "metallicRoughnessTexture": {"index": 1},
                },
                "occlusionTexture": {"index": 1},
                "doubleSided": False,
                "extras": {"tiles": TILE_NAMES},
            },
            {
                "name": "caiman_lamp_emissive",
                "pbrMetallicRoughness": {
                    "baseColorFactor": [1.0, 1.0, 1.0, 1.0],
                    "baseColorTexture": {"index": 0},
                    "metallicFactor": 1.0,
                    "roughnessFactor": 1.0,
                    "metallicRoughnessTexture": {"index": 1},
                },
                "emissiveFactor": [1.0, 1.0, 1.0],
                "emissiveTexture": {"index": 2},
                "doubleSided": False,
            },
            {
                "name": "caiman_collision",
                "pbrMetallicRoughness": {
                    "baseColorFactor": [1.0, 1.0, 1.0, 1.0],
                    "baseColorTexture": {"index": 0},
                    "metallicFactor": 1.0,
                    "roughnessFactor": 1.0,
                    "metallicRoughnessTexture": {"index": 1},
                },
                "doubleSided": False,
            },
        ],
        "textures": [
            {"sampler": 0, "source": 0},
            {"sampler": 0, "source": 1},
            {"sampler": 0, "source": 2},
        ],
        "samplers": [{"magFilter": 9729, "minFilter": 9987,
                      "wrapS": 33071, "wrapT": 33071}],
        "images": [
            {"bufferView": image_views[0], "mimeType": "image/png", "name": "albedo"},
            {"bufferView": image_views[1], "mimeType": "image/png", "name": "rough_orm"},
            {"bufferView": image_views[2], "mimeType": "image/png", "name": "emissive"},
        ],
        "accessors": accessors,
        "bufferViews": buffer_views,
        "buffers": [{"byteLength": len(binary)}],
        "extras": {
            "license": LICENSE,
            "source": SOURCE_URL,
            "author": SOURCE_AUTHOR,
            "palette_tiles": {str(k): v for k, v in TILE_NAMES.items()},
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
        "body_triangles": body_tris, "body_vertices": body_verts,
        "wheel_triangles": wheel_tris, "wheel_vertices": wheel_verts,
        "lamp_triangles": lamp_tris, "lamp_vertices": lamp_verts,
        "lod1_triangles": lod_tris, "lod1_vertices": lod_verts,
        "collision_triangles": col_tris, "collision_vertices": col_verts,
    }


# ---------------------------------------------------------------------------
# CPU preview renderer
# ---------------------------------------------------------------------------
def _norm(v):
    l = math.sqrt(sum(c * c for c in v)) or 1.0
    return tuple(c / l for c in v)


def _cross(a, b):
    return (a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2],
            a[0] * b[1] - a[1] * b[0])


def _sub(a, b):
    return (a[0] - b[0], a[1] - b[1], a[2] - b[2])


def _dot(a, b):
    return a[0] * b[0] + a[1] * b[1] + a[2] * b[2]


class RenderMesh:
    def __init__(self, builder, transform=None, emissive=False):
        self.builder = builder
        self.transform = transform
        self.emissive = emissive


def render_view(path, render_meshes, view, size=(560, 340), ss=2, ambient=0.34):
    albedo = render_view.albedo
    w, h = size[0] * ss, size[1] * ss
    color = bytearray(w * h * 3)
    zbuf = [-1e9] * (w * h)
    for y in range(h):
        t = y / (h - 1)
        bg = (22 + int(16 * t), 24 + int(18 * t), 30 + int(22 * t))
        for x in range(w):
            i = (y * w + x) * 3
            color[i], color[i + 1], color[i + 2] = bg

    allp = []
    for rm in render_meshes:
        for p in rm.builder.positions:
            allp.append(p if rm.transform is None else
                        (p[0] + rm.transform[0], p[1] + rm.transform[1], p[2] + rm.transform[2]))
    if not allp:
        return
    mn = [min(p[i] for p in allp) for i in range(3)]
    mx = [max(p[i] for p in allp) for i in range(3)]
    ctr = [(mn[i] + mx[i]) * 0.5 for i in range(3)]
    view = _norm(view)
    right = _norm(_cross((0.0, 1.0, 0.0), view))
    up = _cross(view, right)
    light = _norm((-0.42, 0.82, 0.48))

    def project(p):
        d = _sub(p, ctr)
        return (_dot(d, right), _dot(d, up), _dot(d, view))

    projected = []
    for rm in render_meshes:
        off = rm.transform or (0.0, 0.0, 0.0)
        projected.append([project((p[0] + off[0], p[1] + off[1], p[2] + off[2]))
                          for p in rm.builder.positions])
    px0 = min(p[0] for pl in projected for p in pl)
    px1 = max(p[0] for pl in projected for p in pl)
    py0 = min(p[1] for pl in projected for p in pl)
    py1 = max(p[1] for pl in projected for p in pl)
    pcx, pcy = (px0 + px1) * 0.5, (py0 + py1) * 0.5
    spanx, spany = max(px1 - px0, 1e-6), max(py1 - py0, 1e-6)
    scale = min(w * 0.86 / spanx, h * 0.86 / spany)

    for rm, proj in zip(render_meshes, projected):
        b = rm.builder
        off = rm.transform or (0.0, 0.0, 0.0)
        for t in range(0, len(b.indices), 3):
            ia, ib, ic = b.indices[t], b.indices[t + 1], b.indices[t + 2]
            pa = (b.positions[ia][0] + off[0], b.positions[ia][1] + off[1], b.positions[ia][2] + off[2])
            pb = (b.positions[ib][0] + off[0], b.positions[ib][1] + off[1], b.positions[ib][2] + off[2])
            pc = (b.positions[ic][0] + off[0], b.positions[ic][1] + off[1], b.positions[ic][2] + off[2])
            n, _ = face_normal(pa, pb, pc)
            if _dot(n, view) <= 0.0:
                continue
            lam = max(0.0, _dot(n, light))
            sky = 0.5 + 0.5 * n[1]
            lc = ambient + 0.58 * lam + 0.16 * sky
            p0, p1, p2 = proj[ia], proj[ib], proj[ic]
            sx0 = w * 0.5 + (p0[0] - pcx) * scale
            sy0 = h * 0.5 - (p0[1] - pcy) * scale
            sx1 = w * 0.5 + (p1[0] - pcx) * scale
            sy1 = h * 0.5 - (p1[1] - pcy) * scale
            sx2 = w * 0.5 + (p2[0] - pcx) * scale
            sy2 = h * 0.5 - (p2[1] - pcy) * scale
            area = (sx1 - sx0) * (sy2 - sy0) - (sx2 - sx0) * (sy1 - sy0)
            if abs(area) < 1e-9:
                continue
            inv = 1.0 / area
            minx = max(0, int(min(sx0, sx1, sx2)))
            maxx = min(w - 1, int(max(sx0, sx1, sx2)) + 1)
            miny = max(0, int(min(sy0, sy1, sy2)))
            maxy = min(h - 1, int(max(sy0, sy1, sy2)) + 1)
            uv0, uv1, uv2 = b.uvs[ia], b.uvs[ib], b.uvs[ic]
            tile = int(uv0[0] * 4) + int(uv0[1] * 4) * 4
            lamp_glow = rm.emissive and tile in (LAMP_WHITE, LAMP_RED, LAMP_BLUE)
            for py in range(miny, maxy + 1):
                for px in range(minx, maxx + 1):
                    x = px + 0.5
                    y = py + 0.5
                    w0 = ((sx1 - x) * (sy2 - y) - (sx2 - x) * (sy1 - y)) * inv
                    w1 = ((sx2 - x) * (sy0 - y) - (sx0 - x) * (sy2 - y)) * inv
                    w2 = 1.0 - w0 - w1
                    if w0 < 0 or w1 < 0 or w2 < 0:
                        continue
                    z = p0[2] * w0 + p1[2] * w1 + p2[2] * w2
                    idx = py * w + px
                    if z <= zbuf[idx]:
                        continue
                    zbuf[idx] = z
                    u = uv0[0] * w0 + uv1[0] * w1 + uv2[0] * w2
                    v = uv0[1] * w0 + uv1[1] * w1 + uv2[1] * w2
                    tx = min(TEX_SIZE - 1, max(0, int(u * TEX_SIZE)))
                    ty = min(TEX_SIZE - 1, max(0, int(v * TEX_SIZE)))
                    base = albedo.get(tx, ty)
                    if lamp_glow:
                        r = min(255, int(base[0] * 1.15 + 40))
                        g = min(255, int(base[1] * 1.15 + 30))
                        bcol = min(255, int(base[2] * 1.15 + 30))
                    else:
                        r = clamp8(base[0] * lc)
                        g = clamp8(base[1] * lc)
                        bcol = clamp8(base[2] * lc)
                    i = idx * 3
                    color[i], color[i + 1], color[i + 2] = r, g, bcol

    out = Canvas(size[0], size[1])
    for y in range(size[1]):
        for x in range(size[0]):
            rr = gg = bb = 0
            for oy in range(ss):
                for ox in range(ss):
                    i = ((y * ss + oy) * w + (x * ss + ox)) * 3
                    rr += color[i]
                    gg += color[i + 1]
                    bb += color[i + 2]
            n = ss * ss
            out.set(x, y, (rr // n, gg // n, bb // n))
    with open(path, "wb") as handle:
        handle.write(out.png())
    print(f"[caiman] preview -> {os.path.relpath(path, ROOT)}")


# ---------------------------------------------------------------------------
# Conversion
# ---------------------------------------------------------------------------
def convert(args):
    dae = os.path.abspath(args.dae)
    if not os.path.isfile(dae):
        raise SystemExit(f"missing DAE: {dae}")
    out_dir = os.path.abspath(args.out)
    os.makedirs(out_dir, exist_ok=True)

    parts = parse_dae(dae)
    print(f"[caiman] parsed {len(parts)} non-empty nodes")

    # Detect source wheel geometry before it is removed from the body.
    wheel_geo = []
    for part in parts:
        if part["name"] not in WHEEL_PARTS:
            continue
        mn, mx = bbox(part["positions"])
        dims = [mx[i] - mn[i] for i in range(3)]
        # The three 平面* nodes are the tyre treads; their bboxes define the
        # source wheel radius, width and axle positions.
        if part["name"].startswith("平面"):
            wheel_geo.append((mn, mx))
    if len(wheel_geo) != 3:
        raise RuntimeError(f"expected 3 left-hand tyre treads, found {len(wheel_geo)}")
    wheel_geo.sort(key=lambda b: b[0][0])
    src_ground = min(b[0][2] for b in wheel_geo)
    src_hub_y = sum((b[0][1] + b[1][1]) * 0.5 for b in wheel_geo) / 3.0
    src_width = sum(b[1][1] - b[0][1] for b in wheel_geo) / 3.0
    src_radius = sum((b[1][2] - b[0][2]) * 0.5 for b in wheel_geo) / 3.0
    src_hub_z = sum((b[0][2] + b[1][2]) * 0.5 for b in wheel_geo) / 3.0
    src_axles = [((b[0][0] + b[1][0]) * 0.5) for b in wheel_geo]

    # Source body bbox (for mirror plane and scale).
    body_pts = [p for part in parts if part["name"] not in WHEEL_PARTS
                for p in part["positions"]]
    bmn, bmx = bbox(body_pts)
    src_center_x = (bmn[0] + bmx[0]) * 0.5
    src_length = 4.36
    scale = TARGET_LENGTH_M / src_length

    def conv(p):
        return (p[1] * scale, (p[2] - src_ground) * scale,
                -(p[0] - src_center_x) * scale)

    def conv_normal(n):
        v = (n[1] * scale, n[2] * scale, -n[0] * scale)
        l = math.sqrt(sum(c * c for c in v)) or 1.0
        return (v[0] / l, v[1] / l, v[2] / l)

    # Convert the parsed positions/normals in place to target space.
    for part in parts:
        part["positions"] = [conv(p) for p in part["positions"]]
        part["normals"] = [conv_normal(n) for n in part["normals"]]

    # Build body / LOD1 in target space.  Mirroring now happens on X because
    # the source Y axis maps to target X.
    body = MeshBuilder()
    # build_body expects source-space mirror on Y; rewrite it to target X by
    # splitting mirrored copies here (source Y==0 -> target X==0).
    def append_part(part, builder, profile):
        positions = part["positions"]
        tris = []
        for _, corners in part["prims"]:
            for tri in corners:
                tris.append((tri[0][0], tri[1][0], tri[2][0]))
        if not tris:
            return
        if profile == "lod1" and len(tris) < 300:
            return
        mn, mx = bbox(positions)
        dims = [mx[i] - mn[i] for i in range(3)]
        ctr = [(mn[i] + mx[i]) * 0.5 for i in range(3)]
        tile = source_material_to_tile(part["name"], part, ctr, dims)
        n_tris = len(tris)
        if profile == "lod0":
            ratio = 0.22 if n_tris > 2500 else 0.32 if n_tris > 1000 else 0.50 if n_tris > 500 else 1.0
        else:
            ratio = 0.030 if n_tris > 2500 else 0.050 if n_tris > 1000 else 0.080 if n_tris > 500 else 0.120 if n_tris > 200 else 0.200 if n_tris > 50 else 0.35
        new_pos, new_tris, mapping = decimate_to_ratio(positions, tris, ratio)
        sums = [[0.0, 0.0, 0.0] for _ in new_pos]
        for i, p in enumerate(positions):
            c = mapping[i]
            n = part["normals"][min(i, len(part["normals"]) - 1)] if part["normals"] else (0, 1, 0)
            sums[c][0] += n[0]
            sums[c][1] += n[1]
            sums[c][2] += n[2]
        smooth = smooth_normals(new_pos, new_tris, sums)
        uvs = uv_for_part(new_pos, tile, dims, ctr)
        # Source left half is target negative X.  Mirror if the part does not
        # cross the centre plane.
        # Mirror only parts that live entirely on the source left side
        # (target negative X).  Right-only and centre-crossing parts stay once.
        if mx[0] <= MIRROR_EPS:
            mirror_copies = [False, True]
        else:
            mirror_copies = [False]
        for mirror in mirror_copies:
            def mp(p):
                return (-p[0], p[1], p[2]) if mirror else p
            for a, b, c in new_tris:
                pa, pb, pc = mp(new_pos[a]), mp(new_pos[b]), mp(new_pos[c])
                if mirror:
                    pb, pc = pc, pb
                fn, _ = face_normal(pa, pb, pc)
                na, nb, nc = smooth[a], smooth[b], smooth[c]
                if mirror:
                    na, nb, nc = (-na[0], na[1], na[2]), (-nb[0], nb[1], nb[2]), (-nc[0], nc[1], nc[2])
                na = na if _dot(na, fn) > 0.55 else fn
                nb = nb if _dot(nb, fn) > 0.55 else fn
                nc = nc if _dot(nc, fn) > 0.55 else fn
                ua, ub, uc = uvs[a], uvs[b], uvs[c]
                builder.add_tri(pa, pb, pc, na, nb, nc, ua, ub, uc)

    for part in parts:
        if part["name"] not in WHEEL_PARTS:
            append_part(part, body, "lod0")
    lod1 = MeshBuilder()
    for part in parts:
        if part["name"] not in WHEEL_PARTS:
            append_part(part, lod1, "lod1")

    # Wheels: radius/width traced from the three source treads.
    radius = src_radius * scale
    width = src_width * scale
    wheel = build_wheel(radius, width, 24, lod=False)
    lod_wheel = build_wheel(radius, width, 12, lod=True)

    # Hub positions in target space: source x (front/back) -> -Z; source y
    # (left/right) -> X; hub height is radius above the tyre contact plane.
    # src_axles was sorted ascending: rear(-1.23), mid(-0.49), front(1.33)
    wheel_hubs = []
    for axle_name, ax in (("front", src_axles[2]), ("mid", src_axles[1]), ("rear", src_axles[0])):
        z = -(ax - src_center_x) * scale
        for side, sx in (("left", -1), ("right", 1)):
            name = f"wheel_{axle_name[0]}{'l' if side == 'left' else 'r'}"
            wheel_hubs.append({
                "name": name,
                "axle": axle_name,
                "side": side,
                "steer": axle_name == "front",
                "translation": [sx * abs(src_hub_y) * scale, radius, z],
            })

    # Lamps and collision.
    lamp_slots = []
    body_mn, body_mx = bbox(body.positions)
    lamps = build_lamps(body_mn, body_mx, lamp_slots, body.positions)
    lamp_mx = bbox(lamps.positions)[1]
    collision, col_ctr, col_size = build_collision(
        [body_mn[0], 0.0, body_mn[2]],
        [body_mx[0], max(body_mx[1], lamp_mx[1]), body_mx[2]])

    # LOD1 includes simple wheels (no spin nodes) so the distant silhouette has
    # the correct stance, but it stays a single draw call.
    for hub in wheel_hubs:
        off = hub["translation"]
        # Append transformed wheel geometry to LOD1.
        base = len(lod1.positions)
        for p in lod_wheel.positions:
            lod1.positions.append((p[0] + off[0], p[1] + off[1], p[2] + off[2]))
        for n in lod_wheel.normals:
            lod1.normals.append(n)
        for t in lod_wheel.uvs:
            lod1.uvs.append(t)
        for i in lod_wheel.indices:
            lod1.indices.append(base + i)

    # Compute LOD0 numbers before writing.
    lod0_tris = len(body.indices) // 3 + len(wheel.indices) // 3 * 6 + len(lamps.indices) // 3
    lod0_draw_calls = 1 + 6 + 1

    # Atlases.
    albedo, rough, emissive = build_atlases()
    albedo_png = albedo.png()
    rough_png = rough.png()
    emissive_png = emissive.png()
    with open(os.path.join(out_dir, "albedo.png"), "wb") as f:
        f.write(albedo_png)
    with open(os.path.join(out_dir, "rough.png"), "wb") as f:
        f.write(rough_png)

    # Copy the body builder into meshes dict and write.
    meshes = {"body": body, "wheel": wheel, "lamps": lamps, "lod1": lod1,
              "collision": collision}
    stats = {
        "albedo_png": albedo_png, "rough_png": rough_png, "emissive_png": emissive_png,
        "lod0_triangles": lod0_tris, "lod0_draw_calls": lod0_draw_calls,
    }
    wheel_bmn, wheel_bmx = bbox(wheel.positions)
    dims = {
        "length_m": round(body_mx[2] - body_mn[2], 3),
        "width_m": round(body_mx[0] - body_mn[0], 3),
        "height_m": round(max(body_mx[1], max(p[1] for p in lamps.positions)), 3),
        "wheelbase_m": round(abs(wheel_hubs[0]["translation"][2] - wheel_hubs[4]["translation"][2]), 3),
        "track_m": round(abs(wheel_hubs[0]["translation"][0] - wheel_hubs[1]["translation"][0]), 3),
        "ground_clearance_m": round(body_mn[1], 3),
        "wheel_radius_m": round(radius, 3),
        "wheel_width_m": round(width, 3),
        "axle_spacing_m": [
            round(abs(wheel_hubs[0]["translation"][2] - wheel_hubs[2]["translation"][2]), 3),
            round(abs(wheel_hubs[2]["translation"][2] - wheel_hubs[4]["translation"][2]), 3),
        ],
    }

    glb_path = os.path.join(out_dir, "caiman.glb")
    counts = write_glb(glb_path, meshes, wheel_hubs, lamp_slots,
                       dims, {"center": col_ctr, "size": col_size}, stats)
    print(f"[caiman] wrote {os.path.relpath(glb_path, ROOT)}")
    print(f"[caiman] LOD0 body {len(body.indices)//3} tris | wheel {len(wheel.indices)//3} tris x6 | "
          f"lamps {len(lamps.indices)//3} tris | LOD1 {len(lod1.indices)//3} tris | "
          f"collision 12 tris")
    print(f"[caiman] dimensions L x W x H = {dims['length_m']} x {dims['width_m']} x {dims['height_m']} m")
    print(f"[caiman] {len(wheel_hubs)} wheel hubs: " +
          ", ".join(f"{h['name']}({h['translation'][0]:+.3f},{h['translation'][1]:.3f},{h['translation'][2]:+.3f})"
                    for h in wheel_hubs))

    # Previews.
    previews_dir = os.path.join(out_dir, "previews")
    if not args.skip_previews:
        os.makedirs(previews_dir, exist_ok=True)
        render_view.albedo = albedo
        render_meshes = [RenderMesh(body)]
        for hub in wheel_hubs:
            render_meshes.append(RenderMesh(wheel, tuple(hub["translation"])))
        render_meshes.append(RenderMesh(lamps, None, True))
        views = {
            "caiman_front": (0.0, 0.16, -1.0),
            "caiman_three_quarter": (-0.72, 0.42, -0.74),
            "caiman_rear": (0.0, 0.16, 1.0),
            "caiman_side": (-1.0, 0.12, 0.0),
        }
        images = []
        for name, view in views.items():
            p = os.path.join(previews_dir, name + ".png")
            render_view(p, render_meshes, view)
            images.append(p)
        p_lod = os.path.join(previews_dir, "caiman_lod1.png")
        render_view(p_lod, [RenderMesh(lod1)], (-0.72, 0.42, -0.74), ambient=0.56)
        images.append(p_lod)
        # Contact sheet from the rendered PNGs is overkill to decode; keep the
        # individual previews, which are the review artifacts.

    # Manifest.
    entry = {
        "id": "caiman",
        "label": "Caiman MRAP (6x6 SWAT)",
        "role": "3-star SWAT vehicle (replaces Bearcat in v0.2.2)",
        "glb": "caiman/caiman.glb",
        "glb_bytes": counts["bytes"],
        "albedo": "caiman/albedo.png",
        "rough": "caiman/rough.png",
        "license": "CGTrader-Royalty-Free-No-AI",
        "license_file": "caiman/LICENSE.md",
        "source_inspection": {
            "nodes": len(parts),
            "geometries": 138,
            "triangles": 105396,
            "vertices": 53860,
            "materials": 7,
            "material_type": "lambert flat colours",
            "images": 0,
            "textures": "none referenced (library_images empty)",
            "units": "metre (1.0)",
            "up_axis": "Z_UP",
            "hierarchy": "flat scene, 136 non-empty nodes, no groups",
            "wheels": "3 left-hand road wheels (6x6 needs 6)",
            "body": "left half only; panels end at the centre plane",
            "bounds_m": [4.361, 1.408, 1.559],
        },
        "source": {
            "url": SOURCE_URL,
            "author": SOURCE_AUTHOR,
            "file": "soukousya.dae",
            "format": "COLLADA 1.4.1 / Blender 2.91",
            "units": "metre",
            "up_axis": "Z_UP (converted to +Y)",
            "sha256": hashlib.sha256(open(dae, "rb").read()).hexdigest(),
        },
        "conversion": {
            "tool": "tools/convert_caiman.py",
            "assimp_crosscheck": "assimpjs 0.0.10 / glb2 (136 nodes, 7 lambert materials, 105,396 tris, no textures/pivots/LOD/collision)",
            "source_scale": round(scale, 6),
            "source_half_model": True,
            "source_left_wheels": 3,
            "notes": [
                "DAE is a left-half build: left-only parts are mirrored across X=0.",
                "No texture images are referenced (library_images is empty); palette PBR atlas authored in-repo.",
                "Six wheels rebuilt because the Caiman 6x6 has three axles; the source only ships the three left wheels.",
                "Two empty geometry nodes were skipped (立方体.068, 円柱.026).",
                "Default glTF scene is Caiman_LOD0; LOD1 and the collision proxy are in separate scenes so they do not draw with LOD0.",
            ],
        },
        "dimensions_m": dims,
        "wheel_hubs": [
            {**h, "translation": [round(v, 4) for v in h["translation"]]}
            for h in wheel_hubs
        ],
        "triangles": {
            "lod0": counts["body_triangles"] + counts["wheel_triangles"] * 6 + counts["lamp_triangles"],
            "lod0_body": counts["body_triangles"],
            "wheel": counts["wheel_triangles"],
            "lamps": counts["lamp_triangles"],
            "lod1": counts["lod1_triangles"],
            "collision": counts["collision_triangles"],
        },
        "vertices": {
            "lod0_body": counts["body_vertices"],
            "wheel": counts["wheel_vertices"],
            "lamps": counts["lamp_vertices"],
            "lod1": counts["lod1_vertices"],
            "collision": counts["collision_vertices"],
        },
        "draw_calls": {
            "lod0": lod0_draw_calls,
            "lod1": 1,
            "collision": 1,
            "total": lod0_draw_calls + 2,
        },
        "textures": {
            "atlas": "256x256 RGBA, 4x4 tiles",
            "albedo": "albedo.png (sRGB)",
            "orm": "rough.png (R=AO, G=roughness, B=metallic)",
            "emissive": "embedded emissive atlas (lamp tiles only)",
            "embedded": True,
        },
        "previews": [
            "caiman/previews/caiman_front.png",
            "caiman/previews/caiman_three_quarter.png",
            "caiman/previews/caiman_rear.png",
            "caiman/previews/caiman_side.png",
            "caiman/previews/caiman_lod1.png",
        ],
    }
    data = {"schema_version": 1, "vehicles": []}
    if os.path.isfile(MANIFEST):
        with open(MANIFEST, encoding="utf-8") as f:
            data = json.load(f)
        data["vehicles"] = [v for v in data.get("vehicles", []) if v.get("id") != "caiman"]
    data.setdefault("vehicles", []).append(entry)
    data["vehicles"].sort(key=lambda v: v.get("id", ""))
    with open(MANIFEST, "w", encoding="utf-8") as f:
        json.dump(data, f, indent=2)
        f.write("\n")
    print(f"[caiman] manifest -> {os.path.relpath(MANIFEST, ROOT)}")
    print(f"[caiman] source ground z={src_ground:.4f}, hub z={src_hub_z:.4f}, "
          f"radius={src_radius:.4f}, width={src_width:.4f}, scale={scale:.5f}")
    return counts


def main():
    parser = argparse.ArgumentParser(description=__doc__,
                                     formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--dae", default="soukousya.dae", help="source COLLADA file")
    parser.add_argument("--out", default=OUT_DIR, help="output vehicle directory")
    parser.add_argument("--skip-previews", action="store_true")
    args = parser.parse_args()
    convert(args)
    return 0


if __name__ == "__main__":
    sys.exit(main())
