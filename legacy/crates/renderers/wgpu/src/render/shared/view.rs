//! The view of the frame as the pipelines read it (group 0 of the ground and the layers): written once a frame

use isard_graphic_engine::renderer::view::ViewUniforms;
pub use isard_graphic_engine::renderer::view::{Clip, NO_CLIP};

/// The view's uniform buffer and its bind group
pub struct ViewBinding {
    buffer: wgpu::Buffer,
    /// Its layout, group 0 of the pipelines that read it
    pub layout: wgpu::BindGroupLayout,
    pub group: wgpu::BindGroup,
}

impl ViewBinding {
    pub fn new(device: &wgpu::Device) -> Self {
        let (buffer, layout, group) = crate::render::uniforms(device, "view", size_of::<ViewUniforms>() as u64);

        Self { buffer, layout, group }
    }

    /// Writes the frame's view, cut by `clip`
    pub fn write(&self, queue: &wgpu::Queue, view: &isard_core::view::camera::View, clip: &Clip) {
        write_as(queue, &self.buffer, view, (0, false), clip);
    }

    /// A group of the view with its own buffer (`write_as`): for the layer of `ordinal` (1 to 255) in a picking pass
    /// (`pick_color`), a copy of the world (`View::copy`)
    pub fn separate_group(&self, device: &wgpu::Device) -> (wgpu::Buffer, wgpu::BindGroup) {
        let buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("view, separate"),
            size: size_of::<ViewUniforms>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("view, separate"),
            layout: &self.layout,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: buffer.as_entire_binding(),
            }],
        });

        (buffer, group)
    }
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
