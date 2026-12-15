#!/usr/bin/env python3
"""CPU wheel-arch close-ups for the v0.2.3 suspension gate.

Uses the same z-buffered preview renderer as `tools/build_vehicles.py`, but
frames the authored rear-left wheel hub instead of the whole vehicle. This is a
geometry proof (tyre inside the arch, contact on y=0) that does not need a GPU;
the in-engine lavapipe captures live beside these images in `v0.2.3-shots/`.

Usage:
  python3 tools/render_vehicle_wheels.py
  python3 tools/render_vehicle_wheels.py --out v0.2.3-shots
"""

from __future__ import annotations

import argparse
import json
import math
import os
import struct
import sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from build_vehicles import preview_colors, render_view  # noqa: E402

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
JSON_CHUNK = 0x4E4F534A
BIN_CHUNK = 0x004E4942
COMPONENT = {5120: ("b", 1), 5121: ("B", 1), 5122: ("h", 2), 5123: ("H", 2),
             5125: ("I", 4), 5126: ("f", 4)}
NCOMP = {"SCALAR": 1, "VEC2": 2, "VEC3": 3, "VEC4": 4}
FALLBACK_COLORS = {
    "armor_black": (58, 62, 64),
    "caiman_body_palette": (88, 98, 94),
    "caiman_lamp_emissive": (255, 214, 138),
    "caiman_collision": (120, 120, 120),
}


def load_glb(path):
    data = open(path, "rb").read()
    off = 12
    doc = None
    binary = b""
    while off + 8 <= len(data):
        clen, ctype = struct.unpack_from("<II", data, off)
        body = data[off + 8:off + 8 + clen]
        if ctype == JSON_CHUNK:
            doc = json.loads(body.decode("utf-8"))
        elif ctype == BIN_CHUNK:
            binary = body
        off += 8 + clen
    return doc, binary


def accessor(doc, binary, index):
    acc = doc["accessors"][index]
    view = doc["bufferViews"][acc["bufferView"]]
    fmt, size = COMPONENT[acc["componentType"]]
    n = NCOMP[acc["type"]]
    base = view.get("byteOffset", 0) + acc.get("byteOffset", 0)
    stride = view.get("byteStride") or size * n
    return [struct.unpack_from("<" + fmt * n, binary, base + i * stride)
            for i in range(acc["count"])]


def mat_identity():
    return [[1.0, 0.0, 0.0, 0.0], [0.0, 1.0, 0.0, 0.0],
            [0.0, 0.0, 1.0, 0.0], [0.0, 0.0, 0.0, 1.0]]


def mat_mul(a, b):
    return [[sum(a[r][k] * b[k][c] for k in range(4)) for c in range(4)]
            for r in range(4)]


def node_local(node):
    if "matrix" in node:
        v = node["matrix"]
        return [[v[c * 4 + r] for c in range(4)] for r in range(4)]
    t = node.get("translation", [0.0, 0.0, 0.0])
    s = node.get("scale", [1.0, 1.0, 1.0])
    q = node.get("rotation", [0.0, 0.0, 0.0, 1.0])
    x, y, z, w = q
    rot = [
        [1 - 2 * (y * y + z * z), 2 * (x * y - z * w), 2 * (x * z + y * w), 0.0],
        [2 * (x * y + z * w), 1 - 2 * (x * x + z * z), 2 * (y * z - x * w), 0.0],
        [2 * (x * z - y * w), 2 * (y * z + x * w), 1 - 2 * (x * x + y * y), 0.0],
        [0.0, 0.0, 0.0, 1.0],
    ]
    for r in range(3):
        for c in range(3):
            rot[r][c] *= s[c]
    rot[0][3], rot[1][3], rot[2][3] = t
    return rot


def xform(m, p):
    return (m[0][0] * p[0] + m[0][1] * p[1] + m[0][2] * p[2] + m[0][3],
            m[1][0] * p[0] + m[1][1] * p[1] + m[1][2] * p[2] + m[1][3],
            m[2][0] * p[0] + m[2][1] * p[1] + m[2][2] * p[2] + m[2][3])


def gather(name):
    doc, binary = load_glb(os.path.join(ROOT, "assets", "vehicles", name, name + ".glb"))
    colors = preview_colors()
    colors.update(FALLBACK_COLORS)
    mats = [m.get("name", "") for m in doc["materials"]]
    triangles = []
    hub = None
    radius = 0.0

    def walk(node_index, parent, path):
        nonlocal hub, radius
        node = doc["nodes"][node_index]
        world = mat_mul(parent, node_local(node))
        bare = node.get("name", "")
        path = path + [bare]
        if bare.endswith("_spin"):
            corner = bare[:-5]
            pts = []
            for prim in doc["meshes"][node["mesh"]]["primitives"]:
                pts += [xform(world, p) for p in accessor(doc, binary,
                                                          prim["attributes"]["POSITION"])]
            if pts:
                lo = [min(p[i] for p in pts) for i in range(3)]
                hi = [max(p[i] for p in pts) for i in range(3)]
                radius = max(radius, max((hi[i] - lo[i]) * 0.5 for i in range(3)))
                if corner == "wheel_rl":
                    hub = ((lo[0] + hi[0]) * 0.5, (lo[1] + hi[1]) * 0.5,
                           (lo[2] + hi[2]) * 0.5)
        if "mesh" in node:
            for prim in doc["meshes"][node["mesh"]]["primitives"]:
                attrs = prim["attributes"]
                if "POSITION" not in attrs:
                    continue
                pos = [xform(world, p) for p in accessor(doc, binary, attrs["POSITION"])]
                idx = [i[0] for i in accessor(doc, binary, prim["indices"])]
                mat_name = mats[prim["material"]] if "material" in prim else ""
                color = colors.get(mat_name, (140, 140, 145))
                for t in range(0, len(idx), 3):
                    a, b, c = idx[t], idx[t + 1], idx[t + 2]
                    triangles.append((pos[a], pos[b], pos[c], color))
        for child in node.get("children", []):
            walk(child, world, path)

    for root in doc["scenes"][0]["nodes"]:
        walk(root, mat_identity(), [])
    return triangles, hub, radius


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--out", default=os.path.join(ROOT, "v0.2.3-shots"))
    args = parser.parse_args()
    os.makedirs(args.out, exist_ok=True)
    for name in ("police_car", "bearcat", "caiman"):
        triangles, hub, radius = gather(name)
        if hub is None:
            print(f"{name}: no rear-left wheel")
            continue
        # Rear-left hub, three-quarter from the outside of the flank, slightly
        # above the contact patch so the arch lip and the whole tyre read.
        center = (hub[0], hub[1] + 0.10, hub[2])
        out = os.path.join(args.out, f"{name}_wheel_arch_closeup.png")
        render_view(out, triangles, None, -74.0, 8.0, center, radius * 2.55,
                    width=1000, height=760, fov=30.0)
        print(f"{name}: hub={tuple(round(v, 3) for v in hub)} radius={radius:.3f} -> {out}")


if __name__ == "__main__":
    main()
