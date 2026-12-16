# D5 Mid-Levels — reference log (kickoff and handoff)

Lane: Wave 3, D5 `mid_levels`, branch `v026/w3-d5-mid-levels`.
Base: `v026/w2-integration` = `5d4e42f47e202809594ef758c18589cfd44e5682`
(prerequisite `a900c85958b2ef8c0aa9458e611906b5a135334c` fetched from
`origin/trae/v026-wave1`).

Both images were opened at **kickoff** and re-opened at **handoff**. The plan
(Section 0, reference protocol, line 24) requires filename, SHA-256, one visible
fact, one inference, the resulting design/test and a matching in-engine pose.
No image bytes are copied, traced, digitised, used as a base map or redistributed.

| field | `target_look/targetlook4.tiff` | `target_look/city_plan.png` |
|---|---|---|
| stage | kickoff + handoff | kickoff + handoff |
| sha256 | `08f4a5f1d62830c0bb9c6ed0d0248bb8f6d34b535f33337fbc2bd2b2f9e3c06d` | `f95c4e7e9c250d3090df66a874acf955461b0f19cf981312a4da9a34b02c9b57` |
| role | D5 district look (massing and light) | mood reference only; blocked third-party Night City plan |
| visible fact | A diagonal overhead guideway crosses from upper left; a round crown/billboard closes the right side; fans and cables hang against a low sun in the gap between towers. | A dark basemap carries a few emphasised yellow through-routes over a much denser pale local network, with an enclosed central basin and limited crossings. |
| inference | The round crown terminating the diagonal is the district landmark; the lower street under the guideway reads as a service level beneath the terrace, not as one tall wall. | Readability comes from a small number of legible through-routes and one landmark edge, not from drawing every street. |
| resulting design / test | Crescent crown at the east end of the upper terrace walk; a 0.1 m service lane 5.9 m below the 6.0 m terrace; uphill entrance, different-elevation exit, 72 m return grade, reverse low-angle view from the lower lane. | No D5 coordinate, boundary, port or grade comes from this image; the test is that the upper walk and the A-lane return grade stay legible at thumbnail scale in the derived SVG. |
| matching pose | pos `(370.0, 1.8, 292.0)`, yaw `-0.896`, pitch `0.53`, fov 70° | pos `(32.0, 7.7, 340.0)`, yaw `1.5708`, pitch `0.0`, fov 70° |

The layout authority is `roadmaps/v0.2.6-city-framework-b.svg`
(sha256 `026bd17d6b58a739eaace9dc0135c10682c9e9f9c6117f8e9f325a8489b3e80b`):
its D5 envelope is `M-384 256H384V384H896V512H-384Z`, and its through routes
are R4/R5/P3. The greybox overlay in `overlay_detail.svg` is derived from
`spines.json`, `ports.json` and `district.json`, not from either image.

## What changed after the handoff re-open

- The low sun and the crown silhouette kept the backlit low-angle pose as the
  primary D5 view, but the reverse/service view was moved down to the 0.1 m
  loading lane so the stepped base is visible instead of only the crown.
- The city-plan image was re-checked only for hierarchy: it is why this
  submission keeps one upper walk and one return grade rather than adding
  parallel lanes, and why leg B stays a closed step rather than a drawn street.

## Engine limitation

No `/dev/dri`, no `vulkaninfo`, no GPU/Vulkan surface. Every pose above is
unshot; the matching `--cam-pos/--cam-yaw/--cam-pitch` command is recorded in
`pose_manifest.md`. This is an environment skip, not a visual result.
