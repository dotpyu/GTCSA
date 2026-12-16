# D5 Mid-Levels — 16-chunk recipe table (W3)

Owned footprint: `[-384,384) × [256,384)` (rectangle A, 6 chunks) plus
`[-384,896) × [384,512)` (rectangle B, 10 chunks) = **16 chunks**.

Recipe ids are the shipped W3 kit ids from `crates/GTCSA/src/city_chunks/kit_w3.rs`
(`FacadeFamily::id`). Cost columns are the kit census per recipe, not a fresh render.
The four open-space chunks stay building-free; they carry the 6.0 m terrace park
above the same stepped foundation and are listed last.

| chunk | coord | recipe | frontage | levels m | lower door XYZ | upper door XYZ | high tris | HLOD tris | atlas tiles |
|---|---|---|---|---|---|---|---|---|---|
| `hk026:chunk:-3,2` | [-3,2] | `stepped_terrace` | `arcade` | 0.1 → 6.0 | (-366, 0.1, 332) | (-366, 6.0, 380) | 936 | 48 | 7 |
| `hk026:chunk:-2,2` | [-2,2] | `perforated_megablock` | `service` | 0.1 → 6.0 | (-146, 0.1, 300) | (-146, 6.0, 380) | 996 | 36 | 5 |
| `hk026:chunk:1,2` | [1,2] | `recessed_service_base` | `service` | 0.1 → 6.0 | (184, 0.1, 296) | (184, 6.0, 368) | 552 | 24 | 4 |
| `hk026:chunk:2,2` | [2,2] | `crescent_podium` | `arcade` | 0.1 → 6.0 | (290, 0.1, 300) | (310, 6.0, 380) | 852 | 24 | 5 |
| `hk026:chunk:-3,3` | [-3,3] | `perforated_megablock` | `arcade` | 0.1 → 6.0 | (-298, 0.1, 476) | (-298, 6.0, 404) | 996 | 36 | 5 |
| `hk026:chunk:-2,3` | [-2,3] | `stepped_terrace` | `service` | 0.1 → 6.0 | (-156, 0.1, 476) | (-156, 6.0, 400) | 936 | 48 | 7 |
| `hk026:chunk:1,3` | [1,3] | `stepped_terrace` | `arcade` | 0.1 → 6.0 | (188, 0.1, 472) | (188, 6.0, 404) | 936 | 48 | 7 |
| `hk026:chunk:2,3` | [2,3] | `stepped_terrace` | `arcade` | 0.1 → 6.0 | (312, 0.1, 472) | (312, 6.0, 400) | 936 | 48 | 7 |
| `hk026:chunk:3,3` | [3,3] | `crescent_podium` | `service` | 0.1 → 6.0 | (448, 0.1, 476) | (448, 6.0, 400) | 852 | 24 | 5 |
| `hk026:chunk:4,3` | [4,3] | `recessed_service_base` | `service` | 0.1 → 6.0 | (560, 0.1, 440) | (560, 6.0, 392) | 552 | 24 | 4 |
| `hk026:chunk:5,3` | [5,3] | `recessed_service_base` | `service` | 0.1 → 6.0 | (680, 0.1, 496) | (680, 6.0, 460) | 552 | 24 | 4 |
| `hk026:chunk:6,3` | [6,3] | `stepped_terrace` | `arcade` | 0.1 → 6.0 | (804, 0.1, 412) | (840, 6.0, 472) | 936 | 48 | 7 |
| `hk026:chunk:-1,2` | [-1,2] | `terrace_park` | `open` | 6.0 only | — | — | 0 | 0 | 0 |
| `hk026:chunk:0,2` | [0,2] | `terrace_park` | `open` | 6.0 only | — | — | 0 | 0 | 0 |
| `hk026:chunk:-1,3` | [-1,3] | `terrace_park` | `open` | 6.0 only | — | — | 0 | 0 | 0 |
| `hk026:chunk:0,3` | [0,3] | `terrace_park` | `open` | 6.0 only | — | — | 0 | 0 | 0 |
