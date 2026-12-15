#!/usr/bin/env python3
"""H1 asset audit and neutral-light staging (v0.2.4 art workstream).

Reads the binary glTF JSON/BIN chunks of the candidate GLBs (not just the file
names), inventories the twelve `hk_facades` texture packs, cross-references which
paths the Rust gameplay/art code actually mentions, and writes:

* `captures/v0.2.4-art/h1_asset_audit.json` — the machine-readable inventory;
* `captures/v0.2.4-art/h1_asset_audit.md`  — the audit table;
* `captures/v0.2.4-art/h1_<asset>.png`     — a neutral-light staging render with
  a 1 m checker floor and a 1.8 m figure, drawn from the real accessor data.

This is an offline CPU tool: no GPU, no engine build.  Triangle counts are
asset-level primitive index counts / 3 and are *not* a measurement of scene
draws.  "Referenced" means a source file contains the asset path; it is evidence
of intent, not proof that the asset loaded or was placed at runtime.

Usage:
  python3 tools/audit_hk_assets.py                 # inventory + staging renders
  python3 tools/audit_hk_assets.py --no-render
  python3 tools/audit_hk_assets.py --out-dir captures/v0.2.4-art
"""

from __future__ import annotations

import argparse
import hashlib
import json
import math
import os
import struct
import sys

from PIL import Image, ImageDraw

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
FACADE_MANIFEST = os.path.join(ROOT, "assets/textures/hk_facades/facades_manifest.json")
FACADE_ROOT = os.path.join(ROOT, "assets/textures/hk_facades")
MODEL_ROOT = os.path.join(ROOT, "assets/models/hk_cc0")
TAXI = os.path.join(ROOT, "assets/vehicles/hk_taxi/hk_taxi.glb")
SRC_ROOT = os.path.join(ROOT, "crates")

JSON_CHUNK = 0x4E4F534A
BIN_CHUNK = 0x004E4942

# Assemblies the street kit would otherwise have to borrow from a whole GLB.
# These are the "hero" objects a 40 m frontage composition needs; a stage render
# without them is a coverage failure, not a silent empty lot.
HERO_REQUIREMENTS = [
    ("tram_car", "assets/models/hk_cc0/Tram_01.glb"),
    ("market_stall", "assets/models/hk_cc0/Market_Stall.glb"),
    ("footbridge_span", "assets/models/hk_cc0/Footbridge_Span.glb"),
    ("pedestrian_shelter", "assets/models/hk_cc0/Bus_Shelter_01.glb"),
]


# ---------------------------------------------------------------------------
# GLB parsing
# ---------------------------------------------------------------------------

def read_glb(path: str) -> tuple[dict, bytes]:
    with open(path, "rb") as handle:
        data = handle.read()
    magic, version, _length = struct.unpack_from("<III", data, 0)
    if magic != 0x46546C67:
        raise ValueError(f"{path}: not a GLB")
    if version != 2:
        raise ValueError(f"{path}: glTF version {version}")
    offset = 12
    gltf = None
    binary = b""
    while offset + 8 <= len(data):
        chunk_len, chunk_type = struct.unpack_from("<II", data, offset)
        chunk = data[offset + 8 : offset + 8 + chunk_len]
        if chunk_type == JSON_CHUNK:
            gltf = json.loads(chunk.decode("utf-8"))
        elif chunk_type == BIN_CHUNK:
            binary = chunk
        offset += 8 + chunk_len
    if gltf is None:
        raise ValueError(f"{path}: no JSON chunk")
    return gltf, binary


def accessor_values(gltf: dict, binary: bytes, index: int, components: int):
    accessor = gltf["accessors"][index]
    view = gltf["bufferViews"][accessor["bufferView"]]
    count = accessor["count"]
    offset = view.get("byteOffset", 0) + accessor.get("byteOffset", 0)
    stride = view.get("byteStride") or components * 4
    out = []
    for i in range(count):
        base = offset + i * stride
        out.append(struct.unpack_from("<" + "f" * components, binary, base))
    return out


