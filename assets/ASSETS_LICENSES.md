# Asset Licenses & Attribution Ledger

All external assets downloaded for **CS3** are licensed under Creative Commons Zero (**CC0 1.0 Universal**), except the Caiman MRAP vehicle noted below, which is used under the **CGTrader Royalty Free License (no AI)**, the two police-fleet models (`police_car`, `bearcat`) whose provenance is **not established**, and the **v0.2.3 `hk_downtown` city geography**, which is derived from OpenStreetMap and is **ODbL 1.0** (not CC0) — see [`maps/hk_downtown/ATTRIBUTION.md`](maps/hk_downtown/ATTRIBUTION.md). The police-fleet gap is audited in [`../docs/v0.2.6-asset-licence-status.md`](../docs/v0.2.6-asset-licence-status.md).

## City Geography — OpenStreetMap (ODbL 1.0, NOT CC0)
- `assets/maps/hk_downtown/metamap.json` — derived from OpenStreetMap (© OpenStreetMap contributors, **ODbL 1.0**). Street names/longitudes, tram alignment and per-chunk building density are OSM-derived; the v0.2.2 Central hero block inside it is GTCSA's own authored data.
- `tools/cache/hk_osm_raw.json` — cached raw Overpass response for the WGS84 envelope `22.275 N..22.287 N, 114.152 E..114.178 E`, © OpenStreetMap contributors, **ODbL 1.0**.
- Obligations: keep the attribution "© OpenStreetMap contributors" with the shipped build, keep the derived database under ODbL, and never re-license these two files as CC0. Full details, projection maths and the regeneration commands live in `assets/maps/hk_downtown/ATTRIBUTION.md`.

## PBR Materials (1K) — Poly Haven (CC0)
- `assets/textures/snow_02/` — Poly Haven (`snow_02`, CC0)
- `assets/textures/anti_slip_concrete/` — Poly Haven (`anti_slip_concrete`, CC0)
- `assets/textures/brown_planks_03/` — Poly Haven (`brown_planks_03`, CC0)
- `assets/textures/brick_wall_001/` — Poly Haven (`brick_wall_001`, CC0)
- `assets/textures/blue_metal_plate/` — Poly Haven (`blue_metal_plate`, CC0)

