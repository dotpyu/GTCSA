#!/usr/bin/env python3
"""Compile the playable Chongqing hero slice into runtime map documents.

Input  (merged `chongqing/geo` layer, ODbL / Copernicus):
    map_sources/chongqing/geo/normalized/chongqing_metamap.json
    map_sources/chongqing/geo/normalized/chongqing_building_lots.json
    map_sources/chongqing/geo/normalized/chongqing_elevation.json

Output (new files only, never an existing asset):
    assets/maps/chongqing_cbd/metamap.json       CityMetaMap schema v3
    assets/maps/chongqing_cbd/building_lots.json BuildingLotsDocument schema v2
    assets/maps/chongqing_cbd/slice.json         slice window, re-base and census
    assets/maps/chongqing_cbd/ATTRIBUTION.md     ODbL + Copernicus notices

The slice is the brief's `0.55-0.7 km²` hero window over Jiefangbei and
Hongyadong: 768 x 896 m = 0.69 km², aligned to the 128 m chunk grid (6 x 7).
The extra southern row keeps 新华国际 and the whole 解放碑 square playable.

Vertical datum: **river surface = 0 m**, i.e. every published `y` is the
real-world elevation minus 168 m (the Yangtze/Jialing level at the confluence,
`chongqing_elevation.json statistics.river_level_estimate_m`).

The slice keeps the real OSM road graph, the real footprints and the real
bridges/tunnels. It does not invent parcels, so a sparse block stays sparse.
"""

from __future__ import annotations

import argparse
import json
import math
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
GEO = ROOT / "map_sources" / "chongqing" / "geo" / "normalized"
OUT = ROOT / "assets" / "maps" / "chongqing_cbd"

sys.path.insert(0, str(ROOT / "tools"))
import city_pipeline  # noqa: E402

#: Slice window in the geo layer's local ENU metres (aligned to 128 m chunks).
#: `6 x 7` = 768 x 896 m: the extra southern row keeps 新华国际 (160 m S of the
#: monument) and the whole 解放碑 square inside the playable window.
WINDOW = {"x0": -512.0, "x1": 256.0, "z0": 512.0, "z1": 1408.0}
#: Shift applied to every x/z so the slice starts at (0, 0): `x + 512`,
#: `z - 512` for the window above.
SHIFT_X_M = 512.0
SHIFT_Z_M = -512.0
#: Water-surface datum of the geo layer (metres above sea level).
RIVER_DATUM_M = 168.0
#: Copernicus GLO-30 is a surface model: the surrounding towers bias the plaza
#: up to ~265 m ASL while the verified 解放碑 deck is 249 m ASL. Subtract a
#: calibration that reaches this maximum above the dense CBD and fades out at
#: the river, so the water/quay stays on the 168 m datum and the deck lands at
#: `249 - 168 = 81 m` above the river. The metre scale is untouched.
DSM_BIAS_M = 16.0
#: Height above the river where the full surface-model bias is applied.
DSM_BIAS_FULL_ABOVE_RIVER_M = 60.0


def calibrated_y(elevation_asl_m: float) -> float:
    """Slice metres above the river, corrected for the CBD surface-model bias."""
    above = max(0.0, elevation_asl_m - RIVER_DATUM_M)
    bias = DSM_BIAS_M * min(1.0, above / DSM_BIAS_FULL_ABOVE_RIVER_M)
    return elevation_asl_m - RIVER_DATUM_M - bias


CHUNK_M = 128.0
CHUNKS_X = 6
CHUNKS_Z = 7
#: Verified 解放碑 square: 106 m E-W x 102 m N-S, centred on the monument.
PLAZA_HALF_X_M = 53.0
PLAZA_HALF_Z_M = 51.0
#: Landmark footprints that physically frame the square (for example 时代广场
#: on the north side) stay even when their podium edge touches the deck.
SKYLINE_OSM_IDS = {
    1314075403,  # WFC
    704026256,   # 英利
    64902246,    # WTC
    412612151,   # Westin
    486221602,   # 新华国际
    439938678,   # 金渝
    1309512033,  # 复星
    412612144,   # 时代广场
    412612147,   # 大都会
    230583760,   # 凯悦
}


