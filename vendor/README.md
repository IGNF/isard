# Vendored crates

## wgpu-hal 30.0.1

`wgpu-hal` from crates.io (MIT OR Apache-2.0, its licenses beside it), patched in its GL backend (`src/gles`), which
draws isard's WebGL2 fallback. The whole change is `wgpu-hal.patch`; `Cargo.toml` takes the crate from here through
`[patch.crates-io]`.

**Why.** The GL backend emits every binding of a bind group each time it is set, and enables each vertex attribute
array and sets its divisor at each draw. isard's tiles set their groups for each draw (a tile's own textures among
shared ones), so that a frame of a dense scene zooming out made some 26,000 `texParameteri`, 13,000 texture and
13,000 sampler bindings, and 10,000 vertex array enables and divisors: 17–20 ms of the main thread on an M5 in Chrome,
against 1.4 ms through WebGPU.

**What.** Within a render pass, the command encoder remembers what each texture unit holds (its texture, target,
aspects and levels) and the sampler bound to it, and records a binding only when it changes; forgotten at the pass's
start and end (copies outside passes bind textures too). The queue remembers which vertex attribute arrays of the main
VAO are enabled and their divisors, and calls `enableVertexAttribArray`, `disableVertexAttribArray` and
`vertexAttribDivisor` only when they change. The adapter remembers the mip levels set on each texture
(`TEXTURE_BASE_LEVEL`, `TEXTURE_MAX_LEVEL`, forgotten when it is destroyed) and sets them only when they change, across
passes. Half the GL state calls of a frame are gone, and every `texParameteri` of a frame drawn again (`bun run profile
--renderer=webgl2`).

**Images in Firefox.** A copy from a buffer leaves its layout to the context (`UNPACK_ROW_LENGTH`,
`UNPACK_IMAGE_HEIGHT`), and an image copied after it was laid out by it: Firefox refuses such a copy
(`INVALID_OPERATION`, the texture keeping what it held: tiles missing or another tile's in their place, #288). The
copy of an image sets both to 0, its own layout, in place of isard writing a row of each image first.

**Programs not waited for.** The backend compiled each pipeline's shaders and linked its program at its creation,
reading their status at once: the page waited for the driver's every compile in turn (`vector-3d` through the
fallback: 49 programs, some 900 ms of the main thread, long tasks of 1.3 s as it loads). A shader's compile status is
no longer read; the program is linked and its status, its bindings' remapping and its uniforms' locations are read at
its first use, as a pass sets its pipeline (`PipelineInner::linked`): the driver compiles them all meanwhile (in
parallel with `KHR_parallel_shader_compile`), and a pipeline never drawn is never waited for. A program that does not
link is logged (`log::error!`) and draws nothing, as wgpu-hal cannot fail a pipeline once made.

**Until.** To propose upstream (gfx-rs/wgpu); once a release has it, this folder and the `[patch]` go. A new wgpu
release: apply `wgpu-hal.patch` to its `wgpu-hal` again, or drop it if upstream took it.

## basisu 0.1.0

`basisu` from crates.io (Apache-2.0, its license beside it), Basis Universal's reference transcoder ported to Rust:
the KTX2 images of 3D Tiles and glTF models transcoded for the GPU, in the browser's KTX2 module and natively alike
(`isard_tiles3d::texture::ktx2`). The whole change is `basisu.patch`; `Cargo.toml` takes the crate from here through
`[patch.crates-io]`.

**Why.** It decodes the Zstandard supercompression of UASTC images with `ruzstd` 0.7, which a crafted stream of a few
kilobytes can make allocate gigabytes (RUSTSEC-2026-0344, a decompression bomb: a 3D tileset is untrusted input).
The fix is in `ruzstd` 0.9.1, which `basisu` 0.1 cannot take.

**What.** `ruzstd` 0.9.1, its decoder at its new path (`ruzstd::decoding::StreamingDecoder`). And three features, on
by default (the crate as it was), isard leaving them off (`isard-tiles3d`: `std`, `zstd`): `hdr` (the UASTC HDR 4x4,
ASTC HDR 6x6 and UASTC HDR 6x6 sources), `xuastc` (the XUASTC LDR sources), `legacy-targets` (the PVRTC1, PVRTC2,
ATC and FXT1 targets); without them these paths answer None, as an unsupported format does. `KHR_texture_basisu`
holds ETC1S and UASTC LDR only, and isard reads seven targets: the KTX2 module 603 to 412 KB gzip.

**Until.** To propose upstream, both changes; once a release takes `ruzstd` ≥ 0.9.1 and such features, this folder
and its `[patch]` go.
