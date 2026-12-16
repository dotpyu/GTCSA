# Ported Maps Directory

The runtime ships the **HK Cyberpunk** map only; it is built procedurally from
`crates/GTCSA/src/map_hk_cyberpunk.rs` and needs no files from this directory.
Launch it with:

```bash
cargo run --release -p GTCSA
```

`--map hk_cyberpunk` / `CS3_MAP=hk_cyberpunk` select the same map; any other
value is reported on stderr and the HK map is loaded instead.

The former engine-test maps, the generic Source 2 map importer and the unused
Cenote reference export (`cenote/`) have been removed from this branch; no
ported map archive ships with the runtime. `tools/bsp_to_glb.py` and
`tools/port_cs2_map.sh` remain as standalone conversion utilities that take an
external BSP/VPK input and write to `assets/maps/<name>/` on demand.

## `hk_downtown/` — v0.2.3 city geography (workstream C1)

`hk_downtown/metamap.json` is the schema-v3 `CityMetaMap` for the
`1,280 m × 768 m` (`10 × 6` chunks of `128 m`) downtown Hong Kong district:
chunks/districts, the four east-west corridor bands, ten OSM-named cross
streets, signalised intersections, tramway, parked-vehicle spawns and the
verbatim v0.2.2 Central hero block. It is embedded at compile time by
`crates/GTCSA/src/city_chunks/geography.rs` and is **not** loaded by the current
procedural map yet — C2 (chunk meshes) and phase G (integration) consume it.

Regenerate and validate offline (the OSM cache is committed, no network needed):

```bash
python3 tools/fetch_osm_hk.py --offline   # verify tools/cache/hk_osm_raw.json
python3 tools/build_hk_metamap.py         # rebuild assets/maps/hk_downtown/metamap.json
python3 tools/build_hk_metamap.py --check # self-check the committed file
cargo test -p GTCSA city_chunks           # schema + anchor-preservation proof
```

The document is derived from OpenStreetMap and is licensed **ODbL 1.0**, not
CC0; see [`hk_downtown/ATTRIBUTION.md`](hk_downtown/ATTRIBUTION.md).
