# D5 Mid-Levels — port signature diff (F2 fix)

`district.json#ports[]` now carries every bound port that touches D5, in
`ports.json` revision-2 order, with the frozen `status`, `signed_by` order and
`signed_at`. Geometry is copied value-for-value (same floats) from `ports.json`; `verify.py`
asserts it. This is a copy fix in the D5 submission only; no shared file changed.

| # | port id | old status / signed_by / signed_at | new status / signed_by / signed_at | pos | yaw | grade % | width m |
|---:|---|---|---|---|---:|---:|---:|
| 0 | `hk026:port:admiralty-mid-levels:road` | `not carried` | `signed` / `['admiralty', 'mid_levels']` / `2026-12-16` | `[292.8, 3.6, 256.0]` | 101.3099 | 9.8058 | 9.0 |
| 1 | `hk026:port:admiralty-mid-levels:walk-alternate` | `not carried` | `signed` / `['admiralty', 'mid_levels']` / `2026-12-16` | `[333.3333, 1.9899, 256.0]` | 99.4623 | 11.6513 | 2.4 |
| 2 | `hk026:port:admiralty-mid-levels:walk-primary` | `not carried` | `signed` / `['admiralty', 'mid_levels']` / `2026-12-16` | `[253.0, 2.2262, 256.0]` | 99.4623 | 11.6513 | 2.4 |
| 3 | `hk026:port:central-mid-levels:walk-alternate` | `proposed` / `None` / `None` | `signed` / `['central', 'mid_levels']` / `2026-12-16` | `[83.0769, 2.2104, 256.0]` | 81.2538 | 10.4292 | 2.4 |
| 4 | `hk026:port:central-mid-levels:walk-primary` | `not carried` | `signed` / `['central', 'mid_levels']` / `2026-12-16` | `[22.0, 1.951, 256.0]` | 107.3540 | 5.5211 | 2.4 |
| 5 | `hk026:port:sheung-wan-mid-levels:road` | `not carried` | `signed` / `['sheung_wan', 'mid_levels']` / `2026-12-16` | `[-256.2258, 2.5673, 256.0]` | 143.5691 | 3.1853 | 9.0 |
| 6 | `hk026:port:sheung-wan-mid-levels:walk-alternate` | `not carried` | `signed` / `['sheung_wan', 'mid_levels']` / `2026-12-16` | `[-373.0909, 2.1549, 256.0]` | 79.6952 | 12.6360 | 2.4 |
| 7 | `hk026:port:sheung-wan-mid-levels:walk-primary` | `not carried` | `signed` / `['sheung_wan', 'mid_levels']` / `2026-12-16` | `[-344.3636, 2.6686, 256.0]` | 79.6952 | 12.6360 | 2.4 |
| 8 | `hk026:port:wan-chai-mid-levels:road` | `not carried` | `signed` / `['wan_chai', 'mid_levels']` / `2026-12-16` | `[700.4444, 3.7778, 384.0]` | 102.5288 | 10.8465 | 9.0 |
| 9 | `hk026:port:wan-chai-mid-levels:walk-alternate` | `not carried` | `signed` / `['wan_chai', 'mid_levels']` / `2026-12-16` | `[763.3333, 2.4624, 384.0]` | 80.5377 | 11.6513 | 2.4 |
| 10 | `hk026:port:wan-chai-mid-levels:walk-primary` | `proposed` / `None` / `None` | `signed` / `['wan_chai', 'mid_levels']` / `2026-12-16` | `[675.6667, 2.6987, 384.0]` | 80.5377 | 11.6513 | 2.4 |

All 11 bound ports are `signed`, with `signed_by` in the ports.json order and
`signed_at = 2026-12-16`. R5 (`hk026:pending:wan-chai-mid-levels:road-east`) stays
staged, `status=pending`, `bound=false`, and is not promoted.
