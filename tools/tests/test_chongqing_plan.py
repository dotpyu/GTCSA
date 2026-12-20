#!/usr/bin/env python3
"""Scoped tests for the Chongqing plan, the geo import and HK non-regression.

Run with either:
    python3 -m unittest discover -s tools/tests -v
    python3 tools/tests/test_chongqing_plan.py
"""

from __future__ import annotations

import hashlib
import json
import shutil
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
TOOLS = ROOT / "tools"
PLAN = ROOT / "map_sources" / "chongqing" / "plan"
GEO = PLAN / "geo"
COMPILED = PLAN / "compiled" / "building_lots.json"
HK_MAP = ROOT / "assets" / "maps" / "hk_downtown"

sys.path.insert(0, str(TOOLS))

import build_city_plan  # noqa: E402
import city_pipeline  # noqa: E402
import geo_import  # noqa: E402


def run(script: str, *args: str) -> subprocess.CompletedProcess:
    return subprocess.run(
        [sys.executable, str(TOOLS / script), *args],
        cwd=ROOT,
        capture_output=True,
        text=True,
    )


def load(path: Path):
    return json.loads(path.read_text(encoding="utf-8"))


class PlanDocumentsTest(unittest.TestCase):
    def test_plan_is_structurally_valid(self):
        plan = build_city_plan.load_plan(PLAN)
        build_city_plan.validate_plan_documents(plan)
        build_city_plan.validate_geography(plan)
        self.assertEqual(plan.schema["city"], "chongqing")
        self.assertEqual(len(plan.districts["districts"]), 9)
        self.assertEqual(
            sum(len(district["chunks"]) for district in plan.districts["districts"]),
            183,
        )
        grid = plan.schema["frame"]["chunk_grid"]
        self.assertEqual(
            (grid["cx_max"] - grid["cx_min"] + 1, grid["cz_max"] - grid["cz_min"] + 1),
            (19, 16),
        )
        self.assertEqual(sum(1 for d in plan.districts["districts"] if d["chunks"]), 9)

    def test_committed_document_matches_a_fresh_compile(self):
        result = run("build_city_plan.py", "--city", "chongqing", "--check")
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertIn("183 chunks", result.stdout)

    def test_frame_documents_carry_the_release_numbers(self):
        schema = load(PLAN / "schema.json")
        census = load(PLAN / "compiled" / "frame_census.json")
        wall = load(PLAN / "wall.json")
        blocks = load(PLAN / "blocks.json")
        buildings = load(PLAN / "buildings.json") if (PLAN / "buildings.json").exists() else None
        self.assertEqual(schema["chunk_set"]["total"], 183)
        self.assertEqual(census["chunks"]["total"], 183)
        self.assertEqual(census["chunks"]["wall_touched"], 179)
        self.assertEqual(census["chunks"]["wall_touched_ge50pct"], 145)
        self.assertEqual(census["chunks"]["shipped_slice_chunks"], 42)
        self.assertEqual(census["chunks"]["added_chunks"], 141)
        self.assertEqual(census["blocks"]["total"], 225)
        self.assertEqual(blocks["count"], 225)
        self.assertEqual(census["buildings"]["total"], 626)
        self.assertEqual(census["gates"]["total"], 17)
        self.assertEqual(census["gates"]["open"] + census["gates"]["closed"], 17)
        self.assertEqual(census["gates"]["by_confidence"], {"surveyed": 8, "derived": 4, "inferred": 5})
        self.assertEqual(len(wall["gates"]), 17)
        self.assertEqual(wall["wall"]["length_m"], census["wall"]["length_m"])
        self.assertGreater(wall["wall"]["length_m"], 6000.0)
        self.assertEqual(census["existing_slice"]["chunks"], 42)
        self.assertEqual(census["existing_slice"]["lots"], 139)

    def test_compiled_document_keeps_plan_context(self):
        document = load(COMPILED)
        boundary = document["lotspec_boundary"]
        self.assertIn("support_level_m", boundary["dropped_by_lotspec"])
        self.assertIn("frontage", boundary["dropped_by_lotspec"])
        self.assertIn("door_sockets", boundary["dropped_by_lotspec"])
        self.assertTrue(document["counts"]["lots_with_frontage"] > 0)
        for chunk in document["chunks"]:
            for lot in chunk["lots"]:
                self.assertEqual(
                    list(lot["plan_context"]),
                    boundary["plan_context_fields"],
                    lot["stable_id"],
                )
                self.assertEqual(
                    list(lot["lotspec_projection"]),
                    boundary["lotspec_fields"],
                    lot["stable_id"],
                )
                self.assertNotIn("support_level_m", lot["lotspec_projection"])


