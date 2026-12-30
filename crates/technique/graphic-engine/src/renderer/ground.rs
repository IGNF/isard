//! The ground's pass: the tiles of a frame's ground drawn as instances of one grid (`scene::tile_grid`), each holding
//! the page it reads (`pages::Sample`: a single layer's own tile, or the page a group of layers is composed into,
//! `ground_pages`) and where the relief's heights of it are, a draw per group with its uniforms, its pages and its
//! relief by handle. Which tiles are drawn is the caller's: those of the finest raster source of a group
//! (`GroundSource::tiles`), those of the ground alone and of the relief round a viewshed's observers given
//! (`draw_ground`, `draw_around`). The tiles are Web Mercator tiles (`pages::Tile`), what they hold the
//! sources'. The draws of a frame are recorded first, then a backend uploads their instances and uniforms together
//! (`upload`) and draws them in the frame's order (`Material::Ground`, `Bindings` of `group`): a buffer written during
//! a frame holds its last content for every draw of it.

use crate::renderer::draw::{Bindings, Draw, DrawList, Material, Mesh, Passes, Resources};
use crate::renderer::ground_pages::{Colors, GroundPages, PageContent, PageLayer, PageMask};
use crate::renderer::material::INSTANCE;
use crate::renderer::pages::{Pool, Sample, Tile, bounds};
use crate::scene::{tile_grid, world_shift};
use glam::DVec2;
use isard_rhi::memory::{Buffer, BufferUse, Gpu, Object};
use isard_rhi::memory::{Group, Handle};
use std::collections::HashSet;
use std::ops::Range;
use std::rc::Rc;

/// The side of a page layers draw a vector style into (texels): twice a tile of 256 CSS pixels, the style as sharp as
/// on a screen of two device pixels a CSS pixel (`docs/contribute/decisions.md`, Draping: vectors at twice the tile)
pub const VECTOR_PAGE_SIDE: u32 = 512;

/// The pages of a ground no raster layer draws, under a vector style alone, at least: the tiles of a tilted view of
/// the tests' hill are 40 to 60
const VECTOR_PAGE_SLOTS: usize = 64;

/// The pages of a mask made of a layer's polygons (`Ground::draw_mask`), at least: a view of a flat map draws 12 to 30
/// tiles, and 32 pages of `VECTOR_PAGE_SIDE` hold 43 MB
const MASK_SLOTS: usize = 32;

/// The uniforms of each draw lie this far apart in their buffer (the offset alignment of uniform bindings)
pub const UNIFORM_STRIDE: u64 = isard_rhi::memory::UNIFORM_SLOT as u64;

/// The uniforms of a draw, as `vertex.wgsl` and `compose.wgsl` read them
#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct GroundUniforms {
    /// Opacity, saturation, the columns of the canvas it shows in
    look: [f32; 4],
    /// The fog's color, the vertical exaggeration (0: flat)
    fog: [f32; 4],
    /// Where the fog starts and is full, 1 when a raster is drawn, 1 when its pages are composed (premultiplied)
    range: [f32; 4],
}

/// The bytes of a draw's uniforms, as its group binds them (its slot's window)
pub const GROUND_UNIFORMS: u64 = size_of::<GroundUniforms>() as u64;

/// How the ground's tiles are placed in a view: their plane positions from its center and scale, their edges curved
/// (the full grid) on the globe and on a projected plane
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GroundView {
    /// The view's center (Mercator)
    pub center: DVec2,
    /// The world's size on the plane (its units across the world)
    pub world_size: f64,
    /// On the globe or a projected plane, where a tile's edges are curved (a polar grid's parallels are circles)
    pub curved: bool,
}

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

/// How a raster layer shows
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Look {
    /// 0 to 1
    pub opacity: f32,
    /// 0 (grey) to 1 (its own colors)
    pub saturation: f32,
    /// The columns of the canvas it shows in (device pixels, from the left)
    pub clip: [f32; 2],
}

/// A raster source the ground draws: its pool, the tiles it plans to draw as a group's base, what it has
/// on a tile's area, and as the relief where its altitudes are. Its loading is the backend's (the host's fetch and
/// decode)
pub trait GroundSource {
    /// Its pool: its images, which tile is in which slot, what changed
    fn pool(&self) -> &Pool;
    /// The deepest level it loads
    fn max_z(&self) -> u8;
    /// The tiles of this frame's plan (stand-ins included), drawn when it is a group's finest
    fn tiles(&self) -> &[Tile];
    /// How it shows
    fn look(&self) -> Look;
    /// What it draws on the area of `tile` (`Cache::sample`): its slots and uv rects, its fade-in
    fn sample(&mut self, tile: Tile, clock: Clock) -> Sample;
    /// Where the altitudes of `tile` are in its pool (`Cache::heights`)
    fn heights(&mut self, tile: Tile, frame: u64) -> [f32; 4];
    /// Whether a mask of data cuts it (another source's tiles: `ground_pages::MaskPages`): its pages are composed then,
    /// even when it is alone
    fn masked(&self) -> bool {
        false
    }
    /// What cuts it in the page of `tile` when it is `masked`; none while its mask has no tile there yet
    fn mask(&self, _tile: Tile) -> Option<PageMask> {
        None
    }
    /// What it draws on each of `tiles` (`sample`), added to `out` in their order. The ground asks a source once for
    /// all the tiles of a draw: a source held as `dyn GroundSource` (a layer of the map) then costs one dynamic call
    /// a draw, and none a tile
    fn samples(&mut self, tiles: &[Tile], clock: Clock, out: &mut Vec<Sample>) {
        out.extend(tiles.iter().map(|&tile| self.sample(tile, clock)));
    }
    /// Where the altitudes of each of `tiles` are in its pool (`heights`), added to `out` in their order
    fn heights_of(&mut self, tiles: &[Tile], frame: u64, out: &mut Vec<[f32; 4]>) {
        out.extend(tiles.iter().map(|&tile| self.heights(tile, frame)));
    }
    /// What cuts it in the page of each of `tiles` (`mask`), added to `out` in their order
    fn masks(&self, tiles: &[Tile], out: &mut Vec<Option<PageMask>>) {
        out.extend(tiles.iter().map(|&tile| self.mask(tile)));
    }
}

