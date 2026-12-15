#!/usr/bin/env python3
"""Generate the v0.2.3 rigid bone-socket character attachments (CC0, procedural).

Outputs into ``assets/characters/attachments/``:

* ``baseball_cap.glb``, ``motorcycle_helmet.glb``, ``riot_helmet.glb``,
  ``cyber_visor.glb``, ``beanie.glb``            -> socket ``BONE_HEAD`` (4)
* ``courier_backpack.glb``, ``tactical_sling.glb``,
  ``shoulder_holster.glb``                      -> socket ``BONE_CHEST`` (2)
* ``albedo.png`` + ``rough.png``: the shared 256x256 / 16-tile palette atlas
  (same tile convention as ``assets/characters/<id>/albedo.png`` and
  ``crates/GTCSA/src/character_custom/palette_baker.rs``).

Every attachment is a single static mesh (1 primitive / 1 material / 1 draw
call), authored in **bone-local space** for the CS3 17-bone rig: metres, +Y up,
character front +Z, origin at the socket bone. The runtime scales the socket by
``height_m / 1.80`` so the same helmet fits the 2.00 m Triads Guard.

Budgets (enforced here and in the Rust tests):
* <= 250 triangles and <= 400 vertices per attachment.
* unit normals, UVs inside [0, 1], POSITION min/max, PNG albedo + ORM.

Usage:
  python3 tools/gen_character_attachments.py
  python3 tools/gen_character_attachments.py --out assets/characters/attachments
"""

from __future__ import annotations

import argparse
import json
import math
import os
import struct
import sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))

from gen_fixer_characters import (  # noqa: E402
    BASE_TILES,
    Canvas,
    paint_albedo_tile,
    paint_orm_tile,
)
from gen_loot_props import tile_uv  # noqa: E402

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
TEX = 256
TRI_BUDGET = 250
VERT_BUDGET = 400
SEED = 7301
LICENSE = "CC0-1.0"
AUTHOR = "GTCSA team (procedural)"

# Palette tile ids, identical to tools/gen_fixer_characters.py and the runtime baker.
SKIN, STUBBLE, HAIR, EYE, CLOTH_MAIN, CLOTH_SECOND, CLOTH_ACCENT = range(7)
LEATHER, CHROME, DARK_METAL, NEON_A, NEON_B, FABRIC, TROUSER, RUBBER, DETAIL = range(7, 16)

# Socket constants mirror crates/GTCSA/src/character_rig.rs.
BONE_HEAD = 4
BONE_CHEST = 2


def build_shared_atlas():
    """Paint the neutral 16-tile hub palette used by every attachment."""
    albedo = Canvas(TEX, TEX)
    orm = Canvas(TEX, TEX)
    for tile in range(16):
        rgb, rough, metal, pattern = BASE_TILES[tile]
        paint_albedo_tile(albedo, tile, rgb, pattern, SEED)
        paint_orm_tile(orm, tile, rough, metal, SEED)
    # A few attachment-specific accents so straps/badges read against the rigs.
    return albedo, orm


