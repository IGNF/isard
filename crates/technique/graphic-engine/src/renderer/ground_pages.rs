//! The pages of the ground (`GroundPages`): one texture for each tile the ground draws, holding every raster layer over
//! that tile. The layers are drawn into it one after the other, off the frame (`Material::ComposePage`): each tile fades
//! in over its stand-in, with its layer's saturation and opacity. The layers of fills and lines then draw their own
//! content over them (`PageContent`). The ground reads one page a tile, whatever the number of layers.
//!
//! The mipmaps of the pages composed in a frame are made after the last of them, all at once (the ground reads a page
//! seen from afar at its smaller levels, as a model's texture).
//!
//! A page is composed again only when what is drawn into it changes: its fingerprint (each layer's pool, slots, uv
//! rects, fade-in, opacity and saturation) or a tile its layers' pools took in or let go over its area since it was
//! composed. At rest no page is composed. The slots of the pages the ground drew least recently are taken back when
//! the pool is full. Which layers form a group (consecutive raster layers shown in the same columns of the canvas) is
//! the caller's.
//!
//! A layer may be cut by a mask of data as it is drawn into a page (`PageMask`): kept where another pool's tile over
//! the page is opaque, or where the altitudes its colors encode lie in a range, or the reverse (`Cut`). The other
//! pool is read through a copy of its table of tiles (`MaskPages`), so that a layer can be cut by a layer of its own
//! group.

use crate::renderer::draw::{Bindings, Draw, DrawList, Material, Mesh, Pass, Passes, Resources, Span};
use crate::renderer::graph::Target;
use crate::renderer::ground::{Look, UNIFORM_STRIDE};
use crate::renderer::pages::{Pool, Sample, Tile, bounds, crop};
use crate::renderer::view::{NO_CLIP, ViewUniforms};
use glam::DVec2;
use isard_rhi::memory::{Buffer, Gpu, Group, Handle, Image, Object, TargetFormat};
use std::collections::HashMap;
use std::hash::{Hash, Hasher};
use std::rc::Rc;

/// The pages composed again in a frame at most, past which a page whose layers changed keeps what it shows until a
/// later frame (a new page is composed whatever the count: else a hole). A tile arriving in a layer's pool, or a
/// layer's opacity dragged, composes again every page it touches at once: 73 pages of four layers in
/// `raster_layers_to_the_horizon`'s view cost 3.3 ms more of a whole frame (45 µs a page, their mipmaps 0.1 ms in all;
/// Apple M5, wgpu on Metal, `composition_burst_time`), and a large canvas draws a few hundred. 64 keep a burst near
/// 3 ms of the frame, a page late by a frame or a few, as MapLibre and Cesium spread their tiles' work over frames
const RECOMPOSED_PER_FRAME: usize = 64;

/// The pages layers draw into (`PageContent`) composed in a frame at most. Such a page costs a draw per sublayer of the
/// style with something in each vector tile over it (a plan's: 50 to 100 draws a page, against a draw a raster
/// layer), and a change of the zoom's level, or a pan, asks for every page of the view at once: `flood` dragged drew
/// up to 2896 draws in one frame, 498 with this budget. Past the count a page changed keeps what it shows, and a new
/// one shows its nearest ancestor's page, on flat ground its four children's (`children`), else nothing yet, as a
/// raster tile not loaded yet; the pages are `late` then, and the map draws another frame. The pages nearest to the
/// eye are asked first
const VECTOR_PAGES_PER_FRAME: usize = 4;

/// A layer of a page: its pool, what it has on the page's tile, how it shows
#[derive(Clone, Copy)]
pub struct PageLayer<'a> {
    /// Its pool
    pub pool: &'a Pool,
    /// What its pool has on the tile (`GroundSource::sample`)
    pub sample: Sample,
    /// Its opacity and saturation (its columns are the ground's draw's)
    pub look: Look,
    /// What cuts it in the page (none: all of it drawn)
    pub mask: Option<PageMask>,
}

/// How a mask's tile cuts a layer: where the layer is kept
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Cut {
    /// Kept where the mask leaves it out, and the reverse
    pub outside: bool,
    /// The mask's colors read as altitudes, the layer kept where they lie in a range (none: kept by the mask's alpha)
    pub altitudes: Option<AltitudeRange>,
}

/// The altitudes a mask keeps a layer at, read from the colors of its tiles
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AltitudeRange {
    /// What a pixel's red, green and blue bytes are multiplied by, and the constant added: its altitude (metres)
    pub weights: [f32; 4],
    /// The lowest and the highest altitude kept (metres, both kept)
    pub range: [f32; 2],
}

/// What cuts a layer in the page of a tile: the tile of another pool over it
#[derive(Clone, Copy)]
pub struct PageMask {
    /// The other pool's image
    pool: Object,
    /// The slot of its tile over the page's (the tile itself, or its nearest ancestor), and the page's uv rect in it
    at: (u16, [f32; 4]),
    /// When that slot last changed (`pages::Page::generation`): the page is composed again then
    generation: u64,
    cut: Cut,
}

/// The tiles of a pool a layer is cut by, as they were when the frame began: the pool's image and a copy of which
/// tile is in which slot. A copy, because the pool's owner is prepared and drawn in the same frame, possibly in the
/// same group as the layer it cuts
pub struct MaskPages {
    image: Rc<Image>,
    /// The slot of each tile, and when it last changed (`pages::Page::generation`)
    slots: HashMap<Tile, (u16, u64)>,
    generation: u64,
    cut: Cut,
}

