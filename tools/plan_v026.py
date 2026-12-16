#!/usr/bin/env python3
"""v0.2.6 W0 city graph: importer, compiler and contract checks.

This module is the single implementation behind three CLIs:

* ``tools/build_plan_v026.py`` — imports the v0.2.5 as-built layer and derives
  the committed ``as_built.json`` / ``ports.json`` from the authored graph.
* ``tools/validate_plan_v026.py`` — checks the plan contract in
  ``assets/maps/hk_downtown/plan_v026/schema.json`` and every cross-file rule.
* ``tools/export_plan_v026.py`` — renders the graph to SVG (city plan, five
  district insets, both hill-approach profiles, the X1 stacked section).

Inputs (read only)
------------------
``assets/maps/hk_downtown/metamap.json`` (v0.2.3 city geography),
``building_lots.json`` and ``v024_world_fixture.json`` (v0.2.4/v0.2.5 compiled
world), ``editor_overrides.json`` (in-game editor patch) and the original
design controls in ``roadmaps/v0.2.6-city-framework-b.svg`` (Option B).

Outputs (committed, reproducible)
---------------------------------
``plan_v026/as_built.json`` — the v0.2.5 layer plus one disposition per chunk;
``plan_v026/ports.json`` — the district/gateway port manifest derived from the
graph; the SVGs under ``plan_v026/exports/``.

Conventions
-----------
World units are metres, ``x`` east, ``z`` south, ``y`` up, matching
``city_chunks::geography``.  Design-control path data is SVG user space where
``y`` is ``z``, exactly as the framework drawing defines it
(``<g transform="translate(444 380)">`` over the ``-384,-256 → 896,512``
extent).  Nothing here invents a survey height: every sample is either an
as-built lane elevation, the flat ``y = 0`` ground plate, or an explicitly
labelled design-study anchor from the framework caption (X1: arcade ``+7 m``,
upper roadway ``+14 m``).  Edges whose grade cannot be proved are marked
``pending_survey`` and reported as open items instead of being rounded off.
"""

from __future__ import annotations

import hashlib
import json
import math
import re
from collections import Counter, defaultdict
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
PLAN_DIR = ROOT / "assets" / "maps" / "hk_downtown" / "plan_v026"
EXPORT_DIR = PLAN_DIR / "exports"

METAMAP_PATH = ROOT / "assets" / "maps" / "hk_downtown" / "metamap.json"
LOTS_PATH = ROOT / "assets" / "maps" / "hk_downtown" / "building_lots.json"
FIXTURE_PATH = ROOT / "assets" / "maps" / "hk_downtown" / "v024_world_fixture.json"
OVERRIDES_PATH = ROOT / "assets" / "maps" / "hk_downtown" / "editor_overrides.json"
DESIGN_SVG_PATH = ROOT / "roadmaps" / "v0.2.6-city-framework-b.svg"

SCHEMA_PATH = PLAN_DIR / "schema.json"
SPINES_PATH = PLAN_DIR / "spines.json"
PORTS_PATH = PLAN_DIR / "ports.json"
AS_BUILT_PATH = PLAN_DIR / "as_built.json"
SAMPLE_FIXTURE_PATH = PLAN_DIR / "sample_fixture.json"

CITY_MIN_X, CITY_MAX_X = -384.0, 896.0
CITY_MIN_Z, CITY_MAX_Z = -256.0, 512.0
CHUNK_M = 128.0

#: District footprints from roadmap section 5 (half-open rectangles, metres).
DISTRICT_CELLS: dict[str, list[tuple[float, float, float, float]]] = {
    "sheung_wan": [(-384.0, -256.0, -128.0, 256.0)],
    "central": [(-128.0, -256.0, 128.0, 256.0)],
    "admiralty": [(128.0, -256.0, 384.0, 256.0)],
    "wan_chai": [(384.0, -256.0, 896.0, 384.0)],
    "mid_levels": [(-384.0, 256.0, 384.0, 384.0), (-384.0, 384.0, 896.0, 512.0)],
}


# ---------------------------------------------------------------------------
# JSON helpers
# ---------------------------------------------------------------------------


def load_json(path: Path) -> dict:
    return json.loads(Path(path).read_text(encoding="utf-8"))


def dumps_committed(doc: dict) -> str:
    """Stable, reviewable JSON: insertion order, two-space indent, final LF."""
    return json.dumps(doc, indent=2, ensure_ascii=False) + "\n"


def digest_of(doc: dict) -> str:
    """16 hex digits over the canonical document, excluding its own digest."""
    payload = {k: v for k, v in doc.items() if k != "digest"}
    blob = json.dumps(payload, sort_keys=True, separators=(",", ":"), ensure_ascii=False)
    return hashlib.sha256(blob.encode("utf-8")).hexdigest()[:16]


def with_digest(doc: dict) -> dict:
    doc = dict(doc)
    doc["digest"] = digest_of(doc)
    return doc


def sha256_file(path: Path) -> str:
    return hashlib.sha256(Path(path).read_bytes()).hexdigest()


def r2(value: float) -> float:
    return round(float(value) + 0.0, 2)


def r3(value: float) -> float:
    return round(float(value) + 0.0, 3)


# ---------------------------------------------------------------------------
# SVG design controls
# ---------------------------------------------------------------------------

_TOKEN_RE = re.compile(r"[MmLlHhVvCcSsQqTtAaZz]|-?(?:\d+\.?\d*|\.\d+)(?:[eE][-+]?\d+)?")


def parse_path(d: str) -> list[list[tuple[float, float]]]:
    """Flatten an SVG path's commands into polygons in user space (x, y).

    Supports ``M L H V C S Q T Z`` (absolute and relative).  Arcs are rejected
    on purpose: the framework drawing uses none, and a silent arc
    approximation would move a trunk without a reviewable control point.
    """
    tokens = _TOKEN_RE.findall(d)
    i = 0
    cur = (0.0, 0.0)
    start = (0.0, 0.0)
    last_ctrl: tuple[float, float] | None = None
    last_cmd = ""
    subpaths: list[list[tuple[float, float]]] = []
    current: list[tuple[float, float]] = []

    def num() -> float:
        nonlocal i
        value = float(tokens[i])
        i += 1
        return value

    def flush() -> None:
        nonlocal current
        if len(current) >= 2:
            subpaths.append(current)
        current = []

    while i < len(tokens):
        token = tokens[i]
        if not re.match(r"[A-Za-z]", token):
            raise ValueError(f"path data is missing a command before {token!r}")
        cmd = token
        i += 1
        rel = cmd.islower()
        up = cmd.upper()
        if up == "Z":
            if current:
                if current[-1] != start:
                    current.append(start)
                flush()
            cur = start
            last_ctrl = None
            last_cmd = up
            continue
        if up == "M":
            flush()
            x, y = num(), num()
            cur = (cur[0] + x, cur[1] + y) if rel else (x, y)
            start = cur
            current = [cur]
            last_ctrl = None
            last_cmd = "M"
            continue
        if not current:
            raise ValueError("path data must start with a moveto")
        if up == "L":
            x, y = num(), num()
            cur = (cur[0] + x, cur[1] + y) if rel else (x, y)
            current.append(cur)
            last_ctrl = None
        elif up == "H":
            x = num()
            cur = (cur[0] + x, cur[1]) if rel else (x, cur[1])
            current.append(cur)
            last_ctrl = None
        elif up == "V":
            y = num()
            cur = (cur[0], cur[1] + y) if rel else (cur[0], y)
            current.append(cur)
            last_ctrl = None
        elif up in ("C", "S"):
            if up == "C":
                x1, y1 = num(), num()
                c1 = (cur[0] + x1, cur[1] + y1) if rel else (x1, y1)
            else:
                if last_ctrl is None or last_cmd not in ("C", "S"):
                    c1 = cur
                else:
                    c1 = (2 * cur[0] - last_ctrl[0], 2 * cur[1] - last_ctrl[1])
            x2, y2, x, y = num(), num(), num(), num()
            c2 = (cur[0] + x2, cur[1] + y2) if rel else (x2, y2)
            end = (cur[0] + x, cur[1] + y) if rel else (x, y)
            current.extend(_cubic(cur, c1, c2, end))
            last_ctrl = c2
            cur = end
        elif up in ("Q", "T"):
            if up == "Q":
                x1, y1 = num(), num()
                c1 = (cur[0] + x1, cur[1] + y1) if rel else (x1, y1)
            else:
                if last_ctrl is None or last_cmd not in ("Q", "T"):
                    c1 = cur
                else:
                    c1 = (2 * cur[0] - last_ctrl[0], 2 * cur[1] - last_ctrl[1])
            x, y = num(), num()
            end = (cur[0] + x, cur[1] + y) if rel else (x, y)
            current.extend(_quadratic(cur, c1, end))
            last_ctrl = c1
            cur = end
        elif up == "A":
            raise ValueError("elliptical arcs are not supported; author the trunk with curves")
        else:  # pragma: no cover - the regex only yields known commands
            raise ValueError(f"unsupported path command {cmd!r}")
        last_cmd = up
    flush()
    return subpaths


