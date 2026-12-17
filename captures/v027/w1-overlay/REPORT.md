# v0.2.7 W1 — opt-in pick/overlay for the frozen service-east slice

Branch `v027/w1-overlay`, cut from `origin/main` = `830bbbb`.
Source commit for this evidence: `b5ee421b161bd1c952643cef2825d7acbfc12052`
(`GTCSA_BUILD_SHA` baked into the binary and echoed by every capture).

Environment: this sandbox has **no GPU adapter**. Beauty passes are
`environment_skipped`, never passed. The owner / unlit-albedo / mesh-edge passes
are CPU rasters of the exact CPU meshes the renderer uploads, using the engine's
own LOD distances (130 m chunk handoff, 48 m batch LOD1) and the same pinhole
camera, so the attribution below is reproducible here. They do not replace the
packaged GPU evidence; the manifest says which slot is which.

## What the flag adds

Development only. With no `--v027-overlay*` flag on the command line the overlay
never parses, never builds a scene and never touches the draw list, so the menu,
gameplay and ordinary screenshot path are unchanged. There is no menu entry and
no automatic capture in the release user path.

At the reticle (screen centre) the overlay reports:

chunk id · parcel id · edge id · render owner (`road_asphalt`, `road_paving`,
`road_curb`, `road_bridge`, `ground_plate`, `hlod_plate`, `hlod_strip`,
`hlod_building`, `apron`, `paving_plate`, `building`) · submission group (`road`,
`ground`, `hlod`, `apron`, `building`) · mesh label · LOD level · surface
elevation · material source and UV scale · loaded texture size and residency ·
physics support · frozen-slice surface id and kind.

Group toggles are draw-submission level, because that is what the engine can
actually hide:

| group | hides |
| --- | --- |
| `road` | every generated road ribbon (asphalt, paving, curb, bridge) |
| `ground` | the single expansion paving plate |
| `hlod` | one combined HLOD mesh per chunk: block plate, two strips, far buildings |
| `apron` | the `sidewalk_paving_blocks` batch of a chunk (its plot aprons) |
| `building` | every other chunk high-detail batch |

The per-triangle owner in a pick still separates the plate, the strip, the apron
and a rooftop paving plate, so a capture records which triangle won, not which
submission disappeared.

## Command list

```
# opt in (off by default)
--v027-overlay
# live reticle read-out, at most one line per second
--v027-overlay-pick
# hide one or more submissions for the whole run (comma list, repeatable)
--v027-overlay-hide road|ground|hlod|apron|building
# matched pass output root
--v027-overlay-capture <dir>
# frozen pose manifest to run headlessly
--v027-overlay-manifest <poses.json>
# frozen surface/id contract (defaults to the asset copy, then this evidence copy)
--v027-overlay-slice <surfaces.json>
# CPU pass resolution (default 960x540)
--v027-overlay-size <WxH>
# headless CPU run: build the scene, write the passes and manifest, exit 0
--v027-overlay-cpu
```

Headless evidence run (this is what produced `run/`):

```
GTCSA_BUILD_SHA=$(git rev-parse HEAD) cargo run -p GTCSA --bin GTCSA -- \
  --v027-overlay-cpu \
  --v027-overlay-manifest captures/v027/w1-overlay/poses.json \
  --v027-overlay-capture captures/v027/w1-overlay/run \
  --v027-overlay-size 960x540
```

Packaged GPU run (needs an adapter, environment-skipped here): add
`--v027-overlay --v027-overlay-capture <dir>` to an existing `--screenshot` run.
The engine writes `beauty.png`; the overlay writes `unlit_albedo.png`,
`surface_owner.png`, `mesh_edge.png` from the same frame and records all four in
`overlay_manifest.json`. To capture a hidden-group variant, re-run with
`--v027-overlay-hide <group>` so the draw list and the passes agree.

## Passes and manifest

`run/overlay_manifest.json` holds one record per (pose, hidden set): pose,
camera chunk, reticle attribution, per-owner pixel census (what the frame shows),
and the four pass slots with status. Every variant writes:

