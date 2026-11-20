//! The raster pass: a stack of up to `STACK` sources drawn in one instanced call. The draws of a frame are recorded
//! first (`draw`), their instances and uniforms uploaded together (`upload`), then encoded in the frame's order
//! (`encode`): a buffer written during a frame holds its last content for every draw of it

use super::{INSTANCE, RasterSource, STACK, TILE_PX};
use crate::render::Shared;
use crate::render::draw::groups;
use crate::render::draw::steps::Steps;
use crate::render::shared::grid::Grid;
use glam::DVec2;
use isard_core::draw::gpu::{Buffer, BufferUse, Gpu, Object};
use isard_core::draw::overlay::TilePool;
use isard_core::draw::{Group, Material, Pass};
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

/// The ground's materials, flat and in relief: their pipelines made from their description
const MATERIALS: [Material; 2] = [Material::Ground { lifted: false }, Material::Ground { lifted: true }];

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

/// The bytes of a draw's uniforms, as its group binds them (its slot's window)
pub const GROUND_UNIFORMS: u64 = size_of::<StackUniforms>() as u64;

/// The uniforms of each draw lie this far apart in their buffer (the offset alignment of uniform bindings)
const UNIFORM_STRIDE: u64 = 256;

/// A draw recorded this frame: its instances in the frame's, its uniforms, its pools (none: the engine's empty one), in
/// relief or flat
struct Draw {
    first: u32,
    count: u32,
    lifted: bool,
    uniforms: StackUniforms,
    pools: [Option<Object>; STACK],
    heights: Option<Object>,
    /// Mercator bounds of its tiles, in instance order: the ground layers draw again those in their bounds
    tiles: Vec<(DVec2, DVec2)>,
    /// Its tiles, in instance order
    ids: Vec<TileId>,
    /// The relief round a viewshed's observers (`draw_around`): drawn in their cubes alone, not in the frame
    around: bool,
    /// In the observers' cubes, the runs of its tiles drawn: those the relief round them refines left out (None: all)
    kept: Option<Vec<Range<u32>>>,
    /// Made by `upload` (`groups::ground`), and the offset of its uniforms' slot
    group: Option<(wgpu::BindGroup, u32)>,
}

