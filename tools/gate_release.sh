#!/usr/bin/env bash
# GTCSA v0.2.6 section 7: one release gate over the plan's acceptance commands.
#
# The roadmap lists these commands as the integrated-checkout gate:
#
#   python3 tools/build_hk_metamap.py --check
#   python3 tools/build_hk_chunks.py --check
#   python3 tools/validate_plan_v026.py
#   python3 tools/export_plan_v026_svg.py --check
#   python3 -m unittest discover -s tools/tests
#   cargo fmt --all -- --check
#   cargo test -p GTCSA --bin GTCSA city_chunks::
#   cargo test -p GTCSA --bin GTCSA metamap::
#   cargo test -p GTCSA --bin GTCSA lane_graph::
#   cargo test --workspace
#   cargo check --workspace --all-targets
#   cargo build --locked --release -p GTCSA --bin GTCSA
#
# and two extra requirements that had no runnable entry point:
#
#   tools/gate_regen.sh     two offline regenerations in isolated trees,
#                           compared by digest and by SVG bytes
#   tools/gate_package.sh   fresh packaged run resolves every map input
#
# The gate tiers stay distinct:
#   * tools/gate_quick.sh  -- iteration selection, never the release result
#   * tools/gate_full.sh   -- the full workspace test suite (called here)
#   * tools/gate_release.sh -- this script: section 7 plus the two extensions
#
# GTCSA_REGEN_WORLD_FIXTURE is cleared for every child: the plan runs gates from
# an unmodified checkout, and intentional fixture regeneration is a separate
# reviewed action.
#
# Usage:
#   tools/gate_release.sh                # every gate, stop at the first failure
#   tools/gate_release.sh --keep-going   # run every gate, then report
#   tools/gate_release.sh --list         # print the gate commands
#   CARGO=/path/to/cargo tools/gate_release.sh
#
# Exit status: 0 all gates passed (skips are reported), 1 a gate failed,
# 2 the checkout or a required tool is unusable.

set -uo pipefail

ROOT_DIR="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.." && pwd)"
CARGO="${CARGO:-cargo}"
KEEP_GOING=0
LIST_ONLY=0

while [[ $# -gt 0 ]]; do
    case "$1" in
        --keep-going) KEEP_GOING=1; shift ;;
        --list) LIST_ONLY=1; shift ;;
        -h|--help)
            sed -n '2,46p' "${BASH_SOURCE[0]}" | sed 's/^# \{0,1\}//'
            exit 0
            ;;
        *)
            echo "gate_release: unknown argument '$1'" >&2
            exit 2
            ;;
    esac
done

cd "$ROOT_DIR" || exit 2

# The exact section 7 order, then the two extension gates that need the release
# binary and the generators.
GATES=(
    "python3 tools/build_hk_metamap.py --check"
    "python3 tools/build_hk_chunks.py --check"
    "python3 tools/validate_plan_v026.py"
    "python3 tools/export_plan_v026_svg.py --check"
    "python3 -m unittest discover -s tools/tests"
    "cargo fmt --all -- --check"
    "cargo test -p GTCSA --bin GTCSA city_chunks::"
    "cargo test -p GTCSA --bin GTCSA metamap::"
    "cargo test -p GTCSA --bin GTCSA lane_graph::"
    "tools/gate_full.sh"
    "cargo check --workspace --all-targets"
    "cargo build --locked --release -p GTCSA --bin GTCSA"
    "tools/gate_regen.sh"
    "tools/gate_package.sh"
)

if [[ $LIST_ONLY -eq 1 ]]; then
    echo "gate_release: GTCSA v0.2.6 section 7 gates (in order)"
    for gate in "${GATES[@]}"; do
        printf '  %s\n' "$gate"
    done
    exit 0
fi

if ! command -v python3 >/dev/null 2>&1; then
    echo "gate_release: python3 not found on PATH" >&2
    exit 2
fi
if ! command -v "$CARGO" >/dev/null 2>&1; then
    echo "gate_release: '$CARGO' not found on PATH (set CARGO=/path/to/cargo)" >&2
    exit 2
fi
for script in tools/gate_full.sh tools/gate_regen.sh tools/gate_package.sh; do
    if [[ ! -x "$script" ]]; then
        echo "gate_release: $script is missing or not executable" >&2
        exit 2
    fi
done

# Section 7: gates run from an integrated checkout with fixture regeneration
# off. Clear both switches so a developer shell cannot change what is asserted.
if [[ -n "${GTCSA_REGEN_WORLD_FIXTURE:-}" ]]; then
    echo "gate_release: clearing GTCSA_REGEN_WORLD_FIXTURE=${GTCSA_REGEN_WORLD_FIXTURE} (gates must not regenerate the fixture)"
fi
unset GTCSA_REGEN_WORLD_FIXTURE
unset GTCSA_ASSET_ROOT

# Cargo invocations inside a gate always want the configured cargo binary.
export CARGO

echo "gate_release: GTCSA v0.2.6 section 7 (${#GATES[@]} gates)"
echo

failed=0
skipped=0
index=0
for gate in "${GATES[@]}"; do
    index=$((index + 1))
    printf 'gate_release: [%d/%d] %s\n' "$index" "${#GATES[@]}" "$gate"
    start=$SECONDS
    # Fixed literal commands from GATES; no user input reaches this shell.
    bash -c "$gate"
    status=$?
    elapsed=$((SECONDS - start))
    if [[ $status -eq 3 ]]; then
        skipped=$((skipped + 1))
        printf 'gate_release: [%d/%d] SKIP (exit 3, %ss)\n\n' "$index" "${#GATES[@]}" "$elapsed"
        continue
    fi
    if [[ $status -ne 0 ]]; then
        failed=$((failed + 1))
        printf 'gate_release: [%d/%d] FAIL (exit %d, %ss)\n\n' "$index" "${#GATES[@]}" "$status" "$elapsed"
        if [[ $KEEP_GOING -eq 0 ]]; then
            echo "gate_release: FAIL - stopped at gate $index; rerun with --keep-going for the full report" >&2
            exit 1
        fi
        continue
    fi
    printf 'gate_release: [%d/%d] PASS (%ss)\n\n' "$index" "${#GATES[@]}" "$elapsed"
done

echo "gate_release: checks not runnable on this host remain named in their gate output"
echo "              (gate_package needs a Vulkan adapter; visual parity still needs a real"
echo "              GPU and the read-only target_look references, which are review inputs"
echo "              rather than automated checks)"
if [[ $failed -ne 0 ]]; then
    echo "gate_release: FAIL - $failed gate(s) failed, $skipped skipped" >&2
    exit 1
fi
echo "gate_release: PASS - ${#GATES[@]} gates ran, $skipped skipped"
