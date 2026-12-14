#!/usr/bin/env python3
"""Convert the v0.2.2 police vehicle sources into CS3 runtime GLBs.

Inputs (uploaded references, not committed - the manifest records their SHA-256):

  Police Car 8.obj  3ds Max OBJ export, 10 groups, 7 material slots, no MTL, no normals
  swat.obj          Blender 2.91 OBJ export of the uploaded "Bearcat" scene,
                    65 objects / 102 material slots, per-corner UVs + normals

Outputs (committed):

  assets/vehicles/police_car/police_car.glb   + albedo.png, rough.png
  assets/vehicles/bearcat/bearcat.glb         + albedo.png, rough.png
  assets/vehicles/vehicles_manifest.json

Runtime contract shared with the character/weapon pipeline:

  * glTF 2.0 binary, metres, +Y up, vehicle nose towards -Z (the engine's yaw=0
    forward, see `bots.rs`), origin on the ground under the vehicle centre so
    every tyre rests on y=0.
  * Meshes are split by material into one primitive per material (one draw call),
    so draw calls stay low and material slots stay identifiable.
  * Wheels are real nodes: `wheel_<fl|fr|rl|rr>` (steer pivot, rotate around +Y)
    with a `wheel_<..>_spin` child (rotate around +X) holding the tyre mesh.
    The mesh is authored around the hub so both rotations pivot correctly.
  * Light bar is its own node (`lightbar`) with `lightbar_blue` / `lightbar_red`
    emissive material slots; headlights and taillights are emissive slots on the
    body mesh.
  * Scene 0 = LOD0 (render), scene 1 = LOD1, scene 2 = collision proxy, so a
    renderer that only loads scene 0 never draws the proxy.

Materials are authored from a 256x256 palette atlas (16 solid PBR tiles) because
neither source ships a usable texture: the FBX references 18 textures by absolute
`C:\\Users\\...` paths with no embedded media, and the police OBJ has no MTL at all.
Every vertex samples its tile centre, so there is no atlas bleeding, and the same
PNGs are written next to the GLB for `PbrMaterial::from_dir_or_solid`.

Usage:
  python3 tools/build_vehicles.py --police-obj "Police Car 8.obj" --bearcat-obj swat.obj \
      --fbx swat.fbx --previews v0.2.2-vehicles-preview
  python3 tools/build_vehicles.py --check            # structural re-check only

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

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from fbx_probe import probe as fbx_probe  # noqa: E402

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
OUT_REL = os.path.join("assets", "vehicles")
MANIFEST_REL = os.path.join(OUT_REL, "vehicles_manifest.json")

TEX_SIZE = 256
TILE = 64
TILE_COLS = TEX_SIZE // TILE

# ---------------------------------------------------------------------------
# Palette: solid PBR tiles baked into one 256x256 atlas.
#   name -> (sRGB albedo, roughness, metallic)
# ---------------------------------------------------------------------------
TILES = {
    "black_paint":   ((20, 22, 26), 0.32, 0.55),
    "white_paint":   ((230, 230, 226), 0.30, 0.12),
    "trim_dark":     ((30, 32, 35), 0.62, 0.30),
    "glass":         ((11, 19, 25), 0.06, 0.05),
    "interior":      ((40, 39, 37), 0.80, 0.05),
    "tyre":          ((38, 37, 35), 0.90, 0.00),
    "chrome":        ((178, 184, 192), 0.22, 1.00),
    "armor_black":   ((30, 33, 36), 0.55, 0.45),
    "plate":         ((224, 221, 208), 0.45, 0.00),
    "rubber_trim":   ((34, 34, 36), 0.85, 0.00),
    "lens_head":     ((250, 246, 230), 0.12, 0.00),
    "lens_tail":     ((196, 26, 22), 0.18, 0.00),
    "lens_blue":     ((28, 74, 255), 0.16, 0.00),
    "lens_red":      ((255, 34, 30), 0.16, 0.00),
    "lens_amber":    ((255, 126, 20), 0.18, 0.00),
    "lens_white":    ((238, 240, 244), 0.16, 0.00),
}
TILE_ORDER = list(TILES)

# Emissive slots: material name -> (tile, emissive rgb, strength)
EMISSIVE = {
    "light_headlight": ("lens_head", (1.00, 0.94, 0.80), 3.0),
    "light_taillight": ("lens_tail", (1.00, 0.07, 0.05), 2.5),
    "lightbar_blue":   ("lens_blue", (0.06, 0.24, 1.00), 6.0),
    "lightbar_red":    ("lens_red", (1.00, 0.06, 0.05), 6.0),
    "light_aux":       ("lens_white", (0.95, 0.97, 1.00), 2.0),
}


def tile_uv(name):
    idx = TILE_ORDER.index(name)
    col = idx % TILE_COLS
    row = idx // TILE_COLS
    return ((col + 0.5) * TILE / TEX_SIZE, (row + 0.5) * TILE / TEX_SIZE)


def build_atlas():
    """Return (albedo RGBA bytes, ORM RGBA bytes) for the palette atlas."""
    alb = bytearray(TEX_SIZE * TEX_SIZE * 4)
    orm = bytearray(TEX_SIZE * TEX_SIZE * 4)
    for idx, name in enumerate(TILE_ORDER):
        rgb, rough, metal = TILES[name]
        col, row = idx % TILE_COLS, idx // TILE_COLS
        for y in range(TILE):
            for x in range(TILE):
                # subtle per-pixel grain so the tile is not a pure constant
                h = (x * 374761393 + y * 668265263 + idx * 2654435761) & 0xFFFFFFFF
                grain = (((h ^ (h >> 13)) * 1274126177) & 0xFF) / 255.0 - 0.5
                px = ((row * TILE + y) * TEX_SIZE + col * TILE + x) * 4
                for c in range(3):
                    v = rgb[c] + grain * 3.0
                    alb[px + c] = max(0, min(255, int(v)))
                alb[px + 3] = 255
                orm[px + 0] = 255
                orm[px + 1] = max(0, min(255, int(rough * 255 + grain * 4)))
                orm[px + 2] = max(0, min(255, int(metal * 255)))
                orm[px + 3] = 255
    return bytes(alb), bytes(orm)


# ---------------------------------------------------------------------------
# PNG
# ---------------------------------------------------------------------------
def png_encode(w, h, rgba, path=None):
    raw = bytearray()
    stride = w * 4
    for y in range(h):
        raw.append(0)
        raw += rgba[y * stride:(y + 1) * stride]

    def chunk(tag, data):
        return (struct.pack(">I", len(data)) + tag + data
                + struct.pack(">I", zlib.crc32(tag + data) & 0xFFFFFFFF))

    out = b"\x89PNG\r\n\x1a\n"
    out += chunk(b"IHDR", struct.pack(">IIBBBBB", w, h, 8, 6, 0, 0, 0))
    out += chunk(b"IDAT", zlib.compress(bytes(raw), 9))
    out += chunk(b"IEND", b"")
    if path:
        with open(path, "wb") as handle:
            handle.write(out)
    return out


def png_rgb(path, w, h, rgb):
    raw = bytearray()
    stride = w * 3
    for y in range(h):
        raw.append(0)
        raw += rgb[y * stride:(y + 1) * stride]

    def chunk(tag, data):
        return (struct.pack(">I", len(data)) + tag + data
                + struct.pack(">I", zlib.crc32(tag + data) & 0xFFFFFFFF))

    out = b"\x89PNG\r\n\x1a\n"
    out += chunk(b"IHDR", struct.pack(">IIBBBBB", w, h, 8, 2, 0, 0, 0))
    out += chunk(b"IDAT", zlib.compress(bytes(raw), 6))
    out += chunk(b"IEND", b"")
    with open(path, "wb") as handle:
        handle.write(out)


# ---------------------------------------------------------------------------
# Geometry helpers
# ---------------------------------------------------------------------------
def sub(a, b):
    return (a[0] - b[0], a[1] - b[1], a[2] - b[2])


def cross(a, b):
    return (a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0])


def dot(a, b):
    return a[0] * b[0] + a[1] * b[1] + a[2] * b[2]


def norm(v):
    l = math.sqrt(v[0] * v[0] + v[1] * v[1] + v[2] * v[2])
    if l < 1e-12:
        return (0.0, 0.0, 0.0)
    return (v[0] / l, v[1] / l, v[2] / l)


def face_normal(a, b, c):
    return norm(cross(sub(b, a), sub(c, a)))


def bounds(points):
    lo = [float("inf")] * 3
    hi = [float("-inf")] * 3
    for p in points:
        for k in range(3):
            if p[k] < lo[k]:
                lo[k] = p[k]
            if p[k] > hi[k]:
                hi[k] = p[k]
    return lo, hi


# ---------------------------------------------------------------------------
# OBJ reader
# ---------------------------------------------------------------------------
class ObjScene:
    """positions / uvs / normals plus parts holding (material, [corner ids])."""

    def __init__(self, path):
        self.path = path
        self.positions = []
        self.uvs = []
        self.normals = []
        self.parts = []
        self.order = []
        current = None
        material = None
        with open(path, errors="replace") as handle:
            for line in handle:
                if line.startswith("v "):
                    self.positions.append(tuple(float(v) for v in line.split()[1:4]))
                elif line.startswith("vt "):
                    parts = line.split()
                    self.uvs.append((float(parts[1]), float(parts[2]) if len(parts) > 2 else 0.0))
                elif line.startswith("vn "):
                    self.normals.append(tuple(float(v) for v in line.split()[1:4]))
                elif line.startswith("f "):
                    corners = []
                    for token in line.split()[1:]:
                        f = token.split("/")
                        pi = int(f[0])
                        pi = pi - 1 if pi > 0 else len(self.positions) + pi
                        ti = ni = -1
                        if len(f) > 1 and f[1]:
                            ti = int(f[1])
                            ti = ti - 1 if ti > 0 else len(self.uvs) + ti
                        if len(f) > 2 and f[2]:
                            ni = int(f[2])
                            ni = ni - 1 if ni > 0 else len(self.normals) + ni
                        corners.append((pi, ti, ni))
                    current["faces"].append((material, corners))
                elif line[:2] in ("o ", "g "):
                    name = line[2:].strip()
                    current = {"name": name, "faces": []}
                    self.parts.append(current)
                    self.order.append(name)
                elif line.startswith("usemtl"):
                    material = line[7:].strip()
        self.parts = [p for p in self.parts if p["faces"]]

    def triangles(self):
        """Yield (part name, material, three corner tuples)."""
        for part in self.parts:
            for material, corners in part["faces"]:
                for i in range(1, len(corners) - 1):
                    yield part["name"], material, (corners[0], corners[i], corners[i + 1])

    def part_bounds(self, name):
        pts = []
        for part in self.parts:
            if part["name"] != name:
                continue
            for _material, corners in part["faces"]:
                for ci in corners:
                    pts.append(self.positions[ci[0]])
        return bounds(pts)


def sha256_file(path):
    h = hashlib.sha256()
    with open(path, "rb") as handle:
        for block in iter(lambda: handle.read(1 << 20), b""):
            h.update(block)
    return h.hexdigest()


# ---------------------------------------------------------------------------
# Normal repair: consistent winding + crease-aware smooth normals
# ---------------------------------------------------------------------------
def orient_faces(triangles):
    """Make every shell's winding consistent, then point it outwards.

    The police OBJ mixes CW/CCW triangles inside the same shell (the exporter
    kept the modelling tool's per-face orientation), which shows up as random
    holes as soon as a renderer culls back faces.
    """
    n = len(triangles)
    edges = {}
    for fi, (_part, _mat, tri) in enumerate(triangles):
        for k in range(3):
            a, b = tri[k][0], tri[(k + 1) % 3][0]   # position indices only: a seam
            key = (a, b) if a < b else (b, a)       # split must not break the shell
            edges.setdefault(key, []).append(fi)
    adjacency = [[] for _ in range(n)]
    for fi_list in edges.values():
        if len(fi_list) == 2:
            f0, f1 = fi_list
            adjacency[f0].append(f1)
            adjacency[f1].append(f0)
    flip = [None] * n
    shells = []
    for seed in range(n):
        if flip[seed] is not None:
            continue
        flip[seed] = False
        shell = [seed]
        stack = [seed]
        while stack:
            fi = stack.pop()
            a, b, c = (ci[0] for ci in triangles[fi][2])
            own = {(a, b), (b, c), (c, a)}
            for other in adjacency[fi]:
                if flip[other] is not None:
                    continue
                x, y, z = (ci[0] for ci in triangles[other][2])
                other_edges = {(x, y), (y, z), (z, x)}
                shared = own & other_edges
                # a consistently wound neighbour traverses the shared edge the
                # other way round, so an identical direction means "flip it"
                flip[other] = not flip[fi] if shared else flip[fi]
                shell.append(other)
                stack.append(other)
        shells.append(shell)
    return flip, shells


def signed_volume(triangles, flip, shell, positions):
    vol = 0.0
    for fi in shell:
        tri = triangles[fi][2]
        a = positions[tri[0][0]]
        b = positions[tri[1][0]] if not flip[fi] else positions[tri[2][0]]
        c = positions[tri[2][0]] if not flip[fi] else positions[tri[1][0]]
        vol += dot(a, cross(b, c)) / 6.0
    return vol


def build_corner_normals(scene, triangles, flip):
    """Crease-aware per-corner normals for a source without normals."""
    weld = {}
    for pi, p in enumerate(scene.positions):
        key = (round(p[0], 4), round(p[1], 4), round(p[2], 4))
        weld.setdefault(key, len(weld))
    incident = {}
    fnormals = []
    for fi, (_part, _mat, tri) in enumerate(triangles):
        a = scene.positions[tri[0][0]]
        b = scene.positions[tri[1][0]]
        c = scene.positions[tri[2][0]]
        n = face_normal(a, b, c)
        if flip[fi]:
            n = (-n[0], -n[1], -n[2])
        fnormals.append(n)
        area = math.sqrt(dot(cross(sub(b, a), sub(c, a)), cross(sub(b, a), sub(c, a)))) * 0.5
        for ci in tri:
            p = scene.positions[ci[0]]
            incident.setdefault(weld[(round(p[0], 4), round(p[1], 4), round(p[2], 4))],
                               []).append((n, area))
    crease = math.cos(math.radians(38.0))
    corner_normals = []
    for _part, _mat, tri in triangles:
        out = []
        for ci in tri:
            p = scene.positions[ci[0]]
            faces = incident[weld[(round(p[0], 4), round(p[1], 4), round(p[2], 4))]]
            # the corner's own face normal is the reference; only blend faces
            # inside the crease angle so panel edges stay sharp
            own = None
            for n, _a in faces:
                own = n
                break
            acc = [0.0, 0.0, 0.0]
            for n, a in faces:
                if own is None or dot(n, own) >= crease:
                    acc[0] += n[0] * a
                    acc[1] += n[1] * a
                    acc[2] += n[2] * a
            out.append(norm(tuple(acc)) if acc != [0.0, 0.0, 0.0] else (0.0, 1.0, 0.0))
        corner_normals.append(out)
    return corner_normals, fnormals


# ---------------------------------------------------------------------------
# Mesh assembly
# ---------------------------------------------------------------------------
class MeshBuilder:
    """Collects corners keyed by (position, normal, tile) into one primitive set."""

    def __init__(self):
        self.slots = {}      # material name -> {key: index}
        self.attr = {}       # material name -> dict of arrays
        self.order = []

    def add_triangle(self, material, corners):
        """corners: list of (position xyz, normal xyz); degenerate faces are dropped."""
        bucket = self.slots.get(material)
        if bucket is None:
            bucket = {}
            self.slots[material] = bucket
            self.attr[material] = {"pos": [], "nrm": [], "idx": []}
            self.order.append(material)
        data = self.attr[material]
        added = []
        for pos, nrm in corners:
            key = (round(pos[0], 4), round(pos[1], 4), round(pos[2], 4),
                   round(nrm[0], 3), round(nrm[1], 3), round(nrm[2], 3))
            idx = bucket.get(key)
            if idx is None:
                idx = len(data["pos"])
                bucket[key] = idx
                data["pos"].append(pos)
                data["nrm"].append(nrm)
            added.append(idx)
        if len(set(added)) < 3:          # collapsed by the weld
            return
        data["idx"].extend(added)

    def uv_for(self, material):
        tile = EMISSIVE[material][0] if material in EMISSIVE else material
        return tile_uv(tile)


def decimate(prims, cell):
    """Vertex-clustering LOD: snap corners to a grid, drop collapsed triangles."""
    groups = {}
    remap = {}
    rep = {}
    for material, data in prims.items():
        out_pos = []
        out_nrm = []
        out_idx = []
        index_of = {}
        for i in range(0, len(data["idx"]), 3):
            tri = data["idx"][i:i + 3]
            if len(tri) < 3:
                break
            cell_ids = []
            for vi in tri:
                p = data["pos"][vi]
                key = (round(p[0] / cell), round(p[1] / cell), round(p[2] / cell))
                gid = remap.get(key)
                if gid is None:
                    gid = len(rep)
                    remap[key] = gid
                    rep[gid] = [p[0], p[1], p[2], 0.0, 0.0, 0.0, 0]
                rep[gid][3] += data["nrm"][vi][0]
                rep[gid][4] += data["nrm"][vi][1]
                rep[gid][5] += data["nrm"][vi][2]
                rep[gid][6] += 1
                cell_ids.append(gid)
            if len(set(cell_ids)) < 3:
                continue
            ids = []
            for gid in cell_ids:
                local = index_of.get(gid)
                if local is None:
                    r = rep[gid]
                    local = len(out_pos)
                    index_of[gid] = local
                    out_pos.append((r[0], r[1], r[2]))
                    out_nrm.append(norm((r[3], r[4], r[5])))
                ids.append(local)
            if len(set(ids)) < 3:
                continue
            out_idx.extend(ids)
        if out_idx:
            groups[material] = {"pos": out_pos, "nrm": out_nrm, "idx": out_idx}
    return groups


# ---------------------------------------------------------------------------
# GLB writer
# ---------------------------------------------------------------------------
class Glb:
    def __init__(self, generator):
        self.bin = bytearray()
        self.doc = {
            "asset": {"version": "2.0", "generator": generator},
            "extensionsUsed": ["KHR_materials_emissive_strength"],
            "scene": 0,
            "scenes": [],
            "nodes": [],
            "meshes": [],
            "materials": [],
            "accessors": [],
            "bufferViews": [],
            "buffers": [],
            "images": [],
            "samplers": [],
            "textures": [],
        }

    def view(self, payload, target=None):
        while len(self.bin) % 4:
            self.bin.append(0)
        offset = len(self.bin)
        self.bin += payload
        entry = {"buffer": 0, "byteOffset": offset, "byteLength": len(payload)}
        if target:
            entry["target"] = target
        self.doc["bufferViews"].append(entry)
        return len(self.doc["bufferViews"]) - 1

    def accessor(self, view, component_type, count, type_name, minmax=None):
        entry = {"bufferView": view, "componentType": component_type,
                 "count": count, "type": type_name}
        if minmax:
            entry["min"], entry["max"] = minmax
        self.doc["accessors"].append(entry)
        return len(self.doc["accessors"]) - 1

    def add_image(self, png_bytes, name):
        view = self.view(png_bytes)
        self.doc["images"].append({"name": name, "mimeType": "image/png", "bufferView": view})
        return len(self.doc["images"]) - 1

    def add_sampler(self, min_filter=9987, mag_filter=9729, wrap=33071):
        self.doc["samplers"].append({"magFilter": mag_filter, "minFilter": min_filter,
                                     "wrapS": wrap, "wrapT": wrap})
        return len(self.doc["samplers"]) - 1

    def add_texture(self, image, sampler):
        self.doc["textures"].append({"sampler": sampler, "source": image})
        return len(self.doc["textures"]) - 1

    def mesh(self, name, prims, uv_for, material_of):
        gltf_prims = []
        for material in sorted(prims):
            data = prims[material]
            if not data["idx"]:
                continue
            pos = data["pos"]
            lo, hi = bounds(pos)
            pos_bytes = b"".join(struct.pack("<3f", *p) for p in pos)
            nrm_bytes = b"".join(struct.pack("<3f", *n) for n in data["nrm"])
            idx_bytes = struct.pack("<%dI" % len(data["idx"]), *data["idx"])
            # min/max must match the float32 payload exactly, so round-trip first
            f32 = lambda v: struct.unpack("<f", struct.pack("<f", v))[0]
            a_pos = self.accessor(self.view(pos_bytes, 34962), 5126, len(pos), "VEC3",
                                  ([f32(v) for v in lo], [f32(v) for v in hi]))
            nrm_view = self.view(nrm_bytes, 34962)
            idx_view = self.view(idx_bytes, 34963)
            material_id = material_of(material)
            attributes = {"POSITION": a_pos,
                          "NORMAL": self.accessor(nrm_view, 5126, len(pos), "VEC3")}
            if material_id is not None:
                uv = uv_for(material)
                uv_bytes = b"".join(struct.pack("<2f", *uv) for _ in pos)
                attributes["TEXCOORD_0"] = self.accessor(self.view(uv_bytes, 34962), 5126,
                                                         len(pos), "VEC2")
            prim = {"attributes": attributes,
                    "indices": self.accessor(idx_view, 5125, len(data["idx"]), "SCALAR")}
            if material_id is not None:
                prim["material"] = material_id
            gltf_prims.append(prim)
        self.doc["meshes"].append({"name": name, "primitives": gltf_prims})
        return len(self.doc["meshes"]) - 1

    def node(self, name, mesh=None, translation=None, rotation=None, children=None, extras=None):
        entry = {"name": name}
        if mesh is not None:
            entry["mesh"] = mesh
        if translation:
            entry["translation"] = [round(v, 5) for v in translation]
        if rotation:
            entry["rotation"] = [round(v, 6) for v in rotation]
        if children:
            entry["children"] = children
        if extras:
            entry["extras"] = extras
        self.doc["nodes"].append(entry)
        return len(self.doc["nodes"]) - 1

    def finalize(self, path):
        while len(self.bin) % 4:
            self.bin.append(0)
        self.doc["buffers"] = [{"byteLength": len(self.bin)}]
        json_bytes = json.dumps(self.doc, separators=(",", ":")).encode("utf-8")
        while len(json_bytes) % 4:
            json_bytes += b" "
        header = struct.pack("<III", 0x46546C67, 2, 12 + 8 + len(json_bytes) + 8 + len(self.bin))
        with open(path, "wb") as handle:
            handle.write(header)
            handle.write(struct.pack("<II", len(json_bytes), 0x4E4F534A))
            handle.write(json_bytes)
            handle.write(struct.pack("<II", len(self.bin), 0x004E4942))
            handle.write(bytes(self.bin))


def material_entries(albedo_tex, orm_tex):
    mats = []
    names = []
    for name in TILE_ORDER:
        tile = name
        rough = TILES[tile][1]
        metal = TILES[tile][2]
        mats.append({
            "name": tile,
            "doubleSided": True,
            "pbrMetallicRoughness": {
                "baseColorTexture": {"index": albedo_tex},
                "metallicRoughnessTexture": {"index": orm_tex},
                "baseColorFactor": [1.0, 1.0, 1.0, 1.0],
                "metallicFactor": 1.0,
                "roughnessFactor": 1.0,
            },
            "extras": {"roughness": rough, "metallic": metal},
        })
        names.append(tile)
    for name, (tile, emissive, strength) in EMISSIVE.items():
        mats.append({
            "name": name,
            "doubleSided": True,
            "pbrMetallicRoughness": {
                "baseColorTexture": {"index": albedo_tex},
                "metallicRoughnessTexture": {"index": orm_tex},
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
# Vehicle plans
# ---------------------------------------------------------------------------
POLICE_TIRE_UNITS = None  # measured at build time


def classify_police(part, material, c):
    """Police sedan: black body / white doors, chrome push bar, roof light bar."""
    if part.startswith("Wheel"):
        return "tyre"
    if part == "Steer":
        return "interior"
    if material == "Textures_wheel":
        return "tyre"
    if material == "Glass":
        return "glass"
    if material == "Texture_inside":
        return "interior"
    if material == "Glass_Light":
        if c[1] > 40.0:                       # roof light-bar lenses
            return "lightbar_red" if c[0] > 0 else "lightbar_blue"
        if c[2] > 50.0:                       # front corner lenses
            return "light_headlight"
        if c[2] < -55.0:                      # rear light panel
            return "light_taillight"
        return "glass"
    if material == "Texture_lights_on":
        if c[1] > 40.0:                       # light-bar housing
            return "lightbar_red" if c[0] > 0 else "lightbar_blue"
        if c[2] > 55.0:                       # push bar / grille guard
            return "chrome"
        return "trim_dark"
    if part.startswith("Door"):
        return "white_paint"
    return "black_paint"


def classify_bearcat(part, material, c):
    """Bearcat: matte black armour, chrome push bumper, roof riot light bar."""
    if part.startswith("wheel"):
        return "tyre"
    if part.startswith("siren_glass") or part.startswith("arch_glass"):
        return "glass"
    if part.startswith("siren") or part.startswith("beacon"):
        return "lightbar_red" if c[0] < 0 else "lightbar_blue"
    if part.startswith("headlight") or material in ("left_front_light", "right_front_light"):
        return "light_headlight"
    if part.startswith("taillight") or part.startswith("brakelight") or \
            material in ("left_rear_light", "right_rear_light", "breaklight_l", "breaklight_r"):
        return "light_taillight"
    if part.startswith("reversinglight") or material.startswith("revlight"):
        return "light_aux"
    if part.startswith("indicator") or material.startswith("indicator"):
        return "light_taillight"
    if part.startswith("extralight"):
        return "light_aux"
    if part.startswith("window") or part == "windscreen" or material.startswith("window"):
        return "glass"
    if part in ("bumper_f",) or material in ("misc_rb.0", "misc_rc.0"):
        return "chrome"
    if material in ("interior", "dials.0") or part == "steeringwheel":
        return "interior"
    if part == "Antenna":
        return "trim_dark"
    if material == "beacon.0":
        return "lightbar_red" if c[0] < 0 else "lightbar_blue"
    return "armor_black"


PLANS = {
    "police_car": {
        "title": "Police patrol sedan",
        "classify": classify_police,
        "wheels": {"wheel_fl": "Wheel_FL", "wheel_fr": "Wheel_FR",
                   "wheel_rl": "Wheel_BL", "wheel_rr": "Wheel_BR"},
        "wheel_mesh_source": {"front": "wheel_fl", "rear": "wheel_rl"},
        "lightbar_materials": {"lightbar_blue", "lightbar_red"},
        "rotate_y": 180.0,
        "target_tire_diameter": 0.68,
        "tire_part": "Wheel_FL",
        "lod_cell": 0.09,
        "livery": {"parts": ["Door_FL", "Door_FR", "Door_BL", "Door_BR"], "side_ratio": 0.70},
        "notes": "4-door patrol sedan, black body with white doors, roof light bar, push bar",
    },
    "bearcat": {
        "title": "Bearcat armoured tactical vehicle",
        "classify": classify_bearcat,
        "wheels": {"wheel_fl": "wheel_lf", "wheel_fr": "wheel_lf.001",
                   "wheel_rl": "wheel_lr", "wheel_rr": "wheel_lr.001"},
        "wheel_mesh_source": {"front": "wheel_fl", "rear": "wheel_rl"},
        "lightbar_materials": {"lightbar_blue", "lightbar_red"},
        "rotate_y": 0.0,
        "target_tire_diameter": None,
        "tire_part": "wheel_lf",
        "lod_cell": 0.085,
        "notes": "armoured tactical truck, matte black armour, roof riot light bar, push bumper",
    },
}


def rotate_y(p, deg):
    if deg == 0.0:
        return p
    a = math.radians(deg)
    c, s = math.cos(a), math.sin(a)
    return (p[0] * c + p[2] * s, p[1], -p[0] * s + p[2] * c)


def build_vehicle(name, scene, plan, preview_dir, glb_path, tex_paths):
    stats = {}
    triangles = list(scene.triangles())
    has_normals = bool(scene.normals) and all(t[2][k][2] >= 0 for t in triangles[:200] for k in range(3))

    if has_normals:
        corner_normals = None
        flip = None
    else:
        flip, shells = orient_faces(triangles)
        # flip each closed shell that ended up inside-out
        for shell in shells:
            if len(shell) < 4:
                continue
            if signed_volume(triangles, flip, shell, scene.positions) < 0.0:
                for fi in shell:
                    flip[fi] = not flip[fi]
        corner_normals, _fnormals = build_corner_normals(scene, triangles, flip)
        stats["winding_fixed"] = sum(1 for f in flip if f)

    # ---- scale / ground / centre -----------------------------------------
    if plan["target_tire_diameter"]:
        lo, hi = scene.part_bounds(plan["tire_part"])
        src_dia = hi[1] - lo[1]
        scale = plan["target_tire_diameter"] / src_dia
        stats["source_tire_diameter"] = round(src_dia, 4)
    else:
        scale = 1.0

    def xform(p):
        return rotate_y((p[0] * scale, p[1] * scale, p[2] * scale), plan["rotate_y"])

    wheel_bounds = {}
    for node_name, part_name in plan["wheels"].items():
        pts = [xform(scene.positions[ci[0]])
               for part in scene.parts if part["name"] == part_name
               for _m, corners in part["faces"] for ci in corners]
        wheel_bounds[node_name] = bounds(pts)

    ground = min(wheel_bounds[n][0][1] for n in wheel_bounds)
    all_pts = []
    for part in scene.parts:
        for _m, corners in part["faces"]:
            for ci in corners:
                all_pts.append(xform(scene.positions[ci[0]]))
    lo, hi = bounds(all_pts)
    off = (-(lo[0] + hi[0]) * 0.5, -ground, -(lo[2] + hi[2]) * 0.5)

    def place(p):
        q = xform(p)
        return (q[0] + off[0], q[1] + off[1], q[2] + off[2])

    def place_dir(n):
        return norm(rotate_y(n, plan["rotate_y"]))

    # ---- classify --------------------------------------------------------
    body = MeshBuilder()
    lightbar = MeshBuilder()
    wheel_tris = {n: [] for n in plan["wheels"]}
    counts = {"palette": 0, "lightbar": 0, "wheels": 0}
    part_to_node = {v: k for k, v in plan["wheels"].items()}

    # Optional livery band: the source keeps the outer door skin inside the body
    # shell, so the door groups alone are not enough - paint the side band that
    # the door groups occupy instead.
    livery = plan.get("livery")
    livery_box = None
    if livery:
        door_pts = [place(scene.positions[ci[0]])
                    for part in scene.parts if part["name"] in livery["parts"]
                    for _m, corners in part["faces"] for ci in corners]
        dlo, dhi = bounds(door_pts)
        half_width = max(abs(p[0]) for p in all_pts)
        livery_box = (dlo, dhi, half_width * livery["side_ratio"])

    records = []       # (target, material key, [(pos, normal), ...])
    for ti, (part, material, corners) in enumerate(triangles):
        pts = [scene.positions[ci[0]] for ci in corners]
        if len(set((round(p[0], 4), round(p[1], 4), round(p[2], 4)) for p in pts)) < 3:
            continue
        centroid = (sum(p[0] for p in pts) / 3.0, sum(p[1] for p in pts) / 3.0,
                    sum(p[2] for p in pts) / 3.0)
        key = plan["classify"](part, material, centroid)
        if has_normals:
            fallback = face_normal(pts[0], pts[1], pts[2])
            nrm = []
            for ci in corners:
                n = norm(scene.normals[ci[2]]) if ci[2] >= 0 else (0.0, 0.0, 0.0)
                if n == (0.0, 0.0, 0.0):     # the source ships a few zero normals
                    n = fallback
                nrm.append(place_dir(n))
        else:
            nrm = [place_dir(n) for n in corner_normals[ti]]
        pos = [place(p) for p in pts]
        if livery_box and key in ("black_paint", "interior"):
            dlo, dhi, side = livery_box
            cx = sum(p[0] for p in pos) / 3.0
            cy = sum(p[1] for p in pos) / 3.0
            cz = sum(p[2] for p in pos) / 3.0
            if abs(cx) > side and dlo[1] <= cy <= dhi[1] and dlo[2] <= cz <= dhi[2]:
                key = "white_paint"
        target = "wheel" if part in part_to_node else \
            "lightbar" if key in plan["lightbar_materials"] else "body"
        records.append((target, part, key, list(zip(pos, nrm))))

    # Lamp lenses are modelled as boxes inset behind the fascia in both sources,
    # so with solid palette materials they would never be visible. Slide each
    # lens along the vehicle axis until it is just proud of the local body skin.
    def protrude_lenses(records, body_pts, axis=2, step=0.012, reach=0.16):
        lens_points = [(x, y, z) for tgt, _p, key, cs in records if key.startswith("light_")
                       for (x, y, z), _n in cs]
        if not lens_points:
            return records
        out = []
        for tgt, part, key, cs in records:
            out.append((tgt, part, key, cs))
        for slot in ("light_headlight", "light_taillight", "light_aux"):
            sel = [i for i, (tgt, part, key, cs) in enumerate(records)
                   if key == slot and tgt == "body"]
            if not sel:
                continue
            pts = [p for i in sel for p, _n in records[i][3]]
            lo, hi = bounds(pts)
            direction = -1.0 if (lo[axis] + hi[axis]) * 0.5 < 0.0 else 1.0
            others = [x for x in (0, 1) if x != axis]
            near = [p[axis] for p in body_pts
                    if all(lo[others[k]] - reach <= p[others[k]] <= hi[others[k]] + reach
                           for k in range(2))]
            if not near:
                continue
            skin = max(near) if direction > 0 else min(near)
            outer = max(pts, key=lambda p: p[axis] * direction)[axis]
            shift = (skin + step * direction) - outer
            # never drag a lamp more than a lamp bezel away from where it was
            # modelled, otherwise it detaches from the body
            shift = max(-0.16, min(0.16, shift))
            if abs(shift) < 1e-4:
                continue
            updated = []
            for tgt, part, key, cs in records:
                updated.append((tgt, part, key, cs))
            for i in sel:
                tgt, part, key, cs = records[i]
                moved = [((p[0] + (shift if axis == 0 else 0.0),
                           p[1] + (shift if axis == 1 else 0.0),
                           p[2] + (shift if axis == 2 else 0.0)), n) for p, n in cs]
                updated[i] = (tgt, part, key, moved)
            records = updated
        return records

    records = protrude_lenses(records, all_pts)
    for target, _part, key, cs in records:
        if target == "wheel":
            part = _part
            wheel_tris[part_to_node[part]].append((key, cs))
            counts["wheels"] += 1
        elif target == "lightbar":
            lightbar.add_triangle(key, cs)
            counts["lightbar"] += 1
        else:
            body.add_triangle(key, cs)
            counts["palette"] += 1

    # ---- wheel pivots, shape de-duplication ------------------------------
    # One tyre mesh per axle is authored from the left-hand part and instanced on
    # the right-hand node with a 180 deg Y node rotation (the sources ship the
    # right-hand wheels as copies of the left ones, so nothing is lost).
    def position_signature(key_tris):
        digest = hashlib.sha1()
        pts = sorted(tuple(round(v, 3) for v in pos)
                     for _k, cs in key_tris for pos, _n in cs)
        digest.update(repr(pts).encode())
        return digest.hexdigest()

    wheel_hubs = {}
    for node_name in ("wheel_fl", "wheel_fr", "wheel_rl", "wheel_rr"):
        tris = wheel_tris[node_name]
        lo, hi = bounds([p for _k, cs in tris for p, _n in cs])
        wheel_hubs[node_name] = ((lo[0] + hi[0]) * 0.5, (lo[1] + hi[1]) * 0.5,
                                 (lo[2] + hi[2]) * 0.5)

    shapes = {}          # signature -> MeshBuilder
    shape_order = []
    group_shape = {}     # front/rear -> signature
    wheel_shape = {}
    wheel_rotated = {}
    wheel_meshes = {}

    def wheel_group(node_name):
        return "front" if node_name in ("wheel_fl", "wheel_fr") else "rear"

    for group, source_node in plan["wheel_mesh_source"].items():
        hub = wheel_hubs[source_node]
        recentred = [(key, [(sub(p, hub), n) for p, n in cs])
                     for key, cs in wheel_tris[source_node]]
        sig = position_signature(recentred)
        if sig not in shapes:
            builder = MeshBuilder()
            for key, cs in recentred:
                builder.add_triangle(key, cs)
            shapes[sig] = builder
            shape_order.append(sig)
        group_shape[group] = sig
    for node_name in ("wheel_fl", "wheel_fr", "wheel_rl", "wheel_rr"):
        sig = group_shape[wheel_group(node_name)]
        wheel_shape[node_name] = sig
        wheel_rotated[node_name] = node_name in ("wheel_fr", "wheel_rr")
        wheel_meshes[node_name] = shapes[sig]

    # ---- glTF assembly ---------------------------------------------------
    albedo, orm = build_atlas()
    albedo_png = png_encode(TEX_SIZE, TEX_SIZE, albedo)
    orm_png = png_encode(TEX_SIZE, TEX_SIZE, orm)
    png_encode(TEX_SIZE, TEX_SIZE, albedo, tex_paths["albedo"])
    png_encode(TEX_SIZE, TEX_SIZE, orm, tex_paths["rough"])

    glb = Glb("GTCSA tools/build_vehicles.py")
    img_a = glb.add_image(albedo_png, f"{name}_albedo")
    img_r = glb.add_image(orm_png, f"{name}_orm")
    smp = glb.add_sampler()
    tex_a = glb.add_texture(img_a, smp)
    tex_r = glb.add_texture(img_r, smp)
    mats, _mat_names = material_entries(tex_a, tex_r)
    mat_def = {m["name"]: m for m in mats}
    mat_index = {}

    def material_of(key):
        """Allocate material slots on demand so the GLB carries no dead entries."""
        if key not in mat_index:
            mat_index[key] = len(glb.doc["materials"])
            glb.doc["materials"].append(mat_def[key])
        return mat_index[key]

    def uv_of(key):
        return tile_uv(EMISSIVE[key][0] if key in EMISSIVE else key)

    lod0 = {}
    lod0["body"] = glb.mesh(f"{name}_body", body.attr, uv_of, material_of)
    lod0["lightbar"] = glb.mesh(f"{name}_lightbar", lightbar.attr, uv_of, material_of) if lightbar.attr else None
    shape_meshes = {}
    for i, sig in enumerate(shape_order):
        shape_meshes[sig] = glb.mesh(f"{name}_wheel_{i}", shapes[sig].attr, uv_of, material_of)

    # LOD1
    lod_cell = plan["lod_cell"]
    lod1_body = decimate(body.attr, lod_cell)
    lod1_bar = decimate(lightbar.attr, lod_cell) if lightbar.attr else {}
    lod1_wheels = {}
    for sig in shape_order:
        lod1_wheels[sig] = decimate(shapes[sig].attr, lod_cell * 0.6)
    lod1 = {}
    lod1["body"] = glb.mesh(f"{name}_body_lod1", lod1_body, uv_of, material_of)
    lod1["lightbar"] = glb.mesh(f"{name}_lightbar_lod1", lod1_bar, uv_of, material_of) if lod1_bar else None
    lod1_shape_meshes = {}
    for i, sig in enumerate(shape_order):
        lod1_shape_meshes[sig] = glb.mesh(f"{name}_wheel_lod1_{i}", lod1_wheels[sig], uv_of, material_of)

    # collision proxy
    body_pts = [p for material in body.attr for p in body.attr[material]["pos"]]
    box_lo, box_hi = percentile_bounds(body_pts, 0.04)
    box_lo[1] = 0.0                        # the proxy has to start at the ground
    heights = sorted(p[1] for p in body_pts)
    box_hi[1] = heights[int(len(heights) * 0.96)]   # skip the antenna whip

    def scene_graph(prefix, meshes):
        children = []
        children.append(glb.node(f"{prefix}body", mesh=meshes["body"]))
        if meshes["lightbar"] is not None:
            children.append(glb.node(f"{prefix}lightbar", mesh=meshes["lightbar"]))
        for node_name in ("wheel_fl", "wheel_fr", "wheel_rl", "wheel_rr"):
            hub = wheel_hubs[node_name]
            mesh = meshes["wheels"][wheel_shape[node_name]]
            rot = [0.0, 1.0, 0.0, 0.0] if wheel_rotated[node_name] else None
            spin = glb.node(f"{prefix}{node_name}_spin", mesh=mesh,
                            extras={"axis": "x", "role": "spin"})
            children.append(glb.node(f"{prefix}{node_name}", translation=hub, rotation=rot,
                                     children=[spin],
                                     extras={"axis": "y", "role": "steer"}))
        return children

    lod0_meshes = {"body": lod0["body"], "lightbar": lod0["lightbar"],
                   "wheels": {sig: shape_meshes[sig] for sig in shape_meshes}}
    lod1_meshes = {"body": lod1["body"], "lightbar": lod1["lightbar"],
                   "wheels": {sig: lod1_shape_meshes[sig] for sig in lod1_shape_meshes}}

    root0 = glb.node(f"{name}_lod0", children=scene_graph("", lod0_meshes),
                     extras={"facing": "-Z", "units": "m"})
    root1 = glb.node(f"{name}_lod1", children=scene_graph("lod1_", lod1_meshes))
    collision_mesh = build_box_mesh(glb, box_lo, box_hi, f"{name}_collision")
    collision_node = glb.node(f"{name}_collision", mesh=collision_mesh)

    glb.doc["scenes"] = [
        {"name": f"{name}_lod0", "nodes": [root0]},
        {"name": f"{name}_lod1", "nodes": [root1]},
        {"name": f"{name}_collision", "nodes": [collision_node]},
    ]
    glb.finalize(glb_path)

    # ---- stats -----------------------------------------------------------
    def prim_stats(prims):
        verts = sum(len(p["pos"]) for p in prims.values())
        tris = sum(len(p["idx"]) // 3 for p in prims.values())
        return verts, tris

    body_v, body_t = prim_stats(body.attr)
    bar_v, bar_t = prim_stats(lightbar.attr)
    wheel_v = wheel_t = 0
    for node_name in wheel_tris:
        v, t = prim_stats(wheel_meshes[node_name].attr)
        wheel_v += v
        wheel_t += t
    lod_body_v, lod_body_t = prim_stats(lod1_body)
    lod_bar_v, lod_bar_t = prim_stats(lod1_bar)
    lod_wheel_v = lod_wheel_t = 0
    for node_name in wheel_tris:
        sig = wheel_shape[node_name]
        v, t = prim_stats(lod1_wheels[sig])
        lod_wheel_v += v
        lod_wheel_t += t

    wheel_prims = sum(len(shapes[wheel_shape[n]].attr)
                      for n in ("wheel_fl", "wheel_fr", "wheel_rl", "wheel_rr"))
    draw_calls = len(body.attr) + (len(lightbar.attr) if lightbar.attr else 0) + wheel_prims

    stats.update({
        "name": name,
        "title": plan["title"],
        "notes": plan["notes"],
        "glb": os.path.relpath(glb_path, ROOT).replace(os.sep, "/"),
        "glb_bytes": os.path.getsize(glb_path),
        "scale_from_source": round(scale, 6),
        "rotate_y_deg": plan["rotate_y"],
        "vertices": body_v + bar_v + wheel_v,
        "triangles": body_t + bar_t + wheel_t,
        "draw_calls": draw_calls,
        "materials": len(glb.doc["materials"]),
        "textures": len(glb.doc["textures"]),
        "primitives_by_mesh": {
            "body": sorted(body.attr),
            "lightbar": sorted(lightbar.attr),
            "wheels": {str(i): sorted(shapes[sig].attr) for i, sig in enumerate(shape_order)},
        },
        "lod0": {"vertices": body_v + bar_v + wheel_v,
                 "triangles": body_t + bar_t + wheel_t,
                 "draw_calls": draw_calls},
        "lod1": {"vertices": lod_body_v + lod_bar_v + lod_wheel_v,
                 "triangles": lod_body_t + lod_bar_t + lod_wheel_t,
                 "draw_calls": draw_calls,
                 "cell_m": lod_cell},
        "collision": {
            "kind": "axis_aligned_box",
            "min": [round(v, 4) for v in box_lo],
            "max": [round(v, 4) for v in box_hi],
            "size": [round(box_hi[k] - box_lo[k], 4) for k in range(3)],
            "triangles": 12,
            "scene": 2,
        },
        "wheel_nodes": {n: {"hub": [round(v, 4) for v in wheel_hubs[n]],
                            "steer_axis": "y", "spin_axis": "x",
                            "mesh": str(shape_order.index(wheel_shape[n])),
                            "node_rotation_y180": wheel_rotated[n]}
                        for n in ("wheel_fl", "wheel_fr", "wheel_rl", "wheel_rr")},
        "winding_fixed": stats.get("winding_fixed", 0),
        "atlas": {"albedo": os.path.relpath(tex_paths["albedo"], ROOT).replace(os.sep, "/"),
                  "orm": os.path.relpath(tex_paths["rough"], ROOT).replace(os.sep, "/"),
                  "size": TEX_SIZE},
        "dimensions": None,
    })

    # dimensions from the collision-free LOD0 bounds
    dim_lo, dim_hi = bounds(body_pts)
    stats["dimensions"] = {
        "length_m": round(dim_hi[2] - dim_lo[2], 3),
        "width_m": round(dim_hi[0] - dim_lo[0], 3),
        "height_m": round(dim_hi[1] - dim_lo[1], 3),
        "ground_y": round(min(wheel_hubs[n][1] - (wheel_bounds[n][1][1] - wheel_bounds[n][0][1]) * 0.5
                              for n in wheel_hubs), 4),
    }
    axles = [wheel_hubs["wheel_fl"], wheel_hubs["wheel_rl"]]
    stats["dimensions"]["wheelbase_m"] = round(abs(axles[0][2] - axles[1][2]), 3)
    stats["dimensions"]["track_m"] = round(abs(wheel_hubs["wheel_fl"][0] - wheel_hubs["wheel_fr"][0]), 3)
    stats["dimensions"]["tyre_diameter_m"] = round(
        wheel_bounds["wheel_fl"][1][1] - wheel_bounds["wheel_fl"][0][1], 3)
    stats["_preview"] = {"body": body.attr, "lightbar": lightbar.attr,
                         "wheels": {n: (wheel_meshes[n].attr, wheel_hubs[n]) for n in wheel_meshes},
                         "lod1": {"body": lod1_body, "lightbar": lod1_bar,
                                  "wheels": lod1_wheels},
                         "shapes": dict(wheel_shape)}
    return stats


def percentile_bounds(points, pct):
    """Robust bounds that ignore thin outliers (antennas, mirror tips)."""
    out = []
    for axis in range(3):
        vals = sorted(p[axis] for p in points)
        k = int(len(vals) * pct)
        out.append((vals[min(k, len(vals) - 1)], vals[max(0, len(vals) - 1 - k)]))
    return [o[0] for o in out], [o[1] for o in out]


def build_box_mesh(glb, lo, hi, name):
    x0, y0, z0 = lo
    x1, y1, z1 = hi
    corners = [(x0, y0, z0), (x1, y0, z0), (x1, y1, z0), (x0, y1, z0),
               (x0, y0, z1), (x1, y0, z1), (x1, y1, z1), (x0, y1, z1)]
    faces = [(0, 3, 2), (0, 2, 1),      # -Z
             (4, 5, 6), (4, 6, 7),      # +Z
             (0, 1, 5), (0, 5, 4),      # -Y
             (3, 7, 6), (3, 6, 2),      # +Y
             (0, 4, 7), (0, 7, 3),      # -X
             (1, 2, 6), (1, 6, 5)]      # +X
    prims = {"collision": {"pos": [], "nrm": [], "idx": []}}
    data = prims["collision"]
    for face in faces:
        a, b, c = (corners[i] for i in face)
        n = face_normal(a, b, c)
        base = len(data["pos"])
        for p in (a, b, c):
            data["pos"].append(p)
            data["nrm"].append(n)
        data["idx"].extend([base, base + 1, base + 2])
    return glb.mesh(name, prims, lambda _k: (0.5, 0.5), lambda _k: None)


# ---------------------------------------------------------------------------
# CPU previews (z-buffered flat shading, no GPU needed)
# ---------------------------------------------------------------------------
def preview_colors():
    colors = {}
    for name, (rgb, _r, _m) in TILES.items():
        colors[name] = rgb
    for name, (tile, emissive, strength) in EMISSIVE.items():
        rgb = TILES[tile][0]
        colors[name] = tuple(min(255, int(max(rgb[c], emissive[c] * 255 * 0.72))) for c in range(3))
    return colors


def render_view(path, triangles, colors, yaw_deg, pitch_deg, center, radius,
                width=960, height=640, fov=30.0):
    px = bytearray(width * height * 3)
    zbuf = [1e30] * (width * height)
    for y in range(height):
        t = y / (height - 1)
        r, g, b = int(16 + 22 * t), int(18 + 26 * t), int(24 + 34 * t)
        for x in range(width):
            i = (y * width + x) * 3
            px[i], px[i + 1], px[i + 2] = r, g, b
    yaw = math.radians(yaw_deg)
    pitch = math.radians(pitch_deg)
    dist = radius * 4.2
    eye = (center[0] + dist * math.cos(pitch) * math.sin(yaw),
           center[1] + dist * math.sin(pitch),
           center[2] + dist * math.cos(pitch) * math.cos(yaw))
    fwd = norm(sub(center, eye))
    right = norm(cross(fwd, (0.0, 1.0, 0.0)))
    up = cross(right, fwd)
    focal = 1.0 / math.tan(math.radians(fov * 0.5))
    light = norm((0.42, 0.80, 0.42))
    light2 = norm((-0.55, 0.30, -0.62))
    cache = {}

    def project(idx, p):
        cached = cache.get(idx)
        if cached is not None:
            return cached
        d = sub(p, eye)
        x, y, z = dot(d, right), dot(d, up), dot(d, fwd)
        if z < 0.02:
            cache[idx] = None
            return None
        sx = (x * focal / z) * (width * 0.5) + width * 0.5
        sy = -(y * focal / z) * (width * 0.5) + height * 0.5
        cache[idx] = (sx, sy, z)
        return cache[idx]

    for vid, (pa, pb, pc, color) in enumerate(triangles):
        sa = project(vid * 3, pa)
        sb = project(vid * 3 + 1, pb)
        sc = project(vid * 3 + 2, pc)
        if not sa or not sb or not sc:
            continue
        area = (sb[0] - sa[0]) * (sc[1] - sa[1]) - (sc[0] - sa[0]) * (sb[1] - sa[1])
        if abs(area) <= 1e-9:
            continue
        if area < 0.0:      # two-sided: the GLB materials are doubleSided
            sa, sb, sc = sa, sc, sb
            area = -area
        n = face_normal(pa, pb, pc)
        shade = 0.52 + 0.58 * max(0.0, dot(n, light)) + 0.24 * max(0.0, dot(n, light2))
        col = (min(255, int(color[0] * shade)), min(255, int(color[1] * shade)),
               min(255, int(color[2] * shade)))
        minx = max(0, int(min(sa[0], sb[0], sc[0])))
        maxx = min(width - 1, int(max(sa[0], sb[0], sc[0])) + 1)
        miny = max(0, int(min(sa[1], sb[1], sc[1])))
        maxy = min(height - 1, int(max(sa[1], sb[1], sc[1])) + 1)
        if minx > maxx or miny > maxy:
            continue
        inv = 1.0 / area
        for y in range(miny, maxy + 1):
            py0 = y + 0.5
            row = y * width
            for x in range(minx, maxx + 1):
                px0 = x + 0.5
                w0 = ((sb[0] - px0) * (sc[1] - py0) - (sc[0] - px0) * (sb[1] - py0)) * inv
                if w0 < 0.0:
                    continue
                w1 = ((sc[0] - px0) * (sa[1] - py0) - (sa[0] - px0) * (sc[1] - py0)) * inv
                if w1 < 0.0:
                    continue
                w2 = 1.0 - w0 - w1
                if w2 < 0.0:
                    continue
                z = w0 * sa[2] + w1 * sb[2] + w2 * sc[2]
                o = row + x
                if z < zbuf[o]:
                    zbuf[o] = z
                    i3 = o * 3
                    px[i3], px[i3 + 1], px[i3 + 2] = col
    png_rgb(path, width, height, px)


def flatten_for_preview(body, lightbar, wheels, colors):
    """Turn prim groups into (a,b,c,rgb) triangles in vehicle space."""
    out = []

    def emit(prims, offset=(0.0, 0.0, 0.0)):
        for material, data in prims.items():
            color = colors.get(material, (255, 0, 255))
            pos = data["pos"]
            idx = data["idx"]
            for i in range(0, len(idx), 3):
                a, b, c = idx[i], idx[i + 1], idx[i + 2]
                out.append((tuple(pos[a][k] + offset[k] for k in range(3)),
                            tuple(pos[b][k] + offset[k] for k in range(3)),
                            tuple(pos[c][k] + offset[k] for k in range(3)),
                            color))

    emit(body)
    emit(lightbar)
    for _name, (prims, hub) in wheels.items():
        emit(prims, hub)
    return out


def make_previews(stats, preview_dir):
    os.makedirs(preview_dir, exist_ok=True)
    colors = preview_colors()
    tris0 = flatten_for_preview(stats["_preview"]["body"], stats["_preview"]["lightbar"],
                               stats["_preview"]["wheels"], colors)
    lo, hi = bounds([p for tri in tris0 for p in tri[:3]])
    center = tuple((lo[k] + hi[k]) * 0.5 for k in range(3))
    radius = max(hi[k] - lo[k] for k in range(3)) * 0.5
    name = stats["name"]
    # the engine forward is -Z, so the camera has to sit on -Z to see the nose
    views = {"front": (180.0, 6.0), "three_quarter": (142.0, 12.0),
             "side": (90.0, 4.0), "rear": (0.0, 8.0)}
    written = []
    for view, (yaw, pitch) in views.items():
        path = os.path.join(preview_dir, f"{name}_{view}.png")
        render_view(path, tris0, colors, yaw, pitch, center, radius)
        written.append(path)
    # LOD1 three-quarter view
    prev = stats["_preview"]["lod1"]
    tris1 = flatten_for_preview(prev["body"], prev["lightbar"], {}, colors)
    for node, (_prims, hub) in stats["_preview"]["wheels"].items():
        shape = stats["_preview"]["shapes"][node]
        for material, data in prev["wheels"][shape].items():
            color = colors.get(material, (255, 0, 255))
            pos = data["pos"]
            for i in range(0, len(data["idx"]), 3):
                a, b, c = data["idx"][i], data["idx"][i + 1], data["idx"][i + 2]
                tris1.append((tuple(pos[a][k] + hub[k] for k in range(3)),
                              tuple(pos[b][k] + hub[k] for k in range(3)),
                              tuple(pos[c][k] + hub[k] for k in range(3)), color))
    path = os.path.join(preview_dir, f"{name}_lod1_three_quarter.png")
    render_view(path, tris1, colors, 142.0, 12.0, center, radius)
    written.append(path)
    return written


# ---------------------------------------------------------------------------
# Manifest
# ---------------------------------------------------------------------------
def source_comparison(obj_scene, obj_path, fbx_path):
    """Quantify the FBX vs OBJ decision for the Bearcat uploads."""
    fbx = fbx_probe(fbx_path) if fbx_path and os.path.isfile(fbx_path) else None
    obj_tris = sum(1 for _ in obj_scene.triangles())
    obj_parts = len(obj_scene.parts)
    obj_materials = sorted({m for part in obj_scene.parts for m, _c in part["faces"]})
    entry = {
        "obj": {
            "file": os.path.basename(obj_path),
            "sha256": sha256_file(obj_path),
            "bytes": os.path.getsize(obj_path),
            "parts": obj_parts,
            "material_slots": len(obj_materials),
            "vertices": len(obj_scene.positions),
            "triangles": obj_tris,
            "has_normals": bool(obj_scene.normals),
            "has_uvs": bool(obj_scene.uvs),
            "units": "metres (6.02 m long, 1.07 m tyres)",
        },
        "fbx": None,
        "chosen": "obj",
        "reasons": [],
    }
    reasons = [
        f"identical geometry: both carry {len(obj_scene.positions)} vertices / {obj_tris} triangles in "
        f"{obj_parts} parts and the same {len(obj_materials)} material names, so the FBX adds no detail",
        "the OBJ is already baked to metres (6.02 m long, 1.07 m tyres); the FBX is in centimetres with "
        "mixed Lcl Scaling (100.0 on chassis and both wheel meshes, 1.0 on bodyshell and doors), so it "
        "needs unit and scale repair before it can enter the engine",
        "the OBJ keeps per-corner UVs and normals (107028/137812) exactly like the FBX, and needs no "
        "transform graph to place its 65 parts",
    ]
    if fbx:
        entry["fbx"] = {
            "file": os.path.basename(fbx_path),
            "sha256": sha256_file(fbx_path),
            "bytes": os.path.getsize(fbx_path),
            "fbx_version": fbx["fbx_version"],
            "models": fbx["models"],
            "mesh_models": fbx["mesh_models"],
            "null_models": fbx["null_models"],
            "material_slots": fbx["materials"],
            "textures": fbx["textures"],
            "embedded_media": fbx["embedded_media"],
            "dangling_media": len(fbx["dangling_media"]),
            "vertices": fbx["total_vertices"],
            "triangles": fbx["total_triangles"],
            "units": "centimetres, mixed Lcl Scaling",
        }
        reasons.append(
            f"all {fbx['textures']} FBX texture references are dangling absolute Windows paths "
            f"({fbx['embedded_media']} embedded), so the FBX ships no usable texture either")
        reasons.append(
            f"the FBX adds {fbx['null_models']} empty dummies (wheel_rf/rr, suspension, seats, engine) - "
            "useful metadata, but the wheel geometry they imply is already present in the OBJ")
    entry["reasons"] = reasons
    return entry


def write_manifest(path, vehicles, comparison, previews):
    doc = {
        "schema": "gtcsa.vehicles/1",
        "generated_by": "tools/build_vehicles.py",
        "runtime_format": "glTF 2.0 binary (GLB)",
        "conventions": {
            "units": "metres",
            "up": "+Y",
            "forward": "-Z (engine yaw=0 forward, see crates/GTCSA/src/bots.rs)",
            "origin": "ground centre: x/z on the vehicle centre, y=0 at the tyre contact patch",
            "scenes": {
                "0": "LOD0 render scene",
                "1": "LOD1 render scene",
                "2": "collision proxy (never part of scene 0)",
            },
            "wheel_nodes": "wheel_<fl|fr|rl|rr> = steer pivot (rotate +Y), child *_spin = rotate +X",
            "materials": "one material per slot => one draw call per primitive",
            "counts": "vertices/triangles/draw_calls are scene-0 instance counts (what the GPU binds); "
                      "the GLB stores each shared tyre mesh once and instantiates it per wheel node, "
                      "so the file-level totals are lower",
        },
        "limitations": [
            "No GPU, Vulkan ICD, Xvfb or Rust toolchain exists in the conversion environment, so the "
            "in-engine lavapipe capture and a cargo build could not be produced; validation is the "
            "Khronos validator plus the CPU structural check and CPU renders of the committed GLB.",
            "The police source has no normals and mixed face winding; winding is rebuilt per shell and "
            "normals are generated with a 38 degree crease, so a few interior panels may be lit from "
            "the wrong side.",
            "Both sources model the lamp lenses as boxes inset behind the fascia; lens geometry is slid "
            "up to 16 cm along the vehicle axis so it reads as a lamp, which is why the bearcat rear "
            "lenses stay partly buried in the riot bumper.",
            "Bearcat interior (seats, dashboard, steering wheel) is kept because it is visible through "
            "the glazing; it is not gameplay-ready.",
        ],
        "provenance": {
            "release_gate": "Public builds and GitHub release assets must carry "
                            "assets/vehicles/<vehicle>/LICENSE.md plus the attribution line before "
                            "shipping; local builds, cargo test and the v0.2.2 integration are not "
                            "blocked by this.",
            "police_car": {
                "source": "Police Car 8.obj",
                "origin": "3ds Max Wavefront OBJ export dated 2021-08-04 (guruware exporter), uploaded by the team",
                "license": "team-supplied free model, CC license; exact license/attribution file pending",
                "status": "usable in local and integration builds; add the license text + attribution "
                          "before a public release",
                "modifications": "rescaled to metres, re-oriented, winding repaired, normals generated, "
                                 "palette materials + light bar emissive slots authored",
            },
            "bearcat": {
                "source": "swat.obj (OBJ export of the uploaded swat.fbx)",
                "origin": "Blender 2.91 OBJ export of the uploaded Bearcat scene; the FBX references "
                          "external texture paths with no embedded media, so only the geometry is reused",
                "license": "team-supplied free model, CC license; exact license/attribution file pending",
                "status": "usable in local and integration builds; add the license text + attribution "
                          "before a public release",
                "modifications": "re-grounded, palette materials + emissive light/beacon slots authored, "
                                 "wheel LOD and collision proxy added",
            },
            "textures": "palette atlas authored in-repo by tools/build_vehicles.py (no third-party art)",
        },
        "loader_notes": [
            "GpuMesh::load_gltf_cpu flattens every mesh in the document and ignores node transforms; "
            "vehicles need a node-aware path so the wheel pivots and the scene split are honoured.",
            "albedo.png / rough.png next to each GLB follow the PbrMaterial::from_dir_or_solid layout "
            "(albedo sRGB, rough = R:AO G:roughness B:metallic).",
        ],
        "source_selection": comparison,
        "vehicles": vehicles,
        "previews": [os.path.relpath(p, ROOT).replace(os.sep, "/") for p in previews],
    }
    with open(path, "w", encoding="utf-8") as handle:
        json.dump(doc, handle, indent=2)
        handle.write("\n")


# ---------------------------------------------------------------------------
# Structural check
# ---------------------------------------------------------------------------
def check_glb(path, entry=None):
    """Re-read a built GLB and assert the runtime contract holds."""
    problems = []
    with open(path, "rb") as handle:
        data = handle.read()
    if data[:4] != b"glTF":
        return ["bad magic"]
    total = struct.unpack_from("<I", data, 8)[0]
    if total != len(data):
        problems.append("header length mismatch")
    offset = 12
    doc = None
    binary = b""
    while offset < len(data):
        length, kind = struct.unpack_from("<II", data, offset)
        payload = data[offset + 8:offset + 8 + length]
        if kind == 0x4E4F534A:
            doc = json.loads(payload.decode("utf-8"))
        elif kind == 0x004E4942:
            binary = payload
        offset += 8 + length
    if doc is None:
        return problems + ["no JSON chunk"]
    nodes = doc["nodes"]
    name_to_node = {n.get("name"): i for i, n in enumerate(nodes)}

    def accessor(index):
        acc = doc["accessors"][index]
        view = doc["bufferViews"][acc["bufferView"]]
        start = view.get("byteOffset", 0) + acc.get("byteOffset", 0)
        count = acc["count"]
        ncomp = {"SCALAR": 1, "VEC2": 2, "VEC3": 3, "VEC4": 4}[acc["type"]]
        fmt = {5126: "f", 5125: "I", 5123: "H"}[acc["componentType"]]
        size = {"f": 4, "I": 4, "H": 2}[fmt]
        return list(struct.unpack_from("<%d%s" % (count * ncomp, fmt), binary, start))

    # scene split
    if len(doc.get("scenes", [])) < 3:
        problems.append("expected lod0 / lod1 / collision scenes")
    scene0 = doc["scenes"][0]["nodes"]
    if not scene0:
        problems.append("scene 0 is empty")

    def walk(index, depth=0):
        node = nodes[index]
        yield node, depth
        for child in node.get("children", []):
            yield from walk(child, depth + 1)

    lod0 = [n for root in scene0 for n, _d in walk(root)]
    names = {n.get("name", "") for n in lod0}
    for required in ("body", "wheel_fl", "wheel_fr", "wheel_rl", "wheel_rr",
                     "wheel_fl_spin", "wheel_rr_spin"):
        if required not in names:
            problems.append(f"scene 0 missing node {required}")
    if not any(n.startswith("lightbar") for n in names):
        problems.append("scene 0 missing lightbar node")

    # wheel pivots sit on the ground and touch y=0
    for wheel in ("wheel_fl", "wheel_fr", "wheel_rl", "wheel_rr"):
        node = nodes[name_to_node[wheel]]
        hub = node.get("translation", [0.0, 0.0, 0.0])
        spin = nodes[name_to_node[wheel + "_spin"]]
        mesh = doc["meshes"][spin["mesh"]]
        lo = [1e30] * 3
        for prim in mesh["primitives"]:
            pos = accessor(prim["attributes"]["POSITION"])
            for i in range(0, len(pos), 3):
                for k in range(3):
                    lo[k] = min(lo[k], pos[i + k])
        bottom = hub[1] + lo[1]
        if abs(bottom) > 0.004:
            problems.append(f"{wheel} bottom at y={bottom:.4f} (expected 0)")
        if abs(hub[0]) < 0.2:
            problems.append(f"{wheel} hub x={hub[0]:.3f} looks too close to the centre line")
        if wheel.startswith("wheel_f") and hub[2] > 0.0:
            problems.append(f"{wheel} is behind the origin although -Z is forward")
        if wheel.startswith("wheel_r") and hub[2] < 0.0:
            problems.append(f"{wheel} is in front of the origin although -Z is forward")

    # emissive slots present
    materials = doc["materials"]
    emissive = [m["name"] for m in materials if "emissiveFactor" in m]
    for slot in ("light_headlight", "light_taillight", "lightbar_blue", "lightbar_red"):
        if slot not in emissive:
            problems.append(f"missing emissive material {slot}")

    # counts
    tris = verts = prims = 0
    for root in scene0:
        for node, _d in walk(root):
            if "mesh" not in node:
                continue
            mesh = doc["meshes"][node["mesh"]]
            prims += len(mesh["primitives"])
            for prim in mesh["primitives"]:
                verts += doc["accessors"][prim["attributes"]["POSITION"]]["count"]
                tris += doc["accessors"][prim["indices"]]["count"] // 3
    if entry:
        if entry.get("triangles") != tris:
            problems.append(f"manifest triangles {entry.get('triangles')} != {tris}")
        if entry.get("vertices") != verts:
            problems.append(f"manifest vertices {entry.get('vertices')} != {verts}")
        if entry.get("draw_calls") != prims:
            problems.append(f"manifest draw_calls {entry.get('draw_calls')} != {prims}")

    # UVs must stay inside the atlas because the palette is sampled per tile
    for mesh in doc["meshes"]:
        for prim in mesh["primitives"]:
            if "TEXCOORD_0" not in prim["attributes"]:
                continue
            uv = accessor(prim["attributes"]["TEXCOORD_0"])
            if min(uv) < 0.0 or max(uv) > 1.0:
                problems.append(f"mesh {mesh.get('name')} has UVs outside [0,1]")
                break
    return problems


# ---------------------------------------------------------------------------
# Entry point
# ---------------------------------------------------------------------------
def main():
    ap = argparse.ArgumentParser(description="Build the v0.2.2 vehicle GLBs")
    ap.add_argument("--police-obj", default=None, help="Police Car 8.obj")
    ap.add_argument("--bearcat-obj", default=None, help="swat.obj")
    ap.add_argument("--fbx", default=None, help="swat.fbx (comparison only)")
    ap.add_argument("--previews", default=None, help="directory for CPU previews")
    ap.add_argument("--check", action="store_true", help="only re-check the committed GLBs")
    ap.add_argument("--render-glb", action="store_true",
                    help="with --check: also render the committed GLB scene graph")
    args = ap.parse_args()

    out_dir = os.path.join(ROOT, OUT_REL)
    manifest_path = os.path.join(ROOT, MANIFEST_REL)
    preview_dir = os.path.join(ROOT, args.previews) if args.previews else \
        os.path.join(ROOT, "v0.2.2-vehicles-preview")

    if args.check:
        manifest = json.load(open(manifest_path, encoding="utf-8"))
        failures = 0
        for entry in manifest["vehicles"]:
            path = os.path.join(ROOT, entry["glb"])
            problems = check_glb(path, entry)
            if problems:
                failures += 1
                print(f"[FAIL] {entry['glb']}")
                for p in problems:
                    print(f"       {p}")
            else:
                print(f"[PASS] {entry['glb']}  ({entry['triangles']} tris, "
                      f"{entry['draw_calls']} draw calls)")
        print(f"\n{len(manifest['vehicles'])} vehicle GLB checked, {failures} failed")
        if args.render_glb:
            preview_dir = os.path.join(ROOT, args.previews) if args.previews else \
                os.path.join(ROOT, "v0.2.2-vehicles-preview")
            os.makedirs(preview_dir, exist_ok=True)
            print("\nrendering the committed GLB scene graphs:")
            for entry in manifest["vehicles"]:
                render_glb_scene(os.path.join(ROOT, entry["glb"]), preview_dir)
        return 1 if failures else 0

    if not args.police_obj or not args.bearcat_obj:
        ap.error("--police-obj and --bearcat-obj are required when building")

    stats = []
    for name in ("police_car", "bearcat"):
        source = args.police_obj if name == "police_car" else args.bearcat_obj
        scene = ObjScene(source)
        target_dir = os.path.join(out_dir, name)
        os.makedirs(target_dir, exist_ok=True)
        glb_path = os.path.join(target_dir, f"{name}.glb")
        tex_paths = {"albedo": os.path.join(target_dir, "albedo.png"),
                     "rough": os.path.join(target_dir, "rough.png")}
        print(f"building {name} from {os.path.basename(source)} ...")
        result = build_vehicle(name, scene, PLANS[name], preview_dir, glb_path, tex_paths)
        result["source"] = {
            "file": os.path.basename(source),
            "sha256": sha256_file(source),
            "bytes": os.path.getsize(source),
            "parts": len(scene.parts),
            "source_material_slots": len({m for p in scene.parts for m, _c in p["faces"]}),
        }
        stats.append(result)

    comparison = source_comparison(ObjScene(args.bearcat_obj), args.bearcat_obj, args.fbx)
    previews = []
    for entry in stats:
        previews.extend(make_previews(entry, preview_dir))
    for entry in stats:
        entry.pop("_preview", None)
    write_manifest(manifest_path, stats, comparison, previews)

    for entry in stats:
        print(f"\n{entry['name']}: {entry['triangles']} tris / {entry['vertices']} verts / "
              f"{entry['draw_calls']} draw calls / {entry['glb_bytes'] / 1024:.0f} KiB")
        print(f"  dimensions {entry['dimensions']}")
        print(f"  lod1 {entry['lod1']['triangles']} tris")
    print(f"\nmanifest: {os.path.relpath(manifest_path, ROOT)}")
    return 0




def load_glb_doc(path):
    """Return (json doc, BIN chunk) for a GLB."""
    with open(path, "rb") as handle:
        data = handle.read()
    doc, binary = None, b""
    offset = 12
    while offset < len(data):
        length, kind = struct.unpack_from("<II", data, offset)
        payload = data[offset + 8:offset + 8 + length]
        if kind == 0x4E4F534A:
            doc = json.loads(payload.decode("utf-8"))
        elif kind == 0x004E4942:
            binary = payload
        offset += 8 + length
    return doc, binary


def read_accessor(doc, binary, index):
    acc = doc["accessors"][index]
    view = doc["bufferViews"][acc["bufferView"]]
    start = view.get("byteOffset", 0) + acc.get("byteOffset", 0)
    ncomp = {"SCALAR": 1, "VEC2": 2, "VEC3": 3, "VEC4": 4}[acc["type"]]
    fmt = {5126: "f", 5125: "I", 5123: "H"}[acc["componentType"]]
    values = struct.unpack_from("<%d%s" % (acc["count"] * ncomp, fmt), binary, start)
    return [values[i:i + ncomp] for i in range(0, len(values), ncomp)]


def render_glb_scene(path, out_dir):
    """Render the committed GLB through its own scene graph.

    This is the check that the shipped node transforms and wheel pivots - not
    just the build-time data - put the tyres on the ground where expected.
    """
    doc, binary = load_glb_doc(path)
    colors = preview_colors()
    names = [m.get("name") for m in doc.get("materials", [])]
    mat_color = {}
    for i, name in enumerate(names):
        if name in colors:
            mat_color[i] = colors[name]
        elif name in EMISSIVE:
            mat_color[i] = colors[name]
    triangles = []

    def node_matrix(node):
        if "matrix" in node:
            m = node["matrix"]
            return [[m[c * 4 + r] for c in range(4)] for r in range(4)]
        t = node.get("translation", [0.0, 0.0, 0.0])
        q = node.get("rotation", [0.0, 0.0, 0.0, 1.0])
        x, y, z, w = q
        rot = [[1 - 2 * (y * y + z * z), 2 * (x * y - z * w), 2 * (x * z + y * w)],
               [2 * (x * y + z * w), 1 - 2 * (x * x + z * z), 2 * (y * z - x * w)],
               [2 * (x * z - y * w), 2 * (y * z + x * w), 1 - 2 * (x * x + y * y)]]
        s = node.get("scale", [1.0, 1.0, 1.0])
        return [[rot[r][c] * s[c] for c in range(3)] + [t[r]] for r in range(3)]

    def mul(a, b):
        out = [[0.0] * 4 for _ in range(3)]
        for r in range(3):
            for c in range(3):
                out[r][c] = sum(a[r][k] * b[k][c] for k in range(3))
            out[r][3] = sum(a[r][k] * b[k][3] for k in range(3)) + a[r][3]
        return out

    def apply(m, p):
        return (m[0][0] * p[0] + m[0][1] * p[1] + m[0][2] * p[2] + m[0][3],
                m[1][0] * p[0] + m[1][1] * p[1] + m[1][2] * p[2] + m[1][3],
                m[2][0] * p[0] + m[2][1] * p[1] + m[2][2] * p[2] + m[2][3])

    identity = [[1.0, 0.0, 0.0, 0.0], [0.0, 1.0, 0.0, 0.0], [0.0, 0.0, 1.0, 0.0]]

    def walk(index, parent):
        node = doc["nodes"][index]
        world = mul(parent, node_matrix(node))
        if "mesh" in node:
            for prim in doc["meshes"][node["mesh"]]["primitives"]:
                color = mat_color.get(prim.get("material"), (160, 160, 160))
                pos = read_accessor(doc, binary, prim["attributes"]["POSITION"])
                idx = [v[0] for v in read_accessor(doc, binary, prim["indices"])]
                for i in range(0, len(idx), 3):
                    tri = tuple(apply(world, pos[idx[i + k]]) for k in range(3))
                    triangles.append(tri + (color,))
        for child in node.get("children", []):
            walk(child, world)

    for root in doc["scenes"][0]["nodes"]:
        walk(root, identity)

    lo, hi = bounds([p for tri in triangles for p in tri[:3]])
    center = tuple((lo[k] + hi[k]) * 0.5 for k in range(3))
    radius = max(hi[k] - lo[k] for k in range(3)) * 0.5
    name = os.path.splitext(os.path.basename(path))[0]
    written = []
    for view, (yaw, pitch) in {"front": (180.0, 6.0), "three_quarter": (142.0, 12.0),
                               "rear": (0.0, 8.0)}.items():
        out = os.path.join(out_dir, f"{name}_glb_{view}.png")
        render_view(out, triangles, colors, yaw, pitch, center, radius)
        written.append(out)
    bottom = min(tri[0][1] for tri in triangles)
    print(f"  {name}: GLB scene 0 bounds y {lo[1]:.4f}..{hi[1]:.4f} "
          f"(ground {bottom:.4f}), {len(triangles)} tris drawn")
    return written


if __name__ == "__main__":
    sys.exit(main())
