# D5 Mid-Levels — recipe / triangle / batch cost, split by footprint rectangle

Basis: W3 kit `ParcelStats` per recipe (`crescent_podium` 852/24, `stepped_terrace`
936/48, `perforated_megablock` 996/36, `recessed_service_base` 552/24 high/HLOD
triangles). Batches merge by existing atlas tile, so the two rectangles share one
9-batch set; they do not add 18 batches.

| rectangle | buildings | high triangles | HLOD triangles | max parcel HLOD | atlas tiles | batches |
|---|---:|---:|---:|---:|---:|---:|
| A `[-384,384)×[256,384)` | 4 | 3336 | 132 | 48 | 9 | 9 |
| B `x[-384,896) z[384,512)` | 8 | 6696 | 300 | 48 | 9 | 9 |
| **total (shared batches)** | 12 | 10032 | 432 | 48 | 9 | 9 |

Budgets: 64 high-batch submissions (measured 9), 1,500 HLOD triangles per parcel
(measured max 48). No new material, shader or bitmap is introduced.
