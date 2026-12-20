# Chongqing walled old city — committed ODbL dataset

This directory is the v0.2.8 research dataset, committed verbatim so the v0.2.9
plan expansion has a source trail inside the repository.  Nothing here was
edited: `wall.geojson`, `streets.geojson`, `rivers.geojson`, `stats.json`,
`plan.md` and `sources.md` are the delivered files, and `raw/` holds the seven
Overpass extracts they were built from.  `scripts/build_old_city.py` is the
generator that produced the three GeoJSON layers from `raw/` (shapely +
Pillow, no network).

```
wall.geojson         one wall_circuit LineString + 17 city_gate Points (WGS84)
streets.geojson      20 named main streets clipped to the circuit
rivers.geojson       Yangtze / Jialing shorelines (reference, not a polygon)
stats.json           the research census (866 queried buildings, 626 inside, ...)
plan.md              the research plan: frame, wall, gates, streets, blocks
sources.md           the reconstruction method and the gate evidence grades
raw/                 the seven ODbL Overpass extracts
scripts/             the generator that assembled the GeoJSON layers
```

## What the dataset says

| item | value |
| --- | --- |
| wall circuit | 6,545.2 m reconstructed (8,720 m documented, 4,364 m surviving) |
| enclosed area | 2.387 km² |
| gates | 17 — 9 open, 8 closed; 8 surveyed, 4 derived, 5 inferred |
| buildings inside the wall | 626 of 866 queried OSM ways |
| street blocks | 225 faces ≥ 400 m², 2,583 m² median |
| named main streets | 20, 22.11 km |
| Yangtze / Jialing water | 4.354 / 1.962 km² OSM water bodies |

The `confidence` field on each gate is the research's evidence grade and is
carried into `map_sources/chongqing/plan/wall.json` unchanged:

* `surveyed` — a gate way, gate node or surviving masonry still in OSM;
* `derived` — a named toponym or street stub pins the position;
* `inferred` — the position follows the circuit geometry and the historical
  gate list.

## Licensing

OpenStreetMap data is **ODbL-1.0**.  See `ATTRIBUTION.md` for the exact
attribution line and the share-alike obligations that apply to the plan
documents derived from this directory.
