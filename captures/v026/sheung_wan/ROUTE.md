# Sheung Wan (D1) route replay — market, gallery, return

Route id `d1_gallery_route`, walk, 11 stations, 205.8 m. Data: `district.json#route` and `route_capture.json`; vector replay: `overlay.svg`, `route_capture.svg`, `route_capture.png`, `detailed_plan.svg`.

| station | XZ (m) | station m | level m | leg | camera pos | yaw rad | pitch rad |
|---|---|---|---:|---:|---|---:|---:|
| S0 tram frontage / P2 end | [-218, -43] | 0.0 | 0.1 | start | [-218, 1.9, -43] | 0.7157 | 0.00 |
| S1 market court entry | [-238, -66] | 30.5 | 0.1 | walk | [-238, 1.9, -66] | 0.4636 | 0.00 |
| S2 6 m aisle | [-248, -86] | 52.9 | 0.1 | walk | [-248, 1.9, -86] | 0.7854 | 0.00 |
| S3 north bay / inside-corner shops | [-256, -94] | 64.2 | 0.1 | walk | [-256, 1.9, -94] | 0.9724 | 0.00 |
| S4 P2 west landing | [-278, -109] | 90.8 | 0.1 | walk | [-278, 1.9, -109] | 0.2187 | 0.00 |
| S5 gallery stair foot | [-280, -118] | 100.0 | 0.1 | walk | [-280, 1.9, -118] | -2.3276 | 0.00 |
| S6 gallery stair top | [-262, -101] | 124.8 | 6.0 | stair | [-262, 7.8, -101] | -2.8023 | -0.30 |
| S7 viewing gallery (aisle view) | [-256, -84] | 142.8 | 6.0 | walk | [-256, 7.8, -84] | -2.8633 | -0.42 |
| S8 gallery return landing | [-252, -70] | 157.4 | 6.0 | walk | [-252, 7.8, -70] | -1.5708 | -0.30 |
| S9 return stair foot / court | [-236, -70] | 173.4 | 0.1 | stair | [-236, 1.9, -70] | -2.5536 | 0.00 |
| S10 P2 end / tram frontage | [-218, -43] | 205.8 | 0.1 | walk | [-218, 1.9, -43] | 0.5880 | 0.00 |

## Levels

- Stair up: S5 → S6, run 24.76 m, rise 5.90 m, 23.83 %, 2.4 m clear.
- Stair down: S8 → S9, run 16.00 m, rise −5.90 m, 36.88 %, 2.4 m clear.
- Gallery deck top +6.00 m, thickness 0.65 m, soffit +5.35 m.
- Street datum 0.1 m on R2, R4 and P2 throughout; no other level change is playable.

## Overhead-layer proof (from S7)

`detail.aisle.layers`:

| order | layer | height | clear below | plan span |
|---:|---|---:|---:|---|
| 1 | stall awning | 3.00 m | 2.90 m | stall edges, 0.6 m back from the aisle |
| 2 | lantern string | 4.50 m | 4.40 m | 6 m aisle on a 7 m beat |
| 3 | gallery soffit | 5.35 m | 5.25 m | west 12 m strip only |

The vector sight line from the gallery eye `[-256, 7.8, -84]` to the aisle floor `[-238, 0.1, -72]` keeps the 6 m slot between the gallery east edge (x = −250) and the awning line; all three layers are in frame. This is a vector check, not a rendered frame.

## Replay status

- Outbound: tram frontage → court → 6 m aisle → north inside-corner shops → P2 west landing.
- Ascent: 24.76 m stair to the +6 m gallery; S7 is the high-angle station.
- Return another way: gallery north landing → 16 m stair into the court (S9) → P2 end (S10), not back through the west landing.
- No public path or aisle is narrowed: P2 stays 3.6 m, the aisle 6.0 m, the delivery alley 8.0 m.
- Engine replay is environment-skipped on this host; every station pose can be re-shot with the `--cam-pos/--cam-yaw/--cam-pitch` values above.
