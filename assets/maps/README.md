# Ported Maps Directory

The runtime ships the **HK Cyberpunk** map only; it is built procedurally from
`crates/GTCSA/src/map_hk_cyberpunk.rs` and needs no files from this directory.
Launch it with:

```bash
cargo run --release -p GTCSA
```

`--map hk_cyberpunk` / `CS3_MAP=hk_cyberpunk` select the same map; any other
value is reported on stderr and the HK map is loaded instead.

The engine-test maps (`aim_course`, `de_dust2_night`, `de_snow`) and the generic
Source 2 map importer have been removed from this branch. `cenote/` is kept only
as a reference asset export and is not loaded by the game. `tools/bsp_to_glb.py`
and `tools/port_cs2_map.sh` remain as standalone conversion utilities.
