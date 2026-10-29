//! What the engine draws, each part with its pipelines and buffers

pub mod backdrop;
pub mod grid;
pub mod ground;
pub mod raster;
pub mod view;

/// A 4 × 4 matrix of the view (column-major, `f64`) as WGSL takes it: `f32`, its clip depth from WebGL's -1 to 1
/// moved to WebGPU's 0 to 1 (`z' = (z + w) / 2`)
pub fn clip_matrix(m: &glam::DMat4) -> [f32; 16] {
    let depth = glam::DMat4::from_cols_array(&[
        1.0, 0.0, 0.0, 0.0, //
        0.0, 1.0, 0.0, 0.0, //
        0.0, 0.0, 0.5, 0.0, //
        0.0, 0.0, 0.5, 1.0,
    ]);

    (depth * *m).as_mat4().to_cols_array()
}

/// A 4 × 4 matrix as it is (`f32`), the inverse of the view as the sky reads it
pub fn matrix(m: &glam::DMat4) -> [f32; 16] {
    m.as_mat4().to_cols_array()
}

/// Blending over what is drawn (alpha, the color's alpha kept for the canvas): as the WebGL2 engine's
pub const BLEND: wgpu::BlendState = wgpu::BlendState {
    color: wgpu::BlendComponent {
        src_factor: wgpu::BlendFactor::SrcAlpha,
        dst_factor: wgpu::BlendFactor::OneMinusSrcAlpha,
        operation: wgpu::BlendOperation::Add,
    },
    alpha: wgpu::BlendComponent {
        src_factor: wgpu::BlendFactor::One,
        dst_factor: wgpu::BlendFactor::OneMinusSrcAlpha,
        operation: wgpu::BlendOperation::Add,
    },
};

/// A uniform buffer of `size` bytes, its bind group layout (binding 0, both stages) and its bind group
pub fn uniforms(
    device: &wgpu::Device,
    label: &str,
    size: u64,
) -> (wgpu::Buffer, wgpu::BindGroupLayout, wgpu::BindGroup) {
    let buffer = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some(label),
        size,
        usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });
    let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some(label),
        entries: &[wgpu::BindGroupLayoutEntry {
            binding: 0,
            visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
            ty: wgpu::BindingType::Buffer {
                ty: wgpu::BufferBindingType::Uniform,
                has_dynamic_offset: false,
                min_binding_size: None,
            },
            count: None,
        }],
    });
    let group = device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some(label),
        layout: &layout,
        entries: &[wgpu::BindGroupEntry {
            binding: 0,
            resource: buffer.as_entire_binding(),
        }],
    });

    (buffer, layout, group)
}

/// The depth of a pipeline drawn in the frame's pass that neither tests nor writes it
pub fn no_depth() -> wgpu::DepthStencilState {
    wgpu::DepthStencilState {
        format: crate::gpu::DEPTH,
        depth_write_enabled: Some(false),
        depth_compare: Some(wgpu::CompareFunction::Always),
        stencil: wgpu::StencilState::default(),
        bias: wgpu::DepthBiasState::default(),
    }
}

/// The layers of a texture array of `n`: `wgpu`'s WebGL2 fallback guesses an array's kind from its layers, a 2D texture
/// for one and a cube array for a multiple of 6 (square), which an array's binding refuses: one more layer then
pub fn array_layers(n: u32) -> u32 {
    let n = n.max(2);

    if n.is_multiple_of(6) { n + 1 } else { n }
}
