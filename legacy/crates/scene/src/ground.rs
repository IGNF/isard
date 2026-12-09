//! The ground of a frame, without a GPU: the tiles it is drawn over (those of the finest raster layer of a stack, or of
//! the relief alone), an instance of the grid each (`isard_core::mesh::tile_grid`) holding what each layer of the
//! stack has there and the relief's heights, a draw per stack with its uniforms, its pools and its relief by handle.
//! The draws of a frame are recorded first (`draw`, `draw_ground`, `draw_around`), then a backend uploads their
//! instances and uniforms together and draws them in the frame's order (`Material::Ground`, `Bindings` of
//! `group`): a buffer written during a frame holds its last content for every draw of it.

use glam::DVec2;
use isard_core::draw::overlay::TilePool;
use isard_core::mesh::tile_grid;
use isard_core::view::tiles;
use isard_graphic_engine::renderer::draw::{Bindings, Draw, DrawList, Material, Mesh, Passes, Resources};
use isard_graphic_engine::renderer::material::{INSTANCE, STACK};
use isard_graphic_engine::renderer::pages::Sample;
use isard_map::camera::View;
use isard_map::camera::tiles::ReliefTops;
use isard_map::camera::tiles::TileId;
use isard_rhi::memory::{Buffer, BufferUse, Gpu, Object};
use isard_rhi::memory::{Group, Handle};
use std::collections::HashSet;
use std::ops::Range;
use std::rc::Rc;

/// Target size of a tile on screen, CSS pixels: tiles are shown between 181 and 362 px
pub const TILE_PX: f64 = 362.0;
/// The deepest tiles of the relief's ground drawn alone (no raster layer): as a raster layer's, past which the tiles
/// only grow smaller than the relief's own detail
const GROUND_MAX_Z: u8 = 20;
/// Levels a tile of the relief round a viewshed's observers is split at most where the frame's covers part of it
const AROUND_SPLITS: u8 = 3;

/// The tiles the relief's ground is drawn over in `view` (`Ground::draw_ground`), lifted by the relief's `tops`, kept
/// steady by the frame before's selection (`previous`): the walk of the quadtree every frame makes
#[must_use]
pub fn select(view: &View, tops: &ReliefTops, previous: &tiles::Previous) -> Vec<tiles::Selected> {
    tiles::select_lifted(view, (0, GROUND_MAX_Z), TILE_PX, f64::INFINITY, (tops, previous))
}

/// The uniforms of each draw lie this far apart in their buffer (the offset alignment of uniform bindings)
pub(crate) const UNIFORM_STRIDE: u64 = isard_rhi::memory::UNIFORM_SLOT as u64;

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

/// The frame and the time of a draw, for the tiles' least recently used order and their fade-in
#[derive(Clone, Copy)]
pub struct Clock {
    /// The frame's number
    pub frame: u64,
    /// The time (ms)
    pub now: f64,
    /// Fade-in duration (ms); 0: at once
    pub fade_ms: f64,
}

/// How a layer of a stack shows
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Look {
    /// 0 to 1
    pub opacity: f32,
    /// 0 (grey) to 1 (its own colors)
    pub saturation: f32,
    /// The columns of the canvas it shows in (device pixels, from the left)
    pub clip: [f32; 2],
}

/// A raster source the ground draws: its pool (`TilePool`), the tiles it plans to draw as a stack's base, what it has
/// on a tile's area, and as the relief where its altitudes are. Its loading is the backend's (the host's fetch and
/// decode)
pub trait GroundSource: TilePool {
    /// The tiles of this frame's plan (stand-ins included), drawn when it is a stack's finest
    fn tiles(&self) -> &[TileId];
    /// How it shows
    fn look(&self) -> Look;
    /// What it draws on the area of `tile` (`Cache::sample`): its slots and uv rects, its fade-in
    fn sample(&mut self, tile: TileId, clock: Clock) -> Sample;
    /// Where the altitudes of `tile` are in its pool (`Cache::heights`)
    fn heights(&mut self, tile: TileId, frame: u64) -> [f32; 4];
}

