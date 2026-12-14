#!/usr/bin/env python3
"""Read a binary FBX 7.x file and report what a game importer would actually get.

This exists to justify asset source decisions with numbers instead of a hunch:
`tools/build_vehicles.py` calls it to compare the uploaded Bearcat FBX against
the OBJ export of the same scene and records the result in the vehicle manifest.

It parses the FBX binary container (nodes, typed properties, deflated arrays),
rebuilds the model hierarchy with Lcl/Geometric transforms, and reports:

  * object counts (meshes, nulls, materials, textures)
  * embedded texture media (Content blocks) vs dangling file references
  * per-mesh vertex/triangle/UV/normal coverage in world space
  * the world-space bounds a naive importer would produce

No third-party Python packages are required.

Usage:
  python3 tools/fbx_probe.py swat.fbx
  python3 tools/fbx_probe.py swat.fbx --json
"""

from __future__ import annotations

import json
import math
import os
import struct
import sys
import zlib

FBX_MAGIC = b"Kaydara FBX Binary  \x00"


# ---------------------------------------------------------------------------
# Binary container
# ---------------------------------------------------------------------------
class Node:
    __slots__ = ("name", "props", "children")

    def __init__(self, name):
        self.name = name
        self.props = []
        self.children = []


def _read_prop(data, off):
    kind = chr(data[off])
    off += 1
    if kind == "Y":
        return struct.unpack_from("<h", data, off)[0], off + 2
    if kind == "C":
        return data[off] != 0, off + 1
    if kind == "I":
        return struct.unpack_from("<i", data, off)[0], off + 4
    if kind == "F":
        return struct.unpack_from("<f", data, off)[0], off + 4
    if kind == "D":
        return struct.unpack_from("<d", data, off)[0], off + 8
    if kind == "L":
        return struct.unpack_from("<q", data, off)[0], off + 8
    if kind in "fdlib":
        count, encoding, clen = struct.unpack_from("<III", data, off)
        off += 12
        raw = data[off:off + clen]
        off += clen
        if encoding == 1:
            raw = zlib.decompress(raw)
        fmt = {"f": "f", "d": "d", "l": "q", "i": "i", "b": "b"}[kind]
        return list(struct.unpack_from("<%d%s" % (count, fmt), raw, 0)), off
    if kind in "SR":
        length = struct.unpack_from("<I", data, off)[0]
        off += 4
        raw = data[off:off + length]
        off += length
        return (raw.decode("utf-8", "replace") if kind == "S" else raw), off
    raise ValueError("unknown FBX property type %r" % kind)


def _read_node(data, off, wide):
    if wide:
        end, nprops, _plen = struct.unpack_from("<QQQ", data, off)
        off += 24
    else:
        end, nprops, _plen = struct.unpack_from("<III", data, off)
        off += 12
    name_len = data[off]
    off += 1
    if end == 0:
        return None, off
    node = Node(data[off:off + name_len].decode("utf-8", "replace"))
    off += name_len
    for _ in range(nprops):
        value, off = _read_prop(data, off)
        node.props.append(value)
    while off < end:
        child, off = _read_node(data, off, wide)
        if child is None:
            break
        node.children.append(child)
    return node, end


def parse_fbx(path):
    data = open(path, "rb").read()
    if data[:21] != FBX_MAGIC:
        raise ValueError("not a binary FBX file")
    version = struct.unpack_from("<I", data, 23)[0]
    wide = version >= 7500
    off = 27
    roots = []
    while off < len(data):
        node, off = _read_node(data, off, wide)
        if node is None:
            break
        roots.append(node)
    return version, roots


# ---------------------------------------------------------------------------
# Transform helpers (column-major 4x4, same layout as FBX/glTF)
# ---------------------------------------------------------------------------
def _ident():
    return [1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0,
            0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0]


def _mul(a, b):
    out = [0.0] * 16
    for row in range(4):
        for col in range(4):
            out[row * 4 + col] = sum(a[row * 4 + k] * b[k * 4 + col] for k in range(4))
    return out


def _translate(t):
    m = _ident()
    m[3], m[7], m[11] = t
    return m


def _scale(s):
    return [s[0], 0.0, 0.0, 0.0, 0.0, s[1], 0.0, 0.0,
            0.0, 0.0, s[2], 0.0, 0.0, 0.0, 0.0, 1.0]


