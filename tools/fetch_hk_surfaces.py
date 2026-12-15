#!/usr/bin/env python3
"""H4: fetch and pack the three *missing* CC0 surface families.

Only surfaces the twelve shipped `hk_facades` packs do not cover are sourced:

* `stained_soffit`   — cast concrete soffit with water staining under a canopy;
* `asphalt_repair`   — patched, lighter asphalt for utility trenches;
* `aged_enamel`      — painted/enamelled metal for sign housings and posts.

Every input is an individual ambientCG asset page, CC0 1.0.  The script records
the upstream id, page URL, licence, zip and per-file SHA-256, the physical tile
extent and the normal-map convention next to the derived files, so the runtime
namespace can be rebuilt and audited without trusting a download.

Does not modify `assets/textures/hk_facades/` (the shipped twelve) and does not
touch the OSM attribution in `assets/maps/hk_downtown/ATTRIBUTION.md`.

Usage:
  python3 tools/fetch_hk_surfaces.py                 # download + derive + manifest
  python3 tools/fetch_hk_surfaces.py --check         # verify hashes only
  python3 tools/fetch_hk_surfaces.py --cache DIR     # keep the downloaded zips
"""

from __future__ import annotations

import argparse
import hashlib
import io
import json
import os
import sys
import urllib.request
import zipfile

from PIL import Image

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
OUT_ROOT = os.path.join(ROOT, "assets/textures/hk_surfaces")
MANIFEST = os.path.join(OUT_ROOT, "surfaces_manifest.json")
API = "https://ambientcg.com/api/v2/full_json?id={asset}&include=downloadData,displayData,labelData"
LICENCE = "CC0-1.0"
AUTHOR = "ambientCG / Lennart Demes"
FETCHED = "2026-12-16"

# runtime id, upstream ambientCG id, family, physical tile extent (m), why it exists
SURFACES = [
    {
        "id": "stained_soffit",
        "upstream_id": "Concrete036",
        "family": "cast concrete soffit, old and stained",
        "metres_per_tile": 2.5,
        "use": "soffit / canopy underside under the market approach, drip-stained",
    },
    {
        "id": "asphalt_repair",
        "upstream_id": "Asphalt031",
        "family": "patched asphalt, lighter aggregate",
        "metres_per_tile": 2.0,
        "use": "trench repairs and utility cuts across the tram lane",
    },
    {
        "id": "aged_enamel",
        "upstream_id": "PaintedMetal004",
        "family": "painted / enamelled sheet metal",
        "metres_per_tile": 1.0,
        "use": "sign housings, brackets, meter cabinets, enamel posts",
    },
]

DERIVED = {
    "albedo.jpg": 1024,
    "normal.jpg": 1024,
    "roughness.jpg": 1024,
    "rough.jpg": 512,
    "albedo_low.jpg": 128,
    "normal_low.jpg": 128,
    "rough_low.jpg": 128,
}


def sha256_bytes(data: bytes) -> str:
    return hashlib.sha256(data).hexdigest()


def sha256_file(path: str) -> str:
    with open(path, "rb") as handle:
        return sha256_bytes(handle.read())


def http_get(url: str) -> bytes:
    request = urllib.request.Request(url, headers={"User-Agent": "GTCSA-art-toolchain/1.0"})
    with urllib.request.urlopen(request, timeout=180) as response:
        return response.read()


def resolve_zip(asset_id: str) -> dict:
    payload = json.loads(http_get(API.format(asset=asset_id)).decode("utf-8"))
    assets = payload.get("foundAssets", [])
    if not assets:
        raise SystemExit(f"ambientCG has no asset {asset_id}")
    asset = assets[0]
    downloads = asset["downloadFolders"]["default"]["downloadFiletypeCategories"]["zip"]["downloads"]
    for entry in downloads:
        if entry.get("attribute") == "1K-JPG":
            return {
                "asset": asset,
                "url": entry["downloadLink"],
                "file": entry["fileName"],
                "size": entry.get("size", 0),
            }
    raise SystemExit(f"{asset_id}: no 1K-JPG zip offered")


def pick_member(zip_file: zipfile.ZipFile, suffix: str) -> str | None:
    for name in zip_file.namelist():
        base = os.path.basename(name).lower()
        if base.endswith(suffix):
            return name
    return None


def open_member(zip_file: zipfile.ZipFile, member: str) -> Image.Image:
    with zip_file.open(member) as handle:
        return Image.open(io.BytesIO(handle.read()))


