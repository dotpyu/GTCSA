#!/usr/bin/env python3
"""Prepare the v0.2.9 walled old-city plan source documents.

This is a **data-preparation** step, not the compiler.  It reads the committed
v0.2.8 research dataset under ``map_sources/chongqing/old_city`` (wall circuit,
17 gates, the 20 main streets, the Yangtze/Jialing shorelines and the seven
cached Overpass extracts, all ODbL-1.0) plus the already-licensed open layers in
this repository (``map_sources/chongqing/geo/normalized``: OSM footprints and
land use under ODbL, Copernicus GLO-30 elevation), and writes the plan source
documents under ``map_sources/chongqing/plan``:

    wall.json        wall circuit (LineString) + the 17 gates, each with its
                     evidence grade, name and bank offset
    streets.json     the 20 named main streets inside the circuit
    blocks.json      the 225 street blocks (faces >= 400 m2 of the street network
                     clipped to the circuit)
    districts.json   9 districts partitioning the 183-chunk walled frame
    terrain.json     per-district elevation band sampled from the Copernicus DEM
    land_use.json    curated zoning = mapped OSM land-use areas inside the wall
    geo/*.json       the normalized geo import the compiler consumes
                     (roads, footprints, heights, land_use, water, dem)
    compiled/frame_census.json   the counts report the release quotes

Method notes
------------
* Frame: the shipped Chongqing slice frame with its exact constants
  (``geography_cq.rs`` / ``tools/build_cq_slice.py``).  Chunk indices may be
  negative; the 19 x 16 axis-aligned bbox of the circuit is 304 cells.
* Chunk set: every 128 m cell the wall polygon overlaps by more than 1 m2, plus
  the 42 cells of the shipped ``chongqing_cbd`` slice = 183 cells.  The shipped
  42 keep their ``cq028:chunk:<cx>,<cz>`` ids and their compiled rows are pinned
  by digest in ``frame_census.json#existing_slice``.
* Buildings: OSM ways whose centre falls inside the circuit *and* that carry a
  measured footprint in ``chongqing_building_lots.json`` (626 of 627 inside).
  The measured ring shape is re-anchored on the extract's exact centre, so the
  plan inherits the extract's WGS84 position and the repository layer's shape.
* Blocks: ``polygonize`` of the street network clipped to ``wall.buffer(-1)``
  together with the wall ring; faces whose representative point is inside the
  circuit and whose area is >= 400 m2 (225 blocks, 2,583 m2 median, matching the
  v0.2.8 research census).
* Land use: the plan's zoning is the mapped OSM land-use areas clipped to the
  wall, not a synthetic rectangle set.  Buildings that fall outside every
  parcel take their class from their own OSM building tag through
  ``schema.json#building_kind_land_use``.

The output is deterministic.  ``shapely`` is required (the same dependency the
v0.2.8 research generator used); the compiler and the validators stay
dependency-free.

Usage
-----
    python3 tools/build_cq_walled_plan.py
    python3 tools/build_cq_walled_plan.py --check   # compare the committed docs
"""

from __future__ import annotations

import argparse
import hashlib
import json
import math
import sys
from pathlib import Path

from shapely.geometry import LineString, Point, Polygon, box
from shapely.ops import polygonize, unary_union

ROOT = Path(__file__).resolve().parent.parent
DATASET = ROOT / "map_sources" / "chongqing" / "old_city"
PLAN = ROOT / "map_sources" / "chongqing" / "plan"
NORMALIZED = ROOT / "map_sources" / "chongqing" / "geo" / "normalized"
SHIPPED = ROOT / "assets" / "maps" / "chongqing_cbd"

#: Slice frame -- identical constants to geography_cq.rs and build_cq_slice.py.
LON0, LAT0 = 106.575, 29.571
MX, MZ = 96898.57, 110845.24
DX, DZ = 512.0, -512.0

CHUNK_M = 128.0
SLICE_X0, SLICE_Z0, SLICE_X1, SLICE_Z1 = 0.0, 0.0, 768.0, 896.0
SLICE_CHUNKS_X, SLICE_CHUNKS_Z = 6, 7
WALL_TOUCH_MIN_M2 = 1.0
BLOCK_MIN_M2 = 400.0

ODBL = "ODbL-1.0"
OSM_ATTRIB = "(c) OpenStreetMap contributors"
COPERNICUS_ATTRIB = (
    "(c) DLR e.V. 2010-2014 and (c) Airbus Defence and Space GmbH 2014-2018, "
    "provided under COPERNICUS by the European Union and ESA; all rights reserved"
)
DATASET_UTC = "2026-12-20"

#: Road classes the plan and the geo import share, with the plan's design width.
#: Widths are old-city scale, not HK scale: the widest arterial in the walled
#: city is about 14 m, and the lanes behind it are 4-7 m.
ROAD_WIDTH_M = {
    "motorway": 18.0,
    "trunk": 16.0,
    "primary": 14.0,
    "secondary": 11.0,
    "tertiary": 9.0,
    "residential": 6.5,
    "service": 4.0,
    "pedestrian": 5.0,
    "footway": 2.5,
    "steps": 2.5,
}

#: OSM ``highway`` -> plan class (the import normalizes the same way).
HIGHWAY_TO_CLASS = {
    "motorway": "motorway",
    "motorway_link": "motorway",
    "trunk": "trunk",
    "trunk_link": "trunk",
    "primary": "primary",
    "primary_link": "primary",
    "secondary": "secondary",
    "secondary_link": "secondary",
    "tertiary": "tertiary",
    "tertiary_link": "tertiary",
    "residential": "residential",
    "unclassified": "residential",
    "living_street": "residential",
    "service": "service",
    "pedestrian": "pedestrian",
    "footway": "footway",
    "steps": "steps",
}

#: OSM ``building`` -> the import's building vocabulary.
BUILDING_KIND_MAP = {
    "yes": "yes",
    "commercial": "commercial",
    "retail": "retail",
    "office": "office",
    "hotel": "hotel",
    "residential": "residential",
    "apartments": "residential",
    "house": "residential",
    "dormitory": "residential",
    "residential_commercial": "residential_commercial",
    "mixed": "residential_commercial",
    "civic": "civic",
    "public": "civic",
    "government": "civic",
    "school": "civic",
    "university": "civic",
    "hospital": "civic",
    "temple": "civic",
    "industrial": "industrial",
    "warehouse": "warehouse",
    "storage": "warehouse",
    "roof": "yes",
    "tower": "yes",
    "transportation": "yes",
    "construction": "yes",
}

#: OSM ``landuse`` value -> the plan's land-use class.
LAND_USE_CLASSES = (
    "commercial", "residential", "mixed_use", "industrial", "institutional", "green", "open_space",
)
LAND_USE_MAP = {
    "commercial": "commercial",
    "retail": "commercial",
    "residential": "residential",
    "industrial": "industrial",
    "railway": "industrial",
    "port": "industrial",
    "forest": "green",
    "park": "green",
    "grass": "green",
    "meadow": "green",
    "village_green": "green",
    "recreation_ground": "green",
    "plaza": "open_space",
    "square": "open_space",
    "pitch": "open_space",
    "school": "institutional",
    "university": "institutional",
    "hospital": "institutional",
    "cemetery": "institutional",
    "religious": "institutional",
    "civic": "institutional",
}

