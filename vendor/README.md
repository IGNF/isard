# Vendored crates

## basisu 0.1.0

`basisu` from crates.io (Apache-2.0, its license beside it), Basis Universal's reference transcoder ported to Rust:
the KTX2 images of 3D Tiles and glTF models transcoded for the GPU, in the browser's KTX2 module and natively alike
(`isard_graphic_engine::formats::ktx2`, which checks the sizes a header announces first). The whole change is `basisu.patch`; `Cargo.toml` takes the crate from here through
`[patch.crates-io]`.

**Why.** It decodes the Zstandard supercompression of UASTC images with `ruzstd` 0.7, which a crafted stream of a few
kilobytes can make allocate gigabytes (RUSTSEC-2026-0344, a decompression bomb: a 3D tileset is untrusted input).
The fix is in `ruzstd` 0.9.1, which `basisu` 0.1 cannot take.

**What.** `ruzstd` 0.9.1, its decoder at its new path (`ruzstd::decoding::StreamingDecoder`). And three features, on
by default (the crate as it was), isard leaving them off (`isard-graphic-engine`: `std`, `zstd`): `hdr` (the UASTC HDR 4x4,
ASTC HDR 6x6 and UASTC HDR 6x6 sources), `xuastc` (the XUASTC LDR sources), `legacy-targets` (the PVRTC1, PVRTC2,
ATC and FXT1 targets); without them these paths answer None, as an unsupported format does. `KHR_texture_basisu`
holds ETC1S and UASTC LDR only, and isard reads seven targets: the KTX2 module 603 to 412 KB gzip.

**Until.** To propose upstream, both changes; once a release takes `ruzstd` ≥ 0.9.1 and such features, this folder
and its `[patch]` go.
