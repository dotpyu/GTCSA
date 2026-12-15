#!/usr/bin/env python3
"""Reconcile `assets/characters/characters_manifest.json` with what ships on disk.

v0.2.4 W0-4 validator: the manifest is the only inventory the character loader
trusts, so a drifted entry (renamed GLB, stale byte size, missing material
texture, unlisted file) must fail a deterministic, GPU-free check. This script
is the CPU-only complement to `tools/validate_glb.py`:

* every one of the **9 base rigs**, the **4 procedural fixers** and the **8
  attachment GLBs** must exist at its manifest path;
* `glb_bytes`, `sha256` and declared material textures are verified wherever the
  manifest carries them;
* manifest-internal references are cross-checked (base-rig selector order,
  attachment ids vs `headwear_id` / `back_gear_id` selectors, atlas paths);
* GLBs on disk that no manifest entry claims are reported as warnings, so a
  forgotten file is visible without blocking unrelated work.

Usage:
  python3 tools/validate_assets.py                  # validate the repository tree
  python3 tools/validate_assets.py --root dist      # validate a packaged layout
  python3 tools/validate_assets.py --json           # machine-readable report

Exit status: 0 when every required GLB reconciles, 1 on any failure, 2 when the
manifest itself cannot be read.
"""

from __future__ import annotations

import argparse
import hashlib
import json
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
MANIFEST_REL = Path("assets") / "characters" / "characters_manifest.json"

#: W0-4 contract counts (roadmap v0.2.4 section 1).
EXPECTED_BASE_RIGS = 9
EXPECTED_FIXERS = 4
EXPECTED_ATTACHMENTS = 8
FIXER_SOURCE_MARKER = "gen_fixer_characters.py"


class Report:
    def __init__(self, root: Path):
        self.root = root
        self.rows: list[dict] = []
        self.warnings: list[str] = []
        self.summary: list[str] = []

    def add(self, path: str, kind: str, problems: list[str], size: int | None = None) -> None:
        self.rows.append({"path": path, "kind": kind, "problems": problems, "size": size})

    def fail(self, path: str, kind: str, message: str) -> None:
        self.add(path, kind, [message])

    def warn(self, message: str) -> None:
        self.warnings.append(message)

    def failures(self) -> list[dict]:
        return [row for row in self.rows if row["problems"]]

    def ok(self) -> bool:
        return not self.failures()


def sha256_of(path: Path) -> str:
    digest = hashlib.sha256()
    with open(path, "rb") as handle:
        for block in iter(lambda: handle.read(1 << 20), b""):
            digest.update(block)
    return digest.hexdigest()


def check_file_entry(
    report: Report,
    entry: dict,
    kind: str,
    *,
    expect_bytes: bool,
    require_albedo: bool = False,
) -> None:
    """Verify one manifest entry's GLB bytes, digest and optional textures."""
    rel = entry.get("glb")
    label = entry.get("id") or entry.get("key") or rel
    if not isinstance(rel, str) or not rel:
        report.fail(str(label), kind, "manifest entry has no 'glb' path")
        return
    path = report.root / rel
    if not path.is_file():
        report.fail(rel, kind, "listed in the manifest but missing on disk")
        return

    problems: list[str] = []
    size = path.stat().st_size
    if expect_bytes:
        declared = entry.get("glb_bytes", entry.get("bytes"))
        if declared is None:
            problems.append("manifest entry declares no glb_bytes to reconcile")
        elif declared != size:
            problems.append(f"manifest glb_bytes={declared} but the file is {size} bytes")
    digest = entry.get("sha256")
    if digest is not None:
        actual = sha256_of(path)
        if actual.lower() != str(digest).lower():
            problems.append(f"manifest sha256={digest} but the file hashes to {actual}")

    textures = entry.get("textures") or {}
    for slot, texture_rel in textures.items():
        # `textures.size` is metadata, not a path; only string values are files.
        if not isinstance(texture_rel, str):
            continue
        if not (report.root / texture_rel).is_file():
            problems.append(f"textures.{slot} {texture_rel} is missing on disk")
    if require_albedo and "albedo" not in textures:
        problems.append("manifest entry declares no albedo texture path")

    report.add(rel, kind, problems, size)


