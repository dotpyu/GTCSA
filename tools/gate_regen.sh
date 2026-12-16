#!/usr/bin/env bash
# GTCSA v0.2.6 section 7: the double offline regeneration gate.
#
# The plan requires the map documents to be rebuilt twice, offline, into
# isolated working trees and then compared by digest (and by SVG bytes once a
# vector exporter has produced one):
#
#   "Run from an integrated checkout with GTCSA_REGEN_WORLD_FIXTURE unset;
#    intentional fixture regeneration is a separate reviewed action. --check
#    validates the map documents; also rebuild twice offline into isolated
#    working trees and compare digests/SVG bytes."
#
# This script is that missing entry point. Each throwaway tree contains only the
# files the two Python compilers read, so an accidental dependency on the rest
# of the checkout (or on the network) fails loudly:
#
#   * tree A and tree B each regenerate metamap.json then building_lots.json;
#   * A and B must match byte for byte (determinism);
#   * A must also match the committed documents (the checkout is current);
#   * when W0's tools/export_plan_v026_svg.py exists, each tree runs
#     `export_plan_v026_svg.py --check` and every SVG in A and B is compared by
#     bytes; while the exporter is absent the gate prints SKIP for that half.
#
# The third-party Night City city_plan.png under target_look/ is a visual
# reference only. target_look/ is never staged into a tree, so no generator or
# exporter in this gate can read it as a GTCSA plan.
#
# Network access is redirected to a closed proxy for the child processes, so a
# generator that starts fetching instead of reading tools/cache/ fails.
#
# Usage:
#   tools/gate_regen.sh             # stage two trees, regenerate, compare
#   tools/gate_regen.sh --keep      # keep the trees for inspection
#
# Exit status: 0 all comparisons passed, 1 a mismatch or a compiler failure,
# 2 the checkout or a tool is unusable.

set -uo pipefail

ROOT_DIR="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.." && pwd)"
PYTHON="${PYTHON:-python3}"
KEEP=0

case "${1:-}" in
    "") ;;
    --keep) KEEP=1 ;;
    *)
        echo "gate_regen: unknown argument '$1' (only --keep is supported)" >&2
        exit 2
        ;;
esac

if ! command -v "$PYTHON" >/dev/null 2>&1; then
    echo "gate_regen: '$PYTHON' not found on PATH (set PYTHON=/path/to/python3)" >&2
    exit 2
fi

MAP_DIR="$ROOT_DIR/assets/maps/hk_downtown"
SVG_EXPORTER_REL="tools/export_plan_v026_svg.py"
for required in \
    "$ROOT_DIR/tools/build_hk_metamap.py" \
    "$ROOT_DIR/tools/build_hk_chunks.py" \
    "$ROOT_DIR/tools/hk_editor_overrides.py" \
    "$ROOT_DIR/tools/cache/hk_osm_raw.json" \
    "$ROOT_DIR/crates/GTCSA/src/metamap/fixtures/hk_central_v022.json" \
    "$ROOT_DIR/crates/GTCSA/src/city_chunks/geography.rs" \
    "$MAP_DIR/metamap.json" \
    "$MAP_DIR/building_lots.json"; do
    if [[ ! -e "$required" ]]; then
        echo "gate_regen: missing required input: ${required#"$ROOT_DIR"/}" >&2
        exit 2
    fi
done

# The plan runs every gate with fixture regeneration off: with the switch set,
# `committed_fixture_matches_the_compiler_output` rewrites the fixture instead
# of asserting it. Clear it here so a shell from a previous capture run cannot
# weaken any cargo gate this release gate goes on to run.
if [[ -n "${GTCSA_REGEN_WORLD_FIXTURE:-}" ]]; then
    echo "gate_regen: clearing GTCSA_REGEN_WORLD_FIXTURE=${GTCSA_REGEN_WORLD_FIXTURE} (gates never regenerate the Rust fixture)"
    unset GTCSA_REGEN_WORLD_FIXTURE