def node_matrix(node: dict):
    if "matrix" in node:
        m = node["matrix"]
        # column-major 4x4
        return [[m[0], m[4], m[8], m[12]],
                [m[1], m[5], m[9], m[13]],
                [m[2], m[6], m[10], m[14]],
                [0.0, 0.0, 0.0, 1.0]]
    t = node.get("translation", [0.0, 0.0, 0.0])
    r = node.get("rotation", [0.0, 0.0, 0.0, 1.0])
    s = node.get("scale", [1.0, 1.0, 1.0])
    x, y, z, w = r
    rot = [
        [1 - 2 * (y * y + z * z), 2 * (x * y - z * w), 2 * (x * z + y * w), 0.0],
        [2 * (x * y + z * w), 1 - 2 * (x * x + z * z), 2 * (y * z - x * w), 0.0],
        [2 * (x * z - y * w), 2 * (y * z + x * w), 1 - 2 * (x * x + y * y), 0.0],
        [0.0, 0.0, 0.0, 1.0],
    ]
    m = [[rot[row][col] * s[col] for col in range(3)] + [t[row]] for row in range(3)]
    m.append([0.0, 0.0, 0.0, 1.0])
    return m


def mat_mul(a, b):
    return [[sum(a[i][k] * b[k][j] for k in range(4)) for j in range(4)] for i in range(4)]


def apply(m, p):
    return (
        m[0][0] * p[0] + m[0][1] * p[1] + m[0][2] * p[2] + m[0][3],
        m[1][0] * p[0] + m[1][1] * p[1] + m[1][2] * p[2] + m[1][3],
        m[2][0] * p[0] + m[2][1] * p[1] + m[2][2] * p[2] + m[2][3],
    )


def gltf_inventory(path: str) -> dict:
    gltf, binary = read_glb(path)
    meshes = gltf.get("meshes", [])
    materials = gltf.get("materials", [])
    images = gltf.get("images", [])
    primitives = 0
    triangles = 0
    vertices = 0
    indices = 0
    with_uv = 0
    with_tangent = 0
    lo = [math.inf] * 3
    hi = [-math.inf] * 3

    for node in gltf.get("nodes", []):
        pass

    def walk(node_index: int, parent):
        nonlocal primitives, triangles, vertices, indices, with_uv, with_tangent
        node = gltf["nodes"][node_index]
        world = mat_mul(parent, node_matrix(node))
        if "mesh" in node:
            for prim in meshes[node["mesh"]]["primitives"]:
                primitives += 1
                attrs = prim["attributes"]
                pos = gltf["accessors"][attrs["POSITION"]]
                vertices += pos["count"]
                if "TEXCOORD_0" in attrs:
                    with_uv += 1
                if "TANGENT" in attrs:
                    with_tangent += 1
                if "indices" in prim:
                    count = gltf["accessors"][prim["indices"]]["count"]
                    indices += count
                    triangles += count // 3
                else:
                    triangles += pos["count"] // 3
                positions = accessor_values(gltf, binary, attrs["POSITION"], 3)
                for p in positions:
                    wp = apply(world, p)
                    for axis in range(3):
                        lo[axis] = min(lo[axis], wp[axis])
                        hi[axis] = max(hi[axis], wp[axis])
        for child in node.get("children", []):
            walk(child, world)

    scene = gltf.get("scenes", [{}])[gltf.get("scene", 0)]
    for node_index in scene.get("nodes", []):
        walk(node_index, [[1.0 if i == j else 0.0 for j in range(4)] for i in range(4)])

    size = [hi[i] - lo[i] for i in range(3)] if lo[0] != math.inf else [0.0, 0.0, 0.0]
    return {
        "path": os.path.relpath(path, ROOT),
        "bytes": os.path.getsize(path),
        "meshes": len(meshes),
        "primitives": primitives,
        "materials": len(materials),
        "images": len(images),
        "nodes": len(gltf.get("nodes", [])),
        "triangles": triangles,
        "vertices": vertices,
        "indices": indices,
        "primitives_with_uv0": with_uv,
        "primitives_with_tangent": with_tangent,
        "bounds_min": [round(v, 3) for v in lo],
        "bounds_max": [round(v, 3) for v in hi],
        "size_m": [round(v, 3) for v in size],
        "material_names": [m.get("name", "") for m in materials][:24],
    }


