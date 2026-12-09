//! Points on the GPU: the vertices of `meshes::vertices::points` (graphic engine) (position around an anchor, color and class, intensity,
//! returns; `STRIDE` bytes each) drawn as quads, an instance each (`points.wgsl`), listed by the scene
//! (`isard_scene::lidar::points`: their look, a slot of uniforms a node, the palette and the ramp; with Eye-Dome
//! Lighting their targets and the EDL laid over the frame, `edl.wgsl`) and drawn by `render::draw` through the
//! renderer's `encode`.
//!
//! - `copc`: the COPC layer (its octree, its requests, its nodes on the GPU)

pub mod copc;

use isard_rhi::memory::Buffer;

/// A node's points on the GPU: their vertices (`STRIDE` bytes each, an instance each, in the GPU's memory)
pub struct GpuPoints {
    pub buffer: Buffer,
    pub count: u32,
}
