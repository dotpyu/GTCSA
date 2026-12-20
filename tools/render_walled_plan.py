#!/usr/bin/env python3
"""Render the v0.2.9 walled old-city plan to SVG and PNG.

Reads only the committed plan documents (``wall.json``, ``water.json``,
``blocks.json``, ``streets.json``, ``districts.json`` and ``geo/*.json``), draws
them in the frame's local metres, and writes a vector SVG plus a raster PNG of
the same scene.

    python3 tools/render_walled_plan.py
    python3 tools/render_walled_plan.py --png captures/v029/walled-frame/walled-city-plan.png \\
        --svg captures/v029/walled-frame/walled-city-plan.svg

Dependencies: ``Pillow`` for the PNG (the SVG is written by hand), and a CJK
font for the Chinese labels; both are present on the build hosts.  The renderer
does not touch the plan documents.
"""

from __future__ import annotations

import argparse
import json
import math
from pathlib import Path

from PIL import Image, ImageDraw, ImageFont

ROOT = Path(__file__).resolve().parent.parent
PLAN = ROOT / "map_sources" / "chongqing" / "plan"

FONT_CANDIDATES = (
    "/usr/share/fonts/opentype/noto/NotoSerifCJK-Bold.ttc",
    "/usr/share/fonts/opentype/noto/NotoSansCJK-Bold.ttc",
    "/usr/share/fonts/truetype/noto/NotoSansCJK-Bold.ttc",
    "/usr/share/fonts/truetype/dejavu/DejaVuSans-Bold.ttf",
)

COLOURS = {
    "paper": (16, 20, 24),
    "grid": (38, 48, 58),
    "water_fill": (17, 58, 70),
    "water_edge": (44, 132, 152),
    "block_fill": (24, 30, 37),
    "block_edge": (44, 54, 64),
    "street_network": (52, 66, 78),
    "street_named": (96, 140, 158),
    "building_low": (96, 80, 64),
    "building_mid": (138, 104, 66),
    "building_high": (178, 122, 58),
    "building_tower": (216, 158, 62),
    "building_edge": (22, 26, 30),
    "wall": (214, 172, 48),
    "wall_edge": (248, 226, 132),
    "gate_open": (250, 250, 246),
    "gate_closed": (214, 84, 76),
    "label": (226, 234, 240),
    "label_muted": (150, 166, 178),
    "district": (146, 208, 232),
    "panel": (10, 13, 16),
    "attribution": (128, 142, 154),
}


class Canvas:
    """Pixel-space drawing with a shared coordinate transform."""

    def polygon(self, points, fill=None, outline=None, width=0):
        raise NotImplementedError

    def line(self, points, colour, width):
        raise NotImplementedError

    def circle(self, point, radius, fill):
        raise NotImplementedError

    def square(self, point, half, fill):
        raise NotImplementedError

    def text(self, point, body, size, colour, anchor="mm"):
        raise NotImplementedError

    def text_px(self, point, body, size, colour, anchor="mm"):
        raise NotImplementedError

    def rect(self, xy, fill, outline=None, width=0):
        raise NotImplementedError


