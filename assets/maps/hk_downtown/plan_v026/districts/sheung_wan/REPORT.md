# Sheung Wan (D1) — v0.2.6 Wave 3 detail-gate submission

- Branch `v026/w3-d1-sheung-wan`, cut from `5d4e42f47e202809594ef758c18589cfd44e5682` (prerequisite `a900c85`).
- Directory: `assets/maps/hk_downtown/plan_v026/districts/sheung_wan/`; captures: `captures/v026/sheung_wan/`.
- Owned footprint (half-open): x[-384,-128) × z[-256,256), 8 chunks. No shared `plan_v026/{schema,ports,spines}.json`, Rust, other district, gate script or fixture was edited.
- Environment: no `/dev/dri`, no `vulkaninfo`, no GPU/Vulkan surface. Every engine-rendered capture is **environment-skipped**; the SVGs/PNGs here are CPU vector greybox.

## 1. Reference protocol (re-run at kickoff and before handoff)

| stage | file | sha256 | visible fact | inference | design / test | pose |
|---|---|---|---|---|---|---|
| kickoff | `target_look/targetlook1.tiff` | `dd2b765c…34424` | patchwork stall roofs at two tilts; lantern strings at more than one height; the clearest floor slot runs diagonally between bays | overhead layers must be staggered in plan, or the aisle disappears from above | offset awning 3.0 / lanterns 4.5 / gallery soffit 5.35 by ≥1.5 m in plan; test a 6 m × 20 m slot from +6 m | `--cam-pos -256,7.8,-84 --cam-yaw -2.8633 --cam-pitch -0.42` |
| handoff | `target_look/targetlook1.tiff` | `dd2b765c…34424` | central mast and cable bundle converge above the aisle; gallery edges stay below the lantern field; wet paving is the brightest surface | keep the gallery edge below the lanterns and let paving carry light | gallery top 6.0 m, soffit 5.35 m; lanterns 4.5 m; no new shader | `--cam-pos -260,7.8,-70 --cam-yaw -2.72 --cam-pitch -0.36` |
| mood | `target_look/city_plan.png` | `f95c4e7e…c9b57` | fine irregular block grain inside a coarse arterial ring | two parcel scales and wedges at the ring, not a repeated rectangle | 576 m² and 1 344 m² bays plus five-sided wedges; SVG remains the only authority | `--cam-pos -244,1.8,-70 --cam-yaw -1.57 --cam-pitch 0` |

`city_plan.png` was not traced, digitised or redistributed. Full log and the five GPU commands: [`captures/v026/sheung_wan/REFERENCE_LOG.md`](../../../../../../captures/v026/sheung_wan/REFERENCE_LOG.md), [`poses.json`](../../../../../../captures/v026/sheung_wan/poses.json).

## 2. Footprint and per-chunk detailing

8/8 owned chunks select a frozen W3 recipe and one frontage condition. Chunk `-2,-1` stays **retained** (Des Voeux seam): no new mass or deck, existing covered frontage recorded and only dressed.

| chunk | disposition | recipe | frontage | parcels | notes |
|---|---|---|---|---|---|
| `-3,-2` | reworked | `perforated_megablock` | `service` | `waterfront_row` | R1 warehouse wedge; service yard behind the footway |
| `-2,-2` | reworked | `stepped_terrace` | `arcade` | `waterfront_bay` | low waterfront bay on R1 |
| `-3,-1` | reworked | `recessed_service_base` | `service` | `market_bay_north`, `west_service_row` | market north bay on P2; narrow service row on R4 |
| `-2,-1` | retained | `stepped_terrace` | `arcade` | `market_bay_west`, `market_bay_north` (retained frontage) | Des Voeux seam clear; contract parcels unchanged, `new_massing: false` |
| `-3,0` | reworked | `stepped_terrace` | `service` | `service_podium_a`, `west_terrace` | +6 m podium gallery and a stepped back-street terrace |
| `-2,0` | reworked | `perforated_megablock` | `service` | `service_podium_a`, `service_podium_b`, `market_edge_podium` | two service podiums + 8 m delivery alley; low market-walk edge |
| `-3,1` | reworked | `crescent_podium` | `arcade` | `north_landmark_podium` | round crown ends the short R3/R4 sightline |
| `-2,1` | reworked | `stepped_terrace` | `arcade` | `north_market_row` | quieter north market row on R3 |

