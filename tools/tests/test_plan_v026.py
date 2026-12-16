#!/usr/bin/env python3
"""Checks for the v0.2.6 W0 plan tooling.

Run with either:

    python3 -m unittest discover -s tools/tests -v
    python3 tools/tests/test_plan_v026.py

Process-level tests are deliberate: the contract is an exit code
(``build --check`` fails on drift, ``validate`` fails on a broken graph,
``export --check`` fails on a stale vector).  The mutation tests copy the
committed plan to a temporary directory and break one rule at a time, so a
silent validator regression cannot pass.
"""

from __future__ import annotations

import json
import math
import shutil
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
TOOLS = ROOT / "tools"
PLAN = ROOT / "assets" / "maps" / "hk_downtown" / "plan_v026"
sys.path.insert(0, str(TOOLS))

import plan_v026 as plan  # noqa: E402


def run(script: str, *args: str) -> subprocess.CompletedProcess:
    return subprocess.run(
        [sys.executable, str(TOOLS / script), *args],
        cwd=ROOT,
        capture_output=True,
        text=True,
    )


def mutate(edit) -> Path:
    tmp = Path(tempfile.mkdtemp(prefix="gtcsa-plan-"))
    target = tmp / "plan"
    shutil.copytree(PLAN, target)
    edit(target)
    return target


def load(plan_dir: Path, name: str) -> dict:
    return json.loads((plan_dir / name).read_text(encoding="utf-8"))


def save(plan_dir: Path, name: str, doc: dict) -> None:
    (plan_dir / name).write_text(json.dumps(doc, indent=2, ensure_ascii=False) + "\n", encoding="utf-8")


class PlanProcessTests(unittest.TestCase):
    def test_build_check_passes(self):
        result = run("build_plan_v026.py", "--check")
        self.assertEqual(result.returncode, 0, result.stdout + result.stderr)
        self.assertIn("ok", result.stdout)

    def test_build_is_reproducible(self):
        roots = [mutate(lambda _: None) for _ in range(2)]
        self.addCleanup(lambda: [shutil.rmtree(path.parent, ignore_errors=True) for path in roots])
        for root in roots:
            result = run("build_plan_v026.py", "--plan-dir", str(root), "--quiet")
            self.assertEqual(result.returncode, 0, result.stdout + result.stderr)
        for name in ("as_built.json", "ports.json"):
            first = (roots[0] / name).read_bytes()
            second = (roots[1] / name).read_bytes()
            self.assertEqual(first, second, f"{name} is not deterministic")
            self.assertEqual(first, (PLAN / name).read_bytes(), f"{name} differs from the committed copy")

    def test_validate_passes_with_declared_warnings(self):
        result = run("validate_plan_v026.py")
        self.assertEqual(result.returncode, 0, result.stdout + result.stderr)
        self.assertIn("0 error(s)", result.stdout)
        self.assertIn("reference.blocked", result.stdout)
        self.assertIn("hillside_relief", result.stdout)

    def test_strict_mode_rejects_open_items(self):
        result = run("validate_plan_v026.py", "--strict", "--no-exports")
        self.assertEqual(result.returncode, 1)
        self.assertIn("WARNING", result.stdout)

    def test_exports_are_reproducible(self):
        result = run("export_plan_v026.py", "--check")
        self.assertEqual(result.returncode, 0, result.stdout + result.stderr)


