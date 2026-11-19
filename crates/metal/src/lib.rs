//! The engine's second renderer: Metal without wgpu (#529). It draws the draw lists the layers make
//! (`isard_core::draw`), through the GPU's memory port (`draw::gpu`), from the same WGSL as `isard-wgpu`
//! (`draw::shaders`) translated to the Metal Shading Language by naga, on objc2-metal. Its proof: the native scenes
//! drawn by both renderers and compared image by image.
//!
//! So far: the modules translated, each resource given its slot (`shaders`), and compiled on the system's device
//! (`device`, Apple's systems only).

#[cfg(target_vendor = "apple")]
pub mod device;
pub mod shaders;
