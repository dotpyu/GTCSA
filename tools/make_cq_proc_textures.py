#!/usr/bin/env python3
"""Generate the procedural Chongqing texture families the CC0 packs lack.

The only family needed today is `cq_plaza_granite`: the verified 解放碑 square
is paved with light grey granite slabs, and no CC0 family in
`map_sources/chongqing/textures` covers that. Everything is generated from a
fixed seed, so the output is reproducible and carries no external licence.

Output (PBR pack, same layout as the committed CC0 families):
    assets/maps/chongqing_cbd/textures/cq_plaza_granite/albedo.jpg
    assets/maps/chongqing_cbd/textures/cq_plaza_granite/albedo_low.jpg
    assets/maps/chongqing_cbd/textures/cq_plaza_granite/normal.jpg
    assets/maps/chongqing_cbd/textures/cq_plaza_granite/normal_low.jpg
    assets/maps/chongqing_cbd/textures/cq_plaza_granite/rough.jpg
    assets/maps/chongqing_cbd/textures/cq_plaza_granite/rough_low.jpg
"""

from __future__ import annotations

import random
from pathlib import Path

from PIL import Image

ROOT = Path(__file__).resolve().parent.parent
OUT = ROOT / "assets" / "maps" / "chongqing_cbd" / "textures" / "cq_plaza_granite"
SIZE = 512
SLABS = 4
SEED = 20261219


def albedo() -> Image.Image:
    rng = random.Random(SEED)
    image = Image.new("RGB", (SIZE, SIZE), (168, 166, 161))
    pixels = image.load()
    for y in range(SIZE):
        for x in range(SIZE):
            grain = rng.randint(-16, 16)
            warm = rng.randint(-4, 4)
            pixels[x, y] = (
                max(0, min(255, 168 + grain + warm)),
                max(0, min(255, 166 + grain)),
                max(0, min(255, 161 + grain - warm)),
            )
    slab = SIZE // SLABS
    # Sawn joints: two pixels of darker mortar between 128 px slabs.
    for index in range(SLABS + 1):
        pos = min(SIZE - 1, index * slab)
        for t in range(2):
            for y in range(SIZE):
                pixels[min(SIZE - 1, pos + t), y] = (118, 117, 114)
            for x in range(SIZE):
                pixels[x, min(SIZE - 1, pos + t)] = (118, 117, 114)
    return image


def flat_normal() -> Image.Image:
    return Image.new("RGB", (SIZE, SIZE), (128, 128, 255))


def rough() -> Image.Image:
    # R is unused by the ARM sampler, G is roughness, B is metallic.
    rng = random.Random(SEED + 1)
    image = Image.new("RGB", (SIZE, SIZE), (255, 176, 8))
    pixels = image.load()
    for y in range(SIZE):
        for x in range(SIZE):
            pixels[x, y] = (255, max(0, min(255, 176 + rng.randint(-10, 10))), 8)
    return image


def main() -> int:
    OUT.mkdir(parents=True, exist_ok=True)
    base = albedo()
    base.save(OUT / "albedo.jpg", quality=92)
    base.resize((128, 128), Image.Resampling.LANCZOS).save(
        OUT / "albedo_low.jpg", quality=90
    )
    normal = flat_normal()
    normal.save(OUT / "normal.jpg", quality=95)
    normal.resize((128, 128), Image.Resampling.LANCZOS).save(
        OUT / "normal_low.jpg", quality=95
    )
    roughness = rough()
    roughness.save(OUT / "rough.jpg", quality=95)
    roughness.resize((128, 128), Image.Resampling.LANCZOS).save(
        OUT / "rough_low.jpg", quality=95
    )
    print(f"[cq] wrote procedural granite family to {OUT}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
