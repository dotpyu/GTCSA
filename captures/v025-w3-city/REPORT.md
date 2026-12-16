# W3 — generated-city density, frontage and skyline (v0.2.5)

Branch `trae/v025-w3-city`, based on `main` `ddec5d9e67048f20478785a0fb5dd5d992566e44`.
Source of truth: `crates/GTCSA/src/city_chunks/district_plan.rs` plus the canonical
`assets/maps/hk_downtown/{building_lots,metamap}.json`; every number below is read from the
regenerated [v024_world_fixture.json](../../assets/maps/hk_downtown/v024_world_fixture.json).

| item | value |
|---|---|
| world digest | `12a31ef35868c314` |
| fixture SHA-256 | `e65caf777de66bb7b5b90b378bd934a3a7d7af60ef74b209b4a25ddb3fbb76be` |
| W3 parcels | **142** (137 street-frontage + 5 landmarks) |
| chunks with new frontage | **35 / 49** buildable chunks; 7 waterfront chunks stay open; 2 chunk(s) lack headroom below 44%; 9 have no free lane-facing strip; the signed seam is untouched |
| covered buildable frontage | **4464 m → 7601 m** of 32896 m (13.6% → **23.1%**) |
| usable entrances | **197 → 339** |
| mean longest blank frontage | **75.5 m → 70.2 m** (buildable chunks) |
| footprint cap | 44% (D6 band stays ≤45%; one legacy chunk is already 50.7% and receives no massing) |
| generated street network | **778 lane runs / 40,759 m** meshed (was 0 m outside Des Voeux), **190 flyover deck spans**, **180,886 road tris** |
| street draw budget | **8 submissions** (4 hero + 4 merged road meshes) and high batches still **63 ≤ 64** |

## 1. Seam vs trial audit

SEAM `(-2,-1)` is the signed D5 street slice; TRIAL `(-3,-2)` is the first fully generated district block.

| measured dimension | SEAM `(-2,-1)` | TRIAL `(-3,-2)` |
|---|---:|---:|
| eligible (buildable) land | 7680 m2 | 5760 m2 |
| excluded land | 8704 m2 | 10624 m2 |
| excluded reasons | carriageways + 6 m sidewalks + corridor keep-out | carriageways + 6 m sidewalks + lane clearances |
| buildable frontage | 818 m | 817 m |
| covered frontage | 20.0% (unchanged) | 12.7% → **25.1%** |
| longest blank frontage | 96 m | 56 m → **48 m** |
| blank runs ≥ 6 m | 22 | 28 |
| usable entrances | 12 | 6 → **10** |
| skyline buildings ≥ 80 m | 0 | 1 |
| traversable boundary links | 3 | 2 |
| lanes drawn on the minimap but with no street ribbon | 638 m (Des Voeux Road Central Tramway, Des Voeux Road West, Rumsey Street, Wyndham Street) | 1308 m (Connaught Road West, Hillier Street, Rumsey Street, Rumsey Street Flyover) |
| W3 parcels added | 0 | 4 |

**Deliberate open land.** SEAM's 96 m blank and 20.0% coverage are
not accidental underdevelopment: the chunk carries the reworked Des Voeux corridor keep-out, the
tram reservation and the signed market frontage bays. W3 adds nothing there, so the D5 metrics,
stop/socket anchors and corridor colliders stay identical.

**Accidental underdevelopment.** TRIAL at v0.2.4 had 12.7% covered
frontage and only 6 usable entrances across 817 m of
buildable street edge — blocks sat on a jittered lattice with no street facing. W3 adds
4 contiguous parcels, lifting coverage to 25.1% and entrances to
10; the longest blank drops 56 → 48 m.

**Roads that were minimap-only.** At v0.2.4 only the compiled Des Voeux corridor had a street
ribbon mesh; every other lane in the city — including the elevated `Rumsey Street Flyover`
(metamap y≈6.5) — was drawn by the minimap but had no kerb, surface or sidewalk underfoot. That was
100% of the non-Des-Voeux lane metres in both chunks. v0.2.5 now meshes all of it (see §2), so the
audit column below keeps its honest "was minimap-only" measurement while the geometry is covered.

## 2. Generated street network (v0.2.5)

The compiled hero ribbon is one authored `StreetSpec`. Everything else is generated from the
metamap with the same section language, in `street_net::build_lane_meshes`:

| item | value |
|---|---|
| lane runs meshed | **778** (split where a lane crosses the Des Voeux corridor) |
| centreline metres | **40,759 m** vs 40,873 m audited as minimap-only (99.7%) |
| carriageway | wet-HK asphalt, metre UVs (`u = station/4`), same material as Des Voeux |
| kerb + footpath | 0.12 m granite curb + 2.4 m paving band, skipped where another lane owns the space |
| merging | one asphalt, one paving, one curb and one bridge mesh for the whole city |
| triangles | 41,048 asphalt + 55,138 paving + 81,304 curb + 3,396 bridge = **180,886** |
| draws | **4** generated submissions; hero 4; total 8 << 64 |
| flyover | **190 deck spans**, top **6.50 m**, underside **5.50 m** (1.0 m thick), piers every 24 m |
| deck colliders | published as `bridge_deck` / `bridge_pier`; a ramp within 2 m of grade is solid to the street so no box starts between 0 and 1 m |
| ground query | `Street` stays at grade under the deck; `Bridge` returns 6.50 on the deck, so a tyre and a foot agree on their own layer |

Junction handling matches the hero rule as closely as a runtime network allows: crossing surfaces
get sub-centimetre per-lane offsets instead of z-fighting, and sharp turns get a corner patch
instead of a wedge. No lane-facing segment is left unmeshed; the coverage test rasterises the
actual asphalt triangles and walks every 2 m sample of every run against them.

## 3. District massing rules

Five rules, one per district. All share one metric contract: a parcel must be fully inside its
chunk with a 5 m boundary margin, clear of the coarse buildable mask, clear of every lane by at
least the published sidewalk band, clear of authored anchors and parked vehicles, and touching
another parcel within 0.9 m. Only depth, bay rhythm, height band, alley width
and preferred archetypes differ.

| district | rule | depth | bay | height band | alley rhythm | archetypes (restricted to facade materials the chunk already draws) |
|---|---|---|---:|---:|---|---|---|
| sheung_wan | `w3_market_terrace` | 11 m | 5–8 m | 12–24 m | every 3 parcels, 4 m | tong_lau_shophouse, alley_shophouse, colonial_bank_colonnade |
| central | `w3_financial_canyon` | 13 m | 6–10 m | 26–54 m | every 4 parcels, 4 m | glass_curtain_wall_tower, brutalist_financial_tower, colonial_bank_colonnade |
| admiralty | `w3_civic_colonnade` | 13 m | 7–12 m | 22–46 m | every 4 parcels, 6 m | colonial_bank_colonnade, glass_curtain_wall_tower, mid_rise_residential |
| wan_chai | `w3_neon_arcade` | 11 m | 5–9 m | 16–38 m | every 3 parcels, 4 m | neon_cyber_arcade, tong_lau_shophouse, alley_shophouse |
| mid_levels | `w3_stepped_terrace` | 10 m | 6–10 m | 20–66 m | every 5 parcels, 6 m | mid_rise_residential, mid_rise_residential, alley_shophouse |

- A run keeps its offset until the free-cell edge shifts by more than 1 m, so a run is a wall, not a row of boxes.
- Party gap is 0.45 m (Hong Kong party wall); a full alley opens every N parcels.
- Isolated parcels are deleted after placement: a survivor touches an existing block or another new parcel.
- Archetypes are filtered to facade materials already present in that chunk, so densifying never raises the far-field batch budget.
- No bridge or overpass is invented. The only elevated layer (Rumsey Street Flyover) is excluded from the massing mask and left as an open undercroft.

## 4. Skyline landmarks

| id | district | chunk | centre (x,z) | height | archetype |
|---|---|---|---:|---:|---|
| `v025/landmark/sheung_wan_market_crown` | sheung_wan | (-3,-1) | -348, -108 | 96 m | neon_cyber_arcade |
| `v025/landmark/mid_levels_ridge_tower` | mid_levels | (-2,3) | -232, 472 | 118 m | mid_rise_residential |
| `v025/landmark/central_financial_spire` | central | (0,-2) | 20, -176 | 148 m | brutalist_financial_tower |
| `v025/landmark/admiralty_harbour_glass` | admiralty | (1,0) | 220, 20 | 132 m | glass_curtain_wall_tower |
| `v025/landmark/wan_chai_neon_crown` | wan_chai | (6,0) | 876, 64 | 104 m | neon_cyber_arcade |