impl MaskPages {
    /// The tiles `pool` holds now, cutting a layer as `cut` says
    #[must_use]
    pub fn of(pool: &Pool, cut: Cut) -> Self {
        Self {
            image: pool.shared_image(),
            slots: pool
                .loaded()
                .filter_map(|(tile, slot)| Some((tile, (slot, pool.page(slot)?.generation))))
                .collect(),
            generation: pool.generation(),
            cut,
        }
    }

    /// The generation of the pool it was copied at (`Pool::generation`): another, and it is out of date
    #[must_use]
    pub fn generation(&self) -> u64 {
        self.generation
    }

    /// What cuts the page of `tile`: the pool's tile there, else its nearest ancestor's part over it; none while the
    /// pool has neither (the layer is not drawn there yet)
    #[must_use]
    pub fn over(&self, tile: Tile) -> Option<PageMask> {
        let (z, x, y) = tile;

        (0..=z).find_map(|up| {
            let ancestor = (z - up, x >> up, y >> up);
            let &(slot, generation) = self.slots.get(&ancestor)?;

            Some(PageMask {
                pool: self.image.object(),
                at: (slot, crop(tile, ancestor)),
                generation,
                cut: self.cut,
            })
        })
    }
}

/// The uniforms of a layer drawn into a page, as `compose_page.wgsl` reads them
#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct LayerUniforms {
    front: [f32; 4],
    back: [f32; 4],
    /// Slot of the tile, of its stand-in (-1: none), the fade-in, unused
    slots: [f32; 4],
    /// Opacity, saturation, 1 when its colors are written straight (`Colors::Straight`), unused
    look: [f32; 4],
    /// The uv rect of the page in its mask's tile
    mask_uv: [f32; 4],
    /// Slot of its mask's tile (-1: no mask), 1 when kept outside the mask, 1 when the mask is read as altitudes
    mask: [f32; 4],
    /// `AltitudeRange::weights`, then its range
    mask_weights: [f32; 4],
    mask_range: [f32; 4],
}

/// What the layers after a group draw into its pages over its raster layers (a vector style's fills and lines, off
/// the frame after the composition, from the page's own view): the pieces they hold (a vector tile each: its extent in
/// Mercator, its version) and what they are all drawn with (the style, the zoom's level). The page of a tile is
/// composed again when what lies over it changes. How the whole of it shows (`opacity`, `clip`) is the ground's draw's,
/// not the pages': layers that show alike share pages, and a change of either composes none again
pub struct PageContent {
    /// Each piece: its extent (min, max; Mercator) and its version
    pub pieces: Vec<((DVec2, DVec2), u64)>,
    /// What every piece is drawn with
    pub state: u64,
    /// The opacity of the whole (a layer's own, over its features'): the ground's draw's when no raster layer is
    /// under it in the pages
    pub opacity: f32,
    /// The canvas's columns it shows in (a side of a swipe; `NO_COLUMNS`: all of it), set by who draws the ground
    pub clip: [f32; 2],
}

/// The whole canvas, as the columns a ground's draw shows in
pub const NO_COLUMNS: [f32; 2] = [-1e9, 1e9];

impl Default for PageContent {
    fn default() -> Self {
        Self {
            pieces: Vec::new(),
            state: 0,
            opacity: 1.0,
            clip: NO_COLUMNS,
        }
    }
}

impl PageContent {
    /// Whether it shows as the ground does, opaque and on the whole canvas: its pages can be the ground's own draw
    #[must_use]
    pub fn whole(&self) -> bool {
        self.opacity >= 1.0 && self.clip.map(f32::to_bits) == NO_COLUMNS.map(f32::to_bits)
    }

    /// The fingerprint of what lies over `tile`: the state, and each piece reaching into it
    #[must_use]
    pub fn over(&self, tile: Tile) -> u64 {
        let (min, max) = bounds(tile);
        let mut hasher = std::collections::hash_map::DefaultHasher::new();

        self.state.hash(&mut hasher);
        for ((piece_min, piece_max), version) in &self.pieces {
            if piece_min.cmplt(max).all() && piece_max.cmpgt(min).all() {
                piece_min.to_array().map(f64::to_bits).hash(&mut hasher);
                version.hash(&mut hasher);
            }
        }

        hasher.finish()
    }
}

/// A page of the pool: its slot, the fingerprint of what was drawn into it, the latest pool generation it saw, the
/// last frame the ground drew it
struct Page {
    slot: u16,
    fingerprint: u64,
    generation: u64,
    frame: u64,
}

/// How the colors of composed pages are written
#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq)]
pub(crate) enum Colors {
    /// Times their alpha: the ground lays the page over the frame
    Premultiplied,
    /// As a raster layer's own tiles: a 3D layer reads the page draped on it (`Ground::draw_cut`)
    Straight,
}

/// The pages of a group of layers: their pool, which tile is in which slot, the compositions of this frame (a list a
/// page, a draw a layer) and their uniforms
pub struct GroundPages {
    pool: Pool,
    pages: HashMap<Tile, Page>,
    /// The frame's compositions: each list, and the slot it draws into; the lists past `composed` are kept for their
    /// memory, empty
    lists: Vec<DrawList>,
    slots: Vec<u32>,
    tiles: Vec<Tile>,
    composed: usize,
    /// Layers draw into the frame's pages after their composition
    has_vectors: bool,
    /// A page waits for a later frame, past this frame's budget
    late: bool,
    /// No budget: every page composed in the frame that asks for it (`Ground::in_one_frame`, a mask's pages)
    pub(crate) unbounded: bool,
    /// How their colors are written
    pub(crate) colors: Colors,
    /// The uniforms of the frame's layer draws (a slot of `UNIFORM_STRIDE` each), the pool each reads and its mask's
    /// (its own again without a mask: the binding is never empty)
    uniforms: Vec<u8>,
    draws: Vec<(Object, Object)>,
    buffer: Option<Buffer>,
}

