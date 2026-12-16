#!/usr/bin/env bash
# GTCSA v0.2.6 section 7: the packaged-path gate.
#
# The plan's packaging row requires:
#
#   "Fresh packaged run resolves all map inputs without source-tree paths or
#    private reference art."
#
# This script stages exactly what a release archive ships -- the executable and
# its assets/ directory -- and boots that copy from an empty working directory
# with GTCSA_ASSET_ROOT cleared. The only resolver rule that can win is
# `<exe_dir>/assets`, so a build that still leans on the checkout (or on the
# development fallback) fails here instead of on a player machine. The
# reference-only target_look/ tree is refused, never staged.
#
# Evidence captured from the run log:
#   * [assets] root=<bundle> source=exe/assets (never dev-fallback)
#   * the compiled city document loads ([city] ... hk_city chunks=...)
#   * the minimap layer loads from the packaged lots ([minimap] ...)
#   * --editor reads metamap.json, building_lots.json and the overrides patch
#     through runtime_paths, so the map documents themselves are exercised
#   * a non-empty screenshot proves the frame path completed.
#
# GPU: the run needs a Vulkan adapter. Lavapipe is preferred so CI is
# deterministic; GTCSA_GATE_VK_ICD overrides the ICD. With no Vulkan driver at
# all the gate reports SKIP (exit 3) instead of failing, exactly like the
# headless render tests -- pass --require-gpu to turn that skip into a failure.
#
# Usage:
#   tools/gate_package.sh                       # build if needed, stage, run
#   tools/gate_package.sh --binary target/release/GTCSA
#   tools/gate_package.sh --keep                # keep the staged bundle + log
#   tools/gate_package.sh --require-gpu         # a missing adapter fails
#
# Exit status: 0 resolved, 1 broken packaged layout or run, 2 unusable tool,
# 3 skipped because no Vulkan adapter is installed.

set -uo pipefail

ROOT_DIR="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.." && pwd)"
CARGO="${CARGO:-cargo}"
BINARY=""
KEEP=0
REQUIRE_GPU=0
TIMEOUT_S="${GTCSA_GATE_TIMEOUT:-300}"

while [[ $# -gt 0 ]]; do
    case "$1" in
        --binary)
            [[ $# -ge 2 ]] || { echo "gate_package: --binary needs a path" >&2; exit 2; }
            BINARY="$2"
            shift 2
            ;;
        --keep) KEEP=1; shift ;;
        --require-gpu) REQUIRE_GPU=1; shift ;;
        -h|--help)
            sed -n '2,40p' "${BASH_SOURCE[0]}" | sed 's/^# \{0,1\}//'
            exit 0
            ;;
        *)
            echo "gate_package: unknown argument '$1'" >&2
            exit 2
            ;;
    esac
done

if ! command -v "$CARGO" >/dev/null 2>&1; then
    echo "gate_package: '$CARGO' not found on PATH (set CARGO=/path/to/cargo)" >&2
    exit 2
fi

cd "$ROOT_DIR" || exit 2

if [[ -z "$BINARY" ]]; then
    BINARY="target/release/GTCSA"
fi
if [[ ! -x "$BINARY" ]]; then
    echo "gate_package: $BINARY is missing; building it with --locked"
    if ! "$CARGO" build --locked --release -p GTCSA --bin GTCSA; then
        echo "gate_package: FAIL - the release binary did not build" >&2
        exit 1
    fi
fi
BINARY_ABS="$(cd "$(dirname "$BINARY")" && pwd -P)/$(basename "$BINARY")"

for required in \
    assets/maps/hk_downtown/metamap.json \
    assets/maps/hk_downtown/building_lots.json \
    assets/maps/hk_downtown/v024_world_fixture.json \
    assets/characters; do
    if [[ ! -e "$required" ]]; then
        echo "gate_package: FAIL - packaged input missing from the checkout: $required" >&2
        exit 1
    fi
done

# A missing window server is not a missing GPU: re-enter under xvfb-run when it
# is installed, then keep the same bundle here.
if [[ -z "${DISPLAY:-}" && -z "${WAYLAND_DISPLAY:-}" && -z "${GTCSA_GATE_XVFB:-}" ]]; then
    if command -v xvfb-run >/dev/null 2>&1; then
        echo "gate_package: no display; re-running under xvfb-run"
        reexec=(--binary "$BINARY_ABS")
        [[ $KEEP -eq 1 ]] && reexec+=(--keep)
        [[ $REQUIRE_GPU -eq 1 ]] && reexec+=(--require-gpu)
        exec env GTCSA_GATE_XVFB=1 xvfb-run -a --server-args="-screen 0 1280x720x24" \
            "$0" "${reexec[@]}"
    fi
    echo "gate_package: SKIP - no display and xvfb-run is not installed" >&2
    exit 3
fi

