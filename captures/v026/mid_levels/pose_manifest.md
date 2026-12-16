# D5 Mid-Levels — pose manifest (W3, engine-skipped)

All poses are proposals. This sandbox has no `/dev/dri`, no `vulkaninfo` and no
GPU/Vulkan surface, so **no frame was rendered**. Reproduction command template:

```bash
cargo run --release -p GTCSA -- --quality performance --no-hud \
  --cam-pos X,Y,Z --cam-yaw YAW --cam-pitch PITCH --screenshot <out>.png
```

| id | purpose | camera XYZ | yaw rad | pitch rad | fov | engine |
|---|---|---|---:|---:|---:|---|
| `reference` | matching pose for `targetlook4.tiff` | 370.0, 1.8, 292.0 | -0.8960 | 0.5300 | 70.0 | skipped |
| `backlit_low_angle` | D5 required backlit low-angle view | 370.0, 1.8, 292.0 | -0.8960 | 0.5300 | 70.0 | skipped |
| `reverse_service` | unflattering reverse/service view | 184.0, 1.8, 296.0 | 3.1416 | 0.0500 | 70.0 | skipped |
| `camera_height_walkthrough` | camera-height walk from P3 landing to the crown | 32.0, 7.7, 340.0 | 1.5708 | 0.0000 | 70.0 | skipped |
| `signs_on` | sign emission on at the backlit pose | 370.0, 1.8, 292.0 | -0.8960 | 0.5300 | 70.0 | skipped |
| `signs_off` | same pose with sign emission off | 370.0, 1.8, 292.0 | -0.8960 | 0.5300 | 70.0 | skipped |

Sign-on/sign-off is the same backlit pose. `main.rs` has no sign-emission
switch, so the pair is a W4/W3 request and is explicitly environment-skipped.

The sign-off pair is **not** a claim that the two images exist.
