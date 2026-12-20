# v0.2.9 — the walled old city plan frame

Branch: `v029-walled-frame` (from `origin/main` at `b1f9680`).  Not pushed.

v0.2.9 grows the Chongqing plan from the playable 6 x 7 slice to the complete
old city inside the Ming–Qing wall: **183 chunks, 225 street blocks and 626 ODbL
buildings**, with the wall circuit and all 17 gates as plan data, the Yangtze
and Jialing water polygons, and the 42 shipped chunks pinned byte-for-byte.

## Counts

| item | value |
| --- | --- |
| chunks | **183** = 179 wall-touched cells + the 42 shipped slice cells (38 overlap) |
| axis-aligned grid | 19 x 16 = 304 cells (cx -7..11, cz -3..12) |
| blocks | **225** street blocks, >= 400 m², 2,583.2 m² median, 2.368 km² total |
| buildings | **626** OSM footprints inside the circuit (866 queried, 1 without a measured footprint) |
| compiled lots | 616 (10 block-scale complexes reported instead of truncated) |
| wall | **6,545.2 m** reconstructed; 8,720 m documented, 4,364 m surviving; 2.387 km² enclosed |
| gates | **17** — 9 open / 8 closed; **8 surveyed, 4 derived, 5 inferred** |
| streets | 20 named main streets (22.11 km) over a 604-way network |
| water | Yangtze 4.354 km², Jialing 1.962 km² (1.391 km² inside the 19 x 16 frame) |
| land use | 31 OSM parcels (commercial / green / open space / residential) |
| shipped slice | 42 chunks, 139 lots, sha256 `b3a8b49c…` pinned; 134 lots reappear in the plan unchanged |

### Gates by confidence

| confidence | count | meaning |
| --- | --- | --- |
| `surveyed` | 8 | a gate way, gate node or surviving masonry in OSM |
| `derived` | 4 | a named toponym or street stub pins the position |
| `inferred` | 5 | the position follows the circuit geometry and the historical list |

Openness is a separate field: 9 gates stay open as drawn routes, 8 are closed
wall stubs.  Every gate keeps `name_zh`, `name_en`, `name_pinyin`, `confidence`,
`openness`, `bank_offset_m` (distance from the nearer river body) and its ring
station, and the validator proves each one sits on the circuit (<= 1 m).

## What changed

| path | change |
| --- | --- |
| `map_sources/chongqing/old_city/` | **new** — the v0.2.8 research dataset committed verbatim (wall, gates, streets, shorelines, `stats.json`, `sources.md`, `plan.md`, `raw/` with the seven Overpass extracts, the generator) plus `README.md` and `ATTRIBUTION.md` |
| `plan/schema.json` | schema v2: slice frame with an explicit 19 x 16 chunk grid (`cx -7..11`, `cz -3..12`), negative chunk indices allowed, chunk-set rule, gate/block/water contracts, `building_kind_land_use` fallback, `existing_slice` pin |
| `plan/wall.json` | **new** — circuit ring, 6,545.2 m, 2.387 km², 17 gates with confidence, name, openness, ring station and bank offset |
| `plan/water.json` | **new** — Yangtze and Jialing polygons, closed rings, ODbL provenance |
| `plan/streets.json` | **new** — the 20 named main streets with class, width and length |
| `plan/blocks.json` | **new** — 225 blocks, ring + area, ≥ 400 m² |
| `plan/districts.json` | 9 districts partitioning the 183 cells, with measured density bands and DEM elevation |
| `plan/terrain.json` | 9 rows sampled from the Copernicus DEM (replacing the 13 x 9 synthetic grid) |
| `plan/land_use.json` | OSM zoning (31 parcels) instead of 8 synthetic rectangles |
| `plan/lots.json` | no active override; the four v0.2.7 scaffold rows are kept verbatim under `retired` |
| `plan/geo/*` | real ODbL import: 604 roads, 626 footprints, 626 heights, 31 parcels, 2 water bodies, one Copernicus DEM grid |
| `tools/build_cq_walled_plan.py` | **new** — deterministic data prep (shapely) that writes the documents above and the census |
| `tools/build_city_plan.py` | non-rectangular chunk sets, negative indices, ring parcels, building-kind land-use fallback, per-district measured density, new frame census, 2 m sidewalk margin, arterial conflict counting |
| `tools/validate_city_plan.py` | wall/water/block/census/confinement gates, dependency-free chunk-set recomputation (Sutherland–Hodgman clip of the circuit) |
| `tools/render_walled_plan.py` | **new** — SVG + PNG plan render of the full walled city |
| `tools/geo_import.py` | honours `metres_per_degree_lon/lat` and `offset_m` declared by the manifest (the slice frame needs its exact constants) |
| `tools/tests/test_chongqing_plan.py` | pins updated (9 districts, 183 chunks, 225 blocks, 626 buildings, 17 gates, ODbL provenance) plus a `WalledFrameTest` class |
| `tools/city_pipeline.py` | Chongqing profile districts are the 9 walled districts |

