#!/usr/bin/env bash
# v0.2.5 W0 baseline harness (Gate A): reproducible captures, stats runs and soak.
#
# Usage:
#   GTCSA_BIN=target/release/GTCSA VK_ICD_FILENAMES=/path/lvp_icd.json \
#     tools/w0_baseline_run.sh [captures|soak|all]
#
# All output lands in a gitignored `v0.2.5-baseline/` directory. The script never
# edits game state or assets; it only runs the release binary with the flags
# recorded in docs/v0.2.5-w0-baseline.md.
set -u

ROOT=$(cd "$(dirname "$0")/.." && pwd)
OUT="$ROOT/v0.2.5-baseline"
BIN="${GTCSA_BIN:-$ROOT/target/release/GTCSA}"
WARMUP_CAP="${WARMUP_CAP:-120}"
SOAK_SECS="${SOAK_SECS:-600}"
CASES="${1:-all}"

mkdir -p "$OUT/logs" "$OUT/captures"

if [ ! -x "$BIN" ]; then
  echo "missing release binary: $BIN" >&2
  echo "build it with: cargo build --release -p GTCSA --bin GTCSA" >&2
  exit 1
fi

echo "binary : $BIN"
echo "display: ${DISPLAY:-<unset>}"
echo "icd    : ${VK_ICD_FILENAMES:-<default>}"

# One screenshot capture: name, then the remaining flags.
capture() {
  local name=$1
  shift
  echo "== capture $name"
  timeout 400 "$BIN" --gta --quality performance \
    --screenshot "$OUT/captures/$name.png" "$@" \
    >"$OUT/logs/capture_$name.log" 2>&1
  echo "   exit=$? log=$OUT/logs/capture_$name.log"
}

# One timed stats run: name, seconds, then the remaining flags.
stats_run() {
  local name=$1
  local secs=$2
  shift 2
  echo "== stats $name (${secs}s)"
  timeout "$secs" stdbuf -oL -eL "$BIN" --gta --quality performance --stats "$@" \
    >"$OUT/logs/$name.log" 2>&1
  echo "   log=$OUT/logs/$name.log windows=$(grep -c '^\[stats\]' "$OUT/logs/$name.log" 2>/dev/null || echo 0)"
}

if [ "$CASES" = "captures" ] || [ "$CASES" = "all" ]; then
  capture hero_default
  capture tram_wide --warmup "$WARMUP_CAP" --cam-pos -40,5,-9.2 --cam-yaw 1.5708 --cam-pitch -0.12
  capture storefront_bays --warmup 80 --cam-pos -57,2.3,-11 --cam-yaw 1.35 --cam-pitch -0.03
  capture police_patrol --gta-police-demo patrol
  capture police_heat1_approach --gta-heat 1 --hud --warmup 220
  capture heat_after_burst --hud --test-tracer --warmup 40
  capture police_sustained_heat --hud --test-tracer --warmup 200
  capture city_seam --warmup 60 --cam-pos -140,3,-20 --cam-yaw 1.5708 --cam-pitch -0.04
  capture city_trial --warmup 60 --cam-pos -270,3,-130 --cam-yaw 2.0 --cam-pitch -0.04
fi

if [ "$CASES" = "soak" ] || [ "$CASES" = "all" ]; then
  stats_run soak_stationary "${SOAK_SECS}"
  stats_run soak_event "${SOAK_SECS}" --test-tracer
fi