# ---------------------------------------------------------------------------
# Tiny flat-shaded triangle mesh builder (bone-local space)
# ---------------------------------------------------------------------------
class Mesh:
    def __init__(self):
        self.pos = []
        self.nrm = []
        self.uv = []
        self.idx = []

    def tri(self, a, b, c, tile, uvs=None):
        ax, ay, az = a
        bx, by, bz = b
        cx, cy, cz = c
        ux, uy, uz = bx - ax, by - ay, bz - az
        vx, vy, vz = cx - ax, cy - ay, cz - az
        nx = uy * vz - uz * vy
        ny = uz * vx - ux * vz
        nz = ux * vy - uy * vx
        length = math.sqrt(nx * nx + ny * ny + nz * nz)
        if length < 1e-9:
            return
        n = (nx / length, ny / length, nz / length)
        base = len(self.pos)
        if uvs is None:
            uvs = ((0.06, 0.06), (0.94, 0.06), (0.5, 0.94))
        for vertex, uv in zip((a, b, c), uvs):
            self.pos.append(vertex)
            self.nrm.append(n)
            self.uv.append(tile_uv(tile, uv[0], uv[1]))
        self.idx.extend((base, base + 1, base + 2))

    def quad(self, a, b, c, d, tile):
        uvs = ((0.06, 0.06), (0.94, 0.06), (0.94, 0.94), (0.06, 0.94))
        self.tri(a, b, c, tile, (uvs[0], uvs[1], uvs[2]))
        self.tri(a, c, d, tile, (uvs[0], uvs[2], uvs[3]))

    def box(self, center, size, tile, tile_top=None, tile_bottom=None):
        cx, cy, cz = center
        hx, hy, hz = size[0] * 0.5, size[1] * 0.5, size[2] * 0.5
        x0, x1 = cx - hx, cx + hx
        y0, y1 = cy - hy, cy + hy
        z0, z1 = cz - hz, cz + hz
        top = tile if tile_top is None else tile_top
        bottom = tile if tile_bottom is None else tile_bottom
        # counter-clockwise seen from outside (+X, -X, +Y, -Y, +Z, -Z)
        self.quad((x1, y0, z0), (x1, y1, z0), (x1, y1, z1), (x1, y0, z1), tile)
        self.quad((x0, y0, z1), (x0, y1, z1), (x0, y1, z0), (x0, y0, z0), tile)
        self.quad((x0, y1, z0), (x0, y1, z1), (x1, y1, z1), (x1, y1, z0), top)
        self.quad((x0, y0, z1), (x0, y0, z0), (x1, y0, z0), (x1, y0, z1), bottom)
        self.quad((x0, y0, z1), (x1, y0, z1), (x1, y1, z1), (x0, y1, z1), tile)
        self.quad((x1, y0, z0), (x0, y0, z0), (x0, y1, z0), (x1, y1, z0), tile)

    def dome(self, center, radii, segments, rings, tile, squash_bottom=0.0):
        """Lat-long dome: apex at +Y, open bottom ring at ``center.y - squash``."""
        cx, cy, cz = center
        rx, ry, rz = radii
        ring_pts = []
        for ring in range(rings + 1):
            phi = (math.pi * 0.5) * (ring / rings)  # 0 = apex, pi/2 = equator
            y = cy + ry * math.cos(phi) - squash_bottom
            scale = math.sin(phi)
            pts = []
            for seg in range(segments):
                theta = 2.0 * math.pi * seg / segments
                pts.append((cx + rx * scale * math.cos(theta),
                            y,
                            cz + rz * scale * math.sin(theta)))
            ring_pts.append(pts)
        for ring in range(rings):
            upper = ring_pts[ring]
            lower = ring_pts[ring + 1]
            for seg in range(segments):
                a = upper[seg]
                b = upper[(seg + 1) % segments]
                c = lower[(seg + 1) % segments]
                d = lower[seg]
                self.quad(a, b, c, d, tile)
        return ring_pts[-1]

    def band(self, center, radius_x, radius_z, y0, y1, segments, tile, phase=0.0):
        """Closed vertical band (cylinder wall) between two local heights."""
        cx, cy, cz = center
        for seg in range(segments):
            t0 = 2.0 * math.pi * seg / segments + phase
            t1 = 2.0 * math.pi * (seg + 1) / segments + phase
            a = (cx + radius_x * math.cos(t0), cy + y0, cz + radius_z * math.sin(t0))
            b = (cx + radius_x * math.cos(t1), cy + y0, cz + radius_z * math.sin(t1))
            c = (cx + radius_x * math.cos(t1), cy + y1, cz + radius_z * math.sin(t1))
            d = (cx + radius_x * math.cos(t0), cy + y1, cz + radius_z * math.sin(t0))
            self.quad(a, b, c, d, tile)

    def tris(self):
        return len(self.idx) // 3