### Parcel detail

| parcel | chunk | recipe | frontage | area m² | levels m | sockets | reserved voids |
|---|---|---|---|---:|---|---:|---:|
| `market_bay_west` | -2,-1 | `recessed_service_base` | `arcade` | 576 | 0.1 / 3.0 / 4.5 | 6 | 2 |
| `market_bay_north` | -3,-1 / -2,-1 | `stepped_terrace` | `arcade` | 1 344 | 0.1 / 3.0 / 7.0 | 8 | 2 |
| `service_podium_a` | -3,0 / -2,0 | `stepped_terrace` | `service` | 2 016 | 0.1 / 6.0 / 12.0 / 18.0 | 3 | 2 |
| `service_podium_b` | -2,0 | `perforated_megablock` | `service` | 2 016 | 0.1 / 6.0 / 26.0 | 3 | 2 |
| `market_edge_podium` | -2,0 | `recessed_service_base` | `arcade` | 1 792 | 0.1 / 9.0 | 4 | 1 |
| `waterfront_row` | -3,-2 | `perforated_megablock` | `service` | 2 098 | 0.1 / 21.0 | 2 | 1 |
| `waterfront_bay` | -2,-2 | `stepped_terrace` | `arcade` | 2 176 | 0.1 / 5.0 / 10.0 | 2 | 1 |
| `west_service_row` | -3,-1 | `recessed_service_base` | `service` | 1 744 | 0.1 / 12.0 | 2 | 1 |
| `west_terrace` | -3,0 | `stepped_terrace` | `arcade` | 2 160 | 0.1 / 6.0 / 16.0 | 2 | 1 |
| `north_landmark_podium` | -3,1 | `crescent_podium` | `arcade` | 3 248 | 0.1 / 7.0 / 34.0 | 2 | 1 |
| `north_market_row` | -2,1 | `stepped_terrace` | `arcade` | 2 636 | 0.1 / 6.0 / 12.0 | 3 | 1 |

Every parcel records its entrance sockets (world XYZ, facing yaw, surface, clear width), a grade block (datum, levels, crossfall) and reserved voids. Fit notes are in `district.json#parcels[].fit_note`; if a recipe did not fit, the narrower type was used rather than narrowing a path:

- `market_bay_west` 16 m deep after setback → single narrow `recessed_service_base` bay; 6 m aisle and P2 untouched.
- `west_service_row` 18 m deep → 16 m single service bay; R4 footway untouched.
- `waterfront_row` 64 m × 40 m wedge → one 40 × 26 m megablock bay plus a service yard.

## 3. Market brief

| requirement | how it is met |
|---|---|
| compact irregular bays off R2 | `market_bay_west` (576 m², 16 m deep) and `market_bay_north` (1 344 m²) sit 15–30 m off R2/P2; five-sided wedges at R1/R3 |
| skewed links only between service podiums | one +6.0 m skewed door-to-door link from `service_podium_a` `[-228,6.0,78]` to `service_podium_b` `[-220,6.0,66]` across the 8 m alley; no other skewed link |
| quieter delivery alley | 8.0 m alley x[-228,-220] z[56,104], 4.6 m clear, service-only doors/sockets and restrained lamps |
| P2 is the pedestrian circuit | P2 3.6 m clear kept; the court and both bay clusters connect at S1/S3/S4/S10; no new public lane is authored |
| curved Des Voeux seam clear | chunk `-2,-1` retained, no parcel or deck added inside it; R2 port geometry untouched |
| shops on inside corners | west bay court corner, north bay court corner, market-walk shops and the crescent podium arcade |
| landmarks ending short sightlines | `north_landmark_podium` crown ends the R3/R4 view; market mast at the aisle end |
| service doors on return streets | R4 service recesses, delivery-alley sockets, market-walk north service socket |
| public paths never shrunk | P2 3.6 m, R2 20 m, R4 9 m, aisle 6.0 m, alley 8.0 m — recorded as reserved voids and in `verify.py` |