## Method

1. **Frame.**  The plan adopts the shipped slice frame unchanged —
   `x = (lon-106.575)*96898.57 + 512`, `z = (29.571-lat)*110845.24 - 512` — so the
   42 shipped chunk ids (`cq028:chunk:<cx>,<cz>`, `cx 0..5`, `cz 0..6`) keep their
   coordinates and contents.  The chunk set is the cells the circuit overlaps by
   more than 1 m² (179), union the 42 shipped cells, which is 183.
2. **Wall and gates.**  `old_city/wall.geojson` carries one reconstructed closed
   circuit (297 stations) and 17 gate points with the research evidence grade.
   Both are copied as plan data; `wall.json` recomputes length, area, ring
   station and bank offset in frame metres.
3. **Water.**  The Yangtze and Jialing bodies come from OSM water relations
   9087399 / 12982622 (the same relations the committed `raw/` extract carries),
   assembled by the geo normalizer and clipped to a 300 m margin around the
   frame.  The raw extract's single outer way encloses the far bank, so the
   normalized assembly is the authoritative water surface; the plan records the
   relation ids and the extract stays in the repository as the trail.
4. **Buildings.**  The raw extract supplies the *membership*: the 866 OSM
   building ways whose centre falls inside the circuit, 626 of which carry a
   measured footprint in the repository's ODbL survey layer.  The plan publishes
   the survey's oriented box (centre, size, yaw, height) so its rows are the same
   boxes the shipped slice compiles; the full source polygon stays in
   `geo/normalized/chongqing_building_lots.json`.
5. **Blocks.**  The street network is clipped to `wall.buffer(+1 m)`, polygonized
   with the wall ring, and every face whose representative point is inside the
   circuit and whose area is ≥ 400 m² is published — 225 blocks, 2,583 m² median,
   which reproduces the v0.2.8 research census exactly.
6. **Districts.**  The 42 shipped cells keep the district the slice gives them
   (`jiefangbei`, `hongyadong`, `jialing_riverside`); the remaining 141 cells go
   to the nearest of the 9 anchors (the 7 gates plus 解放碑 and 洪崖洞).  Density
   bands are *measured*, not targeted: the band is the measured footprint share
   ± 0.08, because the extract — not a design target — decides how much of the
   old city is built.

## Confinement proof

The expansion must not touch the playable slice:

* `assets/maps/chongqing_cbd/building_lots.json` is never written by this work.
* `compiled/frame_census.json#existing_slice.rows_sha256` pins the 42 chunk rows:
  `sha256(json.dumps(chunks, sort_keys=True, separators=(',', ':')))` =
  `b3a8b49c455c…` (full value in the census).
