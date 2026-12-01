//! What is drawn behind and under the tiles, before them, on wgpu: the scene's backdrop (`isard_scene::backdrop`:
//! space behind the globe, the plane's atmosphere, the globe's sphere under the tiles), drawn from its list by the
//! frame graph, its pipelines made from its materials' description (`Material::Space`, `Atmosphere`, `Globe`:
//! `Pipelines`), its groups from its own (`Bindings::Own`); over the sphere, the
//! raster layers' polar caps (`raster::caps`, `caps.wgsl`): each pole's image on a disc of the sphere at the datum,
//! past Web Mercator's tiles.

use crate::render::draw::groups;
use crate::render::draw::steps::Steps;
use crate::render::layers::raster::caps::{self, Caps};
use crate::render::shaders;
use crate::render::shared::grid::Grid;
use crate::render::{self, Shared};
use isard_core::mesh::tile_grid;
use isard_graphic_engine::renderer::draw::Material;
use isard_graphic_engine::shaders::Shader;
use isard_rhi::wgpu::pipeline::ALPHA;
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
static MATERIALS: [Material; 3] = [Material::Atmosphere, Material::Space, Material::Globe];

/// The pipelines of the backdrop's materials (`MATERIALS`, `Materials::backdrop`), their one group their uniforms
/// (`Bindings::Own`). A layout each, declaring its uniforms' size (`backdrop::uniforms_size`): one layout of an
/// undeclared size for the three had Firefox 146 check the globe's draw against the size of space's uniforms, drawn
/// just before under the same layout (144 bytes expected, the globe's 128 bound: nothing drawn)
pub struct Pipelines {
    /// Each material's steps and the layout of its group, in `MATERIALS`' order
    materials: [(Steps, wgpu::BindGroupLayout); 3],
}

impl Pipelines {
    /// Each material's steps, its group in a layout of its own
    fn new(device: &wgpu::Device, shared: &Shared) -> Self {
        Self {
            materials: MATERIALS.each_ref().map(|material| {
                let size = backdrop::uniforms_size(*material);
                let layout = render::uniform_layout(device, "backdrop", Some(size));
                let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                    label: Some("backdrop"),
                    bind_group_layouts: &[Some(&layout)],
                    immediate_size: 0,
                });
                let steps = Steps::new(
                    device,
                    shared,
                    pipeline_layout,
                    ("backdrop", std::slice::from_ref(material)),
                );

                (steps, layout)
            }),
        }
    }

    /// The steps of `material`, one of `MATERIALS`, and the layout of its group
    pub(crate) fn of(&self, material: Material) -> &(Steps, wgpu::BindGroupLayout) {
        let at = MATERIALS
            .iter()
            .position(|&m| m == material)
            .unwrap_or_else(|| unreachable!("a backdrop's material"));

        &self.materials[at]
    }
}

/// The scene's backdrop (which it derefs to) on wgpu, drawn from its list by the frame graph, and the raster layers'
/// polar caps
pub struct Backdrop {
    scene: backdrop::Backdrop,
    pipelines: Rc<Pipelines>,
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

        let pipelines = shared
            .materials
            .backdrop
            .get_or_init(|| Rc::new(Pipelines::new(device, shared)))
            .clone();

        Self {
            scene: backdrop::Backdrop::new(&shared.memory, grid),
            caps: caps_pipeline(shared, &pipelines.of(Material::Globe).1),
            pipelines,
            cap_patches: device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("cap patches"),
                contents: bytemuck::cast_slice(&cap_patches),
                usage: wgpu::BufferUsages::VERTEX,
            }),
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
                let globe = isard_rhi::memory::Group::new(self.scene.globe_uniforms(), &[]);
                let layout = &self.pipelines.of(Material::Globe).1;

                pass.set_pipeline(&self.caps);
                pass.set_bind_group(0, &groups::own_uniforms(shared, layout, &globe), &[]);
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
    use super::MATERIALS;
    use isard_scene::backdrop::uniforms_size;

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
        for material in MATERIALS {
            assert_eq!(
                declared(&material.shader().source()).map(u64::from),
                Some(uniforms_size(material)),
                "{material:?}"
            );
        }
    }
}
