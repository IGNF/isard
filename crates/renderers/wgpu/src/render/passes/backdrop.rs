//! What is drawn behind and under the tiles, before them, on wgpu: the scene's backdrop (`isard_scene::backdrop`:
//! space behind the globe, the plane's atmosphere, the globe's sphere under the tiles), its pipelines made from its
//! materials' description (`Material::Space`, `Atmosphere`, `Globe`), its groups from its own; over the sphere, the
//! raster layers' polar caps (`raster::caps`, `caps.wgsl`): each pole's image on a disc of the sphere at the datum,
//! past Web Mercator's tiles.

use crate::render::draw::groups;
use crate::render::draw::steps::{self, Steps};
use crate::render::layers::raster::caps::{self, Caps};
use crate::render::shaders::{self, Shader};
use crate::render::shared::grid::Grid;
use crate::render::{self, BLEND, Shared};
use isard_core::draw::{Bindings, Material, Pass, Resources};
use isard_core::mesh::tile_grid;
use isard_scene::backdrop;
use isard_scene::ground;
use std::rc::Rc;
use wgpu::util::DeviceExt;

/// Patches of a polar cap, around the pole: their outer edge as round as the tiles' it meets (a chord of 1.4°)
const CAP_PATCHES: u32 = 16;
/// From Web Mercator's last latitude to the pole (radians), as `caps.wgsl`'s `CAP`; drawn a little wider, under the
/// tiles' edge (drawn after it): no crack between their vertices and the cap's shows the globe's color
const CAP: f32 = 0.086_374_1;
const CAP_REACH: f32 = 1.01;

/// The backdrop's materials, in the order it draws them
const MATERIALS: [Material; 3] = [Material::Atmosphere, Material::Space, Material::Globe];

/// The scene's backdrop (which it derefs to) on wgpu, and the raster layers' polar caps
pub struct Backdrop {
    scene: backdrop::Backdrop,
    /// The pipelines of `MATERIALS`, their one group their uniforms (`layout`)
    steps: Steps,
    layout: wgpu::BindGroupLayout,
    /// The caps' pipeline and patches (the north's, then the south's)
    caps: wgpu::RenderPipeline,
    cap_patches: wgpu::Buffer,
}

impl std::ops::Deref for Backdrop {
    type Target = backdrop::Backdrop;

    fn deref(&self) -> &backdrop::Backdrop {
        &self.scene
    }
}

impl std::ops::DerefMut for Backdrop {
    fn deref_mut(&mut self) -> &mut backdrop::Backdrop {
        &mut self.scene
    }
}

