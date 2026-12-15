# Cyber Hong Kong: from massing model to inhabited street

Implementation brief for GTCSA, inspected at `b2d5f61` (v0.2.3). Scope: the authored HK playable core and its generated city extension. This is a proposal, not a report of shipped changes. The five supplied frames are the visual evidence; source and asset inspection is static, not an in-game diagnosis or benchmark. All budgets below are proposed gates, not measured results.

**v0.2.4 status: supporting art reference.** Execute the [integrated swarm plan](v0.2.4-implementation-plan.md), not a second work queue from this guide. Its D/H/I streams own layout, architecture/materials and PBR respectively. Existing positions, boundaries, bridge locations and camera coordinates below describe the baseline or composition ideas, not protected structure. Replan both sides of a boundary together; preserve gameplay roles and connectivity, not old poses or source hashes.

## 1. The art decision

**Build the street a Hong Kong resident could use at noon. Then decide what has changed by 2080.** Someone should be able to point to where a shop opens, a delivery stops, the rain drains, the tram passes and the residents go upstairs. Cyberpunk belongs in the retrofits: an electronic fare board bolted to old enamel posts; a clinic lightbox fed from patched conduit; a glass footbridge plugged into a stained concrete podium. Do not make every wall futuristic.

| Frame | What the eye actually reads | Decision for this game |
|---|---|---|
| Game 1: axial canyon, stairs, stacked bridges | Strong near/far layering, warm left/cool right, a good vanishing point and a recognizable multi-level route. The two sides repeat similar beats; the foreground road fills the bottom with little scale information. The distant buildings merge into a pale group. | Keep the bridges and view through them. Make one side a working tram/market edge, the other a recessed commercial arcade. Put a curb, rail groove, drain and worn crossing in the first few metres. Leave the central route visible. |
| Game 2: looking up past the cyan storefront | The bright vertical strips and warm panels identify a venue. The lower dark frontage, broad slab underside, patterned tower and pale background shaft give little evidence of entries, load-bearing structure or occupied floors. The slab *reads* unsupported; this frame cannot establish a missing model. | Put the camera back at walking height as a control. Give the overhang a visible landing, column line or transfer structure; detail the underside. Put a doorway, mullions and shallow interior behind the sign. Treat the background shaft as a silhouette problem before increasing texture resolution. |
| Target 1: wet daytime road | The road climbs away, broken reflections follow its surface, cars have a curb to pull up against, and people establish scale. Even the blank right wall contributes: its foot meets a walkable, glossy pavement. The distant city loses contrast while the foreground stays legible. | Translate the road section, slope cues, queue and drainage into the tram corridor/Mid-Levels transition. Use warm yellow signs as accents against quiet green-grey infrastructure. Do not copy the cars, ads or composition verbatim. |
| Target 2: tower and bridges in haze | One dark mass dominates. Its taper, visible underside and bridges establish scale against a quiet sky. The tiny warm sun works because most of the frame is muted. | Design one recognizable tower by silhouette and its connection to a podium. Frame it between existing structures; leave sky on one side. Do not fill every roof with antennae or hide a featureless tower in fog. |
| Target 3: night alley | Near-black cables interrupt the sky, successive doorways and signs occlude each other, warm shop interiors sit below cooler lights, and broken pools of reflected light lead down the lane. The unlit surfaces matter as much as the neon. | Use anchored cables, a narrow threshold, two or three distinct shop depths and a darker exit. Light an identifiable receiver under each major sign. Leave at least one uninterrupted dark facade. |

Both game shots say 18:00 and 0% precipitation. They are not evidence of a broken rain shader; nor is a rainy target a fair baseline for a dry frame. Review the same camera both ways. Also compare with HUD off and on: the current top bars and journal obscure skyline cues, but removing them is not an environment fix.

## 2. What actually builds the picture

Paths below are relative to the repository root. Line numbers anchor this revision; symbols are the more durable reference.