class PlanMutationTests(unittest.TestCase):
    def assert_error(self, target: Path, code: str, no_exports: bool = True):
        args = ["validate_plan_v026.py", "--plan-dir", str(target)]
        if no_exports:
            args.append("--no-exports")
        result = run(*args)
        self.assertEqual(result.returncode, 1, result.stdout + result.stderr)
        self.assertIn(code, result.stdout, result.stdout)
        return result

    def check(self, edit, code: str):
        target = mutate(edit)
        self.addCleanup(shutil.rmtree, target.parent, True)
        return self.assert_error(target, code)

    def test_port_elevation_drift(self):
        def edit(target: Path):
            ports = load(target, "ports.json")
            for row in ports["ports"]:
                if row["kind"] == "district_border":
                    row["pos"][1] = round(row["pos"][1] + 1.0, 2)
                    break
            save(target, "ports.json", ports)

        self.check(edit, "ports.elevation_mismatch")

    def test_port_without_pedestrian_access(self):
        def edit(target: Path):
            ports = load(target, "ports.json")
            for row in ports["ports"]:
                if row["edge"] == "w0:walk:d3_d5_stairs":
                    row["modes"] = ["driving"]
            for pair in ports["pairs"]:
                if pair["pair"] == "admiralty+mid_levels":
                    pair["pedestrian"] = False
            save(target, "ports.json", ports)

        self.check(edit, "ports.pair_missing_pedestrian")

    def test_unknown_disposition(self):
        def edit(target: Path):
            as_built = load(target, "as_built.json")
            as_built["chunks"][0]["disposition"] = "vibes"
            save(target, "as_built.json", as_built)

        self.check(edit, "schema.enum")

    def test_missing_edge_field(self):
        def edit(target: Path):
            spines = load(target, "spines.json")
            spines["edges"][0].pop("socket_from")
            save(target, "spines.json", spines)

        self.check(edit, "schema.missing_field")

    def test_broken_edge_id(self):
        def edit(target: Path):
            spines = load(target, "spines.json")
            spines["edges"][0]["id"] = "R1"
            save(target, "spines.json", spines)

        self.check(edit, "schema.id_pattern")

    def test_duplicate_node_id(self):
        def edit(target: Path):
            spines = load(target, "spines.json")
            spines["nodes"].append(dict(spines["nodes"][0]))
            save(target, "spines.json", spines)

        self.check(edit, "schema.duplicate_id")

    def test_undeclared_turn(self):
        def edit(target: Path):
            spines = load(target, "spines.json")
            for node in spines["nodes"]:
                if node["id"] == "w0:junction:r3_x1_west":
                    node["permitted_turns"] = node["permitted_turns"][:1]
            save(target, "spines.json", spines)

        self.check(edit, "junctions.turn_undeclared")

    def test_grade_without_exception(self):
        def edit(target: Path):
            spines = load(target, "spines.json")
            for edge in spines["edges"]:
                if edge["id"] == "w0:spine:u1":
                    edge["elevation"]["anchors"][0]["offset_m"] = 30.0
            save(target, "spines.json", spines)

        self.check(edit, "graph.grade_exceeded")

    def test_pier_inside_clear_volume(self):
        def edit(target: Path):
            spines = load(target, "spines.json")
            spines["structures"][0]["pos"] = [236.46, 0.0, 95.84]
            save(target, "spines.json", spines)

        self.check(edit, "structure.in_clear_volume")

    def test_clearance_below_minimum(self):
        def edit(target: Path):
            spines = load(target, "spines.json")
            for edge in spines["edges"]:
                if edge["id"] == "w0:walk:p1_x1_stairs":
                    edge["thickness_m"] = 6.0
            save(target, "spines.json", spines)

        self.check(edit, "crossings.clearance_low")

    def test_supplemental_edge_needs_approval(self):
        def edit(target: Path):
            spines = load(target, "spines.json")
            for edge in spines["edges"]:
                if edge["id"] == "w0:walk:d3_d5_stairs":
                    edge.pop("reason")
            save(target, "spines.json", spines)

        self.check(edit, "graph.supplemental_unapproved")

    def test_stale_baseline_digest(self):
        def edit(target: Path):
            as_built = load(target, "as_built.json")
            as_built["inputs"]["metamap"]["sha256"] = "0" * 64
            save(target, "as_built.json", as_built)

        self.check(edit, "baseline.stale")

    def test_missing_export(self):
        target = mutate(lambda path: (path / "exports" / "districts" / "central.svg").unlink())
        self.addCleanup(shutil.rmtree, target.parent, True)
        self.assert_error(target, "exports.missing", no_exports=False)
        result = run("export_plan_v026.py", "--check", "--plan-dir", str(target))
        self.assertEqual(result.returncode, 1)
        self.assertIn("MISSING", result.stdout)

    def test_stale_export(self):
        def edit(target: Path):
            path = target / "exports" / "city-plan.svg"
            path.write_text(path.read_text(encoding="utf-8") + "\n", encoding="utf-8")

        target = mutate(edit)
        self.addCleanup(shutil.rmtree, target.parent, True)
        result = run("export_plan_v026.py", "--check", "--plan-dir", str(target))
        self.assertEqual(result.returncode, 1)
        self.assertIn("STALE", result.stdout)


class PlanGeometryTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.schema = plan.load_json(PLAN / "schema.json")
        cls.spines = plan.load_json(PLAN / "spines.json")
        cls.baseline = plan.Baseline()
        cls.graph = plan.Graph(cls.schema, cls.spines, cls.baseline)

    def test_path_commands_are_flattened(self):
        line = plan.parse_path("M0 0L10 0")
        self.assertEqual(line[0][0], (0.0, 0.0))
        self.assertAlmostEqual(plan.path_length(line[0]), 10.0, places=6)
        relative = plan.parse_path("M0 0l10 0z")
        self.assertAlmostEqual(plan.path_length(relative[0]), 20.0, places=6)
        curve = plan.parse_path("M0 0C10 0 10 10 20 10")
        self.assertGreater(plan.path_length(curve[0]), 20.0)
        smooth = plan.parse_path("M0 0Q5 5 10 0T20 0")
        self.assertGreater(len(smooth[0]), 5)
        with self.assertRaises(ValueError):
            plan.parse_path("M0 0A5 5 0 0 1 10 10")

    def test_resample_keeps_both_ends(self):
        points = [(0.0, 0.0), (10.0, 0.0)]
        uniform = plan.resample(points, 4.0)
        self.assertEqual(uniform[0][0], 0.0)
        self.assertAlmostEqual(uniform[-1][0], 10.0)
        self.assertEqual([round(row[0], 6) for row in uniform], [0.0, 4.0, 8.0, 10.0])

    def test_boundary_lines_disambiguates_the_l_shared_corner(self):
        lines = plan.boundary_lines("wan_chai", "mid_levels")
        axes = {(row[0], row[1]) for row in lines}
        self.assertIn(("x", 384.0), axes)
        self.assertIn(("z", 384.0), axes)

    def test_digest_ignores_its_own_field(self):
        doc = {"a": 1, "b": [2, 3]}
        first = plan.digest_of(doc)
        self.assertEqual(first, plan.digest_of(dict(doc)))
        self.assertEqual(first, plan.digest_of({**doc, "digest": "old"}))
        self.assertNotEqual(first, plan.digest_of({"a": 1, "b": [3, 2]}))

    def test_as_built_layer_prefers_the_requested_deck(self):
        deck_lane = next(
            lane for lane in self.baseline.metamap["lanes"]
            if lane["control_points"] and lane["control_points"][0][1] >= 2.0
        )
        x, _, z = deck_lane["control_points"][0]
        deck = self.baseline.sample(x, z, "deck")
        self.assertEqual(deck["basis"], "as_built_lane")
        self.assertGreaterEqual(deck["y"], 2.0)
        street = self.baseline.sample(x, z, "street")
        if street["basis"] == "as_built_lane":
            self.assertLess(street["y"], 2.0)

    def test_unmapped_ground_falls_back_to_the_flat_plate(self):
        sample = self.baseline.sample(880.0, 500.0, "street")
        self.assertEqual(sample["basis"], "as_built_ground_plate")
        self.assertEqual(sample["y"], 0.0)

    def test_chunk_index_matches_the_metamap_convention(self):
        self.assertEqual(plan.Baseline.chunk_of(-384.0, -256.0), (-3, -2))
        self.assertEqual(plan.Baseline.chunk_of(0.0, 0.0), (0, 0))

    def test_every_chunk_has_one_derived_disposition(self):
        rows = plan.disposition_rows(self.graph, self.baseline)
        self.assertEqual(len(rows), 60)
        self.assertEqual(len({tuple(row["chunk"]) for row in rows}), 60)
        for row in rows:
            self.assertIn(row["disposition"], self.schema["enums"]["disposition"])
            self.assertTrue(row["reason"])
        counts = {key: sum(1 for row in rows if row["disposition"] == key) for key in
                  self.schema["enums"]["disposition"]}
        self.assertEqual(counts["public_open_space"], 7)
        hero = {(-1, -1), (0, -1), (-1, 0), (0, 0)}
        self.assertEqual({tuple(row["chunk"]) for row in rows if row["evidence"]["hero"]}, hero)

    def test_every_neighbour_pair_has_a_pedestrian_port(self):
        ports = self.graph.derive_ports()
        self.assertEqual(len(ports["pairs"]), 7)
        for pair in ports["pairs"]:
            self.assertTrue(pair["pedestrian"], pair["pair"])

    def test_x1_is_three_separate_surfaces(self):
        crossing = self.graph.crossings()[0]
        self.assertEqual(len({row["surface_id"] for row in crossing["supports"]}), 3)
        self.assertEqual(crossing["connections"], [])
        clearances = {tuple(row["between"]): row for row in crossing["clearances"]}
        for row in clearances.values():
            self.assertGreaterEqual(row["clearance_m"], row["required_m"])

    def test_design_controls_are_all_consumed(self):
        controls = plan.load_design_controls(plan.DESIGN_SVG_PATH)
        for control in self.schema["design_controls"]:
            self.assertIn(control, controls)
        self.assertEqual(
            sorted(edge["design_control"] for edge in self.spines["edges"] if edge["design_control"]),
            sorted(self.schema["design_controls"]),
        )

    def test_as_built_document_records_both_faces_of_the_seam(self):
        doc = plan.as_built_document(self.graph, self.baseline)
        self.assertEqual(doc["hero"]["seam_chunk"], [-2, -1])
        self.assertEqual(doc["hero"]["trial_chunk"], [-3, -2])
        self.assertEqual(len(doc["hero"]["chunks"]), 4)
        self.assertEqual(doc["dispositions"]["public_open_space"], 7)
        self.assertGreater(len(doc["inputs"]), 3)

    def test_sample_fixture_sections_parse(self):
        fixture = plan.load_json(PLAN / "sample_fixture.json")
        for section in ("edge", "stair_edge", "deck_edge", "node", "port", "crossing", "chunk",
                        "structure", "clear_volume"):
            self.assertIn(section, fixture)
        self.assertTrue(fixture["edge"]["path_d"].startswith("M"))
        self.assertLessEqual(fixture["edge"]["clear_width_m"], fixture["edge"]["width_m"])


if __name__ == "__main__":
    unittest.main(verbosity=2)