def gltf_triangles(path: str) -> list:
    """World-space triangles for the staging render (positions only)."""
    gltf, binary = read_glb(path)
    out = []
    cache: dict[int, list] = {}

    def positions_for(accessor_index: int):
        if accessor_index not in cache:
            cache[accessor_index] = accessor_values(gltf, binary, accessor_index, 3)
        return cache[accessor_index]

    def walk(node_index: int, parent):
        node = gltf["nodes"][node_index]
        world = mat_mul(parent, node_matrix(node))
        if "mesh" in node:
            for prim in gltf["meshes"][node["mesh"]]["primitives"]:
                positions = positions_for(prim["attributes"]["POSITION"])
                if "indices" in prim:
                    accessor = gltf["accessors"][prim["indices"]]
                    view = gltf["bufferViews"][accessor["bufferView"]]
                    kind = accessor["componentType"]
                    fmt = {5121: "B", 5123: "H", 5125: "I"}[kind]
                    size = {5121: 1, 5123: 2, 5125: 4}[kind]
                    offset = view.get("byteOffset", 0) + accessor.get("byteOffset", 0)
                    stride = view.get("byteStride") or size
                    order = [
                        struct.unpack_from("<" + fmt, binary, offset + i * stride)[0]
                        for i in range(accessor["count"])
                    ]
                else:
                    order = list(range(len(positions)))
                for i in range(0, len(order) - 2, 3):
                    tri = []
                    for slot in range(3):
                        tri.append(apply(world, positions[order[i + slot]]))
                    out.append(tri)
        for child in node.get("children", []):
            walk(child, world)

    scene = gltf.get("scenes", [{}])[gltf.get("scene", 0)]
    for node_index in scene.get("nodes", []):
        walk(node_index, [[1.0 if i == j else 0.0 for j in range(4)] for i in range(4)])
    return out


# ---------------------------------------------------------------------------
# Placement cross-reference
# ---------------------------------------------------------------------------

def rust_sources() -> list[str]:
    files = []
    for base, _dirs, names in os.walk(SRC_ROOT):
        for name in names:
            if name.endswith(".rs"):
                files.append(os.path.join(base, name))
    return sorted(files)


def scan_placements(asset_rel: str, sources: list[tuple[str, list[str]]]) -> list[dict]:
    hits = []
    needle = asset_rel.replace("\\", "/")
    short = os.path.basename(needle)
    for path, lines in sources:
        for number, line in enumerate(lines, start=1):
            if needle in line.replace("\\\\", "/") or (
                short in line and "assets/" not in line and len(short) > 8
            ):
                hits.append(
                    {"file": os.path.relpath(path, ROOT), "line": number, "text": line.strip()[:120]}
                )
    return hits


# ---------------------------------------------------------------------------
# Neutral-light staging render
# ---------------------------------------------------------------------------

CLAY = (196, 192, 184)
CHECK_LIGHT = (232, 230, 224)
CHECK_DARK = (150, 148, 143)
FIGURE = (58, 62, 70)
LIGHT = (-0.35, 0.78, 0.52)


def normalize(v):
    length = math.sqrt(sum(c * c for c in v)) or 1.0
    return tuple(c / length for c in v)


def cross(a, b):
    return (a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0])


def dot(a, b):
    return a[0] * b[0] + a[1] * b[1] + a[2] * b[2]