/// A draw recorded this frame: its instances in the frame's, its uniforms, its pools (none: the backend's empty one),
/// in relief or flat
pub struct GroundDraw {
    /// Its first instance in the frame's
    pub first: u32,
    /// Its instances
    pub count: u32,
    /// In relief: its depth written, drawn into a scene's depth and the picking pass (`Material::Ground`)
    pub lifted: bool,
    uniforms: StackUniforms,
    /// The pools of the stack
    pub pools: [Option<Object>; STACK],
    /// The relief's
    pub heights: Option<Object>,
    /// Mercator bounds of its tiles, in instance order: the ground layers draw again those in their bounds
    tiles: Vec<(DVec2, DVec2)>,
    /// Its tiles, in instance order
    ids: Vec<TileId>,
    /// The relief round a viewshed's observers (`draw_around`): drawn in their cubes alone, not in the frame
    pub around: bool,
    /// In the observers' cubes, the runs of its tiles drawn: those the relief round them refines left out (None: all)
    pub kept: Option<Vec<Range<u32>>>,
}

/// The mesh every tile of the ground is drawn as (`tile_grid::mesh`) in the GPU's memory: its vertices (a vec2 each)
/// and indices (u32). Shared with what else draws tiles of it (the globe's base)
pub struct Grid {
    /// Its vertices
    pub vertices: Buffer,
    /// Its indices
    pub indices: Buffer,
}

impl Grid {
    /// The mesh made into `gpu`'s memory
    pub fn new(gpu: &dyn Gpu) -> Self {
        let (vertices, indices) = tile_grid::mesh();

        Self {
            vertices: gpu.buffer(BufferUse::Vertices, bytemuck::cast_slice(&vertices)),
            indices: gpu.buffer(BufferUse::Indices, bytemuck::cast_slice(&indices)),
        }
    }
}

/// The ground's draws of a frame: stacks of raster sources, each the tiles of its finest composited with what the
/// others have on their area, and the relief's ground alone; their instances and uniforms in the GPU's memory once
/// uploaded (`upload`), drawn from a list a draw (`list`)
#[derive(Default)]
pub struct Ground {
    /// The tiles' mesh (none: not drawn, the tests' recording alone)
    grid: Option<Rc<Grid>>,
    /// The frame's instances and the draws' uniforms (a slot of `UNIFORM_STRIDE` each), uploaded
    buffers: Option<(Buffer, Buffer)>,
    /// The instances of the frame's draws (`INSTANCE` floats each)
    data: Vec<f32>,
    draws: Vec<GroundDraw>,
    /// The tiles of the frame's relief (its lifted draws'): the relief round a viewshed's observers fills the rest
    drawn: HashSet<TileId>,
    /// The tiles of the last ground drawn alone, which the next one's selection holds to
    alone: tiles::Previous,
}

impl Ground {
    /// The ground drawn as instances of `grid`
    #[must_use]
    pub fn new(grid: Rc<Grid>) -> Self {
        Self {
            grid: Some(grid),
            ..Self::default()
        }
    }

    /// Uploads the frame's instances and the draws' uniforms into `gpu`'s memory, their buffers made again twice as
    /// large as the frame asks when it outgrows them (seldom: a frame of more tiles)
    pub fn upload(&mut self, gpu: &dyn Gpu) {
        if self.draws.is_empty() {
            return;
        }

        let instances: &[u8] = bytemuck::cast_slice(&self.data);
        let uniforms = self.uniforms();
        let (instance_buffer, uniform_buffer) = self.buffers.get_or_insert_with(|| {
            (
                gpu.buffer(BufferUse::Instances, &vec![0; (2 * instances.len()).max(1 << 16)]),
                gpu.uniforms((2 * uniforms.len() as u64).max(UNIFORM_STRIDE * 4)),
            )
        });

        if instance_buffer.size() < instances.len() as u64 {
            *instance_buffer = gpu.buffer(BufferUse::Instances, &vec![0; 2 * instances.len()]);
        }
        if uniform_buffer.size() < uniforms.len() as u64 {
            *uniform_buffer = gpu.uniforms(2 * uniforms.len() as u64);
        }
        gpu.write(instance_buffer, 0, instances);
        gpu.write(uniform_buffer, 0, &uniforms);
    }