```
<Pose>/base/{unlit_albedo,surface_owner,mesh_edge}.png
<Pose>/hide_<group>/{unlit_albedo,surface_owner,mesh_edge}.png
```

`surface_owner.png` is the owner palette, `mesh_edge.png` adds mesh/owner/depth
boundaries in white, `unlit_albedo.png` samples the committed albedo at the
interpolated UV, and the green cross marks the reticle pixel. Background navy is
"no triangle", not an owner.

Frozen input: `inputs/surfaces.json` is the W0 contract
`hk026:slice:wan_chai:r5_service_east` extracted unmodified from
`v027-w0-surfaces.tar.gz`, sha256
`a7b5e6ecb18946f2190124982a9ab434709dd7ea91937778832189810642c35c`.
Nothing here reads `target_look/city_plan.png`.

## Owner attribution per capture

| pose | hidden | chunk | owner / group | mesh / LOD | elev m | surface | parcel | edge | physics support |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| P0 contract HLOD camera | – | hk026:chunk:5,1 | building / building | hk_chunk_5_1_facade_corrugated_roll_shutter LOD1 | 1.800 | residual_east | – | – | plate 0.00, building 20.10, not supported |
| P1 HLOD handoff | – | hk026:chunk:6,1 | hlod_plate / hlod | hk_chunk_6_1_hlod LOD2 | 0.240 | – | – | – | plate 0.00, supported |
| P1 HLOD handoff | hlod | hk026:chunk:6,1 | road_paving / road | hk_v025_roads_paving LOD0 | 0.225 | – | – | – | plate 0.00, supported |
| P2 apron near lane | – | hk026:chunk:5,1 | apron / apron | hk_chunk_5_1_facade_sidewalk_paving_blocks LOD1 | 0.140 | – | – | – | plate 0.00, building 27.10, supported |
| P2 apron near lane | apron | hk026:chunk:5,1 | road_asphalt / road | hk_v025_roads_asphalt LOD0 | 0.105 | – | – | – | plate 0.00, building 27.10, supported |
| P3 service east reverse | – | hk026:chunk:5,1 | building / building | hk_chunk_5_1_facade_corrugated_roll_shutter LOD1 | 0.962 | – | – | – | plate 0.00, building 27.10, not supported |
| P4 block carriageway apron | – | hk026:chunk:4,1 | apron / apron | hk_chunk_4_1_facade_sidewalk_paving_blocks LOD1 | 0.140 | carriageway_r5_west | – | hk026:edge:R5 | plate 0.00, building 26.90, supported |
| P4 block carriageway apron | apron | hk026:chunk:4,1 | building / building | hk_chunk_4_1_facade_corrugated_roll_shutter LOD1 | 0.000 | carriageway_r5_west | – | hk026:edge:R5 | plate 0.00, building 26.90, supported |
| P5 HLOD over ground | – | hk026:chunk:6,1 | hlod_plate / hlod | hk_chunk_6_1_hlod LOD2 | 0.240 | – | – | – | plate 0.00, supported |
| P5 HLOD over ground | hlod | hk026:chunk:6,1 | ground_plate / ground | hk_city_expansion_ground LOD0 | -0.050 | – | – | – | plate 0.00, supported |

Material source and UV scale are reported per pick. Example (P2 base): material
`sidewalk_paving_blocks`, source `assets/textures/hk_facades/sidewalk_paving_blocks/albedo.jpg`,
UV `0.2778 repeats/m (3.6 m per repeat, UvMode::Tiled storey module)`, texture
`1024x1024`, residence `128 resident + 1024 promoted (chunk distance 50.9 m <= 95 m)`.
The HLOD plate reports the atlas island instead: `hk_facade_atlas`,
`atlas island (1 cell of a 4x4 atlas, face-normalised, not metres)`.

## Proof 1 — HLOD plate hidden, road appears