class PngCanvas(Canvas):
    def __init__(self, size, scale, offset):
        self.image = Image.new("RGB", size, COLOURS["paper"])
        self.draw = ImageDraw.Draw(self.image)
        self.scale = scale
        self.offset = offset
        self._fonts: dict[int, ImageFont.FreeTypeFont] = {}

    def _p(self, point):
        return (
            (point[0] - self.offset[0]) * self.scale,
            (point[1] - self.offset[1]) * self.scale,
        )

    def _font(self, size: int):
        if size not in self._fonts:
            for path in FONT_CANDIDATES:
                if Path(path).exists():
                    self._fonts[size] = ImageFont.truetype(path, size)
                    break
            else:
                self._fonts[size] = ImageFont.load_default()
        return self._fonts[size]

    def polygon(self, points, fill=None, outline=None, width=0):
        pixels = [self._p(point) for point in points]
        if fill is not None:
            self.draw.polygon(pixels, fill=fill)
        if outline is not None and width > 0:
            self.draw.line(pixels + [pixels[0]], fill=outline, width=max(1, int(width)))

    def line(self, points, colour, width):
        self.draw.line([self._p(point) for point in points], fill=colour, width=max(1, int(width)), joint="curve")

    def circle(self, point, radius, fill):
        x, y = self._p(point)
        r = radius * self.scale
        self.draw.ellipse((x - r, y - r, x + r, y + r), fill=fill)

    def square(self, point, half, fill):
        x, y = self._p(point)
        h = half * self.scale
        self.draw.rectangle((x - h, y - h, x + h, y + h), fill=fill)

    def text(self, point, body, size, colour, anchor="mm"):
        self.draw.text(self._p(point), body, font=self._font(size), fill=colour, anchor=anchor)

    def text_px(self, point, body, size, colour, anchor="mm"):
        self.draw.text(point, body, font=self._font(size), fill=colour, anchor=anchor)

    def rect(self, xy, fill, outline=None, width=0):
        self.draw.rectangle(xy, fill=fill, outline=outline, width=width)

    def save(self, path: Path):
        path.parent.mkdir(parents=True, exist_ok=True)
        self.image.save(path)


class SvgCanvas(Canvas):
    def __init__(self, size, scale, offset, title):
        self.size = size
        self.scale = scale
        self.offset = offset
        self.parts: list[str] = [
            f'<svg xmlns="http://www.w3.org/2000/svg" width="{size[0]}" height="{size[1]}" '
            f'viewBox="0 0 {size[0]} {size[1]}">',
            f"<title>{title}</title>",
            f'<rect width="{size[0]}" height="{size[1]}" fill="{_hex(COLOURS["paper"])}"/>',
        ]

    def _p(self, point):
        return (
            (point[0] - self.offset[0]) * self.scale,
            (point[1] - self.offset[1]) * self.scale,
        )

    def polygon(self, points, fill=None, outline=None, width=0):
        body = " ".join(f"{x:.2f},{y:.2f}" for x, y in (self._p(point) for point in points))
        attrs = f'points="{body}"'
        attrs += f' fill="{_hex(fill)}"' if fill is not None else ' fill="none"'
        if outline is not None and width > 0:
            attrs += f' stroke="{_hex(outline)}" stroke-width="{max(1, int(width))}"'
        self.parts.append(f"<polygon {attrs}/>")

    def line(self, points, colour, width):
        body = " ".join(f"{x:.2f},{y:.2f}" for x, y in (self._p(point) for point in points))
        self.parts.append(
            f'<polyline points="{body}" fill="none" stroke="{_hex(colour)}" '
            f'stroke-width="{max(1, int(width))}" stroke-linejoin="round" stroke-linecap="round"/>'
        )

    def circle(self, point, radius, fill):
        x, y = self._p(point)
        self.parts.append(f'<circle cx="{x:.2f}" cy="{y:.2f}" r="{radius * self.scale:.2f}" fill="{_hex(fill)}"/>')

    def square(self, point, half, fill):
        x, y = self._p(point)
        h = half * self.scale
        self.parts.append(
            f'<rect x="{x - h:.2f}" y="{y - h:.2f}" width="{2 * h:.2f}" height="{2 * h:.2f}" fill="{_hex(fill)}"/>'
        )

    def text(self, point, body, size, colour, anchor="mm"):
        x, y = self._p(point)
        svg_anchor = {"mm": "middle", "lm": "start", "rm": "end"}.get(anchor, "middle")
        baseline = "central" if anchor == "mm" else "auto"
        self.parts.append(
            f'<text x="{x:.2f}" y="{y:.2f}" font-family="Noto Sans CJK SC, Noto Serif CJK SC, sans-serif" '
            f'font-size="{size}" fill="{_hex(colour)}" text-anchor="{svg_anchor}" dominant-baseline="{baseline}">'
            f"{_escape(body)}</text>"
        )

    def text_px(self, point, body, size, colour, anchor="mm"):
        svg_anchor = {"mm": "middle", "lm": "start", "rm": "end"}.get(anchor, "middle")
        self.parts.append(
            f'<text x="{point[0]:.2f}" y="{point[1]:.2f}" font-family="Noto Sans CJK SC, Noto Serif CJK SC, sans-serif" '
            f'font-size="{size}" fill="{_hex(colour)}" text-anchor="{svg_anchor}" dominant-baseline="central">'
            f"{_escape(body)}</text>"
        )

    def rect(self, xy, fill, outline=None, width=0):
        x0, y0, x1, y1 = xy
        attrs = f'x="{x0}" y="{y0}" width="{x1 - x0}" height="{y1 - y0}" fill="{_hex(fill) if fill else "none"}"'
        if outline is not None:
            attrs += f' stroke="{_hex(outline)}" stroke-width="{width}"'
        self.parts.append(f"<rect {attrs}/>")

    def save(self, path: Path):
        path.parent.mkdir(parents=True, exist_ok=True)
        self.parts.append("</svg>")
        path.write_text("\n".join(self.parts) + "\n", encoding="utf-8")