    /// The instances' and the uniforms' buffers, once uploaded
    #[must_use]
    pub fn buffers(&self) -> Option<&(Buffer, Buffer)> {
        self.buffers.as_ref()
    }

    /// Draw `k` (`draw`, `draw_ground`, uploaded) as a list of one draw in the frame (`Material::Ground`, the
    /// draw's handles its number): the grid's indices `view` draws a tile with (`indices`), its tiles as instances
    #[must_use]
    pub fn list(&self, k: usize, view: &View) -> DrawList {
        let mut list = DrawList::default();

        if let Some(draw) = self.draws.get(k) {
            let indices = indices(draw.lifted, view);

            list.clear(Material::Ground { lifted: draw.lifted }.passes());
            list.push_instanced(
                Material::Ground { lifted: draw.lifted },
                (Handle(k as u32), Handle(k as u32)),
                (indices.start, indices.end),
                (draw.first, draw.first + draw.count),
            );
        } else {
            list.clear(Passes::NONE);
        }

        list
    }

    /// The relief of the frame's draws as one list, for its depth alone (a scene's depth, the picking pass): each
    /// draw in relief, its tiles as instances; with `around`, the relief round a viewshed's observers too, where the
    /// frame's leaves it out, and of the frame's only the tiles kept there (`draw_around`)
    #[must_use]
    pub fn relief_list(&self, view: &View, around: bool) -> DrawList {
        let material = Material::Ground { lifted: true };
        let indices = indices(true, view);
        let mut list = DrawList::default();

        list.clear(material.passes());
        for (k, draw) in self.draws.iter().enumerate() {
            if !draw.lifted || (draw.around && !around) {
                continue;
            }

            let all = 0..draw.count;
            let drawn = match &draw.kept {
                Some(kept) if around => kept.as_slice(),
                _ => std::slice::from_ref(&all),
            };

            for run in drawn {
                list.push_instanced(
                    material,
                    (Handle(k as u32), Handle(k as u32)),
                    (indices.start, indices.end),
                    (draw.first + run.start, draw.first + run.end),
                );
            }
        }

        list
    }

    /// A new frame: no draw recorded
    pub fn begin_frame(&mut self) {
        self.data.clear();
        self.draws.clear();
        self.drawn.clear();
    }

    /// The frame's draws, in the order recorded (their index the one `draw` and `draw_ground` give)
    #[must_use]
    pub fn draws(&self) -> &[GroundDraw] {
        &self.draws
    }

    /// The frame's instances
    #[must_use]
    pub fn instances(&self) -> &[f32] {
        &self.data
    }

    /// The draws' uniforms, a slot of `UNIFORM_STRIDE` bytes each in their order
    #[must_use]
    pub fn uniforms(&self) -> Vec<u8> {
        let mut uniforms = vec![0u8; self.draws.len() * UNIFORM_STRIDE as usize];

        for (k, draw) in self.draws.iter().enumerate() {
            let at = k * UNIFORM_STRIDE as usize;

            uniforms[at..at + size_of::<StackUniforms>()].copy_from_slice(bytemuck::bytes_of(&draw.uniforms));
        }

        uniforms
    }

