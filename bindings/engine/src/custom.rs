//! What the page draws itself: its own WebGPU drawing laid over the frame (`page_layers`: custom and canvas layers), its
//! geometry drawn with its own WGSL through the engine's pipelines (`shader`), its WGSL over the ground's tiles
//! (`ground`), the uniforms and textures it gives its WGSL (`inputs`)

pub mod ground;
pub mod inputs;
#[cfg(target_arch = "wasm32")]
pub mod page_layers;
pub mod shader;