## 4. Profile, gallery and three-layer aisle

| from | y m | to | y m | via | mode | run m | grade % | limit % | width m |
|---|---|---|---:|---|---|---:|---:|---:|---:|
| ground | 0.1 | terrace | 6.0 | gallery stair at the P2 west landing | stair | 24.76 | 23.83 | 60 | 2.4 |
| terrace | 6.0 | ground | 0.1 | gallery return stair into the market court | stair | 16.00 | 36.88 | 60 | 2.4 |

Gallery deck x[-262,-250] z[-120,-64], top +6.00 m, thickness 0.65 m, soffit +5.35 m. Aisle `hk026:aisle:sheung_wan:market`, 6.0 m wide, three layers: awning 3.00 m, lantern string 4.50 m, gallery soffit 5.35 m, staggered in plan. Section drawing: [`aisle_section.svg`](../../../../../../captures/v026/sheung_wan/aisle_section.svg).

## 5. Neighbour ports and F2 countersignature

Port geometry was not touched. Only `status`, `signed_by` (same order as `ports.json` revision 2) and the frozen `signed_at` changed in `district.json#ports[]`.

| port | mode / level | pos XYZ | yaw ° | grade % | clear width m | status | signed_by | signed_at |
|---|---|---|---|---|---|---:|---|---|---|
| `hk026:port:sw-central:road` | road / ground | [-128.0, 0.1, -12.0] | -7.125 | 0.0 | 20.0 | `signed` | `[sheung_wan, central]` | `2026-12-16` |
| `hk026:port:sheung-wan-mid-levels:road` | road / terrace | [-256.2258, 2.5673, 256.0] | 143.5691 | 3.1853 | 9.0 | `signed` | `[sheung_wan, mid_levels]` | `2026-12-16` |

Both-side crossing tests are unchanged and still pass (0.0000 m position delta, 0.0000 m along-border offset, symmetric). `verify.py` now asserts the copy equals `ports.json` for `status`, `signed_by`, `signed_at`, `pos`, `tangent`, `yaw_deg`, `grade_pct` and `clear_width_m` (13 signature checks). No port change request is filed: every port is served without averaging or moving.

## 6. Route replay

11 stations, 205.8 m: tram frontage → market court → 6 m aisle → north inside-corner shops → P2 west landing → 24.76 m stair → **+6 m viewing gallery (S7)** → gallery landing → 16 m return stair into the court → P2 end → tram frontage. Full table: [`ROUTE.md`](../../../../../../captures/v026/sheung_wan/ROUTE.md). Vector replay passes; engine replay is environment-skipped.

## 7. Measured baseline before/after

| metric | before (measured) | after (proposed) | method |
|---|---:|---:|---|
| longest blank eligible frontage (m) | 96.0 | 12.3 | before = max measured blank; after = designed blank ceiling on reworked parcels (W3 service wall 12.3 m). Retained `-2,-1` seam excluded from the after claim |
| frontage served by doors or active uses (%) | 19.92 | 28.39 | after = retained measured covered frontage of lots not replaced + each parcel's designed active frontage, over the measured 6 952 m buildable frontage; recomputed by `verify.py` |
| playable level changes | 0 | 1 | one +6.0 m gallery level (two stairs are the access, not extra levels) |
| distinct silhouettes | 5 | 9 | 5 kept lot archetypes + 4 frozen recipe silhouettes; recomputed by `verify.py` |
| public dead ends | 1 | 0 | no new stub lane; every parcel fronts R1/R2/R3/R4/P2 or the market walk |

