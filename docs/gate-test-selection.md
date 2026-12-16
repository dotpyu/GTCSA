# GTCSA — Quick Gate Test Selection (v0.2.4, re-baselined for v0.2.6)

| Field | Value |
|---|---|
| Document | Quick gate test selection and verification record |
| Baseline | `v0.2.6` Wave 1 @ `a900c85` (originally `main` @ `a74ae3fd1bf0afc55190572fbe39f0481b9f2df5`) |
| Owner | QA Engineer |
| Working branch | `v026/w2-gates` (not merged into `main`, not tagged) |
| Date | 2026-12-16 |
| Status | Active — re-baselined against the live suite and wired to section 7 of the v0.2.6 plan |
| Companion files | `tools/gate_quick.sh`, `tools/gate_quick_tests.txt`, `tools/gate_full.sh`, `tools/gate_regen.sh`, `tools/gate_package.sh` |
| Full suite | 696 discovered, 689 passing, 7 `#[ignore]`d, `cargo test --workspace`, unchanged and still the release gate |

## 0. Denominators (read this before quoting a test count)

Four numbers have been used for this suite: 526 (v0.2.4 `main`), 566 and 679
(intermediate trees) and 696. They are not in conflict; they are different
trees. The live suite on the v0.2.6 Wave 1 base (`a900c85`) is:

| Measurement | Command | Value |
|---|---|---|
| Discovered tests | `cargo test --workspace`, all `test result:` lines | 696 |
| Passing tests | same run, `passed` field summed | 689 |
| Ignored tests | same run, `ignored` field summed | 7 |

The 7 ignored tests are the six intentionally red W2 specs from `0135b40`
(`lane_graph` 1, `metamap/spatial_index` 1, `metamap/traffic_ai` 3,
`vehicles/registry` 1) plus the V repro harness in `vehicles/registry`. They are
listed by `#[ignore]` reason in the source and are never counted as passing:
`tools/gate_quick.sh` prints them, `tools/gate_full.sh` fails if the ignored
count grows, and the manifest pins `<passed>+<ignored>` per row.

`tools/gate_full.sh` asserts 689/7/696 and the quick gate uses 689 as its
percentage denominator, so this document, the manifest and the scripts can no
longer drift apart silently.

---

## 1. Scope and contract

The quick gate is a **selection**, not a reduction:

- No test is deleted, renamed, `#[ignore]`d, or feature-gated. All 689 passing
  and 7 ignored tests still exist in the tree and still run in the release gate.
- `tools/gate_quick.sh` also runs the cheap commands of the plan's section 7 gate
  (`build_hk_metamap.py --check`, `build_hk_chunks.py --check`,
  `validate_plan_v026.py`, `export_plan_v026_svg.py --check`,
  `cargo fmt --all -- --check`) and the three plan bin filters
  (`city_chunks::`, `metamap::`, `lane_graph::`) as manifest rows.
- `tools/gate_full.sh` (section 7 + double regeneration + packaged run) stays the release
  gate. The quick gate is only the day-to-day iteration loop.
- Selection was made by risk: every group maps to a contract that has either regressed
  before in this repo or is expensive to debug after the fact (asset layout, rig/skeleton
  contract, suspension geometry, the 420/420 vitals rule, map seams and colliders, editor
  revisions, the v3 wire protocol, render-path selection, deterministic map output).
- The gate is additive: adding a row to the manifest can only add coverage.

## 2. How to run

```bash
tools/gate_quick.sh              # plan section 7 fast checks, then the 304 selected tests
tools/gate_quick.sh --list       # print the selection and the expected count, no build
tools/gate_full.sh               # release gate: section 7 + double regen + packaged run
cargo test --workspace           # identical to the workspace step of gate_full.sh
```

`tools/gate_quick.sh`:

1. runs the cheap section 7 static commands (both plan `--check`s, the W0
   validator and exporter, `cargo fmt --check`) and fails before compiling if one
   fails,
2. builds every workspace test binary once with `cargo test --workspace --no-run`
   (so a cold sandbox pays the compile cost once, not once per filter),
3. resolves each manifest row to its test binary from cargo's JSON artifact stream,
4. runs the binary directly with the row's libtest filter and `--nocapture`, so a
   self-skipped test (`skip <name>: no software adapter`) is reported as an
   environment skip instead of a pass, and
5. prints `passed/expected`, per-row wall time, the ignored and environment-skip
   ledgers, and a final `selected N executed tests = x% of 689`.

It exits non-zero when a test fails **or** when the selection drifts (a filter matches
fewer tests than the manifest expects, matches nothing, or its ignored count changes).
A failing plan `--check`, validator, exporter or `cargo fmt` also fails the gate (exit 1).
Exit code 2 means the manifest, the toolchain, or a test target is unusable.