def render_stage(triangles: list, out_path: str, title: str, subtitle: str, keep_floor: bool = True):
    width, height = 960, 640
    if not triangles:
        image = Image.new("RGB", (width, height), (24, 24, 26))
        ImageDraw.Draw(image).text((24, 24), f"{title}\n{out_path}: no triangles", fill=(230, 230, 230))
        image.save(out_path)
        return

    lo = [math.inf] * 3
    hi = [-math.inf] * 3
    for tri in triangles:
        for p in tri:
            for axis in range(3):
                lo[axis] = min(lo[axis], p[axis])
                hi[axis] = max(hi[axis], p[axis])

    # Drop the model onto y = 0 and centre it in plan.
    cx = (lo[0] + hi[0]) * 0.5
    cz = (lo[2] + hi[2]) * 0.5
    base = lo[1]
    moved = [
        [(p[0] - cx, p[1] - base, p[2] - cz) for p in tri] for tri in triangles
    ]
    lo = [math.inf] * 3
    hi = [-math.inf] * 3
    for tri in moved:
        for p in tri:
            for axis in range(3):
                lo[axis] = min(lo[axis], p[axis])
                hi[axis] = max(hi[axis], p[axis])

    azimuth = math.radians(38.0)
    elevation = math.radians(16.0)
    eye = (math.sin(azimuth) * math.cos(elevation),
           math.sin(elevation),
           math.cos(azimuth) * math.cos(elevation))
    view = (-eye[0], -eye[1], -eye[2])
    right = normalize(cross(view, (0.0, 1.0, 0.0)))
    up = normalize(cross(right, view))

    floor_pad = 1.5
    corners = []
    for x in (lo[0] - floor_pad, hi[0] + floor_pad):
        for y in (0.0, hi[1]):
            for z in (lo[2] - floor_pad, hi[2] + floor_pad + 1.2):
                corners.append((x, y, z))
    us = [dot(p, right) for p in corners]
    vs = [dot(p, up) for p in corners]
    u0, u1 = min(us), max(us)
    v0, v1 = min(vs), max(vs)
    margin = 46
    scale = min((width - margin * 2) / max(u1 - u0, 1e-3),
                (height - margin * 2) / max(v1 - v0, 1e-3))

    def project(p):
        u = dot(p, right)
        v = dot(p, up)
        return (margin + (u - u0) * scale, height - margin - (v - v0) * scale)

    image = Image.new("RGB", (width, height), (246, 245, 241))
    draw = ImageDraw.Draw(image)

    if keep_floor:
        # 1 m checkerboard on y = 0, sized to the asset footprint.
        x_from = math.floor(lo[0] - floor_pad)
        x_to = math.ceil(hi[0] + floor_pad)
        z_from = math.floor(lo[2] - floor_pad)
        z_to = math.ceil(hi[2] + floor_pad + 1.2)
        for gx in range(x_from, x_to):
            for gz in range(z_from, z_to):
                tint = CHECK_LIGHT if (gx + gz) % 2 == 0 else CHECK_DARK
                quad = [
                    project((gx, 0.0, gz)),
                    project((gx + 1.0, 0.0, gz)),
                    project((gx + 1.0, 0.0, gz + 1.0)),
                    project((gx, 0.0, gz + 1.0)),
                ]
                draw.polygon(quad, fill=tint)
        # Two 1 m references on the floor edge.
        for mark in range(2):
            a = project((lo[0] - 0.6, 0.0, lo[2] + mark))
            b = project((lo[0] - 0.6, 0.0, lo[2] + mark + 1.0))
            draw.line([a, b], fill=(40, 40, 40), width=2)

    light = normalize(LIGHT)
    shaded = []
    for tri in moved:
        normal = cross(
            (tri[1][0] - tri[0][0], tri[1][1] - tri[0][1], tri[1][2] - tri[0][2]),
            (tri[2][0] - tri[0][0], tri[2][1] - tri[0][1], tri[2][2] - tri[0][2]),
        )
        if sum(abs(c) for c in normal) < 1e-9:
            continue
        shade = 0.36 + 0.64 * abs(dot(normalize(normal), light))
        depth = (dot(tri[0], view) + dot(tri[1], view) + dot(tri[2], view)) / 3.0
        points = [project(p) for p in tri]
        area = abs((points[1][0] - points[0][0]) * (points[2][1] - points[0][1])
                   - (points[0][1] - points[1][1]) * (points[2][0] - points[0][0])) * 0.5
        if area < 1.2:
            continue
        signed_area = (points[1][0] - points[0][0]) * (points[2][1] - points[0][1]) - (
            points[1][1] - points[0][1]
        ) * (points[2][0] - points[0][0])
        if signed_area <= 0.0:
            # Back-face: the painter's sort would otherwise draw the far side of a
            # closed mesh over the near side.
            continue
        shaded.append((depth, shade, points))
    shaded.sort(key=lambda item: -item[0])
    for _depth, shade, points in shaded:
        colour = tuple(min(255, int(c * shade)) for c in CLAY)
        draw.polygon(points, fill=colour)

    if keep_floor:
        # 1.8 m human figure, drawn last so it is never hidden behind the asset.
        fx = hi[0] + 1.60
        fz = lo[2] - 0.10
        head = 1.8 - 0.16
        body = [
            (fx, 0.0, fz), (fx + 0.44, 0.0, fz), (fx + 0.38, 1.20, fz),
            (fx + 0.32, head, fz), (fx + 0.12, head, fz), (fx + 0.06, 1.20, fz),
        ]
        draw.polygon([project(p) for p in body], fill=FIGURE)
        radius = 0.11 * scale
        px, py = project((fx + 0.22, 1.66, fz))
        draw.ellipse([px - radius, py - radius, px + radius, py + radius], fill=FIGURE)

    draw.rectangle([0, 0, width, 54], fill=(246, 245, 241))
    draw.text((18, 10), title, fill=(20, 20, 22))
    draw.text((18, 30), subtitle, fill=(70, 70, 74))
    draw.text((width - 250, height - 24), "1 m checker / 1.8 m figure (neutral clay)", fill=(40, 40, 42))
    image.save(out_path)


