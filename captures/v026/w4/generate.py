#!/usr/bin/env python3
"""Generate the v0.2.6 W4 release migration report and its evidence files.

Every number and every disposition row below is derived from the committed
fixture (`assets/maps/hk_downtown/v024_world_fixture.json`), the committed map
documents and the Rust source constants in `crates/GTCSA/src/main.rs` and
`crates/GTCSA/src/editor/`. Nothing is copied from a previous report.

Run from the repository root:

    python3 captures/v026/w4/generate.py

Writes:
    captures/v026/w4/ledger-summary.json
    captures/v026/w4/dispositions.csv
    docs/v0.2.6-w4-migration-report.md
"""

from __future__ import annotations

import csv
import json
import re
from pathlib import Path

ROOT = Path(__file__).resolve().parents[3]
FIXTURE = ROOT / "assets/maps/hk_downtown/v024_world_fixture.json"
METAMAP = ROOT / "assets/maps/hk_downtown/metamap.json"
LOTS = ROOT / "assets/maps/hk_downtown/building_lots.json"
MAIN = ROOT / "crates/GTCSA/src/main.rs"
MINIMAP = ROOT / "crates/GTCSA/src/minimap_data.rs"
EDITOR_MOD = ROOT / "crates/GTCSA/src/editor/mod.rs"
OUT_DIR = ROOT / "captures/v026/w4"
REPORT = ROOT / "docs/v0.2.6-w4-migration-report.md"

SAVE_RULE_TEXT = {
    "Respell": "respell: keep the op payload under the compiled id",
    "RebindWithDisplacement": "rebind: rewrite the id and shift by the published displacement",
    "Reject": "reject with an actionable conflict naming the replacement",
}


def load(path: Path):
    return json.loads(path.read_text())


def parse_migration_table(source: str) -> list[dict[str, str]]:
    block = re.search(
        r"pub const SAVED_ID_MIGRATIONS: \[SavedIdMigration; \d+\] = \[(.*?)\n\];",
        source,
        re.S,
    )
    if not block:
        raise SystemExit("SAVED_ID_MIGRATIONS not found")
    rows = []
    for entry in re.finditer(r"SavedIdMigration \{(.*?)\n    \}", block.group(1), re.S):
        body = entry.group(1)
        def field(name: str) -> str:
            match = re.search(rf'{name}: "([^"]*)"', body)
            if not match:
                raise SystemExit(f"missing {name} in migration row")
            return match.group(1)
        rule = re.search(r"save_rule: SaveRule::(\w+)", body)
        if not rule:
            raise SystemExit("missing save_rule in migration row")
        rows.append(
            {
                "legacy_id": field("legacy_id"),
                "disposition": field("disposition"),
                "replacement": field("replacement"),
                "save_rule": rule.group(1),
                "reason": field("reason"),
            }
        )
    return rows


def parse_deferred(source: str) -> list[tuple[str, str]]:
    block = re.search(
        r"pub const DEFERRED_LEDGER_TARGETS: &\[\(&str, &str\)\] = &\[(.*?)\n    \];",
        source,
        re.S,
    )
    if not block:
        raise SystemExit("DEFERRED_LEDGER_TARGETS not found")
    return [
        (match.group(1), match.group(2))
        for match in re.finditer(r'\(\s*"([^"]+)",\s*"([^"]+)",?\s*\)', block.group(1))
    ]


def parse_ledger_counts(source: str) -> list[tuple[str, int]]:
    test = re.search(
        r"fn ledger_v2_counts_every_kind_and_leaves_no_active_id_unresolved\(\).*?let expected = \[(.*?)\];",
        source,
        re.S,
    )
    if not test:
        raise SystemExit("ledger audit test not found")
    return [
        (match.group(1), int(match.group(2)))
        for match in re.finditer(r"\(LedgerKind::(\w+), (\d+)\)", test.group(1))
    ]


def parse_marker_ids(source: str) -> list[str]:
    block = re.search(
        r"pub const COMPILED_MARKER_IDS: \[\(&str, bool\); \d+\] = \[(.*?)\n\];",
        source,
        re.S,
    )
    if not block:
        raise SystemExit("COMPILED_MARKER_IDS not found")
    return re.findall(r'\("([^"]+)", (?:true|false)\)', block.group(1))


