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
#   * every regenerated SVG under the map documents must match as well; when no
#     vector document exists yet the gate prints SKIP for that half and names
#     the missing exporter instead of pretending it compared something.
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
    cp -a \
        "$ROOT_DIR/tools/build_hk_metamap.py" \
        "$ROOT_DIR/tools/build_hk_chunks.py" \
        "$ROOT_DIR/tools/hk_editor_overrides.py" \
        "$tree/tools/" || return 1
    cp -a "$ROOT_DIR/tools/cache/hk_osm_raw.json" "$tree/tools/cache/" || return 1
    cp -a \
        "$ROOT_DIR/crates/GTCSA/src/metamap/fixtures/hk_central_v022.json" \
        "$tree/crates/GTCSA/src/metamap/fixtures/" || return 1
    cp -a \
        "$ROOT_DIR/crates/GTCSA/src/city_chunks/geography.rs" \
        "$tree/crates/GTCSA/src/city_chunks/" || return 1
    # The regeneration path validates editor_overrides.json against the
    # committed pair, so the tree starts from exactly those documents.
    cp -a "$MAP_DIR/metamap.json" "$MAP_DIR/building_lots.json" "$tree/assets/maps/hk_downtown/" || return 1
    if [[ -f "$MAP_DIR/editor_overrides.json" ]]; then
        cp -a "$MAP_DIR/editor_overrides.json" "$tree/assets/maps/hk_downtown/" || return 1
    fi
    # Any committed vector documents travel with the tree, so a future W0 SVG
    # export is compared without editing this script.
    find "$MAP_DIR" -maxdepth 2 -type f -name '*.svg' -print0 2>/dev/null \
        | while IFS= read -r -d '' svg; do
            rel="${svg#"$MAP_DIR"/}"
            mkdir -p "$tree/assets/maps/hk_downtown/$(dirname "$rel")"
            cp -a "$svg" "$tree/assets/maps/hk_downtown/$rel"
        done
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

# SVG half of the plan's "digests/SVG bytes" comparison.
svg_found=0
while IFS= read -r -d '' svg; do
    svg_found=$((svg_found + 1))
    relative="${svg#"$WORK/a/"}"
    if ! cmp -s "$WORK/a/$relative" "$WORK/b/$relative"; then
        echo "  $relative: FAIL tree A != tree B"
        failures=$((failures + 1))
    else
        echo "  $relative: ok (SVG bytes identical)"
    fi
done < <(find "$WORK/a/assets/maps/hk_downtown" -type f -name '*.svg' -print0 2>/dev/null)

if [[ $svg_found -eq 0 ]]; then
    echo "  SVG documents: SKIP - no vector document under assets/maps/hk_downtown yet;"
    echo "                 wire W0's graph-to-SVG exporter output here when it lands (plan 1.4/7)"
fi

echo
if [[ $failures -ne 0 ]]; then
    echo "gate_regen: FAIL - $failures comparison(s) disagreed"
    exit 1
fi
echo "gate_regen: PASS - both trees are byte-identical and match the committed documents"