/// A draw recorded this frame: its instances in the frame's, its uniforms, its pages (none: the backend's empty pool),
/// in relief or flat
pub struct GroundDraw {
    /// Its first instance in the frame's
    pub first: u32,
    /// Its instances (none: the pages of a mask alone, `Ground::draw_mask`)
    pub count: u32,
    /// In relief: its depth written, drawn into a scene's depth and the picking pass (`Material::Ground`)
    pub lifted: bool,
    uniforms: GroundUniforms,
    /// The pool of the pages it reads: its single layer's, or its group's composed pages (none: the backend's empty
    /// one)
    pub pages: Option<Object>,
    /// Its group's composed pages (`Ground::compositions`), among the frame's
    composed: Option<usize>,
    /// The relief's
    pub heights: Option<Object>,
    /// Mercator bounds of its tiles, in instance order: the ground layers draw again those in their bounds
    tiles: Vec<(DVec2, DVec2)>,
    /// Its tiles, in instance order
    ids: Vec<Tile>,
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

/// The ground's draws of a frame: groups of raster sources, each the tiles of its finest reading the page its layers
/// are composed into there (`ground_pages`), and the relief's ground alone; their instances and uniforms in the GPU's
/// memory once uploaded (`upload`), drawn from a list a draw (`list`)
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
    drawn: HashSet<Tile>,
    /// The composed pages of the groups of several layers, in the frame's order (kept from frame to frame: a page is
    /// composed again only when its layers change), and how many this frame drew
    composed: Vec<GroundPages>,
    groups: usize,
    /// Every page composed in the frame that asks for it (`in_one_frame`)
    one_frame: bool,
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

    /// The ground of a picture drawn in one frame (the renderers' tests): every page composed in the frame that asks
    /// for it, whatever their count, where a map spreads them over its frames (`ground_pages`'s budgets)
    #[must_use]
    pub fn in_one_frame(grid: Rc<Grid>) -> Self {
        Self {
            one_frame: true,
            ..Self::new(grid)
        }
    }

