# Chongqing walled old city — second city plan

This directory is the authored source for the GTCSA second city map.  v0.2.9
grew the plan frame from the shipped 6 x 7 playable slice to the full **19 x 16
walled grid**: 183 chunks, 225 street blocks and 626 ODbL buildings inside the
Ming–Qing city circuit.  It sits beside the Hong Kong map (`map_hk_*`,
`assets/maps/hk_downtown`) without reading, writing or moving any HK document.

```
schema.json      frame (slice frame, local metres), chunk grid, enums, contracts
districts.json   9 districts partitioning the 183-cell chunk set
land_use.json    zoning = the mapped OSM land-use areas inside the circuit
terrain.json     per-district elevation band sampled from the Copernicus DEM
lots.json        authored lot overrides (none active in v0.2.9; v0.2.7 rows kept)
wall.json        the wall circuit (6,545.2 m) and all 17 gates
water.json       the Yangtze and Jialing water polygons
streets.json     the 20 named main streets inside the circuit
blocks.json      the 225 street blocks (>= 400 m2)
geo/             normalized ODbL import (roads, footprints, heights, land use,
                 water, Copernicus DEM) — see "Geo import" below
compiled/        deterministic build output (do not hand-edit)
```

`compiled/building_lots.json` mirrors the shape of
`assets/maps/hk_downtown/building_lots.json` (`chunks[].lots`,
`chunks[].facilities`) and adds `plan_context` + `lotspec_projection` so the
information `LotSpec` drops is visible instead of silent.  It also carries a
`frame_census` block, and `compiled/frame_census.json` is the standalone counts
report (chunks, blocks, buildings, wall metres, gates by confidence, water).

## Release numbers (v0.2.9)

| item | value |
| --- | --- |
| chunk set | 183 = 179 wall-touched cells + the 42 shipped slice cells (38 overlap) |
| axis-aligned grid | 19 x 16 = 304 cells; ~a quarter of the bbox is river |
| wall | 6,545.2 m reconstructed (8,720 m documented, 4,364 m surviving), 2.387 km² |
| gates | 17 — 9 open / 8 closed; 8 `surveyed` / 4 `derived` / 5 `inferred` |
| blocks | 225 faces >= 400 m², 2,583 m² median |
| buildings | 626 ODbL OSM footprints inside the circuit (616 lots: the 10 block-scale complexes the lot contract cannot hold are reported, not truncated) |
| streets | 20 named main streets, 22.11 km; 604 network ways behind the blocks |
| water | Yangtze 4.354 km², Jialing 1.962 km² (1.391 km² inside the frame) |
| shipped slice | 42 chunks / 139 lots pinned by sha256, unchanged |

## Run it

All commands run from the repository root.

```bash
# 0. regenerate the plan documents from the committed ODbL dataset (shapely)
python3 tools/build_cq_walled_plan.py
python3 tools/build_cq_walled_plan.py --check

# 1. validate the normalized geo import (licensing + geometry)
python3 tools/validate_geo_import.py --city chongqing

# 2. compile the plan into compiled/building_lots.json (+ import_report.json)
python3 tools/build_city_plan.py --city chongqing

# 3. validate the plan, the import, the walled frame and the committed compile
python3 tools/validate_city_plan.py --city chongqing

# 4. drift gate: the committed document must equal a fresh compile
python3 tools/build_city_plan.py --city chongqing --check

# 5. render the full walled city (SVG + PNG, Pillow + a CJK font)
python3 tools/render_walled_plan.py

# 6. HK is still the same map (read-only, nothing is written)
python3 tools/validate_city_plan.py --city hk
```

`tools/build_city_plan.py --city hk` refuses to run: HK documents are
release-owned, and `tools/build_hk_metamap.py` / `tools/build_hk_chunks.py`
remain their only writers.

Byte-identity proof for HK (also asserted by the scoped tests):

```bash
python3 tools/build_hk_metamap.py --out /tmp/hk.json && cmp /tmp/hk.json assets/maps/hk_downtown/metamap.json
python3 tools/build_hk_chunks.py --out /tmp/lots.json && cmp /tmp/lots.json assets/maps/hk_downtown/building_lots.json
```

## The frame