    /// The group of draw `k` (`draw::Bindings`): its slot of `uniforms` (`uniforms`, uploaded) at its offset, the
    /// sampler, the stack's pools, the relief's
    #[must_use]
    pub fn group<'a>(&self, k: usize, uniforms: &'a Buffer) -> Group<'a> {
        let draw = &self.draws[k];
        let [p0, p1, p2, p3] = draw.pools;

        Group::new(uniforms, &[None, p0, p1, p2, p3, draw.heights]).at(k as u32 * UNIFORM_STRIDE as u32)
    }

    /// Records the relief's ground alone over the tiles a raster layer would draw (the mesh the ground layers draw
    /// again), its depth written and its color left as it is; the draw's index
    pub fn draw_ground<S: GroundSource>(
        &mut self,
        (view, tops): (&View, &ReliefTops),
        terrain: Option<(&mut S, f32)>,
        clock: Clock,
    ) -> usize {
        let tiles: Vec<TileId> = select(view, tops, &self.alone).into_iter().map(|s| s.tile).collect();

        self.alone.hold(tiles.iter().copied());
        self.draw_relief(view, &tiles, terrain, clock, false)
    }

    /// Records the relief round a viewshed's observers (`isard_core::analysis::viewshed::relief_tiles`) for their
    /// cubes alone (`GroundDraw::around`): the frame's relief kept there where it is as fine, the rest drawn from
    /// these tiles (off the view, or finer near the observers: `tiles::uncovered`)
    pub fn draw_around<S: GroundSource>(
        &mut self,
        view: &View,
        tiles: &[TileId],
        terrain: (&mut S, f32),
        clock: Clock,
    ) {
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
    fn draw_relief<S: GroundSource>(
        &mut self,
        view: &View,
        tiles: &[TileId],
        mut terrain: Option<(&mut S, f32)>,
        clock: Clock,
        around: bool,
    ) -> usize {
        let first = (self.data.len() / INSTANCE) as u32;

        let lifted = self.write_instances::<S>(view, tiles, &mut [], terrain.as_mut().map(|(s, _)| &mut **s), clock);
        let relief = terrain.as_ref().map_or(0.0, |(_, exaggeration)| *exaggeration);

        if relief > 0.0 && !around {
            self.drawn.extend(lifted);
        }
        self.draws.push(GroundDraw {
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
        });

        self.draws.len() - 1
    }

    /// The ground of the frame (its first draw) that `keep` accepts (by the Mercator bounds of its tiles): runs of
    /// consecutive tiles, each one draw again of a ground layer; none before the ground is drawn
    pub fn ground_runs(&self, keep: impl Fn(DVec2, DVec2) -> bool) -> Vec<Range<u32>> {
        self.draws
            .first()
            .map_or_else(Vec::new, |ground| runs(&ground.tiles, |&(min, max)| keep(min, max)))
    }

    /// Whether the ground of this frame is lifted by the relief (the ground layers then test its depth)
    #[must_use]
    pub fn ground_lifted(&self) -> bool {
        self.draws.first().is_some_and(|ground| ground.lifted)
    }

    /// Records one draw for the whole stack (1 to `STACK` sources, prepared for this frame), in relief over `terrain`
    /// (prepared too) when given: its vertical exaggeration. `fog`: color and range of the atmosphere's fog. Returns
    /// the draw's index, None when no source has tiles to draw
    pub fn draw<S: GroundSource>(
        &mut self,
        view: &View,
        sources: &mut [&mut S],
        mut terrain: Option<(&mut S, f32)>,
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
                .map(|s| (!s.tiles().is_empty()).then_some(s.max_z())),
        )?;
        let tiles = sources[base].tiles().to_vec();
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

        let ([r, g, b], [start, end]) = fog.unwrap_or(([0.0; 3], [0.0; 2]));
        let mut uniforms = StackUniforms {
            opacity: [0.0; 4],
            saturation: [1.0; 4],
            clip: [0.0; 8],
            fog: [r, g, b, relief],
            range: [start, end, layers as f32, 0.0],
        };

        for (layer, source) in sources.iter().take(layers).enumerate() {
            let look = source.look();

            uniforms.opacity[layer] = look.opacity;
            uniforms.saturation[layer] = look.saturation;
            uniforms.clip[2 * layer..2 * layer + 2].copy_from_slice(&look.clip);
        }

        // Unused bindings get the base pool, so that every texture bound is one of the right kind
        let pools = std::array::from_fn(|layer| {
            Some(TilePool::pool(&*sources[if layer < layers { layer } else { base }]).object())
        });

        self.draws.push(GroundDraw {
            first,
            count: (self.data.len() / INSTANCE) as u32 - first,
            lifted: relief > 0.0,
            uniforms,
            tiles: tiles.iter().map(|t| t.bounds()).collect(),
            ids: tiles,
            kept: None,
            pools,
            heights: terrain.map(|(source, _)| TilePool::pool(source).object()),
            around: false,
        });

        Some(self.draws.len() - 1)
    }

    /// The instances of a draw added to `data`, one per tile of the base source: its rect on the plane and in
    /// Mercator, what each source has there (`Sample`, empty past `sources`), the terrain's heights around it; the
    /// tiles with an elevation tile over them
    fn write_instances<S: GroundSource>(
        &mut self,
        view: &View,
        tiles: &[TileId],
        sources: &mut [&mut S],
        mut terrain: Option<&mut S>,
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
                source.sample(tile, clock).write(&mut self.data);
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

/// The ground's draws (`list`), by their number: the grid and the frame's instances, the draw's group
impl Resources for Ground {
    fn mesh(&self, draw: &Draw) -> Option<Mesh<'_>> {
        let (grid, (instances, _)) = (self.grid.as_deref()?, self.buffers.as_ref()?);

        ((draw.mesh.0 as usize) < self.draws.len()).then_some(Mesh {
            vertices: Some(&grid.vertices),
            indices: Some(&grid.indices),
            instances: Some(instances),
            more: None,
            short: false,
        })
    }

    fn bindings(&self, draw: &Draw) -> Option<Bindings<'_>> {
        let k = draw.bindings.0 as usize;
        let (_, uniforms) = self.buffers.as_ref()?;

        (k < self.draws.len()).then(|| Bindings::Ground {
            ground: self.group(k, uniforms),
        })
    }
}

