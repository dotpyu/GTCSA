# Changelog

All notable changes to GTCSA. Dates are the integration dates recorded in the repository.

## v0.2.2 — Character integration: Silver Fox, Triads Guard, Cyber Runner

### Added

- **Per-character height** on `CharacterTemplate` / `RiggedCharacter` / `Bot` / `RemotePlayer`:
  collision body and head boxes, eye/aim pivot and weapon-IK reach now derive from the authored
  height instead of assuming 1.80 m. Silver Fox and Cyber Runner are 1.80 m; the Triads Guard keeps
  his authored 2.00 m silhouette with a raised capsule, +0.20 m eye/aim pivot and 1.11× weapon reach.
- **Silver Fox boss** at the rooftop relay Black-Lotus watch: 900 HP / 350 armour, M4A4, laser and
  flashbang pushes, three Black-Lotus bodyguards, a `SILVER FOX` nameplate, a boss health/armour bar
  on `UiLayout`, and a one-shot $8,500 + $4,000 stash + 150 REP payout with a crackable vault safe.
- **Triads Guard** as the 2.00 m Neon Dragons elite/guard variant, and **Cyber Runner** as the fast
  low-armour 1.80 m courier/flanker in the same cohort pool. Neither is a lobby playable choice.
- `--gta-characters silver_fox | height | runner | aim` stages the three characters with a fixed
  camera for reproducible in-engine captures.

### Verified

- `cargo test --workspace` passes, including the 17-bone GLB contract, 2.00 m head-box raycast,
  cohort variant selection and profile-stat tests. Debug/release builds and lavapipe captures are
  recorded under `screenshots/v022-characters/`.

## v0.2.2 — Phase 5b: Caiman MRAP swap

### Added

- **Caiman MRAP 6x6** (`assets/vehicles/caiman`, merged from `6aef5b5`): the active 3-star SWAT
  response vehicle, converted from the CGTrader free model by `soukousya` under the CGTrader
  Royalty Free License (no AI). 47,719 triangles in 8 LOD0 draws, a 4,233-triangle/1-draw LOD1 and
  the authored 6.651 × 2.402 × 2.510 m collision proxy; license text and attribution ship in
  `assets/vehicles/caiman/LICENSE.md`.
- **Six-wheel rigs**: `vehicle_glb.rs` now handles `wheel_fl|fr|ml|mr|rl|rr`, with only the front
  axle steering, and keeps the `*_spin` children, LOD0/LOD1 and collision scenes generic over 4 or
  6 wheels (the loader tests cover all three vehicles). When a GLB bakes its lenses into one merged
  primitive the lamp slots are derived from the body bounds, so the light bar still drives local
  lights.

### Changed

- 1–2 stars still send the patrol car with two `police` officers; 3+ stars now send the Caiman with
  four `police_tactical` officers and use its real collision box as cover. The **Bearcat is retired
  to fallback**: it answers only when the Caiman GLB cannot be loaded, keeping the 3-star response
  alive on asset-less builds.
- `--gta-police-demo` accepts `patrol | caiman | bearcat`; the demo pins the vehicle so the
  fallback path stays capturable.
- Vehicle licensing record: the Caiman is CGTrader Royalty Free (no AI) with `soukousya`
  attribution; the Bearcat entry is marked retired/fallback and still holds the pending
  license/attribution release gate alongside the patrol car.

## v0.2.2 — Phase 5: police response integration + route cleanup

### Added

- **Node-aware vehicle loader** (`crates/GTCSA/src/vehicle_glb.rs`): parses the GLB
  node tree instead of flattening it, keeping the `wheel_fl|fr|rl|rr` (and later `ml|mr`) steer
  pivots with their
  `*_spin` children, the LOD0/LOD1 scenes and the scene-2 collision proxy. Shared tyre geometry
  uploads once and still draws per wheel; every primitive gets its own model matrix, the lamps are
  read from the authored emissive slots (HDR tint + `LocalLight`) and the frontal `-Z` model axis is
  flipped to the engine's `+Z` forward. `cargo test` asserts the node contract of both GLBs with no
  GPU (4 wheel rigs, 14 draws per LOD, LOD1 lighter than LOD0, collision box, lamp slots).
