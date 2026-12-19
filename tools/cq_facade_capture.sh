#!/usr/bin/env bash
# Fixed-pose captures of the Chongqing Jiefangbei facade library.
#
# Runs the release binary on the Chongqing slice and writes four frames that
# cover the plaza frontage, the skyline, the monument stone/red bands and a
# street-level tower wall.  A host without a GPU re-enters under Xvfb and uses
# lavapipe (Mesa software Vulkan), so the frames are a geometry/material check,
# not a visual-parity verdict.
#
# Usage:
#   tools/cq_facade_capture.sh [--bin PATH] [--out DIR] [--tag before|after]
#
# The default output is captures/cq-facades/<tag>/; every frame's SHA-256 and
# the exact pose are written to capture_manifest.json so a report can cite the
# pixels without trusting the file name.
set -euo pipefail

ROOT=$(cd "$(dirname "$0")/.." && pwd)
BIN="${GTCSA_BIN:-$ROOT/target/release/GTCSA}"
OUT="$ROOT/captures/cq-facades/after"
TAG="after"

while [ $# -gt 0 ]; do
  case "$1" in
    --bin) BIN=$2; shift 2 ;;
    --out) OUT=$2; shift 2 ;;
    --tag) TAG=$2; shift 2 ;;
    *) echo "unknown argument: $1" >&2; exit 2 ;;
  esac
done

if [ -z "${DISPLAY:-}" ] && [ -z "${WAYLAND_DISPLAY:-}" ] && [ -z "${GTCSA_CQ_XVFB:-}" ]; then
  if command -v xvfb-run >/dev/null 2>&1; then
    echo "cq_facade_capture: no display; re-running under xvfb-run"
    exec env GTCSA_CQ_XVFB=1 xvfb-run -a --server-args="-screen 0 1280x720x24" "$0" \
      --bin "$BIN" --out "$OUT" --tag "$TAG"
  fi
  echo "cq_facade_capture: SKIP - no display and no xvfb-run" >&2
  exit 2
fi

if [ ! -x "$BIN" ]; then
  echo "missing release binary: $BIN" >&2
  echo "build it with: cargo build --locked --release -p GTCSA --bin GTCSA" >&2
  exit 2
fi

[ -n "${VK_ICD_FILENAMES:-}" ] || {
  for icd in /usr/share/vulkan/icd.d/lvp_icd.json /usr/share/vulkan/icd.d/lvp_icd.*.json; do
    [ -f "$icd" ] && export VK_ICD_FILENAMES="$icd" && break
  done
}

mkdir -p "$OUT"
MANIFEST="$OUT/capture_manifest.json"
first=1
printf '{\n  "tag": "%s",\n  "map": "chongqing_cbd",\n  "quality": "standard",\n  "tod": 17.9,\n  "captures": [\n' "$TAG" >"$MANIFEST"

capture() {
  local name=$1 pose=$2 args=$3
  local file="$OUT/$name.png"
  echo "cq_facade_capture: $name <- $pose"
  # shellcheck disable=SC2086
  "$BIN" --map chongqing_cbd --quality standard --screenshot "$file" \
    --screenshot-size 1280x720 --warmup 40 --tod 17.9 $args >"$OUT/$name.log" 2>&1
  if [ ! -s "$file" ]; then
    echo "cq_facade_capture: $name produced no frame (see $name.log)" >&2
    exit 1
  fi
  local sha
  sha=$(sha256sum "$file" | cut -d' ' -f1)
  [ $first -eq 1 ] || printf ',\n' >>"$MANIFEST"
  first=0
  printf '    {"name": "%s", "pose": "%s", "file": "%s", "sha256": "%s"}' \
    "$name" "$pose" "$(basename "$file")" "$sha" >>"$MANIFEST"
}

capture plaza "spawn eye, 14 m south of the monument" ""
capture skyline "plaza south edge looking north across the towers" \
  "--cam-pos 352,98,800 --look-at 420,170,520"
capture monument "9 m south-east of the cenotaph, stone and red bands" \
  "--cam-pos 360,86,706 --look-at 352.8,96,696.7"
capture tower "street level under the 时代广场 curtain wall" \
  "--cam-pos 300,102,640 --look-at 353,140,594"

printf '\n  ]\n}\n' >>"$MANIFEST"
echo "cq_facade_capture: wrote $(ls "$OUT"/*.png | wc -l) frames -> $OUT"