def _hex(colour):
    return "#%02x%02x%02x" % tuple(colour)


def _escape(body: str) -> str:
    return body.replace("&", "&amp;").replace("<", "&lt;").replace(">", "&gt;")


def load(name: str):
    with open(PLAN / name, "r", encoding="utf-8") as handle:
        return json.load(handle)


def project_factory(index: dict):
    projection = index["projection"]
    lon0, lat0 = projection["origin"]
    scale_lon = float(projection["metres_per_degree_lon"])
    scale_lat = float(projection["metres_per_degree_lat"])
    offset = projection.get("offset_m") or (0.0, 0.0)

    def project(lon: float, lat: float) -> tuple[float, float]:
        return ((lon - lon0) * scale_lon + offset[0], (lat0 - lat) * scale_lat + offset[1])

    return project


def building_colour(height: float):
    if height >= 100.0:
        return COLOURS["building_tower"]
    if height >= 50.0:
        return COLOURS["building_high"]
    if height >= 20.0:
        return COLOURS["building_mid"]
    return COLOURS["building_low"]


def draw(canvas: Canvas, px_per_m: float, scene: dict) -> None:
    project = scene["project"]
    wall = scene["wall"]
    water = scene["water"]
    blocks = scene["blocks"]
    roads = scene["roads"]
    streets = scene["streets"]

    # river bodies
    for body in water["bodies"]:
        canvas.polygon([project(*point) for point in body["ring"]], fill=COLOURS["water_fill"], outline=COLOURS["water_edge"], width=2)

    # the declared 183-cell lattice
    for district in scene["districts"]["districts"]:
        for cx, cz in district["chunks"]:
            canvas.polygon(
                [
                    (cx * 128.0, cz * 128.0),
                    ((cx + 1) * 128.0, cz * 128.0),
                    ((cx + 1) * 128.0, (cz + 1) * 128.0),
                    (cx * 128.0, (cz + 1) * 128.0),
                ],
                fill=None,
                outline=COLOURS["grid"],
                width=1,
            )

    # blocks
    for block in blocks["blocks"]:
        canvas.polygon(
            [project(*point) for point in block["ring"]],
            fill=COLOURS["block_fill"],
            outline=COLOURS["block_edge"],
            width=1,
        )

    # street network, then the named arterials on top
    for road in roads["features"]:
        canvas.line([project(*point) for point in road["points"]], COLOURS["street_network"], 1.2)
    for street in streets["streets"]:
        for part in street["parts"]:
            canvas.line([project(*point) for point in part], COLOURS["street_named"], 2.6)

    # buildings
    for feature in scene["buildings"]["features"]:
        height = scene["heights"].get(feature["id"], 0.0)
        canvas.polygon(
            [project(*point) for point in feature["ring"]],
            fill=building_colour(height),
            outline=COLOURS["building_edge"],
            width=1,
        )

    # wall
    ring = [project(*point) for point in wall["wall"]["ring"]]
    canvas.line(ring, COLOURS["wall"], 7.0)
    canvas.line(ring, COLOURS["wall_edge"], 1.6)

    # gates
    for gate in wall["gates"]:
        point = project(*gate["point"])
        if gate["openness"] == "open":
            canvas.circle(point, 6.0, COLOURS["gate_open"])
        else:
            canvas.square(point, 5.5, COLOURS["gate_closed"])