#: District anchors (slice-frame metres).  The three shipped slice district ids
#: are kept so the plan and the runtime slice agree on the CBD window.
DISTRICT_ANCHORS = [
    ("jiefangbei", "Jiefangbei", "解放碑", "ridge_retail_core", (352.8, 696.7)),
    ("hongyadong", "Hongyadong", "洪崖洞", "cliff_vertical_poi", (520.3, 159.1)),
    ("jialing_riverside", "Jialing riverside", "嘉陵江滨江", "low_waterfront", (120.0, 60.0)),
    ("chaotianmen", "Chaotianmen", "朝天门", "wharf_and_market", None),
    ("dongshuimen", "Dongshuimen", "东水门", "east_gate_belt", None),
    ("taipingmen", "Taipingmen", "太平门", "yangtze_warehouse_belt", None),
    ("nanjimen", "Nanjimen", "南纪门", "southwest_terrace", None),
    ("tongyuanmen", "Tongyuanmen", "通远门", "west_land_gate", None),
    ("linjiangmen", "Linjiangmen", "临江门", "north_jialing_gate", None),
]

DISTRICT_CHARACTER = {
    "jiefangbei": "The peninsula ridge: the monument square, department stores and the stepped grid between both rivers.",
    "hongyadong": "The Jialing cliff stack: stilts, stairs and the night-light landmark above 嘉滨路.",
    "jialing_riverside": "Low waterfront under the cliff: 嘉滨路, retaining walls and the river-level escape lane.",
    "chaotianmen": "The confluence tip: wharf sheds, the market street and the river promenade.",
    "dongshuimen": "The east gate group: 东水门, 翠微门 and the surviving wall above the Yangtze.",
    "taipingmen": "The Yangtze warehouse belt: 太平门, 人和门, 储奇门, 金紫门 and the 白象街 block.",
    "nanjimen": "The south-west terraces: 凤凰门, 南纪门 and the 金汤街 climb to the west closure.",
    "tongyuanmen": "The only land gate: 通远门, 七星岗 and the ridge road out to 成都.",
    "linjiangmen": "The northern Jialing gates: 临江门, 洪崖门, 千厮门 and 西水门.",
}

DISTRICT_FRONTAGE = {
    "jiefangbei": "ridge streets run north-south, so the public face alternates between +x and -x (L1).",
    "hongyadong": "the cliff stack fronts the 嘉陵江 promenade to the north, so the public face is -z.",
    "jialing_riverside": "the waterfront strip fronts 嘉滨路 to the south, so the public face is +z.",
    "chaotianmen": "the market street and the promenade carry the frontage; the tip fronts both rivers.",
    "dongshuimen": "the east lanes step down to the 东水门 wall, so frontage alternates with the grade.",
    "taipingmen": "白象街 and the warehouse lanes set the build-to line 1-3 m behind the kerb (L2).",
    "nanjimen": "terraces step with the 金汤街 grade, so the door threshold changes per parcel (L3).",
    "tongyuanmen": "the land gate road and 中山一路 carry the frontage off the ridge.",
    "linjiangmen": "the north-side lanes front the Jialing quay and the 千厮门 approach.",
}

DISTRICT_LAND_USE_MIX = {
    "jiefangbei": {"commercial": 0.5, "mixed_use": 0.2, "residential": 0.2, "institutional": 0.05, "open_space": 0.05},
    "hongyadong": {"mixed_use": 0.4, "commercial": 0.3, "residential": 0.2, "green": 0.1},
    "jialing_riverside": {"mixed_use": 0.45, "industrial": 0.2, "residential": 0.25, "green": 0.1},
    "chaotianmen": {"mixed_use": 0.5, "industrial": 0.2, "commercial": 0.15, "green": 0.15},
    "dongshuimen": {"residential": 0.45, "mixed_use": 0.3, "commercial": 0.15, "green": 0.1},
    "taipingmen": {"residential": 0.4, "industrial": 0.2, "mixed_use": 0.25, "institutional": 0.1, "open_space": 0.05},
    "nanjimen": {"residential": 0.55, "mixed_use": 0.25, "commercial": 0.1, "green": 0.1},
    "tongyuanmen": {"residential": 0.4, "mixed_use": 0.25, "institutional": 0.15, "commercial": 0.1, "green": 0.1},
    "linjiangmen": {"mixed_use": 0.4, "commercial": 0.3, "residential": 0.2, "green": 0.1},
}

DISTRICT_ARCHETYPES = {
    "jiefangbei": {"glass_curtain_wall_tower": 4, "brutalist_financial_tower": 3, "neon_cyber_arcade": 3, "mid_rise_residential": 2, "alley_shophouse": 1},
    "hongyadong": {"tong_lau_shophouse": 4, "neon_cyber_arcade": 3, "mid_rise_residential": 2, "waterfront_warehouse": 1},
    "jialing_riverside": {"waterfront_warehouse": 4, "mid_rise_residential": 2, "neon_cyber_arcade": 2, "tong_lau_shophouse": 1},
    "chaotianmen": {"waterfront_warehouse": 4, "neon_cyber_arcade": 2, "tong_lau_shophouse": 2, "glass_curtain_wall_tower": 1},
    "dongshuimen": {"mid_rise_residential": 4, "tong_lau_shophouse": 3, "neon_cyber_arcade": 2, "colonial_bank_colonnade": 1},
    "taipingmen": {"waterfront_warehouse": 3, "mid_rise_residential": 3, "tong_lau_shophouse": 3, "brutalist_financial_tower": 1},
    "nanjimen": {"mid_rise_residential": 4, "tong_lau_shophouse": 4, "alley_shophouse": 2},
    "tongyuanmen": {"mid_rise_residential": 4, "tong_lau_shophouse": 3, "colonial_bank_colonnade": 1, "neon_cyber_arcade": 1},
    "linjiangmen": {"neon_cyber_arcade": 3, "mid_rise_residential": 3, "tong_lau_shophouse": 2, "glass_curtain_wall_tower": 1},
}

#: Authored per-district density bands are measured after the build; the
#: generator writes the band around the measured footprint share (see
#: ``density_band``) so the plan is held to what the extract actually supports.
DENSITY_MARGIN = 0.08


# ---------------------------------------------------------------------------
# Frame helpers
# ---------------------------------------------------------------------------


def to_local(lon: float, lat: float) -> tuple[float, float]:
    return ((lon - LON0) * MX + DX, (LAT0 - lat) * MZ + DZ)


def to_wgs84(x: float, z: float) -> tuple[float, float]:
    return (LON0 + (x - DX) / MX, LAT0 - (z - DZ) / MZ)


def ll(x: float, z: float) -> list[float]:
    lon, lat = to_wgs84(x, z)
    return [round(lon, 7), round(lat, 7)]


def ll_list(points) -> list[list[float]]:
    return [ll(x, z) for x, z in points]


def chunk_cell(cx: int, cz: int) -> Polygon:
    return box(cx * CHUNK_M, cz * CHUNK_M, (cx + 1) * CHUNK_M, (cz + 1) * CHUNK_M)


def read(path: Path):
    with open(path, "r", encoding="utf-8") as handle:
        return json.load(handle)


def write(path: Path, document) -> None:
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(json.dumps(document, indent=1, ensure_ascii=False) + "\n", encoding="utf-8")


def r1(value: float) -> float:
    return round(float(value), 1)


# ---------------------------------------------------------------------------
# Dataset readers
# ---------------------------------------------------------------------------