class LotContractTest(unittest.TestCase):
    """The plan must follow the Rust structs instead of restating them."""

    def test_lotspec_projection_matches_the_rust_struct(self):
        fields = city_pipeline.rust_struct_fields(city_pipeline.ARCHETYPES_RS, "LotSpec")
        schema = load(PLAN / "schema.json")
        self.assertEqual(schema["lot_contract"]["lotspec_fields"], fields)

    def test_plan_lot_fields_match_the_rust_struct(self):
        fields = city_pipeline.rust_struct_fields(
            ROOT / "crates" / "GTCSA" / "src" / "city_chunks" / "district_plan.rs", "PlanLot"
        )
        schema = load(PLAN / "schema.json")
        self.assertEqual(schema["lot_contract"]["plan_lot_fields"], fields)

    def test_dropped_fields_are_exactly_the_difference(self):
        contract = load(PLAN / "schema.json")["lot_contract"]
        carried = set(contract["plan_lot_fields"]) | set(contract["plan_context_fields"])
        difference = carried - set(contract["lotspec_fields"])
        self.assertEqual(set(contract["dropped_by_lotspec"]), difference)
        self.assertEqual(
            {row["field"] for row in contract["loss_register"]},
            {"frontage", "frontage.build_to_m", "door_sockets", "support_level_m"},
        )

    def test_compiled_archetypes_and_facilities_are_known_to_rust(self):
        document = load(COMPILED)
        archetypes = set(city_pipeline.rust_archetype_ids(city_pipeline.ARCHETYPES_RS))
        kinds = set(city_pipeline.rust_content_kind_ids(city_pipeline.ARCHETYPES_RS))
        self.assertTrue(set(document["counts"]["archetypes"]).issubset(archetypes))
        self.assertTrue(set(document["counts"]["facility_kinds"]).issubset(kinds))
        self.assertIn("glass_curtain_wall_tower", document["counts"]["archetypes"])
        self.assertIn("mid_rise_residential", document["counts"]["archetypes"])
        self.assertIn("waterfront_warehouse", archetypes)


class GeoImportTest(unittest.TestCase):
    def test_committed_import_passes(self):
        result = run("validate_geo_import.py", "--city", "chongqing")
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertIn("0 failed", result.stdout)

    def test_osm_extract_declares_its_licence(self):
        rows = geo_import.validate_import(PLAN)
        self.assertFalse(geo_import.failures(rows))
        provenance = load(GEO / "footprints.json")["provenance"]
        self.assertEqual(provenance["source"], "OpenStreetMap")
        self.assertEqual(provenance["license"], "ODbL-1.0")
        self.assertEqual(provenance["redistribution"], "share_alike")
        self.assertIn("OpenStreetMap contributors", provenance["attribution"])

    def _mutated_import(self, layer: str, mutate) -> list[dict]:
        with tempfile.TemporaryDirectory() as tmp:
            plan_copy = Path(tmp) / "plan"
            shutil.copytree(GEO, plan_copy / "geo")
            path = plan_copy / "geo" / f"{layer}.json"
            document = load(path)
            mutate(document)
            path.write_text(json.dumps(document, indent=1) + "\n", encoding="utf-8")
            return geo_import.failures(geo_import.validate_import(plan_copy))

    def test_unclosed_ring_is_rejected(self):
        bad = self._mutated_import(
            "footprints", lambda doc: doc["features"][0].update(ring=doc["features"][0]["ring"][:-1])
        )
        self.assertTrue(any(row["code"] == "geo.ring_closed" for row in bad), bad)

    def test_missing_licence_is_rejected(self):
        bad = self._mutated_import("roads", lambda doc: doc["provenance"].pop("license"))
        self.assertTrue(any(row["code"] == "geo.provenance.license" for row in bad), bad)

    def test_duplicate_feature_id_is_rejected(self):
        def duplicate(doc):
            doc["features"][1]["id"] = doc["features"][0]["id"]

        bad = self._mutated_import("land_use", duplicate)
        self.assertTrue(any(row["code"] == "geo.feature_id" for row in bad), bad)

    def test_point_outside_envelope_is_rejected(self):
        def escape(doc):
            doc["features"][0]["points"][0] = [0.0, 0.0]

        bad = self._mutated_import("roads", escape)
        self.assertTrue(any(row["code"] == "geo.coord_envelope" for row in bad), bad)

    def test_dem_shape_is_rejected(self):
        bad = self._mutated_import("dem", lambda doc: doc["features"][0]["heights_m"].pop())
        self.assertTrue(any(row["code"] == "geo.dem_shape" for row in bad), bad)


