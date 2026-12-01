//! The backend on wgpu: its device and the frame's target (`device`), the GPU's memory port (`memory`, with its tables
//! and its mipmaps: `table`, `mips`), and a pipeline's description as wgpu takes it (`pipeline`).

pub mod device;
pub mod memory;
pub mod mips;
pub mod pipeline;
pub mod table;