impl GroundPages {
    /// Pages of `side` texels, `slots` of them, made in `gpu`'s memory, none composed
    ///
    /// # Errors
    ///
    /// A pool past the GPU's targets
    pub fn new(gpu: &dyn Gpu, side: u32, slots: usize) -> Result<Self, String> {
        Ok(Self {
            pool: Pool::targets(gpu, side, slots)?,
            pages: HashMap::new(),
            lists: Vec::new(),
            slots: Vec::new(),
            tiles: Vec::new(),
            composed: 0,
            has_vectors: false,
            late: false,
            unbounded: false,
            colors: Colors::Premultiplied,
            uniforms: Vec::new(),
            draws: Vec::new(),
            buffer: None,
        })
    }

    /// Its pool
    #[must_use]
    pub fn pool(&self) -> &Pool {
        &self.pool
    }

    /// A new frame: nothing composed yet
    pub fn begin_frame(&mut self) {
        self.composed = 0;
        self.has_vectors = false;
        self.late = false;
        self.slots.clear();
        self.tiles.clear();
        self.uniforms.clear();
        self.draws.clear();
    }

    /// The page of `tile` for the ground at `frame`: its slot, the whole of it, composed again first (a list of this
    /// frame) when its `layers` changed since, unless the frame composed `RECOMPOSED_PER_FRAME` already; nothing where
    /// no layer has anything, or no slot is free of a page drawn this frame. `page_content`: the fingerprint of what the
    /// layers after the group draw into the page once composed (`PageContent::over`), a page even with no layer under it
    pub fn page(&mut self, tile: Tile, layers: &[PageLayer<'_>], page_content: Option<u64>, frame: u64) -> Sample {
        if page_content.is_none() && layers.iter().all(|layer| layer.sample.front.is_none()) {
            return Sample::NONE;
        }

        self.has_vectors |= page_content.is_some();

        let fingerprint = fingerprint(layers, page_content, self.colors);
        let budget = if page_content.is_some() {
            VECTOR_PAGES_PER_FRAME
        } else {
            RECOMPOSED_PER_FRAME
        };
        let busy = !self.unbounded && self.composed >= budget;
        let unchanged = |page: &Page| {
            page.fingerprint == fingerprint
                && layers
                    .iter()
                    .all(|layer| layer.pool.changed_outside(page.generation, bounds(tile)) == Some(true))
        };
        let slot = match self.pages.get_mut(&tile) {
            Some(page) if unchanged(page) => {
                page.frame = frame;
                return whole(page.slot);
            }
            // Changed past the frame's budget: what it shows, its fingerprint kept for a later frame
            Some(page) if busy => {
                page.frame = frame;
                self.late = true;
                return whole(page.slot);
            }
            // Drawn again in its slot: a change for the layers it cuts (`MaskPages`)
            Some(page) => {
                self.pool.refreshed(page.slot);

                page.slot
            }
            None => {
                // A page layers draw into, past the frame's budget: its nearest ancestor's shown until a later frame,
                // nothing without one
                if busy && page_content.is_some() {
                    self.late = true;

                    return self.stand_in(tile, frame).unwrap_or(Sample::NONE);
                }

                match self.free_slot(tile, frame) {
                    Some(slot) => slot,
                    None => return Sample::NONE,
                }
            }
        };
        let generation = layers.iter().map(|layer| layer.pool.generation()).max().unwrap_or(0);

        self.pages.insert(
            tile,
            Page {
                slot,
                fingerprint,
                generation,
                frame,
            },
        );
        self.tiles.push(tile);
        self.compose(slot, layers);

        whole(slot)
    }

    /// The part of the page of `tile`'s nearest ancestor over it, when one has a page: drawn at `frame` (its slot kept)
    fn stand_in(&mut self, tile: Tile, frame: u64) -> Option<Sample> {
        let (z, x, y) = tile;

        (1..=z).find_map(|up| {
            let ancestor = (z - up, x >> up, y >> up);
            let page = self.pages.get_mut(&ancestor)?;

            page.frame = frame;

            Some(Sample {
                front: Some((page.slot, crop(tile, ancestor))),
                back: None,
                fade: 1.0,
            })
        })
    }

    /// The pages of the four children of `tile` to show in its place, each with its tile, when layers draw into the
    /// pages, `tile` has none yet, the frame's budget is spent and each child has one (a zoom out past a level: the
    /// view's tiles are all new at once); drawn at `frame` (their slots kept). `tile` gets its own in a later frame.
    /// `after`: the tiles the frame asks a page for after this one, each left a slot (four pages held for a tile
    /// would else leave a later one none: a hole)
    pub fn children(&mut self, tile: Tile, after: usize, frame: u64) -> Option<[(Tile, Sample); 4]> {
        if self.unbounded || self.composed < VECTOR_PAGES_PER_FRAME || self.pages.contains_key(&tile) {
            return None;
        }

        let held = self.pages.values().filter(|page| page.frame == frame).count();

        if held + 4 + after > self.pool.slots() {
            return None;
        }

        let (z, x, y) = tile;
        let mut shown = [(tile, Sample::NONE); 4];

        for (k, (east, south)) in [(0, 0), (1, 0), (0, 1), (1, 1)].into_iter().enumerate() {
            let child = (z + 1, 2 * x + east, 2 * y + south);
            let page = self.pages.get_mut(&child)?;

            page.frame = frame;
            shown[k] = (child, whole(page.slot));
        }
        self.has_vectors = true;
        self.late = true;

        Some(shown)
    }

    /// Lets go of the pages not asked for at `frame`: who reads the pool by its table would see them out of date
    pub fn keep_asked(&mut self, frame: u64) {
        self.pages.retain(|_, page| {
            let asked = page.frame == frame;

            if !asked {
                self.pool.free(page.slot);
            }

            asked
        });
    }

    /// A slot for `tile`: a free one, else the one of the page the ground drew least recently, unless drawn this
    /// `frame`
    fn free_slot(&mut self, tile: Tile, frame: u64) -> Option<u16> {
        if let Some(slot) = self.pool.take(tile, 0.0) {
            return Some(slot);
        }

        let (&oldest, page) = self.pages.iter().min_by_key(|(_, page)| page.frame)?;

        if page.frame >= frame {
            return None;
        }

        let slot = page.slot;

        self.pages.remove(&oldest);
        self.pool.free(slot);
        self.pool.take(tile, 0.0)
    }

    /// Records the composition of `layers` into `slot`: a list of a draw a layer with something there, in order
    fn compose(&mut self, slot: u16, layers: &[PageLayer<'_>]) {
        if self.composed == self.lists.len() {
            self.lists.push(DrawList::default());
        }

        let list = &mut self.lists[self.composed];

        self.slots.push(u32::from(slot));
        list.clear(Passes::NONE.with(Pass::Offscreen));
        for layer in layers.iter().filter(|layer| layer.sample.front.is_some()) {
            let handle = Handle(self.draws.len() as u32);
            let uniforms = layer_uniforms(layer, self.colors);
            let at = self.uniforms.len();

            self.uniforms.resize(at + UNIFORM_STRIDE as usize, 0);
            self.uniforms[at..at + size_of::<LayerUniforms>()].copy_from_slice(bytemuck::bytes_of(&uniforms));
            let pool = layer.pool.image().object();

            self.draws.push((pool, layer.mask.map_or(pool, |mask| mask.pool)));
            list.push_spans(
                Material::ComposePage,
                (handle, handle),
                [Span::instances((0, 1), (0, 3))],
            );
        }
        self.composed += 1;
    }

    /// Uploads the uniforms of the frame's compositions into `gpu`'s memory, their buffer made again twice as large as
    /// the frame asks when it outgrows it
    pub fn upload(&mut self, gpu: &dyn Gpu) {
        if self.uniforms.is_empty() {
            return;
        }

        let size = self.uniforms.len() as u64;
        let buffer = self.buffer.get_or_insert_with(|| gpu.uniforms(2 * size));

        if buffer.size() < size {
            *buffer = gpu.uniforms(2 * size);
        }
        gpu.write(buffer, 0, &self.uniforms);
    }

    /// The pages composed this frame, each with its slot: what the layers drawing into them after draw again
    pub fn composed(&self) -> impl Iterator<Item = (Tile, u32)> + '_ {
        self.tiles.iter().copied().zip(self.slots.iter().copied())
    }

    /// Whether a page asked this frame waits for a later one, past the frame's budget: another frame is due
    #[must_use]
    pub fn late(&self) -> bool {
        self.late
    }

    /// Whether layers draw into the frame's pages after their composition (`page`'s `page_content`)
    #[must_use]
    pub fn has_vectors(&self) -> bool {
        self.has_vectors
    }

    /// The frame's compositions, each a list drawn off the frame into its slot (`Resources::offscreen`)
    pub fn lists(&self) -> impl Iterator<Item = &DrawList> {
        self.lists[..self.composed].iter()
    }
}

/// A layer's draw into a page: no buffer (a triangle over the page from its vertices' numbers), its slot of the
/// uniforms and its pool; into the slot of its list
impl Resources for GroundPages {
    fn mesh(&self, draw: &Draw) -> Option<Mesh<'_>> {
        ((draw.mesh.0 as usize) < self.draws.len()).then_some(Mesh {
            vertices: None,
            indices: None,
            instances: None,
            more: None,
            short: false,
        })
    }