Requirements: bash ≥ 4 (associative arrays) and GNU `date` for the millisecond timings
(Linux, WSL, or Git Bash). `CARGO=/path/to/cargo` and `PYTHON=/path/to/python3` override
the binaries.

### Manifest format

`tools/gate_quick_tests.txt`, one row per filtered run:

```text
<package> | <target> | <libtest filter> | <expected tests> | <why it is selected>
```

`<target>` is `lib`, `bin:<name>` or `test:<name>`. An empty filter means "every test in that
target" (used for the `engine_render` `flat` integration target). The expected count is the
drift guard: fewer matches than expected fails the gate, more matches is reported as
`+N newly selected` but does not fail.

## 3. Selected groups (304 tests, 44.1%)

60 filtered runs, 304 passing tests (7 ignored tests pinned as well, never counted
as passing). Group columns: rows in the manifest, tests selected.

| # | Group | Rows | Tests | What it locks down |
|---|---|---|---|---|
| 1 | Asset path resolution and fallback character | 5 | 10 | `runtime_paths` resolution order (packaged root, `assets/`, CLI flag vs env vs dev fallback, unresolved-only reporting), packaged-layout character load, asset preflight over every shipped character GLB, per-file preflight failures, player rig is never `None` |
| 2 | Character rig, material and attachment scale | 8 | 24 | 1.80 m rig height, 17-bone contract for every authored/converted/fixer/police character, anim LOD bands and half-band reskin cadence, walk-kit phase keys, attachment manifest/budget, socket bone indices, socket scale about the bone origin, world boxes staying human scale, palette bake determinism, ORM channel packing, selector tile repaint, selector coverage, preset socket scaling |
| 3 | Vehicle registry, drivability, suspension | 2 | 29 | every vehicle kind drivable, parked/police anchors enterable, GLB loads, slot budget, despawn/return, static contact on y=0, bump/rebound clamps, high-speed turn wheel separation, the Caiman dislodged-tyre regression, drive prompt hull test, taxi drive/turn/bollard, carjack heat, bail-out scrape damage, burnt hull explosion, impact dents, per-corner suspension in the render pose (2 ignored: 1 red W2 spec, 1 V repro harness) |
| 4 | GTA vitals: 420 HP / 420 armor and respawn | 7 | 8 | start at 420/420, respawn restores 420 armor, damage absorption order through 420 armor, vitals are run state and never persisted, bomb mode keeps 100 HP, profile store defaults and reopen, respawn health override |
| 5 | Map seams, colliders, anchors, deterministic regeneration | 26 | 177 | the plan's three bin filters (`city_chunks::` 105, `metamap::` 39, `lane_graph::` 10) plus the individual seam, collider-top, two-layer bridge, routing, parking, mission stop order, legacy lot id, anchor table, two byte-identical compiles, committed fixture match, 10×6 grid, hero rows, v0.2.1/v0.2.2 anchors, hero bounds, chunk coverage, LOD1 footprint, road id/edge integrity, lane surface, lane clearance, turn radius, graph connectivity, nearest-lane snapping and GTA anchor/spawn rows (5 ignored: the red W2 specs) |
| 6 | Editor override round-trip and revision invalidation | 1 | 10 | canonical schema round-trip, sorted ops and canonical values, tombstone deletes, duplicate id rejection, stale base revision rejection, unknown target/revision rejection, parser rejection of unknown kinds/ops/members, NaN/non-positive scale rejection, degenerate roadway, district/road-class taxonomy |
| 7 | Flat and HDR render paths | 7 | 10 | default render path is HDR PBR, both variants construct, quality preset table/clamping/hot-swap targets, every WGSL shader parses and validates, flat pipeline on a software adapter, flat path declares no shadow/GI/volumetric bindings, lavapipe flat capture. On a host with no Vulkan adapter these self-skip and the gate reports them as environment skips |
| 8 | Network protocol v3 | 1 | 19 | mode/raid/GTA/gunrace payload round-trips, v3 keeps RAID separate from game modes, extraction points/states, raid drops and server-time countdown, stash defaults, 10-byte appearance mirror, legacy zero arrays, presence defaults, vehicle/player state frames with and without a vehicle |
| 9 | Weapons and ballistics | 1 | 10 | fire modes, semi-auto fresh-press rule, 3-round burst, reload stages/progress, heat jam and clearing, fire-rate limits with jamming disabled, extended mag, suppressor/AP flags, ballistic speed ratios |
| 10 | Physics core | 2 | 7 | vehicle mass/COM, one-tick force/torque, wheel ray hull filtering, pose reset, static clearance, injury movement tiers, limp clamp |

## 4. Deferred to the full gate (385 passing tests)