def _rot(axis, deg):
    a = math.radians(deg)
    c, s = math.cos(a), math.sin(a)
    m = _ident()
    if axis == "X":
        m[5], m[6], m[9], m[10] = c, s, -s, c
    elif axis == "Y":
        m[0], m[2], m[8], m[10] = c, -s, s, c
    else:
        m[0], m[1], m[4], m[5] = c, s, -s, c
    return m


def _euler(rot, order="XYZ"):
    m = _ident()
    for axis in order:
        m = _mul(m, _rot(axis, rot["XYZ".index(axis)]))
    return m


def _props70(node):
    out = {}
    for child in node.children:
        if child.name == "Properties70":
            for prop in child.children:
                if prop.name == "P":
                    out[prop.props[0]] = prop.props[4:]
    return out


def _model_matrix(props):
    """Lcl transform plus the Geometric* offsets GTA-style exporters rely on."""
    t = props.get("Lcl Translation", [0.0, 0.0, 0.0])
    r = props.get("Lcl Rotation", [0.0, 0.0, 0.0])
    s = props.get("Lcl Scaling", [1.0, 1.0, 1.0])
    pre = props.get("PreRotation", [0.0, 0.0, 0.0])
    rot_off = props.get("RotationOffset", [0.0, 0.0, 0.0])
    rot_piv = props.get("RotationPivot", [0.0, 0.0, 0.0])
    geo_t = props.get("GeometricTranslation", [0.0, 0.0, 0.0])
    geo_r = props.get("GeometricRotation", [0.0, 0.0, 0.0])
    geo_s = props.get("GeometricScaling", [1.0, 1.0, 1.0])
    m = _translate(t)
    m = _mul(m, _translate(rot_piv))
    m = _mul(m, _euler(pre))
    m = _mul(m, _euler(r))
    m = _mul(m, _translate([-v for v in rot_piv]))
    m = _mul(m, _translate(rot_off))
    m = _mul(m, _scale(s))
    m = _mul(m, _translate(geo_t))
    m = _mul(m, _euler(geo_r))
    m = _mul(m, _scale(geo_s))
    return m


def _apply(m, v):
    x, y, z = v
    return (m[0] * x + m[1] * y + m[2] * z + m[3],
            m[4] * x + m[5] * y + m[6] * z + m[7],
            m[8] * x + m[9] * y + m[10] * z + m[11])


def _layer_arrays(geom):
    verts = pvi = normals = uvs = None
    mat_idx = None
    uv_indexed = False
    for child in geom.children:
        if child.name == "Vertices":
            verts = child.props[0]
        elif child.name == "PolygonVertexIndex":
            pvi = child.props[0]
        elif child.name == "LayerElementNormal":
            for sub in child.children:
                if sub.name == "Normals":
                    normals = sub.props[0]
        elif child.name == "LayerElementUV":
            for sub in child.children:
                if sub.name == "UV":
                    uvs = sub.props[0]
                elif sub.name == "UVIndex":
                    uv_indexed = True
        elif child.name == "LayerElementMaterial":
            for sub in child.children:
                if sub.name == "Materials":
                    mat_idx = sub.props[0]
    return verts, pvi, normals, uvs, mat_idx, uv_indexed