Pose P1, eye `(656.0, 1.8, 212.0)`, yaw `-95.7°`, pitch `-0.74°`, 76° FOV.
Chunk 5,1 is 76 m away (near detail); chunk 6,1 is 152 m away, past the 130 m
handoff, so it submits its single HLOD mesh.

* before: `hlod_plate / hlod`, mesh `hk_chunk_6_1_hlod`, LOD 2, elevation 0.240 m,
  chunk `hk026:chunk:6,1`, plate support at 0.00 m.
* hide `hlod`: `road_paving / road`, mesh `hk_v025_roads_paving`, LOD 0,
  elevation 0.225 m, same chunk.
* pixel census: plate 231 px and strip 92 px and HLOD building 7306 px go to 0;
  road_paving +58 px, road_asphalt +21 px, ground +353 px.

Conclusion: **the road appears**. At a 1.8 m eye the plate is a grazing band, so
the honest count is tens of pixels, not a broad foreground. That is what the
engine actually draws there.

## Proof 2 — apron hidden, the near lane appears

Pose P2, eye `(668.0, 1.8, 228.0)`, yaw `-90.0°`, pitch `-15.0°`, 76° FOV.

* before: `apron / apron`, mesh `hk_chunk_5_1_facade_sidewalk_paving_blocks`,
  LOD 1, elevation 0.140 m, chunk `hk026:chunk:5,1`.
* hide `apron`: `road_asphalt / road`, mesh `hk_v025_roads_asphalt`, LOD 0,
  elevation 0.105 m.
* pixel census: apron 128060 px → 0; road_asphalt 0 → 71053 px; curb +1062 px;
  the added grey is the lot wall behind, not road.

Conclusion: **the near lane appears**. This is the "raised slab masks the lane"
failure the plan warns about, confirmed on the shipped geometry.

## Discriminating finding — the claimed carriageway is owned by a lot

Pose P4 stands inside the frozen block on `carriageway_r5_west`
(`hk026:edge:R5`). The reticle hits a 0.140 m apron; hiding the apron reveals a
**building box at 0.000 m**, not road.

So inside the block the problem is not only a raised slab: a generated lot
occupies the street polygon the contract claims. No `parcel_id` resolves there
because the hit is outside every plot limit in the contract. Hiding the apron
first, as the plan asks, does not bring the lane back at this point — ownership
has to be fixed before depth.

P5 is the negative control for the same toggle: at a 12 m eye over chunk 5,1 the
plate hides the ground plate (`ground_plate / ground`, -0.050 m), not a road.
"Road appears" is therefore a measured result, not a rule.

## Frozen-pose notes

* The contract states `hlod_camera.yaw_deg = 60.7` with the note "looking
  east-south-east". The game yaw is 0 along `-Z`, positive west. A pose that
  actually looks east at `hk026:chunk:6,1` is yaw `-93.6°` (P0). P1/P2/P4/P5 keep
  the contract position family and 1.8 m eye height and record their own yaw and
  pitch, so the derivation is in the file instead of hidden in a number.
* P0 keeps the contract position, pitch and 70° FOV verbatim. Its reticle returns
  a chunk 5,1 building face at 1.80 m, so the contract pose does not look at the
  HLOD handoff; P1 is the same approach with the reticle on the plate.
* P2/P5 hit at z≈226 and x≈776, which are inside the slice's chunks but outside
  the block polygon (x 592–688, z 128–208), so the contract names no surface
  there. That is reported as `-`, not guessed.

## Gates (minimal only)

`cargo fmt --check`, `cargo check -p GTCSA --all-targets`, and
`cargo test -p GTCSA v027_overlay` (9 tests). No workspace suite, no gate_quick,
no gate_release. See `verify/verify-output.txt` in the shared bundle.

Not done here: any GPU or packaged-build pass (no adapter), Cloudflare deploy,
version bump, tag or publication. `city_chunks/mod.rs`, the renderer and the
shaders are untouched: this lane is the only writer of `main.rs` and adds one new
module.