    fn bindings(&self, draw: &Draw) -> Option<Bindings<'_>> {
        let k = draw.bindings.0 as usize;
        let (pool, mask) = *self.draws.get(k)?;

        Some(Bindings::Own {
            group: Group::new(self.buffer.as_ref()?, &[None, Some(pool), Some(mask)])
                .at(k as u32 * UNIFORM_STRIDE as u32),
        })
    }

    /// The last composition of the frame makes the mipmaps of all its pages after its pass, at once (the layers
    /// drawing into them after it make them again: `LayerPages::target`)
    fn offscreen(&self, list: &DrawList) -> Option<Target<'_>> {
        let k = self.lists[..self.composed]
            .iter()
            .position(|own| std::ptr::eq(own, list))?;
        let the_frames_last = k + 1 == self.composed;

        Some(Target {
            layer: self.slots[k],
            // A page no raster layer has anything in: what its slot held cleared before the layers after draw in it
            clear_when_empty: true,
            mips: if the_frames_last { &self.slots } else { &[] },
            ..Target::new(vec![self.pool.image()], None)
        })
    }
}

/// Steps a zoom level is cut into for what is drawn into a page with sizes in pixels (a line's width): a page is drawn
/// at the middle of the camera's step (its widths within 9 % of the style's), and again when the camera changes step.
/// `MapLibre` has no such steps: it keeps its terrain's textures while the zoom changes, then draws them again a few a
/// frame (`prepareForRender`, `render_to_texture.ts`)
pub const PAGE_ZOOM_STEPS: f64 = 4.0;

/// The middle of the step of `zoom` (`PAGE_ZOOM_STEPS`): the zoom a page is drawn at
#[must_use]
pub fn page_zoom(zoom: f64) -> f64 {
    ((zoom * PAGE_ZOOM_STEPS).floor() + 0.5) / PAGE_ZOOM_STEPS
}

