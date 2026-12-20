#!/usr/bin/env python3
"""Build the v0.2.9 walled-city minimap/metamap dataset.

The v0.2.9 research pass (`map_sources/chongqing/old_city/`, published by the
research branch) reconstructs the Ming-Qing walled city of Chongqing between
朝天门 and 通远门 in the shipped slice frame.  This script turns those vectors
into the one committed runtime document the expanded minimap and metamap read:

    assets/maps/chongqing_old_city/walled_city.json

Everything is derived, nothing is hand-typed:

* chunks  — the 42 shipped slice cells unioned with every 128 m cell the wall
            polygon intersects (183 cells);
* blocks  — faces of the OSM street arrangement clipped to the wall polygon,
            kept at >= 400 m2 (225 faces);
* water   — the two OSM shorelines closed against a view-edge rectangle;
* wall    — the 297-point reconstructed circuit;
* gates   — the 17 control points with their documented open/closed state;
* streets — every OSM highway way intersecting the circuit, with the same
            class / width / speed mapping the metamap schema understands.

Requires `shapely` (2.x).  Run from the repository root:

    python3 tools/build_cq_old_city.py

The committed document is deterministic: re-running on the same inputs must
produce a byte-identical file, and `tools/../../crates/GTCSA` tests assert the
census (183 chunks / 225 blocks / 17 gates / 9 open).

Licence: the geometry is ODbL-1.0, (c) OpenStreetMap contributors; see
`map_sources/chongqing/old_city/sources.md`.
"""

from __future__ import annotations

import hashlib
import json
import math
from pathlib import Path

from shapely.geometry import LineString, Polygon, box
from shapely.ops import polygonize, unary_union

ROOT = Path(__file__).resolve().parent.parent
SOURCE = ROOT / "map_sources" / "chongqing" / "old_city"
SLICE_METAMAP = ROOT / "assets" / "maps" / "chongqing_cbd" / "metamap.json"
OUTPUT = ROOT / "assets" / "maps" / "chongqing_old_city" / "walled_city.json"

# Slice-frame georeference, copied verbatim from
# `assets/maps/chongqing_cbd/metamap.json -> projection`.
LON0 = 106.575
LAT0 = 29.571
X_SCALE = 96898.57
Z_SCALE = 110845.24
X_OFFSET = 512.0
Z_OFFSET = -512.0

CHUNK_SIZE_M = 128.0
SLICE_CHUNKS_X = 6
SLICE_CHUNKS_Z = 7
WALL_WIDTH_M = 3.0
BLOCK_MIN_AREA_M2 = 400.0

# Water polygons are closed along the edge of this rectangle.  It is larger
# than the walled city on every side, so the minimap only ever sees water that
# is genuinely outside a shoreline.
WATER_FRAME = (-1600.0, -900.0, 2200.0, 2400.0)

# District catalogue.  Ids, labels and tints mirror
# `crates/GTCSA/src/metamap/schema.rs` (`DISTRICT_CATALOGUE`) and
# `crates/GTCSA/src/minimap_data.rs` (`district_tint`); the Rust tests assert
# that the two stay in step.
DISTRICTS = [
    # Shipped slice districts (unchanged labels and tints).
    ("jialing_riverside", "Jialing Riverside", "嘉陵江滨江", [0.09, 0.16, 0.18, 0.55]),
    ("hongyadong", "Hongyadong", "洪崖洞", [0.24, 0.14, 0.09, 0.55]),
    ("jiefangbei", "Jiefangbei", "解放碑", [0.20, 0.16, 0.10, 0.55]),
    # Walled-city districts (research plan §5 item 7).
    ("chaotianmen", "Chaotianmen", "朝天门", [0.30, 0.38, 0.42, 0.80]),
    ("dongshuimen", "Dongshuimen", "东水门", [0.26, 0.34, 0.40, 0.80]),
    ("taipingmen", "Taipingmen", "太平门", [0.40, 0.27, 0.24, 0.80]),
    ("nanjimen", "Nanjimen", "南纪门", [0.38, 0.29, 0.25, 0.80]),
    ("jiaochangkou", "Jiaochangkou", "较场口", [0.34, 0.34, 0.23, 0.80]),
    ("tongyuanmen", "Tongyuanmen", "通远门", [0.27, 0.32, 0.27, 0.80]),
]