* `frame.confinement` recomputes the digest on every validation run, proves the
  42 ids are still the 6 x 7 window and still inside the plan chunk set, and
  proves 134 of the 139 shipped lots reappear with an identical size, height and
  centre (<= 2 cm).  The other five buildings sit outside the circuit — they are
  the Jialing waterfront strip of the slice, which is one of the four shipped
  cells outside the old city — so the walled plan does not carry them; they stay
  in the runtime slice untouched.

## Interpretation notes

* **The v0.2.7 synthetic scaffold is retired.**  Its frame was schematic
  (nominal origin, 6 x 4 chunks, 42 lots) and the research (§3.1) requires the
  expansion to live in the slice frame; a frame change moves every projected
  coordinate, so the scaffold could not both move and stay byte-identical.  The
  compiled *slice* — the only content the game ships — is untouched and pinned.
  The four authored lot rows survive verbatim under `lots.json#retired`.
* **10 block-scale complexes** (来福士 408 x 296 m, 日月光中心广场, 大都会广场,
  国泰广场, 地王广场, 庆隆海客瀛洲, 复星国际中心, 水晶连廊 …) are in the building
  layer but not in the lot layer: the `LotSpec` massing contract has no
  multi-chunk row, so they are reported (`lots_skipped_oversize` = 10) instead of
  truncated.
* **121 of 616 measured lots touch an arterial carriageway corridor.**  OSM
  centrelines are approximate and old Chongqing buildings front their street
  walls; the plan counts and publishes the conflict instead of deleting
  buildings, while an *authored* lot that covers a road still fails hard.
* **Footprints are oriented boxes**, the plan's massing primitive and the shape
  the survey layer already derives.  No exterior geometry or mesh is authored
  here; nothing in `crates/` or `assets/` changes.
* **No GPU is involved.**  The plan render is a 2D vector/raster drawing, so the
  usual headless-GPU limitation does not apply to this deliverable; the runtime
  slice still needs a Vulkan/Metal/DX12 GPU to be seen in 3D.

## Verification

```
python3 tools/build_cq_walled_plan.py --check          # 15 documents in sync
python3 tools/build_city_plan.py --city chongqing --check
python3 tools/validate_city_plan.py --city chongqing   # 10 passed, 0 failed
python3 -m unittest discover -s tools/tests            # see the run log
```

Validator checks: `plan.documents`, `plan.geography`, `frame.chunk_set`,
`frame.wall`, `frame.water`, `frame.blocks`, `frame.confinement`, `geo.import`
(7,600 per-feature checks), `compiled.document`, `frame.census`.

## Artifacts

| artifact | path | sha256 |
| --- | --- | --- |
| plan render (PNG, 4371 x 3907) | `captures/v029/walled-frame/walled-city-plan.png` | `f90a97005481ba65786888e4282891fe117ea1a8a569553494a66864cccda6ac` |
| plan render (SVG, same scene) | `captures/v029/walled-frame/walled-city-plan.svg` | `32283ff02f5c9844f4490ef98f1096efa398f34fb9168f9ac1508025f6564573` |
| counts report (this file) | `captures/v029/walled-frame/report.md` | listed in `SHA256SUMS` |
| counts JSON | `captures/v029/walled-frame/counts.json` | `47abc749ceb919b056db3e554eb74c8da37b9ab54460f80a9371a239ede39793` |
| checksum manifest | `captures/v029/walled-frame/SHA256SUMS` | — |

The published copies live under
`$TRAE_USER_SHARED_PATH/agv2_d67031c7aabbb7fd8bc193ebc50842178f275e86/v029-frame/`
on the team shared disk, byte-identical to the four files above.

## Sources

* OpenStreetMap, ODbL-1.0, © OpenStreetMap contributors
  (`map_sources/chongqing/old_city/ATTRIBUTION.md`).
* Copernicus DEM GLO-30 (© DLR / Airbus, provided under Copernicus).
* Wall reconstruction method and gate evidence: `old_city/sources.md`.
* Shipped slice frame: `crates/GTCSA/src/city_chunks/geography_cq.rs`,
  `tools/build_cq_slice.py`.
