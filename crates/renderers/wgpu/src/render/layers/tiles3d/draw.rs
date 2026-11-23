//! The drawing half of a 3D Tiles layer on wgpu: its meshes and points listed by the scene
//! (`isard_scene::city::tiles3d`: the finest tiles, then their stand-in parents sorted by the stencil, a slot of
//! uniforms a tile) and encoded by `render::draw` with the materials' pipelines (`materials`); then their Gaussian
//! splats, the layer's own (blended back to front, over the depth of the rest), on the same groups.

use super::Tiles3dLayer;
#[cfg(feature = "webgl")]
use super::gpu::GpuMesh;
#[cfg(feature = "webgl")]
use super::materials;
#[cfg(feature = "webgl")]
use super::splats;
#[cfg(feature = "webgl")]
use crate::layer::Encode;
#[cfg(feature = "webgl")]
use crate::layer::FramePass;
#[cfg(feature = "webgl")]
use crate::render::Clippable;
use crate::render::Shared;
#[cfg(feature = "webgl")]
use crate::render::draw::groups;
#[cfg(feature = "webgl")]
use crate::render::shaders::{self, Shader};
#[cfg(target_arch = "wasm32")]
use crate::render::shared::mips::Mips;
use isard_core::draw::{Bindings, Draw, DrawList, Group, Resources};
use isard_scene::city::tiles3d::Tile;
use std::rc::Rc;

/// The pipelines of the engine's 3D Tiles layers past their meshes' materials: their splats', made with the first
pub struct Pipelines {
    /// Group 3 of the splats: their data (WebGPU and natively, the kernels')
    #[cfg_attr(not(target_arch = "wasm32"), expect(dead_code, reason = "the browser's uploads"))]
    pub splat_layout: wgpu::BindGroupLayout,
    /// The fallback's splats, sorted on the CPU and projected at each corner of their quads
    #[cfg(feature = "webgl")]
    splats: Clippable<wgpu::RenderPipeline>,
    /// The mipmaps of the bitmaps the browser decodes
    #[cfg(target_arch = "wasm32")]
    pub mips: Mips,
}

impl Pipelines {
    fn new(device: &wgpu::Device, queue: &wgpu::Queue, shared: &Shared) -> Self {
        #[cfg(feature = "webgl")]
        let materials = materials::Pipelines::of(device, queue, shared);
        // Sorted and projected by the kernels (WebGPU, natively), their layout shared
        #[cfg(not(feature = "webgl"))]
        let splat_layout = super::kernels::Kernels::of(device, queue, shared).data_layout.clone();
        #[cfg(feature = "webgl")]
        let splat_layout = splat_layout(device);
        #[cfg(feature = "webgl")]
        let module = shaders::module(
            device,
            &Shader::Tiles3d {
                projected: splats::PROJECTED,
            },
        );
        #[cfg(feature = "webgl")]
        let layer_layout = &materials.layer_layout;
        #[cfg(feature = "webgl")]
        let splats = {
            let layout = shared.pipeline_layout(
                device,
                "3d tiles splats",
                &[layer_layout, &materials.tile_layout, &splat_layout],
            );
            let device = device.clone();
            let (format, multisample) = (shared.format, shared.multisample(false));

            Clippable::new(move |clipped| splat_pipeline(&device, (&module, &layout), (format, multisample), clipped))
        };

        Self {
            splat_layout,
            #[cfg(feature = "webgl")]
            splats,
            #[cfg(target_arch = "wasm32")]
            mips: Mips::new(device),
        }
    }

    /// The pipelines of the engine's 3D Tiles layers, made with the first
    pub fn of(device: &wgpu::Device, queue: &wgpu::Queue, shared: &Shared) -> Rc<Self> {
        shared
            .tiles3d
            .get_or_init(|| Rc::new(Self::new(device, queue, shared)))
            .clone()
    }
}

/// The fallback's splats' pipeline, `clipped` cut by the clipping volume, into the frame (`format`, `multisample`):
/// blended (premultiplied), tested against the depth and the tiles' levels without writing them
#[cfg(feature = "webgl")]
fn splat_pipeline(
    device: &wgpu::Device,
    (module, layout): (&wgpu::ShaderModule, &wgpu::PipelineLayout),
    (format, multisample): (wgpu::TextureFormat, wgpu::MultisampleState),
    clipped: bool,
) -> wgpu::RenderPipeline {
    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("3d tiles splats"),
        layout: Some(layout),
        vertex: wgpu::VertexState {
            module,
            entry_point: Some("vertex_splat"),
            compilation_options: wgpu::PipelineCompilationOptions {
                constants: &[crate::render::clip_constant(clipped)],
                ..Default::default()
            },
            buffers: &[Some(wgpu::VertexBufferLayout {
                array_stride: 4,
                step_mode: wgpu::VertexStepMode::Instance,
                attributes: &wgpu::vertex_attr_array![0 => Uint32],
            })],
        },
        fragment: Some(wgpu::FragmentState {
            module,
            entry_point: Some("fragment_splat"),
            compilation_options: wgpu::PipelineCompilationOptions::default(),
            targets: &[Some(wgpu::ColorTargetState {
                format,
                blend: Some(wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING),
                write_mask: wgpu::ColorWrites::ALL,
            })],
        }),
        primitive: wgpu::PrimitiveState {
            topology: wgpu::PrimitiveTopology::TriangleStrip,
            ..Default::default()
        },
        depth_stencil: Some(wgpu::DepthStencilState {
            format: crate::gpu::DEPTH,
            depth_write_enabled: Some(false),
            depth_compare: Some(wgpu::CompareFunction::LessEqual),
            stencil: crate::render::draw::steps::stencil(isard_core::draw::material::Stencil::Leveled),
            bias: wgpu::DepthBiasState::default(),
        }),
        multisample,
        multiview_mask: None,
        cache: None,
    })
}