def _cubic(p0, p1, p2, p3) -> list[tuple[float, float]]:
    span = (
        math.dist(p0, p1) + math.dist(p1, p2) + math.dist(p2, p3)
    )
    steps = max(4, min(96, int(math.ceil(span / 2.0))))
    out = []
    for k in range(1, steps + 1):
        t = k / steps
        mt = 1.0 - t
        x = mt**3 * p0[0] + 3 * mt**2 * t * p1[0] + 3 * mt * t**2 * p2[0] + t**3 * p3[0]
        y = mt**3 * p0[1] + 3 * mt**2 * t * p1[1] + 3 * mt * t**2 * p2[1] + t**3 * p3[1]
        out.append((x, y))
    return out


def _quadratic(p0, p1, p2) -> list[tuple[float, float]]:
    span = math.dist(p0, p1) + math.dist(p1, p2)
    steps = max(4, min(96, int(math.ceil(span / 2.0))))
    out = []
    for k in range(1, steps + 1):
        t = k / steps
        mt = 1.0 - t
        out.append(
            (
                mt**2 * p0[0] + 2 * mt * t * p1[0] + t**2 * p2[0],
                mt**2 * p0[1] + 2 * mt * t * p1[1] + t**2 * p2[1],
            )
        )
    return out


def path_length(points: list[tuple[float, float]]) -> float:
    return sum(math.dist(a, b) for a, b in zip(points, points[1:]))


def resample(points: list[tuple[float, float]], step: float) -> list[tuple[float, tuple[float, float]]]:
    """Uniform station samples ``(s, (x, z))`` including both endpoints."""
    if len(points) < 2:
        raise ValueError("cannot resample a degenerate polyline")
    cumulative = [0.0]
    for a, b in zip(points, points[1:]):
        cumulative.append(cumulative[-1] + math.dist(a, b))
    total = cumulative[-1]
    if total <= 0.0:
        raise ValueError("cannot resample a zero-length polyline")
    targets = []
    s = 0.0
    while s < total - 1e-9:
        targets.append(s)
        s += step
    targets.append(total)
    out = []
    seg = 0
    for target in targets:
        while seg + 1 < len(cumulative) - 1 and cumulative[seg + 1] < target:
            seg += 1
        span = cumulative[seg + 1] - cumulative[seg]
        frac = 0.0 if span <= 0 else (target - cumulative[seg]) / span
        a, b = points[seg], points[seg + 1]
        out.append((target, (a[0] + (b[0] - a[0]) * frac, a[1] + (b[1] - a[1]) * frac)))
    return out


def point_segment(px: float, pz: float, ax: float, az: float, bx: float, bz: float):
    """Closest point on ``a→b``: ``(distance, t, x, z)``."""
    dx, dz = bx - ax, bz - az
    denom = dx * dx + dz * dz
    if denom <= 1e-12:
        return math.dist((px, pz), (ax, az)), 0.0, ax, az
    t = ((px - ax) * dx + (pz - az) * dz) / denom
    t = min(1.0, max(0.0, t))
    cx, cz = ax + dx * t, az + dz * t
    return math.dist((px, pz), (cx, cz)), t, cx, cz


def min_curvature_radius(samples: list[tuple[float, float, float, float]]) -> float | None:
    """Smallest circumradius over samples ``(s, x, y, z)`` spaced two apart."""
    best = None
    for i in range(2, len(samples) - 2):
        x1, z1 = samples[i - 2][1], samples[i - 2][3]
        x2, z2 = samples[i][1], samples[i][3]
        x3, z3 = samples[i + 2][1], samples[i + 2][3]
        a = math.dist((x1, z1), (x2, z2))
        b = math.dist((x2, z2), (x3, z3))
        c = math.dist((x3, z3), (x1, z1))
        area2 = abs((x2 - x1) * (z3 - z1) - (x3 - x1) * (z2 - z1))
        if area2 < 1e-6 or a * b * c <= 0:
            continue
        radius = a * b * c / (2.0 * area2)
        if best is None or radius < best:
            best = radius
    return best


def yaw_deg(dx: float, dz: float) -> float:
    return math.degrees(math.atan2(dz, dx))


# ---------------------------------------------------------------------------
# As-built layer
# ---------------------------------------------------------------------------


class LocationIndex:
    """Uniform grid over 2D segments; deterministic nearest query."""

    def __init__(self, cell: float = 32.0) -> None:
        self.cell = cell
        self.cells: dict[tuple[int, int], list[int]] = defaultdict(list)
        self.segments: list[tuple[float, float, float, float, dict]] = []

    def _keys(self, ax, az, bx, bz):
        x0, x1 = sorted((ax, bx))
        z0, z1 = sorted((az, bz))
        for cx in range(int(math.floor(x0 / self.cell)), int(math.floor(x1 / self.cell)) + 1):
            for cz in range(int(math.floor(z0 / self.cell)), int(math.floor(z1 / self.cell)) + 1):
                yield (cx, cz)

    def add(self, ax, az, bx, bz, payload: dict) -> None:
        idx = len(self.segments)
        self.segments.append((ax, az, bx, bz, payload))
        for key in self._keys(ax, az, bx, bz):
            if idx not in self.cells[key]:
                self.cells[key].append(idx)

    def nearest(self, x: float, z: float, radius: float, predicate) -> dict | None:
        reach = int(math.ceil(radius / self.cell))
        cx, cz = int(math.floor(x / self.cell)), int(math.floor(z / self.cell))
        best = None
        seen = set()
        for gx in range(cx - reach, cx + reach + 1):
            for gz in range(cz - reach, cz + reach + 1):
                for idx in self.cells.get((gx, gz), ()):
                    if idx in seen:
                        continue
                    seen.add(idx)
                    ax, az, bx, bz, payload = self.segments[idx]
                    if not predicate(payload):
                        continue
                    dist, t, px, pz = point_segment(x, z, ax, az, bx, bz)
                    if dist > radius:
                        continue
                    y = payload["ay"] + (payload["by"] - payload["ay"]) * t
                    key = (dist, payload["lane_id"])
                    if best is None or key < best[0]:
                        best = (key, {"dist": dist, "y": y, "x": px, "z": pz, **payload})
        return None if best is None else best[1]