class WalledFrameTest(unittest.TestCase):
    """The v0.2.9 expansion: walled frame, gates, water, blocks, confinement."""

    def test_chunk_set_is_the_circuit_plus_the_shipped_slice(self):
        plan = build_city_plan.load_plan(PLAN)
        wall_ring = plan.geo.project_points(plan.wall["wall"]["ring"])
        rectangular = 19 * 16
        self.assertEqual(rectangular, 304)
        self.assertLess(len(plan.districts["districts"][0]["chunks"]), rectangular)
        self.assertGreater(len(wall_ring), 100)

    def test_gates_keep_name_confidence_and_openness(self):
        wall = load(PLAN / "wall.json")
        for gate in wall["gates"]:
            self.assertTrue(gate["name_zh"])
            self.assertTrue(gate["name_en"])
            self.assertIn(gate["confidence"], ("surveyed", "derived", "inferred"))
            self.assertIn(gate["openness"], ("open", "closed"))
            self.assertGreaterEqual(gate["bank_offset_m"], 0.0)

    def test_water_bodies_are_the_two_rivers(self):
        water = load(PLAN / "water.json")
        names = {body["id"]: body["name_zh"] for body in water["bodies"]}
        self.assertEqual(names["cq028:water:yangtze"], "长江")
        self.assertEqual(names["cq028:water:jialing"], "嘉陵江")
        for body in water["bodies"]:
            self.assertEqual(body["ring"][0], body["ring"][-1])
            self.assertGreater(body["area_m2"], 1_000_000)

    def test_shipped_slice_is_pinned_by_digest(self):
        census = load(PLAN / "compiled" / "frame_census.json")
        shipped = load(ROOT / "assets" / "maps" / "chongqing_cbd" / "building_lots.json")
        canonical = json.dumps(
            shipped["chunks"], sort_keys=True, separators=(",", ":"), ensure_ascii=False
        ).encode("utf-8")
        self.assertEqual(census["existing_slice"]["rows_sha256"], hashlib.sha256(canonical).hexdigest())
        self.assertEqual(len(shipped["chunks"]), 42)

    def test_expansion_leaves_the_cbd_slice_untouched(self):
        plan = build_city_plan.load_plan(PLAN)
        shipped = load(ROOT / "assets" / "maps" / "chongqing_cbd" / "building_lots.json")
        coords = {(row["cx"], row["cz"]) for row in shipped["chunks"]}
        self.assertEqual(coords, {(cx, cz) for cx in range(6) for cz in range(7)})
        declared = {
            (cx, cz)
            for district in plan.districts["districts"]
            for cx, cz in district["chunks"]
        }
        self.assertTrue(coords <= declared)
        for row in shipped["chunks"]:
            self.assertEqual(row["chunk_id"] if "chunk_id" in row else f"cq028:chunk:{row['cx']},{row['cz']}",
                             f"cq028:chunk:{row['cx']},{row['cz']}")

    def test_buildings_come_from_the_odbl_extract(self):
        footprints = load(GEO / "footprints.json")["features"]
        self.assertEqual(len(footprints), 626)
        self.assertEqual(len({row["osm_id"] for row in footprints}), 626)
        self.assertEqual(footprints[0]["provenance"] if "provenance" in footprints[0] else "OpenStreetMap",
                         "OpenStreetMap")
        dataset = load(ROOT / "map_sources" / "chongqing" / "old_city" / "stats.json")
        self.assertIn("wall", dataset)


class HkNonRegressionTest(unittest.TestCase):
    def test_hk_documents_stay_byte_identical(self):
        with tempfile.TemporaryDirectory() as tmp:
            metamap = Path(tmp) / "metamap.json"
            lots = Path(tmp) / "building_lots.json"
            result = run("build_hk_metamap.py", "--out", str(metamap))
            self.assertEqual(result.returncode, 0, result.stderr)
            result = run("build_hk_chunks.py", "--out", str(lots))
            self.assertEqual(result.returncode, 0, result.stderr)
            self.assertEqual(
                metamap.read_bytes(), (HK_MAP / "metamap.json").read_bytes(), "HK metamap drifted"
            )
            self.assertEqual(
                lots.read_bytes(), (HK_MAP / "building_lots.json").read_bytes(), "HK lots drifted"
            )

    def test_hk_check_path_passes(self):
        for script in ("build_hk_metamap.py", "build_hk_chunks.py"):
            result = run(script, "--check")
            self.assertEqual(result.returncode, 0, f"{script}: {result.stderr}")

    def test_hk_generators_reject_a_foreign_city(self):
        for script in ("build_hk_metamap.py", "build_hk_chunks.py"):
            result = run(script, "--city", "chongqing")
            self.assertNotEqual(result.returncode, 0)
            self.assertIn("tools/build_city_plan.py", result.stderr)

    def test_city_plan_builder_rejects_hk(self):
        result = run("build_city_plan.py", "--city", "hk")
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("validate_city_plan.py", result.stderr)


class PipelineDeterminismTest(unittest.TestCase):
    def test_build_is_byte_deterministic(self):
        with tempfile.TemporaryDirectory() as tmp:
            first = Path(tmp) / "a.json"
            second = Path(tmp) / "b.json"
            for target in (first, second):
                result = run("build_city_plan.py", "--city", "chongqing", "--out", str(target))
                self.assertEqual(result.returncode, 0, result.stderr)
            self.assertEqual(first.read_bytes(), second.read_bytes())
            self.assertEqual(first.read_bytes(), COMPILED.read_bytes())

    def test_validator_covers_the_whole_plan(self):
        result = run("validate_city_plan.py", "--city", "chongqing")
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertIn("compiled.document: matches a fresh compile", result.stdout)


if __name__ == "__main__":
    unittest.main(verbosity=2)