/// Draws stacks of raster sources: the tiles of the finest one, each composited with what the others have on its area
pub struct RasterPass {
    /// The pipelines of `MATERIALS`: over the plane or the sphere, in relief, its depth into a scene's and the
    /// picking pass's
    steps: Steps,
    layout: wgpu::BindGroupLayout,
    /// The frame's instances and the draws' uniforms (a slot of `UNIFORM_STRIDE` each), in the GPU's memory, and the
    /// instances' buffer as the passes bind it
    instances: Buffer,
    instance_buffer: wgpu::Buffer,
    uniforms: Buffer,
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
    /// The ground's pipelines (`MATERIALS`), drawing into the engine's frame
    pub fn new(shared: &Shared) -> Self {
        let memory = &shared.memory;
        let device = memory.device();
        let layout = bind_group_layout(device);
        let pipeline_layout = shared.pipeline_layout(device, "raster", &[&layout]);

        let instances = memory.buffer(BufferUse::Instances, &vec![0; 1 << 16]);
        let instance_buffer = memory.objects().buffer(&instances).clone();

        Self {
            steps: Steps::new(device, shared, pipeline_layout, ("ground", &MATERIALS)),
            layout,
            instance_buffer,
            instances,
            uniforms: memory.uniforms(UNIFORM_STRIDE * 4),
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
            pools: [None; STACK],
            heights: terrain.map(|(source, _)| TilePool::pool(source).object()),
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
        let Some((group, offset)) = &ground.group else {
            return;
        };

        pass.set_bind_group(1, group, &[*offset]);
        grid.bind(pass);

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
        let pools = std::array::from_fn(|layer| {
            Some(TilePool::pool(&*sources[if layer < layers { layer } else { base }]).object())
        });

        self.draws.push(Draw {
            first,
            count: (self.data.len() / INSTANCE) as u32 - first,
            lifted: relief > 0.0,
            uniforms,
            tiles: sources[base].plan.tiles.iter().map(|t| t.bounds()).collect(),
            ids: sources[base].plan.tiles.clone(),
            kept: None,
            pools,
            heights: terrain.map(|(source, _)| TilePool::pool(source).object()),
            around: false,
            group: None,
        });

        Some(self.draws.len() - 1)
    }

    /// Uploads the instances and the uniforms of the frame's draws into the GPU's memory, and makes their groups from
    /// their description (`groups::ground`: kept by the memory while what they bind lives)
    pub fn upload(&mut self, shared: &Shared) {
        if self.draws.is_empty() {
            return;
        }

        let memory = &shared.memory;
        let instances: &[u8] = bytemuck::cast_slice(&self.data);
        let mut uniforms = vec![0u8; self.draws.len() * UNIFORM_STRIDE as usize];

        for (k, draw) in self.draws.iter().enumerate() {
            let at = k * UNIFORM_STRIDE as usize;

            uniforms[at..at + size_of::<StackUniforms>()].copy_from_slice(bytemuck::bytes_of(&draw.uniforms));
        }
        // Twice as large as the frame asks when it outgrows them: a frame of more tiles makes them again, seldom
        if self.instances.size() < instances.len() as u64 {
            self.instances = memory.buffer(BufferUse::Instances, &vec![0; 2 * instances.len()]);
            self.instance_buffer = memory.objects().buffer(&self.instances).clone();
        }
        if self.uniforms.size() < uniforms.len() as u64 {
            self.uniforms = memory.uniforms(2 * uniforms.len() as u64);
        }
        memory.write(&self.instances, 0, instances);
        memory.write(&self.uniforms, 0, &uniforms);

        for (k, draw) in self.draws.iter_mut().enumerate() {
            let [p0, p1, p2, p3] = draw.pools;
            let group =
                Group::new(&self.uniforms, &[None, p0, p1, p2, p3, draw.heights]).at(k as u32 * UNIFORM_STRIDE as u32);

            draw.group = Some((
                groups::ground(shared, &self.layout, &group),
                k as u32 * UNIFORM_STRIDE as u32,
            ));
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
        let Some((group, offset)) = &draw.group else {
            return;
        };

        let Some(pipeline) = self.pipeline(Material::Ground { lifted: draw.lifted }, Pass::Color) else {
            return;
        };

        pass.set_pipeline(pipeline);
        pass.set_bind_group(0, view_group, &[]);
        pass.set_bind_group(1, group, &[*offset]);
        grid.bind(pass);
        pass.set_vertex_buffer(1, self.instances_of(draw.first, draw.first + draw.count));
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
        if let Some(pipeline) = self.pipeline(Material::Ground { lifted: true }, Pass::Depth) {
            pass.set_pipeline(pipeline);
            self.record_relief(pass, view, view_group, grid, around);
        }
    }

    /// Records the relief's depth into the picking pass, its color left: the hills hide what lies behind them
    pub fn encode_pick_depth(
        &self,
        pass: &mut wgpu::RenderPass<'_>,
        view: &View,
        view_group: &wgpu::BindGroup,
        grid: &Grid,
    ) {
        if let Some(pipeline) = self.pipeline(Material::Ground { lifted: true }, Pass::Pick) {
            pass.set_pipeline(pipeline);
            self.record_relief(pass, view, view_group, grid, false);
        }
    }

    /// The pipeline of `material`'s one step in `pass`
    fn pipeline(&self, material: Material, pass: Pass) -> Option<&wgpu::RenderPipeline> {
        self.steps.get(material, pass, false).first()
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
        grid.bind(pass);

        for draw in self.draws.iter().filter(|d| d.lifted && (around || !d.around)) {
            let Some((group, offset)) = &draw.group else {
                continue;
            };
            let all = 0..draw.count;
            let drawn = match &draw.kept {
                Some(kept) if around => kept.as_slice(),
                _ => std::slice::from_ref(&all),
            };

            pass.set_bind_group(1, group, &[*offset]);
            for run in drawn {
                pass.set_vertex_buffer(1, self.instances_of(draw.first + run.start, draw.first + run.end));
                pass.draw_indexed(indices(true, view), 0, 0..run.end - run.start);
            }
        }
    }

    /// The frame's instances from `first` to `end` (excluded)
    fn instances_of(&self, first: u32, end: u32) -> wgpu::BufferSlice<'_> {
        self.instance_buffer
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
                    has_dynamic_offset: true,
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

/// Of a stack's sources (the deepest level of each with tiles to draw, None without), the one with the deepest, the
/// lowest first
fn finest(levels: impl Iterator<Item = Option<u8>>) -> Option<usize> {
    levels
        .enumerate()
        .filter_map(|(i, level)| Some((i, level?)))
        .max_by_key(|&(i, level)| (level, std::cmp::Reverse(i)))
        .map(|(i, _)| i)
}
