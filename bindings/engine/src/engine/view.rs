//! The layout of the view's group as the pipelines of the page's own layers read it (group 0); the renderer writes
//! the views' uniforms

use isard_graphic_engine::renderer::view::ViewUniforms;

/// The layout of a view's group
pub fn view_layout(device: &wgpu::Device) -> wgpu::BindGroupLayout {
    crate::engine::shared::uniform_layout(device, "view", Some(size_of::<ViewUniforms>() as u64))
}