# ---------------------------------------------------------------------------
# Attachment geometry (bone-local, metres)
# ---------------------------------------------------------------------------
def baseball_cap():
    m = Mesh()
    # The head bone origin is at the neck: the skull mesh spans y 0.02..0.18 and
    # the eyes sit near y 0.11, so the crown rides above the brow (y 0.14+).
    m.dome((0.0, 0.140, 0.0), (0.124, 0.070, 0.124), 8, 3, CLOTH_MAIN, squash_bottom=0.006)
    m.band((0.0, 0.140, 0.0), 0.124, 0.124, -0.018, 0.004, 8, CLOTH_MAIN)
    m.box((0.0, 0.132, 0.132), (0.190, 0.012, 0.115), CLOTH_SECOND)  # brim
    m.box((0.0, 0.212, 0.0), (0.020, 0.012, 0.020), DETAIL)  # top button
    return m


def motorcycle_helmet():
    m = Mesh()
    m.dome((0.0, 0.105, 0.0), (0.130, 0.135, 0.140), 10, 4, DARK_METAL, squash_bottom=0.02)
    m.band((0.0, 0.105, 0.0), 0.130, 0.140, -0.058, -0.020, 10, DARK_METAL)
    m.box((0.0, 0.100, 0.128), (0.170, 0.080, 0.036), CHROME)  # visor over the eyes
    m.box((0.0, 0.030, 0.104), (0.150, 0.060, 0.055), DARK_METAL)  # chin bar
    m.box((0.0, 0.020, -0.100), (0.120, 0.040, 0.020), CLOTH_ACCENT)  # rear spoiler
    return m


def riot_helmet():
    m = Mesh()
    m.dome((0.0, 0.112, 0.0), (0.126, 0.120, 0.132), 10, 3, DARK_METAL, squash_bottom=0.01)
    m.band((0.0, 0.112, 0.0), 0.126, 0.132, -0.032, -0.006, 10, RUBBER)
    m.box((0.0, 0.108, 0.132), (0.180, 0.058, 0.030), CHROME)  # face shield
    m.box((0.0, 0.040, 0.118), (0.160, 0.050, 0.048), DARK_METAL)  # jaw guard
    for side in (-1.0, 1.0):
        m.box((side * 0.130, 0.108, 0.0), (0.020, 0.048, 0.150), DETAIL)  # rails
    m.box((0.0, 0.220, 0.010), (0.052, 0.022, 0.030), CHROME)  # NVG mount
    return m


def cyber_visor():
    m = Mesh()
    m.band((0.0, 0.118, 0.0), 0.128, 0.134, -0.020, 0.018, 8, DARK_METAL, phase=0.2)
    m.box((0.0, 0.112, 0.140), (0.200, 0.032, 0.018), NEON_A)  # glow bar across the eyes
    for side in (-1.0, 1.0):
        m.box((side * 0.128, 0.112, 0.030), (0.018, 0.026, 0.090), DARK_METAL)  # temple arms
    m.box((0.0, 0.136, 0.136), (0.090, 0.010, 0.014), NEON_B)  # accent line
    return m


def beanie():
    m = Mesh()
    m.dome((0.0, 0.148, 0.0), (0.126, 0.070, 0.126), 8, 3, FABRIC, squash_bottom=0.004)
    m.band((0.0, 0.148, 0.0), 0.130, 0.130, -0.040, -0.006, 8, CLOTH_SECOND)  # folded cuff
    m.box((0.0, 0.224, 0.0), (0.032, 0.020, 0.032), DETAIL)  # pom
    return m


def courier_backpack():
    m = Mesh()
    # Dark canvas courier pack, 0.36 x 0.47 x 0.19 m on the 1.80 m rig. The
    # chest bone origin sits on the spine, and the torso back surface is at
    # z ~= -0.10..-0.13 m, so every front face lands at z = -0.09 m: buried a
    # few centimetres in the torso instead of hovering behind it.
    m.box((0.0, -0.005, -0.175), (0.320, 0.420, 0.170), CLOTH_MAIN)  # body
    m.box((0.0, -0.165, -0.177), (0.300, 0.100, 0.174), CLOTH_SECOND)  # lower panel
    m.box((0.0, 0.198, -0.177), (0.300, 0.052, 0.166), CLOTH_SECOND)  # top roll
    m.box((0.0, 0.225, -0.177), (0.240, 0.026, 0.140), CLOTH_SECOND)  # roll cap
    m.box((0.0, 0.100, -0.180), (0.300, 0.085, 0.180), LEATHER)  # flap
    m.box((0.0, 0.048, -0.272), (0.036, 0.032, 0.012), CHROME)  # flap buckle
    for side in (-1.0, 1.0):
        # Side pockets tucked under the flap.
        m.box((side * 0.168, -0.075, -0.175), (0.020, 0.150, 0.130), CLOTH_SECOND)
        # Webbing strap down the rear face under the flap.
        m.box((side * 0.088, -0.060, -0.270), (0.030, 0.260, 0.010), CLOTH_ACCENT)
    m.box((0.0, -0.222, -0.175), (0.300, 0.018, 0.160), RUBBER)  # base panel
    return m