# Gate -> district.  Gates are the city's control points, so a new chunk joins
# the district of its nearest gate (see `district_of_chunk`).
GATE_DISTRICT = {
    "chaotianmen": "chaotianmen",
    "cuiweimen": "chaotianmen",
    "taianmen": "chaotianmen",
    "dongshuimen": "dongshuimen",
    "taipingmen": "taipingmen",
    "renhemen": "taipingmen",
    "chuqimen": "taipingmen",
    "jinzimen": "taipingmen",
    "fenghuangmen": "taipingmen",
    "nanjimen": "nanjimen",
    "jintangmen": "nanjimen",
    "tongyuanmen": "tongyuanmen",
    "dingyuanmen": "tongyuanmen",
    "linjiangmen": "jiaochangkou",
    "hongyamen": "jiaochangkou",
    "qiansimen": "jiaochangkou",
    "xishuimen": "jiaochangkou",
}

# OSM highway -> (minimap class, carriageway width, speed limit).
HIGHWAY_CLASS = {
    "trunk": ("arterial", 22.0, 19.4),
    "trunk_link": ("arterial", 11.0, 16.7),
    "primary": ("arterial", 18.0, 13.9),
    "primary_link": ("arterial", 9.0, 13.9),
    "secondary": ("urban_main", 16.0, 12.5),
    "secondary_link": ("urban_main", 8.0, 12.5),
    "tertiary": ("side_street", 11.0, 9.7),
    "tertiary_link": ("side_street", 8.0, 9.7),
    "residential": ("side_street", 11.0, 9.7),
    "unclassified": ("side_street", 9.0, 9.7),
    "living_street": ("side_street", 8.0, 9.7),
    "pedestrian": ("alley", 5.0, 4.2),
    "service": ("alley", 5.0, 4.2),
}


def to_local(lon: float, lat: float) -> tuple[float, float]:
    return (
        (lon - LON0) * X_SCALE + X_OFFSET,
        (LAT0 - lat) * Z_SCALE + Z_OFFSET,
    )


def rounded(point: tuple[float, float], digits: int = 2) -> list[float]:
    return [round(point[0], digits), round(point[1], digits)]


def ring_of(geometry: dict) -> list[tuple[float, float]]:
    return [to_local(*coordinate) for coordinate in geometry["coordinates"]]


def load(name: str) -> dict:
    return json.loads((SOURCE / name).read_text(encoding="utf-8"))


def sha256_of(path: Path) -> str:
    return hashlib.sha256(path.read_bytes()).hexdigest()


def wall_and_gates() -> tuple[list[tuple[float, float]], list[dict]]:
    document = load("wall.geojson")
    circuit: list[tuple[float, float]] = []
    gates: list[dict] = []
    for feature in document["features"]:
        properties = feature["properties"]
        geometry = feature["geometry"]
        if properties["feature"] == "wall_circuit":
            circuit = ring_of(geometry)
        elif properties["feature"] == "city_gate":
            x, z = to_local(*geometry["coordinates"])
            gates.append(
                {
                    "id": f"cqoc:gate:{properties['gate_id']}",
                    "name_zh": properties["name_zh"],
                    "name_en": properties["name_en"],
                    "name_pinyin": properties["name_pinyin"],
                    "open": properties["openness"] == "open",
                    "evidence": properties["evidence"],
                    "district": GATE_DISTRICT[properties["gate_id"]],
                    "pos": rounded((x, z)),
                }
            )
    if len(circuit) < 3 or not gates:
        raise SystemExit("wall.geojson is missing its circuit or gates")
    return circuit, gates


def shorelines() -> dict[str, list[tuple[float, float]]]:
    out: dict[str, list[tuple[float, float]]] = {}
    for feature in load("rivers.geojson")["features"]:
        key = "jialing" if "Jialing" in feature["properties"]["name_en"] else "yangtze"
        out[key] = ring_of(feature["geometry"])
    return out


