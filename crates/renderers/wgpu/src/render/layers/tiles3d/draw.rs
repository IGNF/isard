//! The drawing half of a 3D Tiles layer on wgpu: its meshes and points listed by the scene
//! (`isard_scene::city::tiles3d`: the finest tiles, then their stand-in parents sorted by the stencil, a slot of
//! uniforms a tile) and encoded by `render::draw` with the materials' pipelines (`materials`); then their Gaussian
//! splats, the layer's own (blended back to front, over the depth of the rest), on the same groups.

use super::Tiles3dLayer;
use super::gpu::{GpuMesh, GpuSplats};
use super::materials;
use super::splats;
use crate::layer::{Encode, Frame, FramePass, PassTimes};
use crate::render::draw::groups;
use crate::render::shaders::{self, Shader};
use crate::render::shared::draped::DrapeStyle;
use crate::render::shared::loading::State;
#[cfg(target_arch = "wasm32")]
use crate::render::shared::mips::Mips;
use crate::render::{Clippable, Shared};
use isard_core::draw::{Bindings, Draw, DrawList, Resources};
use isard_scene::city::tiles3d::{BACKFILL_MAX, FINEST, Look, Ordered, Tile, TileDraws};
use std::rc::Rc;

/// The pipelines of the engine's 3D Tiles layers past their meshes' materials: their splats', made with the first
pub struct Pipelines {
    /// Group 3 of the splats: their data
    pub splat_layout: wgpu::BindGroupLayout,
    /// Group 2 of the splats' projection (WebGPU): a tile's order, its splats projected
    pub projection_layout: Option<wgpu::BindGroupLayout>,
    /// The splats' sort on the GPU (WebGPU)
    pub sort: Option<splats::GpuSort>,
    /// The splats drawn off the frame's pass, then laid over it (WebGPU)
    alone: Option<splats::AlonePipelines>,
    /// The frame's format, the splats' own target's
    format: wgpu::TextureFormat,
    splats: Clippable<SplatPipelines>,
    /// The mipmaps of the bitmaps the browser decodes
    #[cfg(target_arch = "wasm32")]
    pub mips: Mips,
}

