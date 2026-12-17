# D4 Wan Chai — v0.2.7 Wave 2 compliance table

branch `v027/w2-d4-wan-chai` from `v027/w1-integration-2` = `f3c4ca4`; record `v027_compliance.json` (`v027.d4_compliance.v1`).
Structural CPU evidence only; engine captures skipped (no GPU/Vulkan).

## 20 owned chunks

| chunk | disposition | block | fragments | frontage m | served m | blank m | doors c/f | masses | high tris | hlod tris | status |
|---|---|---|---|---|---|---|---|---|---|---|---|
| 3,-2 | excluded | 3_-2 | — | 0.0 | 0.0 | 0.0 | 0/0 | 0 | 0 | 0 | `excluded` |
| 4,-2 | excluded | 4_-2 | — | 0.0 | 0.0 | 0.0 | 0/0 | 0 | 0 | 0 | `excluded` |
| 5,-2 | excluded | 5_-2 | — | 0.0 | 0.0 | 0.0 | 0/0 | 0 | 0 | 0 | `excluded` |
| 6,-2 | excluded | 6_-2 | — | 0.0 | 0.0 | 0.0 | 0/0 | 0 | 0 | 0 | `excluded` |
| 3,-1 | excluded | 3_-1 | — | 0.0 | 0.0 | 0.0 | 0/0 | 0 | 0 | 0 | `excluded` |
| 4,-1 | excluded | 4_-1 | — | 0.0 | 0.0 | 0.0 | 0/0 | 0 | 0 | 0 | `excluded` |
| 5,-1 | reworked | 5_-1 | — | 0.0 | 0.0 | 0.0 | 0/0 | 3 | 2484 | 108 | `no_contract_plot` |
| 6,-1 | reworked | 6_-1 | — | 0.0 | 0.0 | 0.0 | 0/0 | 3 | 2424 | 120 | `no_contract_plot` |
| 3,0 | reworked | 3_0 | megablock_west | 70.0 | 0.0 | 70.0 | 1/0 | 3 | 2484 | 108 | `blocked_frontage` |
| 4,0 | reworked | 4_0 | megablock_east | 40.0 | 0.0 | 40.0 | 1/0 | 3 | 2484 | 108 | `blocked_frontage` |
| 5,0 | reworked | 5_0 | megablock_east | 48.0 | 17.5 | 30.5 | 1/0 | 2 | 1848 | 60 | `conflict_plot_over_street` |
| 6,0 | reworked | 6_0 | — | 0.0 | 0.0 | 0.0 | 0/0 | 2 | 1404 | 48 | `no_contract_plot` |
| 3,1 | reworked | 3_1 | workshop_west | 12.0 | 0.0 | 12.0 | 1/0 | 2 | 1488 | 72 | `blocked_frontage` |
| 4,1 | reworked | 4_1 | workshop_west, megablock_east, workshop_east | 128.0 | 80.0 | 48.0 | 3/3 | 3 | 2040 | 96 | `partial` |
| 5,1 | reworked | 5_1 | megablock_r3r5, megablock_east | 48.0 | 24.0 | 24.0 | 2/1 | 2 | 1788 | 72 | `partial` |
| 6,1 | reworked | 6_1 | megablock_r3r5 | 52.0 | 0.0 | 52.0 | 1/0 | 2 | 1848 | 60 | `blocked_frontage` |
| 3,2 | reworked | 3_2 | — | 0.0 | 0.0 | 0.0 | 0/0 | 2 | 1488 | 72 | `no_contract_plot` |
| 4,2 | reworked | 4_2 | — | 0.0 | 0.0 | 0.0 | 0/0 | 2 | 1788 | 72 | `no_contract_plot` |
| 5,2 | reworked | 5_2 | — | 0.0 | 0.0 | 0.0 | 0/0 | 2 | 1548 | 60 | `no_contract_plot` |
| 6,2 | reworked | 6_2 | — | 0.0 | 0.0 | 0.0 | 0/0 | 2 | 1404 | 48 | `no_contract_plot` |

## 10 plot fragments

