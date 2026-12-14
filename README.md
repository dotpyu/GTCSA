# GTCSA — Cyberpunk Hong Kong Third-Person Tactical Shooter (Rust + wgpu)

**GTCSA** is a third-person tactical action shooter built from scratch in **Rust** and **wgpu** on the modular **CS3** engine (`rapier3d` hybrid physics, `kira` spatial audio, procedural mesh destruction, rigged GLB characters, and Bullet Time).

This document covers the **v0.2.1** release line, whose baseline consolidates the v0.1.2 engine, level and character work with the v0.2 game modes, multiplayer protocol and splash menu.

---

## Key Features

- **Pre-game splash menu (v0.2)**
  - A deterministic, testable menu state machine with **Single Player**, **Multiplayer** and **Settings** entries.
  - Single Player opens a **mode select** page (`BOMB DEFUSAL` / `HUNT`) before deploying.
  - Settings edits time of day, snowfall, FXAA and auto-daylight live through the existing `F1`/`F2`/`F3` engine knobs.
  - Automated `--screenshot` runs bypass the splash so capture tooling still produces in-game frames.

- **Three v0.2 game modes (`crates/GTCSA/src/modes`)**
  - **HUNT** — single-player, one-life PvE contract: three sequential high-value targets (Runner, Juggernaut, Sniper), an eight-minute clock, kill heals and a short stage break. `F5` restarts the contract.
  - **GUNRACE** — 2–8 player free-for-all ladder over 7 weapon tiers (Deagle → MP9 → Shotgun → M4A4 → AK-47 → AWP → Knife). Kills promote, deaths demote, a knife kill wins; 12-minute cap.
  - **COOP_SIEGE** — 2–4 player PvE wave defence around a shared core, with preparation/buy phases, repair, downed/bleed-out/revive rules and escalating wave HP.
  - All rules are deterministic, UI-free state machines with unit tests; the HUD only reads their snapshots.

- **Cyberpunk Hong Kong Downtown (`HK CYBERPUNK`) — four-layer vertical level (v0.1.2)**
  - Rebuilt from a flat street grid into four connected layers: ground streets (`0.20 m`), an L1 skywalk ring (`4.72 m`), an L2 elevated terrace and a rooftop L3 deck, linked by stairs, ramps and service towers.
  - Neon signage, skybridges, elevated rail tracks, cyberpunk vehicles, street props, steaming manholes and wet-asphalt reflections on every layer.
  - Switchable maps (`de_snow` and Source 2 `.glb` / `.vpk` map import support).

- **Third-Person Characters & Tactical AI Bots**
  - 1.8 m rigged GLB player character (`sul_rigged.glb`) with procedural 17-bone locomotion: 3-tier gait (`Alt` Walk / `Shift` Sprint), pre-jump anticipation and velocity-driven aerial poses, crouch IK, upper-body aim/eye-line gun alignment, and contact/directional shadows.
  - **Six selectable rigged characters** — `Sul`, `Botty`, `Ninja` plus the v0.1.2 additions **`Swat`**, **`Sci-Fi`** and **`Punk`** — picked with `[1]`–`[6]` in the multiplayer lobby. The same templates are distributed across enemy bots.
  - Randomly spawned rigged enemy bots with tactical pathing, cover/combat behaviour, armor/headshot hitboxes, **limb dismemberment on hit**, and **full-body physics shattering on death** (debris fades after 10 s).

- **Multiplayer lobby & protocol v2 (v0.2)**
  - 4-digit room lobbies over the Cloudflare Worker (`workers/gtcsa-sfu`), username + character selection before joining.
  - Room modes `DEATHMATCH` (legacy v1), `GUNRACE` and `COOP_SIEGE` selected with `F4`/`F5`/`F6` in the lobby; the mode is fixed on first join.
  - Protocol v2 adds a **`mode_state` broadcast channel**: the gameplay crate publishes `GUNRACE` tier/kill progress and `COOP_SIEGE` core/wave/downed snapshots through `NetClient::send_mode_state`, and inbound frames are folded back into the local rule state.
  - One shared `GameMode` type in `engine_core::net_protocol` is used by the CLI, HUD, gameplay rules and wire protocol, so modes and multiplayer no longer define duplicate mode/state types.

