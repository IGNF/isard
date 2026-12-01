//! The view of the frame as the pipelines read it (group 0 of the ground and the layers): written once a frame

use isard_graphic_engine::renderer::view::ViewUniforms;
pub use isard_graphic_engine::renderer::view::{Clip, NO_CLIP};
use isard_rhi::memory::Buffer;
use isard_rhi::wgpu::memory::Memory;

/// A view's uniform buffer, kept by the memory too (the draw lists' groups bind it by handle), and its bind group
pub struct ViewGroup {
    pub buffer: wgpu::Buffer,
    pub uniforms: Buffer,
    pub group: wgpu::BindGroup,
}

impl ViewGroup {
    /// A view's buffer and its group of `layout`, its buffer kept by `memory`
    pub fn new(memory: &Memory, layout: &wgpu::BindGroupLayout, label: &str) -> Self {
        let buffer = memory.device().create_buffer(&wgpu::BufferDescriptor {
            label: Some(label),
            size: size_of::<ViewUniforms>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let group = memory.device().create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some(label),
            layout,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: buffer.as_entire_binding(),
            }],
        });

        Self {
            uniforms: memory.keep_buffer(buffer.clone()),
            buffer,
            group,
        }
    }
}

/// The frame's view and the layout of a view's group, group 0 of the pipelines that read it
pub struct ViewBinding {
    pub layout: wgpu::BindGroupLayout,
    pub view: ViewGroup,
}

impl ViewBinding {
    /// The frame's view, kept by `memory`
    pub fn new(memory: &Memory) -> Self {
        let layout = view_layout(memory.device());

        Self {
            view: ViewGroup::new(memory, &layout, "view"),
            layout,
        }
    }

    /// Writes the frame's view, cut by `clip`
    pub fn write(&self, queue: &wgpu::Queue, view: &isard_core::view::camera::View, clip: &Clip) {
        write_as(queue, &self.view.buffer, view, (0, false), clip);
    }

    /// A view with its own buffer (`write_as`): for the layer of `ordinal` (1 to 255) in a picking pass
    /// (`pick_color`), a copy of the world (`View::copy`), the sun's, a viewshed's face
    pub fn separate_group(&self, memory: &Memory) -> ViewGroup {
        ViewGroup::new(memory, &self.layout, "view, separate")
    }
}

/// The layout of a view's group
pub fn view_layout(device: &wgpu::Device) -> wgpu::BindGroupLayout {
    crate::render::uniform_layout(device, "view", Some(size_of::<ViewUniforms>() as u64))
}

/// Writes a view into `buffer`, `ordinal` the layer's in a picking pass (0: the frame), `off_camera`: another view than
/// the camera's sharing its local frame (the sun's, a probe's, a viewshed's face: `off_camera()` in WGSL); `clip` the
/// clipping box in that frame (`NO_CLIP` for what measures the scene as it stands: a probe, a viewshed)
pub fn write_as(
    queue: &wgpu::Queue,
    buffer: &wgpu::Buffer,
    view: &isard_core::view::camera::View,
    (ordinal, off_camera): (u8, bool),
    clip: &Clip,
) {
    queue.write_buffer(
        buffer,
        0,
        bytemuck::bytes_of(&isard_core::draw::view::view_uniforms(
            view,
            (ordinal, off_camera),
            clip,
        )),
    );
}