| Evidence | Consequence for the overhaul |
|---|---|
| `crates/GTCSA/src/main.rs:7486` calls `build_hk_cyberpunk_map`; `init_v023_city` at `:2355` also builds `HkCityMap`, expansion collision, then other city systems. `--map <path.glb>` is a separate import path. | Treat the authored blocks and surrounding procedural city as adjacent layers of the same experience, not two alternate monolithic GLBs. Improving either generator alone will leave a visible boundary. |
| `map_hk_cyberpunk.rs:1056,1242,1427,1548` builds megablocks, towers, shophouses and midrises. At `:4686` it adds the Des Voeux, Mid-Levels, Queen's Road/LKF and venue builders from `map_hk_v021.rs`, plus `map_hk_v022_gta_interiors.rs`. There are actual stairs, guardrails, glass and venues already. | Reuse routes and architectural landmarks. Overlay a frontage kit against tagged faces; replace specific facade bands or podiums instead of scattering a second city over the first. First identify which builder owns each visible surface with a debug colour/ID pass. |
| `map_hk_cyberpunk.rs:154` batches static geometry by 32 m cell, material and quantized tint; destructible buckets use 20 m cells and material kind. `load_gltf_prefab` (`:289`) recentres to bottom-middle, optionally scales by longest extent, imports multiple parts/materials, and can return `None`. | A new paint tint per bay or imported material per hinge can erase batching gains. Place building kits in metres with authored sockets; verify pivot conversion. Log missing hero assets by ID/path once; don't accept a silent blank wall. Keep existing destructible props out of merged permanent architecture. |
| `assets/maps/hk_downtown/building_lots.json` contains **60 chunks, 128 m each, 4 authored, 56 generated, 241 lots**. `tools/build_hk_chunks.py:263` uses a jittered lattice, weighted cardinal orientation, an occupied-rectangle check and a road raster tested at corners/centre. | Roads currently exclude lots; they do not necessarily orient shopfronts. Make the street edge a first-class input. Don't fix spacing by independently jittering each building or by only rotating visual meshes over unchanged collision. |
| `city_chunks/archetypes.rs::paint_high` has ten archetypes. The financial tower already has a split podium/setbacks/braces; the tong lau starts with a full-width shutter mass, upper box and arcade columns. `build_expansion_ground_mesh` uses large paving-atlas plates; `paint_hlod_context` supplies generic strips/posts. | The deficiency is not a lack of archetype names. Give close geometry actual openings, thresholds and side returns. Replace the visible near plate with streets following the graph. Keep a cheap foundation as a backstop. Bake far roads from the **same** graph. |
| `MeshBuilder::vertex` (`archetypes.rs:257`) assigns every vertex `[1,0,0,1]`. The PBR vertex path forms a bitangent by crossing the normal and tangent. `uv_point` (`:309`) wraps atlas coordinates at vertices. On a face spanning a multiple of 4 m, distinct vertices can have identical atlas coordinates along a dimension. | A world-X tangent is wrong for many faces; a scanned normal map cannot fix that. Corner wrapping is not per-pixel tiling. Fix both, and test with a directional normal tile and numbered checker before judging an art pack. Don't assume either caused a specific screenshot without the debug view. |
| `city_chunks/mod.rs:302,471` registers streamable facade materials, per-material LOD batches and an atlas HLOD. Base switches are **48/130 m**, despite comments elsewhere describing 220 m. `pad_hlod_budget` adds posts to reach a triangle floor. | Keep one far draw per generated chunk. Remove filler only alongside an intentional budget/test revision. Spend far triangles on skyline notches, roof forms and negative space. Use actual effective switches including preset bias when evaluating pops. |
| `assets/textures/hk_facades/facades_manifest.json` already declares 12 ambientCG CC0 families: two curtain walls, concrete, mosaics, shutter, terrazzo, brick, granite, asphalt and paving among them. It distinguishes sRGB albedo, +Y normals, scalar roughness and packed `rough.jpg` (AO/R/M), with 128 px low assets. | Don't commission another generic concrete library. First establish metre scale, UV orientation, low/high transitions, and missing *local* material identities: ceramic shop plinth, aluminium frame, patched asphalt, aged sign enamel. A file on disk (e.g. `emission.jpg`) does not prove a shader samples it. |
| `assets/shaders/pbr.wgsl:329-366,398-472` already darkens wet surfaces, changes roughness and normals, boosts wet point highlights, samples diffuse GI probes, approximates specular environment from the sky, derives emission from HDR tint times albedo, then applies distance fog. | No need to invent rain, PBR or bloom from scratch. The missing signals are **where** water collects, **what** is reflected besides sky and point lights, and which pixels emit. Integrate with existing weather, not a second global wetness slider. |
| `city_chunks/mod.rs:636-688` hashes the **source bytes** of five authored files and anchor coordinates. `expansion_colliders` uses simple envelopes. A modelled atrium is not automatically a walkable atrium. | Add a separate visual layer at the integration point for the trial. For necessary edits inside guarded files, require an intentional reviewed baseline migration plus an independent anchor/route/collision comparison. Never just refresh hashes to green. |