def water_polygons(shores: dict[str, list[tuple[float, float]]], land: Polygon) -> list[dict]:
    min_x, min_z, max_x, max_z = WATER_FRAME
    jialing = Polygon(
        shores["jialing"] + [(min_x, min_z), (max_x, min_z)],
    ).buffer(0)
    yangtze = Polygon(
        shores["yangtze"] + [(min_x, max_z), (max_x, max_z), (max_x, min_z)],
    ).buffer(0)
    out = []
    for key, name_zh, name_en, polygon in [
        ("jialing", "嘉陵江", "Jialing River", jialing),
        ("yangtze", "长江", "Yangtze River", yangtze),
    ]:
        clipped = polygon.intersection(box(min_x, min_z, max_x, max_z)).simplify(1.0)
        if clipped.is_empty or clipped.geom_type != "Polygon":
            raise SystemExit(f"{key} water polygon did not close")
        if clipped.intersects(land) and clipped.intersection(land).area > 1.0:
            raise SystemExit(f"{key} water polygon overlaps land")
        out.append(
            {
                "id": f"cqoc:water:{key}",
                "name_zh": name_zh,
                "name_en": name_en,
                "polygon": [rounded(point) for point in clipped.exterior.coords],
            }
        )
    return out


def street_ways(land: Polygon) -> list[dict]:
    """Every OSM highway way that touches the walled city, in document order."""
    document = json.loads((SOURCE / "raw" / "osm_street_network.json").read_text(encoding="utf-8"))
    reach = land.buffer(50.0)
    out: list[dict] = []
    for element in document["elements"]:
        geometry = element.get("geometry") or []
        if len(geometry) < 2:
            continue
        points = [to_local(point["lon"], point["lat"]) for point in geometry]
        if not LineString(points).intersects(reach):
            continue
        tags = element.get("tags") or {}
        highway = tags.get("highway", "unclassified")
        if highway not in HIGHWAY_CLASS:
            continue
        road_class, width_m, speed_mps = HIGHWAY_CLASS[highway]
        name = tags.get("name") or tags.get("name:zh") or ""
        name_en = tags.get("name:en") or ""
        out.append(
            {
                "id": f"cqoc:street:{element['id']}",
                "osm_id": element["id"],
                "name": name,
                "name_en": name_en,
                "highway": highway,
                "class": road_class,
                "width_m": width_m,
                "speed_limit_mps": speed_mps,
                "bridge": tags.get("bridge") == "yes",
                "tunnel": tags.get("tunnel") == "yes",
                "points": [rounded(point) for point in points],
            }
        )
    out.sort(key=lambda way: way["osm_id"])
    return out


def street_blocks(land: Polygon, ways: list[dict]) -> list[dict]:
    lines = [LineString([tuple(point) for point in way["points"]]) for way in ways]
    faces = polygonize(unary_union([land.boundary] + lines))
    blocks = [
        face
        for face in faces
        if face.area >= BLOCK_MIN_AREA_M2 and land.contains(face.representative_point())
    ]
    blocks.sort(key=lambda face: (round(face.centroid.y, 1), round(face.centroid.x, 1)))
    out = []
    for index, face in enumerate(blocks, start=1):
        simplified = face.simplify(0.5)
        if simplified.is_empty or simplified.geom_type != "Polygon":
            simplified = face
        out.append(
            {
                "id": f"cqoc:block:{index:04d}",
                "area_m2": round(face.area, 1),
                "polygon": [rounded(point) for point in simplified.exterior.coords],
            }
        )
    return out


def slice_chunks() -> dict[tuple[int, int], str]:
    document = json.loads(SLICE_METAMAP.read_text(encoding="utf-8"))
    out = {}
    for chunk in document["chunks"]:
        out[(chunk["coord"]["cx"], chunk["coord"]["cz"])] = chunk["district"]
    return out


def touched_chunks(land: Polygon) -> set[tuple[int, int]]:
    min_x, min_z, max_x, max_z = land.bounds
    cells = set()
    for cx in range(math.floor(min_x / CHUNK_SIZE_M), math.floor(max_x / CHUNK_SIZE_M) + 1):
        for cz in range(math.floor(min_z / CHUNK_SIZE_M), math.floor(max_z / CHUNK_SIZE_M) + 1):
            cell = box(
                cx * CHUNK_SIZE_M,
                cz * CHUNK_SIZE_M,
                (cx + 1) * CHUNK_SIZE_M,
                (cz + 1) * CHUNK_SIZE_M,
            )
            if land.intersects(cell):
                cells.add((cx, cz))
    return cells


