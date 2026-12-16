#!/usr/bin/env python3
"""Validate the v0.2.6 W0 city plan contract.

Checks, in order: document versions, design-control coverage, stable ids and
sockets, grade/radius/clear-width limits (with declared exceptions), junction
turn declarations and level conflicts, port boundary/tangent/elevation rules,
neighbouring-pair pedestrian access, stacked-crossing clearances and structure
intrusion, one disposition per 128 m chunk, baseline freshness, the reference
protocol and the declared open items.  Committed SVG exports are byte-compared
against a fresh render unless ``--no-exports`` is passed.

Usage
-----
    python3 tools/validate_plan_v026.py
    python3 tools/validate_plan_v026.py --strict      # warnings fail too
    python3 tools/validate_plan_v026.py --json
    python3 tools/validate_plan_v026.py --plan-dir /tmp/plan-copy

Exit codes: ``0`` errors absent, ``1`` errors present (or any warning with
``--strict``).  Warnings are the honest open-item list, not a pass/fail hedge.
"""

from __future__ import annotations

import argparse
import json
import sys
from collections import Counter
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))

import plan_v026 as plan  # noqa: E402


def load_all(plan_dir: Path) -> tuple[dict, dict, dict, dict, plan.Baseline, plan.Graph]:
    schema = plan.load_json(plan_dir / "schema.json")
    spines = plan.load_json(plan_dir / "spines.json")
    ports = plan.load_json(plan_dir / "ports.json")
    as_built = plan.load_json(plan_dir / "as_built.json")
    baseline = plan.Baseline()
    graph = plan.Graph(schema, spines, baseline)
    return schema, spines, ports, as_built, baseline, graph


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("--plan-dir", default=None, help="alternate plan directory (tests)")
    parser.add_argument("--strict", action="store_true", help="treat warnings as a failure")
    parser.add_argument("--json", action="store_true", help="emit the issue list as JSON")
    parser.add_argument("--no-exports", action="store_true", help="skip the committed SVG comparison")
    args = parser.parse_args(argv)

    plan_dir = Path(args.plan_dir).resolve() if args.plan_dir else plan.PLAN_DIR
    schema, spines, ports, as_built, baseline, graph = load_all(plan_dir)
    problems = plan.validate_plan(schema, spines, ports, as_built, baseline, graph)

    if not args.no_exports:
        import export_plan_v026  # local import keeps the exporter optional

        problems.extend(export_plan_v026.staleness(plan_dir))

    problems.sort(key=lambda row: (row["severity"] != "error", row["code"], row["where"], row["message"]))
    errors = [row for row in problems if row["severity"] == "error"]
    warnings = [row for row in problems if row["severity"] == "warning"]

    if args.json:
        print(json.dumps({"errors": errors, "warnings": warnings}, indent=2, ensure_ascii=False))
    else:
        for row in problems:
            where = f" [{row['where']}]" if row["where"] else ""
            print(f"{row['severity'].upper():7} {row['code']:<32}{where} {row['message']}")
        by_code = Counter(row["code"] for row in errors)
        print()
        print(
            f"v0.2.6 W0 plan: {len(errors)} error(s), {len(warnings)} warning(s) "
            f"over {len(graph.edges)} edges / {len(ports.get('ports', []))} ports / "
            f"{len(as_built.get('chunks', []))} chunks"
        )
        for code, count in sorted(by_code.items()):
            print(f"  error {code}: {count}")
        if not errors:
            print("  contract OK (warnings above are declared open items)")

    failed = bool(errors) or (args.strict and bool(warnings))
    return 1 if failed else 0


if __name__ == "__main__":
    raise SystemExit(main())