- **Police response fleet** (`crates/GTCSA/src/police_response.rs`): 1–2 stars dispatch a patrol car
  with two `police` officers, 3+ stars the 6x6 **Caiman MRAP** with four `police_tactical` officers
  (the Bearcat answers only when the Caiman GLB is missing). The unit
  plans an A* route over the authored lane graph from the nearest `POLICE_RESPONSE_ENTRIES` point,
  drives it with the same pure-pursuit controller as the armoured van (wheels roll and steer, light
  bar alternates red/blue), stops 14 m out, dismounts the crew and leaves the hull as a static
  cover collider. A unit that cannot route keeps the existing infantry response as the fallback.
- **Road-network fix**: the Des Voeux east-switch junction edges (eastbound ↔ westbound at x = -39/-42)
  let the cash route double back inside the junction box. The van route drops from 235.9 m to
  64.8 m and route validation from 19 warnings to 0; the parked-tram links are pruned from the
  drivable graph and reported instead of being driven through.
- `--gta-police-demo patrol|caiman|bearcat` capture harness (parks the unit at the Des Voeux market
  beat with the crew deployed).

### Changed

- The `gltf` dependency enables `KHR_materials_emissive_strength` so the vehicle lamp slots keep the
  authored HDR strengths.
- `MISSING_SEGMENTS` documents the remaining map gaps (Central planter bypass, Des Voeux west bypass
  behind the parked tram).

### Verified

- `cargo test --workspace`: 186 GTCSA + 39 engine tests green; debug and release builds.
- Lavapipe captures: patrol car + officers, Caiman + tactical crew, the van on the cleaned route,
  and the default HK map after the engine-test map deletion (`v0.2.2-shots/`, gitignored).

## v0.2.2 — Phase 3: resolution-scaled HUD and scalable UI font

### Added

- **`UiLayout`** (`crates/engine_render/src/hud.rs`): every HUD and menu panel is authored in a
  1920×1080 reference space and placed on one of nine anchors (top-left, top-centre, top-right,
  centre-left, centre, centre-right, bottom-left, bottom-centre, bottom-right) inside a 16-unit
  safe area. The UI factor is `clamp(min(logical_w / 1920, logical_h / 1080), 0.6, 2.0)` where
  `logical = physical / DPI`, and geometry reaches the GPU as `units * scale * dpi`; 4K at 200%
  therefore resolves to 1920×1080 logical and scales 1.0 instead of 2.0. Rectangles are snapped to
  whole physical pixels and the 5×7-bitmap-era text sizes are preserved via a 10 px em per text
  unit, with a 9 px physical minimum.
- **`--ui-scale auto|0.75|1.0|1.25|1.5`** plus a `UI SCALE` row in the splash Settings page and
  the Esc pause overlay; `auto` is the resolution-derived factor, and the existing `--quality` /
  `--fps-cap` flags are unchanged.
- **Scalable UI font** (`crates/engine_render/src/text.rs`): Sansation Regular (SIL OFL 1.1,
  `assets/fonts/sansation/`) replaces the 5×7 bitmap glyph path for every Latin UI string, with
  per-codepoint fallback to the platform CJK font — STHeiti / Heiti SC (then PingFang) on macOS,
  Microsoft YaHei (then SimHei / SimSun) on Windows, Noto Sans CJK (then WenQuanYi / AR PL) on
  Linux, or `GTCSA_CJK_FONT`. No proprietary CJK font is bundled. Uncovered codepoints are
  reported once on stderr and drawn as `?`, never as a silent tofu box.
- **On-demand R8 glyph atlas** (2048×1024, 2 MiB) with shelf packing, 256-byte-aligned row
  uploads, nearest sampling and pixel-snapped quads; `--font-diag` draws a Latin + CJK sample
  (`GTCSA 香港 中环 撤离`) and reports faces, fallback state, atlas occupancy and missing glyphs.
- **Capture harness flags**: `--screenshot-size WxH` (physical render size), `--ui-dpi <n>`
  (simulates a compositor DPI factor) and `--menu-screen main|settings|modes|pause|lobby|journal`
  so automated captures cover every menu page and modal. `[capture-stats]` now reports
  `hud_verts` and `font_missing`.

### Changed

- HUD and menu geometry, text, margins, bars, markers, prompts and the compact HP/armor panels all
  scale from the reference layout; the centred top bar keeps its reference width on ultrawide
  (3440×1440) instead of stretching, and the buy menu lifts above the body-part panel on HiDPI
  windows with a short design space.
