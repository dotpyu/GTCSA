# D5 Mid-Levels — environment-skipped list

No engine frame was rendered in this sandbox: there is no `/dev/dri`, no
`vulkaninfo` and no GPU/Vulkan surface. The following are **declared, not executed**:

1. Podium playable proof: enter from uphill at (184, 6.0, 368), exit at the lower
   loading door (184, 0.1, 296) — same XZ face, different elevation.
2. Long return drive on the A-lane: 6.0 → 0.1 m down the 72 m / 8.19 % ramp,
   660 m flat, then back up; wheel contact / no grounding is not measured.
3. Circular landmark reappearance from station D4 `(372, 7.7, 291)`.
4. L-border transition walk/drive (leg A and leg C only; leg B has no route).
5. Backlit low-angle, reverse/service and camera-height captures.
6. Sign-on / sign-off A/B: `main.rs` has no sign-emission toggle; the request goes
   to W4/W3 and no image pair is claimed.
7. Five baseline metrics are fixture measurements; the “after” column is the
   proposal, not a measured build.

Reproduce on a GPU host with the `--cam-pos/--cam-yaw/--cam-pitch` lines in
`pose_manifest.md` and `route_replay.md`; `--screenshot` writes the image.
