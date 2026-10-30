//! Globe base: a plain sphere under the tiles, which fills the polar caps that Web Mercator tiles do not cover
//! (beyond 85°) and gives the globe its outline while tiles load. Drawn only in the globe projection, fading out with
//! it. Under relief it lies as deep as the body's lowest ground: at the datum, it would show its colour over a
//! canyon floor or a basin forming the horizon (Valles Marineris seen along its length).

use crate::render::grid::Grid;
use crate::render::{self, BLEND, clip_matrix};
use geo::view::camera::View;
use wgpu::util::DeviceExt;

/// Patches of the sphere: longitude × latitude, each one a `Grid` mesh
const LON: usize = 8;
const LAT: usize = 4;

/// How far under the datum the body's lowest ground lies (pixels), under relief of this exaggeration (None: no
/// relief, 0)
pub fn depth(view: &View, exaggeration: Option<f32>) -> f64 {
    exaggeration.map_or(0.0, |e| {
        -view.body.relief.0.min(0.0) * f64::from(e.max(0.0)) * view.vertical
    })
}

/// Uniforms of the globe base, as `globe.wgsl` reads them
#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct GlobeUniforms {
    matrix: [f32; 16],
    east: [f32; 4],
    north: [f32; 4],
    up: [f32; 4],
    color: [f32; 4],
}

/// The globe base: `LON × LAT` patches of the shared `Grid` mesh, drawn instanced as one sphere of a plain color
pub struct GlobeBase {
    pipeline: wgpu::RenderPipeline,
    uniforms: wgpu::Buffer,
    group: wgpu::BindGroup,
    patches: wgpu::Buffer,
    /// Its color, RGB 0-1 (the alpha follows the globe factor, fading with it)
    pub color: [f32; 3],
    /// `prepare` set it to be drawn this frame
    drawn: bool,
}

impl GlobeBase {
    /// Its pipeline and patches; the mesh is the ground's `Grid`
    pub fn new(device: &wgpu::Device, (format, samples): (wgpu::TextureFormat, u32)) -> Self {
        let pi = std::f32::consts::PI;
        let lon = |i: usize| -pi + 2.0 * pi * i as f32 / LON as f32;
        let lat = |j: usize| pi / 2.0 - pi * j as f32 / LAT as f32;
        let patches: Vec<f32> = (0..LAT)
            .flat_map(|j| (0..LON).flat_map(move |i| [lon(i), lat(j), lon(i + 1), lat(j + 1)]))
            .collect();
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("globe"),
            source: wgpu::ShaderSource::Wgsl(include_str!("globe.wgsl").into()),
        });
        let (uniforms, layout, group) = render::uniforms(device, "globe", size_of::<GlobeUniforms>() as u64);
        let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("globe"),
            bind_group_layouts: &[Some(&layout)],
            immediate_size: 0,
        });
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("globe"),
            layout: Some(&layout),
            vertex: wgpu::VertexState {
                module: &module,
                entry_point: Some("vertex"),
                compilation_options: wgpu::PipelineCompilationOptions::default(),
                buffers: &[
                    Some(Grid::LAYOUT),
                    Some(wgpu::VertexBufferLayout {
                        array_stride: 16,
                        step_mode: wgpu::VertexStepMode::Instance,
                        attributes: &wgpu::vertex_attr_array![1 => Float32x4],
                    }),
                ],
            },
            fragment: Some(wgpu::FragmentState {
                module: &module,
                entry_point: Some("fragment"),
                compilation_options: wgpu::PipelineCompilationOptions::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format,
                    blend: Some(BLEND),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            // Clockwise on screen, the front faces: the far side culled
            primitive: wgpu::PrimitiveState {
                front_face: wgpu::FrontFace::Cw,
                cull_mode: Some(wgpu::Face::Back),
                ..Default::default()
            },
            depth_stencil: Some(render::no_depth()),
            multisample: render::multisample(samples),
            multiview_mask: None,
            cache: None,
        });

        Self {
            pipeline,
            uniforms,
            group,
            patches: device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("globe patches"),
                contents: bytemuck::cast_slice(&patches),
                usage: wgpu::BufferUsages::VERTEX,
            }),
            color: [0.80, 0.86, 0.90],
            drawn: false,
        }
    }

    /// Writes the uniforms of the frame; `depth`: how far under the datum it lies (pixels, `depth`)
    pub fn prepare(&mut self, queue: &wgpu::Queue, view: &View, depth: f64) {
        let g = &view.globe;

        self.drawn = g.factor > 0.0;
        if !self.drawn {
            return;
        }

        let axis = |v: glam::DVec3, w: f64| [v.x as f32, v.y as f32, v.z as f32, w as f32];
        let [r, gr, b] = self.color;

        queue.write_buffer(
            &self.uniforms,
            0,
            bytemuck::bytes_of(&GlobeUniforms {
                matrix: clip_matrix(&view.view_proj),
                east: axis(g.east, g.radius),
                north: axis(g.north, depth),
                up: axis(g.up, 0.0),
                color: [r, gr, b, g.factor as f32],
            }),
        );
    }

    /// Draws it if `prepare` set it to
    pub fn draw(&self, pass: &mut wgpu::RenderPass<'_>, grid: &Grid) {
        if !self.drawn {
            return;
        }
        pass.set_pipeline(&self.pipeline);
        pass.set_bind_group(0, &self.group, &[]);
        pass.set_vertex_buffer(0, grid.vertices.slice(..));
        pass.set_vertex_buffer(1, self.patches.slice(..));
        pass.set_index_buffer(grid.indices.slice(..), wgpu::IndexFormat::Uint16);
        pass.draw_indexed(0..Grid::FULL, 0, 0..(LON * LAT) as u32);
    }
}