| fragment | parcel | source | plot x/z | frontage edge | street | build-to m | surface | served/length m | doors | overlap m2 | status |
|---|---|---|---|---|---|---|---|---|---|---|---|
| 3,0/megablock_west | megablock_west | contract | 416-486 / 36-100 | 2 | R2 | 49.65 | — | 0.0/70.0 | 1 | 0 | `blocked_frontage` |
| 4,0/megablock_east | megablock_east | contract | 600-640 / 80-128 | 3 | R2 | 97.45 | — | 0.0/40.0 | 1 | 0 | `blocked_frontage` |
| 5,0/megablock_east | megablock_east | contract | 640-676 / 80-128 | 3 | R5 | 10.02 | carriageway 1 | 17.5/48.0 | 1 | 299 | `conflict_plot_over_street` |
| 3,1/workshop_west | workshop_west | contract | 500-512 / 146-170 | 1 | R3 | 16.88 | — | 0.0/12.0 | 1 | 0 | `blocked_frontage` |
| 4,1/workshop_west | workshop_west | contract | 512-560 / 146-170 | 3 | R3 | 36.71 | — | 0.0/48.0 | 1 | 0 | `blocked_frontage` |
| 5,1/megablock_r3r5 | megablock_r3r5 | contract | 744-768 / 130-174 | 1 | R3 | 33.35 | — | 0.0/24.0 | 1 | 0 | `blocked_frontage` |
| 6,1/megablock_r3r5 | megablock_r3r5 | contract | 768-820 / 130-174 | 3 | R3 | 21.86 | — | 0.0/52.0 | 1 | 0 | `blocked_frontage` |
| 4,1/megablock_east | megablock_east | frozen | 600-664 / 128-140 | 2 | R5 | 7.07 | sidewalk sidewalk_north | 64.0/64.0 | 2 | 0 | `compliant` |
| 5,1/megablock_east | megablock_east | frozen | 600-664 / 128-140 | 2 | R5 | 7.07 | sidewalk sidewalk_north | 64.0/64.0 | 2 | 0 | `compliant` |
| 4,1/workshop_east | workshop_east | frozen | 600-640 / 164-196 | 0 | service_lane_east | 3.00 | sidewalk sidewalk_workshop_front | 40.0/40.0 | 3 | 80 | `compliant_fixture_overlay` |

## Metrics

| metric | W3 before | W3 after (claimed) | v0.2.7 measured |
|---|---|---|---|
| longest blank | 128.0 m | 40.0 m | 70.0 m (3,0/megablock_west) |
| served % | 26.65 | 56.0 | 30.53 (121.5 of 398.0 m) |
| level changes | 0 | 1 | 1 |
| silhouettes | 5 | 8 | 8 |
| dead ends | 1 | 0 | 0 |
| doors | 46 | 46 | 10 contract + 4 frozen |
| blank frontage | — | — | 276.5 m |
| fallback fragments | — | — | 6 |
| plot over owned street | — | — | 379.0 m2 |
| valley | 10,608 m2 | 10,608 m2 | 10,608 m2, unbridged |

## Blockers

- **B1** the folded contract drops the slice's R5 frontage surfaces — the all-chunk contract emits residual_terrain under both fixture plots; sidewalk_north and sidewalk_workshop_front exist only in captures/v027/w1-overlay/inputs/surfaces.json. Handover: consume the frozen slice surfaces for these two parcels, as the R1 frontage record already does (`Game Planner (surface contract)`).
- **B2** contract plot clips overlap the slice's R5 corridor — the 4,1 megablock clip overlaps 720 m2 of slice R5 walking/driving surfaces (sidewalk_north 160, sidewalk_south 200, carriageway_r5_west 280, service lane 80); the 5,1 clip overlaps 382 m2. Handover: re-cut both clips; this wave declares the frozen plot as the fixture plot limit (`Game Planner (surface contract)`).
- **B3** the fixture plot overlaps the folded R5 band — 23 m2 in 4,1 and 229 m2 in 5,1 against the folded contract's R5 carriageway/sidewalk. Handover: pick one R5 alignment before city-wide generation; the slice plot stays frozen meanwhile (`Game Planner + Level Designer`).
- **B4** the 5,0 plot sits under an owned street — 299 m2 of owned R5 carriageway/sidewalk under the 640-676 x 80-128 clip. Handover: re-cut the 5,0 clip along R5 (`Game Planner (surface contract)`).
- **B5** six fragments have no owned frontage — build-to 49.65 m (3,0), 97.45 m (4,0), 16.88 m (3,1), 36.71 m (4,1 workshop_west), 33.35 m (5,1 megablock_r3r5), 21.86 m (6,1 megablock_r3r5). Handover: extend the owned sidewalk/carriageway to these plots or re-cut them; district data marks them blocked (`Game Planner (surface contract)`).
- **B6** seven reworked chunks have no contract plot limit — chunks 5,-1 6,-1 6,0 3,2 4,2 5,2 6,2 carry 16 W3 masses and 16 doors but zero plot_limits. Handover: publish plot limits for these chunks (`Game Planner (surface contract)`).
- **B7** contract doors are authored against the district parcel, not the chunk clip — 9 of 10 contract doors sit 0.85-70.74 m outside their fragment; only the 5,0 door stays inside (11.98 m from its edge). Handover: use the frozen fixture doors where they exist and re-derive the rest after the plot re-cut (`Game Planner (surface contract)`).
- **B8** there is no party wall between distinct parcels — all six shared edges are intra-parcel chunk splits at x=512, x=640 and x=768. Handover: read party_walls; intra_parcel_splits lists the exclusions (`Level Designer (recorded)`).
- **B9** frontage_on design intent is not a ground frontage — megablock_west declares U1 (level upper, y 14.1) and megablock_r3r5 declares R5 at 71.47 m. Handover: read frontage_on_ground; frontage_on stays as design intent only (`Level Designer (recorded)`).
- **B10** R5 stays staged and unactivated — ports.json keeps R5 pending and unbound; no port, street or minimap change in this wave. Handover: wait for the port activation wave (`Level Designer + Game Planner`).
