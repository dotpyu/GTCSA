# `hk_downtown` Map Attribution — OpenStreetMap (ODbL 1.0)

The v0.2.3 downtown Hong Kong city geography is **derived from OpenStreetMap**.
OpenStreetMap data is licensed under the **Open Database License (ODbL) 1.0**,
**not** CC0. The ODbL's attribution and share-alike terms apply to the derived
files listed below and to any map tiles, minimap images or sign textures that
C2 / phase G bake from them.

## Attribution notice

> © OpenStreetMap contributors — data available under the Open Database License
> (ODbL) 1.0. https://www.openstreetmap.org/copyright

This notice must stay in the repository and must be surfaced in the shipped
build (credits / pause-menu legal panel) once the city ships, because the
derived document is distributed with the game.

## Derived files in this repository

| File | Status | Licence |
|---|---|---|
| `tools/cache/hk_osm_raw.json` | Cached raw Overpass responses (tags + geometry), 8,156 elements | **ODbL 1.0** |
| `assets/maps/hk_downtown/metamap.json` | Distilled city geography (chunks, lanes, intersections, parked spawns) | **ODbL 1.0** (derived database) |
| `crates/GTCSA/src/metamap/fixtures/hk_central_v022.json` | v0.2.2 hand-authored Central block | GTCSA proprietary (no OSM content) |
| `crates/GTCSA/src/map_hk_v0*.rs` (anchors, roads, interiors) | v0.2.1 / v0.2.2 hand-authored level data | GTCSA proprietary (no OSM content) |

## What is taken from OSM

Extracted from the OSM reference envelope `22.275 N .. 22.287 N`,
`114.152 E .. 114.178 E` (Sheung Wan → Central → Admiralty → Wan Chai):

* **Street names and longitudinal positions** of the ten north-south cross
  streets (`street_reference` in `metamap.json`, e.g. `Rumsey Street` at
  `x = -240 m`, `Fleming Road` at `x = +784 m`) and the corridor street names
  (`Connaught Road West/Central`, `Harcourt Road`, `Gloucester Road`,
  `Des Voeux Road West/Central`, `Hennessy Road`, `Queen's Road Central`,
  `Queensway`, `Johnston Road`, `Hollywood Road`, `Caine Road`,
  `Rumsey Street Flyover`).
* **Tram alignment**: the presence and length of the double tramway along
  Des Voeux Road / Hennessy Road (`railway=tram` ways).
* **Building density**: per-chunk `building_lots` counts come from the number of
  OSM `building` centroids that fall inside each `128 m` chunk.

## What is *not* taken from OSM

* The **v0.2.2 Central hero block** (`metamap.json` lanes/nodes ids `0..81` /
  `0..59`). It is copied verbatim from the shipped v0.2.2 fixture so the driving
  graph, police response, raid anchors and GTA anchors do not move.
* Corridor **z bands, widths, speeds, lane counts, signal cycles, estate names
  and district zoning** — these are game composition authored from the roadmap
  (§3 C1), not OSM values.
* Any exterior geometry: C1 ships **no meshes or textures**, only the
  geography/navigation document.

## Projection

```text
x_m = (lon - 114.1586) * 49230.77     # 2,476 m of shoreline -> 1,280 m (1.935:1)
z_m = (22.287 - lat) * 64000 - 256    # reference only (0.576:1); corridor bands are stylised
```

The `x` projection is a real OSM projection, so cross-street order, spacing and
names match Hong Kong Island. The four corridor `z` bands follow roadmap §3 so
that the frozen hero block keeps its authored coordinates; `metamap.json`
records this in its `projection` block.

## How the cache was produced

```bash
python3 tools/fetch_osm_hk.py            # writes tools/cache/hk_osm_raw.json
python3 tools/build_hk_metamap.py        # writes assets/maps/hk_downtown/metamap.json
python3 tools/build_hk_metamap.py --check
```

* Source query: Overpass API, four tiles over the envelope above, `highway` +
  `railway=tram` ways with full geometry and `building` ways with centroids.
* Cache provenance (endpoint list, per-tile timestamps, licence) is stored
  inside `tools/cache/hk_osm_raw.json` under `source`, `tiles` and
  `fetched_utc`; the current snapshot was fetched on **2026-12-15** from
  `maps.mail.ru/osm/tools/overpass/api/interpreter` (fallback:
  `overpass-api.de`).
* **Network is never required for builds or CI**: both scripts read the
  committed cache, and the Rust side embeds the distilled document with
  `include_str!`.

### Fallback status

No fallback was needed: the Overpass snapshot succeeded and the committed cache
contains real OSM data (`highways=6186`, `tram_ways=19`, `buildings=1951`
inside the envelope). Several public Overpass mirrors answered with
`runtime error: ... osm3s_osm_base` during the run, so `tools/fetch_osm_hk.py`
walks an endpoint list and keeps the first working mirror. If every mirror is
unavailable, `tools/build_hk_metamap.py --allow-synthetic` rebuilds the same
city layout from the deterministic lattice table baked into the script — that
path is **synthetic** (no OSM names/positions beyond the curated name list) and
must not be shipped as OSM-derived data.

## Share-alike / redistribution notes

* Keep `tools/cache/hk_osm_raw.json` and `assets/maps/hk_downtown/metamap.json`
  under ODbL if they are redistributed (they are committed here).
* Derived raster output (minimap, street-sign textures, district map) is a
  "Produced Work" under ODbL §4.3: attribution is required, share-alike applies
  only to the database, not the produced image.
* Do not re-license these files as CC0. `assets/ASSETS_LICENSES.md` records this
  exception explicitly.
