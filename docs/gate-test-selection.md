# GTCSA — Quick Gate Test Selection (v0.2.4)

| Field | Value |
|---|---|
| Document | Quick gate test selection and verification record |
| Baseline | `main` @ `a74ae3fd1bf0afc55190572fbe39f0481b9f2df5` |
| Owner | QA Engineer |
| Working branch | `trae/v024-quick-gate` (not merged, not tagged) |
| Date | 2026-12-16 |
| Status | Active — quick gate implemented and verified on the baseline |
| Companion files | `tools/gate_quick.sh`, `tools/gate_quick_tests.txt`, `tools/gate_full.sh` |
| Full suite | 526 tests, `cargo test --workspace`, unchanged and still the release gate |

---

## 1. Scope and contract

The quick gate is a **selection**, not a reduction:

- No test is deleted, renamed, `#[ignore]`d, or feature-gated. All 526 tests still exist in
  `main` and still run in the release gate.
- `tools/gate_full.sh` (a thin wrapper around `cargo test --workspace`) stays the release
  gate. The quick gate is only the day-to-day iteration loop.
- Selection was made by risk: every group maps to a contract that has either regressed
  before in this repo or is expensive to debug after the fact (asset layout, rig/skeleton
  contract, suspension geometry, the 420/420 vitals rule, map seams and colliders, editor
  revisions, the v3 wire protocol, render-path selection, deterministic map output).
- The gate is additive: adding a row to the manifest can only add coverage.

## 2. How to run

```bash
tools/gate_quick.sh              # build once, run the 159 selected tests, print the count
tools/gate_quick.sh --list       # print the selection and the expected count, no build
tools/gate_full.sh               # full release gate: cargo test --workspace
cargo test --workspace           # identical to gate_full.sh
```

`tools/gate_quick.sh`:

1. builds every workspace test binary once with `cargo test --workspace --no-run`
   (so a cold sandbox pays the compile cost once, not once per filter),
2. resolves each manifest row to its test binary from cargo's JSON artifact stream,
3. runs the binary directly with the row's libtest filter, and
4. prints `passed/expected`, per-row wall time and a final `selected N tests = x% of 526`.

It exits non-zero when a test fails **or** when the selection drifts (a filter matches fewer
tests than the manifest expects, or matches nothing). Exit code 2 means the manifest, the
toolchain, or a test target is unusable.

Requirements: bash ≥ 4 (associative arrays) and GNU `date` for the millisecond timings
(Linux, WSL, or Git Bash). `CARGO=/path/to/cargo` overrides the cargo binary.

### Manifest format

`tools/gate_quick_tests.txt`, one row per filtered run:

```text
<package> | <target> | <libtest filter> | <expected tests> | <why it is selected>
```

`<target>` is `lib`, `bin:<name>` or `test:<name>`. An empty filter means "every test in that
target" (used for the `engine_render` `flat` integration target). The expected count is the
drift guard: fewer matches than expected fails the gate, more matches is reported as
`+N newly selected` but does not fail.

## 3. Selected groups (159 tests, 30.2%)

58 filtered runs, 159 tests. Group columns: rows in the manifest, tests selected.