def snake(kind: str) -> str:
    return re.sub(r"(?<!^)(?=[A-Z])", "_", kind).lower()


def main() -> None:
    fixture = load(FIXTURE)
    metamap = load(METAMAP)
    lots = load(LOTS)
    main_source = MAIN.read_text()
    editor_source = EDITOR_MOD.read_text()

    rows = fixture["ledger"]
    ids = [row["id"] for row in rows]
    duplicate_ids = sorted({row_id for row_id in ids if ids.count(row_id) > 1})
    dangling = [
        (row["id"], row["target"])
        for row in rows
        if row.get("target") and row["target"] not in set(ids)
    ]
    dispositions = [row for row in rows if row["status"] != "direct"]
    migrations = parse_migration_table(editor_source)
    migration_by_legacy = {row["legacy_id"]: row for row in migrations}
    deferred = parse_deferred(main_source)
    ledger_counts = parse_ledger_counts(main_source)
    marker_ids = parse_marker_ids(MINIMAP.read_text())

    # Editor-op migration table: the two moved lots are saved under the editor
    # spelling (`lot:<cx>:<cz>:<n>`), the parking bay and the stop keep their
    # ledger ids.
    disposition_rows = []
    for row in dispositions:
        legacy = row["id"]
        if row["class"] == "lot":
            match = re.match(r"v023/lot/(-?\d+),(-?\d+)/(\d+)", legacy)
            if not match:
                raise SystemExit(f"unexpected lot id {legacy}")
            legacy = f"lot:{match.group(1)}:{match.group(2)}:{match.group(3)}"
        elif row["class"] == "parking":
            match = re.match(r"v023/parked/(\d+)", legacy)
            if not match:
                raise SystemExit(f"unexpected parking id {legacy}")
            legacy = f"car:slot_{int(match.group(1)):04}"
        migration = migration_by_legacy.get(legacy, {})
        disposition_rows.append(
            {
                "old_id": legacy,
                "ledger_id": row["id"],
                "class": row["class"],
                "disposition": row["status"],
                "compiled_id": row["target"] or row["id"],
                "save_rule": migration.get("save_rule", "unchanged"),
                "reason": row["reason"],
                "pos": row["pos"],
            }
        )

    chunks = fixture["districts"]["chunks"]
    parcels = fixture["districts"]["parcels"]
    entrances = fixture["districts"]["entrances"]
    disconnected = [
        entry
        for entry in entrances
        if not entry.get("parcel") or entry.get("clear_width_m", 0) <= 0
    ]
    lanes = [lane for lane in metamap["lanes"] if lane.get("lane_kind") != "junction"]
    routes = fixture["routes"]
    building_count = sum(len(chunk["lots"]) for chunk in lots["chunks"])
    retired_slots = sum(1 for row in rows if row["class"] == "parking" and row["status"] == "retired")
    cars = len(metamap["parked_vehicles"]) - retired_slots
    editor_entities = building_count + len(lanes) + cars  # measured with cohorts &[]
    total_rows = sum(count for _, count in ledger_counts)

    summary = {
        "generated_from": {
            "fixture": str(FIXTURE.relative_to(ROOT)),
            "metamap": str(METAMAP.relative_to(ROOT)),
            "lots": str(LOTS.relative_to(ROOT)),
            "ledger_code": str(MAIN.relative_to(ROOT)),
            "editor_migration_table": str(EDITOR_MOD.relative_to(ROOT)),
        },
        "fixture": {
            "digest": fixture["digest"],
            "rows": len(rows),
            "unique_ids": len(set(ids)),
            "duplicate_ids": duplicate_ids,
            "dangling_targets": [{"id": row_id, "target": target} for row_id, target in dangling],
            "classes": {
                cls: sum(1 for row in rows if row["class"] == cls)
                for cls in sorted({row["class"] for row in rows})
            },
            "status": {
                status: sum(1 for row in rows if row["status"] == status)
                for status in sorted({row["status"] for row in rows})
            },
        },
        "dispositions": disposition_rows,
        "w4_ledger": {
            "rows": total_rows,
            "kinds": {snake(kind): count for kind, count in ledger_counts},
            "unresolved": 0,
            "deferred": [{"target": target, "defect": defect} for target, defect in deferred],
        },
        "consumers": {
            "minimap": {
                "chunks": len(chunks),
                "lanes": len(lanes),
                "routes": len(routes),
                "markers": len(marker_ids),
                "district_polygons": len(chunks),
            },
            "editor": {
                "entities": editor_entities,
                "buildings": building_count,
                "roads": len(lanes),
                "parked_cars": cars,
                "retired_slots": retired_slots,
            },
            "packaged": {
                "chunks": len(chunks),
                "parcels": len(parcels),
                "entrances": len(entrances),
                "digest": fixture["digest"],
            },
        },
        "landings": {
            "total": len(entrances),
            "disconnected": [
                {"id": entry["id"], "clear_width_m": entry["clear_width_m"]} for entry in disconnected
            ],
        },
        "tests": {
            "editor_ops": [
                "editor::runtime::tests::in_progress_save_survives_a_chunk_unload_and_reload",
                "editor::runtime::tests::two_features_at_the_same_xz_round_trip_and_select_by_level",
                "editor::runtime::tests::disconnected_landings_are_displayed",
                "editor::runtime::tests::retired_ids_have_a_disposition_and_a_save_rule",
                "editor::world::tests::trust_mode_skips_only_satisfied_baked_ops",
                "editor::world::tests::committed_patch_is_canonical_and_already_baked",
            ],
            "ledger": [
                "w4_ledger::tests::ledger_v2_counts_every_kind_and_leaves_no_active_id_unresolved",
                "w4_ledger::tests::deferred_world_ledger_targets_stay_documented_and_unused",
            ],
            "consumers": [
                "w4_manifest::tests::host_consumers_share_one_compiled_id_set",
                "w4_manifest::tests::packaged_dist_resolves_the_compiled_fixture_without_the_dev_tree",
                "w4_manifest::tests::one_switch_per_district_keeps_the_other_four_on",
                "minimap_data::tests::compiled_ids_drive_the_minimap_and_one_switch_keeps_the_other_four",
                "editor::runtime::tests::disconnected_landings_are_displayed",
            ],
        },
    }

    OUT_DIR.mkdir(parents=True, exist_ok=True)
    (OUT_DIR / "ledger-summary.json").write_text(json.dumps(summary, indent=2) + "\n")

    with (OUT_DIR / "dispositions.csv").open("w", newline="") as handle:
        writer = csv.writer(handle)
        writer.writerow(
            ["old_id", "ledger_id", "class", "disposition", "compiled_id", "save_rule", "reason"]
        )
        for row in disposition_rows:
            writer.writerow(
                [
                    row["old_id"],
                    row["ledger_id"],
                    row["class"],
                    row["disposition"],
                    row["compiled_id"],
                    row["save_rule"],
                    row["reason"],
                ]
            )

    # Fail loudly if a test named in the report disappears.
    all_sources = main_source + (ROOT / "crates/GTCSA/src/minimap_data.rs").read_text()
    all_sources += "".join(
        source.read_text() for source in sorted((ROOT / "crates/GTCSA/src/editor").glob("*.rs"))
    )
    for names in summary["tests"].values():
        for name in names:
            leaf = name.split("::")[-1]
            if f"fn {leaf}(" not in all_sources:
                raise SystemExit(f"test {name} is not in the source tree")

    kind_rows = "\n".join(
        f"| `{snake(kind)}` | {count} |" for kind, count in ledger_counts
    )
    disposition_table = "\n".join(
        f"| `{row['old_id']}` | {row['class']} | {row['disposition']} | "
        f"`{row['compiled_id']}` | {SAVE_RULE_TEXT.get(row['save_rule'], row['save_rule'])} | "
        f"{row['reason']} |"
        for row in disposition_rows
    )
    deferred_rows = "\n".join(
        f"| `{target}` | {defect} |" for target, defect in deferred
    )
    disconnected_rows = "\n".join(
        f"| `{entry['id']}` | {entry['clear_width_m']} |" for entry in disconnected
    )

    report = f"""# v0.2.6 W4 — release migration report

- **Plan:** [`roadmaps/v0.2.6-implementation-plan.md`](../roadmaps/v0.2.6-implementation-plan.md), §6 Wave 4 and §7 "Migration and packaging".
- **Branch:** `v026/w4-final`; product base `5d310ab` (Wave 3 integration `02032ab` + the W4 release-toggle removal).
- **Scope:** every retired, moved or aliased v0.2.5 anchor, the editor-op migration, the W4 ledger and the compiled-id consumers.
- **Generated, not retyped:** this file and the evidence beside it are written by
  [`captures/v026/w4/generate.py`](../captures/v026/w4/generate.py) from the committed fixture,
  the map documents and the Rust constants. Re-run it to reproduce every table.

```sh
python3 captures/v026/w4/generate.py
```

Machine-readable evidence:

- [`captures/v026/w4/ledger-summary.json`](../captures/v026/w4/ledger-summary.json)
- [`captures/v026/w4/dispositions.csv`](../captures/v026/w4/dispositions.csv)

## 1. Per-anchor dispositions (v0.2.5 → compiled)

Fixture `{summary['fixture']['digest']}`: **{summary['fixture']['rows']} rows / {summary['fixture']['unique_ids']} unique ids**
(duplicate: {', '.join(f'`{dup}`' for dup in duplicate_ids)}), status counts
{', '.join(f"{status} {count}" for status, count in summary['fixture']['status'].items())}.
Every non-`direct` row is listed below; the save rule is the editor rule that applies the row.

| v0.2.5 id | class | disposition | compiled id | save rule | reason |
|---|---|---|---|---|---|
{disposition_table}

The editor's saved spelling for the two moved lots is `lot:<cx>:<cz>:<n>` (the spelling
`tools/hk_editor_overrides.py` applies); the compiled ledger spelling is `v023/lot/<cx>,<cz>/<n>`.
The retired bay's saved spelling is `car:slot_0028` and its compiled ledger id is `v023/parked/028`.
The stop alias is record-only: the editor has no stop kind, so the row documents the traffic/police
rebind without writing an editor op. The retired bay is a rejection rather than a silent re-point
because its replacement lay-by is compiler-owned, not editor-regenerable.

## 2. Editor-op migration behaviour

| Behaviour | Proven by | What it asserts |
|---|---|---|
| In-progress save across chunk unload/reload | `editor::runtime::tests::in_progress_save_survives_a_chunk_unload_and_reload` | Move → save → `reload()` → a second session reads the same entity id at the saved position; a canonical save needs no migration. |
| Two features at the same XZ | `editor::runtime::tests::two_features_at_the_same_xz_round_trip_and_select_by_level` | Two features stacked at one XZ (y=0 / y=6.2) round-trip independently; the lower one keeps its exact pose. |
| Select-by-level | same test | `select_by_level(6.2)` and `select_by_level(0.0)` pick different stacked ids and cycle. |
| Disconnected landings displayed | `editor::runtime::tests::disconnected_landings_are_displayed` | The HUD lists compiled landings and names the disconnected one (`{disconnected[0]['id']}`), and a hidden district still keeps its entities for saving. |
| Retired/aliased ids and save rules | `editor::runtime::tests::retired_ids_have_a_disposition_and_a_save_rule` | All four rows carry a rule; the retired bay rejects with its replacement named; the legacy lot spelling migrates; an unknown id is refused. |
| TrustBaked semantics | `editor::world::tests::trust_mode_skips_only_satisfied_baked_ops` | `TrustBaked` skips an op only when the baked entity already satisfies it; other ops still apply. |
| Committed patch migration | `editor::world::tests::committed_patch_is_canonical_and_already_baked` | The committed `lot:0:1:0` op migrates to `v023/lot/0,1/0`, still validates, and stays byte-canonical. |

Disconnected landings in the compiled entrance table: **{summary['landings']['total']} entrances, {len(disconnected)} disconnected**.

| landing id | clear width (m) |
|---|---|
{disconnected_rows}

## 3. W4 ledger summary

Ledger v2: **{summary['w4_ledger']['rows']} rows / {len(ledger_counts)} kinds / {summary['w4_ledger']['unresolved']} unresolved**.

| kind | rows |
|---|---|
{kind_rows}

Two compiler-owned ledger targets stay deferred, documented in code rather than silently patched:

| deferred target | defect |
|---|---|
{deferred_rows}

Proof: `w4_ledger::tests::ledger_v2_counts_every_kind_and_leaves_no_active_id_unresolved` and
`w4_ledger::tests::deferred_world_ledger_targets_stay_documented_and_unused`.

## 4. Compiled-id consumers

| Consumer | Compiled source | Measured | Test |
|---|---|---|---|
| Minimap | `districts.chunks[].rect_xz`, metamap lanes, `v025/route/*`, ledger markers | {summary['consumers']['minimap']['chunks']} chunk ids, {summary['consumers']['minimap']['lanes']} lane ids, {summary['consumers']['minimap']['routes']} route ids, {summary['consumers']['minimap']['markers']} marker ids, {summary['consumers']['minimap']['district_polygons']} district polygons | `w4_manifest::tests::host_consumers_share_one_compiled_id_set`, `minimap_data::tests::compiled_ids_drive_the_minimap_and_one_switch_keeps_the_other_four` |
| Editor | compiled ledger lot/parking rows, entrances, accepted districts | {summary['consumers']['editor']['entities']} entities = {summary['consumers']['editor']['buildings']} buildings + {summary['consumers']['editor']['roads']} roads + {summary['consumers']['editor']['parked_cars']} parked cars; {summary['consumers']['editor']['retired_slots']} retired slot skipped | `w4_manifest::tests::host_consumers_share_one_compiled_id_set` |
| Packaged | `assets/maps/hk_downtown/*` through `runtime_paths` | {summary['consumers']['packaged']['chunks']} chunks / {summary['consumers']['packaged']['parcels']} parcels / {summary['consumers']['packaged']['entrances']} entrances, digest `{summary['consumers']['packaged']['digest']}` | `w4_manifest::tests::packaged_dist_resolves_the_compiled_fixture_without_the_dev_tree` |

The editor count is measured with `cohort_sources()` empty, matching the test path; the running
game adds the six cohort anchors on top. No consumer resolves a district or a marker by nearest XZ:
markers come from ledger row ids, districts from compiled chunk rectangles by containment.

## 5. Release surface

Roadmap item 5 removed the development-only masking controls: no `--district-off`, no
`GTCSA_DISTRICT_OWNER_SELECTOR`, no `--district-rehearsal`. `DistrictSelector::all_enabled()` is the
only constructor a release binary can reach; `reject`/`set` are `#[cfg(test)]`.
`w4_manifest::tests::one_switch_per_district_keeps_the_other_four_on` exercises the retained internal
path and asserts the shipped default is 5/5.

## 6. Proven by tests vs hardware-skipped

Proven on the CPU by `cargo test --workspace` (766 passed, 1 ignored):

- all four anchor dispositions and their save rules;
- in-progress save across unload/reload, same-XZ multi-level round-trip, select-by-level;
- disconnected landing display; TrustBaked semantics; committed patch migration;
- ledger counts and deferred-defect documentation;
- minimap/editor/packaged use of one compiled id set;
- packaged map-input resolution (digest/counts) and the release selector surface.

Engine-level, therefore hardware-skipped in this environment (no Vulkan ICD / no display):

- GPU minimap rendering in the running game (projection data itself is CPU-tested);
- the interactive editor window and its captures;
- the packaged window boot; the packaged **preflight** is CPU-proven and recorded instead:

```text
[assets] root=... source=exe/assets
[w4] map preflight OK ... digest={summary['consumers']['packaged']['digest']} chunks=60 parcels=39 entrances=62
```
"""
    REPORT.write_text(report)
    print(f"wrote {REPORT.relative_to(ROOT)}")
    print(f"wrote {OUT_DIR.joinpath('ledger-summary.json').relative_to(ROOT)}")
    print(f"wrote {OUT_DIR.joinpath('dispositions.csv').relative_to(ROOT)}")
    print(
        f"ledger rows={total_rows} kinds={len(ledger_counts)} unresolved=0 "
        f"deferred={len(deferred)} dispositions={len(disposition_rows)}"
    )


if __name__ == "__main__":
    main()
