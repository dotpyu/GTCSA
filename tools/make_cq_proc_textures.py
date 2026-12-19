#!/usr/bin/env python3
"""Generate the procedural Chongqing texture families the CC0 packs lack.

The 解放碑 slice needs surfaces no CC0 family in
`map_sources/chongqing/textures` covers: the granite paving, the terracotta
ring around the monument, the planted band, the monument limestone, the Apple
Store glass and metal, the LED media walls, the tree bark/foliage and the white
lamp enamel. Everything is generated from fixed seeds, so the output is
reproducible and carries no external licence. Each family ships the same PBR
pack layout as the committed CC0 families:

    <family>/albedo.jpg      albedo_low.jpg
    <family>/normal.jpg      normal_low.jpg
    <family>/rough.jpg       rough_low.jpg

`cq_apple_glass` is the one exception: its albedo is `albedo.png`, because the
glass opacity lives in the albedo alpha channel (the PBR shader cuts out
anything below 0.45 and blends by the alpha of the survivor).

The script also writes `procedural_manifest.json` next to the families: unlike
the CC0 photo packs in `map_sources/chongqing/textures/textures_manifest.json`,
these have no upstream URL, so the manifest records the generator, the licence
dedication and a SHA-256 per shipped file.
"""

from __future__ import annotations

import hashlib
import json
import math
import random
import sys
from pathlib import Path

from PIL import Image

ROOT = Path(__file__).resolve().parent.parent
TEX_ROOT = ROOT / "assets" / "maps" / "chongqing_cbd" / "textures"
SEED = 20261219
SIZE = 512
PROP_SIZE = 256

PROC_FAMILIES = [
    "cq_plaza_granite",
    "cq_plaza_terracotta",
    "cq_monument_stone",
    "cq_apple_glass",
    "cq_apple_metal",
    "cq_led_cyan",
    "cq_led_amber",
    "cq_led_red",
    "cq_tree_bark",
    "cq_tree_foliage",
    "cq_plaza_hedge",
    "cq_lamp_enamel",
]


def clamp8(value: float) -> int:
    return max(0, min(255, int(value)))


def write_normal(height: list[float], size: int, strength: float = 2.0) -> Image.Image:
    """Sobel height -> tangent-space normal map (OpenGL +Y green)."""
    image = Image.new("RGB", (size, size))
    pixels = image.load()
    for y in range(size):
        for x in range(size):
            xm = height[y * size + ((x - 1) % size)]
            xp = height[y * size + ((x + 1) % size)]
            ym = height[((y - 1) % size) * size + x]
            yp = height[((y + 1) % size) * size + x]
            dx = (xp - xm) * strength
            dy = (yp - ym) * strength
            length = math.sqrt(dx * dx + dy * dy + 1.0)
            nx = (-dx / length) * 0.5 + 0.5
            ny = (dy / length) * 0.5 + 0.5
            nz = (1.0 / length) * 0.5 + 0.5
            pixels[x, y] = (clamp8(nx * 255.0), clamp8(ny * 255.0), clamp8(nz * 255.0))
    return image


def write_arm(
    size: int,
    rough: float,
    metal: float,
    rough_noise: float = 0.0,
    seed: int = 0,
) -> Image.Image:
    rng = random.Random(seed)
    image = Image.new("RGB", (size, size))
    pixels = image.load()
    for y in range(size):
        for x in range(size):
            r = rough + (rng.uniform(-rough_noise, rough_noise) if rough_noise else 0.0)
            pixels[x, y] = (255, clamp8(max(0.04, min(1.0, r)) * 255.0), clamp8(metal * 255.0))
    return image


def save_family(
    name: str,
    albedo: Image.Image,
    normal: Image.Image,
    arm: Image.Image,
    albedo_ext: str = "jpg",
) -> None:
    out = TEX_ROOT / name
    out.mkdir(parents=True, exist_ok=True)
    if albedo_ext == "png":
        # Drop a stale jpg so the loader cannot pick the opaque version first.
        out.joinpath("albedo.jpg").unlink(missing_ok=True)
        albedo.save(out / "albedo.png")
        albedo.resize((128, 128), Image.Resampling.LANCZOS).save(
            out / "albedo_low.png"
        )
        albedo.convert("RGB").resize((128, 128), Image.Resampling.LANCZOS).save(
            out / "albedo_low.jpg", quality=90
        )
    else:
        out.joinpath("albedo.png").unlink(missing_ok=True)
        albedo.save(out / "albedo.jpg", quality=92)
        albedo.resize((128, 128), Image.Resampling.LANCZOS).save(
            out / "albedo_low.jpg", quality=90
        )
    normal.save(out / "normal.jpg", quality=95)
    normal.resize((128, 128), Image.Resampling.LANCZOS).save(
        out / "normal_low.jpg", quality=95
    )
    arm.save(out / "rough.jpg", quality=95)
    arm.resize((128, 128), Image.Resampling.LANCZOS).save(
        out / "rough_low.jpg", quality=95
    )