    /// Uploads the frame's instances and the draws' uniforms into `gpu`'s memory, their buffers made again twice as
    /// large as the frame asks when it outgrows them (seldom: a frame of more tiles)
    pub fn upload(&mut self, gpu: &dyn Gpu) {
        // The pages of groups gone let go
        self.composed.truncate(self.groups);
        for pages in &mut self.composed {
            pages.upload(gpu);
        }
        // Nothing drawn, or the pages of masks alone (`draw_mask`)
        if self.data.is_empty() {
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
    pub fn list(&self, k: usize, view: &GroundView) -> DrawList {
        let mut list = DrawList::default();

        if let Some(draw) = self.draws.get(k).filter(|draw| draw.count > 0) {
            let indices = indices(draw.lifted, view.curved);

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
    /// frame's leaves it out, and of the frame's only the tiles kept there (`keep_around`, `draw_around`)
    #[must_use]
    pub fn relief_list(&self, around: bool) -> DrawList {
        let material = Material::Ground { lifted: true };
        let indices = indices(true, false);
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

    /// A new frame: no draw recorded, no page composed
    pub fn begin_frame(&mut self) {
        self.data.clear();
        self.draws.clear();
        self.drawn.clear();
        self.groups = 0;
        for pages in &mut self.composed {
            pages.begin_frame();
        }
    }

    /// The compositions of draw `k`'s pages this frame (none for a single layer's draw), each a list drawn off the
    /// frame into its page before the frame reads it
    #[must_use]
    pub fn compositions(&self, k: usize) -> Vec<(&DrawList, &dyn Resources)> {
        let pages = self.draws.get(k).and_then(|draw| self.composed.get(draw.composed?));

        pages.map_or_else(Vec::new, |pages| {
            pages.lists().map(|list| (list, pages as &dyn Resources)).collect()
        })
    }

    /// The pages draw `k` reads or fills, composed (none for a single layer's draw)
    #[must_use]
    pub fn pages(&self, k: usize) -> Option<&GroundPages> {
        self.composed.get(self.draws.get(k)?.composed?)
    }

    /// Whether a page of this frame's draws waits for a later frame (`GroundPages::late`): another frame is due
    #[must_use]
    pub fn pages_late(&self) -> bool {
        self.composed[..self.groups].iter().any(GroundPages::late)
    }

    /// The pages of the frame's latest draw when the layers after it draw into them (`draw`'s `page_content`): composed
    /// this frame, theirs to draw into before the frame reads them
    #[must_use]
    pub fn vector_pages(&self) -> Option<&GroundPages> {
        let pages = self.composed.get(self.draws.last()?.composed?)?;

        pages.has_vectors().then_some(pages)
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

            uniforms[at..at + size_of::<GroundUniforms>()].copy_from_slice(bytemuck::bytes_of(&draw.uniforms));
        }

        uniforms
    }

    /// The group of draw `k` (`draw::Bindings`): its slot of `uniforms` (`uniforms`, uploaded) at its offset, the
    /// sampler, the pool of its pages, the relief's
    #[must_use]
    pub fn group<'a>(&self, k: usize, uniforms: &'a Buffer) -> Group<'a> {
        let draw = &self.draws[k];

        Group::new(uniforms, &[None, draw.pages, draw.heights]).at(k as u32 * UNIFORM_STRIDE as u32)
    }

    /// Records the relief's ground alone over `tiles` (those a raster layer would draw: the caller's selection), its
    /// depth written and its color left as it is (the mesh the ground layers draw again); the draw's index
    pub fn draw_ground<S: GroundSource + ?Sized>(
        &mut self,
        view: &GroundView,
        tiles: &[Tile],
        terrain: Option<(&mut S, f32)>,
        clock: Clock,
    ) -> usize {
        self.draw_relief(view, tiles, terrain, clock, false)
    }

    /// The tiles of the frame's relief so far (its lifted draws'): where the relief round a viewshed's observers is
    /// drawn from the frame's
    #[must_use]
    pub fn drawn(&self) -> &HashSet<Tile> {
        &self.drawn
    }

    /// Leaves out of the observers' cubes the tiles of the frame's relief that `refined` says the relief round them
    /// draws finer (`GroundDraw::kept`)
    pub fn keep_around(&mut self, refined: impl Fn(&Tile) -> bool) {
        for draw in self.draws.iter_mut().filter(|d| d.lifted && !d.around) {
            if draw.ids.iter().any(&refined) {
                draw.kept = Some(runs(&draw.ids, |t| !refined(t)));
            }
        }
    }

    /// Records the relief round a viewshed's observers over `tiles` (what the frame's relief kept there, `keep_around`,
    /// leaves uncovered), for their cubes alone (`GroundDraw::around`)
    pub fn draw_around<S: GroundSource + ?Sized>(
        &mut self,
        view: &GroundView,
        tiles: &[Tile],
        terrain: (&mut S, f32),
        clock: Clock,
    ) {
        if !tiles.is_empty() {
            self.draw_relief(view, tiles, Some(terrain), clock, true);
        }
    }

    /// Records the relief's ground over `tiles` (`draw_ground`, `draw_around`); the draw's index
    fn draw_relief<S: GroundSource + ?Sized>(
        &mut self,
        view: &GroundView,
        tiles: &[Tile],
        mut terrain: Option<(&mut S, f32)>,
        clock: Clock,
        around: bool,
    ) -> usize {
        let first = (self.data.len() / INSTANCE) as u32;

        let lifted = self.write_instances(view, tiles, &[], terrain.as_mut().map(|(s, _)| &mut **s), clock);
        let relief = terrain.as_ref().map_or(0.0, |(_, exaggeration)| *exaggeration);

        if relief > 0.0 && !around {
            self.drawn.extend(lifted);
        }
        self.draws.push(GroundDraw {
            first,
            count: (self.data.len() / INSTANCE) as u32 - first,
            lifted: relief > 0.0,
            uniforms: GroundUniforms {
                look: [0.0; 4],
                fog: [0.0, 0.0, 0.0, relief],
                range: [0.0; 4],
            },
            pages: None,
            composed: None,
            heights: terrain.map(|(source, _)| source.pool().image().object()),
            tiles: tiles.iter().map(|&t| bounds(t)).collect(),
            ids: tiles.to_vec(),
            around,
            kept: None,
        });

        self.draws.len() - 1
    }

    /// The ground of the frame (its first draw) that `keep` accepts (by the Mercator bounds of its tiles): runs of
    /// consecutive tiles, each one draw again of a ground layer; none before the ground is drawn
    pub fn ground_runs(&self, keep: impl Fn(DVec2, DVec2) -> bool) -> Vec<Range<u32>> {
        self.ground_drawn()
            .map_or_else(Vec::new, |ground| runs(&ground.tiles, |&(min, max)| keep(min, max)))
    }

    /// Lists into `list` the ground of the frame drawn again as `material` (a ground layer's: the ground's vertices,
    /// a fragment of its own): one draw a run of `runs` (`ground_runs`), the ground's own mesh and group by its
    /// handles (`Resources for Ground`), the grid's indices as the ground draws them (`curved`: `GroundView::curved`)
    pub fn draw_again(&self, list: &mut DrawList, material: Material, curved: bool, runs: &[Range<u32>]) {
        let Some((k, ground)) = self.first_drawn() else {
            return;
        };
        let indices = indices(ground.lifted, curved);
        let handle = Handle(k as u32);

        for run in runs {
            list.push_instanced(
                material,
                (handle, handle),
                (indices.start, indices.end),
                (ground.first + run.start, ground.first + run.end),
            );
        }
    }

    /// Whether the ground of this frame is lifted by the relief (the ground layers then test its depth)
    #[must_use]
    pub fn ground_lifted(&self) -> bool {
        self.ground_drawn().is_some_and(|ground| ground.lifted)
    }

    /// The ground of the frame: its first draw of tiles, under all the others; none before it is drawn
    #[must_use]
    pub fn ground_drawn(&self) -> Option<&GroundDraw> {
        self.first_drawn().map(|(_, ground)| ground)
    }

    /// `ground_drawn` and its index among the frame's draws
    fn first_drawn(&self) -> Option<(usize, &GroundDraw)> {
        self.draws.iter().enumerate().find(|(_, draw)| draw.count > 0)
    }

    /// Records the pages of a mask made of a layer's polygons over `tiles`, `side` texels a side, for the layer to draw
    /// into (`pages`): `page_content`, what it draws there. The frame shows none of them (a draw of no tile); a raster
    /// layer is cut by them (`ground_pages::MaskPages`), its own draw recorded after. All composed at once, however
    /// many: a layer waits for its mask. The draw's index, None when the GPU makes no such pages
    pub fn draw_mask(
        &mut self,
        gpu: &dyn Gpu,
        side: u32,
        tiles: &[Tile],
        page_content: &PageContent,
        frame: u64,
    ) -> Option<usize> {
        let slots = tiles.len().next_power_of_two().max(MASK_SLOTS);
        let group = self.pages_of(gpu, side, slots, true)?;
        let pages = &mut self.composed[group];

        pages.unbounded = true;
        for &tile in tiles {
            pages.page(tile, &[], Some(page_content.over(tile)), frame);
        }
        Some(self.pages_only(group))
    }

    /// Records the pages of `source` cut by its mask of data, over the tiles it is drawn with, for the 3D layers it is
    /// draped on: they read these pages (`pages`) as they would its own tiles, straight colors at its own opacity and
    /// saturation, which stay the drape's. The frame shows none of them (a draw of no tile). Only the pages of this
    /// frame's tiles are kept. The draw's index, None when the GPU makes no such pages
    pub fn draw_cut<S: GroundSource + ?Sized>(&mut self, gpu: &dyn Gpu, source: &mut S, clock: Clock) -> Option<usize> {
        let tiles = source.tiles().to_vec();
        let slots = tiles.len().next_power_of_two().max(MASK_SLOTS);
        let group = self.pages_of(gpu, source.pool().side(), slots, true)?;
        let pages = &mut self.composed[group];

        pages.unbounded = true;
        pages.colors = Colors::Straight;

        let mut samples = Vec::with_capacity(tiles.len());
        let mut masks = Vec::with_capacity(tiles.len());

        source.samples(&tiles, clock, &mut samples);
        source.masks(&tiles, &mut masks);

        let (pool, look) = (source.pool(), source.look());

        for ((tile, sample), mask) in tiles.into_iter().zip(samples).zip(masks) {
            let Some(mask) = mask else {
                continue;
            };
            let layer = PageLayer {
                pool,
                // A draped tile shows at once, with no fade
                sample: Sample {
                    back: None,
                    fade: 1.0,
                    ..sample
                },
                look: Look {
                    opacity: 1.0,
                    saturation: 1.0,
                    ..look
                },
                mask: Some(mask),
            };

            pages.page(tile, &[layer], None, clock.frame);
        }
        pages.keep_asked(clock.frame);

        Some(self.pages_only(group))
    }

    /// Records a draw of no tile whose pages are group `group`'s: its index
    fn pages_only(&mut self, group: usize) -> usize {
        self.draws.push(GroundDraw {
            first: (self.data.len() / INSTANCE) as u32,
            count: 0,
            lifted: false,
            uniforms: GroundUniforms {
                look: [0.0; 4],
                fog: [0.0; 4],
                range: [0.0; 4],
            },
            pages: None,
            composed: Some(group),
            heights: None,
            tiles: Vec::new(),
            ids: Vec::new(),
            around: false,
            kept: None,
        });

        self.draws.len() - 1
    }

    /// Records one draw for a group of sources (prepared for this frame, consecutive and shown in the same columns of
    /// the canvas), in relief over `terrain` (prepared too) when given: its vertical exaggeration. A single source is
    /// read from its own pool unless a mask of data cuts it; several are composed into a page a tile first
    /// (`ground_pages`, made in `gpu`'s memory), only where what they show changed. `fog`: color and range of the
    /// atmosphere's fog. `page_content`: what the layers after the group draw into its pages (a vector style's fills
    /// and lines), and the ground's own tiles, drawn when no source has any: a page a tile then, even for one source or
    /// none. Returns the draw's index, None when there is no tile to draw, or nothing of the sources to show and no
    /// page (their tiles all missing)
    #[expect(
        clippy::too_many_arguments,
        reason = "the ground's draw: what it reads, each its own"
    )]
    pub fn draw<S: GroundSource + ?Sized>(
        &mut self,
        gpu: &dyn Gpu,
        view: &GroundView,
        sources: &mut [&mut S],
        mut terrain: Option<(&mut S, f32)>,
        clock: Clock,
        fog: Option<([f32; 3], [f32; 2])>,
        page_content: Option<(&PageContent, &[Tile])>,
    ) -> Option<usize> {
        let own = page_content.map_or(&[][..], |(_, own)| own);
        let levels: Vec<_> = sources.iter().map(|s| (s.max_z(), s.tiles())).collect();
        let (base, shown) = tiles_drawn(&levels, own)?;
        let mut tiles = shown.to_vec();
        let slots = base.map_or_else(
            || tiles.len().next_power_of_two().max(VECTOR_PAGE_SLOTS),
            |base| sources[base].pool().slots(),
        );
        // A source cut by a mask of data is cut in its page: composed even when alone
        let masked = sources.iter().any(|source| source.masked());
        let composed = (sources.len() > 1 || page_content.is_some() || masked)
            .then(|| self.composed_pages(gpu, sources, (slots, base.is_none()), page_content.is_some()))
            .flatten();
        let over = page_content.map(|(page_content, _)| page_content);
        let samples: Vec<Sample> = match (composed, sources.first_mut()) {
            (Some(group), _) => {
                // On flat ground a tile may be drawn as its four children (their pages shown in its place)
                let flat = terrain.is_none();

                compose(&mut self.composed[group], (&mut tiles, flat), sources, over, clock)
            }
            (None, Some(source)) => {
                let mut samples = Vec::with_capacity(tiles.len());

                source.samples(&tiles, clock, &mut samples);
                samples
            }
            (None, None) => Vec::new(),
        };

        // Nothing of the sources to show (none of their tiles there yet, or none at all: a source whose tiles fail)
        // and no page of layers: no draw, the caller draws the ground alone in its place
        if over.is_none() && samples.iter().all(|sample| *sample == Sample::NONE) {
            return None;
        }

        let first = (self.data.len() / INSTANCE) as u32;
        let lifted = self.write_instances(view, &tiles, &samples, terrain.as_mut().map(|(s, _)| &mut **s), clock);
        let relief = terrain.as_ref().map_or(0.0, |(_, exaggeration)| *exaggeration);

        if relief > 0.0 {
            self.drawn.extend(lifted);
        }

        let ([r, g, b], [start, end]) = fog.unwrap_or(([0.0; 3], [0.0; 2]));
        // With no source, the pages hold what layers draw into them alone: shown as these layers are, as a whole
        let look = sources.first().map_or_else(
            || Look {
                opacity: over.map_or(1.0, |page_content| page_content.opacity),
                saturation: 1.0,
                clip: over.map_or([0.0, f32::MAX], |page_content| page_content.clip),
            },
            |source| source.look(),
        );
        // A composed page has its raster layers' opacity and saturation already
        let (opacity, saturation) = if composed.is_some() && !sources.is_empty() {
            (1.0, 1.0)
        } else {
            (look.opacity, look.saturation)
        };
        let pages = match composed {
            Some(group) => Some(self.composed[group].pool().image().object()),
            None => sources.first().map(|source| source.pool().image().object()),
        };

        self.draws.push(GroundDraw {
            first,
            count: (self.data.len() / INSTANCE) as u32 - first,
            lifted: relief > 0.0,
            uniforms: GroundUniforms {
                look: [opacity, saturation, look.clip[0], look.clip[1]],
                fog: [r, g, b, relief],
                range: [start, end, 1.0, if composed.is_some() { 1.0 } else { 0.0 }],
            },
            tiles: tiles.iter().map(|&t| bounds(t)).collect(),
            ids: tiles,
            kept: None,
            pages,
            composed,
            heights: terrain.map(|(source, _)| source.pool().image().object()),
            around: false,
        });

        Some(self.draws.len() - 1)
    }