def labels(canvas: Canvas, scene: dict, edge: float = 0.0) -> None:
    project = scene["project"]
    wall = scene["wall"]
    for gate in wall["gates"]:
        point = project(*gate["point"])
        dx = 1.0 if point[0] >= 0 else -1.0
        dz = -1.0 if point[1] >= 0 else 1.0
        anchor = "lm" if dx > 0 else "rm"
        if point[0] > scene["label_edge"]:
            anchor = "rm"
            dx = -1.0
        elif point[0] < -scene["label_edge"]:
            anchor = "lm"
            dx = 1.0
        canvas.text(
            (point[0] + dx * 16.0, point[1] + dz * 12.0),
            f"{gate['name_zh']} {gate['name_en']}",
            15,
            COLOURS["label"] if gate["openness"] == "open" else COLOURS["label_muted"],
            anchor=anchor,
        )
    for district in scene["districts"]["districts"]:
        cells = district["chunks"]
        if not cells:
            continue
        centre = (
            (sum(cell[0] for cell in cells) / len(cells) + 0.5) * 128.0,
            (sum(cell[1] for cell in cells) / len(cells) + 0.5) * 128.0,
        )
        canvas.text(centre, district["label_zh"], 26, COLOURS["district"])
        canvas.text((centre[0], centre[1] + 26.0), district["label"], 15, COLOURS["district"])


def chrome(canvas: Canvas, scene: dict, width: int, height: int, counts: dict, scale: float) -> None:
    # legend panel
    panel_w, panel_h = 760, 372
    x0, y0 = 30, 30
    canvas.rect((x0, y0, x0 + panel_w, y0 + panel_h), fill=COLOURS["panel"])
    canvas.text_px((x0 + 24, y0 + 34), "重庆古城 · 城墙内老城", 34, COLOURS["label"], anchor="lm")
    canvas.text_px((x0 + 24, y0 + 70), "Chongqing walled old city — plan frame v0.2.9", 18, COLOURS["label_muted"], anchor="lm")
    rows = [
        ("chunks", counts["chunks"], "183 cells: 179 wall-touched + 42 shipped slice"),
        ("blocks", counts["blocks"], "street blocks >= 400 m2"),
        ("buildings", counts["buildings"], "ODbL OSM footprints inside the circuit"),
        ("wall", f"{counts['wall_m']:.0f} m", "reconstructed circuit, 8.72 km documented"),
        ("gates", counts["gates"], "9 open / 8 closed · 8 surveyed / 4 derived / 5 inferred"),
        ("water", "长江 + 嘉陵江", "4.35 + 1.96 km2 water polygons"),
    ]
    for index, (key, value, note) in enumerate(rows):
        y = y0 + 110 + index * 34
        canvas.text_px((x0 + 24, y), key, 17, COLOURS["district"], anchor="lm")
        canvas.text_px((x0 + 150, y), str(value), 19, COLOURS["label"], anchor="lm")
        canvas.text_px((x0 + 300, y), note, 14, COLOURS["label_muted"], anchor="lm")
    canvas.text_px(
        (x0 + 24, y0 + panel_h - 22),
        "© OpenStreetMap contributors (ODbL-1.0) · Copernicus DEM GLO-30 · plan frame v0.2.9",
        14,
        COLOURS["attribution"],
        anchor="lm",
    )

    # building height legend
    legend_y = y0 + panel_h + 22
    canvas.rect((x0, legend_y, x0 + 420, legend_y + 88), fill=COLOURS["panel"])
    canvas.text_px((x0 + 20, legend_y + 24), "building massing by height", 16, COLOURS["label"], anchor="lm")
    for index, (label, colour) in enumerate(
        (("< 20 m", COLOURS["building_low"]), ("20-50 m", COLOURS["building_mid"]),
         ("50-100 m", COLOURS["building_high"]), ("> 100 m", COLOURS["building_tower"]))
    ):
        bx = x0 + 22 + index * 100
        canvas.rect((bx, legend_y + 44, bx + 26, legend_y + 66), fill=colour)
        canvas.text_px((bx + 33, legend_y + 56), label, 13, COLOURS["label_muted"], anchor="lm")

    # scale bar and north arrow, bottom right
    bar_px = 500.0 * scale
    bx1 = width - 60
    by = height - 60
    canvas.rect((bx1 - bar_px, by - 5, bx1, by + 5), fill=COLOURS["label"])
    canvas.text_px((bx1 - bar_px, by - 18), "0", 14, COLOURS["label_muted"])
    canvas.text_px((bx1, by - 18), "500 m", 14, COLOURS["label_muted"])
    nx, ny = width - 70, height - 190
    canvas.line([(nx, ny + 40), (nx, ny)], COLOURS["label"], 3)
    canvas.line([(nx, ny), (nx - 9, ny + 16)], COLOURS["label"], 3)
    canvas.line([(nx, ny), (nx + 9, ny + 16)], COLOURS["label"], 3)
    canvas.text_px((nx, ny + 58), "N", 18, COLOURS["label"])