`schema.json#frame` is the **shipped slice frame** — the same constants as
`crates/GTCSA/src/city_chunks/geography_cq.rs` and `tools/build_cq_slice.py`:

```text
x_m = (lon - 106.575) * 96898.57  + 512
z_m = (29.571 - lat) * 110845.24 - 512
```

Chunk `(cx, cz)` covers `x [cx*128, (cx+1)*128]`, `z [cz*128, (cz+1)*128]` and
`cx`/`cz` may be negative (`cx -7..11`, `cz -3..12`).  Keeping the slice frame
is what lets the 42 shipped chunks keep their ids (`cq028:chunk:<cx>,<cz>`) and
their contents: the plan adds cells around them instead of re-projecting the
city.  The chunk set is *not* the full 19 x 16 rectangle — it is the cells the
circuit touches (> 1 m²) plus the shipped slice cells, so the rivers and the
four shipped cells outside the old city are not chunks.

## Stage by stage

1. **Dataset** (`../old_city/`) — the v0.2.8 research dataset, committed
   verbatim: wall circuit, 17 gates with evidence grades, 20 streets, river
   shorelines, `stats.json`, `sources.md` and the seven ODbL Overpass extracts.
2. **Data prep** (`tools/build_cq_walled_plan.py`) — reads the dataset plus the
   repository's licensed layers (`geo/normalized` footprints and land use under
   ODbL, Copernicus DEM), and writes `wall.json`, `water.json`, `streets.json`,
   `blocks.json`, `districts.json`, `terrain.json`, `land_use.json`, `geo/*.json`
   and `compiled/frame_census.json`.  Deterministic; shapely only.
3. **Plan** (`schema/districts/land_use/terrain/lots`) — the same frame in local
   metres.  Districts partition the 183 cells exactly once; land use is the
   mapped OSM zoning and must keep the same ids as the geo land-use import.
4. **Compile** (`tools/build_city_plan.py`) — the measured footprints become
   lots: the survey's oriented box (centre, size, yaw) from the import,
   archetype from the schema's land-use rules (falling back to the building's
   own OSM tag when it sits outside every parcel), `floors` from height,
   frontage from the nearest road, door socket on the frontage,
   `support_level_m` from the DEM, facilities from green/open-space parcels.
   Buildable land excludes water and every road corridor plus its 2 m sidewalk
   (old-city scale; HK uses 6 m).  A measured footprint that intersects an
   arterial carriageway is *counted*, not deleted — OSM centrelines are
   approximate and 121 of 616 lots touch one; authored lots still fail hard.
5. **Validate** (`tools/validate_city_plan.py`, `tools/validate_geo_import.py`)
   — plan structure, chunk partition, density bands, lot contract, the walled
   frame (chunk-set recomputation from the circuit, gates on the ring, blocks in
   the circuit and out of the water, census agreement) and the confinement pin.

## Confinement (the 42 shipped chunks)

The expansion must not disturb the playable slice.  Three gates enforce that:

* `schema.json#existing_slice` records the 42 shipped chunk rows and their lot
  count; `compiled/frame_census.json#existing_slice.rows_sha256` is the sha256 of
  `assets/maps/chongqing_cbd/building_lots.json#chunks` serialised with
  `json.dumps(..., sort_keys=True, separators=(",", ":"))`.
* `frame.confinement` recomputes that digest on every validation run and fails
  if a shipped row moved.
* The same check proves 134 of the 139 shipped lots reappear in the plan with an
  identical centre (<= 2 cm), size and height.  The other 5 buildings sit outside
  the circuit (the four shipped cells on the Jialing waterfront strip), so the
  walled plan does not carry them; they stay in the runtime slice.

## Frontage, doorway and elevation loss at `PlanLot -> LotSpec`

The v0.2.7 architecture audit (`docs/v0.2.7-architecture-audit.md`, rows L1, L2,
L3 and the support-level row) records that `PlanLot` carries street context but
`LotSpec` (`crates/GTCSA/src/city_chunks/archetypes.rs`) keeps only
`id, archetype, center, size, yaw_rad, floors, height_m`.  This plan does not
regress that boundary and does not pretend the fields survive:

