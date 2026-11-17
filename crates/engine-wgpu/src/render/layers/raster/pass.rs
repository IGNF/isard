//! The raster pass: a stack of up to `STACK` sources drawn in one instanced call. The draws of a frame are recorded
//! first (`draw`), their instances and uniforms uploaded together (`upload`), then encoded in the frame's order
//! (`encode`): a buffer written during a frame holds its last content for every draw of it

use super::{INSTANCE, RasterSource, STACK, TILE_PX, VERTEX};
use crate::gpu::DEPTH;
use crate::render::shared::grid::Grid;
use crate::render::shared::view;
use glam::DVec2;
use isard_core::raster::cache::Sample;
use isard_core::view::camera::View;
use isard_core::view::tiles::{self, TileId};
use std::collections::HashSet;
use std::ops::Range;

/// The deepest tiles of the relief's ground drawn alone (no raster layer): as a raster layer's, past which the tiles
/// only grow smaller than the relief's own detail
const GROUND_MAX_Z: u8 = 20;
/// Levels a tile of the relief round a viewshed's observers is split at most where the frame's covers part of it
const AROUND_SPLITS: u8 = 3;

/// Bytes of an instance
const INSTANCE_STRIDE: u64 = (INSTANCE * 4) as u64;

/// The instance attributes: the rects (locations 1, 2), then per layer its uv, its stand-in's and its slots (3 each),
/// then the heights (15)
const ATTRIBUTES: [wgpu::VertexAttribute; 3 + 3 * STACK] = attributes();

const fn attributes() -> [wgpu::VertexAttribute; 3 + 3 * STACK] {
    const fn at(format: wgpu::VertexFormat, offset: u64, shader_location: u32) -> wgpu::VertexAttribute {
        wgpu::VertexAttribute {
            format,
            offset,
            shader_location,
        }
    }

    let (x4, x3) = (wgpu::VertexFormat::Float32x4, wgpu::VertexFormat::Float32x3);
    let mut out = [at(x4, 0, 1); 3 + 3 * STACK];

    out[1] = at(x4, 16, 2);

    // A layer's 11 floats, after the two rects
    let layer_bytes = 11 * 4;
    let mut layer = 0;

    while layer < STACK {
        let base = 32 + layer as u64 * layer_bytes;
        let location = 3 + 3 * layer as u32;

        out[2 + 3 * layer] = at(x4, base, location);
        out[3 + 3 * layer] = at(x4, base + 16, location + 1);
        out[4 + 3 * layer] = at(x3, base + 32, location + 2);
        layer += 1;
    }
    out[2 + 3 * STACK] = at(x4, 32 + STACK as u64 * layer_bytes, 15);

    out
}

/// The vertex buffers of the ground's pipelines: the grid, then the instances
pub const VERTEX_BUFFERS: [Option<wgpu::VertexBufferLayout<'static>>; 2] = [
    Some(Grid::LAYOUT),
    Some(wgpu::VertexBufferLayout {
        array_stride: INSTANCE_STRIDE,
        step_mode: wgpu::VertexStepMode::Instance,
        attributes: &ATTRIBUTES,
    }),
];

/// The uniforms of a draw, as `vertex.wgsl` and `compose.wgsl` read them
#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct StackUniforms {
    opacity: [f32; 4],
    saturation: [f32; 4],
    clip: [f32; 8],
    fog: [f32; 4],
    range: [f32; 4],
}

/// The uniforms of each draw lie this far apart in their buffer (the offset alignment of uniform bindings)
const UNIFORM_STRIDE: u64 = 256;

/// A draw recorded this frame: its instances in the frame's, its uniforms, its pools, in relief or flat
struct Draw {
    first: u32,
    count: u32,
    lifted: bool,
    uniforms: StackUniforms,
    pools: [wgpu::TextureView; STACK],
    heights: wgpu::TextureView,
    /// Mercator bounds of its tiles, in instance order: the ground layers draw again those in their bounds
    tiles: Vec<(DVec2, DVec2)>,
    /// Its tiles, in instance order
    ids: Vec<TileId>,
    /// The relief round a viewshed's observers (`draw_around`): drawn in their cubes alone, not in the frame
    around: bool,
    /// In the observers' cubes, the runs of its tiles drawn: those the relief round them refines left out (None: all)
    kept: Option<Vec<Range<u32>>>,
    /// Made by `upload`
    group: Option<wgpu::BindGroup>,
}

