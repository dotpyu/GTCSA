#!/usr/bin/env bash
# GTCSA full release gate: every workspace test, unchanged.
#
# This is the release gate. tools/gate_quick.sh only selects a subset for the
# iteration loop; nothing is removed from this command.
#
# Extra arguments are passed to libtest, e.g.:
#   tools/gate_full.sh -- --nocapture
#   tools/gate_full.sh -- mesh_destruction
#
# GPU-dependent render tests (lavapipe / flat capture) skip themselves when no
# adapter is available, so a pass on a headless machine is not a visual pass.

set -uo pipefail

ROOT_DIR="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.." && pwd)"
CARGO="${CARGO:-cargo}"

if ! command -v "$CARGO" >/dev/null 2>&1; then
    echo "gate_full: '$CARGO' not found on PATH (set CARGO=/path/to/cargo)" >&2
    exit 2
fi

cd "$ROOT_DIR" || exit 2

echo "gate_full: cargo test --workspace (526 tests at a74ae3f)"
echo

start=$SECONDS
"$CARGO" test --workspace "$@"
status=$?
echo
echo "gate_full: finished in $((SECONDS - start))s (exit $status)"
exit "$status"