def obb_hits_plaza(cx: float, cz: float, hx: float, hz: float, yaw: float) -> bool:
    """SAT test between a rotated footprint and the axis-aligned plaza square."""
    ux = (math.cos(yaw), math.sin(yaw))
    uz = (-math.sin(yaw), math.cos(yaw))
    for ax in ((1.0, 0.0), (0.0, 1.0), ux, uz):
        lot_r = hx * abs(ux[0] * ax[0] + ux[1] * ax[1]) + hz * abs(
            uz[0] * ax[0] + uz[1] * ax[1]
        )
        lot_c = cx * ax[0] + cz * ax[1]
        rect_r = PLAZA_HALF_X_M * abs(ax[0]) + PLAZA_HALF_Z_M * abs(ax[1])
        if abs(lot_c) > lot_r + rect_r:
            return False
    return True

DISTRICTS = {
    "hongyadong": {
        "label": "Hongyadong",
        "label_zh": "洪崖洞",
        "role": "cliff_vertical_poi",
        "note": "13-level stilt stack on the Jialing cliff; stair chokepoint and night-light landmark",
    },
    "jialing_riverside": {
        "label": "Jialing riverside",
        "label_zh": "嘉陵江滨江",
        "role": "low_waterfront",
        "note": "Jiabin Road strip at river level; fast lane, retaining walls, escape route",
    },
    "jiefangbei": {
        "label": "Jiefangbei",
        "label_zh": "解放碑",
        "role": "ridge_retail_core",
        "note": "pedestrian grid and monument plaza on the ridge, the slice's navigation hub",
    },
}


def load(path: Path):
    with open(path, "r", encoding="utf-8") as handle:
        return json.load(handle)


def to_slice(x: float, z: float) -> tuple[float, float]:
    """Slice-frame metres from geo-layer metres."""
    return x + SHIFT_X_M, z + SHIFT_Z_M


def to_geo(x: float, z: float) -> tuple[float, float]:
    """Geo-layer metres from slice-frame metres."""
    return x - SHIFT_X_M, z - SHIFT_Z_M


def in_window(x: float, z: float) -> bool:
    return WINDOW["x0"] <= x <= WINDOW["x1"] and WINDOW["z0"] <= z <= WINDOW["z1"]