class Baseline:
    """The shipped v0.2.5 world, read-only, plus spatial queries."""

    def __init__(self, metamap_path=METAMAP_PATH, lots_path=LOTS_PATH,
                 fixture_path=FIXTURE_PATH, overrides_path=OVERRIDES_PATH) -> None:
        self.metamap_path = Path(metamap_path)
        self.lots_path = Path(lots_path)
        self.fixture_path = Path(fixture_path)
        self.overrides_path = Path(overrides_path)
        self.metamap = load_json(self.metamap_path)
        self.lots = load_json(self.lots_path)
        self.fixture = load_json(self.fixture_path)
        self.overrides = load_json(self.overrides_path) if self.overrides_path.exists() else None
        self.nodes = {n["id"]: n["pos"] for n in self.metamap["nodes"]}
        self.index = LocationIndex()
        self.lane_rows = []
        self.lane_length_m = 0.0
        self._build_index()

    def _lane_points(self, lane: dict) -> list[tuple[float, float, float]]:
        controls = lane.get("control_points") or []
        if len(controls) >= 2:
            return [(p[0], p[1], p[2]) for p in controls]
        a = self.nodes.get(lane["from_node"])
        b = self.nodes.get(lane["to_node"])
        if not a or not b:
            return []
        return [(a[0], a[1], a[2]), (b[0], b[1], b[2])]

    def _build_index(self) -> None:
        for lane in sorted(self.metamap["lanes"], key=lambda row: row["id"]):
            pts = self._lane_points(lane)
            if len(pts) < 2:
                continue
            length = sum(
                math.hypot(b[0] - a[0], b[2] - a[2]) for a, b in zip(pts, pts[1:])
            )
            self.lane_length_m += length
            self.lane_rows.append(
                {
                    "lane_id": lane["id"],
                    "district": lane["district"],
                    "street_name": lane["street_name"],
                    "class": lane["class"],
                    "lane_kind": lane["lane_kind"],
                    "is_tram_track": lane["is_tram_track"],
                    "length_m": length,
                    "y": pts[0][1],
                }
            )
            for a, b in zip(pts, pts[1:]):
                self.index.add(
                    a[0], a[2], b[0], b[2],
                    {
                        "lane_id": lane["id"],
                        "ay": a[1],
                        "by": b[1],
                        "lane_kind": lane["lane_kind"],
                        "class": lane["class"],
                    },
                )

    # -- geometry ---------------------------------------------------------

    def sample(self, x: float, z: float, layer: str = "street", radius: float = 12.0) -> dict:
        if layer == "deck":
            predicate = lambda payload: payload["ay"] >= 2.0 or payload["by"] >= 2.0  # noqa: E731
        else:
            predicate = lambda payload: payload["ay"] < 2.0 and payload["by"] < 2.0  # noqa: E731
        hit = self.index.nearest(x, z, radius, predicate)
        if hit is None:
            return {"y": 0.0, "dist": None, "lane_id": None, "basis": "as_built_ground_plate"}
        return {
            "y": hit["y"],
            "dist": hit["dist"],
            "lane_id": hit["lane_id"],
            "lane_kind": hit["lane_kind"],
            "basis": "as_built_lane",
        }

    @staticmethod
    def district_at(x: float, z: float) -> str | None:
        for name, cells in DISTRICT_CELLS.items():
            for x0, z0, x1, z1 in cells:
                if x0 <= x < x1 and z0 <= z < z1:
                    return name
        return None

    @staticmethod
    def chunk_of(x: float, z: float) -> tuple[int, int] | None:
        if not (CITY_MIN_X <= x < CITY_MAX_X and CITY_MIN_Z <= z < CITY_MAX_Z):
            return None
        return (int(math.floor(x / CHUNK_M)), int(math.floor(z / CHUNK_M)))

    # -- imported baseline rows ------------------------------------------

    def centerline_stats(self) -> dict:
        by_class = Counter(row["class"] for row in self.lane_rows)
        by_district = Counter(row["district"] for row in self.lane_rows)
        by_kind = Counter(row["lane_kind"] for row in self.lane_rows)
        with_geometry = sum(
            1 for lane in self.metamap["lanes"] if len(lane.get("control_points") or []) >= 2
        )
        return {
            "lanes": len(self.metamap["lanes"]),
            "lanes_with_control_points": with_geometry,
            "drawn_lane_length_m": r2(self.lane_length_m),
            "by_class": dict(sorted(by_class.items())),
            "by_kind": dict(sorted(by_kind.items())),
            "by_district": dict(sorted(by_district.items())),
        }

    def tram_rows(self) -> list[dict]:
        rows = []
        for lane in sorted(self.metamap["lanes"], key=lambda row: row["id"]):
            if not (lane["is_tram_track"] or lane["lane_kind"] == "tram"):
                continue
            pts = self._lane_points(lane)
            if len(pts) < 2:
                continue
            rows.append(
                {
                    "lane_id": lane["id"],
                    "street_name": lane["street_name"],
                    "district": lane["district"],
                    "length_m": r2(sum(math.hypot(b[0] - a[0], b[2] - a[2]) for a, b in zip(pts, pts[1:]))),
                    "points_xz_m": [[r2(p[0]), r2(p[2])] for p in pts],
                }
            )
        return rows

    def door_rows(self) -> dict:
        sockets = sorted(self.fixture.get("sockets", []), key=lambda row: row["id"])
        ledger = self.fixture.get("ledger", [])
        mission = [row for row in ledger if "gta_mission" in (row.get("consumers") or [])]
        service = [
            row for row in ledger
            if {"fixers", "extraction"} & set(row.get("consumers") or [])
        ]
        return {
            "sockets": [
                {
                    "id": row["id"],
                    "class": row["class"],
                    "pos": [r2(v) for v in row["pos"]],
                    "target_id": row.get("target_id"),
                }
                for row in sockets
            ],
            "socket_classes": dict(sorted(Counter(row["class"] for row in sockets).items())),
            "ledger_anchors": sum(1 for row in ledger if row.get("class") == "anchor"),
            "mission_anchors": len(mission),
            "service_anchors": len(service),
        }

    def exclusion_rows(self) -> list[dict]:
        rows = []
        for row in self.fixture.get("frontage", []):
            reasons = row.get("excluded_reasons") or []
            rows.append(
                {
                    "chunk": row["chunk"],
                    "district": row["district"],
                    "excluded_m2": r2(row.get("excluded_m2", 0.0)),
                    "reasons": reasons,
                }
            )
        return sorted(rows, key=lambda row: (row["chunk"][1], row["chunk"][0]))

    def lot_rows(self) -> dict:
        lots = self.fixture.get("lots", [])
        by_kind = Counter(row.get("kind") for row in lots)
        return {
            "lots": len(lots),
            "by_kind": dict(sorted((str(k), v) for k, v in by_kind.items())),
            "buildable_lots": sum(1 for row in lots if row.get("kind") == "building"),
            "landmarks": len(self.fixture.get("massing", {}).get("landmarks", [])),
        }


# ---------------------------------------------------------------------------
# Graph compilation
# ---------------------------------------------------------------------------