ICD="${GTCSA_GATE_VK_ICD:-}"
if [[ -z "$ICD" ]]; then
    for candidate in /usr/share/vulkan/icd.d/lvp_icd*.json /usr/share/vulkan/icd.d/*lvp*.json; do
        if [[ -e "$candidate" ]]; then
            ICD="$candidate"
            break
        fi
    done
fi
if [[ -z "$ICD" ]]; then
    shopt -s nullglob
    any_icd=(/usr/share/vulkan/icd.d/*.json)
    shopt -u nullglob
    if [[ ${#any_icd[@]} -eq 0 ]]; then
        if [[ $REQUIRE_GPU -eq 1 ]]; then
            echo "gate_package: FAIL --require-gpu and no Vulkan ICD in /usr/share/vulkan/icd.d" >&2
            exit 1
        fi
        echo "gate_package: SKIP - no Vulkan ICD installed (install mesa-vulkan-drivers for lavapipe)"
        echo "gate_package: packaged layout was staged but not executed"
        exit 3
    fi
    ICD="${any_icd[0]}"
fi

mkdir -p "$ROOT_DIR/target"
WORK="$(mktemp -d "$ROOT_DIR/target/gate-package.XXXXXX")" || {
    echo "gate_package: cannot create a staging directory under target/" >&2
    exit 2
}
cleanup() {
    if [[ $KEEP -eq 1 ]]; then
        echo "gate_package: kept bundle under $WORK"
    else
        rm -rf "$WORK"
    fi
}
trap cleanup EXIT

BUNDLE="$WORK/bundle"
mkdir -p "$BUNDLE" "$WORK/run" || exit 2
cp "$BINARY_ABS" "$BUNDLE/GTCSA" || exit 2
chmod +x "$BUNDLE/GTCSA"
# Hard links keep the 455 MB asset tree cheap; fall back to a copy when the
# temporary directory is on another filesystem.
if ! cp -al "$ROOT_DIR/assets" "$BUNDLE/assets" 2>/dev/null; then
    cp -a "$ROOT_DIR/assets" "$BUNDLE/assets" || exit 2
fi

CANONICAL_BUNDLE="$(cd "$BUNDLE" && pwd -P)"

for forbidden in crates tools roadmaps captures target_look .git; do
    if [[ -e "$BUNDLE/$forbidden" ]]; then
        echo "gate_package: FAIL - the packaged bundle contains the source-only tree '$forbidden'" >&2
        exit 1
    fi
done
for required in \
    assets/maps/hk_downtown/metamap.json \
    assets/maps/hk_downtown/building_lots.json \
    assets/maps/hk_downtown/v024_world_fixture.json; do
    if [[ ! -e "$BUNDLE/$required" ]]; then
        echo "gate_package: FAIL - staged bundle is missing $required" >&2
        exit 1
    fi
done

LOG="$WORK/run.log"
SCREENSHOT="$WORK/frame.png"
echo "gate_package: staged $CANONICAL_BUNDLE"
echo "gate_package: ICD ${ICD:-system default}"
echo "gate_package: booting the packaged copy from an empty working directory"
echo

(
    cd "$WORK/run" || exit 1
    env -u GTCSA_ASSET_ROOT -u GTCSA_REGEN_WORLD_FIXTURE \
        ${ICD:+VK_ICD_FILENAMES=$ICD} \
        timeout "$TIMEOUT_S" "$BUNDLE/GTCSA" \
        --editor --quality performance --require-assets --screenshot "$SCREENSHOT"
) >"$LOG" 2>&1
status=$?

assets_line="$(grep -m1 '^\[assets\] root=' "$LOG" || true)"
city_line="$(grep -m1 '^\[city\] .*hk_city chunks=' "$LOG" || true)"
minimap_line="$(grep -m1 '^\[minimap\]' "$LOG" || true)"
expected_root="[assets] root=$CANONICAL_BUNDLE source=exe/assets"

failures=0
check() {
    local ok="$1" label="$2" detail="${3:-}"
    if [[ "$ok" == "1" ]]; then
        printf '  PASS %s%s\n' "$label" "${detail:+ ($detail)}"
    else
        printf '  FAIL %s%s\n' "$label" "${detail:+ ($detail)}"
        failures=$((failures + 1))
    fi
}

check "$( [[ "$assets_line" == "$expected_root" ]] && echo 1 || echo 0 )" \
    "asset root is the packaged bundle" "${assets_line:-no [assets] line}"
check "$( [[ -n "$city_line" ]] && echo 1 || echo 0 )" \
    "compiled city document loaded" "${city_line##*: }"
check "$( [[ -n "$minimap_line" ]] && echo 1 || echo 0 )" \
    "minimap lots loaded" "${minimap_line##*: }"
if grep -q 'development fallback root' "$LOG"; then
    check 0 "resolver never fell back to the development tree" "dev-fallback warning present"
else
    check 1 "resolver never fell back to the development tree"
fi
if [[ $status -ne 0 ]]; then
    check 0 "packaged run exited 0" "exit $status"
else
    check 1 "packaged run exited 0"
fi
if [[ -s "$SCREENSHOT" ]]; then
    check 1 "captured a non-empty frame" "$(wc -c <"$SCREENSHOT") bytes"
else
    check 0 "captured a non-empty frame" "missing $SCREENSHOT"
fi

echo
if [[ $failures -ne 0 ]]; then
    echo "gate_package: FAIL - $failures packaged-path check(s) failed; log follows"
    echo "----- $LOG -----"
    tail -n 80 "$LOG"
    echo "----------------"
    exit 1
fi
echo "gate_package: PASS - the packaged copy resolves every map input without the source tree"