**Model audit.** Read the binary glTF JSON chunks, not just the filenames. Counts below are primitive index/vertex counts divided by three for triangle geometry; they are asset-level, not a measurement of scene draws. All four examples have `TEXCOORD_0` on every inspected primitive.

| Shipped GLB | Meshes / primitives / materials / embedded-image entries | Approx. triangles | Use decision |
|---|---:|---:|---|
| `assets/models/hk_cc0/Apartment_1_2.glb` | 8 / 31 / 25 / 27 | 70,992 | Candidate for baking selected windows, recesses and roof detail; not one instance per lot as shipped. |
| `assets/models/hk_cc0/Market_Day.glb` | 13 / 46 / 32 / 27 | 96,943 | Select a stall-sized component, normalize scale and bake a shared atlas. The whole scene is not a cheap street prop. |
| `assets/models/hk_cc0/Colony_Tower_Art.glb` | 1 / 13 / 13 / 13 | 21,382 | Silhouette/LOD donor after style and licence review. Try a simplified crown against the actual skyline. |
| `assets/vehicles/hk_taxi/hk_taxi.glb` | 4 / 16 / 21 / 2 | 484 | Excellent scale cue; evaluate material consolidation before adding traffic density. Low triangle count does not mean low submission cost. |

The three example environment GLB filenames above have no direct textual references in `crates/GTCSA/src`; do not attribute the screenshots to them. In contrast, the authored builder explicitly names car, motorcycle, truck, lamp, bin and bench GLBs around `map_hk_cyberpunk.rs:2136-2296`. Record **loaded and placed** counts separately from inventory. Inspect each chosen donor in neutral light, count node instances, check real bounds and UVs, and reject it if incompatible even when already bundled.

## 3. Prove three places before scaling

1. **Des Voeux market approach, wet day.** Use `cash_route_tram_stop_transfer` near `(-62, 0.20, -12)` and look toward `cash_route_market_curve` at `(-50, 0.10, -14.8)`. Build roughly 40 m of continuous frontage. In the first 5 m: worn rail groove, curb nose, drain with a silt edge. At 5-30 m: three connected tenancies, a shelter/queue, one vehicle at plausible scale, a pedestrian refuge. Further away: layered bridge and misted skyline. Don't block the transfer point. Rain should make the street more legible, not turn it into chrome.
2. **Mid-Levels/financial podium, overcast dusk.** Choose an existing legal approach beneath a bridge. Foreground: dark soffit ribs, expansion joint, downpipe and one inspection light. Midground: two clear supports and a service landing. Background: tapered, asymmetrically notched landmark with a quiet facade. A bridge must terminate in a door or concourse, not pass into window glass. Keep the lower silhouette readable with neon disabled.
3. **Queen's Road/LKF service lane, night.** Pick a short route beside an existing venue. Change the facade in depth: pharmacy window, tea counter, closed shutter, stair entrance. Place two cross-lane cable bundles with different sag, three sign sizes mounted at different heights and one lit interior beyond the first row. Use warm white near doors, one cyan accent and one distant magenta identifier. Walking five metres sideways should uncover another layer, not expose flat scenery.