/// The layout of the fallback's splats' group (3: their data, read by the vertex shader)
#[cfg(feature = "webgl")]
fn splat_layout(device: &wgpu::Device) -> wgpu::BindGroupLayout {
    device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("3d tiles splats"),
        entries: &[wgpu::BindGroupLayoutEntry {
            binding: 1,
            visibility: wgpu::ShaderStages::VERTEX,
            ty: wgpu::BindingType::Texture {
                sample_type: wgpu::TextureSampleType::Uint,
                view_dimension: wgpu::TextureViewDimension::D2,
                multisampled: false,
            },
            count: None,
        }],
    })
}

/// What the splats of the tile drawn `k`-th bind: the tile's mesh, its layer's group (1) and the offset of its slot,
/// its group (2), its stencil reference (the WebGL2 fallback, which draws them in the frame's pass)
#[cfg(feature = "webgl")]
struct SplatGroups<'a> {
    mesh: &'a GpuMesh,
    layer: wgpu::BindGroup,
    offset: u32,
    tile: wgpu::BindGroup,
    reference: u8,
}

impl Tiles3dLayer {
    #[cfg(feature = "webgl")]
    /// What the splats of the tile drawn `k`-th bind; None while one of them is not there
    fn splat_groups(&self, shared: &Shared, k: usize) -> Option<SplatGroups<'_>> {
        let scene = &self.draws.scene;
        let (tile, reference) = scene.drawn_at(k)?;
        let mesh = self.tiles.content(tile)?;
        let layer = scene.layer_group(k)?;

        Some(SplatGroups {
            mesh,
            offset: layer.offset.unwrap_or(0),
            layer: groups::tiles3d_layer(shared, &layer)?,
            tile: groups::tiles3d_tile(shared, &scene.tile_group(k, &mesh.tile))?,
            reference,
        })
    }

    /// Records the frame's meshes, points and splats (`render::draw`, the stencil the layer's own: each tile with its
    /// level); the splats drawn off the frame laid over it, the fallback's drawn here
    #[cfg(feature = "webgl")]
    pub(super) fn encode_draws(&self, frame: &mut FramePass<'_>, encode: &Encode) {
        crate::layer::encode_list(frame, self.listed(), encode);
        if !self.draws.splatted.is_empty() {
            self.encode_fallback_splats(frame.render(), encode);
        }
    }

    /// Records the fallback's splats in the frame's pass, the farthest tiles first, each with its level
    #[cfg(feature = "webgl")]
    fn encode_fallback_splats(&self, pass: &mut wgpu::RenderPass<'_>, encode: &Encode) {
        pass.set_bind_group(0, encode.view_group, &[]);
        pass.set_pipeline(self.tiles.backend.pipelines.splats.get(encode.clipped));
        for &k in &self.draws.splatted {
            let Some(bound) = self.splat_groups(encode.shared, k) else {
                continue;
            };

            pass.set_bind_group(1, &bound.layer, &[bound.offset]);
            pass.set_bind_group(2, &bound.tile, &[]);
            pass.set_stencil_reference(u32::from(bound.reference));
            // A file's pieces in their order, the farthest first (`sort_splats`)
            for piece in &bound.mesh.extra.0 {
                pass.set_bind_group(3, &piece.group, &[]);
                pass.set_vertex_buffer(0, piece.order.slice(..));
                pass.draw(0..4, 0..piece.count);
            }
        }
    }

    /// Its tiles' content by their index in the tree, as the scene's draws read it
    fn tile(&self, tile: usize) -> Option<&Tile> {
        self.tiles.content(tile).map(|content| &content.tile)
    }

    /// The scene's list of the frame and what its handles name: the tiles' meshes and points
    pub(super) fn listed(&self) -> (&DrawList, &dyn crate::render::draw::Resources) {
        (self.draws.scene.list(), self)
    }
}

/// The groups of the scene's dispatches: its splats' sort and projection (`kernels::encode`)
impl isard_core::draw::compute::Dispatched for Tiles3dLayer {
    fn groups(
        &self,
        dispatch: &isard_core::draw::compute::Dispatch,
    ) -> Option<[Group<'_>; isard_core::draw::compute::KERNEL_GROUPS]> {
        let scene = &self.draws.scene;

        scene.dispatch_groups(dispatch, self.tile(scene.dispatch_tile(dispatch)?)?)
    }
}

impl Resources for Tiles3dLayer {
    fn mesh(&self, draw: &Draw) -> Option<isard_core::draw::Mesh<'_>> {
        self.draws.scene.mesh(draw, |tile| self.tile(tile))
    }

    fn bindings(&self, draw: &Draw) -> Option<Bindings<'_>> {
        self.draws.scene.bindings(draw, |tile| self.tile(tile))
    }

    fn offscreen(&self, _: &isard_core::draw::DrawList) -> Option<isard_core::draw::graph::Target<'_>> {
        self.draws.scene.target()
    }
}
