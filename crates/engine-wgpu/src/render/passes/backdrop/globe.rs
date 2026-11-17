//! Globe base: a plain sphere under the tiles, which fills the polar caps that Web Mercator tiles do not cover
//! (beyond 85°) and gives the globe its outline while tiles load. Drawn only in the globe projection, fading out with
//! it. Under relief it lies as deep as the body's lowest ground: at the datum, it would show its colour over a
//! canyon floor or a basin forming the horizon (Valles Marineris seen along its length).
//!
//! Over it, the raster layers' polar caps (`raster::caps`, `caps.wgsl`): each pole's image on a disc of the sphere at
//! the datum, past Web Mercator's tiles.

use crate::render::layers::raster::caps::{self, Caps};
use crate::render::shared::grid::Grid;
use crate::render::{self, BLEND, axis, clip_matrix};
use isard_core::view::camera::View;
use wgpu::util::DeviceExt;

/// Patches of the sphere: longitude × latitude, each one a `Grid` mesh
const LON: usize = 8;
const LAT: usize = 4;
/// Patches of a polar cap, around the pole: their outer edge as round as the tiles' it meets (a chord of 1.4°)
const CAP_PATCHES: u32 = 16;
/// From Web Mercator's last latitude to the pole (radians), as `caps.wgsl`'s `CAP`; drawn a little wider, under the
/// tiles' edge (drawn after it): no crack between their vertices and the cap's shows the globe's color
const CAP: f32 = 0.086_374_1;
const CAP_REACH: f32 = 1.01;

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
    /// The raster layers' polar caps, and their patches (the north's, then the south's)
    caps: wgpu::RenderPipeline,
    cap_patches: wgpu::Buffer,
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
        // One module for both: the caps' shader after the base's
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("globe"),
            source: wgpu::ShaderSource::Wgsl(concat!(include_str!("globe.wgsl"), include_str!("caps.wgsl")).into()),
        });
        let (uniforms, layout, group) = render::uniforms(device, "globe", size_of::<GlobeUniforms>() as u64);
        let target = (format, samples);
        let pipeline = sphere_pipeline(device, target, &module, &[&layout], ("vertex", "fragment"));
        let caps = sphere_pipeline(
            device,
            target,
            &module,
            &[&layout, &caps::layout(device)],
            ("vertex_cap", "fragment_cap"),
        );
        let half = pi / 2.0;
        let edge = half - CAP * CAP_REACH;
        let cap_patches: Vec<f32> = [(half, edge), (-edge, -half)]
            .into_iter()
            .flat_map(|(top, bottom)| {
                (0..CAP_PATCHES).flat_map(move |i| {
                    let lon = |i: u32| -pi + 2.0 * pi * i as f32 / CAP_PATCHES as f32;

                    [lon(i), top, lon(i + 1), bottom]
                })
            })
            .collect();

        Self {
            pipeline,
            caps,
            cap_patches: device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("cap patches"),
                contents: bytemuck::cast_slice(&cap_patches),
                usage: wgpu::BufferUsages::VERTEX,
            }),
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
        let globe = &view.globe;

        self.drawn = globe.factor > 0.0;
        if !self.drawn {
            return;
        }

        let [red, green, blue] = self.color;

        queue.write_buffer(
            &self.uniforms,
            0,
            bytemuck::bytes_of(&GlobeUniforms {
                matrix: clip_matrix(&view.view_proj),
                east: axis(globe.east, globe.radius),
                north: axis(globe.north, depth),
                up: axis(globe.up, 0.0),
                color: [red, green, blue, globe.factor as f32],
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

    /// Draws the raster layers' polar caps over it, in the layers' order, those of their poles that arrived
    pub fn draw_caps<'a>(&self, pass: &mut wgpu::RenderPass<'_>, grid: &Grid, layers: impl Iterator<Item = &'a Caps>) {
        if !self.drawn {
            return;
        }

        let mut set = false;

        for caps in layers {
            if !set {
                pass.set_pipeline(&self.caps);
                pass.set_bind_group(0, &self.group, &[]);
                pass.set_vertex_buffer(0, grid.vertices.slice(..));
                pass.set_vertex_buffer(1, self.cap_patches.slice(..));
                pass.set_index_buffer(grid.indices.slice(..), wgpu::IndexFormat::Uint16);
                set = true;
            }
            pass.set_bind_group(1, &caps.group, &[]);
            for (pole, ready) in caps.ready.iter().enumerate() {
                if *ready {
                    let first = pole as u32 * CAP_PATCHES;

                    pass.draw_indexed(0..Grid::FULL, 0, first..first + CAP_PATCHES);
                }
            }
        }
    }
}

/// A pipeline of the sphere's patches (the `Grid` mesh, a patch's bounds an instance), blended over the backdrop,
/// neither testing nor writing the depth: the base's, the caps'
fn sphere_pipeline(
    device: &wgpu::Device,
    (format, samples): (wgpu::TextureFormat, u32),
    module: &wgpu::ShaderModule,
    groups: &[&wgpu::BindGroupLayout],
    (vertex, fragment): (&str, &str),
) -> wgpu::RenderPipeline {
    let groups: Vec<_> = groups.iter().map(|&g| Some(g)).collect();
    let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
        label: Some("globe"),
        bind_group_layouts: &groups,
        immediate_size: 0,
    });

    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("globe"),
        layout: Some(&layout),
        vertex: wgpu::VertexState {
            module,
            entry_point: Some(vertex),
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
            module,
            entry_point: Some(fragment),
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
    })
}
