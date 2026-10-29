//! isard's engine on `wgpu` (issue #146): WebGPU, or `wgpu`'s WebGL2 fallback (the `webgl` feature, a module of its
//! own). The same API as the WebGL2 engine (`crates/engine`), its methods ported one by one; the CPU crates shared
//! (`isard-geo`: the camera, the tiles, the meshes). Built for `wasm32` only: elsewhere an empty crate, so that the
//! workspace's native checks do not build `wgpu`.

#![cfg(target_arch = "wasm32")]

pub(crate) mod engine;
mod gpu;
mod js;
mod layer;
mod render;

pub use engine::Engine;