"Before" is the v0.2.5 as-built fixture. "After" is a design proposal, not a survey measurement.

## 8. Cost against the pilot

Pilot ceilings: 64 high-batch submissions world-wide, 1 500 HLOD triangles per parcel (`captures/v026/w3-kit/REFERENCE_LOG.md`). Per-recipe pilot census: crescent 852 tris / 24 HLOD / 5 batches; stepped 936 / 48 / 5; perforated 996 / 36 / 5; recessed 552 / 24 / 5.

| chunk | parcels in load | high tris | HLOD tris (max) | batches (unmerged) |
|---|---|---:|---:|---:|
| `-3,-2` | `waterfront_row` | 996 | 36 | 5 |
| `-2,-2` | `market_bay_west`, `waterfront_bay` | 1 488 | 48 | 10 |
| `-3,-1` | `market_bay_north`, `west_service_row` | 1 488 | 48 | 10 |
| `-2,-1` | retained frontage only | 0 new | 0 | 0 |
| `-3,0` | `service_podium_a`, `west_terrace` | 1 872 | 48 | 10 |
| `-2,0` | `service_podium_a`, `service_podium_b`, `market_edge_podium` | 2 484 | 48 | 15 |
| `-3,1` | `north_landmark_podium` | 852 | 24 | 5 |
| `-2,1` | `north_market_row` | 936 | 48 | 5 |
| **district** | 11 parcels, 4 recipes | **9 180** | **≤48 per parcel** | **≤12 merged by atlas tile** |

The whole district stays under the 64-submission budget after the kit's material merge (pilot: 4 parcels → 9 batches), and every parcel is far below the 1 500-triangle HLOD ceiling. The pilot kit's 3 336 high triangles cover 4 parcels; this district's 9 180 cover 11 parcels at the same per-parcel ceiling. No mesh, texture or shader is emitted by this district data.

## 9. Precision capture set

| # | file | status | proves |
|---:|---|---|---|
| 1 | `01_high_angle_market.png` | **environment-skipped** | high-angle market/aisle with three overhead layers |
| 2 | `02_street_eye_level.png` | **environment-skipped** | pedestrian eye height down the market |
| 3 | `03_street_reverse.png` | **environment-skipped** | the same street in reverse |
| 4 | `04_signs_on.png` | **environment-skipped** | signs on |
| 5 | `05_sign_emission_off.png` | **environment-skipped** | emission channel isolated; no sign-emission disable switch exists at `5d4e42f` |
| 6 | `06_gallery_north.png` | **environment-skipped** | gallery rail, soffit and aisle edge |

Commands and poses are in [`poses.json`](../../../../../../captures/v026/sheung_wan/poses.json). Nothing in this table was rendered on this host.

CPU vector evidence: [`overlay.svg`](overlay.svg) / [`overlay.png`](overlay.png), [`route_capture.svg`](route_capture.svg) / [`route_capture.png`](route_capture.png), [`detailed_plan.svg`](../../../../../../captures/v026/sheung_wan/detailed_plan.svg), [`aisle_section.svg`](../../../../../../captures/v026/sheung_wan/aisle_section.svg), [`REFERENCE_LOG.md`](../../../../../../captures/v026/sheung_wan/REFERENCE_LOG.md).

## 10. Verification

```
python3 assets/maps/hk_downtown/plan_v026/districts/sheung_wan/verify.py
sheung_wan: 270 checks, 0 failed
```

Baseline contract gate was **81 checks**. Detailing adds 6 parcels (72 parcel checks) and 117 detailing/signature checks, including 13 that compare the district port copy with `ports.json` revision 2. `district.json#validation.checks = 270`.

## 11. Open items

- No W0 port change request: both signed ports are served.
- W4 dependency: a true "sign emission off" frame needs a `--no-sign-emission` switch; this revision only has `--debug-view emission`.
- W1/W4 integration still owns emitted geometry, tenancy dressing and real-GPU captures; this lane supplies data, tests and poses only.
