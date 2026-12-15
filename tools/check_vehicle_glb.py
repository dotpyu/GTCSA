#!/usr/bin/env python3
"""Structural checks for the CS3 vehicle GLBs and vehicles_manifest.json.

This complements ``tools/validate_glb.py`` (which checks the GLB container,
accessors, images and PBR material slots).  Here we verify the vehicle
blueprint that gameplay/tools rely on:

  * required wheel pivots (wheel_fl/fr/rl/rr and the 6x6 ml/mr pair) with
    ``*_spin`` children,
  * light-bar/head/tail lamp slots,
  * LOD0, LOD1 and collision scenes,
  * +Y up, nose at -Z, origin at the ground centre, tyres on y=0,
  * manifest dimensions, triangle/draw-call counts and attribution files.

Usage:
  python3 tools/check_vehicle_glb.py assets/vehicles/caiman/caiman.glb
  python3 tools/check_vehicle_glb.py            # checks every manifest GLB

Exit status is non-zero when any check fails.
"""

from __future__ import annotations

import json
import math
import os
import struct
import sys

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
MANIFEST = os.path.join(ROOT, "assets", "vehicles", "vehicles_manifest.json")
JSON_CHUNK = 0x4E4F534A
BIN_CHUNK = 0x004E4942
COMPONENT = {5120: ("b", 1), 5121: ("B", 1), 5122: ("h", 2), 5123: ("H", 2),
             5125: ("I", 4), 5126: ("f", 4)}
NCOMP = {"SCALAR": 1, "VEC2": 2, "VEC3": 3, "VEC4": 4, "MAT4": 16}


class Check:
    def __init__(self, path):
        self.path = path
        self.errors = []
        self.notes = []

    def fail(self, msg):
        self.errors.append(msg)

    def ok(self):
        return not self.errors


def load_glb(path):
    data = open(path, "rb").read()
    if len(data) < 20:
        raise ValueError("file too short")
    magic, version, length = struct.unpack_from("<III", data, 0)
    if magic != 0x46546C67 or version != 2 or length != len(data):
        raise ValueError("bad GLB header")
    off = 12
    doc = None
    binary = b""
    while off + 8 <= len(data):
        clen, ctype = struct.unpack_from("<II", data, off)
        body = data[off + 8:off + 8 + clen]
        if len(body) != clen:
            raise ValueError("truncated chunk")
        if ctype == JSON_CHUNK:
            doc = json.loads(body.decode("utf-8"))
        elif ctype == BIN_CHUNK:
            binary = body
        off += 8 + clen
    if doc is None:
        raise ValueError("missing JSON chunk")
    return doc, binary, len(data)


def accessor(doc, binary, index):
    acc = doc["accessors"][index]
    view = doc["bufferViews"][acc["bufferView"]]
    ctype = acc["componentType"]
    fmt, size = COMPONENT[ctype]
    n = NCOMP[acc["type"]]
    base = view.get("byteOffset", 0) + acc.get("byteOffset", 0)
    stride = view.get("byteStride") or size * n
    out = []
    for i in range(acc["count"]):
        out.append(struct.unpack_from("<" + fmt * n, binary, base + i * stride))
    return out


def mat_identity():
    return [[1.0, 0.0, 0.0, 0.0], [0.0, 1.0, 0.0, 0.0],
            [0.0, 0.0, 1.0, 0.0], [0.0, 0.0, 0.0, 1.0]]


def mat_mul(a, b):
    return [[sum(a[r][k] * b[k][c] for k in range(4)) for c in range(4)]
            for r in range(4)]


def node_local(node):
    m = mat_identity()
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


def scene_instances(doc, binary, scene_index):
    scene = doc["scenes"][scene_index]
    out = []

    def walk(node_index, parent):
        node = doc["nodes"][node_index]
        world = mat_mul(parent, node_local(node))
        if "mesh" in node:
            mesh = doc["meshes"][node["mesh"]]
            pos = accessor(doc, binary, mesh["primitives"][0]["attributes"]["POSITION"])
            pts = [xform(world, p) for p in pos]
            out.append((node, mesh, pts))
        for ch in node.get("children", []):
            walk(ch, world)

    for root in scene.get("nodes", []):
        walk(root, mat_identity())
    return out


def bounds(points):
    mn = [min(p[i] for p in points) for i in range(3)]
    mx = [max(p[i] for p in points) for i in range(3)]
    return mn, mx


