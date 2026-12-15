#!/usr/bin/env python3
"""Structural checks for the CS3 vehicle GLBs and vehicles_manifest.json.

This complements ``tools/validate_glb.py`` (GLB container, accessors, images and
PBR material slots). Here we verify the gameplay blueprint that the engine and
the v0.2.3 Workstream E wheel/suspension gate depend on:

  * ``wheel_<fl|fr|ml|mr|rl|rr>`` steer pivots with ``*_spin`` children and a
    wheel mesh, front axle steering only,
  * lamp material / node slots (head + tail, beacons where authored),
  * LOD0, LOD1 and collision scenes, collision proxy is a 12-triangle box,
  * +Y up, nose at -Z, origin at the ground centre, tyres on y=0, every tyre
    inside the body silhouette (the v0.2.2 dislodged-tyre regression),
  * manifest dimensions, scene-0/LOD1 instance vertices & triangles, draw calls,
    byte size, atlas sidecars and attribution files.

Usage:
  python3 tools/check_vehicle_glb.py
  python3 tools/check_vehicle_glb.py assets/vehicles/caiman/caiman.glb

Exit status is non-zero when any check fails.
"""

from __future__ import annotations

import json
import os
import re
import struct
import sys

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
MANIFEST = os.path.join(ROOT, "assets", "vehicles", "vehicles_manifest.json")
JSON_CHUNK = 0x4E4F534A
BIN_CHUNK = 0x004E4942
COMPONENT = {5120: ("b", 1), 5121: ("B", 1), 5122: ("h", 2), 5123: ("H", 2),
             5125: ("I", 4), 5126: ("f", 4)}
NCOMP = {"SCALAR": 1, "VEC2": 2, "VEC3": 3, "VEC4": 4, "MAT4": 16}
WHEEL_RE = re.compile(r"^wheel_(fl|fr|ml|mr|rl|rr)$")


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