Each landmark is the tallest parcel W3 adds to its chunk, resolves from its stable id via
`resolve_world_anchor`, and is verified not to overlap a base parcel, facility or authored anchor.

## 5. Density / frontage table (all sampled chunks)

Eligible area is the D6 4 m-cell buildable land; excluded area is the rest of the 16,384 m2 chunk
(roads, sidewalks, water, plazas). "Covered" counts 1 m frontage samples within 2 m of a facade.
Waterfront chunks are published with 0 eligible land. Rows are ordered south→north, west→east.

| chunk | district | eligible m2 | excluded m2 | buildable frontage m | covered frontage base → now | longest blank m base → now | entrances base → now | tall buildings ≥80 m | boundary links | generated ribbon m (was minimap-only) | W3 parcels |
|---|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| (-3,-2) | sheung_wan | 5760 | 10624 | 817 | 12.7% → 25.1% | 56 → 48 | 6 → 10 | 1 | 2 | 1308 | 4 |
| (-2,-2) | sheung_wan | 5440 | 10944 | 789 | 12.4% → 20.0% | 36 → 36 | 7 → 9 | 1 | 3 | 1340 | 2 |
| (-1,-2) | central | 10240 | 6144 | 768 | 22.7% → 34.4% | 78 → 34 | 3 → 6 | 2 | 2 | 768 | 3 |
| (0,-2) | central | 10240 | 6144 | 768 | 7.0% → 15.6% | 68 → 68 | 3 → 4 | 5 | 3 | 768 | 1 |
| (1,-2) | admiralty | 7680 | 8704 | 896 | 12.5% → 17.2% | 64 → 32 | 4 → 5 | 5 | 4 | 1024 | 1 |
| (2,-2) | admiralty | 0 | 16384 | 0 | 0.0% → 0.0% | 0 → 0 | 0 → 0 | — | 3 | 1024 | 0 |
| (3,-2) | wan_chai | 0 | 16384 | 0 | 0.0% → 0.0% | 0 → 0 | 0 → 0 | — | 3 | 1024 | 0 |
| (4,-2) | wan_chai | 0 | 16384 | 0 | 0.0% → 0.0% | 0 → 0 | 0 → 0 | — | 3 | 1152 | 0 |
| (5,-2) | wan_chai | 0 | 16384 | 0 | 0.0% → 0.0% | 0 → 0 | 0 → 0 | — | 3 | 1152 | 0 |
| (6,-2) | wan_chai | 0 | 16384 | 0 | 0.0% → 0.0% | 0 → 0 | 0 → 0 | — | 2 | 1024 | 0 |
| (-3,-1) | sheung_wan | 7680 | 8704 | 816 | 32.8% → 45.1% | 78 → 78 | 9 → 12 | 1 | 3 | 1280 | 3 |
| (-2,-1) | sheung_wan | 7680 | 8704 | 818 | 20.0% → 20.0% | 96 → 96 | 12 → 12 | — | 3 | 638 | 0 |
| (1,-1) | admiralty | 9216 | 7168 | 672 | 21.7% → 35.4% | 96 → 80 | 4 → 6 | 4 | 3 | 1104 | 2 |
| (2,-1) | admiralty | 9216 | 7168 | 672 | 22.6% → 31.5% | 56 → 56 | 3 → 5 | 2 | 4 | 1152 | 2 |
| (3,-1) | wan_chai | 0 | 16384 | 0 | 0.0% → 0.0% | 0 → 0 | 0 → 0 | — | 4 | 1152 | 0 |
| (4,-1) | wan_chai | 0 | 16384 | 0 | 0.0% → 0.0% | 0 → 0 | 0 → 0 | — | 4 | 1280 | 0 |
| (5,-1) | wan_chai | 7680 | 8704 | 912 | 7.7% → 27.9% | 96 → 96 | 3 → 10 | 2 | 4 | 1280 | 7 |
| (6,-1) | wan_chai | 9216 | 7168 | 480 | 8.3% → 52.1% | 96 → 70 | 2 → 10 | — | 3 | 1152 | 8 |
| (-3,0) | sheung_wan | 6400 | 9984 | 1120 | 8.2% → 8.2% | 56 → 56 | 8 → 8 | — | 3 | 896 | 0 |
| (-2,0) | sheung_wan | 6400 | 9984 | 1120 | 17.7% → 17.7% | 68 → 68 | 9 → 9 | 1 | 3 | 896 | 0 |
| (1,0) | admiralty | 7680 | 8704 | 1088 | 7.4% → 12.9% | 64 → 64 | 4 → 5 | 3 | 4 | 768 | 1 |
| (2,0) | admiralty | 7680 | 8704 | 1088 | 20.0% → 26.7% | 64 → 64 | 5 → 7 | 2 | 5 | 768 | 2 |
| (3,0) | wan_chai | 7680 | 8704 | 1088 | 2.2% → 5.1% | 80 → 80 | 2 → 4 | — | 4 | 768 | 2 |
| (4,0) | wan_chai | 6400 | 9984 | 1120 | 18.2% → 30.4% | 68 → 68 | 5 → 11 | 3 | 4 | 896 | 6 |
| (5,0) | wan_chai | 6400 | 9984 | 1200 | 5.0% → 24.5% | 68 → 68 | 4 → 12 | — | 4 | 896 | 8 |
| (6,0) | wan_chai | 7680 | 8704 | 928 | 10.8% → 39.2% | 96 → 96 | 3 → 14 | 2 | 3 | 768 | 11 |
| (-3,1) | sheung_wan | 7680 | 8704 | 736 | 17.1% → 19.3% | 80 → 80 | 6 → 8 | — | 3 | 644 | 2 |
| (-2,1) | sheung_wan | 7680 | 8704 | 736 | 7.9% → 7.9% | 80 → 80 | 5 → 5 | — | 4 | 644 | 0 |
| (-1,1) | central | 12288 | 4096 | 256 | 7.0% → 7.0% | 80 → 80 | 3 → 3 | 5 | 3 | 256 | 0 |
| (0,1) | central | 12288 | 4096 | 256 | 13.3% → 25.0% | 76 → 58 | 2 → 5 | 4 | 3 | 256 | 3 |
| (1,1) | admiralty | 9216 | 7168 | 576 | 10.1% → 18.4% | 64 → 64 | 3 → 7 | 2 | 4 | 512 | 4 |
| (2,1) | admiralty | 9216 | 7168 | 576 | 15.6% → 33.0% | 64 → 56 | 4 → 8 | 3 | 4 | 512 | 4 |
| (3,1) | wan_chai | 9216 | 7168 | 576 | 19.1% → 26.4% | 80 → 80 | 4 → 9 | — | 4 | 512 | 5 |
| (4,1) | wan_chai | 7680 | 8704 | 736 | 5.2% → 11.1% | 80 → 80 | 3 → 8 | — | 4 | 640 | 5 |
| (5,1) | wan_chai | 7680 | 8704 | 832 | 12.0% → 24.3% | 80 → 80 | 3 → 10 | — | 4 | 640 | 7 |
| (6,1) | wan_chai | 9216 | 7168 | 384 | 8.3% → 25.0% | 64 → 50 | 3 → 7 | — | 3 | 516 | 4 |
| (-3,2) | mid_levels | 8720 | 7664 | 664 | 16.9% → 16.9% | 128 → 128 | 4 → 4 | 3 | 3 | 432 | 0 |
| (-2,2) | mid_levels | 9328 | 7056 | 864 | 27.1% → 27.1% | 78 → 78 | 5 → 5 | 3 | 4 | 432 | 0 |
| (-1,2) | mid_levels | 16384 | 0 | 0 | 0.0% → 0.0% | 0 → 0 | 0 → 0 | 6 | 4 | 0 | 0 |
| (0,2) | mid_levels | 16384 | 0 | 0 | 0.0% → 0.0% | 0 → 0 | 0 → 0 | 7 | 4 | 0 | 0 |
| (1,2) | mid_levels | 12288 | 4096 | 512 | 19.5% → 35.2% | 58 → 54 | 3 → 7 | 2 | 4 | 256 | 4 |
| (2,2) | mid_levels | 12288 | 4096 | 512 | 3.9% → 15.6% | 128 → 92 | 2 → 5 | — | 4 | 256 | 3 |
| (3,2) | wan_chai | 12288 | 4096 | 512 | 10.2% → 40.6% | 128 → 106 | 2 → 10 | — | 4 | 256 | 8 |
| (4,2) | wan_chai | 10240 | 6144 | 768 | 25.5% → 33.9% | 88 → 88 | 7 → 12 | 1 | 4 | 384 | 5 |
| (5,2) | wan_chai | 10240 | 6144 | 896 | 8.5% → 20.1% | 128 → 128 | 5 → 11 | 1 | 4 | 384 | 6 |
| (6,2) | wan_chai | 10160 | 6224 | 352 | 18.2% → 38.6% | 58 → 48 | 3 → 7 | 2 | 3 | 304 | 4 |
| (-3,3) | mid_levels | 10240 | 6144 | 768 | 5.2% → 13.0% | 128 → 128 | 3 → 6 | 3 | 2 | 384 | 3 |
| (-2,3) | mid_levels | 10240 | 6144 | 768 | 8.3% → 23.4% | 114 → 94 | 5 → 9 | 3 | 3 | 384 | 4 |
| (-1,3) | mid_levels | 16384 | 0 | 0 | 0.0% → 0.0% | 0 → 0 | 0 → 0 | 2 | 3 | 0 | 0 |
| (0,3) | mid_levels | 16384 | 0 | 0 | 0.0% → 0.0% | 0 → 0 | 0 → 0 | 1 | 3 | 0 | 0 |
| (1,3) | mid_levels | 12288 | 4096 | 512 | 19.5% → 27.3% | 46 → 44 | 4 → 6 | 1 | 3 | 256 | 2 |
| (2,3) | mid_levels | 12288 | 4096 | 512 | 14.8% → 29.7% | 60 → 60 | 4 → 7 | 2 | 3 | 256 | 3 |
| (3,3) | mid_levels | 12288 | 4096 | 512 | 10.9% → 10.9% | 128 → 128 | 3 → 3 | — | 4 | 256 | 0 |
| (4,3) | mid_levels | 10240 | 6144 | 768 | 12.0% → 14.6% | 128 → 128 | 6 → 7 | 3 | 5 | 384 | 1 |
| (5,3) | mid_levels | 10240 | 6144 | 896 | 13.8% → 16.1% | 128 → 128 | 7 → 8 | 3 | 4 | 384 | 1 |
| (6,3) | mid_levels | 12288 | 4096 | 256 | 14.1% → 21.9% | 42 → 42 | 2 → 3 | 1 | 2 | 256 | 1 |

