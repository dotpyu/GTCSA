# D5 Mid-Levels — route replay and elevation transitions

## Walk route (`d5_greybox_route`, mixed)

| # | XZ | station m | level m | leg | camera |
|---|---|---:|---:|---|---|
| S0 | [32,224] | 0.0 | 0.10 | `start` | `--cam-pos 32,1.8,224 --cam-yaw -0.3029 --cam-pitch 0` |
| S1 | [22,256] | 33.5 | 1.95 | `walk:R3_approach` | `--cam-pos 22,3.65,256 --cam-yaw -0.7168 --cam-pitch 0` |
| S2 | [-39,326] | 126.3 | 6.00 | `stair:P3` | `--cam-pos -39,7.7,326 --cam-yaw 1.5708 --cam-pitch 0` |
| S3 | [144,326] | 309.3 | 6.00 | `walk:terrace_walk` | `--cam-pos 144,7.7,326 --cam-yaw 0.7610 --cam-pitch 0` |
| S4 | [184,368] | 367.3 | 6.00 | `walk:terrace_walk` | `--cam-pos 184,7.7,368 --cam-yaw 3.1416 --cam-pitch 0` |
| S5 | [184,296] | 439.3 | 0.10 | `road:sunken_loading_lane` | `--cam-pos 184,1.8,296 --cam-yaw -1.4711 --cam-pitch 0` |
| S6 | [144,300] | 479.5 | 0.10 | `walk` | `--cam-pos 144,1.8,300 --cam-yaw -1.5110 --cam-pitch 0` |
| S7 | [-190,320] | 814.1 | 6.00 | `walk` | `--cam-pos -190,7.7,320 --cam-yaw -1.5708 --cam-pitch 0` |
| S8 | [-280,320] | 904.1 | 6.00 | `walk` | `--cam-pos -280,7.7,320 --cam-yaw -1.5708 --cam-pitch 0` |

Elevation transitions: **0.10 → 1.95 → 6.00 m** on P3 (stair), then
**6.00 → 0.10 m** on the sunken service lane (72 m at 8.19 %). Player walks the
podium uphill entrance (184, 6.0, 368) and exits at the lower loading door
(184, 0.1, 296); the two doors are 5.9 m apart vertically.

## Drive replay (`d5_service_return_drive`)

| # | XZ | station m | level m | leg | camera |
|---|---|---:|---:|---|---|
| D0 | [372,291] | 0.0 | 6.00 | `start` | `--cam-pos 372,7.7,291 --cam-yaw -1.5708 --cam-pitch 0` |
| D1 | [300,291] | 72.0 | 0.10 | `ramp:down 8.19%` | `--cam-pos 300,1.8,291 --cam-yaw -1.5708 --cam-pitch 0` |
| D2 | [-360,291] | 732.0 | 0.10 | `lane:flat` | `--cam-pos -360,1.8,291 --cam-yaw -1.5708 --cam-pitch 0` |
| D3 | [300,291] | 1392.0 | 0.10 | `lane:flat return` | `--cam-pos 300,1.8,291 --cam-yaw 1.5708 --cam-pitch 0` |
| D4 | [372,291] | 1464.0 | 6.00 | `ramp:up 8.19%` | `--cam-pos 372,7.7,291 --cam-yaw -0.896 --cam-pitch 0.12` |

Elevation transitions: **6.00 → 0.10 m** down the 72 m / 8.19 % ramp, 660 m
flat return lane, then **0.10 → 6.00 m** back up the same ramp. Station D4 looks
back at the crescent crown `(310, 6, 340)`, 78 m away and 46 m tall, so the round
landmark reappears after the climb.

**Grounding test:** declared, not executed. `grounding_test` in
`district.json#drive_route` records the wheel-contact proof as environment-skipped:
no engine run and no GPU in this sandbox. Nothing here claims the car touched the road.

## L-border transition proof

- Leg A (z=256): 8 frozen ports, P3 and R4 climb through explicit wall openings.
- Leg B (x=384, z[256,384)): **zero ports, zero openings, zero edges crossing**;
  closed by `hk026:proposed_structure:d5_leg_b_retaining_wall` (5.9 m step).
- Leg C (z=384, x[384,896)): 3 frozen ports; R5 and the W/C stairs climb through openings.
- The A-lane ends at x=372, 12 m short of leg B; the B-lanes sit at z=503. No lane
  or port is added across leg B.
