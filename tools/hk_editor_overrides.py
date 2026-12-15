#!/usr/bin/env python3
"""Validate `assets/maps/hk_downtown/editor_overrides.json` (v0.2.4 W0-2 schema v1).

The in-game editor (workstream E) writes a canonical patch of resolved edits on
top of the generated city. The Rust types in `crates/GTCSA/src/editor/mod.rs`
are authoritative; this module duplicates only the *checks* both consumers need
before the generators read the patch, so a bad patch fails in CI instead of
half-applying to `building_lots.json` / `metamap.json`.

Rules enforced here (see roadmap v0.2.4 section 1, W0-2/W0-4):

* top-level `schema_version` is 1 and `base_layout_revision` matches the
  generated documents it was authored against;
* `ops` are unique and sorted by `id` (byte order), so saving is deterministic
  and two saves of the same world are identical;
* every `op` / `kind` is known, and every `archetype` resolves against the
  building-lot archetypes or the metamap parked-vehicle archetypes;
* every number is finite and quantised to the canonical 1e-4 precision, and
  every scale / length / radius is strictly positive;
* every `pos` and roadway `points` vertex stays inside the city envelope.

The layout revision is a digest of the two committed generated documents, not a
hand-maintained integer: any regeneration that changes the world invalidates the
patch, which is exactly the "wrong base revision" rejection W0-2 asks for. The
expected value is printed whenever the check fails and when the patch is absent,
so an author can stamp a fresh file without reading this module.

Both generators call :func:`check_file` from `--check`:

    python3 tools/build_hk_chunks.py --check
    python3 tools/build_hk_metamap.py --check
"""

from __future__ import annotations

import hashlib
import json
import math
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
DEFAULT_OVERRIDES = ROOT / "assets" / "maps" / "hk_downtown" / "editor_overrides.json"

SCHEMA_VERSION = 1
#: Canonical JSON precision: metres / radians rounded to 1e-4.
PRECISION_DIGITS = 4

KINDS = ("building", "walkway", "roadway", "parked_car", "cohort_anchor")
OPS = ("place", "move", "rotate", "scale", "delete")
TOP_LEVEL_KEYS = ("schema_version", "generated_by", "base_layout_revision", "ops")
OP_KEYS = (
    "id",
    "op",
    "kind",
    "archetype",
    "district",
    "pos",
    "yaw_rad",
    "scale",
    "length_m",
    "width_m",
    "class",
    "points",
    "cohort",
    "radius_m",
    "target",
)


# ---------------------------------------------------------------------------
# Canonical documents & layout revision
# ---------------------------------------------------------------------------


def canonical_text(value: object) -> str:
    """Stable JSON text used for digests and for cross-language golden files."""
    return json.dumps(value, sort_keys=True, separators=(",", ":"), ensure_ascii=False)


def layout_revision(metamap: dict, lots: dict | None) -> str:
    """Digest of the generated world a patch must declare as its base.

    `building_lots.json` carries the archetype palette and the parcels;
    `metamap.json` carries roads, parking slots and the city envelope. Both are
    committed, deterministic outputs, so hashing their canonical text makes the
    revision reproducible on every platform and invalidates the patch whenever
    the compiled world actually changes.
    """
    digest = hashlib.sha256()
    digest.update(b"gtcsa-layout-v1\n")
    digest.update(canonical_text(metamap).encode("utf-8"))
    digest.update(b"\n")
    digest.update(b"<absent>" if lots is None else canonical_text(lots).encode("utf-8"))
    return "layout-" + digest.hexdigest()[:16]


def _reject_constant(name: str) -> float:
    """`json` accepts bare NaN/Infinity by default; the schema never does."""
    raise ValueError(f"non-finite JSON literal {name}")


def load_json(path: Path) -> object:
    """Parse a patch file, rejecting NaN/Infinity and invalid UTF-8 JSON."""
    return json.loads(path.read_text(encoding="utf-8"), parse_constant=_reject_constant)


# ---------------------------------------------------------------------------
# Reference data from the generated documents
# ---------------------------------------------------------------------------


def _reference(metamap: dict, lots: dict | None) -> dict:
    bounds = metamap.get("city_bounds") or {}
    lot_archetypes = {
        entry["id"] for entry in (lots or {}).get("archetypes", []) if "id" in entry
    }
    vehicle_archetypes = set()
    for slot in metamap.get("parked_vehicles", []):
        vehicle_archetypes.update(slot.get("allowed_archetypes", []))
    return {
        "bounds": bounds,
        "lot_archetypes": lot_archetypes,
        "vehicle_archetypes": vehicle_archetypes,
        "lane_classes": {lane.get("class") for lane in metamap.get("lanes", [])},
        "districts": {chunk.get("district") for chunk in metamap.get("chunks", [])},
    }


