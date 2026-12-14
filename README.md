# CS3 — Counter-Strike-Inspired Tactical FPS Engine (Rust + wgpu)

A modular tactical FPS engine and `de_snow` vertical-slice game built from scratch in Rust + `wgpu` (with `rapier3d` hybrid physics and `kira` spatial audio).

## Architecture
- `crates/engine_core`: Fixed-timestep (`128 Hz`) clock, raw input state, material penetration properties, and multiplayer-ready `PlayerInputCmd` / `SimEvent` types.
- `crates/engine_audio`: `kira` audio manager + synthesized PCM sound bank (gunshots, hitmarkers, helmet dink, supersonic bullet whiz, footsteps on snow/concrete, explosions, glass/wood shatter, flashbang ring).
- `crates/engine_physics`: Hybrid `rapier3d` rigid-body/collider world, CS-style kinematic movement controller (ground accel/friction, air strafing, crouch), swept raycasting, and procedural destructible walls & props.
- `crates/engine_render`:
  - HDR Cook-Torrance PBR renderer (`Rgba16Float`) + ACES Filmic tonemapping + auto-exposure eye adaptation.
  - Fast AA (**FXAA** post-process toggleable with `F3`).
  - 4-cascade texel-snapped **Cascaded Shadow Maps (CSM)** with PCF filtering.
  - **Dynamic GI Light Probe Grid** (`16x4x16` L1 Spherical Harmonics) reacting to shifting daylight, indoor lamps, muzzle flashes, explosions, and breached walls.
  - **Froxel Volumetric Lighting & 3D Voxel Smoke** (flood-fills around walls/rooms and is dynamically carved by bullets & HE blasts).
  - **Shifting Daylight & Snow Weather** (continuous time-of-day sky, GPU compute snow particles occluded by roof heightmap, dynamic snow accumulation shader).
- `crates/game_cs`: `de_snow` compound map using CC0 Poly Haven glTF weapons/props & 1K PBR textures, physical bullet fly-time ballistics with penetration & ricochet, hitmarkers/damage feedback, HE/Smoke/Flash/C4 explosives, tactical AI bots, and 2D HUD.

## Controls
- **Move**: `W A S D` | **Jump**: `Space` | **Crouch**: `Left Ctrl` | **Walk (Silent)**: `Left Shift`
- **Fire / Throw**: `Left Mouse` | **Scope (AWP)**: `Right Mouse` | **Reload**: `R`
- **Weapons**: `1` Primary, `2` Pistol, `3` Knife, `4` Grenade (`G` cycles HE / Smoke / Flash)
- **Plant C4**: `E` (when near Bombsite A or B)
- **Buy Menu**: `B` (`1`-`7` to buy weapons & utility)
- **Environment Toggles**: `F1` Cycle Time-of-Day | `F2` Cycle Snow Intensity | `F3` Toggle FXAA
- **Mouse Lock**: `ESC` or Click Window

## Run
```bash
cargo run --release -p game_cs
```

## Importing CS2 Maps (VPK -> Source2Viewer-CLI -> CS3)
Export any CS2 `.vpk` map (`de_dust2`, `de_mirage`, `cs_office`, etc.) to glTF/GLB using [Source2Viewer-CLI](https://valveresourceformat.github.io/):
```bash
Source2Viewer-CLI -i "/path/to/csgo/maps/de_dust2.vpk" -f "maps/de_dust2.vmap_c" -o "assets/maps/de_dust2.glb" \
  --gltf_export_format glb --gltf_export_materials --gltf_textures_adapt --gltf_export_extras
```
Then load it directly into CS3 (Source 2 inch-to-meter `0.0254` scaling is auto-detected, or override with `--map-scale`):
```bash
cargo run --release -p game_cs -- --map assets/maps/de_dust2.glb
```
