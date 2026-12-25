//! The backend on wgpu: its device and the frame's target (`device`), the GPU's memory port (`memory`, with its tables
//! and its mipmaps: `table`, `mips`), a pipeline's description as wgpu takes it (`pipeline`), a render pass's commands
//! with the pipelines made from the modules' WGSL (`encode`), a frame begun and sent (`frame`) and its parts' time on
//! the GPU (`timing`).

pub mod device;
pub mod encode;
pub mod frame;
pub mod memory;
pub mod mips;
pub mod pipeline;
pub mod table;
pub mod timing;