# ---------------------------------------------------------------------------
# Scene summary
# ---------------------------------------------------------------------------
def probe(path):
    version, roots = parse_fbx(path)
    objects = next((r for r in roots if r.name == "Objects"), None)
    conns = next((r for r in roots if r.name == "Connections"), None)
    if objects is None or conns is None:
        raise ValueError("FBX has no Objects/Connections section")

    models, geoms, materials, videos, textures = {}, {}, {}, {}, {}
    nulls = set()
    for node in objects.children:
        if not node.props:
            continue
        oid = node.props[0]
        name = str(node.props[1]).split("\x00")[0]
        if node.name == "Model":
            models[oid] = (name, node)
            if str(node.props[2]) == "Null":
                nulls.add(oid)
        elif node.name == "Geometry":
            geoms[oid] = (name, node)
        elif node.name == "Material":
            materials[oid] = (name, node)
        elif node.name == "Video":
            videos[oid] = (name, node)
        elif node.name == "Texture":
            textures[oid] = (name, node)

    parent, geo_of, mat_of = {}, {}, {}
    for conn in conns.children:
        if len(conn.props) < 3 or conn.props[0] != "OO":
            continue
        child, par = conn.props[1], conn.props[2]
        if par in models:
            if child in models:
                parent[child] = par
            elif child in geoms:
                geo_of[par] = child
            elif child in materials:
                mat_of.setdefault(par, []).append(child)

    memo = {}

    def world(oid):
        if oid in memo:
            return memo[oid]
        m = _model_matrix(_props70(models[oid][1]))
        if oid in parent:
            m = _mul(world(parent[oid]), m)
        memo[oid] = m
        return m

    lo = [float("inf")] * 3
    hi = [float("-inf")] * 3
    meshes = []
    total_v = total_tri = 0
    uv_meshes = normal_meshes = 0
    for oid, (name, node) in models.items():
        if oid in nulls or oid not in geo_of:
            continue
        verts, pvi, normals, uvs, mat_idx, uv_indexed = _layer_arrays(geoms[geo_of[oid]][1])
        if not verts or not pvi:
            continue
        tris = sum(1 for i in pvi if i < 0)
        m = world(oid)
        ml = [float("inf")] * 3
        mh = [float("-inf")] * 3
        for i in range(0, len(verts), 3):
            p = _apply(m, (verts[i], verts[i + 1], verts[i + 2]))
            for k in range(3):
                ml[k] = min(ml[k], p[k])
                mh[k] = max(mh[k], p[k])
                lo[k] = min(lo[k], p[k])
                hi[k] = max(hi[k], p[k])
        nv = len(verts) // 3
        total_v += nv
        total_tri += tris
        uv_meshes += 1 if uvs else 0
        normal_meshes += 1 if normals else 0
        meshes.append({
            "name": name,
            "vertices": nv,
            "triangles": tris,
            "uvs": bool(uvs),
            "uv_indexed": uv_indexed,
            "normals": bool(normals),
            "materials": len(mat_of.get(oid, [])),
            "scale": round(_props70(node).get("Lcl Scaling", [1.0, 1.0, 1.0])[0], 4),
            "bounds_min": [round(v, 3) for v in ml],
            "bounds_max": [round(v, 3) for v in mh],
        })

    embedded = 0
    dangling = []
    for _oid, (name, node) in videos.items():
        content = next((c for c in node.children if c.name == "Content"), None)
        if content is not None and content.props and content.props[0]:
            embedded += 1
        else:
            fname = ""
            for child in node.children:
                if child.name in ("RelativeFilename", "Filename"):
                    fname = fname or str(child.props[0])
            dangling.append(fname)

    meshes.sort(key=lambda m: -m["triangles"])
    return {
        "path": os.path.basename(path),
        "fbx_version": version,
        "models": len(models),
        "mesh_models": len(meshes),
        "null_models": len(nulls),
        "geometries": len(geoms),
        "materials": len(materials),
        "textures": len(textures),
        "videos": len(videos),
        "embedded_media": embedded,
        "dangling_media": dangling,
        "total_vertices": total_v,
        "total_triangles": total_tri,
        "meshes_with_uv": uv_meshes,
        "meshes_with_normals": normal_meshes,
        "naive_import_bounds_size": [round(hi[k] - lo[k], 2) for k in range(3)],
        "meshes": meshes,
    }


def main():
    if len(sys.argv) < 2:
        print(__doc__)
        return 2
    as_json = "--json" in sys.argv
    path = next(a for a in sys.argv[1:] if not a.startswith("-"))
    info = probe(path)
    if as_json:
        print(json.dumps(info, indent=2))
        return 0
    print(f"{info['path']}  FBX {info['fbx_version']}")
    print(f"  models={info['models']} (mesh {info['mesh_models']}, null {info['null_models']}) "
          f"geometries={info['geometries']} materials={info['materials']} textures={info['textures']}")
    print(f"  vertices={info['total_vertices']} triangles={info['total_triangles']} "
          f"uv={info['meshes_with_uv']}/{info['mesh_models']} normals={info['meshes_with_normals']}/{info['mesh_models']}")
    print(f"  texture media: {info['embedded_media']} embedded, {len(info['dangling_media'])} dangling references")
    for name in info["dangling_media"][:5]:
        print(f"    - {name}")
    print(f"  naive import bounds size (FBX units): {info['naive_import_bounds_size']}")
    print("  largest meshes:")
    for mesh in info["meshes"][:8]:
        print(f"    {mesh['name']:<18} v={mesh['vertices']:<6} tri={mesh['triangles']:<6} "
              f"uv={mesh['uvs']} nrm={mesh['normals']} lcl_scale={mesh['scale']} "
              f"size={[round(mesh['bounds_max'][k] - mesh['bounds_min'][k], 2) for k in range(3)]}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
