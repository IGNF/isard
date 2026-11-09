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

**Until.** To propose upstream (gfx-rs/wgpu); once a release has it, this folder and the `[patch]` go. A new wgpu
release: apply `wgpu-hal.patch` to its `wgpu-hal` again, or drop it if upstream took it.