    /// The composed pages of the frame's next group of `sources`, made again at the side of the largest of theirs
    /// (`VECTOR_PAGE_SIDE` at least when `with_vectors`: layers draw into them) and `slots` slots when they do not fit (`own`:
    /// over the ground's own tiles, the slots following their count: kept while they hold them); None when the GPU
    /// makes none
    fn composed_pages<S: GroundSource + ?Sized>(
        &mut self,
        gpu: &dyn Gpu,
        sources: &[&mut S],
        (slots, own): (usize, bool),
        with_vectors: bool,
    ) -> Option<usize> {
        let largest = sources.iter().map(|s| s.pool().side()).max().unwrap_or(1);
        let side = if with_vectors {
            largest.max(VECTOR_PAGE_SIDE)
        } else {
            largest
        };

        self.pages_of(gpu, side, slots, own)
    }

    /// The composed pages of the frame's next group, `side` texels a side, made again when they do not fit (`own`:
    /// their slots following the count of tiles, kept while they hold `slots`); None when the GPU makes none
    fn pages_of(&mut self, gpu: &dyn Gpu, side: u32, slots: usize, own: bool) -> Option<usize> {
        let group = self.groups;
        let fits = |pages: &GroundPages| {
            pages.pool().side() == side
                && (pages.pool().slots() == slots.max(1) || (own && pages.pool().slots() >= slots))
        };

        if self.composed.get(group).is_none_or(|pages| !fits(pages)) {
            let pages = GroundPages::new(gpu, side, slots).ok()?;

            if group < self.composed.len() {
                self.composed[group] = pages;
            } else {
                self.composed.push(pages);
            }
        }
        self.composed[group].unbounded = self.one_frame;
        self.composed[group].colors = Colors::Premultiplied;
        self.groups += 1;

        Some(group)
    }