# ---------------------------------------------------------------------------
# One family per surface the slice draws
# ---------------------------------------------------------------------------


def granite() -> None:
    size = SIZE
    slabs = 4
    seed = SEED
    rng = random.Random(seed)
    image = Image.new("RGB", (size, size), (168, 166, 161))
    pixels = image.load()
    height = [0.5] * (size * size)
    for y in range(size):
        for x in range(size):
            grain = rng.randint(-16, 16)
            warm = rng.randint(-4, 4)
            pixels[x, y] = (
                clamp8(168 + grain + warm),
                clamp8(166 + grain),
                clamp8(161 + grain - warm),
            )
            height[y * size + x] = 0.5 + grain / 64.0
    slab = size // slabs
    for index in range(slabs + 1):
        pos = min(size - 1, index * slab)
        for t in range(2):
            for y in range(size):
                pixels[min(size - 1, pos + t), y] = (118, 117, 114)
                height[y * size + min(size - 1, pos + t)] = 0.1
            for x in range(size):
                pixels[x, min(size - 1, pos + t)] = (118, 117, 114)
                height[min(size - 1, pos + t) * size + x] = 0.1
    save_family(
        "cq_plaza_granite",
        image,
        write_normal(height, size, 1.2),
        write_arm(size, 0.69, 0.0, 0.04, seed + 1),
    )


