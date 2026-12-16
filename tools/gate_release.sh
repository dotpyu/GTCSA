#!/usr/bin/env bash
# GTCSA v0.2.6 release gate: compatibility entry point for tools/gate_full.sh.
#
# This file used to hold its own copy of the section 7 command list. Since
# tools/gate_full.sh now runs section 7, the double offline regeneration and the
# packaged/fresh-checkout runs itself, keeping a second copy here would execute
# those gates twice per run. It is therefore a thin alias: CI and any existing
# script can keep calling tools/gate_release.sh and get exactly one execution of
# every gate.
#
# Usage:
#   tools/gate_release.sh                # every gate, stop at the first failure
#   tools/gate_release.sh --keep-going   # run every gate, then report
#   tools/gate_release.sh --list         # print the gate commands
#   CARGO=/path/to/cargo tools/gate_release.sh
#
# Exit status: same as tools/gate_full.sh -- 0 every gate passed or explicitly
# environment-skipped, 1 a gate failed, 2 the checkout or a tool is unusable.

set -uo pipefail

ROOT_DIR="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.." && pwd)"

if [[ ! -x "$ROOT_DIR/tools/gate_full.sh" ]]; then
    echo "gate_release: tools/gate_full.sh is missing or not executable" >&2
    exit 2
fi

exec "$ROOT_DIR/tools/gate_full.sh" "$@"
