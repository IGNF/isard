//! The drawing half of a 3D Tiles layer on wgpu: its meshes and points listed by the scene
//! (`isard_scene::city::tiles3d`: the finest tiles, then their stand-in parents sorted by the stencil, a slot of
//! uniforms a tile) and encoded by `render::draw` with the materials' pipelines (`materials`); then their Gaussian
//! splats, the layer's own (blended back to front, over the depth of the rest), on the same groups.

use super::Tiles3dLayer;
use super::gpu::{GpuMesh, GpuSplats};
use super::materials;
use super::splats;
use crate::layer::{Encode, Frame, FramePass, PassTimes};
#[cfg(feature = "webgl")]
use crate::render::Clippable;
use crate::render::Shared;
use crate::render::draw::groups;
use crate::render::shaders::{self, Shader};
use crate::render::shared::draped::DrapeStyle;
use crate::render::shared::loading::State;
#[cfg(target_arch = "wasm32")]
use crate::render::shared::mips::Mips;
use isard_core::draw::{Bindings, Draw, DrawList, Group, Resources};
use isard_scene::city::tiles3d::{BACKFILL_MAX, FINEST, Look, Ordered, Tile, TileDraws};
use std::rc::Rc;

/// The pipelines of the engine's 3D Tiles layers past their meshes' materials: their splats', made with the first
pub struct Pipelines {
    /// Group 3 of the splats: their data (WebGPU and natively, the kernels')
    pub splat_layout: wgpu::BindGroupLayout,
    /// The splats drawn off the frame's pass, then laid over it (WebGPU)
    alone: Option<splats::AlonePipelines>,
    /// The frame's format, the splats' own target's
    format: wgpu::TextureFormat,
    /// The fallback's splats, sorted on the CPU and projected at each corner of their quads
    #[cfg(feature = "webgl")]
    splats: Clippable<wgpu::RenderPipeline>,
    /// The mipmaps of the bitmaps the browser decodes
    #[cfg(target_arch = "wasm32")]
    pub mips: Mips,
}