## 6. Routes across the boundary

Both routes are published in the fixture (`routes`) and checked by
`w3_walk_and_taxi_routes_cross_the_hero_boundary`.

| id | kind | points |
|---|---|---|
| `v025/route/seam_market_walk` | walk | (-120,-12) → (-160,-13) → (-200,-13.5) → (-240,-14) → (-256,-12) → (-258,-40) → (-258,-80) → (-258,-120) → (-258,-160) → (-258,-190) → (-270,-199) → (-300,-199) |
| `v025/route/des_voeux_taxi` | taxi | (-120,-15) → (-180,-15) → (-250,-15) → (-256,-15) → (-256,-9) → (-280,-9) → (-315,-9) → (-318,-20) → (-318,-80) → (-318,-150) → (-318,-200) |

The walk route starts inside the hero envelope (`x ≥ -128`), crosses the seam and ends in the
non-adjacent trial chunk; every 2 m sample is outside every building collider. The taxi route stays
within 4 m of a published lane centreline for its full length and is clear of every parcel.
[plan_view.svg](plan_view.svg) is the same evidence as a top-down generated plan: base/D6 parcels,
W3 parcels, open facilities, both routes and the landmark markers over the canonical lane network.

## 7. Preservation and determinism evidence

| check | result |
|---|---|
| `cargo test -p GTCSA --bin GTCSA` | **458 passed, 0 failed** |
| `python3 tools/build_hk_chunks.py --check` | passed: 49 buildable chunks, footprint 24.0–50.7%, 55 facilities, 1 legacy over-density exception |
| `GTCSA_REGEN_WORLD_FIXTURE=1` twice + `cargo clean -p GTCSA` rebuild | fixture SHA-256 `e65caf777de66bb7…` identical all three times; digest `12a31ef35868c314` |
| `two_clean_compiles_produce_identical_digests` / `w3_regeneration_is_deterministic_for_massing_and_frontage` | pass |
| `w3_massing_parcels_extend_blocks_and_stay_clear` | no parcel overlaps a lot, lane, anchor or chunk edge; no isolated parcel |
| `w3_landmarks_anchor_five_district_skylines` | 5/5 resolve; one per district |
| `w3_frontage_audit_measures_the_seam_and_the_trial_block` | seam untouched, trial coverage/entrances rise, citywide coverage >1.5× base |
| `w3_density_rows_publish_massing_and_exclusions` | every massing count and exclusion reason published |
| `d6_hero_chunks_and_every_authored_anchor_are_preserved` | authored/hero anchors and mission destinations unchanged |
| `minimap_lots_route_through_the_compiled_world` | minimap still draws 601 lots / 60 districts / 7 markers |
| `chunk_coverage_is_sixty_chunks_with_no_gaps` | every chunk HLOD stays ≤ 1500 tris |
| `expansion_high_detail_switches_before_the_street_budget_breaks` | worst high-batch submissions **63 ≤ 64** |
| `generated_road_meshes_cover_every_minimap_only_lane_segment` | every 2 m sample of all 778 runs has asphalt; every chunk with minimap-only metres has a ribbon |
| `flyover_deck_has_an_underside_and_its_own_walkable_layer` | top 6.50 / underside 5.50, Bridge query 6.50, Street query 0 under the deck, published deck collider agrees |
| `generated_roads_keep_the_street_draw_budget` | 4 merged road groups (8 street submissions), high batches still ≤ 64 |
| `generated_road_meshes_regenerate_identically` | two builds byte-identical for all four meshes |