- The HUD text path costs 6 vertices per glyph instead of up to 210 for the 5×7 bitmap, so the
  documented **65,536-vertex** pool is restored from the interim 131,072 while the peak measured
  frame (Fixer journal at 4K) uses 6,060 vertices. The vertex is now 32 bytes (position + atlas UV
  + colour).
- Layout tests cover 1280×720, 1920×1080, 2560×1440, 3440×1440 and 3840×2160 at DPI 1.0/1.5/2.0:
  no main-panel overlaps, no safe-area clipping, every rect pixel-snapped and every scale in
  bounds.

### Fixed (merge follow-ups)

- The rewritten mode-select page described only two single-player modes, so the third row
  (`GTA: OPEN CITY`) indexed past the description list and panicked on `--menu-screen modes`. The
  list now covers all three modes, the rule panel grows with the row count instead of a fixed two
  rows, and the GTA row gets its own open-city summary lines.

### Verified (merged on top of the Caiman/icon branches)

- `cargo test --workspace`: 196 GTCSA + 24 engine_render + 4/15/9 engine tests green; debug and
  release builds; `cargo fmt --all --check` clean; `tools/validate_icons.py` (102 checks) still
  passes with the icon runtime hook in the same `resumed()` path.
- Lavapipe captures (`v0.2.2-shots/`, gitignored): 1080p open-city HUD with the **Caiman MRAP** and
  its four tactical officers (`CAIMAN MRAP RESPONDING`, `hud_verts=3000/65536`, `font_missing=0`),
  1080p patrol car, 4K splash, 4K Fixer journal (`hud_verts=6060/65536`) and the `--font-diag`
  Latin + CJK sample (`GTCSA 香港 中环 撤离`, CJK fallback `NotoSansCJK-Regular.ttc`).
- Remaining panel tuning: at logical scales below ~0.75 (e.g. a compositor-clamped 1364×934
  window) the 38-unit open-city top bar leaves the second stats row flush with its bottom edge;
  1080p and above keep a clean margin.

## v0.2.2 — Phase 1: live quality presets

### Added

- **`QualityPreset` / `QualitySettings`** (`crates/engine_render/src/quality.rs`): data-driven
  `PERFORMANCE` / `STANDARD` / `ULTRA` table covering render scale, CSM cascades/resolution/PCF,
  half-res GTAO, contact shadows, Dual-Kawase bloom mips/scatter, froxel volumetric steps and
  local-light shafts, precipitation particle share, debris budget, FXAA and RCAS. `STANDARD` is
  the default; values are clamped before reaching the GPU.
- **Live hot-swap**: `Renderer::apply_quality` reconfigures `ShadowCascadeSystem`, `PostSystem`,
  `VolumetricSystem` and `WeatherSystem` in place (no restart), recreating only targets whose
  shape changed and rebuilding the affected bind groups.
- **Menus**: quality row in the pre-game splash Settings page and a new Esc pause overlay;
  `F4` cycles presets in-game (the multiplayer lobby keeps its existing `F4` room-mode binding).
- **`--quality performance|standard|ultra`** CLI override for automated captures.
- Unit tests for preset mapping, clamping and the hot-swap change plan; `--stats` now reports the
  active quality label alongside frame time and draw counts.

### Changed

- Engine version bumped to `0.2.2`; render targets can run below swapchain resolution and are
  bilinearly/RCAS upscaled by the grade pass.
- Debris budget is now a runtime value (`DestructionSystem::set_debris_cap`) capped at 220 chunks.

## v0.2.2 — Phase 5: police fleet vehicle assets

Vehicle asset pass for the police fleet. Assets and tooling only; no gameplay code changed.

### Added

- **`assets/vehicles/police_car/police_car.glb`** — 4-door patrol sedan (23,545 tris, 14 draw
  calls, LOD1 at 7,298 tris) converted from the team's `Police Car 8.obj`. Metres, engine
  forward (-Z), origin on the ground under the vehicle centre, black body with white door
  livery, authored blue/red roof light bar, emissive headlight/taillight slots and a chrome
  push bar.
- **`assets/vehicles/bearcat/bearcat.glb`** — armoured tactical truck (90,580 tris, 14 draw
  calls, LOD1 at 17,851 tris) converted from `swat.obj`, the OBJ export of the uploaded
  `swat.fbx`. Matte black armour, roof riot light bar, emissive head/taillight and beacon
  slots, chrome push bumper.