impl Pipelines {
    fn new(device: &wgpu::Device, queue: &wgpu::Queue, shared: &Shared) -> Self {
        let materials = materials::Pipelines::of(device, queue, shared);
        // Sorted and projected by the kernels (WebGPU, natively), their layout shared
        #[cfg(not(feature = "webgl"))]
        let splat_layout = super::kernels::Kernels::of(device, queue, shared).data_layout.clone();
        #[cfg(feature = "webgl")]
        let splat_layout = splat_layout(device);
        let module = shaders::module(
            device,
            &Shader::Tiles3d {
                projected: splats::PROJECTED,
            },
        );
        let layer_layout = &materials.layer_layout;
        let frame_target = shared.color_target(false);
        let alone = splats::PROJECTED.then(|| {
            splats::AlonePipelines::new(
                device,
                &module,
                shared,
                (layer_layout, &splat_layout),
                (&frame_target, shared.multisample(false)),
            )
        });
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
            alone,
            format: shared.format,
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

/// A tile's splats, a piece a file (`addSplats`): each by the depth of its box's farthest corner along `direction` (a
/// capture's background, kilometres across, before the scene in front of it), then in the order they draw, the
/// farthest first (a few, by insertion)
fn order_pieces(pieces: &mut [GpuSplats], direction: [f32; 3]) {
    for piece in pieces.iter_mut() {
        let [lo, hi] = piece.bounds;

        piece.depth = (0..3)
            .map(|i| lo[i].mul_add(direction[i], 0.0).max(hi[i] * direction[i]))
            .sum();
    }
    for i in 1..pieces.len() {
        let mut j = i;

        while j > 0 && pieces[j - 1].depth < pieces[j].depth {
            pieces.swap(j - 1, j);
            j -= 1;
        }
    }
}

/// The layer's draws: the scene's list of its meshes and points, its splats
#[derive(Default)]
pub struct Draws {
    /// The tiles of the frame, their uniforms and the list of their meshes and points
    pub scene: TileDraws,
    /// The draws (their place in the frame's tiles) of the tiles with splats, the farthest first
    splatted: Vec<usize>,
    /// What the splats' sorting works in
    sorting: (Vec<u32>, tiles3d::vertices::SplatSorting),
    /// Tiles whose splats wait for a frame to be sorted (past `splats::BUDGET`)
    pub unsorted: bool,
    /// The splats' own target (WebGPU), while the layer draws some
    alone: Option<splats::Alone>,
}

impl Draws {
    /// The splats of the frame's tiles
    pub fn splats_drawn(&self, states: &crate::render::shared::loading::States<GpuMesh>) -> usize {
        let tiles: Vec<usize> = self.scene.drawn().map(|(tile, _)| tile).collect();

        self.splatted
            .iter()
            .filter_map(|&k| match states.get(*tiles.get(k)?) {
                Some(State::Ready(mesh)) => Some(
                    mesh.splats.iter().map(|s| s.count as usize).sum::<usize>()
                        + mesh.tile.splats.iter().map(|s| s.count as usize).sum::<usize>(),
                ),
                _ => None,
            })
            .sum()
    }
}

/// What the splats of the tile drawn `k`-th bind: the tile's mesh, its layer's group (1) and the offset of its slot,
/// its group (2), its stencil reference
struct SplatGroups<'a> {
    mesh: &'a GpuMesh,
    layer: wgpu::BindGroup,
    offset: u32,
    /// The fallback's, which draws them in the frame's pass (the scene's list draws the others)
    #[cfg_attr(not(feature = "webgl"), expect(dead_code, reason = "the WebGL2 fallback's"))]
    tile: wgpu::BindGroup,
    #[cfg_attr(not(feature = "webgl"), expect(dead_code, reason = "the WebGL2 fallback's"))]
    reference: u8,
}

impl Tiles3dLayer {
    /// The tiles of the frame to draw (the selected ones, then their stand-ins), their uniforms written and their
    /// draws listed by the scene, their splats sorted; `drape`: the raster draped on the layer
    pub(super) fn prepare_draws(
        &mut self,
        frame: &Frame,
        drape: Option<(&crate::render::layers::raster::RasterSource, DrapeStyle)>,
    ) {
        let mut draws = std::mem::take(&mut self.draws);
        let level = |i: usize| {
            let depth = (self.tree.nodes[i].depth + 1).min(u32::from(BACKFILL_MAX));

            (i, u8::try_from(depth).unwrap_or(BACKFILL_MAX))
        };
        // The stand-ins, then the tiles fading out, drawn as stand-ins too: only where the tiles replacing them (drawn
        // before) are not drawn yet
        let levels = self.selection.backfill.iter().map(|&i| level(i));
        let order = self
            .selection
            .draw
            .iter()
            .map(|&i| (i, FINEST))
            .chain(levels)
            .chain(self.fades.leaving().map(level))
            .filter_map(|(tile, reference)| {
                let Some(State::Ready(mesh)) = self.states.get(tile) else {
                    return None;
                };

                Some(Ordered {
                    tile,
                    reference,
                    content: &mesh.tile,
                    fade: self.fades.weight(tile),
                    table: drape.and_then(|_| self.tables.get(tile)?.as_ref()),
                })
            });
        let look = Look {
            color: self.color,
            opacity: self.opacity,
            facades: self.facades,
            point_size: self.point_size,
            colored: self.colored(),
            drape: drape.map(|(_, style)| style),
        };

        draws.scene.prepare(&frame.scene(), order, &look);
        self.sort_splats(frame, &mut draws);
        // Splats drawn off the frame's pass, single-sampled, hidden by the scene's depth (WebGPU)
        draws.alone = match (&self.pipelines.alone, frame.scene_depth) {
            (Some(pipelines), Some(depth)) if !draws.splatted.is_empty() => {
                let size = (
                    (frame.camera.width * frame.pixel_ratio).round() as u32,
                    (frame.camera.height * frame.pixel_ratio).round() as u32,
                );

                Some(splats::Alone::of(
                    frame.device,
                    pipelines,
                    draws.alone.take(),
                    (depth, size),
                    self.pipelines.format,
                ))
            }
            _ => None,
        };
        // Sorted and projected by the kernels (WebGPU, natively): drawn in the frame's list, unless off it
        if splats::PROJECTED {
            let tiles: Vec<usize> = draws.scene.drawn().map(|(tile, _)| tile).collect();
            let states = &self.states;
            let in_frame = draws.alone.is_none();

            draws
                .scene
                .list_splats(&frame.shared.memory, (&draws.splatted, in_frame), |k| {
                    match states.get(*tiles.get(k)?) {
                        Some(State::Ready(mesh)) => Some(&mesh.tile),
                        _ => None,
                    }
                });
        }
        self.draws = draws;
    }