| Area | Deferred tests | Why it is not in the quick gate |
|---|---|---|
| Game modes (`modes`: raid, hunt, siege, gunrace, transport, missions, bribes, heat tiers) | 70 | Mode rules change per feature branch and are covered by the mode owner's own runs; the vitals/420 and persistence rows above are the cross-mode invariants |
| `map_hk_cyberpunk` remainder (authored geometry, v0.2.1 anchors, remaining v0.2.2 modules) | 31 | Authored map content changes less often than the road graph and anchor tables |
| `v023_integration_tests` | 20 | End-to-end integration walks; run before merge/release |
| `menu` | 19 | Presentation/settings, no simulation risk |
| `bots` | 15 | AI behaviour; tuned by gameplay, verified with the full gate |
| `character_custom` remainder (wire layout, serde, palette cache/caps) | 13 | Appearance wire format is covered indirectly by the protocol rows; the rig/attachment rows above cover the visual contract |
| `vehicles` remainder (`camera`, `prop_impact`) | 12 | Presentation camera and prop reactions |
| `engine_render` remainder (`minimap` 10, `hud` 7, `culling` 6, `lod` 6, `streaming` 6, `text` 6, `quality` 4, `mesh` 3) | 48 | UI/HUD, culling and streaming heuristics; the render-path and shader-validation rows above catch build-breaking changes |
| `minimap_data` | 8 | HUD data |
| `player` remainder | 8 | Localised health details beyond the respawn/override row |
| `police_response` | 8 | Response spawner flavour |
| `engine_physics` remainder (`mesh_destruction` 7, `voxel_wall` 3, `destruction` 1) | 11 | Destruction detail; impact damage is covered from the vehicle side |
| `hud_view` | 6 | Presentation |
| `character_demo_tests`, `net_client`, `vehicle_glb` | 15 | Demo harness, socket client, GLB authoring details |
| `engine_audio` | 5 | No audio device in headless runs; structural assertions only |
| `acoustics`, `icon_assets`, `remote_players` | 9 | Zone acoustics, icons, remote avatar mirroring |
| `engine_core::math` | 1 | Single scalar helper |

This table is the v0.2.4 accounting and is kept for the reasoning, not as a sum: the
`city_chunks`, `metamap` and `lane_graph` remainders it used to defer are now selected
through the plan's section 7 filters, and the wave-1 district/plan additions grew the
suite. The authoritative deferred figure is 689 − 304 = **385 passing tests** (plus the 7
ignored tests, which are listed separately and never counted as passing).

The quick gate also does not replace the capture workflow. On a machine without a Vulkan
adapter the three `engine_render` `flat` tests print `skip ...: no software adapter`; the
gate reports those as **environment skips**, not passes, so a green quick gate means "the
flat path's structure is intact", not "the flat path renders". Visual sign-off still needs
`--screenshot` on a GPU or lavapipe host.

## 5. Why the 44% cut is safe for iteration

1. **The kept tests are the ones that invalidate a build, not the ones that describe it.**
   Asset resolution, the skeleton/attachment contract, suspension numbers, the 420/420 rule,
   seam/collider agreement, editor revision rejection, protocol round-trips and shader
   validation are all "everything downstream is wrong if this breaks" checks.
2. **Cheap, deterministic invariants are over-represented.** Byte-identical map compiles and
   fixture comparisons, wire round-trips and canonical editor schemas are the cheapest way to
   catch a silent format change; they cost milliseconds and stay in.
3. **The deferred tests are mostly presentation, single-mode rules, and integration walks.**
   A HUD label or a raid timer failing does not block a gameplay or rendering branch from
   iterating, and those suites are re-run by the full gate before anything merges.
4. **Nothing is relaxed.** The gate adds no `#[ignore]`, no feature flag, and no assertion
   change; the full suite is the same command it was before this document existed.
5. **Drift is a failure, not a warning.** If a rename or a refactor drops a selected test, the
   gate fails and the manifest has to be re-ranked deliberately.

Iteration rule of thumb for the team: run `tools/gate_quick.sh` on every local change, and
`tools/gate_full.sh` before asking for review or merging to `main`. A quick-gate pass is never
a release sign-off.

## 6. Verification on `v026/w2-gates` (2026-12-16)

Environment: Linux x86-64 Debian 13, 5 vCPU, Rust 1.100.1 stable, debug profile
(`cargo test` default), lavapipe (`mesa-vulkan-drivers`) plus `xvfb`, assets
present in the checkout, dependencies installed from mainland mirrors
(TUNA apt/rustup/crates, TUNA PyPI for Pillow). Those mirror settings are
host-only and are not committed.