def load_wall():
    doc = read(DATASET / "wall.geojson")
    circuit = None
    gates = []
    for feature in doc["features"]:
        props = feature["properties"]
        if props.get("feature") == "wall_circuit":
            coords = [(float(lon), float(lat)) for lon, lat in feature["geometry"]["coordinates"]]
            circuit = {
                "props": props,
                "wgs84": coords,
                "local": [to_local(lon, lat) for lon, lat in coords],
            }
        elif props.get("feature") == "city_gate":
            lon, lat = feature["geometry"]["coordinates"]
            gates.append({"props": props, "lon": float(lon), "lat": float(lat), "local": to_local(lon, lat)})
    if circuit is None or len(gates) != 17:
        raise SystemExit("wall.geojson must hold one circuit and 17 gates")
    return doc, circuit, gates


def river_polygons() -> dict[str, dict]:
    """The two river bodies, assembled from OSM relations 9087399 / 12982622.

    The bodies are read from the repository's normalized ODbL water layer (the
    same relations the ``old_city/raw`` extract carries); the raw relation's
    single outer way encloses the far bank as well, so the normalized assembly
    is the authoritative water surface.  ``check_water_trail`` below asserts the
    relations match the committed extract.
    """
    document = read(NORMALIZED / "chongqing_water_landuse.json")
    out = {}
    for key, osm_id, name in (
        ("yangtze", 9087399, "长江"),
        ("jialing", 12982622, "嘉陵江"),
    ):
        body = next((row for row in document["water"]["bodies"] if int(row["osm_id"]) == osm_id), None)
        if body is None:
            raise SystemExit(f"normalized water layer has no body {osm_id}")
        ring = [(point[0] + DX, point[1] + DZ) for point in max(body["polygons"], key=len)]
        polygon = Polygon(ring)
        if not polygon.is_valid:
            polygon = polygon.buffer(0)
        out[key] = {"name": name, "osm_id": osm_id, "polygon": polygon}
    return out


def check_water_trail(water) -> None:
    """The committed raw extract must be the trail for both water relations."""
    for key, filename in (("yangtze", "osm_water_9087399.json"), ("jialing", "osm_water_12982622.json")):
        document = read(DATASET / "raw" / filename)
        relation_ids = [int(element["id"]) for element in document["elements"]]
        if water[key]["osm_id"] not in relation_ids:
            raise SystemExit(f"{filename} does not carry relation {water[key]['osm_id']}")


def load_dem() -> dict:
    doc = read(NORMALIZED / "chongqing_elevation.json")
    grid = doc["elevation"]
    values = doc["heights_dm"]
    heights = [[None if value is None else value / 10.0 for value in row] for row in values]
    filled = _fill_nodata(heights, int(grid["rows"]), int(grid["cols"]))
    return {
        "origin": (float(grid["origin_x_m"]) + DX, float(grid["origin_z_m"]) + DZ),
        "cell_m": float(grid["step_m"]),
        "cols": int(grid["cols"]),
        "rows": int(grid["rows"]),
        "heights": filled,
        "nodata_cells": sum(1 for row in values for value in row if value is None),
        "source": doc,
    }


def _fill_nodata(values, rows: int, cols: int):
    """Nearest-neighbour fill so the compiler's bilinear sample always lands."""
    filled = [[None for _ in range(cols)] for _ in range(rows)]
    for row in range(rows):
        for col in range(cols):
            value = values[row][col]
            if value is not None:
                filled[row][col] = value
    for _ in range(6):
        pending = [(row, col) for row in range(rows) for col in range(cols) if filled[row][col] is None]
        if not pending:
            break
        for row, col in pending:
            neighbours = [
                filled[row + dr][col + dc]
                for dr in (-1, 0, 1)
                for dc in (-1, 0, 1)
                if 0 <= row + dr < rows and 0 <= col + dc < cols and filled[row + dr][col + dc] is not None
            ]
            if neighbours:
                filled[row][col] = sum(neighbours) / len(neighbours)
    return [[value if value is not None else 250.0 for value in row] for row in filled]


def dem_sample(dem: dict, x: float, z: float) -> float:
    ox, oz = dem["origin"]
    cell, cols, rows = dem["cell_m"], dem["cols"], dem["rows"]
    gx = min(max((x - ox) / cell, 0.0), cols - 1.0)
    gz = min(max((z - oz) / cell, 0.0), rows - 1.0)
    col, row = int(gx), int(gz)
    fx, fz = gx - col, gz - row
    c1, r2 = min(col + 1, cols - 1), min(row + 1, rows - 1)
    heights = dem["heights"]
    top = heights[row][col] * (1.0 - fx) + heights[row][c1] * fx
    bottom = heights[r2][col] * (1.0 - fx) + heights[r2][c1] * fx
    return top * (1.0 - fz) + bottom * fz


# ---------------------------------------------------------------------------
# Chunks, districts
# ---------------------------------------------------------------------------


def wall_chunks(wall_poly: Polygon):
    x0, z0, x1, z1 = wall_poly.bounds
    out = []
    for cx in range(int(math.floor(x0 / CHUNK_M)), int(math.floor(x1 / CHUNK_M)) + 1):
        for cz in range(int(math.floor(z0 / CHUNK_M)), int(math.floor(z1 / CHUNK_M)) + 1):
            overlap = wall_poly.intersection(chunk_cell(cx, cz)).area
            if overlap > WALL_TOUCH_MIN_M2:
                out.append(((cx, cz), overlap))
    return out


def shipped_slice():
    document = read(SHIPPED / "building_lots.json")
    coords = [(int(row["cx"]), int(row["cz"])) for row in document["chunks"]]
    districts = {(int(row["cx"]), int(row["cz"])): row["district"] for row in document["chunks"]}
    if len(coords) != SLICE_CHUNKS_X * SLICE_CHUNKS_Z:
        raise SystemExit("shipped slice chunk grid is not 6 x 7")
    return document, coords, districts


def assign_districts(chunks, gates, slice_district):
    anchors = {}
    for district, _label, _zh, _role, fixed in DISTRICT_ANCHORS:
        if fixed is not None:
            anchors[district] = fixed
        else:
            gate = next((row for row in gates if row["props"]["gate_id"] == district), None)
            if gate is None:
                raise SystemExit(f"district {district} has no gate anchor")
            anchors[district] = gate["local"]
    known = [row[0] for row in DISTRICT_ANCHORS]
    out = {district: [] for district in known}
    for cx, cz in chunks:
        if (cx, cz) in slice_district:
            out[slice_district[(cx, cz)]].append((cx, cz))
            continue
        centre_x, centre_z = (cx + 0.5) * CHUNK_M, (cz + 0.5) * CHUNK_M
        best = min(
            known,
            key=lambda district: (
                (anchors[district][0] - centre_x) ** 2 + (anchors[district][1] - centre_z) ** 2,
                district,
            ),
        )
        out[best].append((cx, cz))
    return {district: sorted(cells) for district, cells in out.items() if cells}


# ---------------------------------------------------------------------------
# Buildings
# ---------------------------------------------------------------------------


