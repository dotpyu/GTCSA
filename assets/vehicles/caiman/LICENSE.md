# Caiman MRAP — License & Attribution

## Source asset

- **Title:** Caiman MRAP 3D
- **Author:** `soukousya` (CGTrader seller)
- **Source:** https://www.cgtrader.com/free-3d-models/military/military-vehicle/caiman-mrap-3d
- **Original file used:** `soukousya.dae` (COLLADA 1.4.1, Blender 2.91 export)
- **Original file SHA-256:** `da1d45a1ebc248d428ba59f03340ae34a10980451145818a8001d2f60bfc1bd1`
- **License:** **CGTrader Royalty Free License (no AI)**
  - The asset uploader confirmed that this model is distributed under the
    CGTrader Royalty Free License and is not AI-generated.
  - CGTrader license terms: https://www.cgtrader.com/pages/terms-and-conditions

The Caiman MRAP is used as an integrated game asset in GTCSA. It is **not**
redistributed as a standalone 3D model, texture pack, or asset-store item.
Anyone reusing this repository's `assets/vehicles/caiman/` files must comply
with the CGTrader Royalty Free License and the attribution above.

## What was changed for GTCSA

The source DAE is a metre-scaled, Z-up, **left-half** build: large body panels
end at the centre plane, only three left-hand wheels are present, and no image
textures are referenced (`<library_images>` is empty; the seven materials are
flat lambert colours). The v0.2.2 conversion makes the following changes:

- Mirrored left-only body parts across the centre plane to build the full 6x6
  vehicle.
- Rebuilt six road wheels (three axles) as clean geometry with
  `wheel_fl/fr`, `wheel_ml/mr`, `wheel_rl/rr` steer pivots and `*_spin`
  children; the front axle is flagged for steering.
- Scaled the source uniformly from 4.36 m to 6.65 m overall length, converted
  Z-up to +Y-up, placed the nose at -Z (engine forward), and put the tyre
  contact patches on y=0 with the origin at the ground centre.
- Authored a 256x256 palette PBR atlas (`albedo.png`, `rough.png`) and an
  embedded emissive atlas for the light bar, headlights and tail lights.
- Added a light bar with left/centre/right lamp slots, headlight and tail-light
  slots, a decimated LOD1, and a 12-triangle box collision proxy.
- Decimated the mirrored body from the source's 105,396 triangles to a
  45,463-triangle LOD0 body, plus 360-triangle wheels and 96-triangle lamps.

The conversion is deterministic and reproducible with
`tools/convert_caiman.py`; provenance, dimensions, wheel hubs and LOD/collision
counts are recorded in `assets/vehicles/vehicles_manifest.json`.

## No AI content

No generative-AI model, texture, or image was used to create this asset or its
palette PBR textures. The textures are procedural palette tiles authored in
`tools/convert_caiman.py`; the geometry modifications are deterministic mesh
operations (mirror, decimate, wheel rebuild, lamp boxes). The original model is
the human-authored CGTrader asset credited above.

## Third-party software

The conversion script uses only the Python standard library. Assimp 5.x
(`assimpjs` 0.0.10) was used once as an independent import cross-check; its
output is not shipped. Khronos glTF Validator 2.0 was used for validation only.

## Attribution notice (copy for in-game credits)

> Caiman MRAP by soukousya — CGTrader Royalty Free License (no AI).
> Source: https://www.cgtrader.com/free-3d-models/military/military-vehicle/caiman-mrap-3d
> Converted and adapted for GTCSA v0.2.2.