- **Bullet Time (`Tab`)**
  - Hold `Tab` to slow simulation time by **10×** (`0.1×` speed), tighten third-person camera zoom, desaturate non-target scenery while highlighting enemy silhouettes, boost aim accuracy to crouch precision, and track physical bullet tracers in flight.

- **Weapons, Ballistics & Armor**
  - Full arsenal powered by PBR-textured GLB models (`AK-47`, `M4A1/M4A4`, `AWP` sniper, `Suomi KP / MP9` SMG, `Shotgun`, `Makarov / Deagle` pistol, `Knife`, `Frag HE`, `Smoke`, `Flashbang`, and planted `C4`).
  - Physical projectile ballistics with gravity, drag, material penetration, glow-dot impacts, and fake-3D bullet-hole decals.
  - Spawn with full **Armor + Helmet** (**50 %** body damage reduction, **30 %** head damage reduction).

- **Procedural Environmental Destruction**
  - Dynamic shattering and cratering of walls, glass, wood, concrete, props, and vehicles with pooled debris physics and automatic GI probe updates.

- **HDR Rendering & Audio (`crates/engine_render`, `crates/engine_audio`)**
  - **Debug-build fix (v0.1.2):** `engine_render/material.rs` no longer overflows `u32` while packing material/mip metadata, so debug runs match release behaviour.
  - **Mipmapped textures:** full mip chains are generated for PBR textures, with trilinear/anisotropic sampling and a CPU-side mip fallback.
  - **Split LDR post chain:** tonemap/FXAA and the new grade pass (`assets/shaders/post_grade.wgsl`) are separate passes, adding RCAS sharpening, vignette, chromatic aberration and film grain controls.
  - **Soft CSM shadows:** texel-snapped 4-cascade maps with a configurable soft-shadow PCF radius.
  - **Frame pacing:** optional `--fps-cap` limiter plus present-mode and max-frame-latency selection for stable frame times.
  - Cook-Torrance PBR (`Rgba16Float`) + **5-Mip Dual-Kawase HDR Bloom** (Karis-averaged soft-knee downsample + additive tent upsample).
  - **Half-Res GTAO** (Ground-Truth Ambient Occlusion with depth-bilateral blur) + **Screen-Space Contact Shadows**.
  - ACES Filmic tonemapping, auto-exposure, toggleable **FXAA** (`F3`), and **RCAS** contrast-adaptive sharpening.
  - `16×4×16` L1 SH dynamic GI probe grid, and **CSM-shadowed Exponential Height Fog** god-rays & 3D voxel smoke carved by bullets/explosions.
  - `kira` 3D spatial audio (gunshots, supersonic bullet whiz, footsteps, shattering debris, explosions, and subtle HK street ambience).

---

## Controls

### Splash menu

| Action | Key / Input |
|---|---|
| Navigate / confirm | `Up` `Down` (or `W` `S`) · `Enter` |
| Direct entry | `1` Single Player · `2` Multiplayer · `3` Settings |
| Settings adjust | `Left` / `Right` (or `A` / `D`) · `R` reset |
| Back / quit | `Esc` |

### Multiplayer lobby (`M`)

| Action | Key / Input |
|---|---|
| Switch username / lobby-id field | `Tab` |
| Select character | `1`–`6` (`Sul`, `Botty`, `Ninja`, `Swat`, `Sci-Fi`, `Punk`) |
| Room mode | `F4` `GUNRACE` · `F5` `COOP_SIEGE` · `F6` `DEATHMATCH` |
| Join lobby | `Enter` |
| Disconnect | `D` |
| Close lobby | `M` / `Esc` |

### In game

| Action | Key / Input |
|---|---|
| Move | `W` `A` `S` `D` |
| Sprint / Walk | `Left Shift` (Sprint) · `Left Alt` (Walk) |
| Jump / Crouch | `Space` (Jump) · `Left Ctrl` (Crouch) |
| Fire / Aim | `Left Mouse` · `Right Mouse` (scope on scoped weapons) |
| **Bullet Time (0.1×)** | Hold `Tab` |
| Reload | `R` |
| Switch Weapons | `1` Primary · `2` Pistol · `3` Knife · `4` Grenade (`G` cycles HE / Smoke / Flash) |
| Camera mode | `V` |
| Plant C4 (bomb defusal) | `E` (near Bombsite A or B) |
| Buy Menu | `B` (`1`–`9` to purchase weapons & utility) |
| Restart HUNT contract | `F5` (HUNT only) |
| Environment Toggles | `F1` Time-of-Day · `F2` Snow Intensity · `F3` FXAA |
| Lock / Unlock Mouse | Click Window / `Esc` |

