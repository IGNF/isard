//! The backend on wgpu: its device and the frame's target (`device`), the GPU's memory port (`memory`, with its tables
//! and its mipmaps: `table`, `mips`), a pipeline's description as wgpu takes it (`pipeline`), and a render pass's commands with the pipelines
//! made from the modules' WGSL (`encode`).

pub mod device;
pub mod encode;
pub mod memory;
pub mod mips;
pub mod pipeline;
pub mod table;
