//! What the pipelines share: the view's uniforms and WGSL (`view`, `common.wgsl`), the tile grid,
//! the uniforms and textures the page gives its own WGSL (`inputs`). The tables and the
//! mipmaps are the GPU memory's (`isard_rhi::wgpu::{table, mips}`)

pub mod grid;
pub mod inputs;
pub mod view;
