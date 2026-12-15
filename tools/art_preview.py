#!/usr/bin/env python3
"""CPU dry-clay preview for kit/GLB review (v0.2.4 H5/H6).

Renders an OBJ dumped by the Rust kit test or a GLB candidate with the same
neutral staging as `tools/audit_hk_assets.py`: 1 m checker floor, 1.8 m figure,
flat neutral light. This is evidence for an art review, not an in-game capture:
it has no PBR, no shadows and no HUD.

Usage:
  python3 tools/art_preview.py --obj /tmp/frontage_lod0.obj --out captures/v0.2.4-art/h5_frontage_lod0.png
  python3 tools/art_preview.py --glb assets/models/hk_cc0/Market_Day.glb --out /tmp/market.png
"""

from __future__ import annotations

import argparse
import os
import sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))

from audit_hk_assets import ROOT, gltf_triangles, render_stage  # noqa: E402


def read_obj(path: str) -> list:
    verts = []
    triangles = []
    with open(path, "r", encoding="utf-8") as handle:
        for line in handle:
            if line.startswith("v "):
                _, x, y, z = line.split()[:4]
                verts.append((float(x), float(y), float(z)))
            elif line.startswith("f "):
                indices = [int(part.split("/")[0]) - 1 for part in line.split()[1:]]
                for i in range(1, len(indices) - 1):
                    triangles.append([verts[indices[0]], verts[indices[i]], verts[indices[i + 1]]])
    return triangles


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--obj")
    parser.add_argument("--glb")
    parser.add_argument("--out", required=True)
    parser.add_argument("--title", default=None)
    parser.add_argument("--subtitle", default="")
    args = parser.parse_args()

    if args.obj:
        triangles = read_obj(args.obj)
        title = args.title or os.path.basename(args.obj)
    elif args.glb:
        path = args.glb if os.path.isabs(args.glb) else os.path.join(ROOT, args.glb)
        triangles = gltf_triangles(path)
        title = args.title or os.path.relpath(path, ROOT)
    else:
        raise SystemExit("pass --obj or --glb")

    subtitle = args.subtitle or f"{len(triangles):,} triangles, neutral clay, dry"
    os.makedirs(os.path.dirname(os.path.abspath(args.out)), exist_ok=True)
    render_stage(triangles, args.out, title, subtitle)
    print(f"{args.out}: {len(triangles):,} triangles")
    return 0


if __name__ == "__main__":
    sys.exit(main())