**Transfer test:** extend the market kit along one *generated* block just beyond the authored boundary, then to a non-adjacent generated lot of a different archetype. The first tests joints and levels; the second tests whether the rules generalize without producing a clone. No citywide regeneration until both pass. Footpaths, playable cover, camera clearance and emergency/vehicle routes take precedence over a pretty still.

## 4. Build sequence and technical recipes

### A. Baseline and fixed cameras (first merge)

- Save camera position, yaw/pitch, lens/aspect, character visibility, weather/wetness, hour, exposure, simulation tick/seed, tier and revision in a small shot manifest. Freeze traffic for stills, unfreeze for walk-throughs. Warm texture residency before capture; record separately a cold pass for hitch analysis. Aim the three shots from a pedestrian/normal player perspective; add one low-angle shot matching the user's second screenshot.
- Existing CLI supports `--screenshot`, `--cam-pos`, `--cam-yaw`, `--cam-pitch`, `--weather`, `--tod`, `--quality`, `--no-hud`, `--stats`. Example starting pose (radians; scout and lock the final unobstructed pose). Run from the repository or packaged asset root; `%TEMP%` output keeps reviews out of the shipping bundle:

```powershell
$shot = Join-Path $env:TEMP 'gtcsa-market-baseline.png'
.\target\release\GTCSA.exe --gta --quality performance --weather rain --tod 13 --cam-pos "-62,1.8,-12" --cam-yaw -1.34 --cam-pitch 0 --screenshot-size 1400x900 --no-hud --stats --screenshot "$shot"
```

- Add opt-in diagnostic views: lot/builder ID, LOD, low/high texture residency, UV checker, tangents, roughness, emission only, puddle mask, collision overlay. These are **new work**, not existing flags. Save baseline screenshots and profiler data outside release assets. Render dry clay and unlit albedo controls: a facade that only works in bloom fails art review.

### B. Street section and frontage ownership

Use the existing metamap road centrelines as shared input. Sample a polyline by arc length; derive tangent, left/right normal, lanes/rails, curb, walk and frontage offsets. At a junction trim and join ribbons rather than overlap coplanar quads. Use metre-based UVs (`u = accumulated distance / repeat_m`); carry distance across chunk boundaries. Assign seam vertices from stable segment IDs, then clip into local chunk coordinates. Preserve authored tram/road elevations at the hero boundary. Reserve stops, driveways and crossings before allocating shop bays.

Start with proposed dimensions, checked against existing player, taxi and tram: shop bay 2.8-4.5 m, door 0.9-1.2 m wide and roughly 2.1 m high, curb rise 0.10-0.15 m with dropped crossings, continuous footpath at least 1.8 m where the current route permits. Dimensions are game targets, not survey claims. Plan-view first; only add actual road gradients once wheel contact, stair/ramp transitions, anchors and AI ground queries all agree. Fake perceived grade initially with stepped shop floors, terraces and receding rooflines where world collision must stay flat.

```rust
// Proposed pure layout helper; x/z stored in Vec2. side is +1 or -1.
fn street_point(a: Vec2, b: Vec2, along_m: f32, offset_m: f32, side: f32)
    -> Option<(Vec2, Vec2)> {
    let d = b - a;
    if d.length_squared() < 1e-6 { return None; }
    let t = d.normalize();
    let n = Vec2::new(-t.y, t.x) * side;
    Some((a + t * along_m.clamp(0.0, d.length()) + n * offset_m, -n))
    // point on frontage, outward-facing direction back toward street
}
```

For generated lots, first keep centres, footprints and collision; choose the existing face with best street visibility, not a random front. Next introduce a versioned optional `front_edge`/`frontage_segment_id` and corner-return rule in `tools/build_hk_chunks.py` and the Rust reader together. For newly rotated or irregular parcels, test swept road-corridor/polygon intersections, adjacent-chunk seams and full oriented footprints, not just centre/corners. Update minimap lot bounds and collision from the same transform. Keep the committed deterministic seed and stable lot IDs; mark authored exclusions explicitly. No network request or geometry authoring tool should run at game startup.

### C. Architecture kit: build openings, not decorated walls

