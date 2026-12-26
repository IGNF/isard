//! The layout of the view's group as the pipelines of the page's own layers read it (group 0); the renderer writes
//! the views' uniforms

use isard_graphic_engine::renderer::view::ViewUniforms;
use isard_rhi::wgpu::memory::Memory;

/// The layout of a view's group, group 0 of the pipelines the engine makes itself (the page's own layers)
pub struct ViewBinding {
    pub layout: wgpu::BindGroupLayout,
}

impl ViewBinding {
    /// The layout made on `memory`'s device
    pub fn new(memory: &Memory) -> Self {
        Self {
            layout: view_layout(memory.device()),
        }
    }
}

/// The layout of a view's group
pub fn view_layout(device: &wgpu::Device) -> wgpu::BindGroupLayout {
    crate::engine::shared::uniform_layout(device, "view", Some(size_of::<ViewUniforms>() as u64))
}
