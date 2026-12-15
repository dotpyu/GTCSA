#!/usr/bin/env python3
"""Generate every platform icon artifact from the 1024x1024 master artwork.

The committed master lives at ``assets/icon/game-icon.png`` and is never
modified by this script; all derived files are written next to it:

    assets/icon/gtcsa.ico            Windows executable icon (DIB <=64 px, PNG >=128 px)
    assets/icon/gtcsa.icns           macOS app-bundle icon (16 -> 1024 px, @1x and @2x)
    assets/icon/png/icon-<N>.png     Linux hicolor PNGs (16/24/32/48/64/128/256/512)
    assets/icon/linux/gtcsa.desktop  freedesktop entry that points at ``Icon=gtcsa``
    docs/media/gtcsa-social-preview.png  GitHub repository social preview (1280x640)

Requires Pillow (``python3 -m pip install pillow``). The generated files are
committed, so the release pipeline never needs Pillow; ``tools/validate_icons.py``
only uses the standard library and is what CI runs.
"""

from __future__ import annotations

import struct
from pathlib import Path

from PIL import Image, ImageDraw, ImageFilter, ImageFont

ROOT = Path(__file__).resolve().parent.parent
ICON_DIR = ROOT / "assets" / "icon"
MASTER = ICON_DIR / "game-icon.png"

# Sizes requested by the release checklist.
ICO_SIZES = [16, 24, 32, 48, 64, 128, 256]
PNG_SIZES = [16, 24, 32, 48, 64, 128, 256, 512]
# Social preview tile edge length in pixels.
TILE = 448
# ICNS type code -> pixel size. The @2x slots reuse the next size up.
ICNS_TYPES = [
    (b"icp4", 16),   # 16x16 @1x
    (b"icp5", 32),   # 32x32 @1x
    (b"icp6", 64),   # 64x64 (32 @2x)
    (b"ic07", 128),  # 128x128 @1x
    (b"ic08", 256),  # 256x256 @1x
    (b"ic09", 512),  # 512x512 @1x
    (b"ic10", 1024), # 1024x1024 (512 @2x)
    (b"ic11", 32),   # 16x16 @2x
    (b"ic12", 64),   # 32x32 @2x
    (b"ic13", 256),  # 128x128 @2x
    (b"ic14", 512),  # 256x256 @2x
]

DESKTOP_ENTRY = """[Desktop Entry]
Type=Application
Version=1.0
Name=GTCSA
GenericName=Tactical Shooter
Comment=Cyberpunk Hong Kong third-person tactical shooter
Exec=GTCSA
TryExec=GTCSA
Icon=gtcsa
Terminal=false
Categories=Game;ActionGame;
Keywords=shooter;tactical;cyberpunk;fps;tps;
StartupNotify=true
StartupWMClass=GTCSA
"""


def load_master() -> Image.Image:
    img = Image.open(MASTER)
    if img.size != (1024, 1024):
        raise SystemExit(f"master icon must be 1024x1024, got {img.size}")
    return img.convert("RGBA")


def resize(img: Image.Image, size: int) -> Image.Image:
    """Downscale with Lanczos and keep the alpha channel intact."""
    if size == img.width:
        return img.copy()
    return img.resize((size, size), Image.LANCZOS)


def png_bytes(img: Image.Image) -> bytes:
    import io

    buf = io.BytesIO()
    img.save(buf, format="PNG", optimize=True)
    return buf.getvalue()