impl Backdrop {
    /// Its pipelines, drawing into the engine's frame; the sphere drawn as instances of the ground's `grid`
    pub fn new(shared: &Shared, grid: Rc<ground::Grid>) -> Self {
        let device = shared.memory.device();
        let layout = render::uniform_layout(device, "backdrop");
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("backdrop"),
            bind_group_layouts: &[Some(&layout)],
            immediate_size: 0,
        });
        let pi = std::f32::consts::PI;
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
            scene: backdrop::Backdrop::new(&shared.memory, grid),
            steps: Steps::new(device, shared, pipeline_layout, ("backdrop", &MATERIALS)),
            caps: caps_pipeline(shared, &layout),
            layout,
            cap_patches: device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("cap patches"),
                contents: bytemuck::cast_slice(&cap_patches),
                usage: wgpu::BufferUsages::VERTEX,
            }),
        }
    }

    /// Draws the frame's backdrop (`backdrop::Backdrop::prepare`): each draw of its list with its pipeline, its
    /// uniforms' group and its mesh (none for a triangle over the screen)
    pub fn draw(&self, pass: &mut wgpu::RenderPass<'_>, shared: &Shared) {
        let objects = shared.memory.objects();
        let list = self.scene.list();

        for draw in list.runs().flat_map(|(_, draws)| draws) {
            let (Some(pipeline), Some(mesh), Some(Bindings::Own { group: uniforms })) = (
                self.steps.get(draw.material, Pass::Color, false).first(),
                self.scene.mesh(draw),
                self.scene.bindings(draw),
            ) else {
                continue;
            };

            pass.set_pipeline(pipeline);
            pass.set_bind_group(0, &groups::own_uniforms(shared, &self.layout, &uniforms), &[]);
            match (mesh.vertices, mesh.indices, mesh.instances) {
                (Some(vertices), Some(indices), Some(instances)) => {
                    pass.set_vertex_buffer(0, objects.buffer(vertices).slice(..));
                    pass.set_index_buffer(objects.buffer(indices).slice(..), wgpu::IndexFormat::Uint32);
                    pass.set_vertex_buffer(1, objects.buffer(instances).slice(..));
                    for span in list.spans(draw) {
                        pass.draw_indexed(span.first..span.end, 0, draw.instances.0..draw.instances.1);
                    }
                }
                _ => {
                    for span in list.spans(draw) {
                        pass.draw(span.vertices.0..span.vertices.1, span.first..span.end);
                    }
                }
            }
        }
    }

    /// Draws the raster layers' polar caps over the sphere, in the layers' order, those of their poles that arrived
    pub fn draw_caps<'a>(
        &self,
        pass: &mut wgpu::RenderPass<'_>,
        (shared, grid): (&Shared, &Grid),
        layers: impl Iterator<Item = &'a Caps>,
    ) {
        if !self.scene.sphere() {
            return;
        }

        let mut set = false;

        for caps in layers {
            if !set {
                let globe = isard_core::draw::Group::new(self.scene.globe_uniforms(), &[]);

                pass.set_pipeline(&self.caps);
                pass.set_bind_group(0, &groups::own_uniforms(shared, &self.layout, &globe), &[]);
                grid.bind(pass);
                pass.set_vertex_buffer(1, self.cap_patches.slice(..));
                set = true;
            }
            pass.set_bind_group(1, &caps.group, &[]);
            for (pole, ready) in caps.ready.iter().enumerate() {
                if *ready {
                    let first = pole as u32 * CAP_PATCHES;

                    pass.draw_indexed(0..tile_grid::FULL, 0, first..first + CAP_PATCHES);
                }
            }
        }
    }
}

/// The caps' pipeline: the sphere's patches (the globe's buffers, `Material::Globe`) with their images, blended over
/// the backdrop, neither testing nor writing the depth, the far side culled
fn caps_pipeline(shared: &Shared, layout: &wgpu::BindGroupLayout) -> wgpu::RenderPipeline {
    let device = shared.memory.device();
    let module = shaders::module(device, &Shader::Globe);
    let caps_layout = caps::layout(device);
    let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
        label: Some("globe caps"),
        bind_group_layouts: &[Some(layout), Some(&caps_layout)],
        immediate_size: 0,
    });
    let vertices = Material::Globe.vertices();
    let attributes: Vec<Vec<wgpu::VertexAttribute>> = vertices.buffers.iter().map(steps::attributes).collect();
    let buffers: Vec<Option<wgpu::VertexBufferLayout>> = vertices
        .buffers
        .iter()
        .zip(&attributes)
        .map(|(b, a)| Some(steps::buffer(b, a)))
        .collect();
    let (target, multisample) = (shared.target(), shared.multisample(false));

    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("globe caps"),
        layout: Some(&pipeline_layout),
        vertex: wgpu::VertexState {
            module: &module,
            entry_point: Some("vertex_cap"),
            compilation_options: wgpu::PipelineCompilationOptions::default(),
            buffers: &buffers,
        },
        fragment: Some(wgpu::FragmentState {
            module: &module,
            entry_point: Some("fragment_cap"),
            compilation_options: wgpu::PipelineCompilationOptions::default(),
            targets: &[Some(wgpu::ColorTargetState {
                format: target.0,
                blend: Some(BLEND),
                write_mask: wgpu::ColorWrites::ALL,
            })],
        }),
        primitive: steps::primitive(&vertices),
        depth_stencil: Some(render::no_depth()),
        multisample,
        multiview_mask: None,
        cache: None,
    })
}
