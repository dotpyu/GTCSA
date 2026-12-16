# D5 Mid-Levels — leg B district proposal (F3, still a proposal, not a spine)

| field | value |
|---|---|
| id | `hk026:proposed_structure:d5_leg_b_retaining_wall` |
| kind / level | `retaining_wall` / `terrace` |
| alignment | leg B, `x=384`, `z[256,384)` |
| start / end XYZ | `[384.0, 6.0, 256.0]` / `[384.0, 6.0, 384.0]` |
| length | 128.0 m |
| base / top | 0.1 m / 6.0 m |
| height (step) | 5.9 m |
| thickness | 1.2 m |
| openings / ports | 0 / 0 |
| owner | `d5` (`mid_levels`) |
| elevation basis / status | `design_proposal` / `proposed` |
| port_possible | `false` |
| border_audit leg B ports | `[]` |
| closure | closed by the proposed retaining wall; unbroken, zero openings, zero ports |

**No-port proof (recomputed by `verify.py`).** No frozen edge crosses x=384 on z[256,384): the through routes on this border cross at leg A (R4, P3, adm_ml_ramp, walk_adm_ml_west_ramp, walk_adm_ml_east_ramp, walk_central_ml_east_ramp) and at leg C (R5, wc_ml_ramp, walk_wc_ml_west_stair, walk_wc_ml_east_stair). A port may only bind an existing edge station that already carries a surface id and a sampled grade, so a port here would be a new W0 spine, not a district port. The 5.9 m step also excludes an at-grade road seam, and a vehicle ramp at the 15 % schema limit would need 39.3 m of run with no lane on either side to receive it.

The wall is not in `spines.json#structures`; no spine, port or lane is added across
leg B. The A-lane stops at x=372 (12 m short) and the B-lanes sit at z=503, so the
wall stays unbroken. `verify.py` recomputes the 128 m length, the 5.9 m step, the
zero frozen edges crossing x=384 in z[256,384), and the zero ports on that leg.