class Graph:
    """The authored candidate graph, compiled against the as-built layer."""

    def __init__(self, schema: dict, spines: dict, baseline: Baseline) -> None:
        self.schema = schema
        self.spines = spines
        self.baseline = baseline
        self.step = float(spines.get("sample_step_m", 5.0))
        self.nodes = {row["id"]: row for row in spines.get("nodes", [])}
        self.edges: list[dict] = []
        self.by_id: dict[str, dict] = {}
        self._compile_edges()

    # -- edges ------------------------------------------------------------

    def _elevation_profile(self, edge: dict, xs: list[float], raw: list[dict], stations: list[float]) -> list[float]:
        ys = []
        window = 2
        for i, hit in enumerate(raw):
            ys.append(hit["y"])
        # Small moving average removes lane-to-lane 0.1 m steps without
        # inventing relief: every value still comes from a sampled surface.
        smoothed = []
        for i in range(len(ys)):
            lo, hi = max(0, i - window), min(len(ys), i + window + 1)
            smoothed.append(sum(ys[lo:hi]) / (hi - lo))
        elevation = edge.get("elevation") or {}
        if elevation.get("basis") != "design_caption_anchor":
            return [r3(y) for y in smoothed]
        anchors = []
        for anchor in sorted(elevation.get("anchors", []), key=lambda row: row["station_m"]):
            base = sampled_base_at(smoothed, stations, anchor["station_m"])
            anchors.append((float(anchor["station_m"]), base + float(anchor["offset_m"])))
        profile = []
        for s, y in zip(stations, smoothed):
            if s <= anchors[0][0]:
                seg = ((0.0, smoothed[0]), anchors[0])
            elif s >= anchors[-1][0]:
                seg = (anchors[-1], (stations[-1], smoothed[-1]))
            else:
                seg = None
                for a, b in zip(anchors, anchors[1:]):
                    if a[0] <= s <= b[0]:
                        seg = (a, b)
                        break
            (s0, y0), (s1, y1) = seg
            t = 0.0 if s1 == s0 else (s - s0) / (s1 - s0)
            profile.append(r3(y0 + (y1 - y0) * t))
        return profile

    def _compile_edges(self) -> None:
        for raw_edge in self.spines.get("edges", []):
            subpaths = parse_path(raw_edge["path_d"])
            if len(subpaths) != 1:
                raise ValueError(f"{raw_edge['id']}: expected one continuous path, got {len(subpaths)}")
            uniform = resample(subpaths[0], self.step)
            stations = [s for s, _ in uniform]
            xz = [p for _, p in uniform]
            xs = [p[0] for p in xz]
            zs = [p[1] for p in xz]
            layer = "deck" if raw_edge["layer"] == "bridge" else "street"
            raw_hits = [self.baseline.sample(x, z, layer) for x, z in xz]
            ys = self._elevation_profile(raw_edge, xs, raw_hits, stations)
            samples = [
                (s, x, y, z) for s, (x, z), y in zip(stations, xz, ys)
            ]
            grades = []
            for a, b in zip(samples, samples[1:]):
                ds = b[0] - a[0]
                grades.append(0.0 if ds <= 0 else 100.0 * (b[2] - a[2]) / ds)
            matched = [hit for hit in raw_hits if hit["dist"] is not None]
            compiled = dict(raw_edge)
            compiled.update(
                {
                    "samples": samples,
                    "stations_m": [r2(s) for s in stations],
                    "length_m": r2(stations[-1]),
                    "elevation_range_m": [r3(min(ys)), r3(max(ys))],
                    "grade_pct": {
                        "max": r3(max(grades)) if grades else 0.0,
                        "min": r3(min(grades)) if grades else 0.0,
                        "max_abs": r3(max(abs(g) for g in grades)) if grades else 0.0,
                    },
                    "min_radius_m": (
                        r2(min_curvature_radius(samples))
                        if min_curvature_radius(samples) is not None
                        else None
                    ),
                    "as_built_support_pct": r2(100.0 * len(matched) / len(raw_hits)),
                    "as_built_max_offset_m": r2(max((hit["dist"] for hit in matched), default=0.0)),
                    "support_basis": dict(sorted(Counter(hit["basis"] for hit in raw_hits).items())),
                }
            )
            compiled.pop("path_d")
            self.edges.append(compiled)
            self.by_id[compiled["id"]] = compiled

    def sample_at_station(self, edge: dict, station: float) -> tuple[float, float, float, float]:
        samples = edge["samples"]
        if station <= samples[0][0]:
            return samples[0]
        if station >= samples[-1][0]:
            return samples[-1]
        for a, b in zip(samples, samples[1:]):
            if a[0] <= station <= b[0]:
                t = 0.0 if b[0] == a[0] else (station - a[0]) / (b[0] - a[0])
                return (
                    station,
                    a[1] + (b[1] - a[1]) * t,
                    a[2] + (b[2] - a[2]) * t,
                    a[3] + (b[3] - a[3]) * t,
                )
        return samples[-1]

    def tangent_at(self, edge: dict, station: float) -> tuple[float, float]:
        a = self.sample_at_station(edge, max(0.0, station - self.step))
        b = self.sample_at_station(edge, min(edge["length_m"], station + self.step))
        dx, dz = b[1] - a[1], b[3] - a[3]
        norm = math.hypot(dx, dz) or 1.0
        return dx / norm, dz / norm

    def project_xz(self, edge: dict, x: float, z: float) -> tuple[float, float, float]:
        """Closest station on an edge: ``(station, distance, y)``."""
        best = None
        samples = edge["samples"]
        for a, b in zip(samples, samples[1:]):
            dist, t, _, _ = point_segment(x, z, a[1], a[3], b[1], b[3])
            if best is None or dist < best[0]:
                station = a[0] + (b[0] - a[0]) * t
                y = a[2] + (b[2] - a[2]) * t
                best = (dist, station, y)
        assert best is not None
        return best[1], best[0], best[2]

    # -- ports ------------------------------------------------------------

    def derive_ports(self) -> dict:
        signoffs = self.spines.get("port_signoffs", {})
        ports: list[dict] = []
        pairs: dict[tuple[str, str], list[str]] = defaultdict(list)

        for edge in sorted(self.edges, key=lambda row: row["id"]):
            short = edge["id"].split(":")[-1]
            modes = sorted(set(edge["traversal"]) & {"driving", "walking", "tram"})
            if edge["mode"] == "walk" and "walking" not in edge["traversal"]:
                modes.append("walking")
                modes = sorted(set(modes))

            # Border crossings, in station order.
            crossings = []
            for a, b in zip(edge["samples"], edge["samples"][1:]):
                da = self.baseline.district_at(a[1], a[3])
                db = self.baseline.district_at(b[1], b[3])
                if da is None or db is None or da == db:
                    continue
                crossings.append((a, b, da, db))
            for index, (a, b, da, db) in enumerate(crossings, start=1):
                axis, boundary_m, station, x, z = crossing_point(a, b, da, db)
                y = self.sample_at_station(edge, station)[2]
                tangent = self.tangent_at(edge, station)
                pair = tuple(sorted((da, db)))
                port_id = f"w0:port:border_{pair[0]}_{pair[1]}_{short}_{index}"
                port = {
                    "id": port_id,
                    "name": f"{edge.get('design_control', short)} × {label_for(pair[0])} / {label_for(pair[1])}",
                    "kind": "district_border",
                    "between": list(pair),
                    "boundary_axis": axis,
                    "boundary_m": r2(boundary_m),
                    "edge": edge["id"],
                    "station_m": r2(station),
                    "pos": [r2(x), r3(y), r2(z)],
                    "tangent_xz": [r3(tangent[0]), r3(tangent[1])],
                    "yaw_deg": r2(yaw_deg(*tangent)),
                    "grade_pct": r2(grade_at(edge, station)),
                    "clear_width_m": r2(edge["clear_width_m"]),
                    "clear_height_m": r2(edge.get("clear_height_m", 0.0)),
                    "surface": edge["surface"],
                    "layer": edge["layer"],
                    "modes": modes,
                    "elevation_basis": (edge.get("elevation") or {}).get("basis", "as_built_lane"),
                    "status": "proposed",
                    "signoffs": {},
                }
                signoff = signoffs.get(port_id, {})
                port["signoffs"] = {name: signed for name, signed in sorted(signoff.items())}
                if port["signoffs"] and all(port["signoffs"].get(name) for name in pair):
                    port["status"] = "signed"
                ports.append(port)
                pairs[pair].append(port_id)

            # Gateway ends: the trunk leaves the 1,280 m × 768 m envelope.
            for which, ref in (("start", edge["socket_from"]), ("end", edge["socket_to"])):
                if ref["kind"] != "gateway":
                    continue
                sample = edge["samples"][0] if which == "start" else edge["samples"][-1]
                tangent = self.tangent_at(edge, 0.0 if which == "start" else edge["length_m"])
                if which == "start":
                    tangent = (-tangent[0], -tangent[1])
                offset = envelope_offset(sample[1], sample[3])
                ports.append(
                    {
                        "id": ref["id"],
                        "name": f"{edge.get('design_control', short)} gateway ({which})",
                        "kind": "city_gateway",
                        "between": [],
                        "edge": edge["id"],
                        "station_m": r2(sample[0]),
                        "pos": [r2(sample[1]), r3(sample[2]), r2(sample[3])],
                        "tangent_xz": [r3(tangent[0]), r3(tangent[1])],
                        "yaw_deg": r2(yaw_deg(*tangent)),
                        "grade_pct": r2(grade_at(edge, sample[0])),
                        "clear_width_m": r2(edge["clear_width_m"]),
                        "clear_height_m": r2(edge.get("clear_height_m", 0.0)),
                        "surface": edge["surface"],
                        "layer": edge["layer"],
                        "modes": modes,
                        "elevation_basis": (edge.get("elevation") or {}).get("basis", "as_built_lane"),
                        "envelope_offset_m": r2(offset),
                        "status": "proposed",
                        "signoffs": {},
                    }
                )

        ports.sort(key=lambda row: row["id"])
        pair_rows = []
        for pair in sorted(pairs):
            ids = sorted(pairs[pair])
            members = [row for row in ports if row["id"] in ids]
            pair_rows.append(
                {
                    "pair": f"{pair[0]}+{pair[1]}",
                    "districts": list(pair),
                    "ports": ids,
                    "pedestrian": any("walking" in row["modes"] for row in members),
                    "alternate": len(ids) >= 2,
                    "status": "proposed",
                }
            )
        doc = {
            "schema_version": 1,
            "generated_by": "v0.2.6 W0: tools/build_plan_v026.py",
            "graph_digest": self.spines_digest,
            "policy": self.schema.get("port_policy", {}),
            "counts": {
                "ports": len(ports),
                "district_border": sum(1 for row in ports if row["kind"] == "district_border"),
                "city_gateway": sum(1 for row in ports if row["kind"] == "city_gateway"),
                "pairs": len(pair_rows),
            },
            "ports": ports,
            "pairs": pair_rows,
        }
        return with_digest(doc)

    @property
    def spines_digest(self) -> str:
        return digest_of(self.spines)

    # -- crossings --------------------------------------------------------

    def crossings(self) -> list[dict]:
        rows = []
        for raw in self.spines.get("crossings", []):
            x, z = raw["pos_xz_m"]
            supports = []
            for support in raw["supports"]:
                edge = self.by_id[support["edge"]]
                station, dist, y = self.project_xz(edge, x, z)
                supports.append(
                    {
                        "edge": edge["id"],
                        "role": support["role"],
                        "surface_id": support["surface_id"],
                        "station_m": r2(station),
                        "offset_m": r2(dist),
                        "pos": [r2(x), r3(y), r2(z)],
                        # y is the walking/driving surface, so a deck's slab
                        # hangs below it: top stays y, underside is y-thickness.
                        "top_m": r3(y),
                        "underside_m": r3(y - edge["thickness_m"]),
                        "width_m": r2(edge["width_m"]),
                        "thickness_m": r2(edge["thickness_m"]),
                        "mode": edge["mode"],
                        "clear_height_m": r2(edge.get("clear_height_m", 0.0)),
                    }
                )
            supports.sort(key=lambda row: row["pos"][1])
            clearances = []
            for lower, upper in zip(supports, supports[1:]):
                clearances.append(
                    {
                        "between": [lower["surface_id"], upper["surface_id"]],
                        "lower_top_m": lower["top_m"],
                        "upper_underside_m": upper["underside_m"],
                        "clearance_m": r3(upper["underside_m"] - lower["top_m"]),
                        "required_m": r3(
                            self.schema["tolerances"]["min_clear_height_m"].get(upper["mode"], 4.5)
                        ),
                    }
                )
            rows.append(
                {
                    "id": raw["id"],
                    "label": raw.get("label", raw["id"]),
                    "pos_xz_m": [r2(x), r2(z)],
                    "supports": supports,
                    "clearances": clearances,
                    "connections": raw.get("connections", []),
                    "note": raw.get("note", ""),
                }
            )
        return rows