/// Draws stacks of raster sources: the tiles of the finest one, each composited with what the others have on its area
pub struct RasterPass {
    /// Over the plane or the sphere, the far side culled; in relief, depth tested and written, both faces (the skirts)
    flat: wgpu::RenderPipeline,
    lifted: wgpu::RenderPipeline,
    /// The relief's depth alone, into a scene's depth (the sun's map, the camera's), and into the picking pass
    depth: wgpu::RenderPipeline,
    pick_depth: wgpu::RenderPipeline,
    layout: wgpu::BindGroupLayout,
    sampler: wgpu::Sampler,
    /// Bound without relief, and for the ground drawn alone
    empty_heights: wgpu::TextureView,
    empty_tiles: wgpu::TextureView,
    instances: wgpu::Buffer,
    uniforms: wgpu::Buffer,
    /// The instances of the frame's draws
    data: Vec<f32>,
    draws: Vec<Draw>,
    /// The tiles of the frame's relief (its lifted draws'): the relief round a viewshed's observers fills the rest
    drawn: HashSet<TileId>,
    /// The tiles of the last ground drawn alone, which the next one's selection holds to
    ground: tiles::Previous,
}

/// The frame and the time of a draw, for the tiles' least recently used order and their fade-in
#[derive(Clone, Copy)]
pub struct Clock {
    pub frame: u64,
    /// The time (ms)
    pub now: f64,
    /// Fade-in duration (ms); 0: at once
    pub fade_ms: f64,
}

