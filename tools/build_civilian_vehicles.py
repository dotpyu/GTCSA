#!/usr/bin/env python3
"""Author the four v0.2.3 civilian vehicles as committed runtime GLBs.

Workstream E needs `hk_taxi`, `minibus_red`, `cyber_coupe` and `delivery_van`
without shipping large third-party meshes. This script builds them procedurally
from primitives, so the geometry, palette atlas and manifest entry are fully
in-repo (CC0) and every file stays far below the 2 MB per-vehicle budget.

Contract (shared with `assets/vehicles/vehicles_manifest.json` and
`crates/GTCSA/src/vehicle_glb.rs`):

  * glTF 2.0 binary, metres, +Y up, nose towards -Z, origin on the ground
    centre, tyres on y = 0,
  * scene 0 = LOD0, scene 1 = LOD1, scene 2 = collision proxy box,
  * `wheel_<fl|fr|rl|rr>` steer pivots with `*_spin` children holding the tyre
    mesh around the hub, front axle steers,
  * emissive `light_headlight` / `light_taillight` / `lightbar_red` /
    `lightbar_blue` / `light_aux` material slots for the lamp system.

Usage:
  python3 tools/build_civilian_vehicles.py            # write assets + manifest
  python3 tools/build_civilian_vehicles.py --check     # rebuild into memory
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
from build_vehicles import Glb, png_encode  # noqa: E402

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
OUT_ROOT = os.path.join(ROOT, "assets", "vehicles")
MANIFEST = os.path.join(OUT_ROOT, "vehicles_manifest.json")

TEX_SIZE = 256
TILE = 64
TILE_COLS = TEX_SIZE // TILE

# ---------------------------------------------------------------------------
# Palette. 512x512 atlas with 8x8 solid PBR tiles; one tile per material.
#   name -> (sRGB albedo, roughness, metallic)
# ---------------------------------------------------------------------------
TILES = {
    "taxi_red":      ((186, 26, 34), 0.38, 0.35),
    "taxi_silver":   ((198, 200, 206), 0.30, 0.72),
    "minibus_cream": ((232, 226, 202), 0.46, 0.06),
    "minibus_red":   ((176, 28, 34), 0.40, 0.24),
    "coupe_magenta": ((146, 18, 92), 0.28, 0.55),
    "coupe_cyan":    ((18, 108, 138), 0.24, 0.60),
    "van_white":     ((212, 214, 210), 0.50, 0.10),
    "black_paint":   ((20, 22, 26), 0.32, 0.55),
    "trim_dark":     ((30, 32, 35), 0.62, 0.30),
    "glass":         ((11, 19, 25), 0.06, 0.05),
    "tyre":          ((38, 37, 35), 0.90, 0.00),
    "chrome":        ((178, 184, 192), 0.22, 1.00),
    "rubber_trim":   ((34, 34, 36), 0.85, 0.00),
    "lens_head":     ((250, 246, 230), 0.12, 0.00),
    "lens_red":      ((240, 30, 26), 0.16, 0.00),
    "lens_blue":     ((28, 74, 255), 0.16, 0.00),
}
TILE_ORDER = list(TILES)

EMISSIVE = {
    "light_headlight": ("lens_head", (1.00, 0.94, 0.80), 3.0),
    "light_taillight": ("lens_red", (1.00, 0.07, 0.05), 2.5),
    "lightbar_blue":   ("lens_blue", (0.06, 0.24, 1.00), 6.0),
    "lightbar_red":    ("lens_red", (1.00, 0.06, 0.05), 6.0),
    "light_aux":       ("lens_head", (0.95, 0.97, 1.00), 2.4),
}


def tile_uv(name):
    idx = TILE_ORDER.index(name)
    col, row = idx % TILE_COLS, idx // TILE_COLS
    return ((col + 0.5) * TILE / TEX_SIZE, (row + 0.5) * TILE / TEX_SIZE)


def build_atlas():
    alb = bytearray(TEX_SIZE * TEX_SIZE * 4)
    orm = bytearray(TEX_SIZE * TEX_SIZE * 4)
    for idx, name in enumerate(TILE_ORDER):
        rgb, rough, metal = TILES[name]
        col, row = idx % TILE_COLS, idx // TILE_COLS
        for y in range(TILE):
            for x in range(TILE):
                h = (x * 374761393 + y * 668265263 + idx * 2654435761) & 0xFFFFFFFF
                grain = (((h ^ (h >> 13)) * 1274126177) & 0xFF) / 255.0 - 0.5
                px = ((row * TILE + y) * TEX_SIZE + col * TILE + x) * 4
                for c in range(3):
                    alb[px + c] = max(0, min(255, int(rgb[c] + grain * 3.0)))
                alb[px + 3] = 255
                orm[px + 0] = 255
                orm[px + 1] = max(0, min(255, int(rough * 255 + grain * 4)))
                orm[px + 2] = max(0, min(255, int(metal * 255)))
                orm[px + 3] = 255
    return bytes(alb), bytes(orm)


# ---------------------------------------------------------------------------
# Geometry accumulation
# ---------------------------------------------------------------------------
class Prims:
    def __init__(self):
        self.data = {}

    def _entry(self, material):
        return self.data.setdefault(material, {"pos": [], "nrm": [], "idx": []})

    def quad(self, material, a, b, c, d):
        e = self._entry(material)
        base = len(e["pos"])
        n = normal(a, b, c)
        e["pos"].extend([a, b, c, d])
        e["nrm"].extend([n, n, n, n])
        e["idx"].extend([base, base + 1, base + 2, base, base + 2, base + 3])

    def box(self, material, center, half):
        cx, cy, cz = center
        hx, hy, hz = half
        x0, x1 = cx - hx, cx + hx
        y0, y1 = cy - hy, cy + hy
        z0, z1 = cz - hz, cz + hz
        p000, p100 = (x0, y0, z0), (x1, y0, z0)
        p110, p010 = (x1, y1, z0), (x0, y1, z0)
        p001, p101 = (x0, y0, z1), (x1, y0, z1)
        p111, p011 = (x1, y1, z1), (x0, y1, z1)
        self.quad(material, p000, p010, p110, p100)  # -Z
        self.quad(material, p001, p101, p111, p011)  # +Z
        self.quad(material, p000, p001, p011, p010)  # -X
        self.quad(material, p100, p110, p111, p101)  # +X
        self.quad(material, p000, p100, p101, p001)  # -Y
        self.quad(material, p010, p011, p111, p110)  # +Y

    def loft(self, material, z0, z1, w0, w1, yb0, yt0, yb1, yt1):
        """Frustum between two rectangular cross-sections (nose at z0)."""
        p000, p100 = (-w0, yb0, z0), (w0, yb0, z0)
        p110, p010 = (w0, yt0, z0), (-w0, yt0, z0)
        p001, p101 = (-w1, yb1, z1), (w1, yb1, z1)
        p111, p011 = (w1, yt1, z1), (-w1, yt1, z1)
        self.quad(material, p000, p010, p110, p100)
        self.quad(material, p001, p101, p111, p011)
        self.quad(material, p000, p001, p011, p010)
        self.quad(material, p100, p110, p111, p101)
        self.quad(material, p000, p100, p101, p001)
        self.quad(material, p010, p011, p111, p110)

    def cylinder_x(self, material, center, radius, width, segments=16):
        cx, cy, cz = center
        x0, x1 = cx - width * 0.5, cx + width * 0.5
        ring = []
        for i in range(segments):
            a = math.tau * i / segments
            ring.append((cy + math.cos(a) * radius, cz + math.sin(a) * radius))
        for i in range(segments):
            a0 = ring[i]
            a1 = ring[(i + 1) % segments]
            self.quad(material,
                      (x0, a0[0], a0[1]), (x1, a0[0], a0[1]),
                      (x1, a1[0], a1[1]), (x0, a1[0], a1[1]))
        for side, x in ((-1, x0), (1, x1)):
            center_pt = (x, cy, cz)
            for i in range(segments):
                a0 = ring[i]
                a1 = ring[(i + 1) % segments]
                e = self._entry(material)
                base = len(e["pos"])
                tri = (center_pt, (x, a0[0], a0[1]), (x, a1[0], a1[1]))
                if side < 0:
                    tri = (center_pt, (x, a1[0], a1[1]), (x, a0[0], a0[1]))
                n = normal(*tri)
                e["pos"].extend(tri)
                e["nrm"].extend([n, n, n])
                e["idx"].extend([base, base + 1, base + 2])

    def merge_box(self, material, center, half):
        self.box(material, center, half)

    def bounds(self, material=None):
        pts = []
        for key, e in self.data.items():
            if material is not None and key != material:
                continue
            pts.extend(e["pos"])
        if not pts:
            return [0.0, 0.0, 0.0], [0.0, 0.0, 0.0]
        lo = [min(p[i] for p in pts) for i in range(3)]
        hi = [max(p[i] for p in pts) for i in range(3)]
        return lo, hi


def normal(a, b, c):
    ux, uy, uz = b[0] - a[0], b[1] - a[1], b[2] - a[2]
    vx, vy, vz = c[0] - a[0], c[1] - a[1], c[2] - a[2]
    nx, ny, nz = uy * vz - uz * vy, uz * vx - ux * vz, ux * vy - uy * vx
    length = math.sqrt(nx * nx + ny * ny + nz * nz) or 1.0
    return (nx / length, ny / length, nz / length)


def material_defs(tex_albedo, tex_orm):
    mats, names = [], []
    for name in TILE_ORDER:
        rough, metal = TILES[name][1], TILES[name][2]
        mats.append({
            "name": name,
            "doubleSided": True,
            "pbrMetallicRoughness": {
                "baseColorTexture": {"index": tex_albedo},
                "metallicRoughnessTexture": {"index": tex_orm},
                "baseColorFactor": [1.0, 1.0, 1.0, 1.0],
                "metallicFactor": 1.0,
                "roughnessFactor": 1.0,
            },
            "extras": {"roughness": rough, "metallic": metal},
        })
        names.append(name)
    for name, (tile, emissive, strength) in EMISSIVE.items():
        mats.append({
            "name": name,
            "doubleSided": True,
            "pbrMetallicRoughness": {
                "baseColorTexture": {"index": tex_albedo},
                "metallicRoughnessTexture": {"index": tex_orm},
                "baseColorFactor": [1.0, 1.0, 1.0, 1.0],
                "metallicFactor": 1.0,
                "roughnessFactor": 1.0,
            },
            "emissiveFactor": [round(c, 4) for c in emissive],
            "extensions": {"KHR_materials_emissive_strength": {"emissiveStrength": strength}},
            "extras": {"emissive_tile": tile},
        })
        names.append(name)
    return mats, names


# ---------------------------------------------------------------------------
# Vehicle blueprints
# ---------------------------------------------------------------------------
class Blueprint:
    def __init__(self, name, title, length, width, height, wheelbase, track,
                 tyre_radius, tyre_width):
        self.name = name
        self.title = title
        self.length = length
        self.width = width
        self.height = height
        self.wheelbase = wheelbase
        self.track = track
        self.tyre_radius = tyre_radius
        self.tyre_width = tyre_width
        self.front_z = -wheelbase * 0.5
        self.rear_z = wheelbase * 0.5


def build_taxi(bp):
    """Red & silver HK urban taxi: boxy Crown Comfort silhouette + roof sign."""
    l, w = bp.length, bp.width
    body = Prims()
    # lower body / sills
    body.loft("taxi_red", -l / 2, l / 2, w / 2 - 0.06, w / 2 - 0.03,
              0.26, 0.80, 0.26, 0.80)
    # bonnet and boot
    body.loft("taxi_red", -l / 2, -0.72, w / 2 - 0.04, w / 2 - 0.05, 0.78, 1.00, 0.78, 1.00)
    body.loft("taxi_red", 1.25, l / 2, w / 2 - 0.05, w / 2 - 0.08, 0.78, 0.98, 0.78, 1.00)
    # cabin with sloped windscreen / rear glass
    body.loft("taxi_red", -0.78, 1.32, w / 2 - 0.09, w / 2 - 0.09, 0.80, 1.46, 0.80, 1.50)
    body.box("taxi_silver", (0.0, 1.53, 0.24), (w / 2 - 0.16, 0.06, 1.02))
    # glazing
    body.box("glass", (0.0, 1.24, -0.60), (w / 2 - 0.18, 0.24, 0.16))
    body.box("glass", (0.0, 1.24, 1.16), (w / 2 - 0.20, 0.22, 0.12))
    for side in (-1, 1):
        body.box("glass", (side * (w / 2 - 0.10), 1.20, 0.30), (0.03, 0.22, 0.72))
        body.box("trim_dark", (side * (w / 2 - 0.12), 0.92, 0.32), (0.03, 0.03, 0.78))
    # bumpers, grille, plates
    body.box("chrome", (0.0, 0.46, -l / 2 + 0.04), (w / 2 - 0.02, 0.10, 0.07))
    body.box("chrome", (0.0, 0.48, l / 2 - 0.04), (w / 2 - 0.02, 0.09, 0.07))
    body.box("van_white", (0.0, 0.58, -l / 2 - 0.01), (0.24, 0.09, 0.02))
    body.box("van_white", (0.0, 0.60, l / 2 + 0.01), (0.24, 0.09, 0.02))
    # lamps
    for side in (-1, 1):
        body.box("light_headlight", (side * 0.60, 0.86, -l / 2 + 0.01), (0.20, 0.08, 0.03))
        body.box("light_taillight", (side * 0.60, 0.86, l / 2 - 0.01), (0.20, 0.10, 0.03))
    # roof TAXI sign
    body.box("light_aux", (0.0, 1.64, -0.06), (0.30, 0.09, 0.20))
    body.box("trim_dark", (0.0, 1.55, -0.06), (0.32, 0.03, 0.22))
    # wheel arch lips hint (dark trim just above the tyres)
    for side in (-1, 1):
        for z in (bp.front_z, bp.rear_z):
            body.box("rubber_trim", (side * (w / 2 - 0.02), bp.tyre_radius + 0.20, z),
                     (0.035, 0.06, bp.tyre_radius + 0.06))
    return body


def build_minibus(bp):
    """Cream body / red roof 16-seat public light bus with destination placard."""
    l, w = bp.length, bp.width
    body = Prims()
    body.loft("minibus_cream", -l / 2, l / 2, w / 2 - 0.02, w / 2 - 0.02,
              0.30, 1.10, 0.30, 1.10)
    body.loft("minibus_cream", -l / 2, -l / 2 + 1.4, w / 2 - 0.05, w / 2 - 0.04,
              1.06, 1.78, 1.08, 1.92)
    body.loft("minibus_red", -l / 2 + 1.4, l / 2, w / 2 - 0.04, w / 2 - 0.05,
              1.06, 1.96, 1.06, 1.92)
    body.box("minibus_red", (0.0, 2.05, 0.0), (w / 2 - 0.10, 0.10, l / 2 - 0.25))
    # windscreen + side windows + destination placard
    body.box("glass", (0.0, 1.62, -l / 2 + 0.05), (w / 2 - 0.16, 0.36, 0.04))
    for side in (-1, 1):
        for z in (-1.55, -0.35, 0.95, 2.05):
            body.box("glass", (side * (w / 2 - 0.02), 1.58, z), (0.03, 0.30, 0.48))
    body.box("light_aux", (0.0, 1.95, -l / 2 + 0.06), (0.46, 0.10, 0.04))
    # sliding door seam and bumpers
    for side in (-1, 1):
        body.box("trim_dark", (side * (w / 2 - 0.01), 0.86, 0.55), (0.02, 0.36, 0.03))
    body.box("chrome", (0.0, 0.42, -l / 2 + 0.03), (w / 2 - 0.02, 0.12, 0.07))
    body.box("chrome", (0.0, 0.42, l / 2 - 0.03), (w / 2 - 0.02, 0.12, 0.07))
    for side in (-1, 1):
        body.box("light_headlight", (side * 0.68, 0.72, -l / 2 + 0.02), (0.20, 0.10, 0.03))
        body.box("light_taillight", (side * 0.68, 0.76, l / 2 - 0.02), (0.18, 0.14, 0.03))
        for z in (bp.front_z, bp.rear_z):
            body.box("rubber_trim", (side * (w / 2 - 0.01), bp.tyre_radius + 0.20, z),
                     (0.03, 0.07, bp.tyre_radius + 0.08))
    return body


def build_coupe(bp):
    """Low widebody cyber coupe with a wedge nose, spoiler and neon accents."""
    l, w = bp.length, bp.width
    body = Prims()
    body.loft("coupe_magenta", -l / 2, l / 2, w / 2 - 0.10, w / 2 - 0.04,
              0.22, 0.62, 0.22, 0.66)
    body.loft("coupe_magenta", -l / 2, -0.85, w / 2 - 0.06, w / 2 - 0.02,
              0.60, 0.66, 0.62, 0.78)
    body.loft("coupe_magenta", -0.85, 1.15, w / 2 - 0.04, w / 2 - 0.06,
              0.62, 0.96, 0.62, 1.00)
    body.loft("coupe_magenta", 1.15, l / 2, w / 2 - 0.06, w / 2 - 0.10,
              0.62, 0.94, 0.62, 0.90)
    # cabin / canopy
    body.loft("coupe_cyan", -0.55, 1.20, w / 2 - 0.18, w / 2 - 0.18,
              0.96, 1.20, 0.96, 1.16)
    body.box("glass", (0.0, 1.08, -0.52), (w / 2 - 0.26, 0.10, 0.10))
    body.box("glass", (0.0, 1.10, 1.16), (w / 2 - 0.28, 0.08, 0.08))
    for side in (-1, 1):
        body.box("glass", (side * (w / 2 - 0.17), 1.06, 0.32), (0.02, 0.10, 0.46))
    # splitter, diffuser, spoiler, neon strip
    body.box("trim_dark", (0.0, 0.20, -l / 2 + 0.14), (w / 2 - 0.02, 0.05, 0.14))
    body.box("trim_dark", (0.0, 0.24, l / 2 - 0.14), (w / 2 - 0.04, 0.06, 0.14))
    body.box("trim_dark", (0.0, 1.02, l / 2 - 0.20), (w / 2 - 0.12, 0.04, 0.16))
    body.box("trim_dark", (0.0, 0.90, l / 2 - 0.20), (w / 2 - 0.30, 0.10, 0.03))
    body.box("light_aux", (0.0, 0.34, -l / 2 + 0.01), (w / 2 - 0.12, 0.025, 0.02))
    for side in (-1, 1):
        body.box("light_headlight", (side * 0.56, 0.60, -l / 2 + 0.01), (0.24, 0.04, 0.02))
        body.box("light_taillight", (side * 0.58, 0.70, l / 2 - 0.01), (0.22, 0.05, 0.02))
        for z in (bp.front_z, bp.rear_z):
            body.box("rubber_trim", (side * (w / 2 - 0.015), bp.tyre_radius + 0.16, z),
                     (0.03, 0.05, bp.tyre_radius + 0.06))
    return body


def build_van(bp):
    """Boxy HK logistics van: tall cargo box, roll-up door, mobile cover."""
    l, w = bp.length, bp.width
    body = Prims()
    body.loft("van_white", -l / 2, l / 2, w / 2 - 0.03, w / 2 - 0.03,
              0.30, 1.10, 0.30, 1.10)
    body.loft("van_white", -l / 2, -l / 2 + 1.55, w / 2 - 0.04, w / 2 - 0.03,
              1.06, 1.92, 1.08, 2.24)
    body.box("van_white", (0.0, 1.66, 0.55), (w / 2 - 0.04, 0.62, (l / 2 - 1.35)))
    body.box("van_white", (0.0, 2.22, 0.55), (w / 2 - 0.06, 0.08, (l / 2 - 1.35)))
    # windscreen, cab side windows, cargo seams
    body.box("glass", (0.0, 1.62, -l / 2 + 0.04), (w / 2 - 0.14, 0.34, 0.05))
    for side in (-1, 1):
        body.box("glass", (side * (w / 2 - 0.03), 1.56, -l / 2 + 0.72), (0.02, 0.28, 0.34))
        body.box("trim_dark", (side * (w / 2 - 0.02), 1.30, 1.45), (0.02, 0.40, 0.03))
    body.box("trim_dark", (0.0, 1.28, l / 2 - 0.01), (w / 2 - 0.10, 0.62, 0.02))
    body.box("van_white", (0.0, 0.58, l / 2 - 0.01), (0.24, 0.10, 0.02))
    body.box("chrome", (0.0, 0.44, -l / 2 + 0.03), (w / 2 - 0.02, 0.12, 0.07))
    body.box("chrome", (0.0, 0.44, l / 2 - 0.03), (w / 2 - 0.02, 0.12, 0.07))
    for side in (-1, 1):
        body.box("light_headlight", (side * 0.66, 0.82, -l / 2 + 0.01), (0.20, 0.10, 0.03))
        body.box("light_taillight", (side * 0.72, 1.10, l / 2 - 0.01), (0.14, 0.28, 0.03))
        for z in (bp.front_z, bp.rear_z):
            body.box("rubber_trim", (side * (w / 2 - 0.01), bp.tyre_radius + 0.22, z),
                     (0.03, 0.07, bp.tyre_radius + 0.08))
    return body


BUILDERS = {
    "hk_taxi": (build_taxi, Blueprint("hk_taxi", "Hong Kong urban taxi",
                                      4.70, 1.78, 1.58, 2.75, 1.46, 0.31, 0.20)),
    "minibus_red": (build_minibus, Blueprint("minibus_red", "Red-roof public light bus",
                                             6.80, 2.10, 2.18, 4.10, 1.68, 0.40, 0.24)),
    "cyber_coupe": (build_coupe, Blueprint("cyber_coupe", "Cyberpunk widebody coupe",
                                           4.40, 1.96, 1.22, 2.60, 1.60, 0.33, 0.24)),
    "delivery_van": (build_van, Blueprint("delivery_van", "HK delivery van",
                                          5.20, 2.00, 2.32, 3.20, 1.62, 0.36, 0.24)),
}


def lod1_prim(prims, bp):
    """Cheap hull approximation: sill, cabin, roof and bumpers only."""
    l, w = bp.length, bp.width
    prims.box("black_paint", (0.0, 0.62, 0.0), (w / 2 - 0.05, 0.34, l / 2 - 0.12))
    prims.box("black_paint", (0.0, 1.28, 0.10), (w / 2 - 0.12, 0.30, l / 2 - 0.55))
    prims.box("glass", (0.0, 1.42, -l / 2 + 0.62), (w / 2 - 0.20, 0.16, 0.05))
    prims.box("chrome", (0.0, 0.40, -l / 2 + 0.05), (w / 2 - 0.05, 0.08, 0.05))
    prims.box("chrome", (0.0, 0.40, l / 2 - 0.05), (w / 2 - 0.05, 0.08, 0.05))
    return prims


def build_vehicle(name, builder, bp, out_dir, write):
    albedo, orm = build_atlas()
    glb = Glb("tools/build_civilian_vehicles.py")
    if write:
        os.makedirs(out_dir, exist_ok=True)
        with open(os.path.join(out_dir, "albedo.png"), "wb") as handle:
            handle.write(png_encode(TEX_SIZE, TEX_SIZE, albedo))
        with open(os.path.join(out_dir, "rough.png"), "wb") as handle:
            handle.write(png_encode(TEX_SIZE, TEX_SIZE, orm))
    img_a = glb.add_image(png_encode(TEX_SIZE, TEX_SIZE, albedo), "albedo")
    img_r = glb.add_image(png_encode(TEX_SIZE, TEX_SIZE, orm), "rough")
    sampler = glb.add_sampler()
    tex_a = glb.add_texture(img_a, sampler)
    tex_r = glb.add_texture(img_r, sampler)
    mats, names = material_defs(tex_a, tex_r)
    glb.doc["materials"] = mats
    mat_index = {n: i for i, n in enumerate(names)}

    body = builder(bp)
    lod1 = lod1_prim(Prims(), bp)
    collision = Prims()
    collision.box("trim_dark",
                  (0.0, bp.height * 0.5, 0.0),
                  (bp.width * 0.5, bp.height * 0.5, bp.length * 0.5))

    def uv_for(material):
        tile = EMISSIVE[material][0] if material in EMISSIVE else material
        return tile_uv(tile)

    def mat_of(material):
        return mat_index.get(material)

    body_mesh = glb.mesh("body", body.data, uv_for, mat_of)
    lod1_mesh = glb.mesh("lod1", lod1.data, uv_for, mat_of)
    wheel = Prims()
    wheel.cylinder_x("tyre", (0.0, 0.0, 0.0), bp.tyre_radius, bp.tyre_width, 18)
    wheel.cylinder_x("chrome", (0.0, 0.0, 0.0), bp.tyre_radius * 0.46,
                     bp.tyre_width * 1.06, 10)
    wheel_mesh = glb.mesh("wheel", wheel.data, uv_for, mat_of)
    collision_mesh = glb.mesh("collision_proxy", collision.data, uv_for, mat_of)

    hubs = {
        "wheel_fl": (-bp.track * 0.5, bp.tyre_radius, bp.front_z, True),
        "wheel_fr": (bp.track * 0.5, bp.tyre_radius, bp.front_z, True),
        "wheel_rl": (-bp.track * 0.5, bp.tyre_radius, bp.rear_z, False),
        "wheel_rr": (bp.track * 0.5, bp.tyre_radius, bp.rear_z, False),
    }

    def wheel_nodes(lod):
        prefix = "lod1_" if lod == 1 else ""
        nodes = []
        for corner, (x, y, z, steer) in hubs.items():
            spin = glb.node(prefix + corner + "_spin", mesh=wheel_mesh)
            pivot = glb.node(prefix + corner, translation=(x, y, z), children=[spin],
                             extras={"steer": steer, "steer_axis": "y", "spin_axis": "x"})
            nodes.append(pivot)
        return nodes

    root_extras = {
        "up_axis": "+Y",
        "forward_axis": "-Z",
        "units": "metres",
        "wheels": [
            {"name": corner, "hub": [x, y, z], "steer": steer}
            for corner, (x, y, z, steer) in hubs.items()
        ],
    }
    body_node = glb.node("body", mesh=body_mesh)
    root = glb.node(bp.name, children=[body_node] + wheel_nodes(0),
                    extras=root_extras)
    glb.doc["scenes"].append({"name": bp.name.upper() + "_LOD0", "nodes": [root]})

    lod1_node = glb.node("lod1_body", mesh=lod1_mesh,
                         extras={"role": "body_lod1"})
    lod1_root = glb.node("lod1_" + bp.name, children=[lod1_node] + wheel_nodes(1))
    glb.doc["scenes"].append({"name": bp.name.upper() + "_LOD1", "nodes": [lod1_root]})

    collision_node = glb.node("collision", mesh=collision_mesh,
                              extras={"role": "collision_proxy", "shape": "box"})
    glb.doc["scenes"].append({"name": bp.name.upper() + "_Collision",
                              "nodes": [collision_node]})

    path = os.path.join(out_dir, name + ".glb")
    if write:
        glb.finalize(path)
    else:
        glb.finalize(os.path.join("/tmp", name + ".glb"))
        path = os.path.join("/tmp", name + ".glb")

    # Stats from the LOD0 scene: body + 4 wheel instances.
    wheel_tris = sum(len(p["idx"]) // 3 for p in wheel.data.values())
    wheel_verts = sum(len(p["pos"]) for p in wheel.data.values())
    wheel_draws = len(wheel.data)
    lod1_tris = sum(len(p["idx"]) // 3 for p in lod1.data.values())
    body_tris = sum(len(p["idx"]) // 3 for p in body.data.values())
    lod0_tris = body_tris + wheel_tris * 4
    lod1_total = lod1_tris + wheel_tris * 4
    draw_calls = len(body.data) + wheel_draws * 4
    lod1_draws = len(lod1.data) + wheel_draws * 4
    verts = sum(len(p["pos"]) for p in body.data.values()) + wheel_verts * 4
    lo, hi = body.bounds()
    wheel_lo = (-bp.track * 0.5 - bp.tyre_width * 0.5, 0.0, bp.front_z - bp.tyre_radius)
    wheel_hi = (bp.track * 0.5 + bp.tyre_width * 0.5, bp.tyre_radius * 2.0,
                bp.rear_z + bp.tyre_radius)
    mn = [min(lo[i], wheel_lo[i]) for i in range(3)]
    mx = [max(hi[i], wheel_hi[i]) for i in range(3)]
    size = [mx[i] - mn[i] for i in range(3)]
    entry = {
        "name": name,
        "title": bp.title,
        "notes": "procedural low-poly civilian vehicle authored by tools/build_civilian_vehicles.py",
        "glb": f"assets/vehicles/{name}/{name}.glb",
        "glb_bytes": os.path.getsize(path) if write else 0,
        "vertices": verts,
        "triangles": lod0_tris,
        "draw_calls": draw_calls,
        "materials": len(mats),
        "textures": 2,
        "lod0": {"vertices": verts, "triangles": lod0_tris, "draw_calls": draw_calls},
        "lod1": {
            "vertices": sum(len(p["pos"]) for p in lod1.data.values()) + wheel_verts * 4,
            "triangles": lod1_total,
            "draw_calls": lod1_draws,
        },
        "collision": {
            "kind": "axis_aligned_box",
            "min": [round(-bp.width * 0.5, 4), 0.0, round(-bp.length * 0.5, 4)],
            "max": [round(bp.width * 0.5, 4), round(bp.height, 4), round(bp.length * 0.5, 4)],
            "size": [round(bp.width, 4), round(bp.height, 4), round(bp.length, 4)],
            "triangles": 12,
            "scene": 2,
        },
        "wheel_nodes": {
            corner: {
                "hub": [round(x, 4), round(y, 4), round(z, 4)],
                "steer": steer,
                "steer_axis": "y",
                "spin_axis": "x",
                "mesh": "0",
            }
            for corner, (x, y, z, steer) in hubs.items()
        },
        "atlas": {
            "albedo": f"assets/vehicles/{name}/albedo.png",
            "orm": f"assets/vehicles/{name}/rough.png",
            "size": TEX_SIZE,
        },
        "dimensions": {
            "length_m": round(size[2], 4),
            "width_m": round(size[0], 4),
            "height_m": round(size[1], 4),
            "ground_y": 0.0,
            "wheelbase_m": round(bp.wheelbase, 4),
            "track_m": round(bp.track, 4),
            "tyre_diameter_m": round(bp.tyre_radius * 2.0, 4),
        },
        "license": "CC0-1.0 (in-repo procedural geometry)",
        "authoring": "tools/build_civilian_vehicles.py",
    }
    return entry


def update_manifest(entries):
    with open(MANIFEST, encoding="utf-8") as handle:
        manifest = json.load(handle)
    existing = {entry["name"]: entry for entry in manifest["vehicles"]}
    for entry in entries:
        existing[entry["name"]] = entry
    order = ["police_car", "bearcat", "caiman", "hk_taxi", "minibus_red",
             "cyber_coupe", "delivery_van"]
    manifest["vehicles"] = [existing[name] for name in order if name in existing]
    manifest["generated_by"] = ("tools/build_vehicles.py (police) + "
                                "tools/build_civilian_vehicles.py (civilian)")
    with open(MANIFEST, "w", encoding="utf-8") as handle:
        json.dump(manifest, handle, indent=2, ensure_ascii=False)
        handle.write("\n")


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--check", action="store_true",
                        help="build into memory only and report stats")
    args = parser.parse_args()
    entries = []
    for name, (builder, bp) in BUILDERS.items():
        out_dir = os.path.join(OUT_ROOT, name)
        entry = build_vehicle(name, builder, bp, out_dir, not args.check)
        entries.append(entry)
        print(f"{name}: {entry['triangles']} tris LOD0, "
              f"{entry['lod1']['triangles']} LOD1, {entry['glb_bytes']} bytes")
    if not args.check:
        update_manifest(entries)
        print("manifest updated")
    return 0


if __name__ == "__main__":
    sys.exit(main())