def sampled_base_at(values: list[float], stations: list[float], station: float) -> float:
    if station <= stations[0]:
        return values[0]
    if station >= stations[-1]:
        return values[-1]
    for i in range(len(stations) - 1):
        if stations[i] <= station <= stations[i + 1]:
            span = stations[i + 1] - stations[i]
            t = 0.0 if span == 0 else (station - stations[i]) / span
            return values[i] + (values[i + 1] - values[i]) * t
    return values[-1]


def grade_at(edge: dict, station: float) -> float:
    samples = edge["samples"]
    for a, b in zip(samples, samples[1:]):
        if a[0] <= station <= b[0]:
            ds = b[0] - a[0]
            return 0.0 if ds <= 0 else 100.0 * (b[2] - a[2]) / ds
    return 0.0


def label_for(district: str) -> str:
    return district.replace("_", " ").title()


def boundary_lines(da: str, db: str) -> list[tuple[str, float, float, float]]:
    """Every shared axis-aligned boundary: ``(axis, value, span_lo, span_hi)``.

    Two districts can share more than one line (Wan Chai and Mid-Levels share
    both ``x = 384`` and ``z = 384``), so the caller picks the line the sample
    actually crosses instead of guessing from the pair alone.
    """
    out = set()
    for cell_a in DISTRICT_CELLS[da]:
        for cell_b in DISTRICT_CELLS[db]:
            for value in (cell_a[0], cell_a[2]):
                if value in (cell_b[0], cell_b[2]):
                    lo, hi = max(cell_a[1], cell_b[1]), min(cell_a[3], cell_b[3])
                    if hi > lo:
                        out.add(("x", value, lo, hi))
            for value in (cell_a[1], cell_a[3]):
                if value in (cell_b[1], cell_b[3]):
                    lo, hi = max(cell_a[0], cell_b[0]), min(cell_a[2], cell_b[2])
                    if hi > lo:
                        out.add(("z", value, lo, hi))
    return sorted(out)


def crossing_point(a, b, da: str, db: str) -> tuple[str, float, float, float, float]:
    """Exact boundary crossing between two consecutive samples.

    Returns ``(axis, boundary_m, station_m, x, z)``.  A sample sitting exactly
    on the line is skipped (strict sign change) so a port is reported once.
    """
    for axis, value, lo, hi in boundary_lines(da, db):
        if axis == "x":
            da_m, db_m = a[1] - value, b[1] - value
            if da_m * db_m >= 0:
                continue
            t = da_m / (da_m - db_m)
            x, z = value, a[3] + (b[3] - a[3]) * t
            if lo - 1e-6 <= z <= hi + 1e-6:
                return axis, value, a[0] + (b[0] - a[0]) * t, x, z
        else:
            da_m, db_m = a[3] - value, b[3] - value
            if da_m * db_m >= 0:
                continue
            t = da_m / (da_m - db_m)
            x, z = a[1] + (b[1] - a[1]) * t, value
            if lo - 1e-6 <= x <= hi + 1e-6:
                return axis, value, a[0] + (b[0] - a[0]) * t, x, z
    raise ValueError(f"no shared boundary crossing between {da} and {db}")


def envelope_offset(x: float, z: float) -> float:
    return min(x - CITY_MIN_X, CITY_MAX_X - x, z - CITY_MIN_Z, CITY_MAX_Z - z)


# ---------------------------------------------------------------------------
# Chunk dispositions
# ---------------------------------------------------------------------------


def disposition_rows(graph: Graph, baseline: Baseline) -> list[dict]:
    """One label per 128 m chunk, derived from measured as-built + graph data."""
    rules = graph.schema.get("chunk_disposition_rules", {})
    hero_min = graph.schema.get("hero_envelope", {}).get("min", [-128.0, -128.0])
    hero_max = graph.schema.get("hero_envelope", {}).get("max", [128.0, 128.0])
    new_corridor_min = float(rules.get("new_corridor_min_m", 24.0))
    offset_band = [float(v) for v in rules.get("realign_band_m", [4.0, 12.0])]
    realign_min = float(rules.get("realign_min_m", 40.0))
    no_land_m2 = float(rules.get("no_buildable_land_m2", 512.0))

    frontage = {tuple(row["chunk"]): row for row in baseline.fixture.get("frontage", [])}
    rows = []
    for chunk in sorted(baseline.metamap["chunks"], key=lambda row: (row["coord"]["cz"], row["coord"]["cx"])):
        cx, cz = chunk["coord"]["cx"], chunk["coord"]["cz"]
        x0, z0 = cx * CHUNK_M, cz * CHUNK_M
        x1, z1 = x0 + CHUNK_M, z0 + CHUNK_M
        district = chunk["district"]
        hero = x0 >= hero_min[0] and x1 <= hero_max[0] and z0 >= hero_min[1] and z1 <= hero_max[1]
        front = frontage.get((cx, cz))
        eligible = float(front["eligible_m2"]) if front else None
        excluded = float(front["excluded_m2"]) if front else None

        new_m = 0.0
        realign_m = 0.0
        for edge in graph.edges:
            for a, b in zip(edge["samples"], edge["samples"][1:]):
                if not (x0 <= a[1] < x1 and z0 <= a[3] < z1):
                    continue
                length = math.hypot(b[1] - a[1], b[3] - a[3])
                hit = baseline.sample(a[1], a[3], "deck" if edge["layer"] == "bridge" else "street")
                if hit["dist"] is None or hit["dist"] > offset_band[1]:
                    new_m += length
                elif hit["dist"] > offset_band[0]:
                    realign_m += length

        waterfront = chunk["building_lots"] == 0 and not hero
        if waterfront:
            disposition = "public_open_space"
            reason = (
                "v0.2.5 waterfront/park reservation: chunk has 0 building lots and keeps its "
                "quay, pier or plaza instead of massing"
            )
        elif eligible is not None and eligible <= no_land_m2:
            disposition = "excluded"
            reason = f"eligible buildable land {eligible:.0f} m² ≤ {no_land_m2:.0f} m²: infrastructure or water dominates"
        elif new_m >= new_corridor_min:
            disposition = "reworked"
            reason = (
                f"{new_m:.0f} m of the v0.2.6 trunk has no as-built lane within {offset_band[1]:.0f} m: "
                "a new corridor is cut here"
            )
        elif realign_m >= realign_min:
            disposition = "reworked"
            reason = (
                f"{realign_m:.0f} m of trunk departs the as-built centreline by "
                f"{offset_band[0]:.0f}–{offset_band[1]:.0f} m: existing kerbs are re-cut"
            )
        else:
            disposition = "retained"
            reason = "as-built centreline kept; only width, kerb and sidewalk proposals change"

        rows.append(
            {
                "chunk": [cx, cz],
                "bounds_x_m": [r2(x0), r2(x1)],
                "bounds_z_m": [r2(z0), r2(z1)],
                "district": district,
                "disposition": disposition,
                "reason": reason,
                "evidence": {
                    "lane_count": chunk["lane_count"],
                    "building_lots": chunk["building_lots"],
                    "eligible_m2": None if eligible is None else r2(eligible),
                    "excluded_m2": None if excluded is None else r2(excluded),
                    "hero": hero,
                    "waterfront": waterfront,
                    "new_corridor_m": r2(new_m),
                    "realigned_m": r2(realign_m),
                },
            }
        )
    return rows


# ---------------------------------------------------------------------------
# Contract validation
# ---------------------------------------------------------------------------


def issue(severity: str, code: str, message: str, where: str = "") -> dict:
    return {"severity": severity, "code": code, "message": message, "where": where}


