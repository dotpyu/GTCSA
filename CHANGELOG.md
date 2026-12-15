# Changelog

All notable changes to GTCSA. Dates are the integration dates recorded in the repository.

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