def slice_coord(x: float, z: float) -> tuple[int, int] | None:
    """Chunk of a *geo-frame* point, or ``None`` outside the slice."""
    if not in_window(x, z):
        return None
    sx, sz = to_slice(x, z)
    cx = int(sx // CHUNK_M)
    cz = int(sz // CHUNK_M)
    return min(max(cx, 0), CHUNKS_X - 1), min(max(cz, 0), CHUNKS_Z - 1)


def district_of(x: float, z: float) -> str:
    """Chongqing district for a *slice-frame* point."""
    if z < 260.0:
        return "hongyadong" if x > 300.0 else "jialing_riverside"
    return "jiefangbei"


class Dem:
    def __init__(self, document: dict):
        grid = document["elevation"]
        self.origin_x = float(grid["origin_x_m"])
        self.origin_z = float(grid["origin_z_m"])
        self.step = float(grid["step_m"])
        self.cols = int(grid["cols"])
        self.rows = int(grid["rows"])
        self.heights = document["heights_dm"]

    def at(self, x: float, z: float) -> float | None:
        """Nearest valid DEM cell in metres above sea level."""
        col = int(round((x - self.origin_x) / self.step))
        row = int(round((z - self.origin_z) / self.step))
        for radius in range(0, 4):
            for dc in range(-radius, radius + 1):
                for dr in range(-radius, radius + 1):
                    c, r = col + dc, row + dr
                    if 0 <= c < self.cols and 0 <= r < self.rows:
                        value = self.heights[r][c]
                        if value is not None:
                            return value / 10.0
        return None


def slice_metamap(source: dict, dem: Dem) -> tuple[dict, dict]:
    nodes, node_ids, node_pos = [], {}, {}
    for node in source["nodes"]:
        x, y, z = node["pos"]
        if not in_window(x, z):
            continue
        sx, sz = to_slice(x, z)
        new_id = len(nodes)
        node_ids[node["id"]] = new_id
        node_pos[node["id"]] = (x, y, z)
        nodes.append(
            {
                "id": new_id,
                "name": node["name"],
                "pos": [round(sx, 2), round(calibrated_y(y), 2), round(sz, 2)],
                "junction_id": None,
                "width_m": node.get("width_m", 4.0),
                "lane_kind": node.get("lane_kind", "road"),
                "stop": node.get("stop"),
                "osm_node_id": node.get("osm_node_id"),
            }
        )

    lanes, lane_ids = [], {}
    for lane in source["lanes"]:
        if lane["from_node"] not in node_ids or lane["to_node"] not in node_ids:
            continue
        points = lane.get("control_points") or [
            list(node_pos[lane["from_node"]]),
            list(node_pos[lane["to_node"]]),
        ]
        if points and not all(in_window(point[0], point[2]) for point in points):
            continue
        new_id = len(lanes)
        lane_ids[lane["id"]] = new_id
        centre_x = sum(point[0] for point in points) / len(points) + SHIFT_X_M
        centre_z = sum(point[2] for point in points) / len(points) + SHIFT_Z_M
        lanes.append(
            {
                "id": new_id,
                "street_name": lane["street_name"],
                "district": district_of(centre_x, centre_z),
                "class": lane["class"],
                "from_node": node_ids[lane["from_node"]],
                "to_node": node_ids[lane["to_node"]],
                "left_adjacent_lane": None,
                "right_adjacent_lane": None,
                "width_m": lane["width_m"],
                "speed_limit_mps": lane["speed_limit_mps"],
                "is_tram_track": lane.get("is_tram_track", False),
                "control_points": [
                    [round(point[0] + SHIFT_X_M, 2), round(calibrated_y(point[1]), 2), round(point[2] + SHIFT_Z_M, 2)]
                    for point in points
                ],
                "lane_kind": lane.get("lane_kind", "road"),
                "two_way": lane.get("two_way", False),
                "stop_label": lane.get("stop_label"),
                "lanes_total": int(lane.get("lanes_total") or 1),
                "bridge": bool(lane.get("bridge", False)),
                "tunnel": bool(lane.get("tunnel", False)),
            }
        )

    # Same-direction adjacency, rebuilt on the slice ids.
    by_key: dict[tuple[str, int, int], list[int]] = {}
    for lane in lanes:
        key = (lane["street_name"], lane["from_node"], lane["to_node"])
        by_key.setdefault(key, []).append(lane["id"])
    for ids in by_key.values():
        for index, lane_id in enumerate(ids):
            lanes[lane_id]["left_adjacent_lane"] = ids[index - 1] if index else None
            lanes[lane_id]["right_adjacent_lane"] = ids[index + 1] if index + 1 < len(ids) else None

    intersections = []
    for junction in source["intersections"]:
        incoming = [lane_ids[lane] for lane in junction["incoming_lanes"] if lane in lane_ids]
        outgoing = [lane_ids[lane] for lane in junction["outgoing_lanes"] if lane in lane_ids]
        if not incoming and not outgoing:
            continue
        x, y, z = junction["center"]
        if not in_window(x, z):
            continue
        sx, sz = to_slice(x, z)
        intersections.append(
            {
                "id": len(intersections),
                "name": junction["name"],
                "center": [round(sx, 2), round(calibrated_y(y), 2), round(sz, 2)],
                "radius_m": junction["radius_m"],
                "incoming_lanes": incoming,
                "outgoing_lanes": outgoing,
                "has_traffic_light": junction["has_traffic_light"],
                "cycle_secs": junction["cycle_secs"],
                "signal_offset_secs": junction["signal_offset_secs"],
            }
        )

    parked = []
    for spawn in source.get("parked_vehicles", []):
        x, y, z = spawn["pos"]
        if not in_window(x, z):
            continue
        sx, sz = to_slice(x, z)
        parked.append(
            {
                **spawn,
                "pos": [round(sx, 2), round(calibrated_y(y), 2), round(sz, 2)],
            }
        )

    lanes_by_chunk: dict[tuple[int, int], int] = {}
    for lane in lanes:
        points = lane["control_points"]
        centre_x = sum(point[0] for point in points) / len(points)
        centre_z = sum(point[2] for point in points) / len(points)
        key = (int(centre_x // CHUNK_M), int(centre_z // CHUNK_M))
        lanes_by_chunk[key] = lanes_by_chunk.get(key, 0) + 1

    chunks = []
    for cz in range(CHUNKS_Z):
        for cx in range(CHUNKS_X):
            ground = dem.at(*to_geo((cx + 0.5) * CHUNK_M, (cz + 0.5) * CHUNK_M))
            chunks.append(
                {
                    "coord": {"cx": cx, "cz": cz},
                    "district": district_of((cx + 0.5) * CHUNK_M, (cz + 0.5) * CHUNK_M),
                    "lane_count": lanes_by_chunk.get((cx, cz), 0),
                    "building_lots": 0,
                    "ground_y_m": None if ground is None else round(calibrated_y(ground), 2),
                }
            )

    document = {
        "schema_version": 3,
        "generated_by": "tools/build_cq_slice.py (city profile: chongqing, slice: jiefangbei-hongyadong)",
        "city": "chongqing_cbd",
        "chunk_size_m": CHUNK_M,
        "city_bounds": {
            "min": [0.0, -8.0, 0.0],
            "max": [CHUNKS_X * CHUNK_M, 480.0, CHUNKS_Z * CHUNK_M],
            "chunk_size_m": CHUNK_M,
            "chunks_x": CHUNKS_X,
            "chunks_z": CHUNKS_Z,
        },
        "nodes": nodes,
        "lanes": lanes,
        "intersections": intersections,
        "parked_vehicles": parked,
        "chunks": chunks,
        "projection": {
            "crs": "EPSG:4326 -> slice-local metres, river = 0",
            "river_datum_m": RIVER_DATUM_M,
            "dem_bias_m": DSM_BIAS_M,
            "dem_bias_full_above_river_m": DSM_BIAS_FULL_ABOVE_RIVER_M,
            "x": "x_m = (lon - 106.575) * 96898.57 + 512",
            "z": "z_m = (29.571 - lat) * 110845.24 - 512",
            "y": "y_m = elevation_m - 168 - bias(elevation_m), bias 0 at the river to 16 m above 60 m",
        },
    }
    census = {
        "nodes": len(nodes),
        "lanes": len(lanes),
        "bridge_lanes": sum(1 for lane in lanes if lane["bridge"]),
        "tunnel_lanes": sum(1 for lane in lanes if lane["tunnel"]),
        "intersections": len(intersections),
        "parked_vehicles": len(parked),
        "lane_length_m": round(sum(_length(lane["control_points"]) for lane in lanes), 1),
    }
    return document, census


def _length(points: list[list[float]]) -> float:
    total = 0.0
    for a, b in zip(points, points[1:]):
        total += ((a[0] - b[0]) ** 2 + (a[1] - b[1]) ** 2 + (a[2] - b[2]) ** 2) ** 0.5
    return total


def slice_lots(source: dict, dem: Dem) -> tuple[dict, dict]:
    archetypes = set(city_pipeline.rust_archetype_ids(city_pipeline.ARCHETYPES_RS))
    buildable: dict[tuple[int, int], float] = {}
    for chunk in source["chunks"]:
        geo_x = chunk["cx"] * CHUNK_M + CHUNK_M * 0.5
        geo_z = chunk["cz"] * CHUNK_M + CHUNK_M * 0.5
        coord = slice_coord(geo_x, geo_z)
        if coord is not None:
            buildable[coord] = chunk.get("buildable_m2", 0.0)
    chunks: dict[tuple[int, int], dict] = {
        (cx, cz): {"buildable_m2": buildable.get((cx, cz), 0.0), "lots": []}
        for cz in range(CHUNKS_Z)
        for cx in range(CHUNKS_X)
    }

    unknown: set[str] = set()
    # The merged geo layer lists every footprint twice (one row per OSM ring),
    # which compiled into two coplanar shells per parcel: depth fighting and a
    # double-lit, pale block. Keep the first row per OSM feature; the same way
    # can reappear with a swapped size pair or 1 cm of centre rounding, so the
    # id alone is the only stable key.
    seen_footprints: set[tuple] = set()
    seen_osm: set[int] = set()
    for chunk in source["chunks"]:
        for lot in chunk["lots"]:
            x, z = lot["center"]
            coord = slice_coord(x, z)
            if coord is None or coord not in chunks:
                continue
            footprint = (
                round(x, 2),
                round(z, 2),
                round(lot["size"][0], 1),
                round(lot["size"][1], 1),
                round(lot["yaw_rad"], 4),
            )
            # A building way and its multipolygon relation share a centre but not
            # an id; the same id can also reappear with a swapped size pair or
            # 0.01 m of centre rounding noise.
            osm_id = lot.get("osm_id")
            if footprint in seen_footprints:
                continue
            if osm_id is not None:
                if osm_id in seen_osm:
                    continue
                seen_osm.add(osm_id)
            seen_footprints.add(footprint)
            # 解放碑 square: the verified 106 x 102 m deck stays clear. Landmarks
            # that physically frame the square are kept; all other footprints are
            # tested as rotated rectangles, not as oversized AABBs.
            sx, sz = x + SHIFT_X_M - 352.8, z + SHIFT_Z_M - 696.7
            if osm_id not in SKYLINE_OSM_IDS and obb_hits_plaza(
                sx, sz, lot["size"][0] * 0.5, lot["size"][1] * 0.5, lot["yaw_rad"]
            ):
                continue
            if lot["archetype"] not in archetypes:
                unknown.add(lot["archetype"])
                continue
            ground = dem.at(x, z)
            sx, sz = to_slice(x, z)
            chunks[coord]["lots"].append(
                {
                    "id": 0,
                    "archetype": lot["archetype"],
                    "center": [round(sx, 2), round(sz, 2)],
                    "size": [round(lot["size"][0], 1), round(lot["size"][1], 1)],
                    "yaw_rad": round(lot["yaw_rad"], 4),
                    "floors": int(lot["floors"]),
                    "height_m": round(lot["height_m"], 1),
                    # `osm_height` / `osm_levels` are measured; the district
                    # median estimate is the only one the slice is allowed to
                    # re-profile into a real skyline (see `CQ_SKYLINE`).
                    "height_source": lot.get("height_source", "unknown"),
                    "support_level_m": None if ground is None else round(calibrated_y(ground), 1),
                    "name": lot.get("name", ""),
                    "osm_id": osm_id,
                }
            )
    if unknown:
        raise SystemExit(f"geo lots name archetypes the Rust mesher does not know: {sorted(unknown)}")

    rows = []
    for cz in range(CHUNKS_Z):
        for cx in range(CHUNKS_X):
            row = chunks.get((cx, cz), {"buildable_m2": 0.0, "lots": []})
            row["lots"].sort(key=lambda lot: (lot["center"][0], lot["center"][1]))
            for index, lot in enumerate(row["lots"]):
                lot["id"] = index
            rows.append(
                {
                    "cx": cx,
                    "cz": cz,
                    "district": district_of((cx + 0.5) * CHUNK_M, (cz + 0.5) * CHUNK_M),
                    "authored": False,
                    "building_lots": len(row["lots"]),
                    "buildable_m2": round(row["buildable_m2"], 1),
                    "target_lots": 0,
                    "fill_from": 0,
                    "lots": row["lots"],
                    "facilities": [],
                }
            )

    used = sorted({lot["archetype"] for row in rows for lot in row["lots"]})
    document = {
        "schema_version": 2,
        "generated_by": "tools/build_cq_slice.py (city profile: chongqing, slice: jiefangbei-hongyadong)",
        "city": "chongqing_cbd",
        "source_metamap": "assets/maps/chongqing_cbd/metamap.json",
        "source_geography": "crates/GTCSA/src/city_chunks/geography_cq.rs",
        "chunk_size_m": CHUNK_M,
        "city_bounds": {"min": [0.0, -8.0, 0.0], "max": [CHUNKS_X * CHUNK_M, 480.0, CHUNKS_Z * CHUNK_M]},
        "hero_envelope": {"min": [0.0, 0.0, 0.0], "max": [0.0, 0.0, 0.0]},
        "hero_chunks": [],
        "archetypes": [{"id": archetype, "label": archetype} for archetype in used],
        "density_policy": "measured OSM footprints only; no synthetic fill",
        "chunks": rows,
    }
    support = [
        lot["support_level_m"]
        for row in rows
        for lot in row["lots"]
        if lot["support_level_m"] is not None
    ]
    census = {
        "lots": sum(row["building_lots"] for row in rows),
        "chunks_with_lots": sum(1 for row in rows if row["building_lots"]),
        "archetypes": used,
        "support_min_m": min(support) if support else None,
        "support_max_m": max(support) if support else None,
    }
    return document, census


def write_json(path: Path, document) -> None:
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(json.dumps(document, indent=1, ensure_ascii=False) + "\n", encoding="utf-8")


ATTRIBUTION = """# Chongqing CBD slice — attribution

`assets/maps/chongqing_cbd/` is generated by `tools/build_cq_slice.py` from the
`map_sources/chongqing/geo/` layer. **Do not edit these documents by hand**;
regenerate them instead.

## OpenStreetMap (road graph, footprints, heights, land use, water)

> © OpenStreetMap contributors — data available under the Open Database License
> (ODbL) 1.0. https://www.openstreetmap.org/copyright

* licence: ODbL 1.0 (share-alike on the database; produced works need attribution)
* source: municipality extract for Chongqing (重庆市), see
  `map_sources/chongqing/geo/raw/extract_manifest.json`
* derivatives here: `metamap.json` (road graph, junctions, chunks) and
  `building_lots.json` (footprints, heights, names) are Derivative Databases and
  stay ODbL. Mesh, minimap and signage baked from them are Produced Works under
  ODbL §4.3; the attribution above must ship with them.

## Copernicus DEM GLO-30 (elevation)

> Elevation: © DLR e.V. 2010-2014 and © Airbus Defence and Space GmbH 2014-2018,
> provided under COPERNICUS by the European Union and ESA; all rights reserved.

* product: Copernicus DEM GLO-30, tile `Copernicus_DSM_COG_10_N29_00_E106_00_DEM`
* it is a surface model (rooftops and canopy included); the slice uses it for
  ground slope and the `support_level_m` field, never as a walkable surface

## Datum

The slice publishes **river surface = 0 m**. Real elevations are shifted by
-168 m (`statistics.river_level_estimate_m` in
`map_sources/chongqing/geo/normalized/chongqing_elevation.json`), so the Jialing
at the slice's north edge sits at y = 0 and the Jiefangbei ridge at y ≈ 40-80.

## Not included

No Esri/Google/Baidu imagery, no Mapillary/KartaView photography, no reference
game assets. The visual reference package stays under
`map_sources/chongqing/reference/` and is not a runtime asset.
"""


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--check", action="store_true", help="verify the committed documents match a fresh build")
    parser.add_argument("--out", type=Path, default=None, help="write the documents into this directory")
    args = parser.parse_args(argv)
    out = args.out or OUT

    if not GEO.exists():
        raise SystemExit(f"missing geo layer {GEO}")
    metamap_source = load(GEO / "chongqing_metamap.json")
    lots_source = load(GEO / "chongqing_building_lots.json")
    dem = Dem(load(GEO / "chongqing_elevation.json"))

    metamap, metro = slice_metamap(metamap_source, dem)
    lots, lcensus = slice_lots(lots_source, dem)
    for chunk in metamap["chunks"]:
        row = lots["chunks"][chunk["coord"]["cz"] * CHUNKS_X + chunk["coord"]["cx"]]
        chunk["building_lots"] = row["building_lots"]

    landmarks = [
        {"id": "cq_jiefangbei", "name": "Jiefangbei monument", "x": 352.8, "z": 696.7, "layer": "L3"},
        {"id": "cq_hongyadong", "name": "Hongyadong cliff stack", "x": 520.3, "z": 159.1, "layer": "L1-L3"},
        {"id": "cq_qiansimen_deck", "name": "Qiansimen bridge deck", "x": 645.5, "z": 111.2, "layer": "L4"},
        {"id": "cq_jialing_riverside", "name": "Jialing riverside (Jiabin Rd)", "x": 120.0, "z": 60.0, "layer": "L1"},
    ]
    slice_meta = {
        "doc": "cq_slice",
        "schema_version": 1,
        "city": "chongqing_cbd",
        "focus": "Jiefangbei - Hongyadong",
        "window_geo_m": WINDOW,
        "shift_m": {"x": SHIFT_X_M, "z": SHIFT_Z_M},
        "area_km2": round((CHUNKS_X * CHUNK_M) * (CHUNKS_Z * CHUNK_M) / 1_000_000.0, 3),
        "chunk_size_m": CHUNK_M,
        "chunks_x": CHUNKS_X,
        "chunks_z": CHUNKS_Z,
        "river_datum_m": RIVER_DATUM_M,
        "dem_bias_m": DSM_BIAS_M,
        "plaza": {
            "width_m": PLAZA_HALF_X_M * 2.0,
            "depth_m": PLAZA_HALF_Z_M * 2.0,
            "deck_asl_m": 249.0,
            "center": [352.8, 696.7],
        },
        "districts": DISTRICTS,
        "landmarks": landmarks,
        "census": {**metro, **lcensus},
        "licences": {
            "osm": "ODbL-1.0, © OpenStreetMap contributors",
            "dem": "Copernicus DEM GLO-30, © DLR/Airbus under COPERNICUS",
        },
        "generated_by": "tools/build_cq_slice.py",
    }

    if args.check:
        for name, document in (
            ("metamap.json", metamap),
            ("building_lots.json", lots),
            ("slice.json", slice_meta),
        ):
            path = out / name
            if not path.exists():
                print(f"[slice] missing {path}", file=sys.stderr)
                return 1
            if json.dumps(load(path), indent=1, ensure_ascii=False) != json.dumps(document, indent=1, ensure_ascii=False):
                print(f"[slice] {path} drifted from a fresh build", file=sys.stderr)
                return 1
        print(f"chongqing_cbd slice: {slice_meta['census']['lanes']} lanes, {slice_meta['census']['lots']} lots, in sync")
        return 0

    write_json(out / "metamap.json", metamap)
    write_json(out / "building_lots.json", lots)
    write_json(out / "slice.json", slice_meta)
    (out / "ATTRIBUTION.md").write_text(ATTRIBUTION, encoding="utf-8")
    print(
        f"wrote {out.relative_to(ROOT)}: {slice_meta['census']['nodes']} nodes, "
        f"{slice_meta['census']['lanes']} lanes ({slice_meta['census']['bridge_lanes']} bridge, "
        f"{slice_meta['census']['tunnel_lanes']} tunnel), {slice_meta['census']['lots']} lots, "
        f"{slice_meta['area_km2']} km²"
    )
    return 0


if __name__ == "__main__":
    sys.exit(main())