    /// The instances of a draw added to `data`, one per tile: its rect on the plane and in Mercator, the page it reads
    /// (`samples`, in the tiles' order; none past them), the terrain's heights around it; the tiles with an elevation
    /// tile over them
    fn write_instances<S: GroundSource + ?Sized>(
        &mut self,
        view: &GroundView,
        tiles: &[Tile],
        samples: &[Sample],
        terrain: Option<&mut S>,
        clock: Clock,
    ) -> Vec<Tile> {
        let mut lifted = Vec::new();
        // The terrain's heights around each tile, none without terrain
        let mut heights = Vec::with_capacity(tiles.len());

        if let Some(source) = terrain {
            source.heights_of(tiles, clock.frame, &mut heights);
        }

        for (k, &tile) in tiles.iter().enumerate() {
            let (min, max) = bounds(tile);
            let shift = world_shift(DVec2::new(f64::midpoint(min.x, max.x), 0.0), view.center);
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
            samples.get(k).unwrap_or(&Sample::NONE).write(&mut self.data);

            let heights = heights.get(k).copied().unwrap_or([0.0, 0.0, 1.0, -1.0]);

            self.data.extend_from_slice(&heights);

            // An elevation tile over it (else flat: the relief round a viewshed's observers drawn there in its place)
            if heights[3] >= 0.0 {
                lifted.push(tile);
            }
        }

        lifted
    }
}

