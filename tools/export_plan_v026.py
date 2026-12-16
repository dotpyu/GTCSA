#!/usr/bin/env python3
"""Render the v0.2.6 W0 graph to SVG (the derived vectors, committed).

Outputs under ``assets/maps/hk_downtown/plan_v026/exports/``:

* ``as-built-v025.svg`` — the v0.2.5 layer alone (before).
* ``city-plan.svg`` — the candidate plan over the as-built underlay (after),
  with independently toggleable district/chunk/as-built/parcel/tram/road/deck/
  walk/portal/crossing/structure/label groups, ids, a metre scale bar and a
  level legend.  Both plans share one frame, so the overlay is exact.
* ``districts/<id>.svg`` — one enlarged plan per district with its ports.
* ``profiles/r4_west_ascent.svg``, ``profiles/r5_east_ascent.svg`` — station and
  height profiles along both hill approaches.
* ``sections/x1.svg`` — a section through the stacked X1 crossing.

Usage
-----
    python3 tools/export_plan_v026.py             # write every SVG
    python3 tools/export_plan_v026.py --check     # fail if a committed SVG drifted
    python3 tools/export_plan_v026.py --plan-dir /tmp/plan-copy

Each file is a pure function of the committed JSON: the ``<desc>`` carries the
graph digest, nothing carries a timestamp, and iteration is sorted.  No layout
decision is made here that is not already in the documents.
"""

from __future__ import annotations

import argparse
import math
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))

import plan_v026 as plan  # noqa: E402

MARGIN = 60
HEADER = 170
CITY_W = 1400
CITY_H = 1150

DISPOSITION_FILL = {
    "retained": None,
    "reworked": "#f1d9cc",
    "public_open_space": "#dbe7d6",
    "excluded": "#dedbd4",
}

COLOURS = {
    "asbuilt": "#b9b5a8",
    "tram": "#c98b2e",
    "road": "#a95331",
    "local": "#757c68",
    "deck": "#386587",
    "walk": "#137b72",
    "port": "#253e45",
    "crossing": "#253e45",
    "parcel": "#c9c8b6",
    "water": "#cfe0e6",
}


class Frame:
    """World (x, z) → SVG (x, y); the before and after plans share a frame."""

    def __init__(self, x0: float, z0: float, scale: float, ox: float, oy: float) -> None:
        self.x0, self.z0, self.scale, self.ox, self.oy = x0, z0, scale, ox, oy

    def __call__(self, x: float, z: float) -> tuple[float, float]:
        return ((x - self.x0) * self.scale + self.ox, (z - self.z0) * self.scale + self.oy)

    def points(self, pts: list[tuple[float, float]]) -> str:
        return " ".join(f"{self(x, z)[0]:.1f},{self(x, z)[1]:.1f}" for x, z in pts)


def city_frame() -> Frame:
    return Frame(plan.CITY_MIN_X, plan.CITY_MIN_Z, 1.0, MARGIN, HEADER)


def district_boxes(schema: dict) -> dict[str, tuple[float, float, float, float]]:
    boxes = {}
    for district in schema["districts"]:
        cells = district["cells_xz_m"]
        boxes[district["id"]] = (
            min(cell[0] for cell in cells),
            min(cell[1] for cell in cells),
            max(cell[2] for cell in cells),
            max(cell[3] for cell in cells),
        )
    return boxes


def svg_header(title: str, desc: str, width: float, height: float) -> list[str]:
    return [
        f'<svg xmlns="http://www.w3.org/2000/svg" width="{width:.0f}" height="{height:.0f}" '
        f'viewBox="0 0 {width:.0f} {height:.0f}">',
        f"<title>{plan.svg_escape(title)}</title>",
        f"<desc>{plan.svg_escape(desc)}</desc>",
        """<defs><style>
 text{font-family:Helvetica,Arial,sans-serif;fill:#26352f}
 .title{font-size:32px;font-weight:bold}.micro{font-size:13px;letter-spacing:1.1px}
 .district{font-size:15px;font-weight:bold;letter-spacing:2px;paint-order:stroke;stroke:#f6f1e1;stroke-width:4px}
 .label{font-size:11px;font-weight:bold;paint-order:stroke;stroke:#f6f1e1;stroke-width:3px}
 .id{font-size:9px;paint-order:stroke;stroke:#f6f1e1;stroke-width:3px;fill:#40544c}
 .caption{font-size:13px}.small{font-size:11px}
 .line{fill:none;stroke-linecap:round;stroke-linejoin:round}
 .road{stroke:#a95331;stroke-width:6}.local{stroke:#757c68;stroke-width:4.5}
 .deck{stroke:#386587;stroke-width:6;stroke-dasharray:18 6}
 .walk{stroke:#137b72;stroke-width:3.6;stroke-dasharray:1.5 5}
 .asbuilt{stroke:#b9b5a8;stroke-width:1.3}
 .tramline{stroke:#c98b2e;stroke-width:2.2;stroke-dasharray:6 3}
 .chunk{fill:none;stroke:#a7a99c;stroke-width:1;stroke-dasharray:4 6}
 .zone{fill:none;stroke:#8e9582;stroke-width:1.6}
 .axis{stroke:#6f7a70;stroke-width:1}
</style></defs>""",
    ]


