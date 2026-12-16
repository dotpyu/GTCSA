# W3 pilot building kit — signed reference log

Lane: Wave 2 / P7 (W3 building kit), branch `v026/w2-w3-kit`.
Base: `v026/w2-w1-pilot` = `4d8f0625faf53faa28f92c5e0ccc0e75d1536dec`
(pilot thin bundle, prerequisite `a900c85` fetched from `origin/trae/v026-wave1`).

This log records the five fixed poses, their exact capture inputs, and a SHA-256
signature for every PNG.  The pilot kit is development-only: `GTCSA_PILOT_BLOCK=1`
uploads it and suppresses the generated lots inside the pilot envelope.  With the
selector off the release world is unchanged.

> **Wave 4 update (2026-12-17):** `GTCSA_PILOT_BLOCK` has been retired.  The
> pilot block and the W3 kit are now compiled only by the crate's unit-test build,
> so a release binary cannot turn them on.  The commands below are historical
> capture inputs, not a release switch; see
> [`docs/v0.2.6-w4-pilot-release.md`](../../../docs/v0.2.6-w4-pilot-release.md).

## Capture environment

| Field | Value |
| --- | --- |
| Host | Linux, Mesa lavapipe software Vulkan, Xvfb |
| Resolution | 1280 × 720 (fixed) |
| Quality | `performance` |
| Time of day | 12.0 |
| Weather | `clear` |
| Exposure | locked per pose (table below) |
| Vertical FOV | 76° (engine default) |
| Binary | `target/debug/GTCSA` after `cargo build -p GTCSA --bin GTCSA` |
| Common flags | `--screenshot-size 1280x720 --quality performance --no-hud` |
| Pilot selector | `GTCSA_PILOT_BLOCK=1` (retired in Wave 4; test build only now) |

## Fixed poses

| # | File | Pose | Camera xyz | Yaw | Pitch | Exposure | Extra | SHA-256 |
| --- | --- | --- | --- | --- | --- | --- | --- | --- |
| 1 | `01_elevation.png` | Elevation from the south, 24 m | 236, 24, −105 | 3.1416 | 0.04 | 0.8 | — | `5dcce5d36b524f6d80753f2dab1dd023b488dd136134f523a83c0e45b1bfb9f6` |
| 2 | `02_eye_level.png` | Eye level down the pilot street | 236, 2.2, −88 | 3.1416 | 0.24 | 0.8 | — | `8141170d453b605c07a24be80336682d0b25e7a18aef40a385e9dffc1184132c` |
| 3 | `03_arcade.png` | Across the street into the crescent arcade | 236, 2.2, −29.5 | −1.5708 | 0.15 | 1.0 | — | `7aa40b66959dfdc1ecb4a33aea366ad4f29e89173f20bca23fa5a7dea45941c1` |
| 4 | `04_service_base.png` | Oblique on the recessed service base | 236, 4.0, 40 | 1.9 | 0.18 | 0.9 | — | `2ca7afcc7ad96e57da3e036af6d682dd8791200d9890251f9ff3d06484ae3441` |
| 5 | `05_x1_approach.png` | Pilot X1 approach under the crossing decks | 236, 3.8, 72 | 3.1416 | 0.26 | 0.7 | — | `af0bcdeb3c2683973a313830e1425de958e77c8b5cb33e7e69867d15247f6207` |

Example command for pose 2:

```bash
GTCSA_PILOT_BLOCK=1 xvfb-run -a ./target/debug/GTCSA \
  --screenshot captures/v026/w3-kit/02_eye_level.png \
  --quality performance --screenshot-size 1280x720 \
  --cam-pos 236,2.2,-88 --cam-yaw 3.1416 --cam-pitch 0.24 \
  --tod 12.0 --weather clear --exposure-lock 0.8 --no-hud
```

### What each pose proves

1. **Elevation** — crescent podium (wide podium + round crown) and stepped
   terrace silhouettes on opposite frontages, with the perforated megablock and
   recessed service base massing behind them.
2. **Eye level** — the four staggered parcels along one street: crescent
   podium, stepped terrace, perforated megablock, recessed service base, with the
   8 m carriageway and two 2.4 m footways between them.
3. **Arcade** — arcade condition: two columns, deep soffit, glazed tenancy wall
   and one recessed entrance.  The colonnade is a void, not a decal.
4. **Service base** — service condition on the recessed service base: heavy
   plinth, 2 m recessed entrance, wall lamp, flush service socket and long blank
   service wall with no tenant symbol.
5. **Pilot X1 approach** — the crossing decks over the perforated/service
   pair, framing the X1 approach from the south.