    /// The tiles with splats, the farthest first; those the view turned from sorted again: on the GPU, in a worker, or
    /// here the nearest first, up to `splats::BUDGET` splats a frame (the others wait for the next)
    fn sort_splats(&mut self, frame: &Frame, draws: &mut Draws) {
        let view = frame.view;
        // Each tile's draw, depth (the clip w of its anchor) and view direction in its frame
        let mut by_depth: Vec<(usize, f64, [f32; 3])> = Vec::new();
        let tiles: Vec<usize> = draws.scene.drawn().map(|(tile, _)| tile).collect();

        for (k, &tile) in tiles.iter().enumerate() {
            let Some(State::Ready(mesh)) = self.states.get(tile) else {
                continue;
            };

            if mesh.splats.is_empty() && mesh.tile.splats.is_empty() {
                continue;
            }

            let row = (view.view_proj * view.ecef_matrix(mesh.tile.mesh.anchor)).row(3);

            by_depth.push((k, row.w, row.truncate().normalize_or_zero().as_vec3().to_array()));
        }
        by_depth.sort_by(|a, b| b.1.total_cmp(&a.1));

        let mut budget = splats::BUDGET;

        draws.unsorted = false;
        for &(k, _, direction) in by_depth.iter().rev() {
            let Some(State::Ready(mesh)) = tiles.get(k).and_then(|&tile| self.states.get_mut(tile)) else {
                continue;
            };

            // On WebGPU and natively, sorted on the GPU, as many as there are
            if splats::PROJECTED {
                mesh.prepare_splats(&frame.shared.memory, direction);
                continue;
            }
            order_pieces(&mut mesh.splats, direction);
            for piece in &mut mesh.splats {
                // The WebGL2 fallback's (WebGPU sorts on the GPU above: none of this in its module)
                #[cfg(target_arch = "wasm32")]
                if !splats::PROJECTED {
                    splats::receive(piece, frame.queue);
                }
                if !splats::turned(piece, direction) {
                    continue;
                }
                // In a worker when there is a pool: as many as there are, off this thread
                #[cfg(target_arch = "wasm32")]
                if !splats::PROJECTED
                    && let Some(loader) = &self.loader
                {
                    if piece.worker.is_none() {
                        piece.worker = splats::WorkerSort::new(loader, &self.splat_inbox);
                    }
                    if piece.worker.is_some() {
                        splats::sort_in_worker(piece, direction, &self.redraw);
                        continue;
                    }
                }
                if budget == 0 {
                    draws.unsorted = true;
                    continue;
                }
                splats::resort(piece, direction, frame.queue, &mut draws.sorting);
                budget = budget.saturating_sub(piece.count as usize);
            }
        }

        draws.splatted.clear();
        draws.splatted.extend(by_depth.into_iter().map(|(k, ..)| k));
    }

    /// What the splats of the tile drawn `k`-th bind; None while one of them is not there
    fn splat_groups(&self, shared: &Shared, k: usize) -> Option<SplatGroups<'_>> {
        let scene = &self.draws.scene;
        let (tile, reference) = scene.drawn_at(k)?;
        let Some(State::Ready(mesh)) = self.states.get(tile) else {
            return None;
        };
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
    pub(super) fn encode_draws(&self, frame: &mut FramePass<'_>, encode: &Encode) {
        crate::layer::encode_list(frame, self.listed(), encode);

        let draws = &self.draws;

        if draws.splatted.is_empty() {
            return;
        }

        let pass = frame.render();

        // Drawn off the frame already: laid over it; the fallback's drawn here
        if let (Some(alone), Some(laid)) = (&draws.alone, &self.pipelines.alone) {
            alone.compose(pass, laid);
        } else {
            #[cfg(feature = "webgl")]
            self.encode_fallback_splats(pass, encode);
        }
    }

