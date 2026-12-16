#!/usr/bin/env python3
"""Import the v0.2.5 as-built layer and derive the committed W0 plan documents.

Outputs
-------
* ``assets/maps/hk_downtown/plan_v026/as_built.json`` — the v0.2.5 world read
  back as an as-built layer (centre lines, exclusions, hero seam, waterfront,
  tram stops, parcels, mission/service doors, eligible land, editor overrides)
  plus one disposition per 128 m chunk.
* ``assets/maps/hk_downtown/plan_v026/ports.json`` — the district-border and
  city-gateway port manifest derived from the authored graph, including the
  seven neighbouring-district pairs.

Usage
-----
    python3 tools/build_plan_v026.py            # regenerate both documents
    python3 tools/build_plan_v026.py --check    # fail if a committed copy drifted
    python3 tools/build_plan_v026.py --print-ports
    python3 tools/build_plan_v026.py --plan-dir /tmp/plan-copy   # tests

The import never edits the authored graph.  ``--check`` proves the committed
documents are exactly what the current inputs produce, including the input
digests, so a changed ``metamap.json`` or ``spines.json`` fails loudly instead
of silently blessing an old artefact.
"""

from __future__ import annotations

import argparse
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))

import plan_v026 as plan  # noqa: E402


def describe(schema: dict, as_built: dict, ports: dict, spines: dict, graph: plan.Graph) -> list[str]:
    imports = as_built["imports"]
    chunks = as_built["dispositions"]
    edges = graph.edges
    lines = [
        "v0.2.6 W0 as-built import",
        f"  envelope            {int(plan.CITY_MAX_X - plan.CITY_MIN_X)} x {int(plan.CITY_MAX_Z - plan.CITY_MIN_Z)} m, "
        f"{as_built['envelope']['chunks_x']}x{as_built['envelope']['chunks_z']} chunks of {plan.CHUNK_M:.0f} m",
        f"  centre lines        {imports['centerlines']['lanes']} lanes / "
        f"{imports['centerlines']['drawn_lane_length_m']:.0f} m drawn "
        f"({imports['centerlines']['lanes_with_control_points']} with control points)",
        f"  tram                {imports['tram']['lanes']} lanes / {imports['tram']['length_m']:.0f} m, "
        f"{len(imports['tram']['stops'])} published stops",
        f"  parcels             {imports['parcels']['lots']} lots, "
        f"{imports['parcels']['buildable_lots']} building, {imports['parcels']['landmarks']} landmarks",
        f"  doors               {len(imports['doors']['sockets'])} compiled sockets, "
        f"{imports['doors']['mission_anchors']} mission anchors, {imports['doors']['service_anchors']} service anchors",
        f"  eligible/excluded   {imports['exclusions']['eligible_m2']:.0f} / "
        f"{imports['exclusions']['excluded_m2']:.0f} m² over {imports['exclusions']['chunks']} chunks",
        f"  waterfront          {imports['waterfront']['count']} chunks kept open",
        f"  hero seam           chunk {as_built['hero']['seam_chunk']} signed, "
        f"trial {as_built['hero']['trial_chunk']}",
        f"  dispositions        {chunks['retained']} retained, {chunks['reworked']} reworked, "
        f"{chunks['public_open_space']} public open space, {chunks['excluded']} excluded",
        f"  graph               {len(edges)} edges / "
        f"{as_built['graph_stats']['length_m']:.0f} m, ports {ports['counts']['ports']} "
        f"({ports['counts']['district_border']} border, {ports['counts']['city_gateway']} gateway), "
        f"{ports['counts']['pairs']} neighbour pairs",
    ]
    for pair in ports["pairs"]:
        accessories = []
        if pair["pedestrian"]:
            accessories.append("walk")
        if pair["alternate"]:
            accessories.append("alternate")
        lines.append(
            f"    pair {pair['pair']:<26} ports={len(pair['ports'])} "
            f"{'/'.join(accessories) if accessories else 'VEHICLE ONLY'}"
        )
    for edge in sorted(edges, key=lambda row: row["id"]):
        radius = "n/a" if edge["min_radius_m"] is None else f"{edge['min_radius_m']:.1f}"
        lines.append(
            f"    edge {edge['id']:<30} {edge['length_m']:7.1f} m  y "
            f"{edge['elevation_range_m'][0]:5.2f}..{edge['elevation_range_m'][1]:5.2f}  "
            f"grade<={abs(edge['grade_pct']['max_abs']):5.2f}%  "
            f"r>={radius:>4}  as-built {edge['as_built_support_pct']:5.1f}%"
        )
    protocol = spines.get("reference_protocol", {})
    missing = [
        row["path"]
        for row in schema.get("reference_protocol", {}).get("required", [])
        if not (plan.ROOT / row["path"]).exists()
    ]
    if protocol.get("status") != "recorded":
        lines.append(f"  references          {protocol.get('status', 'unset')}; missing: {', '.join(missing) or 'none'}")
    if spines.get("open_items"):
        lines.append(f"  open items          {len(spines['open_items'])} declared in spines.json")
    return lines


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("--check", action="store_true", help="verify the committed documents instead of writing")
    parser.add_argument("--print-ports", action="store_true", help="print the derived port table")
    parser.add_argument("--plan-dir", default=None, help="alternate plan directory (tests)")
    parser.add_argument("--quiet", action="store_true")
    args = parser.parse_args(argv)

    plan_dir = Path(args.plan_dir).resolve() if args.plan_dir else plan.PLAN_DIR
    schema = plan.load_json(plan_dir / "schema.json")
    spines = plan.load_json(plan_dir / "spines.json")
    baseline = plan.Baseline()
    graph = plan.Graph(schema, spines, baseline)
    as_built = plan.as_built_document(graph, baseline, plan_dir)
    ports = graph.derive_ports()

    failed = False
    targets = {
        plan_dir / "as_built.json": plan.dumps_committed(as_built),
        plan_dir / "ports.json": plan.dumps_committed(ports),
    }
    if args.check:
        for path, text in targets.items():
            if not path.exists():
                print(f"MISSING {plan.rel(path)}")
                failed = True
                continue
            if path.read_text(encoding="utf-8") != text:
                print(f"STALE   {plan.rel(path)}: run python3 tools/build_plan_v026.py")
                failed = True
            else:
                print(f"ok      {plan.rel(path)}")
    else:
        for path, text in targets.items():
            path.write_text(text, encoding="utf-8")
            print(f"wrote   {plan.rel(path)}")

    if not args.quiet:
        print()
        for line in describe(schema, as_built, ports, spines, graph):
            print(line)
        if args.print_ports:
            print()
            print(f"{'port id':<52} {'station':>8} {'pos':>22} {'yaw':>7} {'grade':>6}  modes")
            for port in ports["ports"]:
                print(
                    f"{port['id']:<52} {port['station_m']:8.1f} "
                    f"{port['pos'][0]:7.1f},{port['pos'][2]:7.1f} "
                    f"{port['yaw_deg']:7.1f} {port['grade_pct']:6.2f}  {','.join(port['modes'])}"
                )
    return 1 if failed else 0


if __name__ == "__main__":
    raise SystemExit(main())