def validate_plan(schema: dict, spines: dict, ports: dict, as_built: dict,
                  baseline: Baseline, graph: Graph) -> list[dict]:
    """Every W0 contract check.  Errors block the handoff; warnings are the
    explicit open-item list the district agents must read."""
    problems: list[dict] = []
    enums = schema.get("enums", {})
    patterns = schema.get("id_patterns", {})
    tolerances = schema.get("tolerances", {})
    required_edges = schema.get("design_controls", [])

    # 1. Document versions.
    for name, doc in (("spines", spines), ("ports", ports), ("as_built", as_built), ("schema", schema)):
        if doc.get("schema_version") != schema.get("schema_version"):
            problems.append(
                issue("error", "schema.version", f"{name}.json schema_version is not {schema.get('schema_version')}", name)
            )

    # 2. Design-control coverage and geometry round trip.
    svg_controls = load_design_controls(DESIGN_SVG_PATH)
    spine_controls = {edge.get("design_control") for edge in spines.get("edges", [])}
    for control in required_edges:
        if control not in spine_controls:
            problems.append(
                issue("error", "graph.design_control_missing", f"design control {control} has no candidate alignment", "spines.edges")
            )
    for edge in spines.get("edges", []):
        for field in ("id", "design_control", "provenance", "owner", "districts", "mode", "usage",
                      "surface", "layer", "traversal", "width_m", "clear_width_m", "thickness_m",
                      "sidewalks", "path_d", "socket_from", "socket_to", "elevation", "status"):
            if field not in edge:
                problems.append(issue("error", "schema.missing_field", f"edge missing '{field}'", edge.get("id", "?")))
        pattern = patterns.get("edge")
        if pattern and not re.match(pattern, edge.get("id", "")):
            problems.append(issue("error", "schema.id_pattern", f"edge id {edge.get('id')!r} breaks {pattern}", edge.get("id", "?")))
        for field in ("mode", "usage", "surface", "layer", "provenance", "status"):
            allowed = enums.get(field, [])
            if allowed and edge.get(field) not in allowed:
                problems.append(
                    issue("error", "schema.enum", f"edge {field}={edge.get(field)!r} not in {allowed}", edge.get("id", "?"))
                )
        for mode in edge.get("traversal", []):
            if mode not in enums.get("traversal", []):
                problems.append(issue("error", "schema.enum", f"traversal {mode!r} not allowed", edge.get("id", "?")))
        if edge.get("design_control") in svg_controls:
            source = svg_controls[edge["design_control"]]
            if edge.get("path_sha256") and edge["path_sha256"] != source["sha256"]:
                problems.append(
                    issue("error", "graph.path_mismatch",
                          f"{edge['id']} path_d no longer matches SVG control {edge['design_control']}",
                          edge["id"])
                )
            start = parse_path(edge["path_d"])[0][0]
            if math.dist(start, source["start"]) > tolerances.get("endpoint_snap_m", 24.0):
                problems.append(
                    issue("warning", "graph.control_adjusted",
                          f"{edge['id']} start is {math.dist(start, source['start']):.1f} m from the drawing",
                          edge["id"])
                )
            if not edge.get("adjustments") and edge["path_sha256"] != source["sha256"]:
                problems.append(
                    issue("warning", "graph.control_adjusted",
                          f"{edge['id']} path is an adjusted control without an adjustment record",
                          edge["id"])
                )

    # 3. Stable ids, duplicate detection.
    seen: set[str] = set()
    for collection in ("edges", "nodes", "crossings"):
        seen.clear()
        for row in spines.get(collection, []):
            rid = row.get("id", "")
            if rid in seen:
                problems.append(issue("error", "schema.duplicate_id", f"duplicate {collection} id {rid}", rid))
            seen.add(rid)

    # 4. Endpoint sockets.
    node_ids = {row["id"] for row in spines.get("nodes", [])}
    port_ids = {row["id"] for row in ports.get("ports", [])}
    for edge in graph.edges:
        for which, ref in (("from", edge.get("socket_from")), ("to", edge.get("socket_to"))):
            if ref is None:
                continue  # already reported as a missing field
            kind = ref["kind"]
            if kind == "gateway" and ref["id"] not in port_ids:
                problems.append(issue("error", "ports.gateway_missing", f"{edge['id']} references undeclared gateway {ref['id']}", edge["id"]))
            elif kind != "gateway" and ref["id"] not in node_ids:
                problems.append(issue("error", "graph.endpoint_socket_missing", f"{edge['id']} references unknown node {ref['id']}", edge["id"]))
            elif kind != "gateway":
                node = graph.nodes[ref["id"]]
                sample = edge["samples"][0] if which == "from" else edge["samples"][-1]
                gap = math.dist((sample[1], sample[3]), (node["pos"][0], node["pos"][2]))
                if gap > tolerances.get("endpoint_snap_m", 24.0):
                    problems.append(
                        issue("error", "graph.endpoint_far",
                              f"{edge['id']} {which} end is {gap:.1f} m from {ref['id']}", edge["id"])
                    )
                elif gap > 0.5:
                    problems.append(
                        issue("warning", "graph.endpoint_snap",
                              f"{edge['id']} {which} end snaps {gap:.1f} m to {ref['id']}", edge["id"])
                    )

    # 5. Grade, radius and clear width proposals.
    max_grade = float(tolerances.get("max_grade_pct", 12.0))
    grade_exceptions = {row["edge"]: row for row in spines.get("grade_exceptions", [])}
    radius_exceptions = {row["edge"]: row for row in spines.get("radius_exceptions", [])}
    for edge in graph.edges:
        if edge.get("provenance") == "w0_supplemental":
            for field in ("reason", "approval_required"):
                if not edge.get(field):
                    problems.append(
                        issue("error", "graph.supplemental_unapproved",
                              f"{edge['id']} is a W0 supplement and needs '{field}'", edge["id"])
                    )
        limit = float(edge.get("grade_limit_pct", max_grade))
        measured = abs(edge["grade_pct"]["max_abs"])
        if measured > limit:
            row = grade_exceptions.get(edge["id"])
            if row and abs(float(row.get("measured_pct", -1)) - measured) <= 0.5:
                problems.append(
                    issue("warning", "graph.grade_exception",
                          f"{edge['id']} peaks at {measured:.1f}% over the {limit:.1f}% limit: {row.get('disposition')}",
                          edge["id"])
                )
            else:
                problems.append(
                    issue("error", "graph.grade_exceeded",
                          f"{edge['id']} peaks at {measured:.1f}% over the {limit:.1f}% limit; declare a grade_exceptions row",
                          edge["id"])
                )
        min_radius = tolerances.get("min_radius_m", {}).get(edge["mode"])
        if min_radius and edge.get("min_radius_m") is not None and edge["min_radius_m"] < float(min_radius):
            row = radius_exceptions.get(edge["id"])
            if row and abs(float(row.get("measured_m", -1)) - edge["min_radius_m"]) <= 0.5:
                problems.append(
                    issue("warning", "graph.radius_exception",
                          f"{edge['id']} turns at {edge['min_radius_m']:.1f} m: {row.get('disposition')}",
                          edge["id"])
                )
            else:
                problems.append(
                    issue("error", "graph.radius_below",
                          f"{edge['id']} turns at {edge['min_radius_m']:.1f} m, below {min_radius} m for {edge['mode']}",
                          edge["id"])
                )
        min_clear = tolerances.get("min_clear_width_m", {}).get(edge["mode"])
        if min_clear and edge["clear_width_m"] < float(min_clear):
            problems.append(
                issue("error", "graph.clear_width",
                      f"{edge['id']} clear width {edge['clear_width_m']:.1f} m < {min_clear} m",
                      edge["id"])
            )
        if edge["elevation"].get("basis") in ("pending_survey",):
            problems.append(
                issue("warning", "graph.unverified_grade",
                      f"{edge['id']} elevation is pending survey", edge["id"])
            )

    # 6. Junction contract: every pair of meeting edges is either permitted or
    #    explicitly refused, and no node silently joins two levels.
    for node in spines.get("nodes", []):
        for field in ("id", "kind", "pos", "edges", "permitted_turns", "no_turn"):
            if field not in node:
                problems.append(issue("error", "schema.missing_field", f"node missing '{field}'", node.get("id", "?")))
        members = [graph.by_id.get(edge_id) for edge_id in node["edges"]]
        if any(member is None for member in members):
            problems.append(issue("error", "junctions.unknown_edge", f"{node['id']} lists an unknown edge", node["id"]))
            continue
        for a in members:
            for b in members:
                if a["id"] >= b["id"]:
                    continue
                declared = any(
                    {turn["from"], turn["to"]} == {a["id"], b["id"]}
                    for turn in node["permitted_turns"]
                )
                refused = any(
                    {row["from"], row["to"]} == {a["id"], b["id"]}
                    for row in node.get("no_turn", [])
                )
                if declared == refused:
                    problems.append(
                        issue("error", "junctions.turn_undeclared",
                              f"{node['id']}: {a['id']} / {b['id']} must be either permitted or explicitly refused",
                              node["id"])
                    )
        # Geometric elevation conflict at the node itself.
        levels = []
        for member in members:
            station, dist, y = graph.project_xz(member, node["pos"][0], node["pos"][2])
            levels.append((member["id"], y, dist))
        for a, ya, da in levels:
            for b, yb, db in levels:
                if a >= b:
                    continue
                if da <= tolerances.get("endpoint_snap_m", 24.0) and db <= tolerances.get("endpoint_snap_m", 24.0):
                    if abs(ya - yb) > 2.0:
                        tie = any(
                            turn.get("mode") in ("stairs", "ramp", "intersection")
                            for turn in node["permitted_turns"]
                            if {turn["from"], turn["to"]} == {a, b}
                        )
                        if not tie:
                            problems.append(
                                issue("error", "junctions.elevation_conflict",
                                      f"{node['id']} joins {a} and {b} across {abs(ya - yb):.1f} m without stairs/ramp",
                                      node["id"])
                            )

    # 7. Ports: boundary, tangent, elevation, pedestrian coverage.
    boundary_cache: dict[tuple[str, str], list[tuple[str, float, float, float]]] = {}
    for port in ports.get("ports", []):
        if port["kind"] == "city_gateway":
            if port.get("envelope_offset_m", 0.0) > tolerances.get("gateway_offset_m", 40.0):
                problems.append(
                    issue("error", "ports.gateway_far",
                          f"{port['id']} is {port['envelope_offset_m']:.1f} m inside the envelope", port["id"])
                )
            continue
        pair = tuple(sorted(port["between"]))
        if pair not in boundary_cache:
            boundary_cache[pair] = boundary_lines(pair[0], pair[1])
        axis, value = port["boundary_axis"], port["boundary_m"]
        matching = [row for row in boundary_cache[pair] if row[0] == axis and abs(row[1] - value) < 1e-6]
        if not matching:
            problems.append(
                issue("error", "ports.not_on_boundary",
                      f"{port['id']} names {axis}={value} which is not shared by {pair[0]}/{pair[1]}",
                      port["id"])
            )
            continue
        _, _, span_lo, span_hi = matching[0]
        along = port["pos"][2] if axis == "x" else port["pos"][0]
        if not (span_lo - 0.01 <= along <= span_hi + 0.01):
            problems.append(
                issue("error", "ports.not_on_boundary",
                      f"{port['id']} sits outside the {pair[0]}/{pair[1]} shared span at {along:.1f} m",
                      port["id"])
            )
        coordinate = port["pos"][0] if axis == "x" else port["pos"][2]
        if abs(coordinate - value) > tolerances.get("port_position_m", 0.15):
            problems.append(
                issue("error", "ports.not_on_boundary",
                      f"{port['id']} sits {abs(coordinate - value):.2f} m off the {pair[0]}/{pair[1]} boundary",
                      port["id"])
            )
        # Independent probe: half a metre either side must land in the two
        # districts the port claims, so a swapped pair cannot pass.
        normal = (1.0, 0.0) if axis == "x" else (0.0, 1.0)
        probes = {
            Baseline.district_at(port["pos"][0] + normal[0] * 0.5, port["pos"][2] + normal[1] * 0.5),
            Baseline.district_at(port["pos"][0] - normal[0] * 0.5, port["pos"][2] - normal[1] * 0.5),
        }
        if probes != set(pair):
            problems.append(
                issue("error", "ports.not_on_boundary",
                      f"{port['id']} probes {sorted(str(v) for v in probes)} instead of {list(pair)}",
                      port["id"])
            )
        edge = graph.by_id.get(port["edge"])
        if edge is None:
            problems.append(issue("error", "ports.unknown_edge", f"{port['id']} references unknown edge", port["id"]))
            continue
        station_y = graph.sample_at_station(edge, port["station_m"])[2]
        if abs(station_y - port["pos"][1]) > tolerances.get("port_elevation_m", 0.25):
            problems.append(
                issue("error", "ports.elevation_mismatch",
                      f"{port['id']} elevation {port['pos'][1]:.2f} m disagrees with the edge profile {station_y:.2f} m",
                      port["id"])
            )
        tangent = graph.tangent_at(edge, port["station_m"])
        dot = max(-1.0, min(1.0, tangent[0] * port["tangent_xz"][0] + tangent[1] * port["tangent_xz"][1]))
        angle = math.degrees(math.acos(abs(dot)))
        if angle > tolerances.get("port_tangent_deg", 4.0):
            problems.append(
                issue("error", "ports.tangent_mismatch",
                      f"{port['id']} tangent is {angle:.1f}° off the edge", port["id"])
            )

    for pair in ports.get("pairs", []):
        if pair["pedestrian"] is False:
            problems.append(
                issue("error", "ports.pair_missing_pedestrian",
                      f"{pair['pair']} has no public pedestrian port; every neighbouring district pair needs one",
                      pair["pair"])
            )
        if not pair["alternate"]:
            problems.append(
                issue("warning", "ports.no_alternate",
                      f"{pair['pair']} has a single port and no alternate access", pair["pair"])
            )

    # 8. Crossings: stacked surfaces, swept-envelope clearances, no implicit turns.
    crossings = graph.crossings()
    if not crossings:
        problems.append(issue("error", "crossings.missing", "the plan must section at least one stacked crossing", "spines.crossings"))
    for crossing in crossings:
        if len(crossing["supports"]) < 2:
            problems.append(issue("error", "crossings.supports", f"{crossing['id']} needs at least two surfaces", crossing["id"]))
        surface_ids = [row["surface_id"] for row in crossing["supports"]]
        if len(set(surface_ids)) != len(surface_ids):
            problems.append(issue("error", "crossings.surface_ids", f"{crossing['id']} repeats a surface id", crossing["id"]))
        for clearance in crossing["clearances"]:
            if clearance["clearance_m"] < clearance["required_m"]:
                problems.append(
                    issue("error", "crossings.clearance_low",
                          f"{crossing['id']} leaves {clearance['clearance_m']:.2f} m between "
                          f"{clearance['between'][0]} and {clearance['between'][1]}, below {clearance['required_m']:.1f} m",
                          crossing["id"])
                )
        for support in crossing["supports"]:
            edge = graph.by_id[support["edge"]]
            if support["offset_m"] > edge["width_m"] / 2.0:
                problems.append(
                    issue("warning", "crossings.offset_outside",
                          f"{crossing['id']}: {support['edge']} is {support['offset_m']:.1f} m off the crossing point, "
                          f"outside its {edge['width_m']:.1f} m half-width",
                          crossing["id"])
                )
        if crossing["connections"]:
            problems.append(
                issue("error", "crossings.implicit_turn",
                      f"{crossing['id']} must not join levels; connections belong on stairs, ramps or junctions",
                      crossing["id"])
            )
        for node in spines.get("nodes", []):
            gap = math.dist(node["pos"][:2] + [0], [crossing["pos_xz_m"][0], crossing["pos_xz_m"][1], 0])
            if gap < 20.0:
                problems.append(
                    issue("error", "crossings.node_too_close",
                          f"{node['id']} sits {gap:.1f} m from stacked crossing {crossing['id']}",
                          crossing["id"])
                )

    # 9. Structures and clear volumes stay apart.
    for support in spines.get("structures", []):
        if support["kind"] not in enums.get("structure_kind", []):
            problems.append(issue("error", "schema.enum", f"structure kind {support['kind']!r} not allowed", support["id"]))
        half = max(support["size"][0], support["size"][2]) / 2.0
        for volume in spines.get("clear_volumes", []):
            edge = graph.by_id.get(volume["edge"])
            if edge is None:
                continue
            station, dist, _ = graph.project_xz(edge, support["pos"][0], support["pos"][2])
            inside = float(volume["from_station_m"]) - half <= station <= float(volume["to_station_m"]) + half
            if inside and dist < float(volume["width_m"]) / 2.0 + half:
                problems.append(
                    issue("error", "structure.in_clear_volume",
                          f"{support['id']} stands {dist:.1f} m from {edge['id']} inside {volume['id']}",
                          support["id"])
                )

    # 10. Chunk dispositions: every chunk exactly once, districts agree, seam kept.
    chunk_rows = disposition_rows(graph, baseline)
    seen_chunks = Counter(tuple(row["chunk"]) for row in chunk_rows)
    for chunk, count in sorted(seen_chunks.items()):
        if count != 1:
            problems.append(issue("error", "chunks.duplicate", f"chunk {list(chunk)} labelled {count} times", str(chunk)))
    if len(chunk_rows) != len(baseline.metamap["chunks"]):
        problems.append(issue("error", "chunks.coverage", f"{len(chunk_rows)} dispositions for {len(baseline.metamap['chunks'])} chunks", "as_built.chunks"))
    for row in chunk_rows:
        if row["disposition"] not in enums.get("disposition", []):
            problems.append(issue("error", "schema.enum", f"disposition {row['disposition']!r} not allowed", str(row["chunk"])))
        if not row["reason"]:
            problems.append(issue("error", "chunks.reason_missing", f"chunk {row['chunk']} has no reason", str(row["chunk"])))
        chunk = next(c for c in baseline.metamap["chunks"] if c["coord"]["cx"] == row["chunk"][0] and c["coord"]["cz"] == row["chunk"][1])
        if chunk["district"] != row["district"]:
            problems.append(issue("error", "chunks.district_mismatch", f"chunk {row['chunk']} district drift", str(row["chunk"])))
    # The committed baseline document must obey the same record contract, not
    # only the freshly derived copy (otherwise a hand edit could slip through).
    for row in as_built.get("chunks", []):
        if row.get("disposition") not in enums.get("disposition", []):
            problems.append(
                issue("error", "schema.enum",
                      f"as_built chunk {row.get('chunk')} disposition {row.get('disposition')!r} not allowed",
                      str(row.get("chunk")))
            )
        if not row.get("reason"):
            problems.append(
                issue("error", "chunks.reason_missing", f"as_built chunk {row.get('chunk')} has no reason",
                      str(row.get("chunk")))
            )
    seam = spines.get("hero_seam", {})
    if tuple(seam.get("chunk", [])) != tuple(schema.get("hero_seam", {}).get("chunk", [])):
        problems.append(issue("error", "chunks.seam_missing", "the signed hero seam chunk is not declared", "spines.hero_seam"))
    if as_built.get("chunks") != chunk_rows:
        problems.append(issue("error", "baseline.stale", "as_built.json chunks differ from a fresh derivation; run tools/build_plan_v026.py", "as_built"))
    if as_built.get("inputs", {}).get("metamap", {}).get("sha256") != sha256_file(METAMAP_PATH):
        problems.append(issue("error", "baseline.stale", "metamap.json changed since as_built.json was generated", "as_built.inputs"))

    # 11. Ports document freshness.
    if ports.get("graph_digest") != digest_of(spines):
        problems.append(issue("error", "baseline.stale", "ports.json graph_digest does not match spines.json", "ports.graph_digest"))

    # 12. Reference protocol (blocked rather than faked).
    protocol = spines.get("reference_protocol", {})
    required_refs = schema.get("reference_protocol", {}).get("required", [])
    if protocol.get("status") != "recorded":
        missing = [row["path"] for row in required_refs if not (ROOT / row["path"]).exists()]
        problems.append(
            issue("warning", "reference.blocked",
                  f"reference review is {protocol.get('status', 'unset')}; missing: {', '.join(missing) or 'none'}; "
                  "no visual sign-off is claimed",
                  "spines.reference_protocol")
        )

    # 13. Declared open items are surfaced, never silently dropped.
    for row in spines.get("open_items", []):
        problems.append(issue("warning", "plan.open_item", f"{row['id']}: {row['detail']}", row["id"]))

    # 14. Sample fixture parses and uses the same record shapes.
    if SAMPLE_FIXTURE_PATH.exists():
        fixture = load_json(SAMPLE_FIXTURE_PATH)
        for section in ("edge", "stair_edge", "deck_edge", "port", "crossing", "chunk", "structure", "clear_volume"):
            if section not in fixture:
                problems.append(issue("error", "fixture.missing_section", f"sample fixture lacks '{section}'", "sample_fixture"))
        if fixture.get("schema_version") != schema.get("schema_version"):
            problems.append(issue("error", "fixture.version", "sample fixture schema_version differs", "sample_fixture"))

    return problems