def district_group(schema: dict, frame: Frame, inset: bool = False) -> list[str]:
    out = ['<g id="layer-districts" class="layer" data-toggle="districts">']
    for district in schema["districts"]:
        for cell in district["cells_xz_m"]:
            pts = [(cell[0], cell[1]), (cell[2], cell[1]), (cell[2], cell[3]), (cell[0], cell[3])]
            out.append(f'<polygon points="{frame.points(pts)}" class="zone"/>')
    out.append("</g>")
    return out


def district_labels(schema: dict, frame: Frame, inset: bool = False) -> list[str]:
    out = ['<g id="layer-district-labels" class="layer" data-toggle="labels">']
    boxes = district_boxes(schema)
    for district in schema["districts"]:
        x0, z0, _, _ = boxes[district["id"]]
        tx, ty = frame(x0 + 8, z0 + (32 if inset else 24))
        cls = "title" if inset else "district"
        out.append(f'<text x="{tx:.1f}" y="{ty:.1f}" class="{cls}">{plan.svg_escape(district["label"].upper())}</text>')
    out.append("</g>")
    return out


def chunk_group(as_built: dict, frame: Frame, labels: bool) -> list[str]:
    out = ['<g id="layer-chunks" class="layer" data-toggle="chunks">']
    for row in as_built["chunks"]:
        x0, x1 = row["bounds_x_m"]
        z0, z1 = row["bounds_z_m"]
        pts = [(x0, z0), (x1, z0), (x1, z1), (x0, z1)]
        fill = DISPOSITION_FILL.get(row["disposition"])
        if fill:
            out.append(
                f'<polygon points="{frame.points(pts)}" fill="{fill}" stroke="none" opacity="0.55">'
                f"<title>{row['disposition']}: {plan.svg_escape(row['reason'])}</title></polygon>"
            )
        out.append(f'<polygon points="{frame.points(pts)}" class="chunk"><title>chunk {row["chunk"]} '
                   f'{row["disposition"]}</title></polygon>')
    if labels:
        for row in as_built["chunks"]:
            if row["disposition"] == "retained":
                continue
            x0, x1 = row["bounds_x_m"]
            z0, z1 = row["bounds_z_m"]
            cx, cz = frame((x0 + x1) / 2, (z0 + z1) / 2)
            out.append(
                f'<text x="{cx:.1f}" y="{cz:.1f}" class="id" text-anchor="middle">{row["disposition"][:7]}</text>'
            )
    out.append("</g>")
    return out


def _intersects(bbox: tuple[float, float, float, float] | None, pts: list[tuple[float, float]]) -> bool:
    if bbox is None:
        return True
    bx0, bz0, bx1, bz1 = bbox
    x0 = min(p[0] for p in pts)
    x1 = max(p[0] for p in pts)
    z0 = min(p[1] for p in pts)
    z1 = max(p[1] for p in pts)
    return not (x1 < bx0 or x0 > bx1 or z1 < bz0 or z0 > bz1)


def as_built_group(baseline: plan.Baseline, frame: Frame,
                   bbox: tuple[float, float, float, float] | None = None) -> list[str]:
    out = ['<g id="layer-asbuilt" class="layer" data-toggle="as-built">']
    for lane in sorted(baseline.metamap["lanes"], key=lambda row: row["id"]):
        pts = baseline._lane_points(lane)
        if len(pts) < 2:
            continue
        xz = [(p[0], p[2]) for p in pts]
        if not _intersects(bbox, xz):
            continue
        out.append(
            f'<polyline points="{frame.points(xz)}" class="line asbuilt">'
            f"<title>{plan.svg_escape(str(lane['street_name']))} (as-built)</title></polyline>"
        )
    out.append("</g>")
    return out


def tram_group(baseline: plan.Baseline, frame: Frame,
               bbox: tuple[float, float, float, float] | None = None) -> list[str]:
    out = ['<g id="layer-tram" class="layer" data-toggle="tram">']
    for row in baseline.tram_rows():
        xz = [(p[0], p[1]) for p in row["points_xz_m"]]
        if not _intersects(bbox, xz):
            continue
        out.append(
            f'<polyline points="{frame.points(xz)}" class="line tramline">'
            f'<title>{plan.svg_escape(row["street_name"])} tram</title></polyline>'
        )
    for stop in baseline.fixture.get("stops", []):
        if bbox and not _intersects(bbox, [(stop["pos"][0], stop["pos"][2])]):
            continue
        x, y = frame(stop["pos"][0], stop["pos"][2])
        out.append(
            f'<circle cx="{x:.1f}" cy="{y:.1f}" r="3.5" fill="#fff4d4" stroke="{COLOURS["tram"]}" stroke-width="2">'
            f"<title>{plan.svg_escape(stop['id'])}</title></circle>"
        )
    out.append("</g>")
    return out


def parcel_group(baseline: plan.Baseline, frame: Frame,
                 bbox: tuple[float, float, float, float] | None = None) -> list[str]:
    out = ['<g id="layer-parcels" class="layer" data-toggle="parcels">']
    for lot in sorted(baseline.fixture.get("lots", []), key=lambda row: row["id"]):
        if lot.get("kind") != "building":
            continue
        cx, cz = lot["center"]
        if bbox and not _intersects(bbox, [(cx, cz)]):
            continue
        w, d = lot["size"]
        yaw = lot.get("yaw_rad", 0.0)
        ca, sa = math.cos(yaw), math.sin(yaw)
        corners = []
        for sx, sz in ((-1, -1), (1, -1), (1, 1), (-1, 1)):
            dx, dz = sx * w / 2, sz * d / 2
            corners.append((cx + dx * ca - dz * sa, cz + dx * sa + dz * ca))
        out.append(
            f'<polygon points="{frame.points(corners)}" fill="{COLOURS["parcel"]}" stroke="#8c8d7c" '
            f'stroke-width="0.5"><title>{plan.svg_escape(lot["id"])}</title></polygon>'
        )
    out.append("</g>")
    return out