`F5` is intentionally context-sensitive: it restarts the single-player HUNT contract, while inside the multiplayer lobby it selects the `COOP_SIEGE` room mode.

---

## Build & Run

Linux (Debian/Ubuntu) build dependencies:

```bash
sudo apt-get install build-essential pkg-config \
  libdbus-1-dev libasound2-dev libxkbcommon-dev libwayland-dev \
  libx11-dev libxcursor-dev libxi-dev libxrandr-dev libvulkan-dev
```

Build and run (release):

```bash
cargo build --release -p GTCSA
cargo run --release -p GTCSA
```

Debug builds are supported again after the `engine_render/material.rs` overflow fix:

```bash
cargo build -p GTCSA
cargo run -p GTCSA
```

Run tests across the workspace:

```bash
cargo test --workspace
```

Useful command-line flags:

| Flag | Meaning |
|---|---|
| `--mode bomb\|hunt\|gunrace\|siege` | Start directly in a mode (skips the splash mode page) |
| `--character sul\|botty\|ninja\|swat\|scifi\|punk` | Initial character |
| `--map <path.glb>` / `--map-scale <f32>` | Load an imported Source 2 map |
| `--screenshot <out.png>` / `--no-hud` / `--show-player` / `--pose` | Offline capture mode |
| `--fps-cap <fps>` / `--present-mode <mode>` / `--max-frame-latency <n>` | Frame pacing controls |
| `--no-postfx` / `--tod <hour>` / `--stats` | Post-processing, time-of-day and stats overrides |
| `--test-shatter` / `--bullet-time` | Destruction and slow-motion test harnesses |

---

## Multiplayer Worker (`workers/gtcsa-sfu`)

The lobby worker is a TypeScript Cloudflare Worker + Durable Object that assigns 4-digit room codes, validates usernames/characters, pins the room mode and relays player state plus the `mode_state` channel.

```bash
cd workers/gtcsa-sfu
npm install
npx tsc --noEmit          # type-check
npx wrangler deploy       # deploy (requires Cloudflare credentials)
npx wrangler deploy --dry-run   # bundle check without publishing
```

The Rust client connects to `GTCSA_SFU_URL` (defaults to `wss://gtcsa-sfu.econote.workers.dev`). See `workers/gtcsa-sfu/PROTOCOL.md` for the v2 wire format (protocol 1 clients still connect in legacy deathmatch mode).

---

## Importing CS2 Maps (VPK → Source2Viewer-CLI → GTCSA)

Export any CS2 `.vpk` map (`de_dust2`, `de_mirage`, `cs_office`, etc.) to GLB using [Source2Viewer-CLI](https://valveresourceformat.github.io/):

```bash
Source2Viewer-CLI -i "/path/to/csgo/maps/de_dust2.vpk" -f "maps/de_dust2.vmap_c" -o "assets/maps/de_dust2.glb" \
  --gltf_export_format glb --gltf_export_materials --gltf_textures_adapt --gltf_export_extras
```

Load it directly (`0.0254` Source 2 inch-to-meter scaling is auto-detected, or override with `--map-scale`):

```bash
cargo run --release -p GTCSA -- --map assets/maps/de_dust2.glb
```

---

## Workspace Crates

- `crates/engine_core`: Fixed-timestep (`128 Hz`) simulation clock, input state, material penetration properties, and the shared v2 net protocol (mode identity, room descriptor and `mode_state` payload types).
- `crates/engine_audio`: `kira` spatial audio manager and procedural/PCM sound bank.
- `crates/engine_physics`: Hybrid `rapier3d` world, CS-style kinematic controller, swept raycasting, and procedural mesh/voxel destruction.
- `crates/engine_render`: `wgpu` HDR PBR renderer, mipmapped materials, split post chain, soft CSM shadows, dynamic SH GI grid, froxel volumetrics, weather, and frame pacing.
- `crates/GTCSA`: `GTCSA` gameplay, splash menu, HUNT/GUNRACE/COOP_SIEGE rules, HK Cyberpunk & `de_snow` maps, rigged characters, ballistics, explosives, bots, HUD and SFU lobby client.

Third-party character/texture sources are listed in `assets/ASSETS_LICENSES.md`.