def _finite(value: object) -> bool:
    return isinstance(value, (int, float)) and not isinstance(value, bool) and math.isfinite(value)


def _quantised(value: float) -> bool:
    return round(value, PRECISION_DIGITS) == value


class _Ctx:
    def __init__(self, metamap: dict, lots: dict | None):
        self.ref = _reference(metamap, lots)
        self.problems: list[str] = []

    def fail(self, where: str, message: str) -> None:
        self.problems.append(f"{where}: {message}")

    # -- primitives --------------------------------------------------------
    def number(self, where: str, field: str, value: object, *, positive: bool) -> None:
        if not _finite(value):
            self.fail(where, f"{field} is not a finite number")
            return
        if positive and value <= 0.0:
            self.fail(where, f"{field} must be positive (got {value})")
            return
        if not _quantised(float(value)):
            self.fail(where, f"{field}={value} is not rounded to 1e-{PRECISION_DIGITS}")

    def vec3(self, where: str, field: str, value: object, *, positive: bool) -> None:
        if not isinstance(value, list) or len(value) != 3:
            self.fail(where, f"{field} must be a 3-element array")
            return
        for axis, component in enumerate(value):
            self.number(where, f"{field}[{axis}]", component, positive=positive)

    def in_bounds(self, where: str, field: str, value: list) -> None:
        bounds = self.ref["bounds"]
        if not bounds or "min" not in bounds or "max" not in bounds:
            self.fail(where, "cannot check bounds: the metamap has no city_bounds")
            return
        if not all(_finite(component) for component in value):
            return  # already reported as non-finite
        lo, hi = bounds["min"], bounds["max"]
        for axis, value_axis in enumerate(value):
            if not (lo[axis] <= value_axis <= hi[axis]):
                self.fail(
                    where,
                    f"{field}[{axis}]={value_axis} is outside the city envelope "
                    f"[{lo[axis]}, {hi[axis]}]",
                )
                return


# ---------------------------------------------------------------------------
# Public validation
# ---------------------------------------------------------------------------


def validate(document: object, metamap: dict, lots: dict | None) -> list[str]:
    """Return a readable list of schema problems; empty means the patch is valid."""
    ctx = _Ctx(metamap, lots)
    if not isinstance(document, dict):
        return ["editor overrides: the document root must be a JSON object"]

    for key in sorted(document):
        if key not in TOP_LEVEL_KEYS:
            ctx.fail("editor overrides", f"unknown top-level key '{key}'")
    if document.get("schema_version") != SCHEMA_VERSION:
        ctx.fail(
            "editor overrides",
            f"schema_version must be {SCHEMA_VERSION} (got {document.get('schema_version')!r})",
        )
    expected_revision = layout_revision(metamap, lots)
    if document.get("base_layout_revision") != expected_revision:
        ctx.fail(
            "editor overrides",
            f"base_layout_revision {document.get('base_layout_revision')!r} does not match "
            f"the compiled layout {expected_revision!r}",
        )

    ops = document.get("ops")
    if not isinstance(ops, list):
        ctx.fail("editor overrides", "'ops' must be an array")
        return ctx.problems
    if not ops:
        ctx.fail("editor overrides", "'ops' must not be empty")

    seen: dict[str, int] = {}
    previous: str | None = None
    for index, op in enumerate(ops):
        if not isinstance(op, dict):
            ctx.fail(f"ops[{index}]", "each op must be a JSON object")
            continue
        op_id = op.get("id")
        where = f"ops[{index}]" if not isinstance(op_id, str) or not op_id else f"op '{op_id}'"
        if not isinstance(op_id, str) or not op_id:
            ctx.fail(where, "id must be a non-empty string")
        elif op_id != op_id.strip() or any(ch.isspace() for ch in op_id):
            ctx.fail(where, "id must not contain whitespace")
        else:
            if previous is not None and op_id < previous:
                ctx.fail(
                    where,
                    f"ops are not sorted by id: '{op_id}' follows '{previous}'",
                )
            previous = op_id if previous is None else max(previous, op_id)
            if op_id in seen:
                ctx.fail(where, f"duplicate id (also ops[{seen[op_id]}])")
            else:
                seen[op_id] = index
        _validate_op(ctx, where, op)
    return ctx.problems


