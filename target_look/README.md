# target_look — visual references for the v0.2.6 Central rebuild

Five read-only visual reference images used to align the v0.2.6 city rebuild
(Level Designer / D-W3 handoff). They are **reference only**: not runtime assets,
not loaded by the engine, not packed into `assets/`, and **not for redistribution**.

The files below are stored exactly as supplied (no rename, re-encode, crop,
resize or format conversion). Byte sizes and SHA-256 digests identify the
originals and can be re-verified with `sha256sum`.

| File | Bytes | Pixels | Format | SHA-256 |
| --- | ---: | --- | --- | --- |
| `city_plan.png` | 1,017,343 | 590 × 936 | PNG, 8-bit RGBA (4 ch), non-interlaced | `f95c4e7e9c250d3090df66a874acf955461b0f19cf981312a4da9a34b02c9b57` |
| `targetlook1.tiff` | 6,224,550 | 1920 × 1080 | TIFF (big-endian), 8-bit RGB (3 ch), uncompressed, sRGB ICC | `dd2b765ca835bdc3f7fd75a27ac39bcbfded4d8b82c9efc2043e9b2cb6e34424` |
| `targetlook2.tiff` | 602,370 | 596 × 335 | TIFF (big-endian), 8-bit RGB (3 ch), uncompressed, sRGB ICC | `9d1c244fe923255a06e8f9e5d5fef3e44fc5cbf0fd910876f05093a61b40b7ce` |
| `targetlook3.tiff` | 923,470 | 739 × 415 | TIFF (big-endian), 8-bit RGB (3 ch), uncompressed, sRGB ICC | `9c51ae4e3a9c566bd6c034cdd2cef79548e70c9505cf1bddf4fd8c7e22e9a198` |
| `targetlook4.tiff` | 694,598 | 640 × 360 | TIFF (big-endian), 8-bit RGB (3 ch), uncompressed, sRGB ICC | `08f4a5f1d62830c0bb9c6ed0d0248bb8f6d34b535f33337fbc2bd2b2f9e3c06d` |

Total: 9,462,331 bytes (5 files).

## Notes

- `city_plan.png` is the district-level plan; `targetlook1`–`targetlook4` are
  the look targets (wide scene, street-level, and crop details) to match.
- TIFFs are uncompressed RGB, so sizes differ from their pixel counts; the
  digests, not the sizes, are authoritative for identity.
- Do not import these into `assets/` or reference them from Rust code. Any
  engine-facing derivative must be a separate, deliberately generated asset
  with its own review.
- Do not redistribute these images; they remain reference-only material for
  the team.