def validate_manifest(manifest: dict, report: Report) -> None:
    base_rigs = manifest.get("base_rigs")
    if not isinstance(base_rigs, list):
        report.fail("<manifest>", "schema", "'base_rigs' is missing")
        base_rigs = []
    if len(base_rigs) != EXPECTED_BASE_RIGS:
        report.fail(
            "<manifest>",
            "base_rig_set",
            f"expected {EXPECTED_BASE_RIGS} base rigs, found {len(base_rigs)}",
        )
    keys = [rig.get("key") for rig in base_rigs]
    ids = [rig.get("id") for rig in base_rigs]
    if len(set(keys)) != len(keys):
        report.fail("<manifest>", "base_rig_set", "base_rigs have duplicate 'key' values")
    if len(set(ids)) != len(ids):
        report.fail("<manifest>", "base_rig_set", "base_rigs have duplicate 'id' values")
    for rig in base_rigs:
        check_file_entry(report, rig, "base_rig", expect_bytes=False)

    selector = (
        manifest.get("appearance", {}).get("selectors", {}).get("base_rig_id", {})
    )
    selector_values = selector.get("values", [])
    if list(selector_values) != list(keys):
        report.fail(
            "<manifest>",
            "base_rig_set",
            "appearance.selectors.base_rig_id.values does not match base_rigs order",
        )
    if selector.get("count") not in (None, len(base_rigs)):
        report.fail(
            "<manifest>",
            "base_rig_set",
            f"base_rig_id.count={selector.get('count')} but {len(base_rigs)} rigs are listed",
        )

    items = manifest.get("items")
    if not isinstance(items, list) or not items:
        report.fail("<manifest>", "item_set", "'items' is missing or empty")
        items = []
    item_ids = [item.get("id") for item in items]
    if len(set(item_ids)) != len(item_ids):
        report.fail("<manifest>", "item_set", "'items' have duplicate ids")
    fixer_ids = {
        item.get("id") for item in items if FIXER_SOURCE_MARKER in str(item.get("source", ""))
    }
    if len(fixer_ids) != EXPECTED_FIXERS:
        report.fail(
            "<manifest>",
            "fixer_set",
            f"expected {EXPECTED_FIXERS} procedural fixers ({FIXER_SOURCE_MARKER}), "
            f"found {len(fixer_ids)}",
        )
    for item in items:
        kind = "fixer" if item.get("id") in fixer_ids else "character"
        check_file_entry(report, item, kind, expect_bytes=True, require_albedo=True)

    attachments = manifest.get("attachments") or {}
    for slot in ("albedo", "orm"):
        atlas = attachments.get("atlas", {}).get(slot)
        if not atlas:
            report.fail(
                "<manifest>", "attachment_atlas", f"attachments.atlas.{slot} is not declared"
            )
        elif not (report.root / atlas).is_file():
            report.fail(atlas, "attachment_atlas", "shared attachment atlas is missing on disk")
    attachment_items = attachments.get("items")
    if not isinstance(attachment_items, list):
        report.fail("<manifest>", "attachment_set", "attachments.items is missing")
        attachment_items = []
    if len(attachment_items) != EXPECTED_ATTACHMENTS:
        report.fail(
            "<manifest>",
            "attachment_set",
            f"expected {EXPECTED_ATTACHMENTS} attachment GLBs, "
            f"found {len(attachment_items)}",
        )
    attachment_ids = [item.get("id") for item in attachment_items]
    if len(set(attachment_ids)) != len(attachment_ids):
        report.fail("<manifest>", "attachment_set", "attachments.items have duplicate ids")
    for item in attachment_items:
        check_file_entry(report, item, "attachment", expect_bytes=True)

    selectors = manifest.get("appearance", {}).get("selectors", {})
    selectable = set(selectors.get("headwear_id", {}).get("values", []))
    selectable |= set(selectors.get("back_gear_id", {}).get("values", []))
    selectable.discard("none")
    missing = sorted(set(attachment_ids) - selectable)
    unbuilt = sorted(selectable - set(attachment_ids))
    if missing:
        report.fail(
            "<manifest>",
            "attachment_set",
            f"attachment ids with no appearance selector: {missing}",
        )
    if unbuilt:
        report.fail(
            "<manifest>",
            "attachment_set",
            f"appearance selectors with no attachment GLB: {unbuilt}",
        )
    if attachments.get("manifest"):
        nested = report.root / attachments["manifest"]
        if not nested.is_file():
            report.fail(
                attachments["manifest"],
                "attachment_manifest",
                "nested attachments manifest is missing",
            )

    contract = len(base_rigs) + len(fixer_ids) + len(attachment_items)
    contract_failures = [
        row for row in report.failures() if row["kind"] in ("base_rig", "fixer", "attachment")
    ]
    report.summary.append(
        f"contract GLBs: {contract - len(contract_failures)}/{contract} ok "
        f"({len(base_rigs)} base rigs, {len(fixer_ids)} fixers, "
        f"{len(attachment_items)} attachments)"
    )
    report.summary.append(
        f"manifest entries: {len(base_rigs) + len(items) + len(attachment_items)}"
    )