def dib_frame(img: Image.Image) -> bytes:
    """32-bit bottom-up BGRA DIB frame with an AND mask (legacy Windows path)."""
    w, h = img.size
    px = img.load()
    rows = []
    for y in range(h - 1, -1, -1):
        row = bytearray()
        for x in range(w):
            r, g, b, a = px[x, y]
            row += bytes((b, g, r, a))
        rows.append(bytes(row))
    pixels = b"".join(rows)

    stride = ((w + 31) // 32) * 4
    mask = bytearray()
    for y in range(h - 1, -1, -1):
        bits = bytearray(stride)
        for x in range(w):
            if px[x, y][3] < 128:
                bits[x // 8] |= 0x80 >> (x % 8)
        mask += bits

    header = struct.pack(
        "<IiiHHIIiiII",
        40,          # biSize
        w,           # biWidth
        h * 2,       # biHeight: XOR image + AND mask
        1,           # biPlanes
        32,          # biBitCount
        0,           # biCompression = BI_RGB
        len(pixels) + len(mask),
        0, 0, 0, 0,
    )
    return header + pixels + bytes(mask)


def write_ico(img: Image.Image, out: Path) -> None:
    frames = []
    for size in ICO_SIZES:
        small = resize(img, size)
        payload = png_bytes(small) if size >= 128 else dib_frame(small)
        frames.append((size, payload))

    directory = struct.pack("<HHH", 0, 1, len(frames))
    offset = 6 + 16 * len(frames)
    entries = b""
    body = b""
    for size, payload in frames:
        entries += struct.pack(
            "<BBBBHHII",
            size % 256,  # 0 means 256
            size % 256,
            0,           # palette colours
            0,           # reserved
            1,           # colour planes
            32,          # bits per pixel
            len(payload),
            offset,
        )
        body += payload
        offset += len(payload)
    out.write_bytes(directory + entries + body)


def write_icns(img: Image.Image, out: Path) -> None:
    chunks = b""
    for code, size in ICNS_TYPES:
        payload = png_bytes(resize(img, size))
        chunks += code + struct.pack(">I", len(payload) + 8) + payload
    out.write_bytes(b"icns" + struct.pack(">I", len(chunks) + 8) + chunks)


def write_pngs(img: Image.Image, out_dir: Path) -> None:
    out_dir.mkdir(parents=True, exist_ok=True)
    for size in PNG_SIZES:
        resize(img, size).save(out_dir / f"icon-{size}.png", format="PNG", optimize=True)


def write_desktop(out: Path) -> None:
    out.parent.mkdir(parents=True, exist_ok=True)
    out.write_text(DESKTOP_ENTRY)


def write_social_preview(img: Image.Image, out: Path) -> None:
    """1280x640 GitHub social preview built from the master colours."""
    width, height = 1280, 640
    bg = Image.new("RGBA", (width, height), (12, 16, 24, 255))
    draw = ImageDraw.Draw(bg)

    # Vignette gradient sampled from the artwork's outer navy.
    for y in range(height):
        t = y / height
        colour = (
            int(20 + 14 * t),
            int(26 + 18 * t),
            int(38 + 22 * t),
            255,
        )
        draw.line([(0, y), (width, y)], fill=colour)

    art = resize(img, TILE).convert("RGBA")
    # Round the tile and drop a soft shadow so it reads as an app icon rather
    # than a square photo pasted onto the gradient.
    mask = Image.new("L", (TILE, TILE), 0)
    ImageDraw.Draw(mask).rounded_rectangle(
        (0, 0, TILE - 1, TILE - 1), radius=int(TILE * 0.22), fill=255
    )
    shadow = Image.new("RGBA", (TILE + 96, TILE + 96), (0, 0, 0, 0))
    shadow.paste(Image.new("RGBA", (TILE, TILE), (0, 0, 0, 170)), (48, 52), mask)
    shadow = shadow.filter(ImageFilter.GaussianBlur(18))
    tile_x = 96
    tile_y = (height - TILE) // 2
    bg.alpha_composite(shadow, (tile_x - 48, tile_y - 48 + 16))
    bg.paste(art, (tile_x, tile_y), mask)

    bold = ImageFont.truetype("/usr/share/fonts/truetype/dejavu/DejaVuSans-Bold.ttf", 104)
    mid = ImageFont.truetype("/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf", 34)
    small = ImageFont.truetype("/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf", 26)

    text_x = 584
    draw.text((text_x, 168), "GTCSA", font=bold, fill=(236, 244, 248, 255))
    draw.line([(text_x, 300), (text_x + 180, 300)], fill=(120, 240, 200, 255), width=6)
    draw.text(
        (text_x, 330),
        "Cyberpunk Hong Kong third-person\ntactical shooter",
        font=mid,
        fill=(198, 214, 224, 255),
        spacing=10,
    )
    draw.text(
        (text_x, 470),
        "Rust + wgpu · CS3 engine · v0.2.2",
        font=small,
        fill=(126, 232, 190, 255),
    )

    out.parent.mkdir(parents=True, exist_ok=True)
    bg.convert("RGB").save(out, format="PNG", optimize=True)


def main() -> None:
    img = load_master()
    write_ico(img, ICON_DIR / "gtcsa.ico")
    write_icns(img, ICON_DIR / "gtcsa.icns")
    write_pngs(img, ICON_DIR / "png")
    write_desktop(ICON_DIR / "linux" / "gtcsa.desktop")
    write_social_preview(img, ROOT / "docs" / "media" / "gtcsa-social-preview.png")

    for path in sorted(ICON_DIR.rglob("*")) + [ROOT / "docs" / "media" / "gtcsa-social-preview.png"]:
        if path.is_file():
            print(f"{path.relative_to(ROOT)}  {path.stat().st_size:,} bytes")


if __name__ == "__main__":
    main()