impl RasterPass {
    /// Both pipelines, drawing into the frame (its format and samples a pixel), the view read from `view_layout`
    pub fn new(device: &wgpu::Device, target: (wgpu::TextureFormat, u32), view_layout: &wgpu::BindGroupLayout) -> Self {
        let layout = bind_group_layout(device);
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("ground"),
            source: wgpu::ShaderSource::Wgsl(
                format!("{}\n{VERTEX}\n{}", view::WGSL, include_str!("compose.wgsl")).into(),
            ),
        });
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("raster"),
            bind_group_layouts: &[Some(view_layout), Some(&layout)],
            immediate_size: 0,
        });

        Self {
            flat: pipeline(device, &pipeline_layout, &module, target, false),
            lifted: pipeline(device, &pipeline_layout, &module, target, true),
            depth: crate::render::depth_pipeline(
                device,
                &pipeline_layout,
                (&module, "vertex", "fragment_depth", false),
                &VERTEX_BUFFERS,
                wgpu::PrimitiveState {
                    front_face: wgpu::FrontFace::Cw,
                    ..Default::default()
                },
                wgpu::StencilState::default(),
            ),
            pick_depth: crate::render::pick_depth_pipeline(
                device,
                &pipeline_layout,
                (&module, "vertex"),
                &VERTEX_BUFFERS,
                wgpu::PrimitiveState {
                    front_face: wgpu::FrontFace::Cw,
                    ..Default::default()
                },
            ),
            layout,
            sampler: device.create_sampler(&wgpu::SamplerDescriptor {
                label: Some("tiles"),
                mag_filter: wgpu::FilterMode::Linear,
                min_filter: wgpu::FilterMode::Linear,
                ..Default::default()
            }),
            empty_heights: empty(device, wgpu::TextureFormat::R32Float),
            empty_tiles: empty(device, wgpu::TextureFormat::Rgba8Unorm),
            instances: buffer(device, "raster instances", wgpu::BufferUsages::VERTEX, 1 << 16),
            uniforms: buffer(
                device,
                "raster uniforms",
                wgpu::BufferUsages::UNIFORM,
                UNIFORM_STRIDE * 4,
            ),
            data: Vec::new(),
            draws: Vec::new(),
            drawn: HashSet::new(),
            ground: tiles::Previous::default(),
        }
    }

    /// A new frame: no draw recorded
    pub fn begin_frame(&mut self) {
        self.data.clear();
        self.draws.clear();
        self.drawn.clear();
    }

    /// The layout of a draw's group (1), which the ground layers' pipelines take too
    pub fn layout(&self) -> &wgpu::BindGroupLayout {
        &self.layout
    }

    /// Records the relief's ground alone over the tiles a raster layer would draw (the mesh the ground layers draw
    /// again), its depth written and its color left as it is; the draw's index for `encode`
    pub fn draw_ground(
        &mut self,
        (view, tops): (&View, &isard_core::view::camera::ReliefTops),
        terrain: Option<(&mut RasterSource, f32)>,
        clock: Clock,
    ) -> usize {
        let tiles: Vec<TileId> =
            tiles::select_lifted(view, (0, GROUND_MAX_Z), TILE_PX, f64::INFINITY, (tops, &self.ground))
                .into_iter()
                .map(|s| s.tile)
                .collect();

        self.ground.hold(tiles.iter().copied());
        self.draw_relief(view, &tiles, terrain, clock, false)
    }

    /// Records the relief round a viewshed's observers (`isard_core::analysis::viewshed::relief_tiles`) for their cubes alone
    /// (`encode_depth` with `around`): the frame's relief kept there where it is as fine, the rest drawn from these
    /// tiles (off the view, or finer near the observers: `tiles::uncovered`)
    pub fn draw_around(&mut self, view: &View, tiles: &[TileId], terrain: (&mut RasterSource, f32), clock: Clock) {
        // The frame's tiles with finer ones of these inside them: left out of the cubes
        let inside = tiles::ancestors(tiles);
        let refined = |t: &TileId| inside.contains(t);
        let kept: HashSet<TileId> = self.drawn.iter().filter(|t| !refined(t)).copied().collect();

        for draw in self.draws.iter_mut().filter(|d| d.lifted && !d.around) {
            if draw.ids.iter().any(refined) {
                draw.kept = Some(runs(&draw.ids, |t| !refined(t)));
            }
        }

        let rest = tiles::uncovered(tiles, &kept, AROUND_SPLITS);

        if !rest.is_empty() {
            self.draw_relief(view, &rest, Some(terrain), clock, true);
        }
    }

    /// Records the relief's ground over `tiles` (`draw_ground`, `draw_around`); the draw's index
    fn draw_relief(
        &mut self,
        view: &View,
        tiles: &[TileId],
        mut terrain: Option<(&mut RasterSource, f32)>,
        clock: Clock,
        around: bool,
    ) -> usize {
        let first = (self.data.len() / INSTANCE) as u32;

        let lifted = self.write_instances(view, tiles, &mut [], terrain.as_mut().map(|(s, _)| &mut **s), clock);
        let relief = terrain.as_ref().map_or(0.0, |(_, exaggeration)| *exaggeration);

        if relief > 0.0 && !around {
            self.drawn.extend(lifted);
        }
        self.draws.push(Draw {
            first,
            count: (self.data.len() / INSTANCE) as u32 - first,
            lifted: relief > 0.0,
            uniforms: StackUniforms {
                opacity: [0.0; 4],
                saturation: [1.0; 4],
                clip: [0.0; 8],
                fog: [0.0, 0.0, 0.0, relief],
                range: [0.0; 4],
            },
            pools: std::array::from_fn(|_| self.empty_tiles.clone()),
            heights: terrain.map_or_else(|| self.empty_heights.clone(), |(source, _)| source.pool().clone()),
            tiles: tiles.iter().map(|t| t.bounds()).collect(),
            ids: tiles.to_vec(),
            around,
            kept: None,
            group: None,
        });

        self.draws.len() - 1
    }

    /// The ground of the frame (its first draw) that `keep` accepts (by the Mercator bounds of its tiles): runs of
    /// consecutive tiles, each one draw of `encode_ground`; none before the ground is drawn
    pub fn ground_runs(&self, keep: impl Fn(DVec2, DVec2) -> bool) -> Vec<Range<u32>> {
        self.draws
            .first()
            .map_or_else(Vec::new, |ground| runs(&ground.tiles, |&(min, max)| keep(min, max)))
    }

    /// Draws again `runs` of the frame's ground (`ground_runs`) with the pipeline set: a ground layer's, which takes
    /// the ground's group (1) and sets its own
    pub fn encode_ground(&self, pass: &mut wgpu::RenderPass<'_>, view: &View, grid: &Grid, runs: &[Range<u32>]) {
        let Some(ground) = self.draws.first() else {
            return;
        };
        let Some(group) = &ground.group else {
            return;
        };

        pass.set_bind_group(1, group, &[]);
        pass.set_vertex_buffer(0, grid.vertices.slice(..));
        pass.set_index_buffer(grid.indices.slice(..), wgpu::IndexFormat::Uint16);
        for run in runs {
            pass.set_vertex_buffer(1, self.instances_of(ground.first + run.start, ground.first + run.end));
            pass.draw_indexed(indices(ground.lifted, view), 0, 0..run.end - run.start);
        }
    }

    /// Whether the ground of this frame is lifted by the relief (the ground layers then test its depth)
    pub fn ground_lifted(&self) -> bool {
        self.draws.first().is_some_and(|ground| ground.lifted)
    }

    /// Records one draw for the whole stack (1 to `STACK` sources, prepared for this frame), in relief over `terrain`
    /// (prepared too) when given: its vertical exaggeration. `fog`: color and range of the atmosphere's fog
    /// (`Atmosphere::fog`). Returns the draw's index for `encode`, None when no source has tiles to draw
    pub fn draw(
        &mut self,
        view: &View,
        sources: &mut [&mut RasterSource],
        mut terrain: Option<(&mut RasterSource, f32)>,
        clock: Clock,
        fog: Option<([f32; 3], [f32; 2])>,
    ) -> Option<usize> {
        let layers = sources.len().min(STACK);
        // The tiles of the source with the finest ones (each samples its own level there, enlarged past its deepest):
        // the first's would draw an ortho over a plan of fewer levels at the plan's, and nothing of the stack where
        // the first starts deeper (a region's) than the view
        let base = finest(
            sources[..layers]
                .iter()
                .map(|s| (!s.plan.tiles.is_empty()).then_some(s.options.max_z)),
        )?;
        let tiles = std::mem::take(&mut sources[base].plan.tiles);
        let first = (self.data.len() / INSTANCE) as u32;

        let lifted = self.write_instances(
            view,
            &tiles,
            &mut sources[..layers],
            terrain.as_mut().map(|(s, _)| &mut **s),
            clock,
        );

        let relief = terrain.as_ref().map_or(0.0, |(_, exaggeration)| *exaggeration);

        if relief > 0.0 {
            self.drawn.extend(lifted);
        }
        sources[base].plan.tiles = tiles;

        let ([r, g, b], [start, end]) = fog.unwrap_or(([0.0; 3], [0.0; 2]));
        let mut uniforms = StackUniforms {
            opacity: [0.0; 4],
            saturation: [1.0; 4],
            clip: [0.0; 8],
            fog: [r, g, b, relief],
            range: [start, end, layers as f32, 0.0],
        };

        for (layer, source) in sources.iter().take(layers).enumerate() {
            uniforms.opacity[layer] = source.options.opacity;
            uniforms.saturation[layer] = source.options.saturation;
            uniforms.clip[2 * layer..2 * layer + 2].copy_from_slice(&source.clip);
        }

        // Unused bindings get the base pool, so that every texture bound is one of the right kind
        let pools = std::array::from_fn(|layer| sources[if layer < layers { layer } else { base }].pool().clone());

        self.draws.push(Draw {
            first,
            count: (self.data.len() / INSTANCE) as u32 - first,
            lifted: relief > 0.0,
            uniforms,
            tiles: sources[base].plan.tiles.iter().map(|t| t.bounds()).collect(),
            ids: sources[base].plan.tiles.clone(),
            kept: None,
            pools,
            heights: terrain.map_or_else(|| self.empty_heights.clone(), |(source, _)| source.pool().clone()),
            around: false,
            group: None,
        });

        Some(self.draws.len() - 1)
    }

    /// Uploads the instances and the uniforms of the frame's draws, and makes their bind groups
    pub fn upload(&mut self, device: &wgpu::Device, queue: &wgpu::Queue) {
        if self.draws.is_empty() {
            return;
        }

        let instances: &[u8] = bytemuck::cast_slice(&self.data);
        let mut uniforms = vec![0u8; self.draws.len() * UNIFORM_STRIDE as usize];

        for (k, draw) in self.draws.iter().enumerate() {
            let at = k * UNIFORM_STRIDE as usize;

            uniforms[at..at + size_of::<StackUniforms>()].copy_from_slice(bytemuck::bytes_of(&draw.uniforms));
        }
        grow(device, &mut self.instances, instances.len() as u64);
        grow(device, &mut self.uniforms, uniforms.len() as u64);
        queue.write_buffer(&self.instances, 0, instances);
        queue.write_buffer(&self.uniforms, 0, &uniforms);

        for (k, draw) in self.draws.iter_mut().enumerate() {
            let [p0, p1, p2, p3] = &draw.pools;

            draw.group = Some(device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("raster"),
                layout: &self.layout,
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                            buffer: &self.uniforms,
                            offset: k as u64 * UNIFORM_STRIDE,
                            size: wgpu::BufferSize::new(size_of::<StackUniforms>() as u64),
                        }),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: wgpu::BindingResource::Sampler(&self.sampler),
                    },
                    texture(2, p0),
                    texture(3, p1),
                    texture(4, p2),
                    texture(5, p3),
                    texture(6, &draw.heights),
                ],
            }));
        }
    }

    /// Encodes draw `index` (`draw`, `upload`): in relief the full grid and its skirt, else the full grid on the
    /// globe and two triangles on the plane
    pub fn encode(
        &self,
        pass: &mut wgpu::RenderPass<'_>,
        index: usize,
        view: &View,
        view_group: &wgpu::BindGroup,
        grid: &Grid,
    ) {
        let Some(draw) = self.draws.get(index) else {
            return;
        };
        let Some(group) = &draw.group else {
            return;
        };

        pass.set_pipeline(if draw.lifted { &self.lifted } else { &self.flat });
        pass.set_bind_group(0, view_group, &[]);
        pass.set_bind_group(1, group, &[]);
        pass.set_vertex_buffer(0, grid.vertices.slice(..));
        pass.set_vertex_buffer(1, self.instances_of(draw.first, draw.first + draw.count));
        pass.set_index_buffer(grid.indices.slice(..), wgpu::IndexFormat::Uint16);
        pass.draw_indexed(indices(draw.lifted, view), 0, 0..draw.count);
    }

    /// The relief of the frame's draws, its depth alone (`depth`), seen with the view of `view_group`; `around`: the
    /// relief round a viewshed's observers too, where the frame's leaves it out (`draw_around`)
    pub fn encode_depth(
        &self,
        pass: &mut wgpu::RenderPass<'_>,
        view: &View,
        view_group: &wgpu::BindGroup,
        grid: &Grid,
        around: bool,
    ) {
        pass.set_pipeline(&self.depth);
        self.record_relief(pass, view, view_group, grid, around);
    }

    /// Records the relief's depth into the picking pass, its color left: the hills hide what lies behind them
    pub fn encode_pick_depth(
        &self,
        pass: &mut wgpu::RenderPass<'_>,
        view: &View,
        view_group: &wgpu::BindGroup,
        grid: &Grid,
    ) {
        pass.set_pipeline(&self.pick_depth);
        self.record_relief(pass, view, view_group, grid, false);
    }

    /// Records the relief's tiles, the pipeline set: the frame's, and those round a viewshed's observers (`around`)
    fn record_relief(
        &self,
        pass: &mut wgpu::RenderPass<'_>,
        view: &View,
        view_group: &wgpu::BindGroup,
        grid: &Grid,
        around: bool,
    ) {
        pass.set_bind_group(0, view_group, &[]);
        pass.set_vertex_buffer(0, grid.vertices.slice(..));
        pass.set_index_buffer(grid.indices.slice(..), wgpu::IndexFormat::Uint16);
        for draw in self.draws.iter().filter(|d| d.lifted && (around || !d.around)) {
            let Some(group) = &draw.group else {
                continue;
            };
            let all = 0..draw.count;
            let drawn = match &draw.kept {
                Some(kept) if around => kept.as_slice(),
                _ => std::slice::from_ref(&all),
            };

            pass.set_bind_group(1, group, &[]);
            for run in drawn {
                pass.set_vertex_buffer(1, self.instances_of(draw.first + run.start, draw.first + run.end));
                pass.draw_indexed(indices(true, view), 0, 0..run.end - run.start);
            }
        }
    }

    /// The frame's instances from `first` to `end` (excluded)
    fn instances_of(&self, first: u32, end: u32) -> wgpu::BufferSlice<'_> {
        self.instances
            .slice(u64::from(first) * INSTANCE_STRIDE..u64::from(end) * INSTANCE_STRIDE)
    }

    /// The instances of a draw added to `data`, one per tile of the base source: its rect on the plane and in
    /// Mercator, what each source has there (`Sample`, empty past `sources`), the terrain's heights around it; the
    /// tiles with an elevation tile over them
    fn write_instances(
        &mut self,
        view: &View,
        tiles: &[TileId],
        sources: &mut [&mut RasterSource],
        mut terrain: Option<&mut RasterSource>,
        clock: Clock,
    ) -> Vec<TileId> {
        let mut lifted = Vec::new();

        for &tile in tiles {
            let (min, max) = tile.bounds();
            let shift = tile.shift(view.center);
            // Plane positions here; the sphere ones are computed on the GPU from the Mercator rect
            let plane = |m: DVec2| (DVec2::new(m.x + shift, m.y) - view.center) * view.world_size;
            let (plane_min, plane_max) = (plane(min), plane(max));

            self.data.extend_from_slice(&[
                plane_min.x as f32,
                plane_min.y as f32,
                plane_max.x as f32,
                plane_max.y as f32,
            ]);
            self.data
                .extend_from_slice(&[min.x as f32, min.y as f32, max.x as f32, max.y as f32]);
            for source in sources.iter_mut() {
                source
                    .sample(tile, clock.frame, clock.now, clock.fade_ms)
                    .write(&mut self.data);
            }
            for _ in sources.len()..STACK {
                Sample::NONE.write(&mut self.data);
            }

            let heights = terrain
                .as_mut()
                .map_or([0.0, 0.0, 1.0, -1.0], |source| source.heights(tile, clock.frame));

            self.data.extend_from_slice(&heights);
            // An elevation tile over it (else flat: the relief round a viewshed's observers drawn there in its place)
            if heights[3] >= 0.0 {
                lifted.push(tile);
            }
        }

        lifted
    }
}