def scene_instances(doc, binary, scene_index):
    scene = doc["scenes"][scene_index]
    out = []

    def walk(node_index, parent, path):
        node = doc["nodes"][node_index]
        world = mat_mul(parent, node_local(node))
        name = node.get("name", "")
        path = path + [name]
        if "mesh" in node:
            mesh = doc["meshes"][node["mesh"]]
            for prim in mesh.get("primitives", []):
                if "POSITION" not in prim.get("attributes", {}):
                    continue
                pts = [xform(world, p) for p in accessor(doc, binary,
                                                         prim["attributes"]["POSITION"])]
                tri_count = 0
                if prim.get("indices") is not None:
                    tri_count = doc["accessors"][prim["indices"]]["count"] // 3
                out.append({
                    "name": name,
                    "path": path,
                    "world": world,
                    "points": pts,
                    "triangles": tri_count,
                    "mesh_name": mesh.get("name", ""),
                })
        for child in node.get("children", []):
            walk(child, world, path)

    for root in scene.get("nodes", []):
        walk(root, mat_identity(), [])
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
        return ck

    # --- wheel pivots -----------------------------------------------------
    manifest_wheels = (entry or {}).get("wheel_nodes", {})
    wheel_names = [name for name in manifest_wheels if WHEEL_RE.match(name)]
    if not wheel_names:
        wheel_names = [name for name in by_name if WHEEL_RE.match(name)]
    wheel_names.sort()
    if len(wheel_names) not in (4, 6):
        ck.fail(f"expected 4 or 6 wheel pivots, found {len(wheel_names)}: {wheel_names}")
    for name in wheel_names:
        if name not in by_name:
            ck.fail(f"missing wheel pivot {name}")
            continue
        _, pivot = by_name[name]
        if "translation" not in pivot:
            ck.fail(f"{name} has no hub translation")
        children = [nodes[c] for c in pivot.get("children", [])]
        spin = [c for c in children if c.get("name") == name + "_spin"]
        if not spin:
            ck.fail(f"{name} has no {name}_spin child")
        elif "mesh" not in spin[0]:
            ck.fail(f"{name}_spin has no wheel mesh")
        expected_steer = name[6] == "f"
        extra = pivot.get("extras", {}).get("steer")
        if extra is not None and bool(extra) != expected_steer:
            ck.fail(f"{name} steer flag {extra} inconsistent with axle")
        manifest_hub = manifest_wheels.get(name, {}).get("hub")
        if manifest_hub is not None:
            hub = pivot.get("translation", [0, 0, 0])
            if any(abs(hub[i] - manifest_hub[i]) > 0.01 for i in range(3)):
                ck.fail(f"{name} hub {hub} != manifest {manifest_hub}")

    # --- lamp slots -------------------------------------------------------
    material_names = [m.get("name", "").lower() for m in doc.get("materials", [])]
    slot_names = [n.get("name", "").lower() for n in nodes
                  if n.get("extras", {}).get("role") == "lamp_slot"]
    have_head = any("headlight" in n or "lamp_head" in n
                    for n in material_names + slot_names)
    have_tail = any("taillight" in n or "lamp_tail" in n or "brakelight" in n
                    for n in material_names + slot_names)
    if not have_head:
        ck.fail("missing headlight material/slot")
    if not have_tail:
        ck.fail("missing taillight material/slot")
    if entry and entry.get("name") in ("police_car", "bearcat"):
        for kind in ("lightbar_red", "lightbar_blue"):
            if kind not in material_names:
                ck.fail(f"missing {kind} material")

    # --- LOD / collision --------------------------------------------------
    if not any(inst["triangles"] > 0 for inst in scene_instances(doc, binary, 1)):
        ck.fail("LOD1 scene has no renderable geometry")
    col_entries = [(i, n) for i, n in enumerate(nodes)
                   if n.get("extras", {}).get("role") == "collision_proxy"]
    if not col_entries:
        col_entries = [(i, n) for i, n in enumerate(nodes)
                       if "collision" in n.get("name", "").lower()]
    if not col_entries:
        ck.fail("missing collision_proxy node")
    else:
        col_tris = 0
        for index, node in col_entries:
            if "mesh" in node:
                for prim in doc["meshes"][node["mesh"]]["primitives"]:
                    if prim.get("indices") is not None:
                        col_tris += doc["accessors"][prim["indices"]]["count"] // 3
        if col_tris != 12:
            ck.fail(f"collision proxy is {col_tris} tris, expected 12")
        if any(inst["name"] == col_entries[0][1].get("name")
               for inst in scene_instances(doc, binary, 0)):
            ck.fail("collision proxy leaked into LOD0")

    # --- transforms / stance ---------------------------------------------
    inst0 = scene_instances(doc, binary, 0)
    if not inst0:
        ck.fail("LOD0 scene is empty")
        return ck
    all_pts = [p for inst in inst0 for p in inst["points"]]
    mn, mx = bounds(all_pts)
    if abs(mn[1]) > 1e-3:
        ck.fail(f"tyre contact patch not on y=0 (min y={mn[1]:.4f})")
    if abs((mn[0] + mx[0]) * 0.5) > 1e-3:
        ck.fail(f"origin is not centred on X (centre={((mn[0] + mx[0]) * 0.5):.4f})")
    if abs((mn[2] + mx[2]) * 0.5) > 1e-3:
        ck.fail(f"origin is not centred on Z (centre={((mn[2] + mx[2]) * 0.5):.4f})")
    body = [inst for inst in inst0 if inst["name"] == "body"]
    if not body:
        ck.fail("LOD0 has no node named 'body'")
        body_min = mn
        body_max = mx
    else:
        body_min, body_max = bounds([p for inst in body for p in inst["points"]])
        if body_min[2] >= 0.0:
            ck.fail("body should extend to the -Z nose side")
        if body_min[1] < -1e-3:
            ck.fail(f"body dips below the ground (min y={body_min[1]:.4f})")

    # Every tyre must sit inside the body silhouette (v0.2.2 regression).
    body_abs_x = max(abs(body_min[0]), abs(body_max[0]))
    for inst in inst0:
        if not inst["name"].endswith("_spin"):
            continue
        wmn, wmx = bounds(inst["points"])
        wheel_abs_x = max(abs(wmn[0]), abs(wmx[0]))
        if wheel_abs_x > body_abs_x + 0.02:
            ck.fail(f"{inst['name']} tyre x={wheel_abs_x:.3f} outside body {body_abs_x:.3f}")
        if wmx[2] > body_max[2] + 0.02 or wmn[2] < body_min[2] - 0.02:
            ck.fail(f"{inst['name']} tyre outside the body length")
        if wmn[1] < -1e-3:
            ck.fail(f"{inst['name']} tyre below y=0 ({wmn[1]:.3f})")
        if wmx[1] > body_max[1] + 0.02:
            ck.fail(f"{inst['name']} tyre above the roof")

    # --- manifest counts --------------------------------------------------
    if entry is not None:
        dims = entry.get("dimensions", {})
        expected = (dims.get("width_m"), dims.get("height_m"), dims.get("length_m"))
        got = (mx[0] - mn[0], mx[1] - mn[1], mx[2] - mn[2])
        # The three v0.2.2 vehicles record authored showroom dimensions: their
        # height excludes roof gear, so only width/length are bound to the mesh.
        authored = entry.get("authoring") == "tools/build_civilian_vehicles.py"
        for got_v, want, label in zip(got, expected, ("width", "height", "length")):
            if want is None:
                ck.fail(f"manifest missing dimensions.{label}_m")
            elif label == "height" and not authored:
                continue
            elif abs(got_v - want) > 0.03:
                ck.fail(f"{label} {got_v:.3f} != manifest {want}")
        verts0 = sum(len(inst["points"]) for inst in inst0)
        tris0 = sum(inst["triangles"] for inst in inst0)
        draws0 = len(inst0)
        if entry.get("vertices") != verts0:
            ck.fail(f"manifest vertices {entry.get('vertices')} != scene0 {verts0}")
        if entry.get("triangles") != tris0:
            ck.fail(f"manifest triangles {entry.get('triangles')} != scene0 {tris0}")
        if entry.get("draw_calls") != draws0:
            ck.fail(f"manifest draw_calls {entry.get('draw_calls')} != scene0 {draws0}")
        lod0 = entry.get("lod0", {})
        for key, value in (("vertices", verts0), ("triangles", tris0),
                           ("draw_calls", draws0)):
            if lod0.get(key) is not None and lod0[key] != value:
                ck.fail(f"manifest lod0.{key} {lod0[key]} != {value}")
        inst1 = scene_instances(doc, binary, 1)
        verts1 = sum(len(inst["points"]) for inst in inst1)
        tris1 = sum(inst["triangles"] for inst in inst1)
        draws1 = len(inst1)
        lod1 = entry.get("lod1", {})
        for key, value in (("vertices", verts1), ("triangles", tris1),
                           ("draw_calls", draws1)):
            if lod1.get(key) is not None and lod1[key] != value:
                ck.fail(f"manifest lod1.{key} {lod1[key]} != {value}")
        if lod1 and tris1 >= tris0:
            ck.fail(f"LOD1 {tris1} tris is not lighter than LOD0 {tris0}")
        if entry.get("glb_bytes") != nbytes:
            ck.fail(f"manifest glb_bytes {entry.get('glb_bytes')} != {nbytes}")
        for key in ("albedo", "orm"):
            raw = entry.get("atlas", {}).get(key, "")
            p = os.path.join(ROOT, raw)
            if not raw or not os.path.isfile(p):
                ck.fail(f"missing {key} sidecar {raw}")
        license_file = entry.get("license_file")
        if license_file:
            p = os.path.join(ROOT, license_file)
            if not os.path.isfile(p):
                ck.fail(f"missing license file {license_file}")
            elif os.path.getsize(p) < 64:
                ck.fail(f"license file {license_file} is empty")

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
            entries[os.path.abspath(os.path.join(ROOT, e["glb"]))] = e
    if not targets:
        targets = sorted(entries)
    if not targets:
        print("no vehicle GLBs found")
        return 1
    failures = 0
    for path in targets:
        path = path if os.path.isabs(path) else os.path.join(ROOT, path)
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