## Measured before/after table

“Before” is the cleared pilot parcel face before W3 frontage/recipe dressing;
the generated lots under the envelope are suppressed only when the selector is
on.  “After” is the compiled kit census (`W3KitStats`, test
`city_chunks::kit_w3::tests::table_prints_for_the_reference_log`).

| Metric | Before | After | Delta | Source |
| --- | ---: | ---: | ---: | --- |
| Blank frontage, four active faces | 150.0 m | 42.8 m | −107.2 m | `blank_frontage_before_m` → `blank_frontage_after_m` |
| Longest single blank run | 35.0 m | 12.3 m | −22.7 m | per-parcel `longest_blank_run_m` |
| Real entrances (doors) | 0 | 4 | +4 | one `SocketKind::Door` per active face |
| Wall lamps | 0 | 4 | +4 | one `SocketKind::Lamp` per active face |
| Service sockets | 0 | 4 | +4 | one `SocketKind::ServiceSocket` per active face |
| Distinct silhouettes | 1 repeated generated mass | 4 family silhouettes | +3 | `FacadeFamily::ALL` + per-parcel claim |
| Sign symbols before ownership | 67 assigned | — | — | `plan_street` ledger |
| Sign symbols after ownership | — | 14 owned | −53 | `refine_sign_ownership` |
| — collapsed at corniche stacks | — | 18 | — | same-station duplicate symbols |
| — dropped from blank service wall | — | 21 | — | no symbol left on blank wall |
| — dropped by measured beat | — | 14 | — | one per 7.0 m window |
| Sign repeat beat | — | 7.0 m | — | median survivor gap 7.0 m |
| Max fastener protrusion | reviewed finding | 0.01 m | flush | `max_fastener_protrusion_m` |

### Per-parcel census

| Parcel | Family | Condition | Blank before | Blank after | Longest blank | Doors | Lamps | Sockets | Signs before | Signs after | High tris | HLOD tris |
| --- | --- | --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| `w3:parcel:crescent` | crescent podium | arcade | 35.0 | 0.0 | 0.0 | 1 | 1 | 1 | 16 | 5 | 852 | 24 |
| `w3:parcel:stepped` | stepped terrace | arcade | 35.0 | 0.0 | 0.0 | 1 | 1 | 1 | 17 | 5 | 936 | 48 |
| `w3:parcel:perforated` | perforated megablock | service | 40.0 | 21.4 | 12.3 | 1 | 1 | 1 | 18 | 2 | 996 | 36 |
| `w3:parcel:service_base` | recessed service base | service | 40.0 | 21.4 | 12.3 | 1 | 1 | 1 | 16 | 2 | 552 | 24 |

## Draw budget

| Budget | Limit | Measured | Result |
| --- | ---: | ---: | --- |
| W3 high-batch submissions (one batch per existing atlas tile) | 64 | 9 | PASS |
| W3 high triangles | — | 3,336 | — |
| HLOD triangles per parcel | 1,500 | 24 / 48 / 36 / 24 | PASS |
| HLOD triangles, whole kit | — | 132 | — |
| Fastener protrusion | 0.04 m | 0.01 m | PASS |

The kit merges every parcel by `FacadeMaterial`, so it adds at most one high batch
per existing atlas tile and never adds a new material, shader or bitmap.  The
64-submission test is `city_chunks::kit_w3::tests::draw_and_far_field_budgets_hold`.

## Sign ownership path

`frontage::refine_sign_ownership` runs before any board geometry is emitted:

1. tenant assignments inside a blank service range are dropped (21);
2. same-station corniche stacks collapse to the highest-priority symbol (18);
3. survivors snap to `SIGN_REPEAT_INTERVAL_M = 7.0 m`, and a target inside a
   blank range is skipped (14 dropped by density).

The resulting 14 owned symbols have unique owner ids and a measured median gap
of 7.0 m.  Test:
`city_chunks::frontage::tests::w3_ownership_collapses_corniche_and_blank_wall_symbols_then_beats`.

## Verification commands and results

| Command | Result |
| --- | --- |
| `cargo fmt --all -- --check` | PASS |
| `cargo test --workspace` | PASS |
| `cargo check --workspace --all-targets` | PASS |
| `tools/gate_release.sh` | PASS (see lane report) |

## Signature

All five captures were generated from the W3 kit working tree on
`v026/w2-w3-kit` with `GTCSA_PILOT_BLOCK=1`, fixed pose/flag sets above, and
signed by the SHA-256 values in the pose table.

Signed-off-by: Rendering Coder (GTCSA), 2026-12-16.