/// The layout of a draw's group (1): its uniforms, the sampler, the four pools, the relief's
fn bind_group_layout(device: &wgpu::Device) -> wgpu::BindGroupLayout {
    let texture = |sample_type| wgpu::BindingType::Texture {
        sample_type,
        view_dimension: wgpu::TextureViewDimension::D2Array,
        multisampled: false,
    };
    let filterable = texture(wgpu::TextureSampleType::Float { filterable: true });
    let entry = |binding, visibility, ty| wgpu::BindGroupLayoutEntry {
        binding,
        visibility,
        ty,
        count: None,
    };

    device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("raster"),
        entries: &[
            entry(
                0,
                wgpu::ShaderStages::VERTEX_FRAGMENT,
                wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
            ),
            entry(
                1,
                wgpu::ShaderStages::FRAGMENT,
                wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
            ),
            entry(2, wgpu::ShaderStages::FRAGMENT, filterable),
            entry(3, wgpu::ShaderStages::FRAGMENT, filterable),
            entry(4, wgpu::ShaderStages::FRAGMENT, filterable),
            entry(5, wgpu::ShaderStages::FRAGMENT, filterable),
            entry(
                6,
                wgpu::ShaderStages::VERTEX,
                texture(wgpu::TextureSampleType::Float { filterable: false }),
            ),
        ],
    })
}

