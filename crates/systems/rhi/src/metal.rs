//! The backend on Metal, without wgpu (#529): the WGSL translated to the Metal Shading Language by naga, each resource
//! given its slot (`shaders`); on Apple's systems, the system's device (`device`), the GPU's memory port on it
//! (`memory`), a frame begun and sent (`frame`) and a pipeline made from its description (`pipeline`). Its proof: the native scenes drawn by both
//! backends and compared image by image (`apps/native/tests/metal.rs`).

#[cfg(target_vendor = "apple")]
pub mod device;
#[cfg(target_vendor = "apple")]
pub mod encode;
#[cfg(target_vendor = "apple")]
pub mod frame;
#[cfg(target_vendor = "apple")]
pub mod memory;
#[cfg(target_vendor = "apple")]
pub mod pipeline;
pub mod shaders;