/// The indices of the grid a tile draws: in relief the full grid and its skirt, else the full grid on the globe and on
/// a projected plane (a tile's edges curved there: a polar grid's parallels are circles), two triangles on Web
/// Mercator's plane
#[must_use]
pub fn indices(lifted: bool, view: &View) -> Range<u32> {
    if lifted {
        0..tile_grid::FULL + tile_grid::SKIRT
    } else if view.globe.factor > 0.0 || view.plane.is_some() {
        0..tile_grid::FULL
    } else {
        tile_grid::CORNERS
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

/// Of a stack's sources (the deepest level of each with tiles to draw, None without), the one with the deepest, the
/// lowest first
fn finest(levels: impl Iterator<Item = Option<u8>>) -> Option<usize> {
    levels
        .enumerate()
        .filter_map(|(i, level)| Some((i, level?)))
        .max_by_key(|&(i, level)| (level, std::cmp::Reverse(i)))
        .map(|(i, _)| i)
}

#[cfg(test)]
mod tests {
    use super::*;
    use isard_map::camera::Camera;
    use isard_rhi::memory::{Image, Released};

    /// A source of `tiles` up to `max_z`, nothing loaded
    struct Source {
        tiles: Vec<TileId>,
        max_z: u8,
        pool: Image,
        opacity: f32,
    }

    impl Source {
        fn new(id: u32, max_z: u8, tiles: Vec<TileId>, opacity: f32) -> Self {
            Self {
                tiles,
                max_z,
                pool: Image::new(id, Released::default()),
                opacity,
            }
        }
    }

    impl TilePool for Source {
        fn generation(&self) -> u64 {
            0
        }

        fn changed_outside(&self, _: u64, _: (DVec2, DVec2)) -> Option<bool> {
            Some(true)
        }

        fn loaded(&self) -> Box<dyn Iterator<Item = (TileId, u16)> + '_> {
            Box::new(std::iter::empty())
        }

        fn max_z(&self) -> u8 {
            self.max_z
        }

        fn strength(&self) -> [f32; 2] {
            [self.opacity, 1.0]
        }

        fn pool(&self) -> &Image {
            &self.pool
        }

        fn height_range(&self, _: DVec2, _: DVec2) -> (f32, f32) {
            (0.0, 0.0)
        }

        fn altitude(&self, _: DVec2) -> Option<f64> {
            None
        }
    }

    impl GroundSource for Source {
        fn tiles(&self) -> &[TileId] {
            &self.tiles
        }

        fn look(&self) -> Look {
            Look {
                opacity: self.opacity,
                saturation: 1.0,
                clip: [0.0, 1.0],
            }
        }

        fn sample(&mut self, _: TileId, _: Clock) -> Sample {
            Sample::NONE
        }

        fn heights(&mut self, _: TileId, _: u64) -> [f32; 4] {
            [0.0, 0.0, 1.0, -1.0]
        }
    }

    const CLOCK: Clock = Clock {
        frame: 1,
        now: 0.0,
        fade_ms: 0.0,
    };

    #[test]
    fn a_stack_is_drawn_over_the_tiles_of_its_finest_source() {
        let view = Camera::new(2.35, 48.85, 12.0).view();
        let (mut plan, mut photos) = (
            Source::new(1, 10, vec![TileId::new(10, 518, 352)], 0.5),
            Source::new(
                2,
                14,
                vec![TileId::new(14, 8297, 5634), TileId::new(14, 8298, 5634)],
                1.0,
            ),
        );
        let mut ground = Ground::default();
        let index = ground.draw(&view, &mut [&mut plan, &mut photos], None, CLOCK, None);
        let draw = &ground.draws()[0];

        assert_eq!(index, Some(0));
        assert_eq!((draw.first, draw.count, draw.lifted), (0, 2, false));
        assert_eq!(ground.instances().len(), 2 * INSTANCE);
        // The layers' pools, then the finest's where the stack has no layer
        assert_eq!(draw.pools, [1, 2, 2, 2].map(|id| Some(Object::Image(id))));

        let uniforms = ground.uniforms();
        let opacity: &[f32] = bytemuck::cast_slice(&uniforms[..8]);

        assert_eq!(uniforms.len(), UNIFORM_STRIDE as usize);
        assert_eq!(opacity, [0.5, 1.0]);
    }

    #[test]
    fn a_draws_group_reads_its_own_slot_of_the_uniforms() {
        let view = Camera::new(2.35, 48.85, 12.0).view();
        let mut source = Source::new(1, 12, vec![TileId::new(12, 2074, 1408)], 1.0);
        let mut ground = Ground::default();

        ground.draw(&view, &mut [&mut source], None, CLOCK, None);
        ground.draw(&view, &mut [&mut source], None, CLOCK, None);

        let uniforms = isard_rhi::memory::Buffer::new(7, 2 * UNIFORM_STRIDE, Released::default());
        let group = ground.group(1, &uniforms);

        assert_eq!(group.offset, Some(UNIFORM_STRIDE as u32));
        assert_eq!(group.objects[0], None);
        assert_eq!(ground.draws()[1].first, 1);
    }

    #[test]
    fn nothing_is_drawn_without_tiles() {
        let view = Camera::new(2.35, 48.85, 12.0).view();
        let mut source = Source::new(1, 12, Vec::new(), 1.0);

        assert_eq!(
            Ground::default().draw(&view, &mut [&mut source], None, CLOCK, None),
            None
        );
    }

    #[test]
    fn runs_gather_the_consecutive_items_kept() {
        assert_eq!(runs(&[true, true, false, true], |&k| k), [0..2, 3..4]);
    }

    #[test]
    fn the_finest_source_is_the_deepest_the_lowest_first() {
        assert_eq!(finest([Some(10), None, Some(14), Some(14)].into_iter()), Some(2));
        assert_eq!(finest([None, None].into_iter()), None);
    }
}