def render_texture_stage(pack_dir: str, pack_id: str, out_path: str, metres_per_tile: float):
    """Calibration wall: albedo at true metre scale beside a 1 m checker."""
    albedo = os.path.join(pack_dir, "albedo.jpg")
    width, height = 960, 640
    image = Image.new("RGB", (width, height), (246, 245, 241))
    draw = ImageDraw.Draw(image)
    wall_w, wall_h = 560, 420
    x0, y0 = 40, 90
    if os.path.exists(albedo):
        tile = Image.open(albedo).convert("RGB")
        # One texture tile spans `metres_per_tile` metres; draw the wall at
        # 70 px/m so the 1 m checker below shares the same scale.
        px_per_m = 70.0
        target = max(8, int(metres_per_tile * px_per_m))
        resized = tile.resize((target, target), Image.LANCZOS)
        for gx in range(0, wall_w, target):
            for gy in range(0, wall_h, target):
                image.paste(resized, (x0 + gx, y0 + gy))
        # 1 m grid over the wall exposes the repeat and any obvious stretch.
        for gx in range(0, wall_w + 1, int(px_per_m)):
            draw.line([(x0 + gx, y0), (x0 + gx, y0 + wall_h)], fill=(20, 200, 255), width=1)
        for gy in range(0, wall_h + 1, int(px_per_m)):
            draw.line([(x0, y0 + gy), (x0 + wall_w, y0 + gy)], fill=(20, 200, 255), width=1)
    # 1 m checker strip under the wall.
    for i in range(8):
        tint = CHECK_LIGHT if i % 2 == 0 else CHECK_DARK
        draw.rectangle([x0 + i * 70, y0 + wall_h, x0 + (i + 1) * 70, y0 + wall_h + 70], fill=tint)
    # 1.8 m figure to the right of the wall.
    fx = x0 + wall_w + 60
    draw.rectangle([fx, y0 + wall_h + 70 - int(1.8 * 70), fx + 30, y0 + wall_h + 70], fill=FIGURE)
    draw.ellipse([fx - 2, y0 + wall_h + 70 - int(1.8 * 70) - 16,
                  fx + 32, y0 + wall_h + 70 - int(1.8 * 70) + 6], fill=FIGURE)
    draw.text((18, 16), f"hk_facades / {pack_id}", fill=(20, 20, 22))
    draw.text(
        (18, 40),
        f"albedo {metres_per_tile:.1f} m per tile, 70 px/m, 1 m cyan grid (assumed extent, verify in engine)",
        fill=(70, 70, 74),
    )
    draw.text((18, 62), "wall + floor strip + 1.8 m figure, neutral CPU preview", fill=(70, 70, 74))
    image.save(out_path)


# ---------------------------------------------------------------------------
# Main
# ---------------------------------------------------------------------------

def sha256(path: str) -> str:
    digest = hashlib.sha256()
    with open(path, "rb") as handle:
        for block in iter(lambda: handle.read(1 << 20), b""):
            digest.update(block)
    return digest.hexdigest()