def district_of_chunk(coord: tuple[int, int], gates: list[dict]) -> str:
    """District of a new chunk: the district of its nearest gate (chunk centre)."""
    x = (coord[0] + 0.5) * CHUNK_SIZE_M
    z = (coord[1] + 0.5) * CHUNK_SIZE_M
    best = min(
        gates,
        key=lambda gate: (gate["pos"][0] - x) ** 2 + (gate["pos"][1] - z) ** 2,
    )
    return GATE_DISTRICT[best["id"].rsplit(":", 1)[1]]


def build() -> dict:
    circuit, gates = wall_and_gates()
    land = Polygon(circuit)
    if not land.is_valid:
        raise SystemExit("wall circuit is not a valid polygon")
    ways = street_ways(land)
    blocks = street_blocks(land, ways)
    water = water_polygons(shorelines(), land)

    shipped = slice_chunks()
    touched = touched_chunks(land)
    all_cells = touched | {(cx, cz) for cx in range(SLICE_CHUNKS_X) for cz in range(SLICE_CHUNKS_Z)}
    chunks = []
    for coord in sorted(all_cells, key=lambda cell: (cell[1], cell[0])):
        district = shipped.get(coord) or district_of_chunk(coord, gates)
        chunks.append({"cx": coord[0], "cz": coord[1], "district": district})

    length = sum(
        math.dist(circuit[index], circuit[(index + 1) % len(circuit)])
        for index in range(len(circuit))
    )
    return {
        "doc": "cq_old_city_walled_city",
        "schema_version": 1,
        "dataset": "v0.2.9 walled-city minimap/metamap",
        "crs": "EPSG:4326 (WGS84 lon/lat) projected into the shipped Chongqing slice frame",
        "licence": "ODbL-1.0",
        "attribution": "(c) OpenStreetMap contributors",
        "frame": {
            "lon0": LON0,
            "lat0": LAT0,
            "x_scale_m_per_deg": X_SCALE,
            "z_scale_m_per_deg": Z_SCALE,
            "x_offset_m": X_OFFSET,
            "z_offset_m": Z_OFFSET,
        },
        "source_sha256": {
            "wall.geojson": sha256_of(SOURCE / "wall.geojson"),
            "streets.geojson": sha256_of(SOURCE / "streets.geojson"),
            "rivers.geojson": sha256_of(SOURCE / "rivers.geojson"),
            "raw/osm_street_network.json": sha256_of(SOURCE / "raw" / "osm_street_network.json"),
        },
        "districts": [
            {"id": wire, "label": label, "label_zh": label_zh, "tint": tint}
            for wire, label, label_zh, tint in DISTRICTS
        ],
        "chunks": chunks,
        "blocks": blocks,
        "water": water,
        "wall": {
            "id": "cqoc:wall:circuit",
            "name_zh": "重庆古城墙",
            "name_en": "Chongqing city wall",
            "width_m": WALL_WIDTH_M,
            "length_m": round(length, 1),
            "points": [rounded(point) for point in circuit],
        },
        "gates": gates,
        "streets": ways,
    }


def main() -> int:
    document = build()
    OUTPUT.parent.mkdir(parents=True, exist_ok=True)
    OUTPUT.write_text(
        json.dumps(document, ensure_ascii=False, indent=1) + "\n",
        encoding="utf-8",
    )
    gates = document["gates"]
    print(
        "walled city: {} chunks / {} blocks / {} gates ({} open, {} closed) / "
        "{} streets / {} water / wall {:.1f} m / {:.1f} km2".format(
            len(document["chunks"]),
            len(document["blocks"]),
            len(gates),
            sum(1 for gate in gates if gate["open"]),
            sum(1 for gate in gates if not gate["open"]),
            len(document["streets"]),
            len(document["water"]),
            document["wall"]["length_m"],
            Polygon([tuple(point) for point in document["wall"]["points"]]).area / 1e6,
        )
    )
    print(f"wrote {OUTPUT.relative_to(ROOT)} ({OUTPUT.stat().st_size} bytes)")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