def edge_class(edge: dict) -> str:
    if edge["mode"] == "walk":
        return "walk"
    if edge["layer"] == "bridge":
        return "deck"
    if edge["usage"] in ("local_access", "freight", "service_access"):
        return "local"
    return "road"


def graph_groups(graph: plan.Graph, frame: Frame, district: str | None = None) -> list[str]:
    road = ['<g id="layer-road" class="layer" data-toggle="roads">']
    deck = ['<g id="layer-deck" class="layer" data-toggle="decks">']
    walk = ['<g id="layer-walk" class="layer" data-toggle="walks">']
    buckets = {"road": road, "local": road, "deck": deck, "walk": walk}
    for edge in sorted(graph.edges, key=lambda row: row["id"]):
        if district and district not in edge["districts"]:
            continue
        cls = edge_class(edge)
        pts = [(sample[1], sample[3]) for sample in edge["samples"]]
        label = edge.get("design_control") or "supplemental"
        title = (
            f"{edge['id']} · {label} · {edge['mode']} · {edge['width_m']:.1f} m · "
            f"{edge['length_m']:.0f} m · y {edge['elevation_range_m'][0]:.2f}..{edge['elevation_range_m'][1]:.2f}"
        )
        buckets[cls].append(
            f'<polyline points="{frame.points(pts)}" class="line {cls}" data-edge-id="{edge["id"]}">'
            f"<title>{plan.svg_escape(title)}</title></polyline>"
        )
    for group in (road, deck, walk):
        group.append("</g>")
    return road + deck + walk


def port_group(ports: dict, frame: Frame, district: str | None = None, big: bool = False,
               district_box: tuple[float, float, float, float] | None = None) -> list[str]:
    out = ['<g id="layer-portals" class="layer" data-toggle="ports">']
    for port in sorted(ports["ports"], key=lambda row: row["id"]):
        if district and district not in port.get("between", []):
            continue
        x, y = frame(port["pos"][0], port["pos"][2])
        element_id = port["id"].replace(":", "_")
        if port["kind"] == "city_gateway":
            out.append(
                f'<rect id="{element_id}" x="{x - 4:.1f}" y="{y - 4:.1f}" width="8" height="8" fill="#fff4d4" '
                f'stroke="{COLOURS["port"]}" stroke-width="1.6" transform="rotate(45 {x:.1f} {y:.1f})">'
                f"<title>{plan.svg_escape(port['id'])}</title></rect>"
            )
        else:
            out.append(
                f'<circle id="{element_id}" cx="{x:.1f}" cy="{y:.1f}" r="{4.5 if big else 3.5}" fill="#fff4d4" '
                f'stroke="{COLOURS["port"]}" stroke-width="1.4"><title>{plan.svg_escape(port["id"])}</title></circle>'
            )
        if big:
            modes = "/".join(port["modes"])
            text = port["id"].split(":")[-1].replace("border_", "").replace("gw_", "")
            # Keep the label inside the inset: flip it at the right and top edges.
            anchor, dx, dy = "start", 7.0, -5.0
            if district_box:
                cx = (district_box[0] + district_box[2]) / 2
                cz = (district_box[1] + district_box[3]) / 2
                if port["pos"][0] > cx:
                    anchor, dx = "end", -7.0
                if port["pos"][2] < cz:
                    dy = 13.0
            out.append(
                f'<text x="{x + dx:.1f}" y="{y + dy:.1f}" font-size="10" fill="#21332d" '
                f'text-anchor="{anchor}">{plan.svg_escape(text)} {modes} y={port["pos"][1]:.2f}</text>'
            )
    out.append("</g>")
    return out


def crossing_group(graph: plan.Graph, frame: Frame, big: bool = False) -> list[str]:
    out = ['<g id="layer-crossings" class="layer" data-toggle="crossings">']
    for crossing in graph.crossings():
        x, y = frame(*crossing["pos_xz_m"])
        out.append(
            f'<circle id="{crossing["id"].replace(":", "_")}" cx="{x:.1f}" cy="{y:.1f}" r="14" fill="none" '
            f'stroke="{COLOURS["crossing"]}" stroke-width="2"/>'
            f'<circle cx="{x:.1f}" cy="{y:.1f}" r="2.5" fill="{COLOURS["crossing"]}"/>'
            f"<title>{plan.svg_escape(crossing['id'])}</title>"
            f'<text x="{x + 18:.1f}" y="{y + 4:.1f}" class="label">{plan.svg_escape(crossing["label"])}</text>'
        )
        if big:
            for index, support in enumerate(crossing["supports"]):
                out.append(
                    f'<text x="{x + 18:.1f}" y="{y + 18 + index * 12:.1f}" class="id">'
                    f'{plan.svg_escape(support["surface_id"])} y={support["pos"][1]:.2f}</text>'
                )
    out.append("</g>")
    return out