/// The page of each of `tiles` in `pages`, each layer of `sources` drawn into it (`GroundPages::page`: composed
/// again where they changed). On `flat` ground, a tile whose page waits for a later frame is replaced in `tiles` by
/// its four children when each has a page (`GroundPages::children`): the relief's tiles are kept, its heights read a
/// tile
fn compose<S: GroundSource + ?Sized>(
    pages: &mut GroundPages,
    (tiles, flat): (&mut Vec<Tile>, bool),
    sources: &mut [&mut S],
    page_content: Option<&PageContent>,
    clock: Clock,
) -> Vec<Sample> {
    let asked = std::mem::take(tiles);
    let mut pages_shown = Vec::with_capacity(asked.len());
    // Each source is asked once for all the tiles, not once a tile (`GroundSource::samples`): those replaced by their
    // children below are sampled as the others
    let samples: Vec<Vec<Sample>> = sources
        .iter_mut()
        .map(|source| {
            let mut samples = Vec::with_capacity(asked.len());

            source.samples(&asked, clock, &mut samples);
            samples
        })
        .collect();
    let masks: Vec<Vec<Option<PageMask>>> = sources
        .iter()
        .map(|source| {
            let mut masks = Vec::with_capacity(asked.len());

            source.masks(&asked, &mut masks);
            masks
        })
        .collect();
    let shown: Vec<(&Pool, Look, bool)> = sources
        .iter()
        .map(|source| (source.pool(), source.look(), source.masked()))
        .collect();

    tiles.reserve(asked.len());
    for (k, &tile) in asked.iter().enumerate() {
        let children = (flat && page_content.is_some())
            .then(|| pages.children(tile, asked.len() - k - 1, clock.frame))
            .flatten();

        if let Some(children) = children {
            for (child, sample) in children {
                tiles.push(child);
                pages_shown.push(sample);
            }

            continue;
        }

        let layers: Vec<PageLayer<'_>> = shown
            .iter()
            .zip(samples.iter().zip(&masks))
            .map(|(&(pool, look, masked), (samples, masks))| {
                let mask = masks[k];

                PageLayer {
                    pool,
                    // A masked source is not drawn where its mask has no tile yet
                    sample: if masked && mask.is_none() {
                        Sample::NONE
                    } else {
                        samples[k]
                    },
                    look,
                    mask,
                }
            })
            .collect();

        tiles.push(tile);
        pages_shown.push(pages.page(
            tile,
            &layers,
            page_content.map(|page_content| page_content.over(tile)),
            clock.frame,
        ));
    }

    pages_shown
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

/// The indices of the grid a tile draws: in relief the full grid and its skirt, else the full grid where its edges are
/// `curved` (`GroundView::curved`), two triangles on Web Mercator's plane
#[must_use]
pub fn indices(lifted: bool, curved: bool) -> Range<u32> {
    if lifted {
        0..tile_grid::FULL + tile_grid::SKIRT
    } else if curved {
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

/// The tiles a group's `sources` (the deepest level of each and its tiles) are drawn over, and the source they are the
/// tiles of (none: the ground's `own`): those of the source with the finest ones (each samples its own level there,
/// enlarged past its deepest): the first's would draw an ortho over a plan of fewer levels at the plan's, and nothing
/// of the group where the first starts deeper (a region's) than the view. The ground's `own` tiles, given under what
/// layers draw into the pages, where the sources stop short of the view's level: a page of a source's deepest tile,
/// enlarged, would blur the fills and lines drawn into it. None when there is no tile to draw
#[must_use]
pub fn tiles_drawn<'a>(sources: &[(u8, &'a [Tile])], own: &'a [Tile]) -> Option<(Option<usize>, &'a [Tile])> {
    let deepest = |tiles: &[Tile]| tiles.iter().map(|tile| tile.0).max();
    let base = finest(
        sources
            .iter()
            .map(|&(max_z, tiles)| (!tiles.is_empty()).then_some(max_z)),
    );
    let tiles = base.map(|base| sources[base].1);

    match tiles {
        Some(tiles) if deepest(own) <= deepest(tiles) => Some((base, tiles)),
        _ => (!own.is_empty()).then_some((None, own)),
    }
}