def unreferenced_glbs(manifest: dict, report: Report) -> None:
    referenced = set()
    for rig in manifest.get("base_rigs", []) or []:
        referenced.add(rig.get("glb"))
    for item in manifest.get("items", []) or []:
        referenced.add(item.get("glb"))
    for item in (manifest.get("attachments") or {}).get("items", []) or []:
        referenced.add(item.get("glb"))
    root = report.root / "assets" / "characters"
    if not root.is_dir():
        report.warn(f"{root} is not a directory; skipped the orphan scan")
        return
    for path in sorted(root.rglob("*.glb")):
        rel = path.relative_to(report.root).as_posix()
        if rel not in referenced:
            report.warn(f"{rel} is not referenced by {MANIFEST_REL.as_posix()}")


def human_report(report: Report) -> None:
    for row in report.rows:
        state = "FAIL" if row["problems"] else "OK"
        size = f", {row['size']} bytes" if row["size"] is not None else ""
        print(f"[{state:4}] {row['path']} ({row['kind']}{size})")
        for problem in row["problems"]:
            print(f"       - {problem}")
    print()
    for line in report.summary:
        print(f"characters: {line}")
    for warning in report.warnings:
        print(f"WARN: {warning}")
    if report.ok():
        print("characters: OK")
    else:
        print(f"characters: {len(report.failures())} failure(s)")
        print("failed files:")
        for row in report.failures():
            print(f"  - {row['path']}: {'; '.join(row['problems'])}")


def json_report(report: Report) -> None:
    payload = {
        "ok": report.ok(),
        "root": str(report.root),
        "manifest": MANIFEST_REL.as_posix(),
        "summary": report.summary,
        "failures": [
            {"path": row["path"], "kind": row["kind"], "problems": row["problems"]}
            for row in report.failures()
        ],
        "warnings": report.warnings,
        "files": [
            {"path": row["path"], "kind": row["kind"], "ok": not row["problems"], "bytes": row["size"]}
            for row in report.rows
        ],
    }
    print(json.dumps(payload, indent=1, sort_keys=True))


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--root", type=Path, default=ROOT,
                        help="root containing assets/ (a repository checkout or a packaged dist layout)")
    parser.add_argument("--json", action="store_true", help="print a machine-readable report")
    args = parser.parse_args(argv)

    root = args.root.resolve()
    manifest_path = root / MANIFEST_REL
    try:
        manifest = json.loads(manifest_path.read_text(encoding="utf-8"))
    except (OSError, ValueError) as exc:
        print(f"cannot read {manifest_path}: {exc}", file=sys.stderr)
        return 2

    report = Report(root)
    validate_manifest(manifest, report)
    unreferenced_glbs(manifest, report)

    if args.json:
        json_report(report)
    else:
        human_report(report)
    return 0 if report.ok() else 1


if __name__ == "__main__":
    sys.exit(main())