/// The zoom a vector style is drawn at in the page of `tile`: the level before the tile's own, the middle of the zooms
/// the ground draws the tile over (a tile is refined once wider than `isard_map::ground::pyramid::RASTER_PIXELS`, 362
/// CSS pixels; it is 256 wide at that zoom, the world 512 at zoom 0). Each page has its own, as MapLibre's terrain and
/// Cesium's imagery choose the level of a draped tile from its own size on the screen: in a tilted view the ground
/// near the eye has finer tiles and its lines are drawn for them, as wide and as sharp as the style says there. A
/// zoom draws no page again: the ground's tiles change level (held near the threshold by the streaming's hysteresis)
/// and bring their own pages
#[must_use]
pub fn tile_zoom(tile: Tile) -> f64 {
    f64::from(tile.0) - 1.0
}

/// How the pages a layer draws into are seen: the camera's center (Mercator: the origin of the layers' offsets), the
/// zoom the layer's sizes are drawn at, the device pixels of a CSS pixel
#[derive(Clone, Copy)]
pub struct PageScale {
    /// The camera's center (Mercator)
    pub center: DVec2,
    /// The zoom a size in CSS pixels is drawn at in every page: the camera's, held by steps (`page_zoom`,
    /// `PageContent::state`). None: in each page at its tile's own (`tile_zoom`)
    pub zoom: Option<f64>,
    /// Device pixels per CSS pixel
    pub pixel_ratio: f64,
}

/// What a layer draws into the ground's pages composed this frame, over their raster layers (`GroundPages::page`'s
/// `page_content`): a list a page, drawn off the frame into the page's slot from the page's own view (from above, its
/// tile filling it), with the layer's own materials as on flat ground. The mipmaps of the frame's pages are made
/// again after the last of its lists
#[derive(Default)]
pub struct LayerPages {
    /// The pages' pool's image, this frame; the stencil its passes share (a translucent line blended once)
    image: Option<Rc<Image>>,
    depth: Option<(u32, Image)>,
    side: u32,
    /// Per page of the frame: its view's uniforms, its list, its tile and its slot
    views: Vec<Buffer>,
    lists: Vec<DrawList>,
    tiles: Vec<Tile>,
    slots: Vec<u32>,
}

impl LayerPages {
    /// A new frame over `pages` (the ground's, composed this frame; none: nothing to draw into): their image, and
    /// which were composed
    pub fn take(&mut self, pages: Option<&GroundPages>) {
        self.tiles.clear();
        self.slots.clear();
        self.image = None;

        if let Some(pages) = pages {
            self.side = pages.pool().side();
            self.image = Some(pages.pool().shared_image());
            for (tile, slot) in pages.composed() {
                self.tiles.push(tile);
                self.slots.push(slot);
            }
        }
    }

    /// The view and an empty list of each page taken, seen at `scale`, in `gpu`'s memory; their stencil made at their
    /// side (no page to draw into without it)
    pub fn begin(&mut self, gpu: &dyn Gpu, scale: PageScale) {
        if self.tiles.is_empty() {
            return;
        }
        if self.depth.as_ref().is_none_or(|(side, _)| *side != self.side) {
            self.depth = gpu
                .target(TargetFormat::Depth, (self.side, self.side))
                .ok()
                .map(|depth| (self.side, depth));
        }
        if self.depth.is_none() {
            self.take(None);

            return;
        }
        for (k, &tile) in self.tiles.iter().enumerate() {
            if self.views.len() == k {
                self.views.push(gpu.uniforms(size_of::<ViewUniforms>() as u64));
                self.lists.push(DrawList::default());
            }
            gpu.write(
                &self.views[k],
                0,
                bytemuck::bytes_of(&page_view(tile, self.side, scale)),
            );
            self.lists[k].clear(Passes::NONE.with(Pass::Offscreen));
        }
    }

    /// The side of a page (texels): the viewport of what is drawn into it
    #[must_use]
    pub fn side(&self) -> u32 {
        self.side
    }

    /// Whether the frame has pages to draw into
    #[must_use]
    pub fn any(&self) -> bool {
        !self.tiles.is_empty()
    }

    /// The tiles of the frame's pages, in the order of `pages`
    #[must_use]
    pub fn tiles(&self) -> &[Tile] {
        &self.tiles
    }

    /// The frame's pages to fill: each one's extent (Mercator) and its list
    pub fn pages(&mut self) -> impl Iterator<Item = ((DVec2, DVec2), &mut DrawList)> {
        self.tiles.iter().map(|&tile| bounds(tile)).zip(&mut self.lists)
    }

    /// The frame's lists, in order (`Resources::offscreen`: `target`; `Resources::offscreen_view`: `view`)
    pub fn lists(&self) -> impl Iterator<Item = &DrawList> {
        self.lists[..self.tiles.len()].iter()
    }

    /// Which of the frame's lists `list` is
    fn index(&self, list: &DrawList) -> Option<usize> {
        self.lists().position(|own| std::ptr::eq(own, list))
    }

    /// The target of `list`, one of its lists: its page's slot, kept as composed, the stencil cleared; the mipmaps of
    /// all the frame's pages made again after the last
    #[must_use]
    pub fn target(&self, list: &DrawList) -> Option<Target<'_>> {
        let k = self.index(list)?;
        // The last of its lists drawing something: a list of no draw is given no pass
        let the_frames_last = self.lists[..self.tiles.len()].iter().rposition(|own| own.count() > 0) == Some(k);

        Some(Target {
            layer: self.slots[k],
            load_colors: true,
            mips: if the_frames_last { &self.slots } else { &[] },
            ..Target::new(
                vec![self.image.as_deref()?],
                self.depth.as_ref().map(|(_, depth)| depth),
            )
        })
    }

    /// The view `list` is drawn from, one of its lists: its page's
    #[must_use]
    pub fn view(&self, list: &DrawList) -> Option<&Buffer> {
        self.index(list).map(|k| &self.views[k])
    }
}