/// Of a group's sources (the deepest level of each with tiles to draw, None without), the one with the deepest, the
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
    use crate::renderer::custom::ground::{GroundLayerDraws, GroundLayerView};
    use isard_rhi::memory::{ArrayFormat, Numbers, Released};

    const VIEW: GroundView = GroundView {
        center: DVec2::new(0.5065, 0.3442),
        world_size: 4096.0 * 512.0,
        curved: false,
    };

    /// A source of `tiles` up to `max_z`, its tiles of `side` texels, each tile showing the whole of slot 0
    struct Source {
        tiles: Vec<Tile>,
        max_z: u8,
        pool: Pool,
        opacity: f32,
        /// Its tiles all missing (a source answering 404): nothing to sample
        missing: bool,
    }

    impl Source {
        fn new(side: u32, max_z: u8, tiles: Vec<Tile>, opacity: f32) -> Self {
            Self {
                tiles,
                max_z,
                pool: Pool::new(&Numbers::default(), ArrayFormat::Rgba8, side, 4).expect("a pool"),
                opacity,
                missing: false,
            }
        }
    }

    impl GroundSource for Source {
        fn pool(&self) -> &Pool {
            &self.pool
        }

        fn max_z(&self) -> u8 {
            self.max_z
        }

        fn tiles(&self) -> &[Tile] {
            &self.tiles
        }

        fn look(&self) -> Look {
            Look {
                opacity: self.opacity,
                saturation: 1.0,
                clip: [0.0, 1.0],
            }
        }

        fn sample(&mut self, _: Tile, _: Clock) -> Sample {
            if self.missing {
                return Sample::NONE;
            }

            Sample {
                front: Some((0, [0.0, 0.0, 1.0, 1.0])),
                back: None,
                fade: 1.0,
            }
        }

        fn heights(&mut self, _: Tile, _: u64) -> [f32; 4] {
            [0.0, 0.0, 1.0, -1.0]
        }
    }

    const CLOCK: Clock = Clock {
        frame: 1,
        now: 0.0,
        fade_ms: 0.0,
    };

    /// The look of draw `k` of `ground`: opacity, saturation, columns
    fn look(ground: &Ground, k: usize) -> Vec<f32> {
        let uniforms = ground.uniforms();
        let at = k * UNIFORM_STRIDE as usize;

        bytemuck::cast_slice(&uniforms[at..at + 16]).to_vec()
    }

    #[test]
    fn a_group_is_drawn_over_the_tiles_of_its_finest_source_from_its_pages_composed_once() {
        let (gpu, view) = (Numbers::default(), VIEW);
        let (mut plan, mut photos) = (
            Source::new(256, 10, vec![(10, 518, 352)], 0.5),
            Source::new(512, 14, vec![(14, 8297, 5634), (14, 8298, 5634)], 1.0),
        );
        let mut ground = Ground::default();
        let index = ground.draw(&gpu, &view, &mut [&mut plan, &mut photos], None, CLOCK, None, None);
        let draw = &ground.draws()[0];

        assert_eq!(index, Some(0));
        assert_eq!((draw.first, draw.count, draw.lifted), (0, 2, false));
        assert_eq!(ground.instances().len(), 2 * INSTANCE);
        // Its pages, as large as the largest source's tiles, their opacity and saturation in them
        assert_eq!(ground.composed[0].pool().side(), 512);
        assert_eq!(draw.pages, Some(ground.composed[0].pool().image().object()));
        assert_eq!(look(&ground, 0), [1.0, 1.0, 0.0, 1.0]);
        // A page a tile, composed this frame; the next, nothing changed: none
        assert_eq!(ground.compositions(0).len(), 2);
        ground.begin_frame();
        ground.draw(&gpu, &view, &mut [&mut plan, &mut photos], None, CLOCK, None, None);
        assert_eq!(ground.compositions(0).len(), 0);
    }

    #[test]
    fn a_source_with_nothing_to_show_records_no_draw() {
        let (gpu, view) = (Numbers::default(), VIEW);
        let mut failing = Source {
            missing: true,
            ..Source::new(256, 6, vec![(6, 32, 22), (6, 32, 23)], 1.0)
        };
        let mut ground = Ground::default();

        // Its tiles all missing: no draw, the caller draws the ground alone in its place
        assert_eq!(
            ground.draw(&gpu, &view, &mut [&mut failing], None, CLOCK, None, None),
            None
        );
        assert_eq!(ground.draws().len(), 0);
        assert_eq!(ground.instances().len(), 0);

        // Its tiles there: drawn
        failing.missing = false;
        assert_eq!(
            ground.draw(&gpu, &view, &mut [&mut failing], None, CLOCK, None, None),
            Some(0)
        );
    }

    #[test]
    fn a_mask_s_pages_are_all_composed_at_once_and_show_nothing() {
        use crate::renderer::ground_pages::PageContent;

        let (gpu, view) = (Numbers::default(), VIEW);
        let mut ground = Ground::default();
        let tiles: Vec<Tile> = (0..40).map(|x| (12, 2074 + x, 1408)).collect();
        let mask = ground
            .draw_mask(&gpu, VECTOR_PAGE_SIDE, &tiles, &PageContent::default(), CLOCK.frame)
            .expect("pages");

        // A page for each tile, past the budget of a frame's; no tile of the ground drawn, nor any ground yet
        assert_eq!(ground.compositions(mask).len(), tiles.len());
        assert_eq!(ground.draws()[mask].count, 0);
        assert_eq!(ground.list(mask, &view).runs().count(), 0);
        assert!(ground.ground_drawn().is_none());

        let mut source = Source::new(256, 14, vec![(14, 8297, 5634)], 1.0);
        let drawn = ground
            .draw(&gpu, &view, &mut [&mut source], None, CLOCK, None, None)
            .expect("the source's draw");

        assert_eq!(ground.ground_drawn().map(|draw| draw.count), Some(1));
        assert!(ground.list(drawn, &view).runs().count() > 0);
    }

    #[test]
    fn the_ground_s_own_tiles_are_drawn_only_where_the_sources_stop_short() {
        let (deep, shallow, own) = ([(14, 8297, 5634)], [(12, 2074, 1408)], [(13, 4148, 2817)]);
        let drawn = |own| tiles_drawn(&[(12, &shallow[..]), (14, &deep[..])], own);

        assert_eq!(drawn(&own), Some((Some(1), &deep[..])));
        assert_eq!(tiles_drawn(&[(12, &shallow[..])], &own), Some((None, &own[..])));
        assert_eq!(tiles_drawn(&[(12, &[][..])], &own), Some((None, &own[..])));
        assert_eq!(tiles_drawn(&[], &[]), None);
    }

    #[test]
    fn pages_with_no_source_show_as_the_layers_drawn_into_them() {
        use crate::renderer::ground_pages::PageContent;

        let (gpu, view) = (Numbers::default(), VIEW);
        let mut ground = Ground::default();
        // A vector layer at half opacity, on the left of a swipe at 300 pixels
        let page_content = PageContent {
            opacity: 0.5,
            clip: [0.0, 300.0],
            ..PageContent::default()
        };
        let tiles = [(12, 2074, 1408)];
        let index = ground.draw::<Source>(&gpu, &view, &mut [], None, CLOCK, None, Some((&page_content, &tiles)));

        assert_eq!(index, Some(0));
        // Its opacity and columns are the draw's: the page holds its fills and lines as they are
        assert_eq!(look(&ground, 0), [0.5, 1.0, 0.0, 300.0]);
    }

    #[test]
    fn layers_draw_into_pages_of_the_grounds_own_tiles_where_the_sources_stop_short() {
        use crate::renderer::ground_pages::PageContent;

        let (gpu, view) = (Numbers::default(), VIEW);
        let page_content = PageContent::default();
        let own = [(12, 2074, 1408), (12, 2075, 1408)];
        // A shaded relief of six levels under a vector style seen at level 12: the pages are the ground's tiles'
        let mut shallow = Source::new(256, 6, vec![(6, 32, 22)], 1.0);
        let mut ground = Ground::default();

        ground.draw(
            &gpu,
            &view,
            &mut [&mut shallow],
            None,
            CLOCK,
            None,
            Some((&page_content, &own)),
        );
        assert_eq!(ground.draws()[0].ids, own);

        // A source as deep as the view: its own tiles
        let mut deep = Source::new(256, 19, vec![(12, 2074, 1408)], 1.0);
        let mut ground = Ground::default();

        ground.draw(
            &gpu,
            &view,
            &mut [&mut deep],
            None,
            CLOCK,
            None,
            Some((&page_content, &own)),
        );
        assert_eq!(ground.draws()[0].ids, [(12, 2074, 1408)]);
    }

    #[test]
    fn a_single_layer_is_read_from_its_own_pool() {
        let (gpu, view) = (Numbers::default(), VIEW);
        let mut source = Source::new(256, 12, vec![(12, 2074, 1408)], 0.5);
        let mut ground = Ground::default();

        ground.draw(&gpu, &view, &mut [&mut source], None, CLOCK, None, None);
        assert_eq!(ground.draws()[0].pages, Some(source.pool.image().object()));
        assert_eq!(look(&ground, 0), [0.5, 1.0, 0.0, 1.0]);
        assert!(ground.compositions(0).is_empty());
    }

    #[test]
    fn a_draws_group_reads_its_own_slot_of_the_uniforms() {
        let (gpu, view) = (Numbers::default(), VIEW);
        let mut source = Source::new(256, 12, vec![(12, 2074, 1408)], 1.0);
        let mut ground = Ground::default();

        ground.draw(&gpu, &view, &mut [&mut source], None, CLOCK, None, None);
        ground.draw(&gpu, &view, &mut [&mut source], None, CLOCK, None, None);

        let uniforms = isard_rhi::memory::Buffer::new(7, 2 * UNIFORM_STRIDE, Released::default());
        let group = ground.group(1, &uniforms);

        assert_eq!(group.offset, Some(UNIFORM_STRIDE as u32));
        assert_eq!(group.objects[0], None);
        assert_eq!(ground.draws()[1].first, 1);
    }

    #[test]
    fn nothing_is_drawn_without_tiles() {
        let (gpu, view) = (Numbers::default(), VIEW);
        let mut source = Source::new(256, 12, Vec::new(), 1.0);

        assert_eq!(
            Ground::default().draw(&gpu, &view, &mut [&mut source], None, CLOCK, None, None),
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

    /// A ground layer over `ground`, prepared where `keep` accepts the tiles
    fn prepare(layer: &mut GroundLayerDraws, ground: &Ground, keep: impl Fn(DVec2, DVec2) -> bool) {
        layer.prepare(
            &Numbers::default(),
            ground,
            &GroundLayerView {
                center: DVec2::ZERO,
                bounds: (DVec2::ZERO, DVec2::ONE),
                zoom: 14.0,
                pixel_ratio: 1.0,
                fog: None,
                curved: false,
            },
            keep,
        );
    }

    fn ground_layer() -> GroundLayerDraws {
        let code = "fn ground(offset: vec2f) -> vec4f { return vec4f(0.5); }";

        GroundLayerDraws::new(&Numbers::default(), code, &[], 40_075_016.0).unwrap()
    }

    #[test]
    fn a_ground_layer_draws_again_the_tiles_it_meets_of_the_first_ground_drawn() {
        let (gpu, view) = (Numbers::default(), VIEW);
        let mut photos = Source::new(256, 14, vec![(14, 8297, 5634), (14, 8298, 5634), (14, 8299, 5634)], 1.0);
        let mut ground = Ground::default();
        let mut layer = ground_layer();

        // The pages of a mask, a draw of no tile recorded before: not the ground
        ground.draw_mask(
            &gpu,
            VECTOR_PAGE_SIDE,
            &[(14, 8297, 5634)],
            &PageContent::default(),
            CLOCK.frame,
        );
        prepare(&mut layer, &ground, |_, _| true);
        assert_eq!(layer.list().count(), 0, "no ground yet");

        let drawn = ground
            .draw(&gpu, &view, &mut [&mut photos], None, CLOCK, None, None)
            .unwrap();
        let first = ground.draws()[drawn].first;
        let instances = |layer: &GroundLayerDraws| -> Vec<_> {
            layer
                .list()
                .runs()
                .flat_map(|(_, draws)| draws)
                .map(|draw| (draw.bindings, draw.instances))
                .collect()
        };

        prepare(&mut layer, &ground, |_, _| true);
        assert_eq!(instances(&layer), [(Handle(drawn as u32), (first, first + 3))]);
        // The tile in the middle out of its bounds: a draw each side
        let middle = 8298.5 / 16_384.0;

        prepare(&mut layer, &ground, |min, max| !(min.x < middle && middle < max.x));
        assert_eq!(
            instances(&layer),
            [
                (Handle(drawn as u32), (first, first + 1)),
                (Handle(drawn as u32), (first + 2, first + 3)),
            ]
        );

        layer.visible = false;
        prepare(&mut layer, &ground, |_, _| true);
        assert_eq!(layer.list().count(), 0, "hidden");
    }

    #[test]
    fn a_ground_layer_s_material_is_made_again_when_the_relief_comes_or_goes() {
        let (gpu, view) = (Numbers::default(), VIEW);
        let tiles = vec![(14, 8297, 5634)];
        let mut photos = Source::new(256, 14, tiles.clone(), 1.0);
        let mut relief = Source::new(256, 14, tiles, 1.0);
        let mut ground = Ground::default();
        let mut layer = ground_layer();
        let mut material = |terrain: Option<(&mut Source, f32)>| {
            ground.begin_frame();
            ground.draw(&gpu, &view, &mut [&mut photos], terrain, CLOCK, None, None);
            prepare(&mut layer, &ground, |_, _| true);

            layer.list().runs().map(|(material, _)| material).next()
        };
        let flat = material(None);
        let lifted = material(Some((&mut relief, 1.0)));

        assert!(flat.is_some() && lifted.is_some());
        assert_ne!(flat, lifted);
        // Its description is the first's: the same material again
        assert_eq!(material(None), flat);
    }
}