impl Pipelines {
    fn new(device: &wgpu::Device, queue: &wgpu::Queue, shared: &Shared) -> Self {
        let materials = materials::Pipelines::of(device, queue, shared);
        let splat_layout = splat_layout(device);
        let module = shaders::module(
            device,
            &Shader::Tiles3d {
                projected: splats::PROJECTED,
            },
        );
        let layer_layout = &materials.layer_layout;
        let splat_pipeline_layout = shared.pipeline_layout(
            device,
            "3d tiles splats",
            &[layer_layout, &materials.tile_layout, &splat_layout],
        );
        let projection_layout = splats::PROJECTED.then(|| splats::projection_layout(device));
        let projection_pipeline_layout = projection_layout.as_ref().map(|projection| {
            shared.pipeline_layout(
                device,
                "3d tiles splats projection",
                &[layer_layout, projection, &splat_layout],
            )
        });
        let sort =
            splats::PROJECTED.then(|| splats::GpuSort::new(device, &module, shared, (layer_layout, &splat_layout)));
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
        let for_splats = device.clone();
        let (format, multisample) = (shared.format, shared.multisample(false));
        let splats = Clippable::new(move |clipped| {
            SplatPipelines::new(
                &for_splats,
                (&module, &splat_pipeline_layout, projection_pipeline_layout.as_ref()),
                (format, multisample),
                clipped,
            )
        });

        Self {
            splat_layout,
            projection_layout,
            sort,
            alone,
            format: shared.format,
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

/// The pipelines of the splats
struct SplatPipelines {
    /// Blended (premultiplied), tested against the depth and the tiles' levels without writing them
    splats: wgpu::RenderPipeline,
    /// Their projection, a compute pass before the frame's (WebGPU)
    project: Option<wgpu::ComputePipeline>,
}

impl SplatPipelines {
    /// The splats' pipelines, `clipped` cut by the clipping volume, into the frame (`format`, `multisample`)
    fn new(
        device: &wgpu::Device,
        (module, layout, projection_layout): (
            &wgpu::ShaderModule,
            &wgpu::PipelineLayout,
            Option<&wgpu::PipelineLayout>,
        ),
        (format, multisample): (wgpu::TextureFormat, wgpu::MultisampleState),
        clipped: bool,
    ) -> Self {
        let splats = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("3d tiles splats"),
            layout: Some(layout),
            vertex: wgpu::VertexState {
                module,
                entry_point: Some(if splats::PROJECTED {
                    "vertex_projected"
                } else {
                    "vertex_splat"
                }),
                compilation_options: wgpu::PipelineCompilationOptions {
                    constants: &[crate::render::clip_constant(clipped)],
                    ..Default::default()
                },
                buffers: &[Some(if splats::PROJECTED {
                    splats::PROJECTED_VERTICES
                } else {
                    wgpu::VertexBufferLayout {
                        array_stride: 4,
                        step_mode: wgpu::VertexStepMode::Instance,
                        attributes: &wgpu::vertex_attr_array![0 => Uint32],
                    }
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
        });
        let project = projection_layout.map(|layout| {
            device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
                label: Some("3d tiles splats projection"),
                layout: Some(layout),
                module,
                entry_point: Some("project"),
                compilation_options: wgpu::PipelineCompilationOptions {
                    constants: &[crate::render::clip_constant(clipped)],
                    ..Default::default()
                },
                cache: None,
            })
        });

        Self { splats, project }
    }
}

/// The layout of the splats' group (3: their data, read by the vertex shader, or the projection's compute)
fn splat_layout(device: &wgpu::Device) -> wgpu::BindGroupLayout {
    device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("3d tiles splats"),
        entries: &[wgpu::BindGroupLayoutEntry {
            binding: 0,
            visibility: if splats::PROJECTED {
                wgpu::ShaderStages::COMPUTE
            } else {
                wgpu::ShaderStages::VERTEX
            },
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
                Some(State::Ready(mesh)) => Some(mesh.splats.iter().map(|s| s.count as usize).sum::<usize>()),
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
    tile: wgpu::BindGroup,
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
            colored: cfg!(target_arch = "wasm32") && self.colored(),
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

            if mesh.splats.is_empty() {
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

            if let Some(layout) = &self.pipelines.projection_layout {
                mesh.project_splats(frame.device, layout);
            }
            order_pieces(&mut mesh.splats, direction);
            // On WebGPU, sorted on the GPU, as many as there are
            if let Some(sort) = &self.pipelines.sort {
                mesh.sort_splats_on_gpu(direction, (frame.device, frame.queue), sort);
                continue;
            }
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

    /// Records the frame's meshes then their points (`render::draw`, the stencil the layer's own: each tile with its
    /// level), then their splats
    pub(super) fn encode_draws(&self, frame: &mut FramePass<'_>, encode: &Encode) {
        crate::layer::encode_list(frame, self.listed(), encode);

        let draws = &self.draws;

        if draws.splatted.is_empty() {
            return;
        }

        let pass = frame.render();

        // Drawn off the frame already: laid over it
        if let (Some(alone), Some(laid)) = (&draws.alone, &self.pipelines.alone) {
            alone.compose(pass, laid);

            return;
        }
        pass.set_bind_group(0, encode.view_group, &[]);
        pass.set_pipeline(&self.pipelines.splats.get(encode.clipped).splats);
        for &k in &draws.splatted {
            let Some(bound) = self.splat_groups(encode.shared, k) else {
                continue;
            };

            pass.set_bind_group(1, &bound.layer, &[bound.offset]);
            pass.set_bind_group(2, &bound.tile, &[]);
            pass.set_stencil_reference(u32::from(bound.reference));
            // A file's pieces in their order, the farthest first (`sort_splats`)
            for piece in &bound.mesh.splats {
                pass.set_bind_group(3, &piece.group, &[]);
                match &piece.projection {
                    Some(projection) => pass.set_vertex_buffer(0, projection.buffer.slice(..)),
                    None if splats::PROJECTED => continue,
                    None => pass.set_vertex_buffer(0, piece.order.slice(..)),
                }
                pass.draw(0..4, 0..piece.count);
            }
        }
    }

    /// Records the projection of the frame's splats (WebGPU), a compute pass before the frame's
    pub(super) fn encode_projection(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        encode: &Encode,
        times: &mut PassTimes<'_, '_>,
    ) {
        let draws = &self.draws;
        let Some(project) = &self.pipelines.splats.get(encode.clipped).project else {
            return;
        };

        if draws.splatted.is_empty() {
            return;
        }

        let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
            label: Some("3d tiles splats projection"),
            timestamp_writes: times.compute(),
        });

        pass.set_pipeline(project);
        pass.set_bind_group(0, encode.view_group, &[]);
        for &k in &draws.splatted {
            let Some(bound) = self.splat_groups(encode.shared, k) else {
                continue;
            };

            pass.set_bind_group(1, &bound.layer, &[bound.offset]);
            for piece in &bound.mesh.splats {
                splats::dispatch(&mut pass, piece, (project, self.pipelines.sort.as_ref()));
            }
        }
        drop(pass);

        // Then drawn into their own target, back to front, the farthest tiles first
        let (Some(alone), Some(pipelines)) = (&draws.alone, &self.pipelines.alone) else {
            return;
        };
        let mut pass = alone.begin(encoder, pipelines, times.render());

        pass.set_bind_group(0, encode.view_group, &[]);
        for &k in &draws.splatted {
            let Some(bound) = self.splat_groups(encode.shared, k) else {
                continue;
            };

            pass.set_bind_group(1, &bound.layer, &[bound.offset]);
            for piece in &bound.mesh.splats {
                let Some(projection) = &piece.projection else {
                    continue;
                };

                pass.set_bind_group(3, &piece.group, &[]);
                pass.set_vertex_buffer(0, projection.buffer.slice(..));
                pass.draw(0..4, 0..piece.count);
            }
        }
    }

    /// The page gives its features' colors (`setTiles3dFeatureColors`): none natively
    #[cfg(target_arch = "wasm32")]
    const fn colored(&self) -> bool {
        self.feature_colors.is_some()
    }

    /// The page gives its features' colors: none natively
    #[cfg(not(target_arch = "wasm32"))]
    #[expect(clippy::unused_self, reason = "the browser's answer is the layer's")]
    const fn colored(&self) -> bool {
        false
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