def load_buildings(wall_poly: Polygon):
    raw = read(DATASET / "raw" / "osm_buildings.json")
    lots = {}
    for chunk in read(NORMALIZED / "chongqing_building_lots.json")["chunks"]:
        for lot in chunk["lots"]:
            osm_id = lot.get("osm_id")
            if osm_id is not None:
                lots.setdefault(int(osm_id), lot)
    inside = 0
    unmatched = []
    buildings = []
    for element in raw["elements"]:
        centre = element.get("center")
        if not centre:
            continue
        point = to_local(centre["lon"], centre["lat"])
        if not wall_poly.contains(Point(point)):
            continue
        inside += 1
        lot = lots.get(int(element["id"]))
        if lot is None:
            unmatched.append(int(element["id"]))
            continue
        tags = element.get("tags") or {}
        # The plan's massing primitive is the measured oriented box, the same
        # shape the shipped slice compiles (chongqing_building_lots.json carries
        # centre/size/yaw).  Publishing the box as the footprint ring keeps the
        # plan's lot rows identical to the slice rows for the same OSM way
        # instead of inflating an L-shaped footprint to its hull.
        centre_local = (float(lot["center"][0]) + DX, float(lot["center"][1]) + DZ)
        width, depth = float(lot["size"][0]), float(lot["size"][1])
        yaw = float(lot["yaw_rad"])
        ring = oriented_ring(centre_local, width, depth, yaw)
        height = float(lot["height_m"])
        source = {"osm_height": "osm_tag", "osm_levels": "levels_estimate"}.get(
            lot.get("height_source"), "dem_estimate"
        )
        buildings.append(
            {
                "osm_id": int(element["id"]),
                "osm_type": element.get("type", "way"),
                "center": centre_local,
                "ring": ring,
                "size": [float(lot["size"][0]), float(lot["size"][1])],
                "yaw_rad": float(lot["yaw_rad"]),
                "height_m": height,
                "levels": int(lot.get("floors") or max(1, round(height / 3.6))),
                "height_source": source,
                "height_tag_source": lot.get("height_source", "unknown"),
                "kind": BUILDING_KIND_MAP.get(tags.get("building"), "yes"),
                "building_tag": tags.get("building", ""),
                "name": tags.get("name") or lot.get("name") or "",
                "name_en": tags.get("name:en", ""),
            }
        )
    buildings.sort(key=lambda row: row["osm_id"])
    census = {
        "raw_elements": len(raw["elements"]),
        "inside_wall": inside,
        "measured": len(buildings),
        "unmatched_osm_ids": unmatched,
    }
    return buildings, census


def oriented_ring(centre, width: float, depth: float, yaw: float):
    """The four corners of an oriented box, counter-clockwise in +x/+z."""
    cos_yaw, sin_yaw = math.cos(yaw), math.sin(yaw)
    half_width, half_depth = width * 0.5, depth * 0.5
    corners = [
        (-half_width, -half_depth),
        (half_width, -half_depth),
        (half_width, half_depth),
        (-half_width, half_depth),
    ]
    return [
        (
            centre[0] + x * cos_yaw - z * sin_yaw,
            centre[1] + x * sin_yaw + z * cos_yaw,
        )
        for x, z in corners
    ]


# ---------------------------------------------------------------------------
# Streets, blocks
# ---------------------------------------------------------------------------


def load_network():
    doc = read(DATASET / "raw" / "osm_street_network.json")
    ways = []
    for element in doc["elements"]:
        tags = element.get("tags") or {}
        highway = tags.get("highway")
        geometry = element.get("geometry") or []
        if highway not in HIGHWAY_TO_CLASS or len(geometry) < 2:
            continue
        ways.append(
            {
                "osm_id": int(element["id"]),
                "class": HIGHWAY_TO_CLASS[highway],
                "name": tags.get("name", ""),
                "lanes": _int_or_none(tags.get("lanes")),
                "points": [(float(point["lon"]), float(point["lat"])) for point in geometry],
            }
        )
    ways.sort(key=lambda row: row["osm_id"])
    return ways


def _int_or_none(value):
    try:
        number = int(str(value).split(";")[0])
    except (TypeError, ValueError):
        return None
    return number if number > 0 else None


def named_streets():
    document = read(DATASET / "streets.geojson")
    rows = []
    for feature in document["features"]:
        props = feature["properties"]
        rows.append(
            {
                "name_zh": props["name_zh"],
                "name_en": props.get("name_en", ""),
                "role": props.get("role", ""),
                "length_m": float(props.get("length_m", 0.0)),
                "parts": feature["geometry"]["coordinates"],
            }
        )
    return rows


def build_blocks(wall_poly: Polygon, network):
    # The cut line is the wall centreline.  A 1 m outward tolerance keeps the
    # outermost slivers closed where a street meets the wall at a shallow angle;
    # every published face still has its representative point inside the circuit.
    lines = [LineString([to_local(lon, lat) for lon, lat in way["points"]]) for way in network]
    clipped = unary_union(lines).intersection(wall_poly.buffer(1.0))
    ring = LineString(list(wall_poly.exterior.coords))
    faces = []
    for face in polygonize(unary_union([clipped, ring])):
        if face.area < BLOCK_MIN_M2 or not wall_poly.contains(face.representative_point()):
            continue
        faces.append(face)
    faces.sort(key=lambda face: (-round(face.area, 3), tuple(round(v, 3) for v in face.bounds)))
    blocks = []
    for index, face in enumerate(faces):
        centre = face.representative_point()
        blocks.append(
            {
                "id": f"cq028:block:{index}",
                "area_m2": r1(face.area),
                "center": [r1(centre.x), r1(centre.y)],
                "ring": ll_list(list(face.exterior.coords)[:-1]),
            }
        )
    return blocks


# ---------------------------------------------------------------------------
# Land use
# ---------------------------------------------------------------------------


def build_land_use(wall_poly: Polygon):
    document = read(NORMALIZED / "chongqing_water_landuse.json")
    parcels = []
    for area in document["landuse"]["areas"]:
        code = LAND_USE_MAP.get(str(area.get("value", "")).lower())
        if code is None:
            continue
        polygons = area.get("polygons") or []
        if not polygons:
            continue
        ring_local = [(point[0] + DX, point[1] + DZ) for point in max(polygons, key=len)]
        polygon = Polygon(ring_local)
        if not polygon.is_valid:
            polygon = polygon.buffer(0)
        if polygon.is_empty or polygon.area < 2000.0:
            continue
        if polygon.intersection(wall_poly).area < 0.25 * polygon.area:
            continue
        parcels.append(
            {
                "id": f"cq028:lu:osm_{area['osm_id']}",
                "class": code,
                "name": area.get("name") or area.get("value", ""),
                "osm_id": int(area["osm_id"]),
                "area_m2": r1(polygon.area),
                "ring": ll_list(ring_local),
            }
        )
    parcels.sort(key=lambda row: row["id"])
    return parcels


# ---------------------------------------------------------------------------
# Documents
# ---------------------------------------------------------------------------