| # | Group | Rows | Tests | What it locks down |
|---|---|---|---|---|
| 1 | Asset path resolution and fallback character | 5 | 10 | `runtime_paths` resolution order (packaged root, `assets/`, CLI flag vs env vs dev fallback, unresolved-only reporting), packaged-layout character load, asset preflight over every shipped character GLB, per-file preflight failures, player rig is never `None` |
| 2 | Character rig, material and attachment scale | 8 | 24 | 1.80 m rig height, 17-bone contract for every authored/converted/fixer/police character, anim LOD bands and half-band reskin cadence, walk-kit phase keys, attachment manifest/budget, socket bone indices, socket scale about the bone origin, world boxes staying human scale, palette bake determinism, ORM channel packing, selector tile repaint, selector coverage, preset socket scaling |
| 3 | Vehicle registry, drivability, suspension | 2 | 22 | every vehicle kind drivable, parked/police anchors enterable, GLB loads, slot budget, despawn/return, static contact on y=0, bump/rebound clamps, high-speed turn wheel separation, the Caiman dislodged-tyre regression, drive prompt hull test, taxi drive/turn/bollard, carjack heat, bail-out scrape damage, burnt hull explosion, impact dents, per-corner suspension in the render pose |
| 4 | GTA vitals: 420 HP / 420 armor and respawn | 7 | 8 | start at 420/420, respawn restores 420 armor, damage absorption order through 420 armor, vitals are run state and never persisted, bomb mode keeps 100 HP, profile store defaults and reopen, respawn health override |
| 5 | Map seams, colliders, anchors, deterministic regeneration | 24 | 39 | seam reconfiguration with a continuous walk, ground query vs collider tops across the seam, two-layer bridge over the road, routing, parking, mission stop order, legacy lot ids, anchor table lookup, two byte-identical compiles, committed fixture match, 10×6 contiguous grid, hero rows byte-identical to fixture, v0.2.1/v0.2.2 anchors, hero bounds and hero chunk ownership, chunk coverage, LOD1 inside footprint, road id/edge integrity, lanes on drivable surfaces, lanes clear colliders, turn radius, graph connectivity from Des Voeux, nearest-lane snapping, GTA anchor ids/bounds/floor levels/category lookup/spawn pavement |
| 6 | Editor override round-trip and revision invalidation | 1 | 10 | canonical schema round-trip, sorted ops and canonical values, tombstone deletes, duplicate id rejection, stale base revision rejection, unknown target/revision rejection, parser rejection of unknown kinds/ops/members, NaN/non-positive scale rejection, degenerate roadway, district/road-class taxonomy |
| 7 | Flat and HDR render paths | 7 | 10 | default render path is HDR PBR, both variants construct, quality preset table/clamping/hot-swap targets, every WGSL shader parses and validates, flat pipeline on a software adapter, flat path declares no shadow/GI/volumetric bindings, lavapipe flat capture |
| 8 | Network protocol v3 | 1 | 19 | mode/raid/GTA/gunrace payload round-trips, v3 keeps RAID separate from game modes, extraction points/states, raid drops and server-time countdown, stash defaults, 10-byte appearance mirror, legacy zero arrays, presence defaults, vehicle/player state frames with and without a vehicle |
| 9 | Weapons and ballistics | 1 | 10 | fire modes, semi-auto fresh-press rule, 3-round burst, reload stages/progress, heat jam and clearing, fire-rate limits with jamming disabled, extended mag, suppressor/AP flags, ballistic speed ratios |
| 10 | Physics core | 2 | 7 | vehicle mass/COM, one-tick force/torque, wheel ray hull filtering, pose reset, static clearance, injury movement tiers, limp clamp |

## 4. Deferred to the full gate (367 tests)

| Area | Deferred tests | Why it is not in the quick gate |
|---|---|---|
| Game modes (`modes`: raid, hunt, siege, gunrace, transport, missions, bribes, heat tiers) | 70 | Mode rules change per feature branch and are covered by the mode owner's own runs; the vitals/420 and persistence rows above are the cross-mode invariants |
| `city_chunks` remainder (frontage kit, archetypes, street-net details, geography roster) | 36 | Procedural detail and art-facing geometry; the seam/collider/anchor/determinism rows above are the traversal-critical part |
| `map_hk_cyberpunk` remainder (authored geometry, v0.2.1 anchors, remaining v0.2.2 modules) | 31 | Authored map content changes less often than the road graph and anchor tables |
| `metamap` (traffic AI, schema, spatial index) | 22 | Simulation flavour; no cross-layer contract |
| `v023_integration_tests` | 20 | End-to-end integration walks; run before merge/release |
| `menu` | 19 | Presentation/settings, no simulation risk |
| `bots` | 15 | AI behaviour; tuned by gameplay, verified with the full gate |
| `character_custom` remainder (wire layout, serde, palette cache/caps) | 13 | Appearance wire format is covered indirectly by the protocol rows; the rig/attachment rows above cover the visual contract |
| `vehicles` remainder (`camera`, `prop_impact`) | 12 | Presentation camera and prop reactions |
| `lane_graph` | 10 | Traffic routing data, not player traversal |
| `engine_render` remainder (`minimap` 10, `hud` 7, `culling` 6, `lod` 6, `streaming` 6, `text` 6, `quality` 4, `mesh` 3) | 48 | UI/HUD, culling and streaming heuristics; the render-path and shader-validation rows above catch build-breaking changes |
| `minimap_data` | 8 | HUD data |
| `player` remainder | 8 | Localised health details beyond the respawn/override row |
| `police_response` | 8 | Response spawner flavour |
| `engine_physics` remainder (`mesh_destruction` 7, `voxel_wall` 3, `destruction` 1) | 11 | Destruction detail; impact damage is covered from the vehicle side |
| `hud_view` | 6 | Presentation |
| `character_demo_tests`, `net_client`, `vehicle_glb` | 15 | Demo harness, socket client, GLB authoring details |
| `engine_audio` | 5 | No audio device in headless runs |
| `acoustics`, `icon_assets`, `remote_players` | 9 | Zone acoustics, icons, remote avatar mirroring |
| `engine_core::math` | 1 | Single scalar helper |

