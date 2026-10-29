//! The view of the frame as the pipelines read it (group 0 of the ground and the layers): written once a frame

use super::clip_matrix;

/// WGSL of the view: its uniforms and `project_up`, put before a pipeline's own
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
}

/// The view's uniform buffer and its bind group
pub struct ViewBinding {
    buffer: wgpu::Buffer,
    /// Its layout, group 0 of the pipelines that read it
    pub layout: wgpu::BindGroupLayout,
    pub group: wgpu::BindGroup,
}

impl ViewBinding {
    pub fn new(device: &wgpu::Device) -> Self {
        let (buffer, layout, group) = super::uniforms(device, "view", size_of::<ViewUniforms>() as u64);

        Self { buffer, layout, group }
    }

    /// Writes the frame's view
    pub fn write(&self, queue: &wgpu::Queue, view: &geo::view::camera::View) {
        let g = &view.globe;
        let axis = |v: glam::DVec3, w: f64| [v.x as f32, v.y as f32, v.z as f32, w as f32];

        queue.write_buffer(
            &self.buffer,
            0,
            bytemuck::bytes_of(&ViewUniforms {
                matrix: clip_matrix(&view.view_proj),
                eye: axis(view.eye, 0.0),
                east: axis(g.east, g.factor),
                north: axis(g.north, g.radius),
                up: axis(g.up, view.world_size),
                body: [view.body.circumference() as f32, view.body.radius as f32, 0.0, 0.0],
            }),
        );
    }
}