/// The ground's pipeline: over the plane or the sphere, the far side culled; `lifted`, in relief: depth tested and
/// written, both faces (the skirts)
fn pipeline(
    device: &wgpu::Device,
    layout: &wgpu::PipelineLayout,
    module: &wgpu::ShaderModule,
    (format, samples): (wgpu::TextureFormat, u32),
    lifted: bool,
) -> wgpu::RenderPipeline {
    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some(if lifted { "ground in relief" } else { "ground" }),
        layout: Some(layout),
        vertex: wgpu::VertexState {
            module,
            entry_point: Some("vertex"),
            compilation_options: wgpu::PipelineCompilationOptions::default(),
            buffers: &VERTEX_BUFFERS,
        },
        fragment: Some(wgpu::FragmentState {
            module,
            entry_point: Some("fragment"),
            compilation_options: wgpu::PipelineCompilationOptions::default(),
            targets: &[Some(wgpu::ColorTargetState {
                format,
                // The shader composites the stack and outputs premultiplied alpha
                blend: Some(wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING),
                write_mask: wgpu::ColorWrites::ALL,
            })],
        }),
        primitive: wgpu::PrimitiveState {
            front_face: wgpu::FrontFace::Cw,
            cull_mode: (!lifted).then_some(wgpu::Face::Back),
            ..Default::default()
        },
        // In relief the ground hides itself (hills) and the 3D layers drawn after
        depth_stencil: Some(if lifted {
            wgpu::DepthStencilState {
                format: DEPTH,
                depth_write_enabled: Some(true),
                depth_compare: Some(wgpu::CompareFunction::LessEqual),
                stencil: wgpu::StencilState::default(),
                bias: wgpu::DepthBiasState::default(),
            }
        } else {
            crate::render::no_depth()
        }),
        multisample: crate::render::multisample(samples),
        multiview_mask: None,
        cache: None,
    })
}