- **Wheel rig**: each vehicle exposes `wheel_fl|fr|rl|rr` steer pivots (rotate +Y) with a
  `*_spin` child (rotate +X) so the gameplay layer can steer and roll the tyres; tyre meshes
  are authored around the hub and shared between axles.
- **Collision proxies**: one axis-aligned box per vehicle in scene 2, with the half extents
  also recorded in the manifest for direct physics use.
- **`tools/build_vehicles.py`** — repeatable pure-Python converter (OBJ read, unit/orientation
  normalisation, winding repair, crease normals, palette atlas, GLB writer, LOD1, collision
  proxy, CPU previews, structural check). **`tools/fbx_probe.py`** reads binary FBX 7.x scenes
  so the source choice can be justified with numbers.
- **`assets/vehicles/vehicles_manifest.json`** — geometry, draw-call, dimension, provenance and
  license status per vehicle, plus the FBX-vs-OBJ comparison.

### Changed

- `tools/validate_glb.py` no longer requires a UV set on materialless primitives, so it can
  check the vehicle collision proxies.

### Notes

- Both vehicle sources are team-supplied free models under a CC license; the exact license
  variant and attribution file are still pending. They are recorded as usable in local and
  integration builds, with a public-release gate that the license text + attribution must be
  added before a public build or release asset ships (see `assets/ASSETS_LICENSES.md`).
- No GPU, Vulkan ICD, Xvfb or Rust toolchain was available in the conversion environment, so
  validation is the Khronos glTF Validator 2.0 plus CPU structural checks and CPU renders of
  the committed GLBs; no in-engine capture was produced.

## v0.2.2 — Phase 5: police officer rigs

Character-art drop on top of `15a92cd` (v0.2.1). Assets, tooling, docs and the
character contract test only; no gameplay code changed.

### Added

- **Police officer rigs** — `assets/characters/police/police.glb` (patrol officer:
  navy short-sleeve uniform shirt, dark navy trousers, peaked cap with a gold cap
  badge, shoulder patches, duty belt with pouches/radio/grip-up holstered sidearm,
  black boots) and `assets/characters/police_tactical/police_tactical.glb`
  (tactical variant: black BDU, plate carrier with mag pouches, ballistic helmet).
  Both use the existing CS3 17-bone AnimGraph rig: 1 mesh / 1 primitive /
  1 material (1 draw call), 1.80 m tall, feet on y=0, bind pose, 256×256 palette
  PBR (albedo sRGB + ORM `R=AO G=roughness B=metallic`).
- **`tools/gen_police_character.py`** — procedural geometry, palette painting and
  GLB writer for both rigs, with built-in contract assertions and CPU preview views.
- **`assets/characters/character_manifest.json`** with per-asset mesh, triangle,
  texture and licence data.
- **Contract test** `police_rigs_match_cs3_17_bone_contract` in
  `crates/GTCSA/src/character_rig.rs`; `tools/validate_glb.py` now also
  cross-checks `character_manifest.json`.

### Notes

- Both GLBs pass Khronos glTF Validator 2.0 (0 errors, 0 warnings) and
  `tools/validate_glb.py`.
- The two characters are not selectable in the lobby yet (that needs a
  `CharacterChoice` gameplay change); no in-engine GPU frame was captured in the
  asset environment, so previews are CPU orthographic renders.

## v0.2.1 — 2026-12-15

Consolidated baseline `a6978bc` (v0.1.2 + v0.2) plus the v0.2.1 roadmap branches:
render, level, loot, gameplay, multiplayer and QA.

### Added

- **RAID mode** (`crates/GTCSA/src/modes/raid.rs`): 1–4 operator extraction contract with a
  25-minute clock, 8 seeded loot containers, 3 rotating extraction points (120 s open window,
  signal smoke), keep-or-lose gear, teammate death drops with recovery, settlement rewards and a
  persistent stash behind the `StashStore` trait (`MemoryStash` locally).
- **`--raid`, `--squad <1-4>`, `--raid-extract-open`** launch flags; `F6` restarts a raid in game.
- **v0.2.1 map districts**: Des Voeux Road, Mid-Levels and Queen's Road geometry with stacked
  layers and climbable wedges (`map_hk_v021*.rs`), plus `EXTRACTION_ANCHORS` and
  `HIGH_VALUE_LOOT_ANCHORS` exported for gameplay.