Runtime smoke from the capture run:
`[city] hk_city chunks=56 authored=4 lots=601 batches=369 hlod_meshes=56 hlod_tris=60896 high_tris=111804 road_tris=180886`,
`ground colliders ground=229 backstop=1 buildings=837 total=1067`, `[minimap] roads=421 buildings=601 districts=60 markers=7`,
`[vehicle] parked registered=87 active=24`. Buildings rise by the 190 deck/pier boxes; ground,
backstop, stop, socket, parking, draw and route counts are unchanged, and `world_draws` stays 1938
because the road network merges into four submissions.

## 8. Captures (pedestrian height, 1.9 m eye)

Rendered with the wgpu 31 build against **lavapipe (software Vulkan)** inside the container, so
lighting and materials may differ from a real GPU. All three are 1024×576.

| file | pose | shows |
|---|---|---|
| [hero_edge.png](hero_edge.png) | `--cam-pos -120,1.9,-12 --cam-yaw -1.5708` | hero edge looking west into the reworked seam: street canyon, neon, skyline |
| [near_generated_block.png](near_generated_block.png) | `--cam-pos -258,1.9,-120 --cam-yaw 3.1416` | Rumsey Street inside the trial chunk: continuous street wall, varied rooflines, flyover corridor ahead |
| [non_adjacent_wan_chai.png](non_adjacent_wan_chai.png) | `--cam-pos 786,1.9,-37.9 --cam-yaw 1.571` | Wan Chai `(6,-1)`: new 52%-covered frontage run, arcade canopy, skyline behind |

The captures now show asphalt, kerbs and footpaths in the generated districts; only the lane
texture and lighting differ from the authored Des Voeux corridor because the same materials are
sampled with metre UVs.

## 9. Remaining limits

1. **Flyover dressing** — the deck is a plain 1.0 m box with fascia and piers; there are no
   guardrails or expansion joints. The metamap has no guardrail layer, so inventing one would be
   new schema.
2. **Junction stitching** — crossings use sub-centimetre surface offsets rather than explicit
   junction ownership polygons; the hero corridor keeps its authored trim/ownership.
3. **Budget coupling** — massing is capped at 44% footprint, 10 parcels/chunk, and by the existing
   HLOD (1500 tris) and 64-submission draw budgets. Reusing only facade materials already in the
   chunk is what keeps the draw budget at 63.
4. **No new plazas** — the 55 canonical facilities (parks, plazas, civic) are preserved; W3 only
   fills street frontage around them and leaves 4–6 m alleys between runs.