fi

WORK="$(mktemp -d "${TMPDIR:-/tmp}/gtcsa-gate-regen.XXXXXX")" || {
    echo "gate_regen: cannot create a temporary directory" >&2
    exit 2
}
cleanup() {
    if [[ $KEEP -eq 1 ]]; then
        echo "gate_regen: kept working trees under $WORK"
    else
        rm -rf "$WORK"
    fi
}
trap cleanup EXIT

# Uses the same seeds as the real compilers: no extra flags, no network.
stage_tree() {
    local tree="$1"
    mkdir -p \
        "$tree/tools/cache" \
        "$tree/crates/GTCSA/src/metamap/fixtures" \
        "$tree/crates/GTCSA/src/city_chunks" \
        "$tree/assets/maps/hk_downtown" || return 1
    # Every top-level tool module travels, so the W0 exporter and any sibling
    # import it grows resolve without editing this list.
    cp -a "$ROOT_DIR"/tools/*.py "$tree/tools/" || return 1
    cp -a "$ROOT_DIR/tools/cache/hk_osm_raw.json" "$tree/tools/cache/" || return 1
    cp -a \
        "$ROOT_DIR/crates/GTCSA/src/metamap/fixtures/hk_central_v022.json" \
        "$tree/crates/GTCSA/src/metamap/fixtures/" || return 1
    cp -a \
        "$ROOT_DIR/crates/GTCSA/src/city_chunks/geography.rs" \
        "$tree/crates/GTCSA/src/city_chunks/" || return 1
    # The regeneration path validates editor_overrides.json against the
    # committed pair, so the tree starts from exactly those documents. The same
    # copy carries plan_v026/ and any committed SVG into the tree.
    cp -a "$MAP_DIR/." "$tree/assets/maps/hk_downtown/" || return 1
    # The W0 exporter compares its rebuild against the committed vectors, so the
    # vector tree travels with the isolated checkout.
    if [[ -d "$ROOT_DIR/captures/v026/plan" ]]; then
        mkdir -p "$tree/captures/v026" || return 1
        cp -a "$ROOT_DIR/captures/v026/plan" "$tree/captures/v026/" || return 1
    fi
    # Reference images are visual-only inputs for humans: the third-party Night
    # City city_plan.png must never become a plan document for a generator.
    if [[ -e "$tree/target_look" ]]; then
        echo "stage_tree: target_look/ must not be staged" >&2
        return 1
    fi
}

regenerate() {
    local tree="$1"
    (
        cd "$tree" || exit 1
        export http_proxy="http://127.0.0.1:9" https_proxy="http://127.0.0.1:9" \
            HTTP_PROXY="http://127.0.0.1:9" HTTPS_PROXY="http://127.0.0.1:9" \
            ALL_PROXY="http://127.0.0.1:9" all_proxy="http://127.0.0.1:9" \
            NO_PROXY="" no_proxy=""
        unset GTCSA_REGEN_WORLD_FIXTURE GTCSA_ASSET_ROOT
        "$PYTHON" tools/build_hk_metamap.py
        "$PYTHON" tools/build_hk_chunks.py
        "$PYTHON" tools/build_hk_metamap.py --check
        "$PYTHON" tools/build_hk_chunks.py --check
        if [[ -f "$SVG_EXPORTER_REL" ]]; then
            echo "gate_regen: tools/validate_plan_v026.py"
            "$PYTHON" tools/validate_plan_v026.py
            echo "gate_regen: $SVG_EXPORTER_REL --check"
            "$PYTHON" "$SVG_EXPORTER_REL" --check
            # A second, independent write lets the two trees be compared by
            # bytes without trusting the committed copy.
            "$PYTHON" "$SVG_EXPORTER_REL" --out-dir .gate-vectors
        fi
    )
}

digest_of() {
    "$PYTHON" - "$1" <<'PY'
import hashlib
import sys
from pathlib import Path

path = Path(sys.argv[1])
print(hashlib.sha256(path.read_bytes()).hexdigest())
PY
}

echo "gate_regen: GTCSA v0.2.6 double offline regeneration"
echo

for tree in a b; do
    echo "gate_regen: staging isolated tree $tree"
    if ! stage_tree "$WORK/$tree"; then
        echo "gate_regen: FAIL - could not stage tree $tree" >&2
        exit 1
    fi
    echo "gate_regen: regenerating tree $tree (network closed)"
    if ! regenerate "$WORK/$tree"; then
        echo "gate_regen: FAIL - regeneration failed in tree $tree" >&2
        exit 1
    fi
    echo
done

failures=0
echo "gate_regen: comparing regenerated documents"
for relative in assets/maps/hk_downtown/metamap.json assets/maps/hk_downtown/building_lots.json; do
    a="$WORK/a/$relative"
    b="$WORK/b/$relative"
    committed="$ROOT_DIR/$relative"
    digest_a="$(digest_of "$a")"
    digest_b="$(digest_of "$b")"
    digest_committed="$(digest_of "$committed")"
    verdict="ok"
    if ! cmp -s "$a" "$b"; then
        verdict="FAIL tree A != tree B"
        failures=$((failures + 1))
    elif ! cmp -s "$a" "$committed"; then
        verdict="FAIL tree A != committed"
        failures=$((failures + 1))
    fi
    printf '  %-46s sha256 %s..  %s\n' "$relative" "${digest_a:0:16}" "$verdict"
    if [[ "$digest_a" != "$digest_b" ]]; then
        printf '  %-46s tree B   %s..\n' "" "${digest_b:0:16}"
    fi
    if [[ "$digest_a" != "$digest_committed" ]]; then
        printf '  %-46s commit %s..\n' "" "${digest_committed:0:16}"
    fi
done

# SVG half of the plan's "digests/SVG bytes" comparison. The W0 exporter is
# optional: while tools/export_plan_v026_svg.py is absent this prints SKIP.
# target_look/ is never staged (stage_tree refuses it), so the exporter cannot
# read the third-party Night City city_plan.png as a GTCSA plan.
svg_found=0
if [[ -f "$ROOT_DIR/$SVG_EXPORTER_REL" ]]; then
    echo "  SVG exporter: PASS - validate_plan_v026.py and $SVG_EXPORTER_REL --check passed in both trees"
    # Prefer the freshly written vectors; fall back to whatever SVG the tree holds.
    svg_root="$WORK/a"
    if [[ -d "$WORK/a/.gate-vectors" ]]; then
        svg_root="$WORK/a/.gate-vectors"
    fi
    while IFS= read -r -d '' svg; do
        svg_found=$((svg_found + 1))
        relative="${svg#"$WORK/a/"}"
        if ! cmp -s "$WORK/a/$relative" "$WORK/b/$relative"; then
            echo "  $relative: FAIL tree A != tree B"
            failures=$((failures + 1))
        else
            echo "  $relative: ok (SVG bytes identical)"
        fi
    done < <(find "$svg_root" -type f -name '*.svg' -print0 2>/dev/null)

    if [[ $svg_found -eq 0 ]]; then
        echo "  SVG bytes: SKIP - the exporter --check passed but wrote no SVG document in the trees"
    else
        echo "  SVG bytes: PASS - $svg_found regenerated document(s) byte-identical between trees"
    fi
else
    echo "  SVG documents: SKIP - $SVG_EXPORTER_REL does not exist yet;"
    echo "                 the optional W0 SVG-byte check activates automatically when it lands"
fi

echo
if [[ $failures -ne 0 ]]; then
    echo "gate_regen: FAIL - $failures comparison(s) disagreed"
    exit 1
fi
echo "gate_regen: PASS - both trees are byte-identical and match the committed documents"
