# Attribution

## OpenStreetMap (ODbL-1.0)

Every file in this directory except `stats.json` / `plan.md` / `sources.md`
derives from OpenStreetMap:

> © OpenStreetMap contributors, available under the Open Database License
> (ODbL) 1.0 — https://www.openstreetmap.org/copyright

The derived plan documents in `map_sources/chongqing/plan` (wall, gates, water,
streets, blocks, buildings, land use, DEM sample and the compiled lot document)
are a **Derivative Database** of that data and stay under ODbL-1.0.  If those
documents are redistributed, the same attribution and share-alike terms apply.
`crates/` ships no geometry from this dataset, so the compiled game assets
(VPK / GLB) are a Produced Work and only need the attribution notice; that
notice lives in `assets/maps/chongqing_cbd/ATTRIBUTION.md`,
`assets/ASSETS_LICENSES.md` and in the plan census
(`plan/compiled/frame_census.json#licence`).

## Copernicus DEM GLO-30

`map_sources/chongqing/plan/geo/dem.json` is a resample of the Copernicus
GLO-30 grid already committed at
`map_sources/chongqing/geo/normalized/chongqing_elevation.json`:

> © DLR e.V. 2010-2014 and © Airbus Defence and Space GmbH 2014-2018, provided
> under COPERNICUS by the European Union and ESA; all rights reserved.

## Research text

`plan.md` and `sources.md` are team-authored research notes.  They quote OSM
tags and coordinates under the same ODbL terms; the historical gate names and
the 8,720 m / 4,364 m figures come from the cited public sources in
`sources.md`.