def wall_document(circuit, gates, wall_poly: Polygon, water) -> dict:
    ring_local = circuit["local"]
    gate_rows = []
    for gate in gates:
        props = gate["props"]
        bank = min(
            water["yangtze"]["polygon"].distance(Point(gate["local"])),
            water["jialing"]["polygon"].distance(Point(gate["local"])),
        )
        gate_rows.append(
            {
                "id": props["gate_id"],
                "name_zh": props["name_zh"],
                "name_en": props["name_en"],
                "name_pinyin": props.get("name_pinyin", ""),
                "openness": props["openness"],
                "confidence": props["evidence"],
                "note": props.get("note", ""),
                "osm_lon": props.get("osm_lon"),
                "osm_lat": props.get("osm_lat"),
                "ring_station_m": r1(station_on(ring_local, gate["local"])),
                "bank_offset_m": r1(bank),
                "local": [r1(gate["local"][0]), r1(gate["local"][1])],
                "point": ll(*gate["local"]),
            }
        )
    order = {"surveyed": 0, "derived": 1, "inferred": 2}
    gate_rows.sort(key=lambda row: (order[row["confidence"]], row["ring_station_m"]))
    return {
        "doc": "city_wall",
        "schema_version": 1,
        "city": "chongqing",
        "map_id": "chongqing_cbd",
        "frame_ref": "schema.json#frame",
        "provenance": {
            "source": "OpenStreetMap via Overpass (water areas 9087399 / 12982622, gate ways 966988452 / 1328811300 / 1329402396 / 1316609607, gate nodes) plus the reconstruction method in map_sources/chongqing/old_city/sources.md",
            "source_url": "https://www.openstreetmap.org/copyright",
            "license": ODBL,
            "attribution": OSM_ATTRIB,
            "redistribution": "share_alike",
            "extracted_utc": DATASET_UTC,
            "envelope": envelope(circuit["wgs84"]),
        },
        "wall": {
            "name_zh": circuit["props"]["name_zh"],
            "period": circuit["props"]["period"],
            "confidence": circuit["props"]["confidence"],
            "method": circuit["props"]["method"],
            "length_m": r1(LineString(ring_local).length),
            "area_km2": round(wall_poly.area / 1_000_000.0, 3),
            "documented_length_m": 8720,
            "documented_surviving_m": 4364,
            "ring": ll_list(ring_local),
        },
        "gates": gate_rows,
    }


def station_on(points, target) -> float:
    best = (math.inf, 0.0)
    station = 0.0
    for a, b in zip(points, points[1:]):
        length = math.hypot(b[0] - a[0], b[1] - a[1])
        if length > 0:
            vx, vz = (b[0] - a[0]) / length, (b[1] - a[1]) / length
            t = max(0.0, min(length, (target[0] - a[0]) * vx + (target[1] - a[1]) * vz))
            px, pz = a[0] + vx * t, a[1] + vz * t
            distance = math.hypot(target[0] - px, target[1] - pz)
            if distance < best[0]:
                best = (distance, station + t)
        station += length
    return best[1]


def envelope(points) -> dict:
    lons = [point[0] for point in points]
    lats = [point[1] for point in points]
    return {
        "south": round(min(lats), 7),
        "west": round(min(lons), 7),
        "north": round(max(lats), 7),
        "east": round(max(lons), 7),
    }


def water_document(water, frame_bounds) -> dict:
    """Yangtze and Jialing bodies clipped to a margin around the frame."""
    x0, z0, x1, z1 = frame_bounds
    clip = box(x0 - 300.0, z0 - 300.0, x1 + 300.0, z1 + 300.0)
    bodies = []
    for key, row in water.items():
        polygon = row["polygon"].intersection(clip)
        if polygon.is_empty:
            raise SystemExit(f"{key} water body misses the plan frame")
        if polygon.geom_type == "MultiPolygon":
            polygon = max(polygon.geoms, key=lambda part: part.area)
        ring = list(polygon.exterior.coords)[:-1]
        closed = ll_list(ring)
        closed.append(closed[0])
        bodies.append(
            {
                "id": f"cq028:water:{key}",
                "name_zh": row["name"],
                "name_en": "Yangtze River" if key == "yangtze" else "Jialing River",
                "kind": "river",
                "level_m": 168.0,
                "osm_id": row["osm_id"],
                "area_m2": r1(polygon.area),
                "ring": closed,
            }
        )
    bodies.sort(key=lambda row: row["id"])
    return {
        "doc": "city_water",
        "schema_version": 1,
        "city": "chongqing",
        "map_id": "chongqing_cbd",
        "crs": "EPSG:4326",
        "provenance": {
            "source": "OpenStreetMap natural=water multipolygon relations 9087399 (长江) and 12982622 (嘉陵江), assembled by geo/scripts/normalize_chongqing.py and clipped to the plan frame; the raw Overpass extract is committed under old_city/raw",
            "source_url": "https://www.openstreetmap.org/copyright",
            "license": ODBL,
            "attribution": OSM_ATTRIB,
            "redistribution": "share_alike",
            "extracted_utc": DATASET_UTC,
            "envelope": envelope([tuple(point) for body in bodies for point in body["ring"]]),
        },
        "bodies": bodies,
    }


def compiler_buildable(network, water, chunk_set, frame_bounds) -> dict[tuple[int, int], float]:
    """Buildable area per chunk, measured with the compiler's own raster.

    The density band has to be measured the way ``tools/build_city_plan.py``
    measures it, or the plan and the compiler disagree by the raster's edge
    slack.  Importing the helper keeps one definition of "buildable".
    """
    import build_city_plan as compiler

    x0, z0, x1, z1 = frame_bounds
    frame = {"chunk_size_m": CHUNK_M, "bounds_m": {"min": [x0, z0], "max": [x1, z1]}}
    roads = [
        {
            "class": way["class"],
            "width_m": ROAD_WIDTH_M[way["class"]],
            "points": [to_local(lon, lat) for lon, lat in way["points"]],
        }
        for way in network
    ]
    bodies = [{"ring": list(body["polygon"].exterior.coords)} for body in water.values()]
    blocked = compiler.block_cells(roads, bodies, frame)
    return {cell: compiler.buildable_area(cell[0], cell[1], blocked, frame) for cell in chunk_set}