* every building lot publishes `plan_context` with `support_level_m`,
  `frontage` (`side`, `street_id`, `station_m`, `build_to_m`) and
  `door_sockets` (`station_m`, `width_m`, `clear_height_m`, `kind`);
* every lot also publishes `lotspec_projection`, the seven columns a compiler
  actually sees, so a diff shows exactly what would be lost;
* `schema.json#lot_contract.loss_register` names the four losses (L1 frontage
  edge, L2 build-to line, L3 door socket, ELEV support level), their effect and
  who needs them.

Where the new map needs the lost information first:

| Field | Needed by | Why Chongqing cannot default it |
| --- | --- | --- |
| `frontage.side` | storefront signs, canopies, HLOD detail ranking | ridge streets run north-south, so a fixed `FrontSide::PlusZ` decorates rear walls on ~half the parcels |
| `frontage.build_to_m` | street-wall continuity, 70% build-to gate | the quay and ridge blocks are set back by different amounts; a symmetric 1.1 m apron is wrong for both |
| `door_sockets` | traversal, mission entrances, physics door voids | wharf sheds and terrace blocks need street doors; no generated archetype emits one |
| `support_level_m` | ground stitch, collision, stair/ramp landings, camera | the walled city spans ~160–290 m; starting massing at `y = 0` floats every building below its terrain |

## Geo import contract

Each layer file is `{doc, layer, schema_version, crs, provenance, features}`:

| Layer | Feature |
| --- | --- |
| `roads` | `id, class, name, points[[lon,lat]], width_m, lanes, oneway, bridge, tunnel, surface` |
| `footprints` | `id, building, ring[[lon,lat]]` (closed, >= 4 points), plus `center`, `size_m`, `yaw_rad` when the source is a measured box |
| `heights` | `id, footprint_id, height_m, levels, source, confidence` |
| `land_use` | `id, class, name, ring` |
| `water` | `id, kind, level_m`, plus `ring` (bodies) or `points` (river/canal lines) |
| `dem` | one grid: `origin, cell_size_m, cols, rows, datum, vertical_accuracy_m, nodata, heights_m` |

Every layer and the manifest must publish `source`, `source_url`, `license`,
`attribution`, `redistribution`, `extracted_utc` and `envelope`.  The manifest's
`projection` may declare `metres_per_degree_lon`, `metres_per_degree_lat` and
`offset_m`; when it does, `tools/geo_import.py` uses those exact constants (the
walled plan needs the slice constants, not an equirectangular approximation).

The committed import is **real ODbL data** (`source: OpenStreetMap`,
`license: ODbL-1.0`, `redistribution: share_alike`) plus the Copernicus GLO-30
DEM.  There is no synthetic layer left in this plan tree: the v0.2.7 scaffold
sample (24 chunks / 42 lots / 8 parcels / 13 x 9 DEM) is retired, and its four
authored lot rows are kept verbatim under `lots.json#retired`.

## Boundaries

* Never write into `assets/`, `roadmaps/`, `target_look/` or `captures/` from
  this pipeline.  `captures/v029/` is written by the renderer only.
* HK map data and HK tests are out of scope; the HK generators keep their own
  documents and their own `--check` path.
* The compiled output is deterministic.  Edit the plan, never `compiled/`.

## Runtime slice (Jiefangbei–Hongyadong)

The playable slice is generated from the merged `map_sources/chongqing/geo`
layer, not from this plan tree, and published to a **new** asset directory:

```bash
python3 tools/build_cq_slice.py          # writes assets/maps/chongqing_cbd/
python3 tools/build_cq_slice.py --check  # drift gate
cargo run -p GTCSA -- --map chongqing_cbd
```

`--map chongqing_cbd` loads the 6 x 7 = 42-chunk slice (128 m chunks, river
re-based to y = 0), compiles every chunk through the C2 mesher and exits
headless.  Without the flag the shipped Hong Kong map boots unchanged.  The
embedded documents are described by
[crates/GTCSA/src/city_chunks/geography_cq.rs](../../../crates/GTCSA/src/city_chunks/geography_cq.rs)
and carry OSM/ODbL + Copernicus attribution in
`assets/maps/chongqing_cbd/ATTRIBUTION.md`.