def tactical_sling():
    m = Mesh()
    m.box((0.0, 0.048, -0.108), (0.300, 0.052, 0.030), LEATHER)  # chest strap
    m.box((-0.128, -0.020, -0.060), (0.040, 0.180, 0.036), LEATHER)  # shoulder drop
    m.box((0.052, -0.086, -0.132), (0.120, 0.110, 0.052), CLOTH_MAIN)  # mag pouch
    m.box((0.052, -0.036, -0.132), (0.100, 0.018, 0.048), CHROME)  # pouch lid
    m.box((0.128, 0.048, -0.104), (0.034, 0.040, 0.026), DETAIL)  # buckle
    return m


def shoulder_holster():
    m = Mesh()
    m.box((-0.112, 0.046, -0.062), (0.090, 0.030, 0.220), LEATHER)  # shoulder yoke
    m.box((-0.122, -0.090, -0.030), (0.036, 0.230, 0.036), LEATHER)  # vertical strap
    m.box((-0.122, -0.196, -0.042), (0.086, 0.130, 0.062), DARK_METAL)  # holster shell
    m.box((-0.122, -0.258, -0.042), (0.070, 0.024, 0.050), RUBBER)  # muzzle cap
    m.box((-0.122, -0.128, -0.006), (0.052, 0.018, 0.026), DETAIL)  # retention strap
    return m


ATTACHMENTS = [
    # (glb stem, label, socket bone, id, socket kind, builder, notes)
    ("baseball_cap", "Baseball Cap", BONE_HEAD, 1, "headwear", baseball_cap,
     "Six-panel cloth crown, forward brim and button; street-hawker and courier look."),
    ("motorcycle_helmet", "Motorcycle Helmet", BONE_HEAD, 2, "headwear", motorcycle_helmet,
     "Full-face dark-metal shell, chrome visor and chin bar; courier rider silhouette."),
    ("riot_helmet", "Riot Helmet", BONE_HEAD, 3, "headwear", riot_helmet,
     "Police tactical dome with face shield, jaw guard, side rails and NVG mount."),
    ("cyber_visor", "Cyber Visor", BONE_HEAD, 4, "headwear", cyber_visor,
     "Neon bar visor band with temple arms; cyberpunk Hong Kong street look."),
    ("beanie", "Beanie", BONE_HEAD, 5, "headwear", beanie,
     "Canvas knit dome with folded cuff and pom; Wan Chai market night outfit."),
    ("courier_backpack", "Courier Backpack", BONE_CHEST, 1, "back_gear", courier_backpack,
     "Dark canvas courier pack with a leather buckle flap, side pockets and webbing straps."),
    ("tactical_sling", "Tactical Sling", BONE_CHEST, 2, "back_gear", tactical_sling,
     "Cross-chest leather sling with a single mag pouch and buckle."),
    ("shoulder_holster", "Shoulder Holster", BONE_CHEST, 3, "back_gear", shoulder_holster,
     "Shoulder yoke, vertical strap and dark-metal holster shell under the left arm."),
]


# ---------------------------------------------------------------------------
# GLB writing (static, single primitive, embedded palette atlas)
# ---------------------------------------------------------------------------
def align4(buf):
    while len(buf) % 4:
        buf.append(0)


def append_bytes(binary, data):
    align4(binary)
    offset = len(binary)
    binary.extend(data)
    return offset, len(data)