- **Loot props**: 9 CC0 GLB props with albedo/ORM textures and `loot_manifest.json`; the HK map
  loads them from the manifest and places them on the high-value anchors.
- **Weather regimes** (`CLEAR` / `SNOW` / `MONSOON`) driving particles, sky haze, wetness and
  surface shading; `F2` cycles them and `--weather clear|snow|rain` overrides.
- **Tactical optics**: flashlight spot light with volumetric cone (`F`, `--flashlight`),
  visible/IR laser sight (`L`, `--laser`), night vision and thermal palettes (`N`, `--nvg`,
  `--thermal`).
- **Protocol v3** (`engine_core::net_protocol`): `RAID` room id, `RaidSessionNet`,
  `RaidStateSnapshot`/`RaidNetState`, `ExtractionPointNet`, `RaidDropNet`, `StashNet` and the
  `raid_state` channel.
- **`PlayerVault` Durable Object** in `workers/gtcsa-sfu` for the durable raid stash.
- **Lobby `[F7]` RAID selector** and protocol-3 join path (`NetClient::connect_raid`).
- **Per-part health** (head, torso, stomach, arms, legs), armor mitigation, bleed-out/revive and
  limb penalties; **squad AI** roles with visual detection, hearing, contact reports and
  flash-bang reactions; a procedural **acoustics** layer (indoor/outdoor, MTR tunnel).
- **QA acceptance matrix** (`docs/v0.2.1-acceptance-test-matrix.md`).
- Integration test coverage for the raid wire bridge (`net_state`, `apply_remote`).

### Changed

- HUD telemetry now reports **precipitation intensity** (label `PRECIP`) instead of a snow-only
  percentage; the environment hint reads `[F2]PRECIP`.
- `F5` stays context-sensitive (HUNT restart in game, `COOP_SIEGE` in the lobby); `F6` is
  `DEATHMATCH` in the lobby and raid restart in game; `F7` is lobby-only.
- Raid containers and extraction points now come from the v0.2.1 anchor catalogue when the HK map
  is active (imported maps fall back to waypoints).
- Workspace package version bumped to `0.2.1`; the splash footer reads `GTCSA 0.2.1 - CS3`.

### Fixed

- `engine_render/material.rs` `u32` overflow in debug builds (`wrapping_mul`).

### Verification

- `cargo check --workspace`, `cargo test --workspace` (116 tests), debug and release builds pass.
- `npx tsc --noEmit` and `npx wrangler deploy --dry-run` pass (LOBBY_ROOM + PLAYER_VAULT).
- Software-Vulkan smoke (Xvfb + lavapipe) captured splash, HUNT, RAID, monsoon/NVG/thermal and the
  six-character lobby; no panic in the debug build.

### Known gaps

- No real-GPU frame-rate or audio validation (CI has no audio device).
- No two-client rehearsal against a deployed Worker; no server-authoritative simulation.
- Loot props are static scenery and do not disappear when a container is searched.
- `raid_state` bridging covers clock and extraction rotation; remote death-drop claiming is not
  wired into gameplay yet.

## v0.2 — 2026-12-14

### Added

- Splash menu with Single Player / Multiplayer / Settings and a single-player mode page.
- HUNT, GUNRACE and COOP_SIEGE rules (deterministic, unit-tested) with HUD panels.
- Multiplayer protocol v2: room modes, `mode_state` channel, 4-digit SFU lobby, character select.
- Six rigged characters (Sul, Botty, Ninja, Swat, Sci-Fi, Punk).

### Changed

- One shared `GameMode` type in `engine_core`; modes and multiplayer no longer duplicate it.
- HUNT `F5` restart and lobby mode keys documented as context-sensitive.

## v0.1.2 — 2026-12-14

### Added

- Four-layer vertical HK Cyberpunk level (streets, L1 skywalk, L2 terrace, L3 roof).
- Character work: three new rigged characters, 17-bone procedural locomotion.
- Renderer work: mipmapped textures, split LDR post chain with RCAS/vignette/CA/grain, soft CSM
  shadows, frame pacing (`--fps-cap`, present mode, max frame latency).

### Fixed

- Debug `engine_render/material.rs` overflow (verified in the v0.2.1 integration).