def _validate_op(ctx: _Ctx, where: str, op: dict) -> None:
    for key in sorted(op):
        if key not in OP_KEYS:
            ctx.fail(where, f"unknown key '{key}'")

    verb = op.get("op")
    if verb not in OPS:
        ctx.fail(where, f"unknown op {verb!r} (expected one of {list(OPS)})")
    kind = op.get("kind")
    if kind not in KINDS:
        ctx.fail(where, f"unknown kind {kind!r} (expected one of {list(KINDS)})")
        return

    if "district" in op and op["district"] not in ctx.ref["districts"]:
        ctx.fail(where, f"unknown district {op['district']!r}")
    if "yaw_rad" in op:
        ctx.number(where, "yaw_rad", op["yaw_rad"], positive=False)
    if "scale" in op:
        ctx.vec3(where, "scale", op["scale"], positive=True)
    for field in ("length_m", "width_m", "radius_m"):
        if field in op:
            ctx.number(where, field, op[field], positive=True)

    # A tombstone keeps only identity: everything else was already deleted.
    if verb == "delete":
        return

    if "pos" in op:
        ctx.vec3(where, "pos", op["pos"], positive=False)
        if isinstance(op["pos"], list) and len(op["pos"]) == 3:
            ctx.in_bounds(where, "pos", op["pos"])
    elif kind != "roadway":
        ctx.fail(where, "a non-delete op needs a 'pos'")

    if kind == "building":
        _require_archetype(ctx, where, op, ctx.ref["lot_archetypes"], "building")
    elif kind == "parked_car":
        _require_archetype(ctx, where, op, ctx.ref["vehicle_archetypes"], "parked-vehicle")
    elif kind == "roadway":
        if op.get("class") not in ctx.ref["lane_classes"]:
            ctx.fail(where, f"unknown roadway class {op.get('class')!r}")
        points = op.get("points")
        if not isinstance(points, list) or len(points) < 2:
            ctx.fail(where, "'points' must list at least two centreline points")
            return
        for point_index, point in enumerate(points):
            ctx.vec3(where, f"points[{point_index}]", point, positive=False)
            if isinstance(point, list) and len(point) == 3:
                ctx.in_bounds(where, f"points[{point_index}]", point)
    elif kind == "cohort_anchor":
        cohort = op.get("cohort")
        if not isinstance(cohort, str) or not cohort:
            ctx.fail(where, "'cohort' must be a non-empty string")


def _require_archetype(ctx: _Ctx, where: str, op: dict, palette: set, label: str) -> None:
    if "archetype" not in op:
        ctx.fail(where, f"a {label} op needs an 'archetype'")
        return
    archetype = op["archetype"]
    if not palette:
        ctx.fail(where, f"cannot check archetype {archetype!r}: the {label} palette is empty")
    elif archetype not in palette:
        ctx.fail(where, f"unknown {label} archetype {archetype!r}")


def check_file(
    path: Path,
    metamap: dict,
    lots: dict | None,
    *,
    explicit: bool = False,
) -> tuple[list[str], str | None]:
    """Validate a patch path.

    Returns `(problems, notice)`:

    * `(problems, None)` — the patch is present and broken;
    * `([], "…")` — the patch is absent and the check passed with a notice
      (only when the caller did not pass an explicit path);
    * `([] , None)` — the patch is present and valid.

    A missing *explicit* path is a problem: the caller asked for a specific
    file, so silently skipping it would hide a typo in a regeneration command.
    """
    path = Path(path)
    label = path.relative_to(ROOT) if path.is_absolute() and ROOT in path.parents else path
    if not path.exists():
        if explicit:
            return ([f"{label}: explicit --overrides file is missing"], None)
        return ([], f"{label} is absent — no editor overrides to validate")
    try:
        document = load_json(path)
    except (OSError, ValueError) as exc:  # noqa: BLE001 - surface the parser message
        return ([f"{label}: cannot parse editor overrides: {exc}"], None)
    problems = validate(document, metamap, lots)
    return ([f"{label}: {problem}" for problem in problems], None)


def check_and_report(
    path: Path,
    metamap: dict,
    lots: dict | None,
    *,
    explicit: bool = False,
) -> bool:
    """Run :func:`check_file` and print its result; returns True when it passes."""
    problems, notice = check_file(path, metamap, lots, explicit=explicit)
    if notice is not None:
        print(f"[editor] {notice}")
    if problems:
        print(f"[editor] {len(problems)} editor-overrides problem(s):", file=sys.stderr)
        for problem in problems:
            print("  - " + problem, file=sys.stderr)
        return False
    if notice is None:
        print("[editor] editor_overrides.json OK")
    return True