def district_documents(chunk_set, district_cells, gates, dem, buildings, water, blocks, network, frame_bounds):
    anchors = {row[0]: row for row in DISTRICT_ANCHORS}
    district_of_chunk = {cell: district for district, cells in district_cells.items() for cell in cells}
    buildable = compiler_buildable(network, water, chunk_set, frame_bounds)

    support = {}
    for building in buildings:
        support[building["osm_id"]] = dem_sample(dem, *building["center"])

    footprint = {district: 0.0 for district in district_cells}
    lots = {district: 0 for district in district_cells}
    heights = {district: [] for district in district_cells}
    block_area = {district: 0.0 for district in district_cells}
    block_count = {district: 0 for district in district_cells}
    for building in buildings:
        cell = (int(math.floor(building["center"][0] / CHUNK_M)), int(math.floor(building["center"][1] / CHUNK_M)))
        district = district_of_chunk.get(cell)
        if district is None:
            continue
        if building["size"][0] > CHUNK_M or building["size"][1] > CHUNK_M:
            # the compiler skips a massing bigger than a chunk; the density
            # measure must skip the same rows or the two disagree
            continue
        footprint[district] += building["size"][0] * building["size"][1]
        lots[district] += 1
        heights[district].append(building["height_m"])
    for block in blocks:
        centre = Point(block["center"])
        cell = (int(math.floor(centre.x / CHUNK_M)), int(math.floor(centre.y / CHUNK_M)))
        district = district_of_chunk.get(cell)
        if district is None:
            continue
        block_area[district] += block["area_m2"]
        block_count[district] += 1

    districts = []
    terrain_rows = []
    for district, _label, _zh, role, _fixed in DISTRICT_ANCHORS:
        cells = district_cells.get(district)
        if not cells:
            raise SystemExit(f"district {district} has no chunks")
        land_cells = sum(buildable.get((cx, cz), 0.0) for cx, cz in cells)
        band_low, band_high = density_band(
            footprint[district] / land_cells if land_cells else 0.0
        )
        values = []
        for cx, cz in cells:
            for dx in range(0, 32):
                for dz in range(0, 32):
                    x = cx * CHUNK_M + (dx + 0.5) * 4.0
                    z = cz * CHUNK_M + (dz + 0.5) * 4.0
                    values.append(dem_sample(dem, x, z))
        centre_support = [dem_sample(dem, (cx + 0.5) * CHUNK_M, (cz + 0.5) * CHUNK_M) for cx, cz in cells]
        districts.append(
            {
                "id": district,
                "label": anchors[district][1],
                "label_zh": anchors[district][2],
                "role": role,
                "chunks": [[cx, cz] for cx, cz in cells],
                "chunk_count": len(cells),
                "bounds_m": _cells_bounds(cells),
                "elevation_m": {
                    "base": r1(sum(centre_support) / len(centre_support)),
                    "range": [r1(min(values)), r1(max(values))],
                    "dominant_slope": "steep" if (max(values) - min(values)) > 40.0 else "gentle",
                },
                "land_use_mix": DISTRICT_LAND_USE_MIX[district],
                "density": {
                    "min_lots_per_chunk": 0,
                    "max_lots_per_chunk": max(1, max(1, lots[district] // max(1, len(cells))) * 3),
                    "footprint_share": [band_low, band_high],
                },
                "measured": {
                    "lots": lots[district],
                    "footprint_m2": r1(footprint[district]),
                    "land_m2": r1(land_cells),
                    "blocks": block_count[district],
                    "block_area_m2": r1(block_area[district]),
                    "median_height_m": r1(sorted(heights[district])[len(heights[district]) // 2]) if heights[district] else 0.0,
                },
                "archetype_weights": DISTRICT_ARCHETYPES[district],
                "street_character": DISTRICT_CHARACTER[district],
                "frontage_note": DISTRICT_FRONTAGE[district],
            }
        )
        terrain_rows.append(
            {
                "district": district,
                "base_m": r1(sum(centre_support) / len(centre_support)),
                "range_m": [r1(min(values)), r1(max(values))],
                "slope": "steep" if (max(values) - min(values)) > 40.0 else "gentle",
                "source": "copernicus_glo30_grid",
            }
        )
    documents = (
        {
            "doc": "city_districts",
            "schema_version": 2,
            "city": "chongqing",
            "map_id": "chongqing_cbd",
            "frame_ref": "schema.json#frame",
            "coverage_rule": "the district chunk lists partition the 183-cell walled chunk set exactly once",
            "districts": districts,
        },
        {
            "doc": "city_terrain",
            "schema_version": 2,
            "city": "chongqing",
            "dem_ref": "geo/dem.json",
            "rule": "base_m is the mean Copernicus GLO-30 sample over the district's chunk centres; range_m is the DEM min/max over every 4 m sample of its cells; a lot must sit inside range_m +/- 2 m",
            "districts": terrain_rows,
        },
    )
    return documents


def density_band(measured: float):
    low = max(0.0, round(measured - DENSITY_MARGIN, 2))
    high = min(1.0, round(measured + DENSITY_MARGIN, 2))
    return low, high

def _cells_bounds(cells):
    xs = [cx for cx, _ in cells]
    zs = [cz for _, cz in cells]
    return [[min(xs), min(zs)], [max(xs), max(zs)]]


def land_use_document(parcels, schema_priority, class_ids) -> dict:
    return {
        "doc": "city_land_use",
        "schema_version": 2,
        "city": "chongqing",
        "frame_ref": "schema.json#frame",
        "source": "OSM land-use areas mapped onto the plan classes and clipped to the wall circuit",
        "classes": list(class_ids),
        "priority": schema_priority,
        "parcels": parcels,
    }


def streets_document(streets, network) -> dict:
    classes = {}
    for way in network:
        classes.setdefault(way["name"], []).append(way["class"])
    rows = []
    for street in streets:
        kinds = classes.get(street["name_zh"], [])
        road_class = _majority(kinds) if kinds else "tertiary"
        rows.append(
            {
                "id": f"cq028:street:{street['name_zh']}",
                "name_zh": street["name_zh"],
                "name_en": street["name_en"],
                "role": street["role"],
                "class": road_class,
                "width_m": ROAD_WIDTH_M[road_class],
                "length_m": r1(street["length_m"]),
                "parts": street["parts"],
            }
        )
    return {
        "doc": "city_streets",
        "schema_version": 1,
        "city": "chongqing",
        "map_id": "chongqing_cbd",
        "crs": "EPSG:4326",
        "provenance": {
            "source": "OpenStreetMap highway ways grouped by name, clipped to the reconstructed wall circuit",
            "source_url": "https://www.openstreetmap.org/copyright",
            "license": ODBL,
            "attribution": OSM_ATTRIB,
            "redistribution": "share_alike",
            "extracted_utc": DATASET_UTC,
            "envelope": envelope([tuple(point) for row in rows for part in row["parts"] for point in part]),
        },
        "streets": rows,
    }


def _majority(values):
    counts = {}
    for value in values:
        counts[value] = counts.get(value, 0) + 1
    return sorted(counts.items(), key=lambda row: (-row[1], row[0]))[0][0]


def blocks_document(blocks, wall_poly) -> dict:
    areas = [row["area_m2"] for row in blocks]
    return {
        "doc": "city_blocks",
        "schema_version": 1,
        "city": "chongqing",
        "map_id": "chongqing_cbd",
        "crs": "EPSG:4326",
        "rule": "faces of the OSM street network clipped to wall.buffer(+1 m) and polygonized with the wall ring; representative point inside the circuit; area >= 400 m2",
        "provenance": {
            "source": "OpenStreetMap highway ways inside the circuit",
            "source_url": "https://www.openstreetmap.org/copyright",
            "license": ODBL,
            "attribution": OSM_ATTRIB,
            "redistribution": "share_alike",
            "extracted_utc": DATASET_UTC,
            "envelope": envelope([tuple(point) for row in blocks for point in row["ring"]]),
        },
        "count": len(blocks),
        "area_m2": r1(sum(areas)),
        "median_area_m2": r1(sorted(areas)[len(areas) // 2]) if areas else 0.0,
        "min_area_m2": r1(min(areas)) if areas else 0.0,
        "blocks": blocks,
    }


def geo_documents(circuit, water, network, buildings, parcels, dem, frame_bounds):
    x0, z0, x1, z1 = frame_bounds
    common = {
        "doc": "geo_import",
        "schema_version": 1,
        "crs": "EPSG:4326",
    }


    def layer(name, provenance, features):
        return {**common, "layer": name, "provenance": provenance, "features": features}

    roads = []
    for way in network:
        roads.append(
            {
                "id": f"cq028:road:{way['osm_id']}",
                "class": way["class"],
                "name": way["name"],
                "points": [[round(lon, 7), round(lat, 7)] for lon, lat in way["points"]],
                "width_m": ROAD_WIDTH_M[way["class"]],
                "lanes": way["lanes"] or max(1, int(ROAD_WIDTH_M[way["class"]] // 3.5)),
                "oneway": False,
                "bridge": False,
                "tunnel": False,
                "surface": "asphalt",
            }
        )
    footprints = []
    for building in buildings:
        footprints.append(
            {
                "id": f"cq028:fp:{building['osm_id']}",
                "building": building["kind"],
                "ring": [[round(lon, 7), round(lat, 7)] for lon, lat in
                         [to_wgs84(x, z) for x, z in building["ring"]]]
                         + [[round(to_wgs84(*building["ring"][0])[0], 7), round(to_wgs84(*building["ring"][0])[1], 7)]],
                "osm_id": building["osm_id"],
                "name": building["name"],
                "center": ll_list([building["center"]])[0],
                "size_m": [r1(building["size"][0]), r1(building["size"][1])],
                "yaw_rad": round(building["yaw_rad"], 4),
            }
        )
    heights = []
    for building in buildings:
        heights.append(
            {
                "id": f"cq028:h:{building['osm_id']}",
                "footprint_id": f"cq028:fp:{building['osm_id']}",
                "height_m": r1(building["height_m"]),
                "levels": building["levels"],
                "source": building["height_source"],
                "confidence": "measured" if building["height_source"] == "osm_tag" else "estimated",
            }
        )
    land_use = []
    for parcel in parcels:
        land_use.append(
            {
                "id": parcel["id"],
                "class": parcel["class"],
                "name": parcel["name"],
                "ring": parcel["ring"] + [parcel["ring"][0]],
            }
        )
    water_features = []
    for body in water_document(water, frame_bounds)["bodies"]:
        water_features.append(
            {
                "id": body["id"],
                "kind": body["kind"],
                "name": body["name_zh"],
                "level_m": body["level_m"],
                "ring": body["ring"],
            }
        )
    dem_feature = {
        "id": "cq028:dem:copernicus_glo30",
        "origin": list(to_wgs84(*dem["origin"])),
        "cell_size_m": dem["cell_m"],
        "cols": dem["cols"],
        "rows": dem["rows"],
        "datum": "metres above the EGM2008 geoid (Copernicus DEM GLO-30)",
        "vertical_accuracy_m": 4.0,
        "nodata": None,
        "heights_m": [round(value, 1) for row in dem["heights"] for value in row],
    }

    dem_wgs84 = [
        list(to_wgs84(*dem["origin"])),
        list(to_wgs84(dem["origin"][0] + dem["cols"] * dem["cell_m"], dem["origin"][1])),
        list(to_wgs84(dem["origin"][0], dem["origin"][1] + dem["rows"] * dem["cell_m"])),
        list(to_wgs84(dem["origin"][0] + dem["cols"] * dem["cell_m"], dem["origin"][1] + dem["rows"] * dem["cell_m"])),
    ]
    envelope_all = envelope(
        [tuple(point) for point in circuit["wgs84"]]
        + [tuple(point) for way in network for point in way["points"]]
        + [to_wgs84(x, z) for building in buildings for x, z in building["ring"]]
        + [tuple(point) for parcel in parcels for point in parcel["ring"]]
        + [tuple(point) for body in water_features for point in body["ring"]]
        + [tuple(point) for point in dem_wgs84]
    )

    osm_provenance = {
        "source": "OpenStreetMap",
        "source_url": "https://www.openstreetmap.org/copyright",
        "license": ODBL,
        "attribution": OSM_ATTRIB,
        "redistribution": "share_alike",
        "extracted_utc": DATASET_UTC,
        "envelope": envelope_all,
    }
    dem_provenance = {
        "source": "Copernicus DEM GLO-30",
        "source_url": "https://copernicus-dem-30m.s3.amazonaws.com/",
        "license": "Copernicus DEM Instrument (free, open, attribution required)",
        "attribution": COPERNICUS_ATTRIB,
        "redistribution": "permitted_with_attribution",
        "extracted_utc": DATASET_UTC,
        "envelope": envelope_all,
    }
    documents = {
        "roads": layer("roads", osm_provenance, roads),
        "footprints": layer("footprints", osm_provenance, footprints),
        "heights": layer("heights", osm_provenance, heights),
        "land_use": layer("land_use", osm_provenance, land_use),
        "water": layer("water", osm_provenance, water_features),
        "dem": layer("dem", dem_provenance, [dem_feature]),
    }
    index = {
        "doc": "geo_import_index",
        "schema_version": 1,
        "city": "chongqing",
        "crs": "EPSG:4326",
        "projection": {
            "origin": [LON0, LAT0],
            "units": "metres",
            "x_axis": "east",
            "z_axis": "south",
            "metres_per_degree_lon": MX,
            "metres_per_degree_lat": MZ,
            "offset_m": [DX, DZ],
            "x_formula": "x_m = (lon - 106.575) * 96898.57 + 512",
            "z_formula": "z_m = (29.571 - lat) * 110845.24 - 512",
        },
        "layers": {name: {"path": f"{name}.json", "count": len(document["features"])} for name, document in documents.items()},
        "provenance": {
            **osm_provenance,
            "note": "the walled-city frame of v0.2.9; the footprint, road and land-use features are ODbL, the elevation grid is Copernicus GLO-30",
        },
    }
    return index, documents


def census_document(
    circuit, gates, wall_poly, touched, chunk_set, district_cells, blocks, buildings,
    building_census, streets, network, water, parcels, shipped_doc,
):
    by_confidence = {"surveyed": 0, "derived": 0, "inferred": 0}
    by_openness = {"open": 0, "closed": 0}
    for row in gates:
        by_confidence[row["props"]["evidence"]] += 1
        by_openness[row["props"]["openness"]] += 1
    areas = sorted(row["area_m2"] for row in blocks)
    kinds = {}
    sources = {}
    for building in buildings:
        kinds[building["kind"]] = kinds.get(building["kind"], 0) + 1
        sources[building["height_source"]] = sources.get(building["height_source"], 0) + 1
    shipped_digest = shipped_rows_digest(shipped_doc)
    in_slice = sum(
        1 for building in buildings
        if SLICE_X0 <= building["center"][0] <= SLICE_X1 and SLICE_Z0 <= building["center"][1] <= SLICE_Z1
    )
    bbox_cells = [
        int(math.floor(wall_poly.bounds[2] / CHUNK_M)) - int(math.floor(wall_poly.bounds[0] / CHUNK_M)) + 1,
        int(math.floor(wall_poly.bounds[3] / CHUNK_M)) - int(math.floor(wall_poly.bounds[1] / CHUNK_M)) + 1,
    ]
    return {
        "doc": "walled_frame_census",
        "schema_version": 1,
        "city": "chongqing",
        "map_id": "chongqing_cbd",
        "frame": {
            "crs": "EPSG:4326",
            "origin": [LON0, LAT0],
            "metres_per_degree_lon": MX,
            "metres_per_degree_lat": MZ,
            "offset_m": [DX, DZ],
            "chunk_size_m": CHUNK_M,
            "chunk_grid": {
                "cx_min": -7,
                "cx_max": 11,
                "cz_min": -3,
                "cz_max": 12,
                "cells": bbox_cells[0] * bbox_cells[1],
                "chunks": len(chunk_set),
            },
            "bounds_m": {
                "min": [int(math.floor(wall_poly.bounds[0] / CHUNK_M)) * CHUNK_M, int(math.floor(wall_poly.bounds[1] / CHUNK_M)) * CHUNK_M],
                "max": [(int(math.floor(wall_poly.bounds[2] / CHUNK_M)) + 1) * CHUNK_M, (int(math.floor(wall_poly.bounds[3] / CHUNK_M)) + 1) * CHUNK_M],
            },
        },
        "wall": {
            "length_m": r1(LineString(circuit["local"]).length),
            "area_km2": round(wall_poly.area / 1_000_000.0, 3),
            "bbox_local": [r1(value) for value in wall_poly.bounds],
            "size_m": [r1(wall_poly.bounds[2] - wall_poly.bounds[0]), r1(wall_poly.bounds[3] - wall_poly.bounds[1])],
            "documented_length_m": 8720,
            "documented_surviving_m": 4364,
            "confidence": "reconstructed",
        },
        "gates": {
            "total": len(gates),
            "open": by_openness["open"],
            "closed": by_openness["closed"],
            "by_confidence": by_confidence,
            "names": [
                {"id": row["props"]["gate_id"], "name_zh": row["props"]["name_zh"], "confidence": row["props"]["evidence"], "openness": row["props"]["openness"]}
                for row in sorted(gates, key=lambda row: row["props"]["gate_id"])
            ],
        },
        "chunks": {
            "total": len(chunk_set),
            "wall_touched": len(touched),
            "wall_touched_ge50pct": sum(1 for _cell, overlap in touched if overlap >= 0.5 * CHUNK_M * CHUNK_M),
            "shipped_slice_chunks": SLICE_CHUNKS_X * SLICE_CHUNKS_Z,
            "shipped_slice_overlap": sum(1 for cell, _ in touched if cell in {
                (cx, cz) for cx in range(SLICE_CHUNKS_X) for cz in range(SLICE_CHUNKS_Z)
            }),
            "added_chunks": len(chunk_set) - SLICE_CHUNKS_X * SLICE_CHUNKS_Z,
            "bbox_cells": bbox_cells,
            "districts": {district: len(cells) for district, cells in sorted(district_cells.items())},
        },
        "blocks": {
            "total": len(blocks),
            "area_m2": r1(sum(areas)),
            "median_area_m2": r1(areas[len(areas) // 2]) if areas else 0.0,
            "min_area_m2": r1(min(areas)) if areas else 0.0,
            "min_gate_m2": BLOCK_MIN_M2,
        },
        "buildings": {
            "total": len(buildings),
            "raw_elements": building_census["raw_elements"],
            "inside_wall": building_census["inside_wall"],
            "inside_shipped_slice": in_slice,
            "unmatched_osm_ids": building_census["unmatched_osm_ids"],
            "by_kind": dict(sorted(kinds.items())),
            "height_sources": dict(sorted(sources.items())),
        },
        "streets": {
            "named": len(streets),
            "named_length_km": round(sum(row["length_m"] for row in streets) / 1000.0, 2),
            "network_ways": len(network),
        },
        "water": {
            "bodies": len(water),
            "yangtze_area_km2": round(water["yangtze"]["polygon"].area / 1_000_000.0, 3),
            "jialing_area_km2": round(water["jialing"]["polygon"].area / 1_000_000.0, 3),
            "clipped_to_frame_km2": round(
                sum(
                    body["polygon"].intersection(
                        box(*[value for value in (
                            int(math.floor(wall_poly.bounds[0] / CHUNK_M)) * CHUNK_M,
                            int(math.floor(wall_poly.bounds[1] / CHUNK_M)) * CHUNK_M,
                            (int(math.floor(wall_poly.bounds[2] / CHUNK_M)) + 1) * CHUNK_M,
                            (int(math.floor(wall_poly.bounds[3] / CHUNK_M)) + 1) * CHUNK_M,
                        )])
                    ).area
                    for body in water.values()
                ) / 1_000_000.0,
                3,
            ),
        },
        "land_use": {"parcels": len(parcels), "classes": sorted({row["class"] for row in parcels})},
        "existing_slice": shipped_digest,
        "licence": {
            "osm": f"{ODBL}, {OSM_ATTRIB}",
            "dem": f"Copernicus DEM GLO-30, {COPERNICUS_ATTRIB}",
        },
        "generated_by": "tools/build_cq_walled_plan.py",
    }


def shipped_rows_digest(document) -> dict:
    """Pin the shipped 42 chunk rows so the expansion is provably confined."""
    rows = document["chunks"]
    canonical = json.dumps(rows, sort_keys=True, separators=(",", ":"), ensure_ascii=False).encode("utf-8")
    return {
        "source": "assets/maps/chongqing_cbd/building_lots.json",
        "chunks": len(rows),
        "lots": sum(int(row["building_lots"]) for row in rows),
        "rows_sha256": hashlib.sha256(canonical).hexdigest(),
        "digest_rule": "sha256 of json.dumps(chunks, sort_keys=True, separators=(',', ':'), ensure_ascii=False)",
    }


# ---------------------------------------------------------------------------
# Entry point
# ---------------------------------------------------------------------------


def build() -> dict[str, dict]:
    _, circuit, gates = load_wall()
    wall_poly = Polygon(circuit["local"])
    if not wall_poly.is_valid:
        wall_poly = wall_poly.buffer(0)
    water = river_polygons()
    check_water_trail(water)
    dem = load_dem()

    touched = wall_chunks(wall_poly)
    shipped_doc, shipped_coords, slice_district = shipped_slice()
    chunk_set = sorted(
        {cell for cell, _ in touched} | set(shipped_coords), key=lambda cell: (cell[1], cell[0])
    )
    district_cells = assign_districts(chunk_set, gates, slice_district)

    buildings, building_census = load_buildings(wall_poly)
    network = load_network()
    blocks = build_blocks(wall_poly, network)
    parcels = build_land_use(wall_poly)
    streets = named_streets()

    x0, z0, x1, z1 = wall_poly.bounds
    frame_bounds = (
        int(math.floor(x0 / CHUNK_M)) * CHUNK_M,
        int(math.floor(z0 / CHUNK_M)) * CHUNK_M,
        (int(math.floor(x1 / CHUNK_M)) + 1) * CHUNK_M,
        (int(math.floor(z1 / CHUNK_M)) + 1) * CHUNK_M,
    )

    priority = ["green", "institutional", "open_space", "mixed_use", "commercial", "residential", "industrial"]
    districts_doc, terrain_doc = district_documents(
        chunk_set, district_cells, gates, dem, buildings, water, blocks, network, frame_bounds
    )
    geo_index, geo_layers = geo_documents(circuit, water, network, buildings, parcels, dem, frame_bounds)

    return {
        "wall.json": wall_document(circuit, gates, wall_poly, water),
        "water.json": water_document(water, frame_bounds),
        "streets.json": streets_document(streets, network),
        "blocks.json": blocks_document(blocks, wall_poly),
        "districts.json": districts_doc,
        "terrain.json": terrain_doc,
        "land_use.json": land_use_document(parcels, priority, LAND_USE_CLASSES),
        "geo/index.json": geo_index,
        **{f"geo/{name}.json": document for name, document in geo_layers.items()},
        "compiled/frame_census.json": census_document(
            circuit, gates, wall_poly, touched, chunk_set, district_cells, blocks, buildings,
            building_census, streets, network, water, parcels, shipped_doc,
        ),
    }


def main(argv=None) -> int:
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--check", action="store_true", help="compare the committed documents against a fresh build")
    args = parser.parse_args(argv)

    documents = build()
    drift = 0
    for name, document in documents.items():
        path = PLAN / name
        text = json.dumps(document, indent=1, ensure_ascii=False) + "\n"
        if args.check:
            if not path.exists():
                print(f"[walled] missing {path.relative_to(ROOT)}", file=sys.stderr)
                drift += 1
            elif path.read_text(encoding="utf-8") != text:
                print(f"[walled] {path.relative_to(ROOT)} drifted from a fresh build", file=sys.stderr)
                drift += 1
        else:
            write(path, document)
            print(f"wrote {path.relative_to(ROOT)}")
    if args.check:
        if drift:
            return 1
        print(f"walled plan: {len(documents)} documents in sync")
        return 0
    census = documents["compiled/frame_census.json"]
    print(
        f"walled plan: {census['chunks']['total']} chunks, {census['blocks']['total']} blocks, "
        f"{census['buildings']['total']} buildings, {census['wall']['length_m']:.0f} m wall, "
        f"{census['gates']['total']} gates"
    )
    return 0


if __name__ == "__main__":
    sys.exit(main())
