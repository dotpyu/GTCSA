#!/usr/bin/env bash
# GTCSA quick incremental QA gate.
#
# Runs the risk-ranked subset of the workspace tests listed in
# tools/gate_quick_tests.txt (~26% of the 696-test full suite) and fails on the
# first semantic problem it finds: a failing test, a filter that matches fewer
# tests than it was selected for, or a filter that matches nothing at all.
#
# This is the iteration gate only. The release gate is tools/gate_full.sh
# (`cargo test --workspace`); the full suite is never reduced by this script.
#
# The workspace is built once with `cargo test --no-run`, then each manifest row
# runs the matching test binary directly. That keeps the fixed cost of the gate
# at one build instead of one `cargo` process per filter.
#
# Usage:
#   tools/gate_quick.sh              # build, run the selection, print the count
#   tools/gate_quick.sh --list       # print the selection without building
#   CARGO=/path/to/cargo tools/gate_quick.sh
#
# Exit status: 0 all selected tests passed, 1 a test or selection check failed,
# 2 the manifest, the toolchain or the target layout is unusable.

set -uo pipefail

ROOT_DIR="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.." && pwd)"
MANIFEST="$ROOT_DIR/tools/gate_quick_tests.txt"
CARGO="${CARGO:-cargo}"
# Denominator for the coverage line. Keep it in step with `cargo test
# --workspace`: the quick gate reports what share of the real suite it ran.
FULL_SUITE=696

LIST_ONLY=0
if [[ "${1:-}" == "--list" ]]; then
    LIST_ONLY=1
elif [[ $# -gt 0 ]]; then
    echo "gate_quick: unknown argument '$1' (only --list is supported)" >&2
    exit 2
fi

if [[ ! -f "$MANIFEST" ]]; then
    echo "gate_quick: manifest not found: $MANIFEST" >&2
    exit 2
fi
if ! command -v "$CARGO" >/dev/null 2>&1; then
    echo "gate_quick: '$CARGO' not found on PATH (set CARGO=/path/to/cargo)" >&2
    exit 2
fi

cd "$ROOT_DIR" || exit 2

trim() {
    local value="$1"
    value="${value#"${value%%[![:space:]]*}"}"
    value="${value%"${value##*[![:space:]]}"}"
    printf '%s' "$value"
}

declare -a P_PKG=() P_TARGET=() P_FILTER=() P_EXPECTED=() P_NOTE=()
while IFS='|' read -r raw_pkg raw_target raw_filter raw_expected raw_note; do
    case "$(trim "$raw_pkg")" in
        '' | '#'*) continue ;;
    esac
    pkg="$(trim "$raw_pkg")"
    target="$(trim "$raw_target")"
    expected="$(trim "$raw_expected")"
    if ! [[ "$expected" =~ ^[0-9]+$ ]]; then
        echo "gate_quick: bad expected count '$expected' in: $raw_pkg|$raw_target|$raw_filter" >&2
        exit 2
    fi
    case "$target" in
        lib | bin:* | test:*) ;;
        *)
            echo "gate_quick: bad target '$target' (use lib, bin:<name> or test:<name>)" >&2
            exit 2
            ;;
    esac
    P_PKG+=("$pkg")
    P_TARGET+=("$target")
    P_FILTER+=("$(trim "$raw_filter")")
    P_EXPECTED+=("$expected")
    P_NOTE+=("$(trim "$raw_note")")
done < "$MANIFEST"