def derive(entry: dict, zip_bytes: bytes) -> dict:
    out_dir = os.path.join(OUT_ROOT, entry["id"])
    os.makedirs(out_dir, exist_ok=True)
    zip_file = zipfile.ZipFile(io.BytesIO(zip_bytes))
    colour = pick_member(zip_file, "_color.jpg")
    normal = pick_member(zip_file, "_normalgl.jpg")
    roughness = pick_member(zip_file, "_roughness.jpg")
    ao = pick_member(zip_file, "_ambientocclusion.jpg")
    metalness = pick_member(zip_file, "_metalness.jpg")
    if not colour or not normal or not roughness:
        raise SystemExit(f"{entry['id']}: zip is missing color/normal/roughness maps")

    albedo = open_member(zip_file, colour).convert("RGB")
    normal_img = open_member(zip_file, normal).convert("RGB")
    rough = open_member(zip_file, roughness).convert("L")
    ao_img = open_member(zip_file, ao).convert("L") if ao else None
    metal_img = open_member(zip_file, metalness).convert("L") if metalness else None

    files = {}
    albedo.resize((1024, 1024), Image.LANCZOS).save(
        os.path.join(out_dir, "albedo.jpg"), quality=90, optimize=True)
    normal_img.resize((1024, 1024), Image.LANCZOS).save(
        os.path.join(out_dir, "normal.jpg"), quality=92, optimize=True)
    rough.resize((1024, 1024), Image.LANCZOS).save(
        os.path.join(out_dir, "roughness.jpg"), quality=88, optimize=True)

    # Packed ARM: R = ambient occlusion, G = roughness, B = metalness, all linear.
    arm = Image.merge(
        "RGB",
        (
            ao_img.resize((512, 512), Image.LANCZOS) if ao_img else Image.new("L", (512, 512), 255),
            rough.resize((512, 512), Image.LANCZOS),
            metal_img.resize((512, 512), Image.LANCZOS) if metal_img else Image.new("L", (512, 512), 0),
        ),
    )
    arm.save(os.path.join(out_dir, "rough.jpg"), quality=90, optimize=True)

    albedo.resize((128, 128), Image.LANCZOS).save(
        os.path.join(out_dir, "albedo_low.jpg"), quality=88, optimize=True)
    normal_img.resize((128, 128), Image.LANCZOS).save(
        os.path.join(out_dir, "normal_low.jpg"), quality=88, optimize=True)
    rough.resize((128, 128), Image.LANCZOS).save(
        os.path.join(out_dir, "rough_low.jpg"), quality=88, optimize=True)

    for name in sorted(os.listdir(out_dir)):
        path = os.path.join(out_dir, name)
        if os.path.isfile(path):
            files[name] = {"bytes": os.path.getsize(path), "sha256": sha256_file(path)}

    return {
        "id": entry["id"],
        "upstream_id": entry["upstream_id"],
        "upstream_url": f"https://ambientcg.com/view?id={entry['upstream_id']}",
        "upstream_zip": entry.get("zip_file"),
        "upstream_zip_bytes": len(zip_bytes),
        "upstream_zip_sha256": sha256_bytes(zip_bytes),
        "license": LICENCE,
        "license_url": "https://creativecommons.org/publicdomain/zero/1.0/",
        "author": AUTHOR,
        "fetched": FETCHED,
        "family": entry["family"],
        "use": entry["use"],
        "metres_per_tile": entry["metres_per_tile"],
        "normal_convention": "OpenGL +Y (green up), tangent space, linear data",
        "arm_packing": "R=ambient occlusion, G=roughness, B=metallic (all linear)",
        "source_maps": {
            "color": os.path.basename(colour or ""),
            "normal": os.path.basename(normal or ""),
            "roughness": os.path.basename(roughness or ""),
            "ambient_occlusion": os.path.basename(ao or ""),
            "metalness": os.path.basename(metalness or ""),
        },
        "files": files,
        "total_bytes": sum(entry["bytes"] for entry in files.values()),
    }


def check_manifest() -> int:
    with open(MANIFEST, "r", encoding="utf-8") as handle:
        manifest = json.load(handle)
    failures = 0
    for surface in manifest["surfaces"]:
        for name, info in surface["files"].items():
            path = os.path.join(OUT_ROOT, surface["id"], name)
            if not os.path.isfile(path):
                print(f"MISSING {path}")
                failures += 1
                continue
            if sha256_file(path) != info["sha256"]:
                print(f"HASH MISMATCH {path}")
                failures += 1
    print(f"checked {len(manifest['surfaces'])} surfaces, {failures} problems")
    return 1 if failures else 0


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--check", action="store_true", help="verify the committed hashes only")
    parser.add_argument("--cache", default=None, help="keep the upstream zips in this directory")
    args = parser.parse_args()

    if args.check:
        return check_manifest()

    os.makedirs(OUT_ROOT, exist_ok=True)
    surfaces = []
    for entry in SURFACES:
        resolved = resolve_zip(entry["upstream_id"])
        print(f"fetching {entry['upstream_id']} ({resolved['file']}, {resolved['size']} bytes)")
        zip_bytes = http_get(resolved["url"])
        if args.cache:
            os.makedirs(args.cache, exist_ok=True)
            with open(os.path.join(args.cache, resolved["file"]), "wb") as handle:
                handle.write(zip_bytes)
        entry = dict(entry, zip_file=resolved["file"])
        surfaces.append(derive(entry, zip_bytes))

    manifest = {
        "schema_version": 1,
        "namespace": "assets/textures/hk_surfaces",
        "generated_by": "tools/fetch_hk_surfaces.py",
        "license": LICENCE,
        "author": AUTHOR,
        "note": (
            "Only surfaces missing from assets/textures/hk_facades. Re-run to "
            "rebuild; --check verifies the recorded SHA-256 values."
        ),
        "surfaces": surfaces,
    }
    with open(MANIFEST, "w", encoding="utf-8") as handle:
        json.dump(manifest, handle, indent=2)

    for surface in surfaces:
        print(
            f"{surface['id']}: {surface['upstream_id']} {surface['metres_per_tile']} m/tile "
            f"{surface['total_bytes'] / 1024:.0f} KiB sha256 {surface['upstream_zip_sha256'][:16]}..."
        )
    return 0


if __name__ == "__main__":
    sys.exit(main())