def facade_inventory() -> list[dict]:
    with open(FACADE_MANIFEST, "r", encoding="utf-8") as handle:
        manifest = json.load(handle)
    packs = []
    for material in manifest["materials"]:
        pack_dir = os.path.join(FACADE_ROOT, material["id"])
        files = []
        for name in sorted(os.listdir(pack_dir)) if os.path.isdir(pack_dir) else []:
            path = os.path.join(pack_dir, name)
            if not os.path.isfile(path):
                continue
            entry = {"file": name, "bytes": os.path.getsize(path)}
            if name.endswith((".jpg", ".png")):
                with Image.open(path) as image:
                    entry["size"] = list(image.size)
                    entry["mode"] = image.mode
            files.append(entry)
        packs.append(
            {
                "id": material["id"],
                "upstream_id": material.get("upstream_id"),
                "upstream_url": material.get("upstream_url"),
                "license": material.get("license"),
                "files": files,
                "total_bytes": sum(f["bytes"] for f in files),
            }
        )
    return packs


def metre_extent_hint(pack_id: str) -> float:
    """Assumed physical tile size per family; art review confirms it on the wall.

    These are review starting points, not survey data: 3.6 m is the storey module
    the facade shader already assumes, 2.4 m matches a paving-block run, and the
    shutter/granite families are close to 1.2 m panel modules.
    """
    if pack_id in ("wet_hk_asphalt", "sidewalk_paving_blocks"):
        return 2.4
    if pack_id in ("corrugated_roll_shutter", "granite_retaining_wall"):
        return 1.2
    if pack_id in ("hk_mosaic_tile_teal", "hk_mosaic_tile_cream", "terrazzo_podium_stone"):
        return 1.8
    return 3.6


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--out-dir", default=os.path.join(ROOT, "captures/v0.2.4-art"))
    parser.add_argument("--no-render", action="store_true")
    parser.add_argument("--models", nargs="*", default=None,
                        help="Explicit GLB list; defaults to every candidate in assets/models/hk_cc0 plus the taxi")
    args = parser.parse_args()

    os.makedirs(args.out_dir, exist_ok=True)
    sources = []
    for path in rust_sources():
        with open(path, "r", encoding="utf-8", errors="ignore") as handle:
            sources.append((path, handle.readlines()))

    if args.models:
        model_paths = [p if os.path.isabs(p) else os.path.join(ROOT, p) for p in args.models]
    else:
        model_paths = [TAXI]
        if os.path.isdir(MODEL_ROOT):
            model_paths += [os.path.join(MODEL_ROOT, name)
                            for name in sorted(os.listdir(MODEL_ROOT)) if name.endswith(".glb")]

    models = []
    for path in model_paths:
        if not os.path.exists(path):
            models.append({"path": os.path.relpath(path, ROOT), "missing": True})
            continue
        entry = gltf_inventory(path)
        entry["referenced_by"] = scan_placements(entry["path"], sources)
        entry["referenced"] = bool(entry["referenced_by"])
        models.append(entry)

    packs = facade_inventory()
    missing_hero = [
        {"id": hero_id, "path": rel}
        for hero_id, rel in HERO_REQUIREMENTS
        if not os.path.exists(os.path.join(ROOT, rel))
    ]
    referenced_missing = [
        entry["path"] for entry in models if entry.get("missing")
    ]

    report = {
        "generated_by": "tools/audit_hk_assets.py",
        "facade_packs": packs,
        "models": models,
        "hero_requirements_missing": missing_hero,
        "model_files_missing": referenced_missing,
        "notes": [
            "Triangle counts are asset-level primitive indices / 3, not scene draws.",
            "referenced_by is a static path search in crates/**, not proof of a runtime load.",
            "Staging renders are CPU previews (neutral clay, 1 m checker, 1.8 m figure); no GPU capture was possible here.",
        ],
    }

    with open(os.path.join(args.out_dir, "h1_asset_audit.json"), "w", encoding="utf-8") as handle:
        json.dump(report, handle, indent=2)

    if not args.no_render:
        for pack in packs:
            render_texture_stage(
                os.path.join(FACADE_ROOT, pack["id"]),
                pack["id"],
                os.path.join(args.out_dir, f"h1_pack_{pack['id']}.png"),
                metre_extent_hint(pack["id"]),
            )
        for entry in models:
            if entry.get("missing"):
                continue
            slug = os.path.splitext(os.path.basename(entry["path"]))[0].replace("-", "_")
            trim = [t for t in gltf_triangles(os.path.join(ROOT, entry["path"]))]
            subtitle = (
                f"{entry['triangles']} tris / {entry['primitives']} prims / "
                f"{entry['materials']} materials / {entry['size_m']} m bbox"
            )
            render_stage(trim, os.path.join(args.out_dir, f"h1_model_{slug}.png"),
                         entry["path"], subtitle)

    lines = ["# H1 asset audit", "",
             "Generated by `tools/audit_hk_assets.py`. Triangle counts are asset-level, not draws.", "",
             "## Candidate GLBs", "",
             "| GLB | tris | prims | materials | images | UV0 | TANGENT | size m | placed (static refs) |",
             "|---|---:|---:|---:|---:|---:|---:|---|---:|"]
    for entry in models:
        if entry.get("missing"):
            lines.append(f"| `{entry['path']}` | MISSING | | | | | | | 0 |")
            continue
        size = " x ".join(f"{v:.1f}" for v in entry["size_m"])
        lines.append(
            f"| `{entry['path']}` | {entry['triangles']:,} | {entry['primitives']} | "
            f"{entry['materials']} | {entry['images']} | "
            f"{entry['primitives_with_uv0']}/{entry['primitives']} | "
            f"{entry['primitives_with_tangent']}/{entry['primitives']} | {size} | "
            f"{len(entry['referenced_by'])} |"
        )
    lines += ["", "## Facade packs (12 CC0 families)", "",
              "| pack | upstream | licence | files | total MiB |", "|---|---|---|---:|---:|"]
    for pack in packs:
        lines.append(
            f"| `{pack['id']}` | {pack['upstream_id']} | {pack['license']} | "
            f"{len(pack['files'])} | {pack['total_bytes'] / 1048576:.2f} |"
        )
    lines += ["", "## Missing hero models", ""]
    if missing_hero:
        for item in missing_hero:
            lines.append(f"- `{item['id']}`: no asset at `{item['path']}`")
    else:
        lines.append("- none")
    present = [e for e in models if not e.get("missing")]
    heaviest = sorted(present, key=lambda e: -e["triangles"])[:4]
    no_uv = [e["path"] for e in present if e["primitives_with_uv0"] < e["primitives"]]
    no_tan = [e["path"] for e in present if e["primitives_with_tangent"] < e["primitives"]]
    total_tris = sum(e["triangles"] for e in present)
    total_bytes = sum(e["bytes"] for e in present)
    lines += ["", "## Findings", "",
              f"- {len(present)} candidate GLBs, {total_tris:,} triangles, {total_bytes / 1048576:.1f} MiB total.",
              "- Heaviest by triangles: "
              + ", ".join(f"`{e['path']}` {e['triangles']:,}" for e in heaviest) + ".",
              f"- {len(no_uv)} GLBs have primitives without TEXCOORD_0; {len(no_tan)} have primitives without TANGENT "
              "(the glTF importer has to synthesise them, so shading cost is not visible in the file).",
              f"- {len(packs)} facade packs, {sum(p['total_bytes'] for p in packs) / 1048576:.2f} MiB.",
              "- Numbers here are measured now; figures quoted in earlier briefs may be stale.", ""]
    lines += ["", "## Coverage notes", ""]
    unreferenced = [e["path"] for e in models if e.get("referenced") is False]
    lines.append(f"- {len(unreferenced)} candidate GLBs have no static reference in `crates/**`: "
                 + ", ".join(f"`{p}`" for p in unreferenced[:12]))
    lines.append("- Staging PNGs: `h1_pack_*.png` (albedo at assumed metres/tile with a 1 m grid) and "
                 "`h1_model_*.png` (neutral clay, 1 m checker floor, 1.8 m figure).")
    with open(os.path.join(args.out_dir, "h1_asset_audit.md"), "w", encoding="utf-8") as handle:
        handle.write("\n".join(lines) + "\n")

    print("\n".join(lines))
    return 0


if __name__ == "__main__":
    sys.exit(main())