/// The indices of the grid a tile draws: in relief the full grid and its skirt, else the full grid on the globe and on
/// a projected plane (a tile's edges curved there: a polar grid's parallels are circles), two triangles on Web
/// Mercator's plane
fn indices(lifted: bool, view: &View) -> Range<u32> {
    if lifted {
        0..Grid::FULL + Grid::SKIRT
    } else if view.globe.factor > 0.0 || view.plane.is_some() {
        0..Grid::FULL
    } else {
        Grid::CORNERS
    }
}

/// The runs of consecutive `items` that `keep` accepts (their indices)
fn runs<T>(items: &[T], keep: impl Fn(&T) -> bool) -> Vec<Range<u32>> {
    let mut runs: Vec<Range<u32>> = Vec::new();

    for (i, item) in (0u32..).zip(items) {
        if !keep(item) {
            continue;
        }
        match runs.last_mut() {
            Some(run) if run.end == i => run.end = i + 1,
            _ => runs.push(i..i + 1),
        }
    }

    runs
}

/// An empty texture array of one texel, bound where there is nothing to read
pub(crate) fn empty(device: &wgpu::Device, format: wgpu::TextureFormat) -> wgpu::TextureView {
    device
        .create_texture(&wgpu::TextureDescriptor {
            label: Some("empty"),
            size: wgpu::Extent3d {
                width: 1,
                height: 1,
                depth_or_array_layers: crate::render::array_layers(1),
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format,
            usage: wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        })
        .create_view(&wgpu::TextureViewDescriptor {
            dimension: Some(wgpu::TextureViewDimension::D2Array),
            ..Default::default()
        })
}

/// A texture of a bind group
fn texture(binding: u32, view: &wgpu::TextureView) -> wgpu::BindGroupEntry<'_> {
    wgpu::BindGroupEntry {
        binding,
        resource: wgpu::BindingResource::TextureView(view),
    }
}

/// A buffer of `size` bytes, written by the queue
fn buffer(device: &wgpu::Device, label: &str, usage: wgpu::BufferUsages, size: u64) -> wgpu::Buffer {
    device.create_buffer(&wgpu::BufferDescriptor {
        label: Some(label),
        size,
        usage: usage | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    })
}

/// Makes `buffer` hold `size` bytes at least: a new one, twice as large, when it is too small
fn grow(device: &wgpu::Device, buffer: &mut wgpu::Buffer, size: u64) {
    if buffer.size() < size {
        *buffer = self::buffer(
            device,
            "raster",
            buffer.usage() - wgpu::BufferUsages::COPY_DST,
            size.next_power_of_two(),
        );
    }
}

/// Of a stack's sources (the deepest level of each with tiles to draw, None without), the one with the deepest, the
/// lowest first
fn finest(levels: impl Iterator<Item = Option<u8>>) -> Option<usize> {
    levels
        .enumerate()
        .filter_map(|(i, level)| Some((i, level?)))
        .max_by_key(|&(i, level)| (level, std::cmp::Reverse(i)))
        .map(|(i, _)| i)
}