## HK Facade Packs (v0.2.3 C2) — ambientCG (CC0 1.0)
All twelve 1K architectural facade packs now live under
`assets/textures/hk_facades/<id>/` (moved out of `roadmaps/hk_facades/`, not
duplicated). Author: **ambientCG / Lennart Demes**. License: **CC0 1.0
Universal** (<https://creativecommons.org/publicdomain/zero/1.0/>); the upstream
asset page for each pack is listed below and in
`assets/textures/hk_facades/facades_manifest.json`.

| Pack | Upstream (ambientCG) | Author | License |
|---|---|---|---|
| `curtain_glass_modern` | https://ambientcg.com/view?id=Facade005 | ambientCG / Lennart Demes | CC0 1.0 |
| `curtain_glass_warm` | https://ambientcg.com/view?id=Facade011 | ambientCG / Lennart Demes | CC0 1.0 |
| `office_concrete_grid` | https://ambientcg.com/view?id=Facade006 | ambientCG / Lennart Demes | CC0 1.0 |
| `brutalist_board_concrete` | https://ambientcg.com/view?id=Concrete034 | ambientCG / Lennart Demes | CC0 1.0 |
| `hk_mosaic_tile_teal` | https://ambientcg.com/view?id=Tiles074 | ambientCG / Lennart Demes | CC0 1.0 |
| `hk_mosaic_tile_cream` | https://ambientcg.com/view?id=Tiles093 | ambientCG / Lennart Demes | CC0 1.0 |
| `terrazzo_podium_stone` | https://ambientcg.com/view?id=Terrazzo013 | ambientCG / Lennart Demes | CC0 1.0 |
| `corrugated_roll_shutter` | https://ambientcg.com/view?id=CorrugatedSteel005 | ambientCG / Lennart Demes | CC0 1.0 |
| `weathered_red_brick` | https://ambientcg.com/view?id=Bricks055 | ambientCG / Lennart Demes | CC0 1.0 |
| `granite_retaining_wall` | https://ambientcg.com/view?id=Bricks090 | ambientCG / Lennart Demes | CC0 1.0 |
| `wet_hk_asphalt` | https://ambientcg.com/view?id=Asphalt012 | ambientCG / Lennart Demes | CC0 1.0 |
| `sidewalk_paving_blocks` | https://ambientcg.com/view?id=PavingStones130 | ambientCG / Lennart Demes | CC0 1.0 |

Each pack keeps the pre-staged `albedo.jpg` / `normal.jpg` (OpenGL +Y) /
`rough.jpg` (`R=AO, G=Roughness, B=Metalness`) CHL maps plus the `128x128`
`*_low.jpg` residency thumbnails. `assets/textures/hk_facades/atlas/albedo.jpg`
is a generated `1024x1024`, `4x4` tile atlas of the twelve packs (same CC0
terms) used by the one-mesh chunk HLOD; regenerate it with
`python3 tools/build_hk_chunks.py --atlas`.

### v0.2.4 H4 additions — missing street surfaces (ambientCG, CC0)

These three families cover surfaces the twelve shipped `hk_facades` packs do not:
a stained soffit, trench-repaired asphalt and aged enamel sheet metal. They live
in a separate namespace (`assets/textures/hk_surfaces/`) so the shipped facade set
is untouched; `assets/textures/hk_surfaces/surfaces_manifest.json` records the
per-file SHA-256, the upstream zip hash, the physical tile extent and the +Y
normal convention. Rebuild with `python3 tools/fetch_hk_surfaces.py`; verify with
`python3 tools/fetch_hk_surfaces.py --check`.

| Pack | Upstream (ambientCG) | Author | License | m per tile | Used for |
|---|---|---|---|---|---|
| `stained_soffit` | https://ambientcg.com/view?id=Concrete036 | ambientCG / Lennart Demes | CC0 1.0 | 2.5 | canopy / soffit underside, drip-stained |
| `asphalt_repair` | https://ambientcg.com/view?id=Asphalt031 | ambientCG / Lennart Demes | CC0 1.0 | 2.0 | patched trench cuts in the tram lane |
| `aged_enamel` | https://ambientcg.com/view?id=PaintedMetal004 | ambientCG / Lennart Demes | CC0 1.0 | 1.0 | sign housings, brackets, enamel posts |

No borrowed street photography, branded advertising or editorial imagery is used.
OSM attribution for `assets/maps/hk_downtown/` is unchanged and separate.

## 3D Props, Weapons & Lights (glTF 2.0, 1K) — Poly Haven (CC0)
- `assets/models/fish_knife/` — Poly Haven (`fish_knife`, CC0)
- `assets/models/wooden_military_crate/` — Poly Haven (`wooden_military_crate`, CC0)
- `assets/models/barrel_03/` — Poly Haven (`barrel_03`, CC0)
- `assets/models/concrete_road_barrier/` — Poly Haven (`concrete_road_barrier`, CC0)
- `assets/models/caged_hanging_light/` — Poly Haven (`caged_hanging_light`, CC0)

## Rigged Characters (glTF 2.0) — Quaternius (CC0 1.0)
Converted to the CS3 17-bone AnimGraph skeleton with `tools/retarget_character.py`
(source joints collapsed onto the canonical bones, source flat material colors baked
into small palette PNGs). Only the converted `*_rigged.glb` files are committed.

- `assets/characters/swat_rigged.glb` — Quaternius **Ultimate Modular Men Pack**, `Swat` (CC0 1.0)
  - Upstream: https://quaternius.com/packs/ultimatemodularcharacters.html
  - Direct download used: https://github.com/trebeljahr/quaternius-showcase (`public/glb/modular_men/Swat.glb`; the mirror keeps the upstream CC0 license, see its `LICENSES.md`)
- `assets/characters/scifi_rigged.glb` — Quaternius **Ultimate Modular Women Pack**, `SciFi` (CC0 1.0)
  - Upstream: https://quaternius.com/packs/ultimatemodularwomen.html
  - Direct download used: https://github.com/trebeljahr/quaternius-showcase (`public/glb/modular_women/SciFi.glb`; CC0 per mirror `LICENSES.md`)
- `assets/characters/punk_rigged.glb` — Quaternius **Ultimate Modular Men Pack**, `Punk` (CC0 1.0)
  - Upstream: https://quaternius.com/packs/ultimatemodularcharacters.html
  - Direct download used: https://github.com/trebeljahr/quaternius-showcase (`public/glb/modular_men/Punk.glb`; CC0 per mirror `LICENSES.md`)

The pre-existing `sul_rigged.glb`, `ai_robot_rigged.glb`, and `cyber_ninja_rigged.glb`
are unchanged by this addition.

## Fixer NPCs (v0.2.2) — procedural, CC0 1.0
The four Fixer NPCs under `assets/characters/<id>/` are authored in-repo by
`tools/gen_fixer_characters.py` (pure Python, no third-party geometry, textures,
fonts or scanned data). No external asset was downloaded for them, so the whole
cast is released as **CC0 1.0 Universal** together with the rest of the project art.

- `assets/characters/auntie_mei/` — **Auntie Mei**, older HK street vendor
  (padded jacket, canvas apron, short grey hair) — 2 832 tris
- `assets/characters/kieran_vance/` — **Kieran Vance**, ex-SecOps corporate security
  (long tactical coat, ballistic vest, short beard) — 3 000 tris
- `assets/characters/zero_nine/` — **Zero-Nine**, netrunner
  (oversized hoodie, tech visor, face wrap, neon trim) — 3 464 tris
- `assets/characters/big_fai/` — **Big Fai**, black-market weapons modder
  (tank top over coveralls, chrome prosthetic right forearm) — 2 860 tris

Each folder holds `<id>.glb` plus the palette atlas as `albedo.png` (sRGB) and
`rough.png` (ORM: R=AO, G=roughness, B=metallic), so `PbrMaterial::from_dir_or_solid`
loads a Fixer exactly like a weapon folder while `RiggedCharacter::load`
(`gltf::import`) uses the embedded copies. All four follow the CS3 17-bone
skeleton contract: one skinned mesh, one primitive, one material (one draw call),
1.80 m tall with feet at y=0 in bind pose. Per-character triangle/vertex counts,
bone order and atlas layout live in `assets/characters/characters_manifest.json`.

## Police Characters (v0.2.2) — procedural, CC0 1.0
Both police rigs are authored in-repo by `tools/gen_police_character.py`
(pure Python geometry, palette painting and GLB writer; no external meshes,
textures or fonts) and are released as **CC0 1.0 Universal** with the rest of
the project's art.

- `assets/characters/police/` — `police.glb`, `albedo.png`, `rough.png`
  GTA/HK-style patrol officer: navy short-sleeve uniform shirt, dark navy
  trousers, peaked cap with a gold cap badge, shoulder patches, duty belt with
  pouches, radio and a grip-up holstered sidearm, black boots.
- `assets/characters/police_tactical/` — `police_tactical.glb`, `albedo.png`, `rough.png`
  Tactical variant on the same rig: black BDU shirt, plate carrier with mag
  pouches, ballistic helmet with side rails and an NVG mount.

Both follow the CS3 character contract: 1 mesh / 1 primitive / 1 material
(1 draw call), exactly 17 joints (`Hips`…`FootR`) with identity rest rotations,
1.80 m tall with the feet on y=0, bind pose, and a 256×256 palette PBR pair
(albedo sRGB + ORM `R=AO G=roughness B=metallic`) embedded in the GLB and also
written beside it. The sidearm is holstered on the belt with the grip up so both
hands stay free for the existing weapon IK; neither GLB models a gun in hand.
Per-asset geometry and texture statistics live in
`assets/characters/characters_manifest.json` (the single character manifest since v0.2.3).

Regenerate (writes the GLBs, the palette PNGs and the manifest):
```
python3 tools/gen_police_character.py --preview /tmp/police-preview
```

The two characters are **not** wired into the lobby roster yet (`CharacterChoice`
in `crates/GTCSA/src/net_client.rs`); they load through the same
`RiggedCharacter::load` path as `swat_rigged.glb`.

## Loot Props (v0.2.1) — procedural, CC0 1.0
All nine extraction-loot props under `assets/models/loot/` are authored in-repo by
`tools/gen_loot_props.py` (pure Python, no third-party geometry, textures or fonts).
No external asset was downloaded for them, so the whole set is released as
**CC0 1.0 Universal** together with the rest of the project's art.
Per-item geometry, texture and draw-call statistics live in
`assets/models/loot/loot_manifest.json`; `assets/models/loot/loot_contact_sheet.png`
is the CPU reference render used for review (not a runtime asset).

- Containers: `tech_crate_01`, `tech_crate_02`, `intel_crate_01`, `dogtag_01`
- Weapon mods: `weapon_mod_suppressor`, `weapon_mod_scope`, `weapon_mod_extmag`,
  `weapon_mod_laser`, `weapon_mod_compensator`

Each item is a single GLB with one mesh, one primitive and one material (one draw
call) that samples a 256×256 albedo/ORM atlas. The same PNGs are written next to
the GLB (`albedo.png`, `rough.png`) so `PbrMaterial::from_dir_or_solid` can load
them exactly like the weapon folders.

## Vehicles (v0.2.2)
- `assets/vehicles/caiman/` — **Caiman MRAP** by `soukousya`, the active 3-star response vehicle.
  - Source: https://www.cgtrader.com/free-3d-models/military/military-vehicle/caiman-mrap-3d
  - License: **CGTrader Royalty Free License (no AI)**, as confirmed by the asset uploader;
    the license text + attribution ship in `assets/vehicles/caiman/LICENSE.md`.
  - Integrated game asset only; not redistributed as a standalone 3D model. Conversion:
    `tools/convert_caiman.py` (mirrored left-half body, six rebuilt 6x6 wheels, LOD1 and a
    12-triangle collision proxy); statistics in `assets/vehicles/vehicles_manifest.json`.
- `assets/vehicles/police_car/` — uploaded by the team; **provenance not established**.
  The repository records no source URL, author, licence variant/version or licence text, so
  the earlier "CC license" description is unverified and must not be relied on. From
  `Police Car 8.obj` (3ds Max / guruware OBJ export, dated 2021-08-04, no `.mtl` shipped):
  4-door patrol sedan with a roof light bar and a push bar, rescaled to metres, re-oriented
  to the engine's -Z forward, winding repaired, normals generated, palette materials and
  light-bar/headlight/taillight emissive slots authored. See
  [`../docs/v0.2.6-asset-licence-status.md`](../docs/v0.2.6-asset-licence-status.md).
- `assets/vehicles/bearcat/` — **retired to fallback** (not the active 3-star vehicle).
  Uploaded by the team; **provenance not established** — no source URL, author, licence
  variant/version or licence text is recorded, so the earlier "CC license" description is
  unverified. From `swat.obj`, converted from the uploaded `swat.fbx` (binary FBX 7400,
  108 models); the FBX references external texture paths with no embedded media, so only the
  geometry was reused and the surfaces are the authored palette atlases. Kept so the 3-star
  response still has a vehicle when the Caiman GLB cannot load. See
  [`../docs/v0.2.6-asset-licence-status.md`](../docs/v0.2.6-asset-licence-status.md).

- **Public-asset-release gate (BLOCKED for `police_car` and `bearcat`):** the Caiman already
  carries `LICENSE.md` + attribution. Before a public build or GitHub release asset set
  ships, `assets/vehicles/<vehicle>/LICENSE.md` and the attribution line must be supplied for
  `police_car` and `bearcat` too, and referenced here and in
  `assets/vehicles/vehicles_manifest.json`. Provenance for those two cannot be established
  from the repository today, so this is a public-asset-release blocker, not a `main` code
  blocker: local builds, `cargo test` and the v0.2.2 integration are unaffected. The audit,
  missing evidence, release checklist and safe alternatives are in
  [`../docs/v0.2.6-asset-licence-status.md`](../docs/v0.2.6-asset-licence-status.md).

The palette atlases (`albedo.png`, `rough.png`) are authored in-repo by
`tools/build_vehicles.py` and `tools/convert_caiman.py` and contain no third-party art.
Geometry, draw calls and provenance are recorded in
`assets/vehicles/vehicles_manifest.json`.

## Fonts

- `assets/fonts/sansation/Sansation-Regular.ttf` — **Sansation**, Copyright (c) 2011
  by Bernd Montag, with Reserved Font Name 'Sansation'. Licensed under the
  **SIL Open Font License, Version 1.1** (OFL 1.1). The full license text ships
  verbatim as `assets/fonts/sansation/OFL.txt` and is reproduced below.
  Upstream: https://fontlibrary.org/en/font/sansation (OFL 1.1). The font is
  embedded into `engine_render` with `include_bytes!` and used for all Latin UI
  glyphs; no glyph outlines were modified, only rasterised at runtime.
- CJK fallback fonts are **not bundled**. The renderer reads the platform font at
  runtime: macOS STHeiti / Heiti SC (then PingFang), Windows Microsoft YaHei
  (then SimHei / SimSun), Linux Noto Sans CJK (then WenQuanYi / AR PL), or the
  path in `GTCSA_CJK_FONT`. Those system fonts remain under their own vendor
  licenses and are never copied into this repository or the release archive.

### Sansation OFL 1.1 notice

```
Copyright (c) 2011 by Bernd Montag, with Reserved Font Name 'Sansation'

This Font Software is licensed under the SIL Open Font License, Version 1.1.
This license is copied below, and is also available with a FAQ at:
https://openfontlicense.org
```

The complete OFL 1.1 text is kept alongside the font in
`assets/fonts/sansation/OFL.txt` and governs use of `Sansation-Regular.ttf`.

## Boss Character — Silver Fox (v0.2.2) — user-supplied, license pending
- `assets/characters/silver_fox/silver_fox.glb` — supplied directly by the project owner as a
  task attachment (`Silver Fox GLB`, 2026-12-15). **No license has been provided yet.**
  Recorded as *user-supplied, license pending*; the asset is not cleared for redistribution
  and no specific license is claimed for it.
- Source inspection: a single static, unrigged photogrammetry-style mesh — 1 node, 1 mesh,
  1 primitive, 324,374 vertices / 499,144 triangles, 3 embedded 4096² JPEG maps
  (baseColor, metallicRoughness, normal; 7.5 MB total), no skin, no skeleton and no
  animations. Source units are arbitrary (1.166 m tall, Y-up, facing +Z).
- Retargeted with `tools/retarget_character.py --autorig` and the palette in
  `tools/palettes/silver_fox.json`: position weld at UV-chart seams, adaptive decimation,
  a synthesized CS3 17-bone skeleton, procedural normalized weights and an authored
  palette PBR (silver hair, silver fur collar, charcoal bomber, dark oxblood inner shirt,
  black trousers, bone-white sneakers). The scan's JPEG maps are **not** shipped; the
  runtime material samples the 256² palette `albedo.png` / `rough.png` embedded in the GLB
  and mirrored next to it for the directory-material path.
- Stats: 1 mesh / 1 primitive / 1 material / 1 draw call, 28,482 vertices, 66,354 triangles,
  2.28 MB GLB, 1.80 m tall, feet at y = 0, 17 joints in canonical order, identity rest
  rotations.
- The pre-existing `sul_rigged.glb`, `ai_robot_rigged.glb`, and `cyber_ninja_rigged.glb`
  remain unchanged.

## Triads Guard (v0.2.2) — user-supplied, license pending
- `assets/characters/triad_guard/triad_guard.glb` — supplied directly by the project owner as a
  task attachment (`Triads Guard GLB`, 2026-12-15). **No license has been provided yet.**
  Recorded as *user-supplied, license pending*; the asset is not cleared for redistribution
  and no specific license is claimed for it.
- Source inspection: a single static, unrigged photogrammetry-style mesh — 1 node, 1 mesh,
  1 primitive, 325,774 vertices / 498,510 triangles, 3 embedded 4096² JPEG maps, no skin,
  no skeleton and no animations. Source units are arbitrary (1.1625 m tall, Y-up, facing +Z).
- Retargeted with `tools/retarget_character.py --autorig --height 2.0` and the palette in
  `tools/palettes/triad_guard.json`: position weld at UV-chart seams, adaptive decimation,
  the same CS3 17-bone skeleton scaled to 2.0 m, procedural normalized weights and an authored
  palette PBR (olive short-sleeve overshirt, cream undershirt, navy shorts, bare forearms and
  calves, maroon shoes, black buzz cut). The scan's JPEG maps are **not** shipped.
- Stats: 1 mesh / 1 primitive / 1 material / 1 draw call, 37,660 vertices, 84,916 triangles,
  2.98 MB GLB, 2.00 m tall, feet at y = 0, 17 joints in canonical order, identity rest
  rotations.
- Integration: keep the 2.0 m visual scale and raise the collision capsule, eye/aim pivot and
  weapon-IK reach for this character; a 0.9 uniform root scale is only a stopgap for systems
  that hardcode 1.8 m. FootL/FootR stay at y = 0.095 so the existing sole-contact offset is
  unchanged. Gameplay/remote-player code was not modified in this asset task.

## Cyber Runner (v0.2.2) — user-supplied, license pending
- `assets/characters/cyber_runner/cyber_runner.glb` — supplied directly by the project owner as a
  task attachment (`Cyber Runner GLB`, 2026-12-15). **No license has been provided yet.**
  Recorded as *user-supplied, license pending*; the asset is not cleared for redistribution
  and no specific license is claimed for it.
- Source inspection: a single static, unrigged photogrammetry-style mesh — 1 node, 1 mesh,
  1 primitive, 374,438 vertices / 496,828 triangles, 3 embedded 4096² JPEG maps, no skin,
  no skeleton and no animations. Source units are arbitrary (1.1622 m tall, Y-up, facing +Z).
- Retargeted with `tools/retarget_character.py --autorig --height 1.8` and the palette in
  `tools/palettes/cyber_runner.json`: position weld at UV-chart seams, adaptive decimation,
  the canonical 17-bone CS3 skeleton, procedural normalized weights and an authored palette
  PBR (navy technical long-sleeve jacket with high collar, teal zip placket, charcoal cargo
  trousers, black boots, brown quiff, exposed hands and face). The scan's JPEG maps are
  **not** shipped.
- Stats: 1 mesh / 1 primitive / 1 material / 1 draw call, 39,770 vertices, 92,342 triangles,
  3.18 MB GLB, 1.80 m tall, feet at y = 0, 17 joints in canonical order, identity rest
  rotations.
- Gameplay code was not modified in this asset task.

## Character Attachments (v0.2.3) — procedural, CC0 1.0
The eight bone-socket attachments are authored in-repo by
`tools/gen_character_attachments.py` (pure Python geometry, a shared palette
atlas and the GLB writer; no external meshes, textures or fonts) and are
released as **CC0 1.0 Universal** with the rest of the project's art.

- `assets/characters/attachments/baseball_cap.glb` — 80 tris (headwear slot 1)
- `assets/characters/attachments/motorcycle_helmet.glb` — 126 tris (headwear slot 2)
- `assets/characters/attachments/riot_helmet.glb` — 130 tris (headwear slot 3)
- `assets/characters/attachments/cyber_visor.glb` — 64 tris (headwear slot 4)
- `assets/characters/attachments/beanie.glb` — 68 tris (headwear slot 5)
- `assets/characters/attachments/courier_backpack.glb` — 96 tris (back gear slot 1)
- `assets/characters/attachments/tactical_sling.glb` — 60 tris (back gear slot 2)
- `assets/characters/attachments/shoulder_holster.glb` — 60 tris (back gear slot 3)
- `assets/characters/attachments/albedo.png` + `rough.png` — one shared 256×256
  16-tile palette atlas (sRGB albedo + ORM `R=AO G=roughness B=metallic`) sampled
  by all eight meshes, so a customised character costs one extra material.

Contract: 1 mesh / 1 primitive / 1 material per GLB, ≤ 250 triangles and ≤ 400
vertices, unit normals, UVs inside `[0, 1]`, authored in bone-local space for the
CS3 17-bone rig (`BONE_HEAD` = 4 for headwear, `BONE_CHEST` = 2 for back gear) and
scaled at runtime by `rig height / 1.80`, so the same helmet fits the 2.00 m
Triads Guard. `tools/validate_glb.py` validates every GLB; per-asset statistics
live in `assets/characters/attachments/attachments_manifest.json` and are rolled
up into `assets/characters/characters_manifest.json`.
Regenerate with `python3 tools/gen_character_attachments.py`.

## Audio
- Procedural PCM sound effects synthesized in `engine_audio::synth` (engine-native, CC0/MIT).

## Vehicles (v0.2.3 Workstream E)
- `assets/vehicles/hk_taxi/`, `minibus_red/`, `cyber_coupe/`, `delivery_van/`
  — procedural low-poly geometry + 256×256 palette atlas authored in-repo by
  `tools/build_civilian_vehicles.py`, released CC0 1.0 (no third-party art).
- `assets/vehicles/police_car/`, `bearcat/` — uploaded by the team; provenance is **not
  established** (no source URL, author, licence variant/version or licence text). See
  `assets/vehicles/vehicles_manifest.json` and
  [`../docs/v0.2.6-asset-licence-status.md`](../docs/v0.2.6-asset-licence-status.md).
- `assets/vehicles/caiman/` — CGTrader Royalty Free License (no AI), attribution
  in `assets/vehicles/caiman/LICENSE.md`.

## Removed in the v0.2.4 asset cleanup (unreferenced)

A repository-wide audit found no consumer in `crates/`, `tools/`, tests, asset
manifests, map data or docs for the files below, so they were deleted:

- `assets/maps/cenote/` — Source 2 Cenote reference export (VPK, entity dump,
  physics GLB and two trigger PNGs). It was never loaded by the runtime and had
  no entry in this ledger.
- `assets/models/ammo_box/`, `assets/models/bolt_action_rifle_7_62/`,
  `assets/models/old_military_crate/`, `assets/models/service_pistol/`,
  `assets/models/stick_grenade/` — raw Poly Haven (CC0) glTF imports that were
  never referenced by a loader, manifest or map. Their licence lines were
  removed from the props section above because the files no longer ship.

No attribution obligation is lost: the deleted prop packs were CC0, and the
Cenote export was never a shipped runtime asset.