def terracotta() -> None:
    size = PROP_SIZE
    seed = SEED + 11
    rng = random.Random(seed)
    image = Image.new("RGB", (size, size), (152, 82, 62))
    pixels = image.load()
    height = [0.5] * (size * size)
    # Long radial pavers: 6 x 2 blocks in the tile.
    for y in range(size):
        for x in range(size):
            jitter = rng.randint(-9, 9)
            tile = ((x // 42) + (y // 64)) % 2
            base = 152 + tile * 6 + jitter
            pixels[x, y] = (clamp8(base), clamp8(82 + jitter), clamp8(62 + jitter // 2))
            height[y * size + x] = 0.5 + jitter / 40.0
    for y in range(size):
        for x in range(size):
            if x % 42 < 2 or y % 64 < 2:
                pixels[x, y] = (104, 58, 46)
                height[y * size + x] = 0.08
    save_family(
        "cq_plaza_terracotta",
        image,
        write_normal(height, size, 1.4),
        write_arm(size, 0.82, 0.0, 0.05, seed + 1),
    )


def hedge() -> None:
    size = PROP_SIZE
    seed = SEED + 21
    rng = random.Random(seed)
    image = Image.new("RGB", (size, size), (48, 86, 44))
    pixels = image.load()
    height = [0.5] * (size * size)
    for y in range(size):
        for x in range(size):
            leaf = rng.random()
            if leaf < 0.18:
                r, g, b = 96, 132, 62
                h = 0.9
            elif leaf < 0.36:
                r, g, b = 34, 62, 34
                h = 0.2
            else:
                r, g, b = 52, 96, 46
                h = 0.55 + rng.uniform(-0.1, 0.1)
            pixels[x, y] = (clamp8(r + rng.randint(-6, 6)), clamp8(g + rng.randint(-6, 6)), clamp8(b))
            height[y * size + x] = h
    save_family(
        "cq_plaza_hedge",
        image,
        write_normal(height, size, 2.4),
        write_arm(size, 0.86, 0.0, 0.03, seed + 1),
    )


def monument_stone() -> None:
    size = PROP_SIZE
    seed = SEED + 31
    rng = random.Random(seed)
    image = Image.new("RGB", (size, size), (232, 226, 212))
    pixels = image.load()
    height = [0.5] * (size * size)
    for y in range(size):
        for x in range(size):
            vein = math.sin(x * 0.05 + y * 0.012) * 0.5 + math.sin(y * 0.07 - x * 0.02) * 0.5
            grain = rng.randint(-5, 5)
            shade = 232 + vein * 6.0 + grain
            pixels[x, y] = (clamp8(shade), clamp8(shade - 5), clamp8(shade - 16))
            height[y * size + x] = 0.5 + vein * 0.08 + grain / 90.0
    # Two sawn joints on the 2 m tile.
    for y in range(size):
        for x in range(size):
            if x < 2 or y < 2:
                pixels[x, y] = (198, 192, 180)
                height[y * size + x] = 0.15
    save_family(
        "cq_monument_stone",
        image,
        write_normal(height, size, 1.0),
        write_arm(size, 0.64, 0.0, 0.03, seed + 1),
    )


def apple_glass() -> None:
    size = PROP_SIZE
    seed = SEED + 41
    rng = random.Random(seed)
    image = Image.new("RGBA", (size, size), (198, 214, 220, 115))
    pixels = image.load()
    height = [0.5] * (size * size)
    for y in range(size):
        for x in range(size):
            # Vertical reflection bands + a faint sky gradient.
            band = math.sin(x * 0.09 + y * 0.004) * 0.5 + 0.5
            sky = y / size
            shade = 188 + band * 22 + sky * 18
            pixels[x, y] = (
                clamp8(shade),
                clamp8(shade + 10),
                clamp8(shade + 14),
                115,
            )
            height[y * size + x] = 0.5 + band * 0.04 + rng.uniform(-0.01, 0.01)
    save_family(
        "cq_apple_glass",
        image,
        write_normal(height, size, 0.60),
        write_arm(size, 0.06, 0.35, 0.02, seed + 1),
        albedo_ext="png",
    )


def apple_metal() -> None:
    size = PROP_SIZE
    seed = SEED + 51
    rng = random.Random(seed)
    image = Image.new("RGB", (size, size), (176, 178, 182))
    pixels = image.load()
    height = [0.5] * (size * size)
    for y in range(size):
        for x in range(size):
            brush = rng.randint(-7, 7)
            shade = 176 + brush + math.sin(x * 0.5) * 2.0
            pixels[x, y] = (clamp8(shade), clamp8(shade + 2), clamp8(shade + 5))
            height[y * size + x] = 0.5 + brush / 60.0
    save_family(
        "cq_apple_metal",
        image,
        write_normal(height, size, 0.8),
        write_arm(size, 0.26, 0.92, 0.04, seed + 1),
    )


def led_media(name: str, base: tuple[int, int, int], accent: tuple[int, int, int], seed: int) -> None:
    size = PROP_SIZE
    rng = random.Random(seed)
    image = Image.new("RGB", (size, size), (10, 12, 18))
    pixels = image.load()
    # 8 x 4 media tiles with a bright centre and dark bezel; the emissive tint
    # on the draw supplies the final HDR gain.
    for ty in range(4):
        for tx in range(8):
            on = rng.random() < 0.62
            for y in range(ty * 64, ty * 64 + 64):
                for x in range(tx * 32, tx * 32 + 32):
                    if x % 32 < 2 or y % 64 < 2:
                        pixels[x, y] = (14, 16, 22)
                        continue
                    if not on:
                        pixels[x, y] = (24, 27, 36)
                        continue
                    fade = 1.0 - abs((x % 32) - 16) / 22.0
                    mix = max(0.0, min(1.0, fade))
                    r = base[0] * mix + accent[0] * (1.0 - mix)
                    g = base[1] * mix + accent[1] * (1.0 - mix)
                    b = base[2] * mix + accent[2] * (1.0 - mix)
                    jitter = rng.randint(-8, 8)
                    pixels[x, y] = (clamp8(r + jitter), clamp8(g + jitter), clamp8(b + jitter))
    height = [0.5] * (size * size)
    save_family(
        name,
        image,
        write_normal(height, size, 1.0),
        write_arm(size, 0.24, 0.0, 0.02, seed + 1),
    )


def bark() -> None:
    size = PROP_SIZE
    seed = SEED + 71
    rng = random.Random(seed)
    image = Image.new("RGB", (size, size), (74, 60, 48))
    pixels = image.load()
    height = [0.5] * (size * size)
    for y in range(size):
        for x in range(size):
            ridge = math.sin(x * 0.35 + math.sin(y * 0.03) * 2.0) * 0.5 + 0.5
            shade = 62 + ridge * 26 + rng.randint(-6, 6)
            pixels[x, y] = (clamp8(shade), clamp8(shade - 12), clamp8(shade - 20))
            height[y * size + x] = ridge
    save_family(
        "cq_tree_bark",
        image,
        write_normal(height, size, 2.0),
        write_arm(size, 0.88, 0.0, 0.04, seed + 1),
    )


def foliage() -> None:
    size = PROP_SIZE
    seed = SEED + 81
    rng = random.Random(seed)
    image = Image.new("RGB", (size, size), (36, 62, 38))
    pixels = image.load()
    height = [0.5] * (size * size)
    for y in range(size):
        for x in range(size):
            blob = math.sin(x * 0.11) * math.cos(y * 0.13) * 0.5 + 0.5
            shade = 34 + blob * 30 + rng.randint(-8, 8)
            pixels[x, y] = (clamp8(shade - 8), clamp8(shade + 18), clamp8(shade - 4))
            height[y * size + x] = blob + rng.uniform(-0.08, 0.08)
    save_family(
        "cq_tree_foliage",
        image,
        write_normal(height, size, 2.2),
        write_arm(size, 0.84, 0.0, 0.03, seed + 1),
    )


def lamp_enamel() -> None:
    size = PROP_SIZE
    seed = SEED + 91
    rng = random.Random(seed)
    image = Image.new("RGB", (size, size), (236, 234, 228))
    pixels = image.load()
    height = [0.5] * (size * size)
    for y in range(size):
        for x in range(size):
            shade = 236 + rng.randint(-4, 4)
            pixels[x, y] = (clamp8(shade), clamp8(shade - 2), clamp8(shade - 7))
            height[y * size + x] = 0.5 + rng.uniform(-0.02, 0.02)
    save_family(
        "cq_lamp_enamel",
        image,
        write_normal(height, size, 0.5),
        write_arm(size, 0.34, 0.05, 0.02, seed + 1),
    )


def write_manifest() -> int:
    """Record generator, licence and per-file SHA-256 for the 12 generated packs."""
    families = []
    missing = []
    for family in PROC_FAMILIES:
        out = TEX_ROOT / family
        if not out.is_dir():
            missing.append(family)
            continue
        files = {}
        for path in sorted(out.iterdir()):
            if path.is_file():
                files[path.name] = {
                    "bytes": path.stat().st_size,
                    "sha256": hashlib.sha256(path.read_bytes()).hexdigest(),
                }
        families.append(
            {
                "id": family,
                "source": "procedural",
                "generator": "tools/make_cq_proc_textures.py",
                "license": "CC0-1.0",
                "license_url": "https://creativecommons.org/publicdomain/zero/1.0/",
                "note": "generated from fixed seeds; no external imagery",
                "files": files,
            }
        )
    manifest = {
        "schema_version": 1,
        "namespace": "assets/maps/chongqing_cbd/textures",
        "generated_by": "tools/make_cq_proc_textures.py",
        "note": (
            "Procedural families that have no CC0 upstream pack. The photo-based "
            "facades and stone live in "
            "map_sources/chongqing/textures/textures_manifest.json instead."
        ),
        "families": families,
    }
    (TEX_ROOT / "procedural_manifest.json").write_text(
        json.dumps(manifest, indent=2) + "\n", encoding="utf-8"
    )
    print(f"[cq] recorded {len(families)} procedural families")
    if missing:
        print(f"[cq] missing procedural families: {', '.join(missing)}", file=sys.stderr)
    return 1 if missing else 0


def main() -> int:
    if "--manifest-only" in sys.argv[1:]:
        return write_manifest()
    granite()
    terracotta()
    hedge()
    monument_stone()
    apple_glass()
    apple_metal()
    led_media("cq_led_cyan", (40, 170, 235), (230, 250, 255), SEED + 61)
    led_media("cq_led_amber", (240, 168, 40), (255, 236, 190), SEED + 62)
    led_media("cq_led_red", (222, 48, 58), (255, 210, 190), SEED + 63)
    bark()
    foliage()
    lamp_enamel()
    print(f"[cq] wrote {len(PROC_FAMILIES)} procedural texture families to {TEX_ROOT}")
    return write_manifest()


if __name__ == "__main__":
    raise SystemExit(main())