def structure_group(spines: dict, frame: Frame) -> list[str]:
    out = ['<g id="layer-structures" class="layer" data-toggle="structures">']
    for row in spines.get("structures", []):
        x, y = frame(row["pos"][0], row["pos"][2])
        w, d = row["size"][0], row["size"][2]
        out.append(
            f'<rect x="{x - w / 2:.1f}" y="{y - d / 2:.1f}" width="{w:.1f}" height="{d:.1f}" '
            f'fill="#d8d2c4" stroke="#6f6a5e" stroke-width="1"><title>{plan.svg_escape(row["id"])}</title></rect>'
        )
    out.append("</g>")
    return out


def labels_group(graph: plan.Graph, frame: Frame, inset: bool = False) -> list[str]:
    out = ['<g id="layer-labels" class="layer" data-toggle="labels">']
    for edge in sorted(graph.edges, key=lambda row: row["id"]):
        samples = edge["samples"]
        mid = samples[len(samples) // 2]
        x, y = frame(mid[1], mid[3])
        label = edge.get("design_control") or edge["id"].split(":")[-1]
        cls = "id" if inset else "label"
        out.append(
            f'<text x="{x:.1f}" y="{y - 7:.1f}" class="{cls}" text-anchor="middle">{plan.svg_escape(label)}</text>'
        )
    out.append("</g>")
    return out


def scale_bar(frame: Frame, y: float) -> list[str]:
    x0, _ = frame(0.0, 0.0)
    x1, _ = frame(128.0, 0.0)
    return [
        '<g id="scale-bar" class="layer">',
        f'<path d="M{x0:.1f} {y:.1f}v9h{x1 - x0:.1f}v-9" fill="none" stroke="#354238" stroke-width="2"/>',
        f'<text x="{x0 + 4:.1f}" y="{y + 26:.1f}" class="micro">128 m</text>',
        f'<text x="{x0 + 96:.1f}" y="{y + 26:.1f}" class="micro">| X east → | Z south ↓</text>',
        "</g>",
    ]


def legend(x: float, y: float, levels: bool) -> list[str]:
    rows = [
        ("road", "ground trunk (R1–R5, freight, ridge)", None),
        ("deck", "upper deck / bridge layer", "18 5"),
        ("walk", "pedestrian link or stair", "2 5"),
        ("tram", "as-built tram track", "6 3"),
    ]
    out = ['<g id="legend">']
    for index, (cls, text, dash) in enumerate(rows):
        ly = y + index * 20
        dash_attr = f' stroke-dasharray="{dash}"' if dash else ""
        out.append(
            f'<line x1="{x}" y1="{ly}" x2="{x + 34}" y2="{ly}" stroke="{COLOURS[cls]}" '
            f'stroke-width="{2.2 if cls == "tram" else 4}"{dash_attr}/>'
        )
        out.append(f'<text x="{x + 42}" y="{ly + 4}" class="small">{plan.svg_escape(text)}</text>')
    port_y = y + len(rows) * 20
    out.append(
        f'<circle cx="{x + 8}" cy="{port_y}" r="4" fill="#fff4d4" stroke="{COLOURS["port"]}" stroke-width="1.4"/>'
        f'<rect x="{x + 28}" y="{port_y - 4}" width="8" height="8" fill="#fff4d4" stroke="{COLOURS["port"]}" '
        f'stroke-width="1.4" transform="rotate(45 {x + 32} {port_y})"/>'
        f'<text x="{x + 42}" y="{port_y + 4}" class="small">border port · city gateway</text>'
    )
    cross_y = port_y + 20
    out.append(
        f'<circle cx="{x + 17}" cy="{cross_y}" r="7" fill="none" stroke="{COLOURS["crossing"]}" stroke-width="1.6"/>'
        f'<text x="{x + 42}" y="{cross_y + 4}" class="small">stacked crossing (sections/)</text>'
    )
    if levels:
        out.append(
            f'<text x="{x}" y="{cross_y + 26}" class="micro">LEVELS  grade y=0.00..0.10 · X1 arcade +7.00 · '
            f'X1 roadway +14.00</text>'
        )
    out.append("</g>")
    return out


# ---------------------------------------------------------------------------
# Documents
# ---------------------------------------------------------------------------


def render_city_plan(schema: dict, spines: dict, as_built: dict, ports: dict,
                     baseline: plan.Baseline, graph: plan.Graph) -> str:
    frame = city_frame()
    desc = (
        "v0.2.6 W0 candidate city plan (after) over the v0.2.5 as-built layer (before) in one "
        f"1,280 x 768 m frame. graph {graph.spines_digest} · as-built {as_built['digest']}"
    )
    out = svg_header("GTCSA v0.2.6 W0 candidate city plan", desc, CITY_W, CITY_H)
    out += [
        '<rect width="100%" height="100%" fill="#f6f2e6"/>',
        '<text x="60" y="42" class="micro">GTCSA  /  v0.2.6  /  W0 CITY GRAPH  /  OPTION B  /  BEFORE + AFTER</text>',
        '<text x="60" y="86" class="title">One city, five districts</text>',
        f'<text x="60" y="116" class="caption">Design studies in world metres, not a survey. '
        f'{len(graph.edges)} candidate edges / {as_built["graph_stats"]["length_m"]:.0f} m · '
        f'{ports["counts"]["ports"]} ports ({ports["counts"]["district_border"]} border, '
        f'{ports["counts"]["city_gateway"]} gateway)</text>',
        f'<text x="60" y="138" class="small">Graph {graph.spines_digest} · as-built {as_built["digest"]} · '
        f'dispositions {as_built["dispositions"]["retained"]} retained / '
        f'{as_built["dispositions"]["reworked"]} reworked / '
        f'{as_built["dispositions"]["public_open_space"]} open space / '
        f'{as_built["dispositions"]["excluded"]} excluded</text>',
        f'<rect x="{MARGIN}" y="{HEADER}" width="{plan.CITY_MAX_X - plan.CITY_MIN_X}" '
        f'height="{plan.CITY_MAX_Z - plan.CITY_MIN_Z}" fill="#eae7d8"/>',
        f'<rect x="{frame(plan.CITY_MIN_X, plan.CITY_MIN_Z)[0]:.1f}" '
        f'y="{frame(plan.CITY_MIN_X, plan.CITY_MIN_Z)[1]:.1f}" '
        f'width="{plan.CITY_MAX_X - plan.CITY_MIN_X}" height="96" fill="{COLOURS["water"]}" opacity="0.55"/>',
    ]
    out += district_group(schema, frame)
    out += chunk_group(as_built, frame, labels=False)
    out += as_built_group(baseline, frame)
    out += parcel_group(baseline, frame)
    out += tram_group(baseline, frame)
    out += graph_groups(graph, frame)
    out += structure_group(spines, frame)
    out += port_group(ports, frame)
    out += crossing_group(graph, frame)
    out += labels_group(graph, frame)
    out += district_labels(schema, frame)
    out += legend(60, 1000, levels=True)
    out += scale_bar(frame, 1006)
    out.append("</svg>")
    return "\n".join(out) + "\n"


def render_as_built(schema: dict, as_built: dict, baseline: plan.Baseline) -> str:
    frame = city_frame()
    desc = f"v0.2.5 as-built layer (before). as-built digest {as_built['digest']}"
    out = svg_header("GTCSA v0.2.5 as-built layer", desc, CITY_W, CITY_H)
    out += [
        '<rect width="100%" height="100%" fill="#f6f2e6"/>',
        '<text x="60" y="42" class="micro">GTCSA  /  v0.2.6 W0  /  AS-BUILT IMPORT  /  v0.2.5</text>',
        '<text x="60" y="86" class="title">Before: the shipped city</text>',
        f'<text x="60" y="116" class="caption">'
        f'{as_built["imports"]["centerlines"]["lanes"]} lanes / '
        f'{as_built["imports"]["centerlines"]["drawn_lane_length_m"]:.0f} m · '
        f'{as_built["imports"]["tram"]["lanes"]} tram lanes · '
        f'{as_built["imports"]["parcels"]["lots"]} parcels · '
        f'{as_built["imports"]["doors"]["sockets"]} compiled sockets</text>',
        f'<text x="60" y="138" class="small">Same frame as city-plan.svg: x {plan.CITY_MIN_X:.0f}..'
        f'{plan.CITY_MAX_X:.0f}, z {plan.CITY_MIN_Z:.0f}..{plan.CITY_MAX_Z:.0f}, 128 m chunks; '
        f'signed hero seam {as_built["hero"]["seam_chunk"]}</text>',
        f'<rect x="{MARGIN}" y="{HEADER}" width="{plan.CITY_MAX_X - plan.CITY_MIN_X}" '
        f'height="{plan.CITY_MAX_Z - plan.CITY_MIN_Z}" fill="#eae7d8"/>',
        f'<rect x="{frame(plan.CITY_MIN_X, plan.CITY_MIN_Z)[0]:.1f}" '
        f'y="{frame(plan.CITY_MIN_X, plan.CITY_MIN_Z)[1]:.1f}" '
        f'width="{plan.CITY_MAX_X - plan.CITY_MIN_X}" height="96" fill="{COLOURS["water"]}" opacity="0.55"/>',
    ]
    out += district_group(schema, frame)
    out += chunk_group(as_built, frame, labels=False)
    out += as_built_group(baseline, frame)
    out += parcel_group(baseline, frame)
    out += tram_group(baseline, frame)
    hx0, hz0 = frame(-128.0, -128.0)
    out += [
        f'<rect x="{hx0:.1f}" y="{hz0:.1f}" width="256" height="256" fill="none" stroke="#253e45" '
        f'stroke-width="2.5" stroke-dasharray="8 4"/>',
        f'<text x="{hx0 + 6:.1f}" y="{hz0 + 18:.1f}" class="label">HERO ENVELOPE</text>',
    ]
    seam = as_built["hero"]["seam_chunk"]
    sx, sz = frame(seam[0] * plan.CHUNK_M, seam[1] * plan.CHUNK_M)
    out += [
        f'<rect x="{sx:.1f}" y="{sz:.1f}" width="128" height="128" fill="none" stroke="#a95331" stroke-width="3"/>',
        f'<text x="{sx + 6:.1f}" y="{sz + 20:.1f}" class="label">SIGNED SEAM {seam}</text>',
    ]
    out += district_labels(schema, frame)
    out += legend(60, 1000, levels=False)
    out += scale_bar(frame, 1006)
    out.append("</svg>")
    return "\n".join(out) + "\n"


def render_district(schema: dict, spines: dict, as_built: dict, ports: dict,
                    baseline: plan.Baseline, graph: plan.Graph, district: dict) -> str:
    boxes = district_boxes(schema)[district["id"]]
    margin = 14.0
    x0, z0, x1, z1 = boxes[0] - margin, boxes[1] - margin, boxes[2] + margin, boxes[3] + margin
    scale = 1.55
    frame = Frame(x0, z0, scale, 40, 132)
    width = (x1 - x0) * scale + 80
    map_bottom = 132 + (z1 - z0) * scale
    height = map_bottom + 120
    desc = (
        f"v0.2.6 W0 {district['label']} inset. graph {graph.spines_digest} · "
        f"cells {district['cells_xz_m']} · reference {district['reference']}"
    )
    out = svg_header(f"GTCSA v0.2.6 W0 — {district['label']}", desc, width, height)
    out += [
        '<rect width="100%" height="100%" fill="#f6f2e6"/>',
        '<text x="40" y="40" class="micro">GTCSA  /  v0.2.6 W0  /  DISTRICT INSET</text>',
        f'<text x="40" y="80" class="title">{plan.svg_escape(district["label"])}</text>',
        f'<text x="40" y="104" class="caption">{district["chunks"]} chunks · '
        f'X {boxes[0]:.0f}..{boxes[2]:.0f} · Z {boxes[1]:.0f}..{boxes[3]:.0f} · '
        f'reference {plan.svg_escape(district["reference"])}</text>',
        f'<clipPath id="inset"><rect x="0" y="120" width="{width:.0f}" height="{map_bottom - 118:.0f}"/></clipPath>',
        '<g clip-path="url(#inset)">',
        f'<rect x="{frame(x0, z0)[0]:.1f}" y="{frame(x0, z0)[1]:.1f}" '
        f'width="{(x1 - x0) * scale:.1f}" height="{(z1 - z0) * scale:.1f}" fill="#eae7d8"/>',
    ]
    out += district_group(schema, frame, inset=True)
    out += chunk_group(as_built, frame, labels=False)
    out += as_built_group(baseline, frame, (x0, z0, x1, z1))
    out += parcel_group(baseline, frame, (x0, z0, x1, z1))
    out += tram_group(baseline, frame, (x0, z0, x1, z1))
    out += graph_groups(graph, frame, district=district["id"])
    out += structure_group(spines, frame)
    out += port_group(ports, frame, district=district["id"], big=True,
                      district_box=(x0, z0, x1, z1))
    out += crossing_group(graph, frame, big=True)
    out += labels_group(graph, frame, inset=True)
    out += [
        "</g>",
        f'<text x="40" y="{height - 58:.0f}" class="small">Ports carry both neighbour ids; a port is legal '
        f'only when both districts sign it. Levels: grade y≈0, X1 arcade +7, X1 roadway +14.</text>',
        f'<text x="40" y="{height - 34:.0f}" class="small">graph {graph.spines_digest}</text>',
        "</svg>",
    ]
    return "\n".join(out) + "\n"


def render_profile(graph: plan.Graph, ports: dict, edge: dict, title: str, note: str) -> str:
    width, height = 1240, 500
    left, right, top, bottom = 110, 1190, 100, 380
    length = max(1.0, edge["length_m"])
    ymax = max(2.0, edge["elevation_range_m"][1] + 2.0)
    ymin = min(-1.0, edge["elevation_range_m"][0] - 1.0)

    def sx(s: float) -> float:
        return left + (right - left) * s / length

    def sy(y: float) -> float:
        return bottom - (bottom - top) * (y - ymin) / (ymax - ymin)

    out = svg_header(title, f"{edge['id']} profile. {note}", width, height)
    out += [
        '<rect width="100%" height="100%" fill="#f6f2e6"/>',
        '<text x="40" y="36" class="micro">GTCSA  /  v0.2.6 W0  /  HILL APPROACH PROFILE</text>',
        f'<text x="40" y="72" class="title">{plan.svg_escape(title)}</text>',
        f'<text x="40" y="{bottom + 44}" class="small">{plan.svg_escape(note)}</text>',
        f'<text x="40" y="{bottom + 66}" class="small">edge {plan.svg_escape(edge["id"])} · {length:.0f} m · '
        f'max |grade| {abs(edge["grade_pct"]["max_abs"]):.2f}% · min radius '
        f'{("n/a" if edge["min_radius_m"] is None else format(edge["min_radius_m"], ".1f") + " m")} · '
        f'as-built support {edge["as_built_support_pct"]:.0f}% · basis '
        f'{plan.svg_escape(edge["elevation"]["basis"])}</text>',
    ]
    y = 0.0
    while y <= ymax + 1e-6:
        out.append(
            f'<line x1="{left}" y1="{sy(y):.1f}" x2="{right}" y2="{sy(y):.1f}" class="axis" opacity="0.4"/>'
            f'<text x="{left - 8}" y="{sy(y) + 4:.1f}" class="small" text-anchor="end">{y:.0f} m</text>'
        )
        y += 2.0
    s = 0.0
    while s <= length:
        out.append(
            f'<line x1="{sx(s):.1f}" y1="{top}" x2="{sx(s):.1f}" y2="{bottom}" class="axis" opacity="0.22"/>'
            f'<text x="{sx(s):.1f}" y="{bottom + 20}" class="small" text-anchor="middle">{s:.0f}</text>'
        )
        s += 100.0
    out += [
        f'<line x1="{left}" y1="{bottom}" x2="{right}" y2="{bottom}" stroke="#354238" stroke-width="1.5"/>',
        f'<line x1="{left}" y1="{top}" x2="{left}" y2="{bottom}" stroke="#354238" stroke-width="1.5"/>',
        f'<text x="{right}" y="{top - 10}" class="id" text-anchor="end">station (m) → · height (m) ↑</text>',
    ]
    path = " ".join(f"{sx(sample[0]):.1f},{sy(sample[2]):.1f}" for sample in edge["samples"])
    out.append(f'<polyline points="{path}" fill="none" stroke="{COLOURS["road"]}" stroke-width="3"/>')
    relief = edge["elevation_range_m"][1] - edge["elevation_range_m"][0]
    if relief < 0.5:
        out += [
            f'<rect x="{left + 24}" y="{top + 40}" width="{right - left - 48}" height="58" fill="#f1d9cc" '
            f'stroke="#a95331" stroke-width="1" opacity="0.8"/>',
            f'<text x="{left + 38}" y="{top + 66}" font-size="15" font-weight="bold" '
            f'fill="#7d2f16">NO AUTHORED RELIEF: sampled height range '
            f'{edge["elevation_range_m"][0]:.2f}..{edge["elevation_range_m"][1]:.2f} m</text>',
            f'<text x="{left + 38}" y="{top + 86}" class="small">The Mid-Levels ascent is an open item '
            f'(w0:open:hillside_relief); this profile is not a proposed grade.</text>',
        ]
    for port in sorted(ports["ports"], key=lambda row: row["id"]):
        if port["edge"] != edge["id"]:
            continue
        x, ypos = sx(port["station_m"]), sy(port["pos"][1])
        out.append(
            f'<rect x="{x - 3.5:.1f}" y="{ypos - 3.5:.1f}" width="7" height="7" fill="#fff4d4" '
            f'stroke="{COLOURS["port"]}" stroke-width="1.4" transform="rotate(45 {x:.1f} {ypos:.1f})">'
            f"<title>{plan.svg_escape(port['id'])}</title></rect>"
        )
        out.append(
            f'<text x="{x:.1f}" y="{ypos - 9:.1f}" class="id" text-anchor="middle">'
            f'{plan.svg_escape(port["id"].split(":")[-1])}</text>'
        )
    out.append("</svg>")
    return "\n".join(out) + "\n"


def render_section(graph: plan.Graph) -> str:
    crossing = graph.crossings()[0]
    width, height = 1240, 900
    origin_x, ground_y = 90.0, 760.0
    horizontal = 30.0
    vertical = 44.0
    lower = crossing["supports"][0]
    lower_edge = graph.by_id[lower["edge"]]
    station, _, _ = graph.project_xz(lower_edge, *crossing["pos_xz_m"])
    tangent = graph.tangent_at(lower_edge, station)
    normal = (-tangent[1], tangent[0])

    def lateral(x: float, z: float) -> float:
        return (x - crossing["pos_xz_m"][0]) * normal[0] + (z - crossing["pos_xz_m"][1]) * normal[1]

    def X(offset: float) -> float:
        return origin_x + (offset + 18.0) * horizontal

    def Y(y: float) -> float:
        return ground_y - y * vertical

    out = svg_header(
        f"GTCSA v0.2.6 W0 — section {crossing['label']}",
        f"Section through {crossing['id']}; clearances are computed from the graph, not drawn by hand.",
        width,
        height,
    )
    out += [
        '<rect width="100%" height="100%" fill="#f6f2e6"/>',
        '<text x="40" y="36" class="micro">GTCSA  /  v0.2.6 W0  /  STACKED CROSSING SECTION</text>',
        '<text x="40" y="74" class="title">X1 — three supports, three ids</text>',
        '<text x="40" y="100" class="caption">Freight street at grade · arcade at +7 m · curved roadway at '
        '+14 m. No turn exists between levels; only the junctions at the ends connect them.</text>',
        f'<text x="{width - 40}" y="100" class="small" text-anchor="end">vertical ×{vertical / horizontal:.2f}</text>',
        f'<line x1="{X(-16)}" y1="{Y(0)}" x2="{X(30)}" y2="{Y(0)}" stroke="#354238" stroke-width="2"/>',
        f'<rect x="{X(-16)}" y="{Y(0)}" width="{36 * horizontal}" height="24" fill="#cbbfa9"/>',
        f'<text x="{X(-15)}" y="{Y(0) + 40}" class="small">ground plate y=0 (as-built)</text>',
    ]
    offsets = {}
    for support in crossing["supports"]:
        edge = graph.by_id[support["edge"]]
        station_now, _, _ = graph.project_xz(edge, *crossing["pos_xz_m"])
        pos = graph.sample_at_station(edge, station_now)
        offsets[support["edge"]] = lateral(pos[1], pos[3])
    for support in crossing["supports"]:
        edge = graph.by_id[support["edge"]]
        half = edge["width_m"] / 2.0
        centre = offsets[support["edge"]]
        y = support["pos"][1]
        if edge["layer"] == "bridge":
            out.append(
                f'<rect x="{X(centre - half):.1f}" y="{Y(y):.1f}" width="{edge["width_m"] * horizontal:.1f}" '
                f'height="{max(5.0, edge["thickness_m"] * vertical):.1f}" fill="#cfd8dd" '
                f'stroke="{COLOURS["deck"]}" stroke-width="2"/>'
            )
        else:
            out.append(
                f'<rect x="{X(centre - half):.1f}" y="{Y(y):.1f}" width="{edge["width_m"] * horizontal:.1f}" '
                f'height="16" fill="#c6b8a4" stroke="{COLOURS["road"]}" stroke-width="2"/>'
            )
        out.append(
            f'<text x="{X(centre - half) + 6:.1f}" y="{Y(y) - 9:.1f}" class="small">'
            f'{plan.svg_escape(support["surface_id"])} · {edge["width_m"]:.1f} m · y={y:.2f}</text>'
        )
    for index, clearance in enumerate(crossing["clearances"]):
        x = X(7 + index * 5)
        out.append(
            f'<line x1="{x:.1f}" y1="{Y(clearance["lower_top_m"]):.1f}" x2="{x:.1f}" '
            f'y2="{Y(clearance["upper_underside_m"]):.1f}" stroke="#a95331" stroke-width="1.4"/>'
            f'<line x1="{x - 5:.1f}" y1="{Y(clearance["lower_top_m"]):.1f}" x2="{x + 5:.1f}" '
            f'y2="{Y(clearance["lower_top_m"]):.1f}" stroke="#a95331" stroke-width="1.4"/>'
            f'<line x1="{x - 5:.1f}" y1="{Y(clearance["upper_underside_m"]):.1f}" x2="{x + 5:.1f}" '
            f'y2="{Y(clearance["upper_underside_m"]):.1f}" stroke="#a95331" stroke-width="1.4"/>'
        )
        out.append(
            f'<text x="{x + 8:.1f}" y="{Y((clearance["lower_top_m"] + clearance["upper_underside_m"]) / 2):.1f}" '
            f'class="small">{clearance["clearance_m"]:.2f} m clear (min {clearance["required_m"]:.1f})</text>'
        )
    summary = " · ".join(
        f"{row['between'][0]} → {row['between'][1]} {row['clearance_m']:.2f} m"
        for row in crossing["clearances"]
    )
    out += [
        f'<text x="40" y="{height - 74}" class="small">Computed: {plan.svg_escape(summary)}</text>',
        f'<text x="40" y="{height - 52}" class="small">U1 east end lands at '
        f'{plan.svg_escape(graph.by_id["w0:spine:u1"]["socket_to"]["id"])}; the arcade rejoins the freight at '
        f'w0:junction:x1_south_landing. Both U1 piers stand 20+ m either side of X1, outside the '
        f'freight clear volume, so they are not cut by this section.</text>',
        f'<text x="40" y="{height - 30}" class="small">Lateral offsets are projected on the freight normal; '
        f'vertical ×{vertical / horizontal:.2f} for readability. graph {graph.spines_digest}</text>',
        "</svg>",
    ]
    return "\n".join(out) + "\n"


def build_outputs(plan_dir: Path) -> dict[str, str]:
    schema = plan.load_json(plan_dir / "schema.json")
    spines = plan.load_json(plan_dir / "spines.json")
    as_built = plan.load_json(plan_dir / "as_built.json")
    ports = plan.load_json(plan_dir / "ports.json")
    baseline = plan.Baseline()
    graph = plan.Graph(schema, spines, baseline)
    outputs = {
        "city-plan.svg": render_city_plan(schema, spines, as_built, ports, baseline, graph),
        "as-built-v025.svg": render_as_built(schema, as_built, baseline),
        "sections/x1.svg": render_section(graph),
        "profiles/r4_west_ascent.svg": render_profile(
            graph, ports, graph.by_id["w0:spine:r4"], "R4 west ascent",
            "Sampled as-built elevation along R4. The shipped city is a flat y=0 plate: no authored relief "
            "exists yet, so the Mid-Levels climb is listed as an open item rather than invented.",
        ),
        "profiles/r5_east_ascent.svg": render_profile(
            graph, ports, graph.by_id["w0:spine:r5"], "R5 east ascent",
            "Sampled as-built elevation along R5. The switchbacks are horizontal only; D5/W1 must supply the "
            "terrain before these grades can be signed.",
        ),
    }
    for district in schema["districts"]:
        outputs[f"districts/{district['id']}.svg"] = render_district(
            schema, spines, as_built, ports, baseline, graph, district
        )
    return outputs


def staleness(plan_dir: Path) -> list[dict]:
    problems = []
    for name, text in sorted(build_outputs(plan_dir).items()):
        path = plan_dir / "exports" / name
        if not path.exists():
            problems.append(plan.issue("error", "exports.missing", f"missing committed export {name}", f"exports/{name}"))
        elif path.read_text(encoding="utf-8") != text:
            problems.append(
                plan.issue("error", "exports.stale",
                           f"{name} differs from a fresh render; run python3 tools/export_plan_v026.py",
                           f"exports/{name}")
            )
    return problems


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("--plan-dir", default=None, help="alternate plan directory (tests)")
    parser.add_argument("--check", action="store_true", help="compare committed exports instead of writing")
    args = parser.parse_args(argv)
    plan_dir = Path(args.plan_dir).resolve() if args.plan_dir else plan.PLAN_DIR
    outputs = build_outputs(plan_dir)
    failed = False
    for name, text in sorted(outputs.items()):
        path = plan_dir / "exports" / name
        if args.check:
            if not path.exists():
                print(f"MISSING {plan.rel(path)}")
                failed = True
            elif path.read_text(encoding="utf-8") != text:
                print(f"STALE   {plan.rel(path)}")
                failed = True
            else:
                print(f"ok      {plan.rel(path)}")
        else:
            path.parent.mkdir(parents=True, exist_ok=True)
            path.write_text(text, encoding="utf-8")
            print(f"wrote   {plan.rel(path)}")
    return 1 if failed else 0


if __name__ == "__main__":
    raise SystemExit(main())