def build_scene() -> dict:
    index = load("geo/index.json")
    project = project_factory(index)
    schema = load("schema.json")
    heights = {
        feature["footprint_id"]: float(feature["height_m"])
        for feature in load("geo/heights.json")["features"]
    }
    return {
        "project": project,
        "schema": schema,
        "wall": load("wall.json"),
        "water": load("water.json"),
        "blocks": load("blocks.json"),
        "districts": load("districts.json"),
        "roads": load("geo/roads.json"),
        "streets": load("streets.json"),
        "buildings": load("geo/footprints.json"),
        "heights": heights,
        "census": load("compiled/frame_census.json"),
        "label_edge": 0.0,
    }


def main(argv=None) -> int:
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--png", type=Path, default=ROOT / "captures" / "v029" / "walled-frame" / "walled-city-plan.png")
    parser.add_argument("--svg", type=Path, default=ROOT / "captures" / "v029" / "walled-frame" / "walled-city-plan.svg")
    parser.add_argument("--px-per-metre", type=float, default=1.6)
    args = parser.parse_args(argv)

    scene = build_scene()
    bounds = scene["schema"]["frame"]["bounds_m"]
    margin = 150.0
    x0, z0 = bounds["min"][0] - margin, bounds["min"][1] - margin
    x1, z1 = bounds["max"][0] + margin, bounds["max"][1] + margin
    width = int(round((x1 - x0) * args.px_per_metre))
    height = int(round((z1 - z0) * args.px_per_metre - 110))
    width = min(width, 5200)
    scale = min(args.px_per_metre, width / (x1 - x0))
    height = int(round((z1 - z0) * scale)) + 150

    scene["label_edge"] = (x1 - x0) * 0.34
    censused = scene["census"]
    counts = {
        "chunks": censused["chunks"]["total"],
        "blocks": censused["blocks"]["total"],
        "buildings": censused["buildings"]["total"],
        "wall_m": censused["wall"]["length_m"],
        "gates": censused["gates"]["total"],
    }

    for canvas, path, is_png in (
        (PngCanvas((width, height), scale, (x0, z0)), args.png, True),
        (
            SvgCanvas((width, height), scale, (x0, z0), "Chongqing walled old city plan"),
            args.svg,
            False,
        ),
    ):
        draw(canvas, scale, scene)
        labels(canvas, scene)
        chrome(canvas, scene, width, height, counts, scale)
        canvas.save(path)
        print(f"wrote {path.relative_to(ROOT)} ({width} x {height})")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