| Command | Result | Tests executed | Wall clock |
|---|---|---|---|
| `tools/gate_quick.sh` | PASS (exit 0) | 304 executed (`44.1%` of 689) | 99 s warm |
| `tools/gate_full.sh` | PASS (exit 0) | 15 gates incl. 689 passing + 7 ignored | see section 6.3 |

The gate reports `gate_quick: selected 304 executed tests (manifest expects at
least 304) = 44.1% of the 689-test runnable full suite` plus the ignored ledger
and `gate_quick: PASS`.

Selected-row timing (from the same run):

| Row | Tests | Time |
|---|---|---|
| `character_rig::tests::` | 11 | 15,284 ms |
| `city_chunks::` (plan section 7 filter) | 105 | 27,290 ms |
| `city_chunks::district_plan::tests::` (now inside `city_chunks::`) | 28 | 12,779 ms |
| `vehicles::tests::` | 16 | 870 ms |
| `metamap::` (plan section 7 filter, 4 ignored) | 39 | 4,630 ms |
| `lane_graph::` (plan section 7 filter, 1 ignored) | 10 | 4,170 ms |
| `vehicles::registry::tests::` (2 ignored) | 13 | 398 ms |
| everything else (52 rows) | 110 | ~6 s total |

### 6.1 Wall-clock finding

The section 7 wiring is what moved the quick gate from 22 s to ~99 s: the three
plan bin filters cost ~36 s and the cheap document checks ~1.5 s. The dominant
single test is still `character_rig::tests::rigged_character_glb_is_valid_and_1_8m_tall`
at **15.3 s** (debug `gltf::import` of `assets/characters/sul_rigged.glb`, then a
vertex-by-vertex height and skin-weight scan). `city_chunks::` is the second cost
at 27 s because several chunk tests load the compiled city document.

The full gate runs the same tests once more inside `cargo test --workspace`, which
is why the release gate is not the iteration loop.

### 6.2 Negative-path checks

- A row whose filter matches nothing makes the gate exit 1 with `NO MATCH`,
  `selected N executed tests (manifest expects at least N+1)` and
  `gate_quick: FAIL - 0 failing group(s), 1 selection drift(s)`.
- A row whose ignored count changes reports `IGNORED DRIFT (expected I, got J)`
  and fails, so a new `#[ignore]` cannot shrink the selection quietly.
- A failing plan `--check`, validator, exporter or `cargo fmt` fails before the
  workspace build.
- `tools/gate_package.sh --fresh-checkout` refuses a dirty tracked tree, so the
  packaged run always corresponds to a commit.

### 6.3 Environment skips

Recorded as skips, never as passes:

| Command | Why it can skip | Recorded as |
|---|---|---|
| `engine_render` `flat` / `exposure` tests | no Vulkan adapter (they print `skip <name>: no software adapter`) | per-test `SKIP` lines in `gate_quick` and `gate_full` |
| `tools/gate_package.sh` / `--fresh-checkout` | no Vulkan ICD or no display and no `xvfb-run` | `SKIP` gate with the reason (exit 3) in `gate_full` |
| visual and physical parity (`tools/gate_v026.sh --with-visual`) | needs a hardware GPU, the ten-minute matched `--stats --perf` run and the read-only `target_look` references | named as **not run** in the `gate_full` ledger |
| audio playback | no audio device (or no audible assertion even when one exists) | named as **not run** in the `gate_full` ledger |

## 7. Maintenance

- **A selected module gained tests**: the row's actual count is larger than expected and the
  gate reports `+N newly selected` while still passing. Update the expected column in
  `tools/gate_quick_tests.txt` so the drift guard keeps working.
- **A selected test was renamed or removed**: the row reports `DRIFT (expected N)` and the gate
  fails. Re-point the filter at the renamed test; do not delete the row unless the coverage
  decision changed.
- **Adding coverage**: add one row per filter with the count produced by
  `tools/gate_quick.sh --list` plus a fresh run. The section 7 rows fixed the
  quick gate at 304 tests / ~99 s warm; a further change to that budget is a QA
  decision that should be recorded in this document.
- **A selected test is ignored**: write the row as `<passed>+<ignored>` so the
  ignore is pinned. An ignored test is reported, never counted as a pass, and a
  changed ignored count fails the gate.
- **The suite total changes**: update `BASE_PASSING`/`BASE_IGNORED`/
  `BASE_DISCOVERED` in `tools/gate_full.sh` and `FULL_SUITE_*` in
  `tools/gate_quick.sh` together with the header of `tools/gate_quick_tests.txt`.
  `gate_full.sh` fails when a test disappears or a new `#[ignore]` appears, so a
  stale baseline cannot hide a shrunken suite.
- **Never** make a red quick gate green by ignoring, deleting, or weakening a test. If the
  expected behaviour is unclear, confirm it with the owning coder and update the test and this
  document together.