| Kit | LOD0 geometry worth modelling | What to bake or omit |
|---|---|---|
| Tong lau / arcade | Continuous parapet with stepped heights, party walls, tiled pilasters, recessed shop openings, shallow balconies and end return; shared core with different tenant widths | Grille bars, tile grout, awning seams in trim normal. Do not spend a draw per tile or balcony rail. |
| Financial / institutional | Split podium, chamfered corner, recessed lobby/column line, transfer beam, deep bridge socket, one angled shoulder or mechanical void | Far curtain wall, sunshades and mechanical louvers into a baked elevation; retain the void at every visible LOD. |
| Mixed residential | Air wells, asymmetric balcony stacks, external AC ledges, service riser and rooftop tanks near actual pipes | Far windows in occupancy atlas, medium AC banks in relief normal. No independently random glowing window per frame. |
| Service / waterfront | Loading aperture with return walls, rolling shutter housing, vent stack, retaining wall cap and access steps | Oil stains and repairs as masks; barriers only where the road layout justifies them. |

**Starter kit order:** one corner/endcap, three shop bays (open/half/closed), one entrance/stair, two upper-storey bays, one balcony, one AC/drain assembly, one sign bracket, one canopy, one pier/soffit connection. Finish this small kit before building 50 props. Near doors should have side reveals and a visible floor. Use inexpensive opaque interior cards/boxes 1-3 m behind glazing, with a jamb and an unlit side wall. Avoid stacks of transparent panes. Make real walkable interiors only at intended playable venues; never show a traversable passage over a solid envelope collider.

```text
Proposed shared generator recipe (illustrative pseudocode, not existing APIs):
front = resolve_front_face(lot, street_edges)
for bay in subdivide_exact(front.length, desired_width, preserve_corner_pier=true):
    id = stable_hash(world_seed, lot.id, front.id, bay.index)
    kind = tenant_schedule.pick(id, neighbors, district)   # no adjacent cloned sign
    emit_shell_with_opening(bay.frame, kind.opening)        # omit the covered wall face
    emit_reveal_and_backwall(bay.frame, kind.depth)
    emit_sockets(bay.frame, ["fascia", "meter", "canopy", "downpipe"])
    emit_dressing_from_sockets(id, occupancy, clearance)
finish_corner_returns_and_roofline(lot)
```

The authored adapter supplies explicit edge/sockets; the expansion adapter computes them from `LotSpec` and road edges. Shared output should be CPU meshes grouped by cell/material and a sparse socket list. No dependency from the engine renderer onto game district names. Prefer stable finite variation palettes to unique tint/material IDs. Generate LOD1 intentionally: remove interior boxes and cable strands, bake recesses, keep corner returns, canopy profile and bridge pier. LOD2 retains only block silhouette and a purpose-baked elevation, not a shrunk tile of concrete.

### D. Materials and sourcing pipeline

