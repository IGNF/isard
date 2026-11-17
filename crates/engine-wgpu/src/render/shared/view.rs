//! The view of the frame as the pipelines read it (group 0 of the ground and the layers): written once a frame

use crate::render::{axis, clip_matrix};

/// WGSL several of the engine's pipelines share (`common.wgsl`: the triangle over the screen, a depth unpacked, a
/// hash), put before their shaders. Not in `WGSL`: the page's WGSL is put after `WGSL` (`addEffect`, `addGround`), its
/// names its own
pub const COMMON: &str = include_str!("common.wgsl");

/// WGSL of the view: its uniforms and `project_up`, put before a pipeline's own (the page's WGSL too: its helpers
/// prefixed `isard_`, out of the page's names)
pub const WGSL: &str = include_str!("view.wgsl");

/// The view's uniforms, as `view.wgsl` reads them
#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct ViewUniforms {
    matrix: [f32; 16],
    eye: [f32; 4],
    east: [f32; 4],
    north: [f32; 4],
    up: [f32; 4],
    body: [f32; 4],
    /// The plane of a projected CRS (`PlaneFrame::uniforms`), zeros on Web Mercator's
    plane: [[f32; 4]; 4],
    clip: Clip,
}

/// The clipping volume as `view.wgsl` reads it (`engine::clip`): its center and mode, its three axes and half lengths,
/// the color of its sections, its shape, its polygon's vertices
pub type Clip = [[f32; 4]; 14];

/// No clipping volume: nothing cut
pub const NO_CLIP: Clip = [[0.0; 4]; 14];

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
    let globe = &view.globe;

    queue.write_buffer(
        buffer,
        0,
        bytemuck::bytes_of(&ViewUniforms {
            matrix: clip_matrix(&view.view_proj),
            eye: axis(view.eye, 0.0),
            east: axis(globe.east, globe.factor),
            north: axis(globe.north, globe.radius),
            up: axis(globe.up, view.world_size),
            body: [
                view.body.circumference() as f32,
                view.body.radius as f32,
                f32::from(ordinal),
                if off_camera { 1.0 } else { 0.0 },
            ],
            plane: view.plane.map_or([[0.0; 4]; 4], |p| p.uniforms()),
            clip: *clip,
        }),
    );
}