/// The view of the page of `tile`, `side` texels a side, as `view.wgsl` reads it: the plane from above, the tile
/// filling the page, north up. Its local frame is the layers' (pixels of the world from `scale.center`, a CSS pixel
/// of a world in which the tile is `side` device pixels wide); a size of the style is as many page texels as device
/// pixels on a screen at `scale.zoom`, or at the tile's own zoom (`tile_zoom`) without one (`eye.w`: lines'
/// "perspective"), so that a page shown at that zoom has the style's widths
fn page_view(tile: Tile, side: u32, scale: PageScale) -> ViewUniforms {
    let (min, max) = bounds(tile);
    let world = f64::from(side) / (max.x - min.x) / scale.pixel_ratio;
    let across = 2.0 * scale.pixel_ratio / f64::from(side);
    let corner = (min - scale.center) * world * across;
    // The tile across the screen at the zoom its sizes are drawn at (CSS pixels, the world 512 at zoom 0)
    let zoom = scale.zoom.unwrap_or_else(|| tile_zoom(tile));
    let shown = 512.0 * zoom.exp2() * (max.x - min.x);
    let mut matrix = [0.0; 16];

    matrix[0] = across as f32;
    matrix[5] = -across as f32;
    matrix[12] = (-corner.x - 1.0) as f32;
    matrix[13] = (corner.y + 1.0) as f32;
    matrix[14] = 0.5;
    matrix[15] = 1.0;

    ViewUniforms {
        matrix,
        eye: [0.0, 0.0, 0.0, (f64::from(side) / (shown * scale.pixel_ratio)) as f32],
        east: [1.0, 0.0, 0.0, 0.0],
        north: [0.0, 1.0, 0.0, EARTH_RADIUS as f32],
        up: [0.0, 0.0, 1.0, world as f32],
        body: [
            (std::f64::consts::TAU * EARTH_RADIUS) as f32,
            EARTH_RADIUS as f32,
            0.0,
            0.0,
        ],
        plane: [[0.0; 4]; 4],
        clip: NO_CLIP,
    }
}

/// The Earth's radius (metres): a page's view is of no body, its altitudes all 0; the view's uniforms want one
const EARTH_RADIUS: f64 = 6_378_137.0;

/// The whole of the page in `slot`, shown at once
fn whole(slot: u16) -> Sample {
    Sample {
        front: Some((slot, [0.0, 0.0, 1.0, 1.0])),
        back: None,
        fade: 1.0,
    }
}