The quick gate also does not replace the capture workflow. On a machine without a Vulkan
adapter the three `engine_render` `flat` tests print `skip ...: no software adapter` and pass,
so a green quick gate means "the flat path's structure is intact", not "the flat path
renders". Visual sign-off still needs `--screenshot` on a GPU or lavapipe host.

## 5. Why the 30% cut is safe for iteration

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

## 6. Verification on `a74ae3f` (2026-12-16)

Environment: Linux x86-64, 5 vCPU, debug profile (`cargo test` default), Rust 1.96.0,
no Vulkan ICD (the flat tests self-skip), assets present in the checkout.

| Command | Result | Tests executed | Wall clock (warm) |
|---|---|---|---|
| `tools/gate_quick.sh` | PASS (exit 0) | 159 selected (`30.2%`) | 22.2 s, 22.3 s, 22.7 s, 23.8 s |
| `tools/gate_full.sh` | PASS (exit 0) | 526 passed | 20.3 s, 20.4 s |

The gate reports `gate_quick: selected 159 tests (manifest expects at least 159) = 30.2% of
the 526-test full suite` and `gate_quick: PASS`.

Selected-row timing (from the same run):

| Row | Tests | Time |
|---|---|---|
| `character_rig::tests::` | 11 | 15,684 ms |
| `vehicles::tests::` | 15 | 867 ms |
| `vehicles::registry::tests::` | 7 | 383 ms |
| `city_chunks::district_plan::tests::` | 16 | 268 ms |
| `editor::tests::` | 10 | 15 ms |
| `net_protocol::tests::` | 19 | 12 ms |
| everything else (52 rows) | 81 | 2,702 ms total |

Per-row times sum to ~19.9 s; the remaining ~2.2 s of the 22.2 s wall clock is the
`cargo test --workspace --no-run` freshness check plus process startup.

### 6.1 Wall-clock finding

The 70% test-count cut does **not** translate into a 70% wall-clock cut on a warm tree:

- `character_rig::tests::rigged_character_glb_is_valid_and_1_8m_tall` alone takes **15.6 s**
  (debug `gltf::import` of `assets/characters/sul_rigged.glb`, then a vertex-by-vertex height
  and skin-weight scan). The other ten rig tests together take ~0.3 s.
- The full gate runs that same test, in parallel with the remaining 414 `GTCSA` tests, so the
  full suite's test phase is ~20 s and the quick gate's is ~22 s.
- From a cold sandbox the dominant cost is the workspace compile, which is identical for both
  gates because `cargo test --workspace --no-run` builds the same test targets either way.

So the gate delivers the requested test-count reduction (526 → 159, 30.2%) and a narrower
signal surface, but the elapsed-time lever in this repo is that one asset test, not the number
of tests. It is kept because it is the only vertex-level `1.80 m` and skin-weight check; making
the loop faster means profiling or caching that GLTF import (Gameplay/Rendering Coder), not
dropping the test. Reported here rather than papered over.

### 6.2 Negative-path check

Appending a manifest row with a filter that matches nothing makes the gate exit 1 with
`NO MATCH`, `selected 159 tests (manifest expects at least 160)` and
`gate_quick: FAIL - 0 failing group(s), 1 selection drift(s)`. The row was removed after the
check.

## 7. Maintenance

- **A selected module gained tests**: the row's actual count is larger than expected and the
  gate reports `+N newly selected` while still passing. Update the expected column in
  `tools/gate_quick_tests.txt` so the drift guard keeps working.
- **A selected test was renamed or removed**: the row reports `DRIFT (expected N)` and the gate
  fails. Re-point the filter at the renamed test; do not delete the row unless the coverage
  decision changed.
- **Adding coverage**: add one row per filter with the count produced by
  `tools/gate_quick.sh --list` plus a fresh run. Keep the total in the 155–160 band if the
  iteration-time budget is to stay unchanged; a different budget is a QA decision that should
  be recorded in this document.
- **Never** make a red quick gate green by ignoring, deleting, or weakening a test. If the
  expected behaviour is unclear, confirm it with the owning coder and update the test and this
  document together.
