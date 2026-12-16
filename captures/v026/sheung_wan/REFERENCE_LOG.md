# Sheung Wan (D1) reference log — detailing kickoff and handoff

Protocol: `roadmaps/v0.2.6-implementation-plan.md` line 24/26. Images opened at detailing kickoff and again before handoff on 2026-12-17. `targetlook/targetlook1.tiff` is the district look; `target_look/city_plan.png` is mood only and was not traced, digitised or redistributed.

| stage | filename | sha256 | visible fact | inference | resulting design / test | matching in-engine pose |
|---|---|---|---|---|---|---|
| kickoff | `target_look/targetlook1.tiff` | `dd2b765c…34424` | Stall roofs are patchwork tarpaulins at two tilts; lantern strings cross at more than one height; the clearest floor slot runs diagonally between bays, not down the frame centre. | Overhead layers must be staggered in plan; if awning, lanterns and gallery soffit share one line, the aisle disappears from above. | Offset the 3.0 m awning, 4.5 m lantern string and 5.35 m gallery soffit by at least 1.5 m in plan; test a 6 m × 20 m aisle slot from the +6 m gallery eye. | `--cam-pos -256,7.8,-84 --cam-yaw -2.8633 --cam-pitch -0.42` |
| handoff | `target_look/targetlook1.tiff` | `dd2b765c…34424` | A central mast and cable bundle converge above the aisle; the upper gallery edge on both sides stays lower than the lantern field; wet paving is the brightest large surface. | Keep the gallery edge below the lantern strings and let paving carry the light, or the market reads as a sign wall rather than a floor. | Gallery top fixed at 6.0 m with a 5.35 m soffit; lanterns at 4.5 m stay visually below the gallery rail in the high-angle frame; no new shader. | `--cam-pos -260,7.8,-70 --cam-yaw -2.72 --cam-pitch -0.36` |
| mood check | `target_look/city_plan.png` | `f95c4e7e…c9b57` | Block grain is fine and irregular inside a coarse arterial ring; central blocks are smaller and more varied than edge blocks. | A market district needs two parcel scales and wedge plans at the ring, not a repeated rectangle. | Keep two bay scales (576 m², 1 344 m²) plus five-sided wedges at the R1/R3 bends; the SVG remains the only layout authority. | `--cam-pos -244,1.8,-70 --cam-yaw -1.57 --cam-pitch 0` |

Exact commands for the five precision captures are in [poses.json](poses.json). Every engine-rendered pose is **environment-skipped** on this host: there is no `/dev/dri` and no Vulkan surface. The SVGs and PNGs in this directory are CPU vector greybox, not engine frames.

| file | status | note |
|---|---|---|
| `01_high_angle_market.png` | environment-skipped | gallery pose; no GPU |
| `02_street_eye_level.png` | environment-skipped | pedestrian eye height |
| `03_street_reverse.png` | environment-skipped | reverse of 02 |
| `04_signs_on.png` | environment-skipped | signs on |
| `05_sign_emission_off.png` | environment-skipped | emission channel isolated via `--debug-view emission`; no sign-emission disable switch exists at 5d4e42f |
| `06_gallery_north.png` | environment-skipped | gallery deck/rail/soffit |