def check_glb(path, entry):
    ck = Check(path)
    if not os.path.isfile(path):
        ck.fail(f"missing GLB {path}")
        return ck
    doc, binary, nbytes = load_glb(path)
    if doc.get("asset", {}).get("version") != "2.0":
        ck.fail("asset.version != 2.0")
    nodes = doc.get("nodes", [])
    by_name = {n.get("name"): (i, n) for i, n in enumerate(nodes)}
    scenes = doc.get("scenes", [])
    if len(scenes) < 3:
        ck.fail(f"expected >=3 scenes (LOD0/LOD1/Collision), found {len(scenes)}")
    scene_names = [s.get("name") for s in scenes]
    for required in ("Caiman_LOD0", "Caiman_LOD1", "Caiman_Collision"):
        if required not in scene_names:
            ck.fail(f"missing scene {required}")

    # --- wheels -----------------------------------------------------------
    wheel_names = ["wheel_fl", "wheel_fr", "wheel_rl", "wheel_rr",
                   "wheel_ml", "wheel_mr"]
    for name in wheel_names:
        if name not in by_name:
            ck.fail(f"missing wheel pivot {name}")
            continue
        _, pivot = by_name[name]
        children = [nodes[c] for c in pivot.get("children", [])]
        spin = [c for c in children if c.get("name") == name + "_spin"]
        if not spin:
            ck.fail(f"{name} has no {name}_spin child")
        elif "mesh" not in spin[0]:
            ck.fail(f"{name}_spin has no wheel mesh")
        if "translation" not in pivot:
            ck.fail(f"{name} has no hub translation")
    for name in ("wheel_fl", "wheel_fr", "wheel_ml", "wheel_mr", "wheel_rl", "wheel_rr"):
        if name in by_name and not by_name[name][1].get("extras", {}).get("steer", False) == (name[6] == "f"):
            ck.fail(f"{name} steer flag inconsistent with axle")

    # --- lamp slots -------------------------------------------------------
    slot_names = [n.get("name") for n in nodes
                  if n.get("extras", {}).get("role") == "lamp_slot"]
    for prefix in ("lamp_lightbar", "lamp_head", "lamp_tail"):
        if not any(s.startswith(prefix) for s in slot_names):
            ck.fail(f"missing {prefix} slot")
    for slot in ("lamp_head_l", "lamp_head_r"):
        if slot in by_name and by_name[slot][1].get("translation", [0, 0, 1])[2] >= 0:
            ck.fail(f"{slot} is not on the -Z nose side")
    for slot in ("lamp_tail_l", "lamp_tail_r"):
        if slot in by_name and by_name[slot][1].get("translation", [0, 0, -1])[2] <= 0:
            ck.fail(f"{slot} is not on the +Z rear side")

    root = by_name.get("Caiman")
    if root is None:
        ck.fail("missing Caiman root node")
    else:
        ex = root[1].get("extras", {})
        if ex.get("up_axis") != "+Y":
            ck.fail("root extras up_axis is not +Y")
        if ex.get("forward_axis") != "-Z":
            ck.fail("root extras forward_axis is not -Z")
        if ex.get("units") != "metres":
            ck.fail("root extras units is not metres")
        if len(ex.get("wheels", [])) != 6:
            ck.fail("root extras should list 6 wheel hubs")

    # --- LOD / collision --------------------------------------------------
    lod_entries = [(i, n) for i, n in enumerate(nodes)
                   if n.get("extras", {}).get("role") == "body_lod1"]
    if not lod_entries:
        ck.fail("missing LOD1 node")
    col_entries = [(i, n) for i, n in enumerate(nodes)
                   if n.get("extras", {}).get("role") == "collision_proxy"]
    if not col_entries:
        ck.fail("missing collision_proxy node")
    elif not col_entries[0][1].get("extras", {}).get("shape") == "box":
        ck.fail("collision proxy is not a box")

    # --- stats ------------------------------------------------------------
    mesh_prims = {m.get("name"): len(m.get("primitives", [])) for m in doc.get("meshes", [])}
    for name, count in mesh_prims.items():
        if count != 1:
            ck.fail(f"mesh {name} has {count} primitives (expected 1)")
    tri_counts = {m.get("name"): sum(
        doc["accessors"][p["indices"]]["count"] // 3 for p in m["primitives"])
        for m in doc.get("meshes", [])}
    if tri_counts.get("collision_proxy") != 12:
        ck.fail(f"collision proxy is {tri_counts.get('collision_proxy')} tris, expected 12")
    if tri_counts.get("lod1", 0) <= 0:
        ck.fail("LOD1 mesh is empty")
    elif tri_counts.get("lod1", 0) >= tri_counts.get("body", 0) * 0.5:
        ck.fail("LOD1 is not decimated relative to LOD0 body")

    # --- transforms / stance ---------------------------------------------
    idx0 = scene_names.index("Caiman_LOD0")
    inst = scene_instances(doc, binary, idx0)
    body = [pts for node, mesh, pts in inst if node.get("name") == "body"]
    wheels = [pts for node, mesh, pts in inst
              if node.get("name", "").endswith("_spin")]
    if not body or not wheels:
        ck.fail("LOD0 scene is missing body/wheel instances")
    else:
        bmn, bmx = bounds(body[0])
        allpts = [p for _, _, pts in inst for p in pts]
        mn, mx = bounds(allpts)
        if abs(mn[1]) > 1e-3:
            ck.fail(f"tyre contact patch not on y=0 (min y={mn[1]:.4f})")
        if abs((mn[0] + mx[0]) * 0.5) > 1e-3:
            ck.fail(f"origin is not centred on X (centre={((mn[0]+mx[0])*0.5):.4f})")
        if abs((mn[2] + mx[2]) * 0.5) > 1e-3:
            ck.fail(f"origin is not centred on Z (centre={((mn[2]+mx[2])*0.5):.4f})")
        if bmn[2] >= 0.0:
            ck.fail("body should extend to the -Z nose side")
        dims = (mx[0] - mn[0], mx[1] - mn[1], mx[2] - mn[2])
        entry_dims = entry.get("dimensions_m", {})
        expected = (entry_dims.get("width_m"), entry_dims.get("height_m"),
                    entry_dims.get("length_m"))
        for got, want, label in zip(dims, expected, ("width", "height", "length")):
            if want is None or abs(got - want) > 0.02:
                ck.fail(f"{label} {got:.3f} != manifest {want}")

    # --- manifest counts --------------------------------------------------
    if entry is not None:
        wheel_instances = sum(1 for n, _, _ in inst if n.get("name", "").endswith("_spin"))
        lamp_instances = sum(1 for n, _, _ in inst if n.get("name") == "lamps")
        lod0_tris = (tri_counts.get("body", 0)
                     + tri_counts.get("wheel", 0) * wheel_instances
                     + tri_counts.get("lamps", 0) * lamp_instances)
        if entry.get("triangles", {}).get("lod0") != lod0_tris:
            ck.fail(f"manifest lod0 triangles {entry.get('triangles', {}).get('lod0')} "
                    f"!= GLB {lod0_tris}")
        if entry.get("triangles", {}).get("lod1") != tri_counts.get("lod1"):
            ck.fail("manifest lod1 triangles do not match GLB")
        if entry.get("glb_bytes") != nbytes:
            ck.fail(f"manifest glb_bytes {entry.get('glb_bytes')} != {nbytes}")
        draw = 1 + wheel_instances + lamp_instances
        if entry.get("draw_calls", {}).get("lod0") != draw:
            ck.fail(f"manifest lod0 draw_calls {entry.get('draw_calls', {}).get('lod0')} "
                    f"!= {draw}")
        if entry.get("draw_calls", {}).get("total") != draw + 2:
            ck.fail("manifest total draw_calls should be lod0 + lod1 + collision")
        lic = os.path.join(ROOT, "assets", "vehicles", entry.get("license_file", ""))
        if not os.path.isfile(lic):
            ck.fail(f"missing license file {entry.get('license_file')}")
        else:
            text = open(lic, encoding="utf-8").read()
            for token in ("CGTrader Royalty Free", "no AI", "soukousya",
                          entry.get("source", {}).get("url", "")):
                if token and token not in text:
                    ck.fail(f"license file missing required text: {token}")
        for key in ("albedo", "rough"):
            p = os.path.join(ROOT, "assets", "vehicles", entry.get(key, ""))
            if not os.path.isfile(p):
                ck.fail(f"missing {key} sidecar {entry.get(key)}")
        for prev in entry.get("previews", []):
            p = os.path.join(ROOT, "assets", "vehicles", prev)
            if not os.path.isfile(p):
                ck.fail(f"missing preview {prev}")

    ck.notes.append(f"{nbytes} bytes, {len(doc.get('meshes', []))} meshes, "
                    f"{len(doc.get('materials', []))} materials")
    return ck


def main():
    targets = [a for a in sys.argv[1:] if not a.startswith("-")]
    manifest = None
    if os.path.isfile(MANIFEST):
        with open(MANIFEST, encoding="utf-8") as f:
            manifest = json.load(f)
    entries = {}
    if manifest:
        for e in manifest.get("vehicles", []):
            entries[os.path.abspath(os.path.join(ROOT, "assets", "vehicles", e["glb"]))] = e
    if not targets:
        targets = sorted(entries)
    if not targets:
        print("no vehicle GLBs found")
        return 1
    failures = 0
    for path in targets:
        entry = entries.get(os.path.abspath(path))
        ck = check_glb(path, entry)
        if ck.ok():
            print(f"[PASS] {os.path.relpath(path, ROOT)}  ({'; '.join(ck.notes)})")
        else:
            failures += 1
            print(f"[FAIL] {os.path.relpath(path, ROOT)}")
            for err in ck.errors:
                print(f"       - {err}")
    print(f"{len(targets)} vehicle GLB(s) checked, {failures} failed")
    return 1 if failures else 0


if __name__ == "__main__":
    sys.exit(main())
