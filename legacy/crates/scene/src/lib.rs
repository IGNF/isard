//! What is left of the former scene without a GPU (#529): the vector tiles' layer (`cartography::vectors`) and a raster
//! source's tiles (`raster`), their draws said in the renderer's draw lists (`isard_graphic_engine::renderer::draw`)
//! and what they keep on the GPU held by handle through its memory port (`isard_rhi::memory`). A backend draws them:
//! `isard-wgpu` on WebGPU, the graphic engine's renderer on Metal. Nothing here names an API.

pub mod cartography;
pub mod raster;

/// What a layer of the scene reads to prepare a frame: the target's (`isard_layers::Frame`)
pub use isard_layers::Frame;