def write_glb(path, mesh, stem, label, socket, albedo_png, orm_png, notes):
    assert mesh.tris() <= TRI_BUDGET, f"{stem}: {mesh.tris()} tris > {TRI_BUDGET}"
    assert len(mesh.pos) <= VERT_BUDGET, f"{stem}: {len(mesh.pos)} verts > {VERT_BUDGET}"
    for n in mesh.nrm:
        assert abs(math.sqrt(n[0] ** 2 + n[1] ** 2 + n[2] ** 2) - 1.0) < 1e-4, f"{stem}: normal"
    for uv in mesh.uv:
        assert 0.0 <= uv[0] <= 1.0 and 0.0 <= uv[1] <= 1.0, f"{stem}: uv {uv}"

    xs = [p[0] for p in mesh.pos]
    ys = [p[1] for p in mesh.pos]
    zs = [p[2] for p in mesh.pos]
    bmin = [round(min(xs), 6), round(min(ys), 6), round(min(zs), 6)]
    bmax = [round(max(xs), 6), round(max(ys), 6), round(max(zs), 6)]

    binary = bytearray()
    pos_off, pos_len = append_bytes(binary, b"".join(struct.pack("<3f", *p) for p in mesh.pos))
    nrm_off, nrm_len = append_bytes(binary, b"".join(struct.pack("<3f", *n) for n in mesh.nrm))
    uv_off, uv_len = append_bytes(binary, b"".join(struct.pack("<2f", *uv) for uv in mesh.uv))
    idx_off, idx_len = append_bytes(binary, b"".join(struct.pack("<H", i) for i in mesh.idx))
    alb_off, alb_len = append_bytes(binary, albedo_png)
    orm_off, orm_len = append_bytes(binary, orm_png)
    align4(binary)

    vcount = len(mesh.pos)
    doc = {
        "asset": {
            "version": "2.0",
            "generator": "GTCSA character attachment generator (tools/gen_character_attachments.py)",
            "copyright": "(CC0-1.0) GTCSA team",
        },
        "scene": 0,
        "scenes": [{"name": stem, "nodes": [0]}],
        "nodes": [{"name": stem, "mesh": 0}],
        "meshes": [{
            "name": f"{stem}_mesh",
            "primitives": [{
                "attributes": {"POSITION": 0, "NORMAL": 1, "TEXCOORD_0": 2},
                "indices": 3,
                "material": 0,
                "mode": 4,
            }],
        }],
        "materials": [{
            "name": f"{stem}_palette_pbr",
            "pbrMetallicRoughness": {
                "baseColorTexture": {"index": 0},
                "metallicRoughnessTexture": {"index": 1},
                "metallicFactor": 1.0,
                "roughnessFactor": 1.0,
            },
            "doubleSided": False,
            "extras": {"license": LICENSE, "author": AUTHOR, "notes": notes},
        }],
        "textures": [{"sampler": 0, "source": 0}, {"sampler": 0, "source": 1}],
        "samplers": [{"magFilter": 9729, "minFilter": 9987, "wrapS": 33071, "wrapT": 33071}],
        "images": [
            {"bufferView": 4, "mimeType": "image/png", "name": "albedo"},
            {"bufferView": 5, "mimeType": "image/png", "name": "orm"},
        ],
        "accessors": [
            {"bufferView": 0, "componentType": 5126, "count": vcount, "type": "VEC3",
             "min": bmin, "max": bmax},
            {"bufferView": 1, "componentType": 5126, "count": vcount, "type": "VEC3"},
            {"bufferView": 2, "componentType": 5126, "count": vcount, "type": "VEC2"},
            {"bufferView": 3, "componentType": 5123, "count": len(mesh.idx), "type": "SCALAR"},
        ],
        "bufferViews": [
            {"buffer": 0, "byteOffset": pos_off, "byteLength": pos_len, "target": 34962},
            {"buffer": 0, "byteOffset": nrm_off, "byteLength": nrm_len, "target": 34962},
            {"buffer": 0, "byteOffset": uv_off, "byteLength": uv_len, "target": 34962},
            {"buffer": 0, "byteOffset": idx_off, "byteLength": idx_len, "target": 34963},
            {"buffer": 0, "byteOffset": alb_off, "byteLength": alb_len},
            {"buffer": 0, "byteOffset": orm_off, "byteLength": orm_len},
        ],
        "buffers": [{"byteLength": len(binary)}],
        "extras": {
            "license": LICENSE,
            "author": AUTHOR,
            "label": label,
            "socketBone": socket,
            "socketName": "Head" if socket == BONE_HEAD else "Chest",
            "space": "bone-local metres, +Y up, character front +Z, origin at the socket bone",
            "targetRig": "CS3 17-bone AnimGraph rig (crates/GTCSA/src/character_rig.rs)",
            "paletteAtlas": "shared assets/characters/attachments/albedo.png (256x256, 16 tiles)",
            "triBudget": TRI_BUDGET,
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
        "id": stem,
        "label": label,
        "glb": None,  # filled by the caller with the repo-relative path
        "socket_bone": socket,
        "socket_name": "Head" if socket == BONE_HEAD else "Chest",
        "triangles": mesh.tris(),
        "vertices": vcount,
        "draw_calls": 1,
        "primitives": 1,
        "materials": 1,
        "glb_bytes": len(out),
        "bbox_m": [round(bmax[i] - bmin[i], 4) for i in range(3)],
        "min_y": bmin[1],
        "max_y": bmax[1],
        "license": LICENSE,
        "source": "procedural (tools/gen_character_attachments.py)",
        "notes": notes,
    }


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--out", default=os.path.join(ROOT, "assets", "characters", "attachments"))
    args = parser.parse_args()
    os.makedirs(args.out, exist_ok=True)

    albedo, orm = build_shared_atlas()
    albedo_png = albedo.to_png()
    orm_png = orm.to_png()
    for name, data in (("albedo.png", albedo_png), ("rough.png", orm_png)):
        with open(os.path.join(args.out, name), "wb") as handle:
            handle.write(data)

    items = []
    for stem, label, socket, _id, _kind, builder, notes in ATTACHMENTS:
        mesh = builder()
        path = os.path.join(args.out, f"{stem}.glb")
        entry = write_glb(path, mesh, stem, label, socket, albedo_png, orm_png, notes)
        entry["glb"] = os.path.relpath(path, ROOT).replace(os.sep, "/")
        items.append(entry)
        print(f"[attachments] {stem:20s} tris={entry['triangles']:4d} "
              f"verts={entry['vertices']:4d} bytes={entry['glb_bytes']:6d} "
              f"socket={'Head' if socket == BONE_HEAD else 'Chest'}")

    manifest = {
        "version": "v0.2.3",
        "generated_by": "tools/gen_character_attachments.py",
        "license": LICENSE,
        "author": AUTHOR,
        "atlas": {
            "size": [TEX, TEX],
            "tile_size": 64,
            "tiles": {
                "0": "skin", "1": "stubble", "2": "hair", "3": "eye",
                "4": "garment_main", "5": "garment_secondary", "6": "garment_accent",
                "7": "leather", "8": "chrome", "9": "dark_metal", "10": "neon_cyan",
                "11": "neon_magenta", "12": "canvas_fabric", "13": "trouser_denim",
                "14": "rubber", "15": "detail_trim",
            },
            "albedo": "albedo.png (sRGB, shared by every attachment)",
            "orm": "rough.png (linear, R=AO G=roughness B=metallic)",
        },
        "pipeline": {
            "space": "bone-local metres, +Y up, character front +Z, origin at the socket bone",
            "sockets": {"Head": BONE_HEAD, "Chest": BONE_CHEST},
            "height_scale": "runtime scales the socket by rig height_m / 1.80",
            "engine_load": "character_custom::attachments::AttachmentLibrary::load",
            "tri_budget": TRI_BUDGET,
        },
        "items": items,
    }
    manifest_path = os.path.join(args.out, "attachments_manifest.json")
    with open(manifest_path, "w", encoding="utf-8") as handle:
        json.dump(manifest, handle, indent=2)
        handle.write("\n")
    print(f"[attachments] wrote {os.path.relpath(manifest_path, ROOT)} "
          f"({len(items)} attachments, atlas {len(albedo_png) + len(orm_png)} bytes)")


if __name__ == "__main__":
    main()
