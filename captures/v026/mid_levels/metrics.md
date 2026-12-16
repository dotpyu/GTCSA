# D5 Mid-Levels — five baseline metrics, split by footprint rectangle

“Before” is measured from the shipped v0.2.5 fixtures (`v024_world_fixture.json`,
`building_lots.json`, `metamap.json`). “After” is the proposed detail in
`district.json`, not a re-render. Rectangle A is the upper band, rectangle B the
lower band; the totals use the same records.

| rectangle | chunks | longest blank eligible frontage m | frontage served by doors/active uses % | playable level changes | distinct silhouettes | public dead ends |
|---|---:|---:|---:|---:|---:|---:|
| A `x[-384,384) z[256,384)` | 6 | 128 → 36 | 23.75 → 50.00 | 1 → 2 | 4 → 8 | 2 → 0 |
| B `x[-384,896) z[384,512)` | 10 | 128 → 28 | 18.83 → 48.00 | 0 → 2 | 4 → 8 | 0 → 0 |
| **total** | 16 | 128 → 36 | 20.49 → 48.68 | 1 → 2 | 4 → 8 | 2 → 0 |

Sources: frontage rows in `v024_world_fixture.json#frontage`; silhouettes from
`building_lots.json` archetypes plus the four W3 recipe silhouettes; level changes
from `metamap.json` nodes at y≥0.5 m excluding named flyovers plus the proposed
0.1/6.0 m pair; dead ends from degree-1 lane nodes, map-edge stubs excluded.

Dead ends before: rectangle A `pottinger_street_top, shelley_street_top`; rectangle B `none`.
