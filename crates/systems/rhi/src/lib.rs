//! The interface of the graphics API isard draws through, and its backends: the GPU's memory (`memory`: buffers,
//! tables, images, targets, made through the `Gpu` port and held by handle) and the description of a pipeline
//! (`pipeline`: its vertices, its steps' depth, stencil and blending), and a render pass's commands as the renderer
//! records them (`encode`). The backends, chosen when building: `wgpu`
//! (WebGPU in the browser; Vulkan, Metal, DirectX 12 natively) and `metal` (Metal without wgpu, the WGSL translated by
//! naga, on Apple's systems), each making the same descriptions.
//!
//! Systems level: it knows no layer, no material and no frame of the map. Which material is drawn with which pipeline
//! in which pass is the renderer's (`isard-graphic-engine::renderer`), its WGSL `isard-graphic-engine::shaders`'.

pub mod encode;
pub mod memory;
pub mod pipeline;
pub mod reflect;

#[cfg(feature = "metal")]
pub mod metal;
#[cfg(feature = "wgpu")]
pub mod wgpu;