1. **Reuse:** stage the existing twelve packs on a 1 m calibration wall/floor beside the actual camera. Compare 0.5, 3 and 15 m, both flat and grazing light. Verify roughness channel G, AO R, metal B; no gamma on data, no DirectX normal inversion on a +Y normal. Treat bare glass and painted metal as dielectrics where appropriate; don't turn glass metallic merely to make it shiny.
2. **Acquire:** search [ambientCG](https://ambientcg.com/) and [Poly Haven](https://polyhaven.com/textures) for missing measured surface families or a reference HDRI. Look for fine asphalt patch, darkened grout, porcelain mosaic, cast concrete soffit, painted galvanised sheet. Require the **individual asset page**, licence, upstream ID, fetch date, SHA-256, physical tile extent, normal convention and permitted redistribution. The existing manifest already links e.g. [Facade005](https://ambientcg.com/view?id=Facade005); compare before importing. Prefer CC0. CC-BY only with reviewed attribution in the shipped credits. No NC/ND/editorial-only, game rips, map-service street imagery, or assumed licences based on a website name. Keep existing OSM attribution in `assets/maps/hk_downtown/ATTRIBUTION.md` and review derived-data obligations separately.
3. **Capture locally where distinctive:** with permission photograph a shutter, tiled plinth, drain or patched pavement square-on under overcast light; include scale/grey reference. Rectify perspective, remove lighting gradients, de-identify signs/faces/plates, tile and test under rotating light. Photogrammetry is worth it for one irregular hero prop (e.g. pavement utility cover), not a whole explorable street: reconstruct offline, retopologize, bake to a low mesh, use a simple collider. Skip it if permissions or photo coverage are inadequate.
4. **Generate:** use seeded Python/Pillow or portable Blender offline for metric trim sheets, bevelled kits, grime masks, original fictional bilingual signs and HLOD elevations. Design Traditional Chinese first with a local reader; use licensed glyphs with Traditional HK coverage and verify forms, then add secondary English lettering. Bake sign text once, not a runtime text draw for every shop. A generated pattern should encode a process: rusty drips below bolts, water marks below condensers, cleaner bands under the canopy, wheel spray at the base. Don't overlay the same noise on every channel.
5. **Bake and package:** large source scans and Blender files stay in an art-source cache; ship only vetted derived assets plus manifests/credits. Near default: shared 1K surfaces and 1-2K trims; allow one 2K hero sheet when screen coverage warrants it. Produce 128 px resident companions compatible with `from_dir_streaming`. Use padded, dilated atlas islands and test the lowest mips for bleed. Dedupe by content hash. High-res JPEG file size is **not** GPU residency; measure decoded formats, mips and transient uploads. Don't introduce mandatory BC compression without a portable format fallback.

```python
# Offline packing example. Inputs are scalar, linear maps already aligned to
# the same physical tile. Write a lossless master; derive runtime naming/size.
from PIL import Image
def pack_arm(rough, ao=None, metal=None):
    r = rough.convert("L")
    def channel(src, default):
        if src is None:
            return Image.new("L", r.size, default)
        if src.size != r.size:
            raise ValueError("align UVs and dimensions before packing")
        return src.convert("L")
    return Image.merge("RGB", (channel(ao, 255), r, channel(metal, 0)))
```

**UV/tangent fix before sign-off:** split vertices at UV seams/hard edges; calculate tangent from triangle position and UV gradients, project it off the vertex normal and derive handedness from the bitangent. Handle zero-area UVs with an orthogonal fallback and report their count. Test a rotated lot and both signs of X/Z, not just a front plane. For near tiling use continuous metre UVs with repeat sampling; for far art bake the whole elevation into a padded tile and map face corners to its inset rectangle. Do not `fract` endpoints and interpolate the results. Test 4, 8 and 16 m faces explicitly. Keep existing ARM alpha semantics: the PBR path can read it for height; do not silently store rain or emission there.

### E. Water, light and atmosphere

- Author one low-frequency drainage/exposure mask per road ribbon or material patch. Put connected pools along a low gutter, interrupted by repairs, worn paint, rail channels and drains. Under an awning leave a dry apron with a narrow drip line. Vertical walls get streaks, not horizontal puddles. Surface response should ramp with rain and recede afterward; keep dry-day roughness intact.
- For Performance, start with existing local lights and a **baked local environment** (small prefiltered district probe or directionally sampled street card) blended with the existing sky. Assign it by region, no real-time scene recapture. Nearby yellow shelter should produce a restrained yellow reflection at grazing angles while dry coping remains diffuse. Never bake a recognizable car into a reflection that persists after it drives away. Only prototype half-resolution, masked SSR on Standard/Ultra after the cheaper path passes; provide off-screen fallback, confidence fade and a moving-camera test. No required ray tracing, planar re-render or SSR on Intel.
- Emission needs separation from diffuse: mask the lettering, not the whole panel, keep the sign housing dirty/dark. Design a backwards-compatible optional packed mask/atlas with a neutral default, account for binding limits and residency in both texture tiers. Reuse a bounded pool of spill lights near important receivers; distant signs can be emissive only. Avoid multiplying the number of per-fragment point lights: the current shader loops over the submitted list. Bake soft contact darkening under fixed cornices for Performance, not black lighting in every albedo.
- Tune exposure and fog using a grey card, white sign and dark doorway in the same frame; hold exposure fixed during comparisons. Maintain edge contrast on foreground silhouettes, decrease contrast in two successive distance bands. Target 2 needs a readable dark tower, not thicker uniform haze. Review neutral daylight before grading night. Keep HUD, menu, optics and non-HK scenes out of district colour grading; avoid neon clipping into illegible white rectangles.

```wgsl
// Proposed replacement for the upward wetness weight, not a second wet pass.
// Inputs are authored/derived masks in [0,1]; normal_up is geometric normal.y.
fn pool_weight(rain: f32, normal_up: f32, basin: f32, cover: f32) -> f32 {
    return clamp(rain, 0.0, 1.0) * smoothstep(0.72, 0.98, normal_up)
         * smoothstep(0.35, 0.80, basin) * (1.0 - clamp(cover, 0.0, 1.0));
}
// Mix base roughness toward a wet-film value by this weight. Keep dielectric
// Fresnel; wet asphalt is not metal. Apply ripples only to exposed pool pixels.
```

### F. Lived-in street without prop spam

Place **relationships**, not loose objects: AC unit + bracket + downpipe + stained termination; market crate + delivery threshold + handcart recess; shelter + timetable + queue + worn standing patch. Project feet/wheels to the actual support surface. Give a cable two owned anchors at compatible heights; generate sag offline/at build, group by cell and remove thin strands at distance before they shimmer. Set a clear pedestrian/car envelope; reject hanging props across tram wires or doors. Dress rear walls as rear walls, not another storefront.

Reuse existing traffic, vehicles and pedestrian/venue systems where present. A slow taxi passing behind a shelter, a figure waiting under an awning, a shutter partly closed after hours and staggered shop occupancy tell more than twenty idle clones. Seed occupancy per tenant/time band and change it slowly. No new networked NPC population for the first milestone. Prefer small pooled effects (condensate drips, steam only at a vent) and existing audio hooks for localized tram rumble, rain under cover and shop hum; audio is secondary and must not mask gameplay cues. Evaluate in motion with audio muted as well.

## 5. Swarm work orders and merge gates

Each owner returns exact files, deterministic regeneration steps, licence rows for new inputs, before/after crops at identical poses, cost delta, and a fallback. Suggested new module names below are not claims that these files already exist. One integrator owns shared Rust/WGSL layouts and schema version changes.

| Order / owner | Owns; deliverable | Dependency / acceptance |
|---|---|---|
| 0. Capture + integration | Shot manifest, baseline route, counters/debug switches, feature gate `city_art_v2` (proposed), comparison sheet. Capture at 1400x900 Performance plus native Standard reference. | First. Keep v1 selectable without losing save data. Record adapter, render size and settings, not just FPS. |
| 1A. Materials / technical art | Asset manifests, calibration kit, low/high textures, HLOD bake recipe. Work in `tools/` and a separate asset namespace. | In parallel with 1B/1C. Neutral-light rotation passes, no double AO, no unlicensed source, no fallback or obvious mip colour jump. |
| 1B. Roads / geography | Optional frontage metadata and pure road-ribbon builder consuming existing centrelines. Own Python generator and Rust lot reader together. | Preserve old schema reader or migrate atomically. One hero seam and one generated curved street have continuous curbs, UVs, traffic clearance and collision alignment. |
| 1C. Kit modeller | Portable Blender or deterministic mesh pipeline; starter kit, sockets, bounds, LODs and contact sheet. No edits to main map while iterating. | Door/taxi/character scale check, watertight visible returns, correct normals/pivots, no unique material per variant. |
| 2A. Hero environment | New visual dressing module plus minimal registration; build three photo routes using shared kit. Own anchor exclusion mask. | 1A/C + 1B street frame. First approve 40 m market slice; preserve stairs, raid/GTA routing, entries and destructible identity. Then build tower and alley. |
| 2B. Expansion | `city_chunks/archetypes.rs` and HLOD construction; implement face selection, UV/tangents, near/mid/far variants and same street surface as near layer. | Follows layout contract. Pass on one adjacent and one unrelated lot before batch regen. Check near/far discontinuity by traversing both directions. |
| 2C. Renderer | `pbr.wgsl`, material loader, quality settings and validation; wet mask plus optional emission/probe path in separate commits. | Can prototype on calibration kit. No change to legacy materials when new masks absent. Intel tier passes without expensive reflections. |
| 3. Integration / performance | Combine the slice, audit ownership, validate captures, CPU/GPU budgets, asset packaging and legacy gameplay. | Integrate one change at a time. Keep partial wins if shaders fail budget. Only after art and performance sign-off propagate district profiles to all eligible chunks. |

Do not assign two agents to independently rewrite `map_hk_cyberpunk.rs` or the shader binding layout. Freeze lot units/origin, enum/tile order, coordinate handedness, metre scale, socket orientation and deterministic IDs in a short shared fixture first. Author the kit against that fixture while the integration owner handles adapters.

## 6. Performance and definition of done

Current **Performance** in `crates/engine_render/src/quality.rs`: 0.75 scene scale, 2 x 1024 single-tap shadow cascades, GTAO off, 3 bloom mips, 12 volumetric steps, LOD bias 0.70, high-resolution texture radius 55 m. Standard/Ultra are separate tiers. Preserve these baseline conditions during comparisons. Do not design the city around GTAO or high-frequency details that disappear at this resolution.

| Gate | How to judge |
|---|---|
| Performance | Proposed release target: median frame time <=33.3 ms (30 FPS) on the user's Intel machine at 1400x900 output/Performance; p95 <=42 ms on a warmed 60 s walk. Run a baseline and three identical uncapped or consistently capped passes, same present mode. Until the absolute target is met, reject a slice that worsens warmed p95 by >5%; showing no regression from a slow baseline is **not** proof of 30 FPS. Log startup, cold streaming spikes and warm times separately. |
| Content budget | Trial limit per visible hero street: <=20 extra opaque material batches after merging, <=60k additional visible LOD0 triangles, <=32 MiB additional resident textures on Performance. Starting allocations, not engine limits. Count shadow submissions and alpha overdraw separately. Keep generated far field one atlas draw/chunk and <=1,500 triangles/chunk; replace any minimum-triangle test deliberately, not by padding invisible posts. |
| Measurement | Record CPU frame preparation, GPU time by pass where timestamp queries are supported, frame p50/p95/p99, draws, visible triangles, residency/promotions, stalls, adapter/backend and resolution. Add missing counters; do not invent GPU time from FPS. If CPU-bound, reduce submissions and per-frame rebuilding first; if GPU-bound, isolate shadows, transparency, lights, fragment bandwidth and resolution one at a time. |
| Art | At normal play size, without HUD or neon, identify street use, entrance, upper-floor use and a landmark. In rain distinguish dry shelter, wet wheel track and pooled gutter. At night signs have legible glyphs and a mounting method. No floating props, roads through storefronts, dark solid hole posing as an entrance, z-fighting, same shop three times in sequence or atlas bleed. Check silhouettes at thumbnail size, then inspect full-frame crops. |
| Motion / gameplay | Walk, drive and look back across one hero/generated seam in both directions. Verify curb ramps, stairs, tram stop, camera sweep, venue interactions, minimap alignment and mission-waypoint reachability at the revised locations. Check day/night and quiet/active traffic. No temporal sparkle on rails/cables, simultaneous whole-block pop or street disappearing at HLOD. Review with full HUD once. |
| Reproducibility | Same input + seed gives same output; road edges agree on adjacent chunks; all sign/kit sockets have stable IDs and valid support; projected footprints clear reserved paths. Unit tests for metre UVs, tangent orthogonality/handedness, atlas gutters, legacy lot parsing, no NaNs on zero-length roads. Validate shaders/GLBs, run workspace tests during implementation, then package and smoke-test with the bundled assets root. Keep source credits and licences in the package. |

**Decision rule:** if the wet market looks convincing only on Ultra, keep the geometry, curb, signs and occupancy work; disable experimental SSR and revisit materials on Performance. If the two trial blocks still look like boxes in a dry clay render, stop buying textures and revise the sections, frontage depth and silhouette. If the slice passes, expand by district, not by globally multiplying prop density. The deliverable is a city that still makes sense with the lights off.