/// What is drawn into a page: each layer's pool, slots and uv rects, its fade-in to the 8 bits of a page's texel, its
/// opacity and saturation, its mask (the other pool, its tile there, its generation, how it cuts); what the layers
/// after draw over them; how its colors are written
fn fingerprint(layers: &[PageLayer<'_>], page_content: Option<u64>, colors: Colors) -> u64 {
    let mut hasher = std::collections::hash_map::DefaultHasher::new();

    (page_content, colors).hash(&mut hasher);
    for layer in layers {
        let Sample { front, back, fade } = layer.sample;

        layer.pool.image().object().hash(&mut hasher);
        for (slot, uv) in [front, back].into_iter().flatten() {
            slot.hash(&mut hasher);
            uv.map(f32::to_bits).hash(&mut hasher);
        }
        ((fade * 255.0).round() as u8).hash(&mut hasher);
        layer.look.opacity.to_bits().hash(&mut hasher);
        layer.look.saturation.to_bits().hash(&mut hasher);
        if let Some(mask) = layer.mask {
            let (weights, range) = mask
                .cut
                .altitudes
                .map_or(([0.0; 4], [0.0; 2]), |a| (a.weights, a.range));

            (mask.pool, mask.at.0, mask.generation, mask.cut.outside).hash(&mut hasher);
            (
                mask.at.1.map(f32::to_bits),
                weights.map(f32::to_bits),
                range.map(f32::to_bits),
            )
                .hash(&mut hasher);
        }
    }

    hasher.finish()
}

/// The uniforms of `layer`'s draw into a page, its colors written as `colors` says
fn layer_uniforms(layer: &PageLayer<'_>, colors: Colors) -> LayerUniforms {
    let Sample { front, back, fade } = layer.sample;
    let uv = |s: Option<(u16, [f32; 4])>| s.map_or([0.0; 4], |(_, uv)| uv);
    let slot = |s: Option<(u16, [f32; 4])>| s.map_or(-1.0, |(slot, _)| f32::from(slot));

    let flag = |set: bool| if set { 1.0 } else { 0.0 };
    let altitudes = layer.mask.and_then(|mask| mask.cut.altitudes);

    LayerUniforms {
        front: uv(front),
        back: uv(back),
        slots: [slot(front), slot(back), fade, 0.0],
        look: [
            layer.look.opacity,
            layer.look.saturation,
            flag(colors == Colors::Straight),
            0.0,
        ],
        mask_uv: layer.mask.map_or([0.0; 4], |mask| mask.at.1),
        mask: layer.mask.map_or([-1.0, 0.0, 0.0, 0.0], |mask| {
            [
                f32::from(mask.at.0),
                flag(mask.cut.outside),
                flag(altitudes.is_some()),
                0.0,
            ]
        }),
        mask_weights: altitudes.map_or([0.0; 4], |a| a.weights),
        mask_range: altitudes.map_or([0.0; 4], |a| [a.range[0], a.range[1], 0.0, 0.0]),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_page_is_drawn_at_the_zoom_its_tile_is_256_pixels_wide_at() {
        let scale = PageScale {
            center: DVec2::ZERO,
            zoom: None,
            pixel_ratio: 2.0,
        };

        // A size of the style is as many texels of a page of 512 as device pixels on a tile 256 CSS pixels wide
        for tile in [(16, 33_000, 22_000), (12, 2074, 1408)] {
            assert_eq!(tile_zoom(tile).to_bits(), (f64::from(tile.0) - 1.0).to_bits());
            assert_eq!(page_view(tile, 512, scale).eye[3].to_bits(), 1.0_f32.to_bits());
        }
        // Held at a zoom: the same in every page, twice as large a level deeper
        let held = PageScale {
            zoom: Some(16.0),
            ..scale
        };

        assert_eq!(
            page_view((16, 33_000, 22_000), 512, held).eye[3].to_bits(),
            0.5_f32.to_bits()
        );
    }
    use isard_rhi::memory::{ArrayFormat, Numbers};

    const LOOK: Look = Look {
        opacity: 1.0,
        saturation: 1.0,
        clip: [0.0, 1.0],
    };
    const TILE: Tile = (12, 2074, 1408);

    fn source() -> Pool {
        Pool::new(&Numbers::default(), ArrayFormat::Rgba8, 4, 8).expect("a pool")
    }

    fn layer(pool: &Pool, slot: u16, fade: f32) -> PageLayer<'_> {
        PageLayer {
            pool,
            sample: Sample {
                front: Some((slot, [0.0, 0.0, 1.0, 1.0])),
                back: None,
                fade,
            },
            look: LOOK,
            mask: None,
        }
    }

    fn pages(slots: usize) -> GroundPages {
        GroundPages::new(&Numbers::default(), 4, slots).expect("pages")
    }

    #[test]
    fn a_page_is_composed_once_while_its_layers_stay_the_same() {
        let (plan, photos) = (source(), source());
        let mut pages = pages(4);
        let layers = [layer(&plan, 0, 1.0), layer(&photos, 3, 1.0)];
        let page = pages.page(TILE, &layers, None, 1);

        assert_eq!(page.front.map(|(_, uv)| uv), Some([0.0, 0.0, 1.0, 1.0]));
        // A draw a layer, into the page's slot
        assert_eq!(pages.lists().count(), 1);
        assert_eq!(
            pages
                .lists()
                .flat_map(DrawList::runs)
                .map(|(_, draws)| draws.len())
                .sum::<usize>(),
            2
        );

        pages.begin_frame();
        assert_eq!(pages.page(TILE, &layers, None, 2), page);
        assert_eq!(pages.lists().count(), 0);
    }

    #[test]
    fn a_page_is_composed_again_when_a_layer_changes() {
        let (plan, mut photos) = (source(), source());
        let mut pages = pages(4);

        pages.page(TILE, &[layer(&plan, 0, 1.0), layer(&photos, 3, 1.0)], None, 1);
        // Another slot, a fade-in, another opacity: composed again
        for layers in [
            [layer(&plan, 0, 1.0), layer(&photos, 2, 1.0)],
            [layer(&plan, 0, 1.0), layer(&photos, 2, 0.5)],
            [
                layer(&plan, 0, 1.0),
                PageLayer {
                    look: Look { opacity: 0.5, ..LOOK },
                    ..layer(&photos, 2, 0.5)
                },
            ],
        ] {
            pages.begin_frame();
            pages.page(TILE, &layers, None, 2);
            assert_eq!(pages.lists().count(), 1);
        }

        // A tile copied into a layer's pool over the page: composed again; elsewhere: not
        pages.begin_frame();
        pages.page(TILE, &[layer(&plan, 0, 1.0), layer(&photos, 2, 1.0)], None, 3);
        photos.take((12, 0, 0), 0.0);
        pages.begin_frame();
        pages.page(TILE, &[layer(&plan, 0, 1.0), layer(&photos, 2, 1.0)], None, 4);
        assert_eq!(pages.lists().count(), 0);
        photos.take(TILE, 0.0);
        pages.begin_frame();
        pages.page(TILE, &[layer(&plan, 0, 1.0), layer(&photos, 2, 1.0)], None, 5);
        assert_eq!(pages.lists().count(), 1);
    }

    #[test]
    fn the_page_drawn_least_recently_gives_its_slot_back() {
        let plan = source();
        let mut pages = pages(2);
        let layers = [layer(&plan, 0, 1.0)];
        let (a, b, c) = ((12, 1, 1), (12, 2, 1), (12, 3, 1));

        let slot_a = pages.page(a, &layers, None, 1).front.map(|(slot, _)| slot);

        pages.page(b, &layers, None, 2);
        // Full: `a`, drawn at frame 1, gives its slot to `c`
        assert_eq!(pages.page(c, &layers, None, 3).front.map(|(slot, _)| slot), slot_a);
        // Full of pages drawn this frame: nothing for `a` again
        pages.page(b, &layers, None, 3);
        assert_eq!(pages.page(a, &layers, None, 3), Sample::NONE);
    }

    #[test]
    fn past_the_frames_budget_a_new_page_layers_draw_into_waits_behind_its_ancestors_or_its_children() {
        let mut pages = pages(4 * VECTOR_PAGES_PER_FRAME);
        let (parent, child) = ((11, 1, 704), (12, 3, 1409));
        let other = (11, 200, 0);
        let slot = pages.page(parent, &[], Some(7), 1).front.map(|(slot, _)| slot);

        // Three of `other`'s children: the frame's budget spent, but not its four children's pages
        for (x, y) in [(400, 0), (401, 0), (400, 1)] {
            pages.page((12, x, y), &[], Some(7), 1);
        }
        assert!(pages.children(other, 0, 1).is_none());
        assert!(!pages.late());

        pages.begin_frame();
        pages.page((12, 401, 1), &[], Some(7), 2);
        for x in 0..VECTOR_PAGES_PER_FRAME as u32 - 1 {
            pages.page((12, 100 + x, 1408), &[], Some(7), 2);
        }
        // Past the budget: the south-east quarter of its parent's page, nothing composed
        assert_eq!(
            pages.page(child, &[], Some(7), 2).front,
            slot.map(|slot| (slot, [0.5, 0.5, 1.0, 1.0]))
        );
        // No ancestor with a page: nothing yet
        assert_eq!(pages.page((12, 300, 0), &[], Some(7), 2), Sample::NONE);
        assert_eq!(pages.lists().count(), VECTOR_PAGES_PER_FRAME);
        assert!(pages.late());
        // Its four children with a page each: theirs in its place, unless a tile after it would be left no slot
        assert!(pages.children(other, 4 * VECTOR_PAGES_PER_FRAME, 2).is_none());
        assert_eq!(
            pages
                .children(other, 0, 2)
                .map(|shown| shown.map(|(child, sample)| (child, sample.front.is_some()))),
            Some([(12, 400, 0), (12, 401, 0), (12, 400, 1), (12, 401, 1)].map(|child| (child, true)))
        );
        // A later frame: its own page
        pages.begin_frame();
        assert_eq!(
            pages.page(child, &[], Some(7), 3).front.map(|(_, uv)| uv),
            Some([0.0, 0.0, 1.0, 1.0])
        );
        assert_eq!(pages.lists().count(), 1);
        assert!(!pages.late());
    }

    #[test]
    fn past_the_frames_budget_a_changed_page_waits_and_a_new_one_does_not() {
        let plan = source();
        let mut pages = pages(2 * RECOMPOSED_PER_FRAME);
        let tile = |x: u32| (12, x, 1408);
        let all = RECOMPOSED_PER_FRAME as u32 + 1;

        for x in 0..all {
            pages.page(tile(x), &[layer(&plan, 0, 1.0)], None, 1);
        }
        // Every page changed: the budget's first composed again, the last keeps what it shows, a new one is composed
        pages.begin_frame();
        for x in 0..all {
            pages.page(tile(x), &[layer(&plan, 1, 1.0)], None, 2);
        }
        assert_eq!(pages.lists().count(), RECOMPOSED_PER_FRAME);
        assert!(pages.page(tile(all), &[layer(&plan, 1, 1.0)], None, 2).front.is_some());
        assert_eq!(pages.lists().count(), RECOMPOSED_PER_FRAME + 1);
        // The frame after: the one left composed
        pages.begin_frame();
        for x in 0..=all {
            pages.page(tile(x), &[layer(&plan, 1, 1.0)], None, 3);
        }
        assert_eq!(pages.lists().count(), 1);
    }

    #[test]
    fn a_page_is_composed_again_when_its_layer_s_mask_changes() {
        let (photos, mut relief) = (source(), source());
        let above = Cut {
            outside: false,
            altitudes: Some(AltitudeRange {
                weights: [256.0, 1.0, 1.0 / 256.0, -32768.0],
                range: [0.0, 9000.0],
            }),
        };
        // The relief has the parent of the page's tile only: its south-east quarter cuts the page
        let parent = (TILE.0 - 1, TILE.1 >> 1, TILE.2 >> 1);
        let slot = relief.take(parent, 0.0).expect("a slot");
        let masked = |mask: &MaskPages| PageLayer {
            mask: mask.over(TILE),
            ..layer(&photos, 0, 1.0)
        };
        let mut pages = pages(2);
        let composed = |pages: &mut GroundPages, mask: &MaskPages, frame| {
            pages.begin_frame();
            pages.page(TILE, &[masked(mask)], None, frame);

            pages.lists().count()
        };
        let mask = MaskPages::of(&relief, above);
        let at = mask.over(TILE).expect("the parent's part").at;

        assert_eq!(at, (slot, crop(TILE, parent)));
        assert!(mask.over((3, 0, 0)).is_none(), "no tile of the relief there");
        assert_eq!(composed(&mut pages, &mask, 1), 1);
        assert_eq!(composed(&mut pages, &mask, 2), 0, "the same mask: nothing composed");

        // Turned over, then the relief's own tile arrived
        let outside = MaskPages::of(&relief, Cut { outside: true, ..above });

        assert_eq!(composed(&mut pages, &outside, 3), 1);
        relief.take(TILE, 0.0).expect("a slot");
        assert_eq!(
            composed(&mut pages, &MaskPages::of(&relief, Cut { outside: true, ..above }), 4),
            1
        );
    }

    #[test]
    fn a_page_not_asked_for_at_a_frame_is_let_go_for_who_reads_the_pool() {
        let plan = source();
        let mut pages = pages(4);
        let beside = (TILE.0, TILE.1 + 1, TILE.2);

        pages.page(TILE, &[layer(&plan, 0, 1.0)], None, 1);
        pages.page(beside, &[layer(&plan, 1, 1.0)], None, 1);
        pages.begin_frame();
        pages.page(beside, &[layer(&plan, 1, 1.0)], None, 2);
        pages.keep_asked(2);

        assert_eq!(
            pages.pool().loaded().map(|(tile, _)| tile).collect::<Vec<_>>(),
            [beside]
        );
    }

    #[test]
    fn nothing_is_composed_where_no_layer_has_anything() {
        let plan = source();
        let mut pages = pages(2);
        let empty = PageLayer {
            pool: &plan,
            sample: Sample::NONE,
            look: LOOK,
            mask: None,
        };

        assert_eq!(pages.page(TILE, &[empty, empty], None, 1), Sample::NONE);
        assert_eq!(pages.lists().count(), 0);
    }
}
