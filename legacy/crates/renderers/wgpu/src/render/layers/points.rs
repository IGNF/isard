//! Point clouds: their nodes' points (`meshes::vertices::points` vertices on the GPU, `meshes::UploadedPoints`) drawn
//! by the graphic engine's `renderer::points` (their look, a slot of uniforms a node, the palette and the ramp, their
//! numbering in the picking pass) and lit by its `renderer::edl` when the style asks for it, then by `render::draw`
//! through the renderer's `encode`.
//!
//! - `copc`: the COPC layer (its octree, its requests, its nodes on the GPU)

pub mod copc;
