//! What is drawn behind and under the tiles, before them, on wgpu: the layers' backdrop (`isard_layers::backdrop`:
//! space behind the globe, the plane's atmosphere, the globe's sphere under the tiles), drawn from its list by the
//! frame graph through the renderer's `encode`; over the sphere, the raster layers' polar caps (`raster::caps`,
//! `caps.wgsl`): each pole's image on a disc of the sphere at the datum, past Web Mercator's tiles.

use crate::render::layers::raster::caps::{self, Caps};
use crate::render::shaders;
use crate::render::shared::grid::Grid;
use crate::render::{self, Shared};
use isard_graphic_engine::renderer::backdrop::uniforms_size;
use isard_graphic_engine::renderer::draw::Material;
use isard_graphic_engine::renderer::ground;
use isard_graphic_engine::scene::tile_grid;
use isard_graphic_engine::shaders::Shader;
use isard_layers::backdrop;
use isard_rhi::memory::Group;
use isard_rhi::wgpu::memory::GroupKey;
use isard_rhi::wgpu::pipeline::ALPHA;
use std::rc::Rc;
use wgpu::util::DeviceExt;

/// Patches of a polar cap, around the pole: their outer edge as round as the tiles' it meets (a chord of 1.4°)
const CAP_PATCHES: u32 = 16;
/// From Web Mercator's last latitude to the pole (radians), as `caps.wgsl`'s `CAP`; drawn a little wider, under the
/// tiles' edge (drawn after it): no crack between their vertices and the cap's shows the globe's color
const CAP: f32 = 0.086_374_1;
const CAP_REACH: f32 = 1.01;

/// The layers' backdrop (which it derefs to) on wgpu, drawn from its list by the frame graph, and the raster layers'
/// polar caps
pub struct Backdrop {
    scene: backdrop::Backdrop,
    /// The layout of the globe's group (0): its uniforms, declaring their size (`backdrop::uniforms_size`)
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

        let layout = render::uniform_layout(device, "backdrop", Some(uniforms_size(Material::Globe)));

        Self {
            scene: backdrop::Backdrop::new(&shared.memory, grid),
            caps: caps_pipeline(shared, &layout),
            layout,
            cap_patches: device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("cap patches"),
                contents: bytemuck::cast_slice(&cap_patches),
                usage: wgpu::BufferUsages::VERTEX,
            }),
        }
    }

    /// The group of the globe's uniforms (`group`: its own, kept by the memory while they live)
    fn globe_group(&self, shared: &Shared, group: &Group) -> wgpu::BindGroup {
        let uniforms = group
            .uniforms
            .unwrap_or_else(|| unreachable!("the globe's group is described with its uniforms"));
        let key = GroupKey {
            kind: "uniforms",
            layout: 0,
            own: uniforms.id(),
            owner: uniforms.object(),
            binds: group.objects,
        };

        shared.memory.group(key, |objects| {
            shared.memory.device().create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("uniforms"),
                layout: &self.layout,
                entries: &[wgpu::BindGroupEntry {
                    binding: 0,
                    resource: objects.buffer(uniforms).as_entire_binding(),
                }],
            })
        })
    }

    /// Draws the raster layers' polar caps over the sphere, in the layers' order, those of their poles that arrived
    pub fn draw_caps<'a>(
        &self,
        pass: &mut wgpu::RenderPass<'_>,
        (shared, grid): (&Shared, &Grid),
        layers: impl Iterator<Item = &'a Caps>,
    ) {
        if !self.scene.draws.draws_sphere() {
            return;
        }

        let mut set = false;

        for caps in layers {
            if !set {
                let globe = isard_rhi::memory::Group::new(self.scene.draws.globe_uniforms(), &[]);

                pass.set_pipeline(&self.caps);
                pass.set_bind_group(0, &self.globe_group(shared, &globe), &[]);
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
    let attributes: Vec<Vec<wgpu::VertexAttribute>> = vertices
        .buffers
        .iter()
        .map(isard_rhi::wgpu::pipeline::attributes)
        .collect();
    let buffers: Vec<Option<wgpu::VertexBufferLayout>> = vertices
        .buffers
        .iter()
        .zip(&attributes)
        .map(|(b, a)| Some(isard_rhi::wgpu::pipeline::buffer(b, a)))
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
                blend: Some(ALPHA),
                write_mask: wgpu::ColorWrites::ALL,
            })],
        }),
        primitive: isard_rhi::wgpu::pipeline::primitive(&vertices),
        depth_stencil: Some(render::no_depth()),
        multisample,
        multiview_mask: None,
        cache: None,
    })
}

#[cfg(test)]
mod tests {
    use isard_graphic_engine::renderer::backdrop::uniforms_size;
    use isard_graphic_engine::renderer::draw::Material;

    /// The bytes of the uniforms (group 0, binding 0) a module declares, as naga lays them out
    fn declared(source: &str) -> Option<u32> {
        let module = naga::front::wgsl::parse_str(source).expect("a backdrop's WGSL parses");

        module.global_variables.iter().find_map(|(_, global)| {
            global
                .binding
                .as_ref()
                .filter(|binding| binding.group == 0 && binding.binding == 0)
                .map(|_| module.types[global.ty].inner.size(module.to_ctx()))
        })
    }

    /// Each layout declares the size its shader reads: a struct grown on one side only fails here, not in a browser
    /// at its first draw
    #[test]
    fn each_backdrop_layout_declares_its_shader_s_uniforms() {
        for material in [Material::Atmosphere, Material::Space, Material::Globe] {
            assert_eq!(
                declared(&material.shader().source()).map(u64::from),
                Some(uniforms_size(material)),
                "{material:?}"
            );
        }
    }
}