if [[ ${#P_PKG[@]} -eq 0 ]]; then
    echo "gate_quick: manifest has no test rows" >&2
    exit 2
fi

expected_total=0
for count in "${P_EXPECTED[@]}"; do
    expected_total=$((expected_total + count))
done

if [[ $LIST_ONLY -eq 1 ]]; then
    echo "gate_quick: selection from tools/gate_quick_tests.txt"
    echo
    for i in "${!P_PKG[@]}"; do
        printf '  %-22s %-14s %-72s %3s  %s\n' \
            "${P_PKG[$i]}" "${P_TARGET[$i]}" "${P_FILTER[$i]:-(all)}" \
            "${P_EXPECTED[$i]}" "${P_NOTE[$i]}"
    done
    echo
    echo "gate_quick: ${expected_total} tests selected in ${#P_PKG[@]} filtered runs (full suite: $FULL_SUITE)"
    exit 0
fi

echo "gate_quick: GTCSA incremental gate (manifest: tools/gate_quick_tests.txt)"
echo "gate_quick: building the workspace test binaries once"

build_json="$(mktemp)"
trap 'rm -f "$build_json"' EXIT

# Cargo's progress goes to stderr; leave it attached so a cold build is not
# silent. Only the JSON artifact stream is captured.
if ! "$CARGO" test --workspace --no-run --message-format=json >"$build_json"; then
    echo "gate_quick: FAIL - the workspace test binaries did not build" >&2
    exit 1
fi

# Map "<package>|<kind>|<target name>" -> test binary, from cargo's artifact
# stream. The package name is the crate directory name, which is what local
# `path+file:///...#<version>` package ids do not carry.
declare -A EXE=() LIB_NAME=()
while IFS= read -r line; do
    [[ $line == *'"executable":"'* ]] || continue
    pkg=""
    kind=""
    name=""
    exe=""
    [[ $line =~ \"manifest_path\":\"([^\"]*)/Cargo.toml\" ]] && pkg="${BASH_REMATCH[1]##*/}"
    [[ $line =~ \"kind\":\[\"([^\"]*)\"\] ]] && kind="${BASH_REMATCH[1]}"
    [[ $line =~ \"target\":\{[^}]*\"name\":\"([^\"]*)\" ]] && name="${BASH_REMATCH[1]}"
    [[ $line =~ \"executable\":\"([^\"]*)\" ]] && exe="${BASH_REMATCH[1]}"
    [[ -z "$pkg" || -z "$exe" ]] && continue
    # `cargo test` also emits the plain app binary (built for `CARGO_BIN_EXE_*`
    # in integration tests). It sits directly at target/<profile>/<name> and
    # boots the game instead of running a libtest harness, and cargo's artifact
    # order is not stable, so never let it overwrite the harness entry.
    exe_rel="${exe#"$ROOT_DIR"/target/}"
    if [[ "$exe_rel" != */*/* && "$(basename "$exe")" == "$name" ]]; then
        continue
    fi
    EXE["$pkg|$kind|$name"]="$exe"
    [[ "$kind" == "lib" ]] && LIB_NAME["$pkg"]="$name"
done < "$build_json"

echo

selected=0
failed_rows=0
drift_rows=0
declare -a failure_log=()

for i in "${!P_PKG[@]}"; do
    pkg="${P_PKG[$i]}"
    target="${P_TARGET[$i]}"
    filter="${P_FILTER[$i]}"
    expected="${P_EXPECTED[$i]}"

    case "$target" in
        lib) key="$pkg|lib|${LIB_NAME[$pkg]:-}" ;;
        bin:*) key="$pkg|bin|${target#bin:}" ;;
        test:*) key="$pkg|test|${target#test:}" ;;
    esac
    exe="${EXE[$key]:-}"
    if [[ -z "$exe" || ! -x "$exe" ]]; then
        echo "gate_quick: FAIL - no test binary for $pkg / $target" >&2
        echo "gate_quick: manifest row: $pkg | $target | $filter" >&2
        exit 2
    fi

    start_ms=$(date +%s%3N)
    if [[ -n "$filter" ]]; then
        output="$("$exe" "$filter" 2>&1)"
    else
        output="$("$exe" 2>&1)"
    fi
    status=$?
    elapsed_ms=$(( $(date +%s%3N) - start_ms ))

    summary="$(printf '%s\n' "$output" | grep -E '^test result:' | tail -n 1)"
    passed="$(printf '%s\n' "$summary" | sed -nE 's/^test result: [A-Za-z]+\. ([0-9]+) passed;.*/\1/p')"
    failed="$(printf '%s\n' "$summary" | sed -nE 's/^test result: [A-Za-z]+\. [0-9]+ passed; ([0-9]+) failed;.*/\1/p')"
    passed="${passed:-0}"
    failed="${failed:-0}"

    selected=$((selected + passed))

    verdict="ok"
    if [[ $status -ne 0 || $failed -ne 0 ]]; then
        verdict="FAIL"
        failed_rows=$((failed_rows + 1))
        failure_log+=("$(printf '%s\n' "$output" \
            | grep -E '^(test .* FAILED|failures:|-{4} .* stdout -{4}|thread .* panicked)' \
            | head -n 20)")
    elif [[ $passed -eq 0 ]]; then
        verdict="NO MATCH"
        drift_rows=$((drift_rows + 1))
    elif [[ $passed -lt $expected ]]; then
        verdict="DRIFT (expected $expected)"
        drift_rows=$((drift_rows + 1))
    elif [[ $passed -gt $expected ]]; then
        verdict="+$((passed - expected)) newly selected"
    fi

    printf '  %-22s %-14s %-72s %3d/%3d %6d ms  %s\n' \
        "$pkg" "$target" "${filter:-(all)}" "$passed" "$expected" "$elapsed_ms" "$verdict"

    if [[ "$verdict" == "FAIL" ]]; then
        printf '%s\n' "$output" | grep -E '^(test .* FAILED|test result:)' | sed 's/^/      /'
    fi
done

echo
if [[ $failed_rows -gt 0 ]]; then
    echo "gate_quick: $failed_rows failing selection group(s):"
    for entry in "${failure_log[@]}"; do
        [[ -n "$entry" ]] && printf '%s\n' "$entry" | sed 's/^/  /'
    done
    echo
fi

pct="$(awk -v a="$selected" -v b="$FULL_SUITE" 'BEGIN { printf "%.1f", (a / b) * 100 }')"
echo "gate_quick: selected $selected tests (manifest expects at least $expected_total) = ${pct}% of the ${FULL_SUITE}-test full suite"

if [[ $failed_rows -gt 0 || $drift_rows -gt 0 ]]; then
    echo "gate_quick: FAIL - $failed_rows failing group(s), $drift_rows selection drift(s)"
    echo "gate_quick: fix the failures or re-rank tools/gate_quick_tests.txt; do not skip tests"
    exit 1
fi

echo "gate_quick: PASS"
echo "gate_quick: the release gate is still tools/gate_full.sh (cargo test --workspace)"
exit 0