    /// Records the fallback's splats in the frame's pass, the farthest tiles first, each with its level
    #[cfg(feature = "webgl")]
    fn encode_fallback_splats(&self, pass: &mut wgpu::RenderPass<'_>, encode: &Encode) {
        pass.set_bind_group(0, encode.view_group, &[]);
        pass.set_pipeline(self.pipelines.splats.get(encode.clipped));
        for &k in &self.draws.splatted {
            let Some(bound) = self.splat_groups(encode.shared, k) else {
                continue;
            };

            pass.set_bind_group(1, &bound.layer, &[bound.offset]);
            pass.set_bind_group(2, &bound.tile, &[]);
            pass.set_stencil_reference(u32::from(bound.reference));
            // A file's pieces in their order, the farthest first (`sort_splats`)
            for piece in &bound.mesh.splats {
                pass.set_bind_group(3, &piece.group, &[]);
                pass.set_vertex_buffer(0, piece.order.slice(..));
                pass.draw(0..4, 0..piece.count);
            }
        }
    }

    /// Records the sort and projection of the frame's splats (WebGPU, natively: the scene's dispatches), a compute
    /// pass before the frame's; then, hidden by the scene's depth, their drawing into their own target (the fallback
    /// projects them at each corner of their quads, in the frame's pass)
    pub(super) fn encode_projection(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        encode: &Encode,
        times: &mut PassTimes<'_, '_>,
    ) {
        let draws = &self.draws;

        if draws.splatted.is_empty() {
            return;
        }

        #[cfg(not(feature = "webgl"))]
        {
            let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                label: Some("3d tiles splats sort and projection"),
                timestamp_writes: times.compute(),
            });

            super::kernels::encode(&mut pass, (draws.scene.dispatches(), self), encode);
        }

        // Then drawn into their own target, back to front, the farthest tiles first
        let (Some(alone), Some(pipelines)) = (&draws.alone, &self.pipelines.alone) else {
            return;
        };
        let mut pass = alone.begin(encoder, pipelines, times.render());
        let objects = encode.shared.memory.objects();

        pass.set_bind_group(0, encode.view_group, &[]);
        for &k in &draws.splatted {
            let Some(bound) = self.splat_groups(encode.shared, k) else {
                continue;
            };

            pass.set_bind_group(1, &bound.layer, &[bound.offset]);
            for piece in &bound.mesh.tile.splats {
                let Some(projected) = &piece.projected else {
                    continue;
                };
                let data = groups::splats_data(
                    encode.shared,
                    &self.pipelines.splat_layout,
                    &Group::tables(&[Some(piece.data.object())]),
                );

                pass.set_bind_group(3, &data, &[]);
                pass.set_vertex_buffer(0, objects.buffer(projected).slice(..));
                pass.draw(0..4, 0..piece.count);
            }
        }
    }

    /// The page (or the application) gives its features' colors (`setTiles3dFeatureColors`)
    const fn colored(&self) -> bool {
        self.feature_colors.is_some()
    }

    /// Its tiles' content by their index in the tree, as the scene's draws read it
    fn content(&self, tile: usize) -> Option<&Tile> {
        match self.states.get(tile) {
            Some(State::Ready(mesh)) => Some(&mesh.tile),
            _ => None,
        }
    }

    /// The scene's list of the frame and what its handles name: the tiles' meshes and points
    pub(super) fn listed(&self) -> (&DrawList, &dyn crate::render::draw::Resources) {
        (self.draws.scene.list(), self)
    }
}

/// The groups of the scene's dispatches: its splats' sort and projection (`kernels::encode`)
impl isard_core::draw::compute::Dispatched for Tiles3dLayer {
    fn groups(&self, dispatch: &isard_core::draw::compute::Dispatch) -> Option<Vec<Group<'_>>> {
        let scene = &self.draws.scene;

        scene.dispatch_groups(dispatch, self.content(scene.dispatch_tile(dispatch)?)?)
    }
}

impl Resources for Tiles3dLayer {
    fn mesh(&self, draw: &Draw) -> Option<isard_core::draw::Mesh<'_>> {
        let scene = &self.draws.scene;

        scene.mesh_of(draw, self.content(scene.tile_of(draw)?)?)
    }

    fn bindings(&self, draw: &Draw) -> Option<Bindings<'_>> {
        let scene = &self.draws.scene;

        scene.bindings_of(draw, self.content(scene.tile_of(draw)?)?)
    }
}