def load_design_controls(path: Path) -> dict:
    """Read the framework drawing's identified design controls."""
    text = Path(path).read_text(encoding="utf-8")
    controls = {}
    for match in re.finditer(r'<path id="([^"]+)"[^>]*d="([^"]+)"', text):
        control, d = match.group(1), match.group(2)
        subpaths = parse_path(d)
        if not subpaths:
            continue
        controls[control] = {
            "svg_id": control,
            "path_d": d,
            "sha256": hashlib.sha256(d.encode("utf-8")).hexdigest()[:16],
            "start": subpaths[0][0],
            "end": subpaths[0][-1],
            "length_m": r2(path_length(subpaths[0])),
        }
    return controls


# ---------------------------------------------------------------------------
# Canonical documents
# ---------------------------------------------------------------------------


def build_documents(plan_dir: Path = PLAN_DIR) -> tuple[dict, dict, dict, dict, Graph, Baseline]:
    schema = load_json(plan_dir / "schema.json")
    spines = load_json(plan_dir / "spines.json")
    baseline = Baseline()
    graph = Graph(schema, spines, baseline)
    as_built = as_built_document(graph, baseline, plan_dir)
    ports = graph.derive_ports()
    return schema, spines, ports, as_built, graph, baseline


def as_built_document(graph: Graph, baseline: Baseline, plan_dir: Path = PLAN_DIR) -> dict:
    chunks = disposition_rows(graph, baseline)
    counts = Counter(row["disposition"] for row in chunks)
    frontage = {tuple(row["chunk"]): row for row in baseline.fixture.get("frontage", [])}
    eligible_total = sum(float(row.get("eligible_m2", 0.0)) for row in frontage.values())
    excluded_total = sum(float(row.get("excluded_m2", 0.0)) for row in frontage.values())
    fixture = baseline.fixture
    raw_seam = baseline.lots.get("seam_chunk") or fixture.get("seam_chunk")
    seam = [raw_seam["cx"], raw_seam["cz"]] if isinstance(raw_seam, dict) else (raw_seam or graph.spines.get("hero_seam", {}).get("chunk"))
    trial = graph.spines.get("trial_chunk", {}).get("chunk") if isinstance(graph.spines.get("trial_chunk"), dict) else graph.spines.get("trial_chunk")
    hero_chunks = sorted((row["cx"], row["cz"]) for row in baseline.lots.get("hero_chunks", []))
    waterfront = sorted(
        [row["chunk"] for row in chunks if row["disposition"] == "public_open_space"]
    )
    doc = {
        "schema_version": 1,
        "generated_by": "v0.2.6 W0: tools/build_plan_v026.py",
        "graph_digest": digest_of(graph.spines),
        "inputs": {
            "metamap": {"path": rel(METAMAP_PATH), "sha256": sha256_file(METAMAP_PATH)},
            "building_lots": {"path": rel(LOTS_PATH), "sha256": sha256_file(LOTS_PATH)},
            "world_fixture": {"path": rel(FIXTURE_PATH), "sha256": sha256_file(FIXTURE_PATH)},
            "editor_overrides": {
                "path": rel(OVERRIDES_PATH),
                "sha256": sha256_file(OVERRIDES_PATH),
            },
            "design_controls": {"path": rel(DESIGN_SVG_PATH), "sha256": sha256_file(DESIGN_SVG_PATH)},
        },
        "envelope": {
            "min": [CITY_MIN_X, -8.0, CITY_MIN_Z],
            "max": [CITY_MAX_X, 320.0, CITY_MAX_Z],
            "chunk_size_m": CHUNK_M,
            "chunks_x": 10,
            "chunks_z": 6,
        },
        "hero": {
            "envelope_min": [-128.0, 0.0, -128.0],
            "envelope_max": [128.0, 20.0, 128.0],
            "chunks": [list(row) for row in hero_chunks],
            "seam_chunk": list(seam),
            "trial_chunk": list(trial) if trial else None,
            "playable_bounds": {
                "min": baseline.metamap["hero_envelope"]["playable_bounds_min"],
                "max": baseline.metamap["hero_envelope"]["playable_bounds_max"],
            },
        },
        "imports": {
            "centerlines": baseline.centerline_stats(),
            "signals": {
                "intersections": len(baseline.metamap["intersections"]),
                "signalised": sum(1 for row in baseline.metamap["intersections"] if row["has_traffic_light"]),
            },
            "tram": {
                "lanes": len(baseline.tram_rows()),
                "length_m": r2(sum(row["length_m"] for row in baseline.tram_rows())),
                "stops": [
                    {"id": row["id"], "pos": [r2(v) for v in row["pos"]], "lane_id": row["lane_id"]}
                    for row in sorted(fixture.get("stops", []), key=lambda row: row["id"])
                ],
            },
            "parking": {
                "metamap_spawns": len(baseline.metamap["parked_vehicles"]),
                "compiled_slots": len(fixture.get("parking", [])),
            },
            "parcels": baseline.lot_rows(),
            "doors": baseline.door_rows(),
            "exclusions": {
                "chunks": sum(1 for row in baseline.exclusion_rows() if row["excluded_m2"] > 0),
                "excluded_m2": r2(excluded_total),
                "eligible_m2": r2(eligible_total),
                "instances": baseline.exclusion_rows(),
            },
            "waterfront": {"chunks": waterfront, "count": len(waterfront)},
            "editor_overrides": {
                "ops": len((baseline.overrides or {}).get("ops", [])),
                "base_layout_revision": (baseline.overrides or {}).get("base_layout_revision"),
            },
        },
        "chunks": chunks,
        "dispositions": {
            "retained": counts.get("retained", 0),
            "reworked": counts.get("reworked", 0),
            "public_open_space": counts.get("public_open_space", 0),
            "excluded": counts.get("excluded", 0),
        },
        "graph_stats": {
            "edges": len(graph.edges),
            "length_m": r2(sum(edge["length_m"] for edge in graph.edges)),
            "by_mode": dict(sorted(Counter(edge["mode"] for edge in graph.edges).items())),
            "edges_pending_survey": sorted(
                edge["id"] for edge in graph.edges if edge["elevation"].get("basis") in ("pending_survey",)
            ),
            "low_as_built_support": sorted(
                edge["id"] for edge in graph.edges if edge["as_built_support_pct"] < 50.0
            ),
        },
    }
    return with_digest(doc)


def rel(path: Path) -> str:
    try:
        return str(Path(path).resolve().relative_to(ROOT))
    except ValueError:
        return str(path)


# ---------------------------------------------------------------------------
# SVG helpers
# ---------------------------------------------------------------------------


def svg_escape(text: str) -> str:
    return (
        str(text)
        .replace("&", "&amp;")
        .replace("<", "&lt;")
        .replace(">", "&gt;")
        .replace('"', "&quot;")
    )


