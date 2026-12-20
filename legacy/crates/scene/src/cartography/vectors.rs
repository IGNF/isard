//! Vector tiles drawn as geometry, without a GPU: the fills, lines, circles and buildings of a vector style's tiles,
//! held on the GPU by handle through its memory port, said in a draw list each frame by the graphic engine
//! (`isard_graphic_engine::renderer::tiles::list_draws`) with their groups described (`Bindings::Tiles`). A backend
//! draws the list and the lists of its own passes off the frame (`stages`): the pixels' colors of the fills over the
//! relief (`pixels`), and the parts of a tile's line pieces over the relief, to sort them by (`sort_pieces`).
//!
//! One layer holds the rules of the style layers drawn (its sublayers: `isard_data::style::layer::LayerRule`,
//! evaluated at each frame's zoom) and its source's tree streamed (`isard_graphic_engine::streaming`), each node's
//! content a tile (`content[node]` of the tree), each with the geometry of every sublayer, one after the
//! other, and one feature table. Its sublayers' uniforms are in two buffers (`tiles::SublayerSlots`): the feature
//! uniforms (in each tile's group, 2) and the uniforms of what the sublayer draws (in the layer's group, 3, with the
//! icon atlas of the patterns).
//!
//! The page clips the geometry to its tile: the tiles meet at their edges without overlapping. A tile is in `tile`.
//!
//! During the transition this layer holds the streaming of its tiles (`Streaming<Tile>`): the draw list it says names
//! each tile's meshes by node, resolved at draw time, so the contents must be reachable from it. The content lives in
//! its node and nothing of it in `isard-layers`; its final holder is `isard-map` (slice 8b).

pub mod pixels;
pub mod tile;

use crate::Frame;
use glam::DVec2;
use isard_data::style::layer::LayerStyle;
use isard_data::style::layer::{Kind, LayerAtZoom, LayerRule};
use isard_graphic_engine::renderer::draping::{ComposedPages, Overlaid, OverlaidPages, PageScale};
use isard_graphic_engine::renderer::draw::{Bindings, Draw, DrawList, Material, Mesh, Pass, Passes, Resources};
use isard_graphic_engine::renderer::feature_tables::{FeatureTables, FeatureUniforms, Layout};
use isard_graphic_engine::renderer::material::PIECE_BYTES;
use isard_graphic_engine::renderer::overlay::{DRAPE_MARGIN, DrapeStyle};
use isard_graphic_engine::renderer::parts::{PartsReading, Reading};
use isard_graphic_engine::renderer::tiles::{self, SublayerSlots, TileFrame};
use isard_graphic_engine::scene::pieces::Grid;
use isard_graphic_engine::scene::prisms::prism_heights;
use isard_graphic_engine::scene::{split, world_shift};
use isard_graphic_engine::streaming::Streaming;
use isard_layers::city::extrusion::BlockUniforms;
use isard_layers::vector_tiles::mesh::{TilePiece, sorted_by_parts};
use isard_layers::vector_tiles::style_layers::{feature_ranges, ground_translation, pattern_origin, untranslated};
use isard_map::camera::visible;
use isard_rhi::memory::{Gpu, Group, Handle, Object};
use std::ops::Range;
use tile::Tile;

/// Highest block above its ground, metres, to bound the tiles in view (the tallest towers are lower)
const MAX_HEIGHT: f64 = 1000.0;
/// Memory of the vector tiles kept on the GPU out of view per layer (bytes): a pan back or a zoom out and in again
/// shows them without a download. The former limit was 256 tiles (`PARKED_TILES`); the mesh of a Liberty tile of
/// Paris (`tests/fixtures/vector-tile-geometry.json`) is 13.6 MB at level 14, 3.9 MB at 15, 0.9 MB at 16, 0.1 MB at
/// 17 and under 0.13 MB at 18: 256 MB keeps some 256 tiles of a city's levels 16 to 18, where `vector-3d` draws
pub const KEPT_BYTES: usize = 256 << 20;
/// The side of the grid of a tile with no extent yet (no fill nor line: its points come after it)
pub(crate) const EMPTY_SIZE: f64 = 1e-9;

/// The features' styles of every tile: a color, a line's width and offset or a block's height and base height, the
/// zoom range it shows over, then the color at the last zoom of the tile's range
pub const LAYOUT: Layout = Layout::VECTOR;

/// The uniforms of a tile's pass of its pixels' colors (`vectors/pixels.wgsl`)
#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
pub(crate) struct PixelUniforms {
    /// The camera's center (Mercator), in two parts
    pub center_hi: [f32; 2],
    /// What the first part leaves
    pub center_lo: [f32; 2],
    /// The grid the triangles are sorted by: its north-west corner in two parts (hi, lo), the side of a square, its
    /// columns and rows
    pub grid_min: [f32; 4],
    /// Its side, its columns and rows
    pub grid: [f32; 4],
}

/// A layer of vector tiles drawn as geometry: its sublayers (the style layers), its source's tree and the tiles its
/// nodes hold, their uniforms, the draw list of a frame: a draw per sublayer and tile with something of it in view,
/// its mesh the tile's node (`Handle(node)`), its bindings its slot of the sublayers' (`SublayerSlots::group`)
#[expect(
    clippy::struct_excessive_bools,
    reason = "independent states of the layer: shown, draped, facades, drawn this frame, in relief"
)]
pub struct VectorLayer {
    /// The rules of the style layers drawn, in order
    pub rules: Vec<LayerRule>,
    /// The whole layer shown (the application's `setVisible`), over each style layer's visibility
    pub shown: bool,
    /// Its fills and lines draped on the relief by a raster layer in their place: not drawn here
    pub flat_draped: bool,
    /// Per sublayer, its rule at this frame's zoom, the layer's own state folded into whether it shows
    at: Vec<LayerAtZoom>,
    /// Its source's tree, each node's tile in it, and which nodes the view wants (`isard_engine::vector_tiles`
    /// brings it to each frame's view). The tiles out of view stay on the GPU, shown again at once if the view comes
    /// back to them (a zoom out and in again), let go past the streaming's budget (`KEPT_BYTES`) or, the least recently
    /// drawn first, past the map's memory budget
    pub streaming: Streaming<Tile>,
    /// The nodes drawn this frame, in order (the drawing's, the picking's numbers)
    drawn: Vec<u32>,
    /// Its buildings' walls show their windows (`setFacades`)
    pub facades: bool,
    /// A raster layer draped on its buildings' roofs, or every face (`setDrape`)
    pub drape: Option<DrapeStyle>,
    /// Its sublayers' uniforms: their feature uniforms (`FeatureUniforms`), what they draw (`tiles::own_slots`)
    slots: SublayerSlots,
    /// What its group (3) binds besides the sublayers' slots, this frame: the icon atlas, the relief's ground depth,
    /// the pixels' colors of its fill sublayers over the relief
    bound: [Option<Object>; 3],
    /// The camera's bearing this frame (degrees): the picking on the CPU undoes the translations anchored to the screen
    bearing: f64,
    /// This frame: drawn at all, in relief, per sublayer whether it shows and is translucent
    pub draw: bool,
    /// Drawn over the relief this frame
    pub relief: bool,
    /// Per sublayer: whether it shows this frame, and translucent (each pixel blended once)
    pub shows: Vec<(bool, bool)>,
    /// The fill sublayers of the frame whose pixels' colors are drawn over the relief (colors of their own, no
    /// pattern: the relief's depth asked for), a layer of the backend's pixels' colors each once that depth is there
    pub varied: Vec<usize>,
    /// The tiles whose box (their prisms') holds the eye this frame: their pixels' colors drawn with no mark
    pub eye_tiles: Vec<u32>,
    /// The draws of this frame, and per sublayer its two parts among them (`list_draws`)
    pub list: DrawList,
    /// Per sublayer: its own draws, then its fills' outlines or its lit lines' glow (`DrawList::count` before and
    /// after)
    pub parts: Vec<[Range<usize>; 2]>,
    /// The pixels' colors of the `varied` sublayers over the relief, drawn off the frame (`stages`)
    pixels: Option<pixels::ReliefPixels>,
    /// A tile's line pieces being sorted by their parts over the relief: its node, the reading of their parts
    /// (`sort_pieces`)
    sorting: Option<(u32, PartsReading)>,
    /// The pass drawing the parts of that tile's pieces, the frame its sorting starts (`stages`)
    parts_list: DrawList,
    /// How the last frame numbered its features in the picking pass: per tile its first number
    pub pick_nodes: isard_graphic_engine::renderer::picking::Nodes,
    /// Over the relief its fills and lines are drawn into the ground's pages (`overlaid`), not into the frame: this
    /// frame's pages and its lists into them, the sublayers drawn there (as `at` and `shows`)
    pages: OverlaidPages,
    paged: bool,
    page_at: Vec<LayerAtZoom>,
    page_shows: Vec<(bool, bool)>,
    /// Counts the changes of its features' styles: what is drawn into the pages changed
    restyled: u64,
}

/// Steps a zoom level in which the pages keep the sizes of the style they were drawn with: a line's width is then
/// within 9 % of the style's at the camera's zoom (2^(1/8)), and the pages are drawn again four times a level
const PAGE_ZOOM_STEPS: f64 = 4.0;

impl VectorLayer {
    /// An empty layer: no sublayer until its `rules` are set, no tile until a tile comes
    #[must_use]
    pub fn new(gpu: &dyn Gpu) -> Self {
        Self {
            rules: Vec::new(),
            shown: true,
            flat_draped: false,
            at: Vec::new(),
            streaming: Streaming::new(glam::DVec3::ZERO, 1.0, KEPT_BYTES),
            drawn: Vec::new(),
            facades: false,
            drape: None,
            slots: SublayerSlots::new(gpu),
            bound: [None; 3],
            draw: false,
            bearing: 0.0,
            relief: false,
            shows: Vec::new(),
            varied: Vec::new(),
            eye_tiles: Vec::new(),
            pixels: None,
            sorting: None,
            parts_list: DrawList::default(),
            pick_nodes: isard_graphic_engine::renderer::picking::Nodes::default(),
            list: DrawList::default(),
            parts: Vec::new(),
            pages: OverlaidPages::default(),
            paged: false,
            page_at: Vec::new(),
            page_shows: Vec::new(),
            restyled: 0,
        }
    }

    /// Per sublayer, whether it is raised (its polygons extruded into blocks)
    #[must_use]
    pub fn raised(&self) -> Vec<bool> {
        self.rules.iter().map(|r| r.kind == Kind::Extrusion).collect()
    }

    /// The tiles drawn this frame, in order, each with its node
    pub fn tiles(&self) -> impl Iterator<Item = (u32, &Tile)> + Clone {
        self.drawn
            .iter()
            .filter_map(|&node| Some((node, self.streaming.content(node)?)))
    }

    /// The draw list of the frame and its parts (`tiles::list_draws`), over the tiles drawn
    fn list_draws(&mut self) {
        // Out of the layer while it is made: its tiles read meanwhile
        let (mut list, mut parts) = (std::mem::take(&mut self.list), std::mem::take(&mut self.parts));
        tiles::list_draws(
            (&mut list, &mut parts),
            (&self.at, &self.shows),
            &self.tiles().map(|(node, tile): (u32, &Tile)| tile.drawn(node)),
            (self.relief && !self.paged, tiles::TILE_PASSES),
        );
        (self.list, self.parts) = (list, parts);
    }

    /// What it draws into the ground's pages over the relief at `zoom`, in place of the frame (its fills and lines:
    /// `prepare` then lists them for the pages `take_pages` gives it): its tiles, each with its serial, and what they
    /// are drawn with (the zoom's step, the sublayers shown and their opacity, the styles' changes). None while it
    /// draws none (hidden, draped by a raster layer in its place, no tile)
    #[must_use]
    pub fn overlaid(&self, zoom: f64) -> Option<Overlaid> {
        use std::hash::{Hash, Hasher};

        if !self.shown || self.flat_draped || self.drawn.is_empty() {
            return None;
        }

        let mut state = std::collections::hash_map::DefaultHasher::new();

        ((zoom * PAGE_ZOOM_STEPS).floor() as i64).hash(&mut state);
        self.restyled.hash(&mut state);
        for rule in self.rules.iter().filter(|r| matches!(r.kind, Kind::Fill | Kind::Line)) {
            let at = self.rule_at(rule, zoom);

            (at.shows, at.opacity.to_bits()).hash(&mut state);
        }

        Some(Overlaid {
            pieces: self
                .tiles()
                .map(|(_, tile)| {
                    (
                        (tile.grid.min, tile.grid.min + DVec2::splat(tile.grid.size)),
                        tile.serial,
                    )
                })
                .collect(),
            state: state.finish(),
        })
    }

    /// The ground's pages composed this frame under it (`overlaid`), for its lists to draw into; none on flat ground
    pub fn take_pages(&mut self, pages: Option<&ComposedPages>) {
        self.pages.take(pages);
    }

    /// Its lists into the frame's pages (`OverlaidPages`), each the fills and lines of its tiles reaching into the
    /// page, as on flat ground: from the page's view (`stages`, `offscreen_view`)
    fn list_pages(&mut self, frame: &Frame) {
        if !self.paged {
            self.pages.take(None);

            return;
        }

        let step = (frame.camera.zoom * PAGE_ZOOM_STEPS).floor();
        // Out of the layer while its lists are made: its tiles read meanwhile
        let mut pages = std::mem::take(&mut self.pages);
        let mut parts = Vec::new();

        pages.begin(
            frame.gpu,
            PageScale {
                center: frame.camera.center,
                zoom: (step + 0.5) / PAGE_ZOOM_STEPS,
                pixel_ratio: frame.pixel_ratio,
            },
        );
        for ((min, max), list) in pages.pages() {
            let over = self
                .tiles()
                .filter(|(_, tile)| {
                    let tile_max = tile.grid.min + DVec2::splat(tile.grid.size);

                    tile.grid.min.cmplt(max).all() && tile_max.cmpgt(min).all()
                })
                .map(|(node, tile): (u32, &Tile)| tiles::DrawnTile {
                    shown: (true, true, false),
                    buckets: None,
                    ..tile.drawn(node)
                });

            tiles::list_draws(
                (list, &mut parts),
                (&self.page_at, &self.page_shows),
                &over,
                (false, Passes::NONE.with(Pass::Offscreen)),
            );
        }
        self.pages = pages;
    }

    /// The nodes drawn this frame, in order
    #[must_use]
    pub fn drawn(&self) -> &[u32] {
        &self.drawn
    }

    /// The tiles drawn are those the streaming draws, from now on; `frame` the one they are drawn in (the map's
    /// memory budget lets go of the tiles drawn the least recently first)
    pub fn show_drawn(&mut self, frame: u64) {
        self.drawn.clear();
        self.drawn.extend_from_slice(self.streaming.drawn());
        self.drawn.sort_unstable();
        for &node in &self.drawn {
            if let Some(tile) = self.streaming.content_mut(node) {
                tile.drawn_in = frame;
            }
        }
    }

    /// Another source: its tree let go (every request cancelled, every tile released), a new empty one in its place;
    /// what the source's tasks and the GPU are left to do
    pub fn new_tree(&mut self) -> isard_graphic_engine::streaming::Work<Tile> {
        self.streaming.release_all();

        let work = self.streaming.take_work();

        self.streaming = Streaming::new(glam::DVec3::ZERO, 1.0, KEPT_BYTES);
        self.drawn.clear();

        work
    }

    /// The tiles held but not drawn, each with its node: what the map's memory budget may let go of
    pub fn kept(&self) -> impl Iterator<Item = (u32, &Tile)> {
        (0..self.streaming.tree().len() as u32).filter_map(|node| {
            let tile = self.streaming.content(node)?;

            self.drawn.binary_search(&node).is_err().then_some((node, tile))
        })
    }

    /// The feature tables of one tile, or of all those drawn
    pub fn features(&mut self, key: Option<u32>) -> Vec<&mut FeatureTables> {
        self.restyled = self.restyled.wrapping_add(1);

        if let Some(key) = key {
            return self
                .streaming
                .content_mut(key)
                .map(|t| &mut t.features)
                .into_iter()
                .collect();
        }

        // The tiles drawn, in the order of their nodes
        drawn_mut(&mut self.streaming, &self.drawn)
            .map(|tile| &mut tile.features)
            .collect()
    }

    /// Its group (3) at the slot `slot` of the sublayers': the icon atlas, the relief's ground depth, the pixels'
    /// colors (`bound`)
    #[must_use]
    pub fn sublayer_bindings(&self, slot: usize) -> Group<'_> {
        self.slots.group(slot, &self.bound)
    }

    /// The group (2) of `tile`'s features at sublayer `s`'s slot of the layer's feature uniforms
    #[must_use]
    pub fn features_group<'a>(&'a self, tile: &'a Tile, s: usize) -> Group<'a> {
        tile.features_group(&self.slots.features, s)
    }

    /// GPU memory of its tiles, drawn and kept (bytes): what the map's budget counts
    #[must_use]
    pub fn bytes(&self) -> usize {
        (0..self.streaming.tree().len() as u32)
            .filter_map(|node| self.streaming.content(node))
            .map(Tile::bytes)
            .sum()
    }

    /// Whether it has blocks (it stands in the scene's depth)
    #[must_use]
    pub fn solid(&self) -> bool {
        self.rules.iter().any(|r| r.kind == Kind::Extrusion)
    }

    /// `rule` at `zoom`, shown only if the layer is and its kind is not draped
    fn rule_at(&self, rule: &LayerRule, zoom: f64) -> LayerAtZoom {
        tiles::sublayer_at(rule, zoom, (self.shown, self.flat_draped))
    }

    /// Whether it needs the depth of the relief's ground to draw at `zoom`: the patterns of its fills, their pixels'
    /// colors over the relief
    #[must_use]
    pub fn wants_ground_depth(&self, zoom: f64) -> bool {
        !self.varied.is_empty()
            || self
                .rules
                .iter()
                .any(|r| r.kind == Kind::Fill && r.patterned && self.rule_at(r, zoom).shows)
    }

    /// Prepares a frame up to its draws (`finish` lists them): which tiles are in view, which sublayers show, the fill
    /// sublayers whose pixels' colors are drawn over the relief (`varied`) with their tiles' triangles and uniforms
    /// once the relief's depth is there; whether it draws at all
    pub fn prepare(&mut self, frame: &Frame) -> bool {
        let zoom = frame.camera.zoom;

        self.list.clear(Passes::NONE);
        self.parts.clear();
        // The list of the frame before refilled: no allocation a frame
        let mut at = std::mem::take(&mut self.at);

        // Over the relief its fills and lines go into the ground's pages, not into the frame
        self.paged = frame.relief.is_some() && !self.flat_draped;
        at.clear();
        at.extend(
            self.rules
                .iter()
                .map(|r| tiles::sublayer_at(r, zoom, (self.shown, self.flat_draped || self.paged))),
        );
        self.at = at;

        let mut page_at = std::mem::take(&mut self.page_at);

        page_at.clear();
        if self.paged {
            page_at.extend(self.rules.iter().map(|r| {
                let mut at = self.rule_at(r, zoom);

                at.shows &= matches!(r.kind, Kind::Fill | Kind::Line);
                at
            }));
        }
        self.page_at = page_at;
        self.draw = !self.drawn.is_empty() && self.at.iter().chain(&self.page_at).any(|at| at.shows);
        if !self.draw {
            self.pages.take(None);

            return false;
        }

        self.relief = frame.relief.is_some();
        self.bearing = frame.camera.bearing;
        self.slots.reserve(frame.gpu, self.rules.len());
        self.prepare_tiles(frame);
        let shows = |at: &[LayerAtZoom]| -> Vec<(bool, bool)> {
            at.iter()
                .enumerate()
                .map(|(s, at)| {
                    let shows = at.shows;
                    // A translucent color too (a feature's at either end of its tile's zooms): what overlaps shows
                    // through
                    let translucent = shows
                        && matches!(at.kind, Kind::Line | Kind::Fill | Kind::Extrusion)
                        && (at.opacity < 1.0 || self.tiles().any(|(_, t)| t.translucent(s)));

                    (shows, translucent)
                })
                .collect()
        };

        (self.shows, self.page_shows) = (shows(&self.at), shows(&self.page_at));
        self.varied = self.varied_fills();
        if frame.images.ground_depth.is_some() && !self.varied.is_empty() {
            self.prepare_relief_fills(frame);
        }

        true
    }

    /// Ends a frame: its lines over the relief sorted by their parts (`sort_pieces`), its draws listed (`list_draws`),
    /// the pixels' colors of its fills over the relief prepared (their lists off the frame: `stages`), its sublayers'
    /// uniforms written; whether a sorting is under way (another frame asked: nothing else asks for one on a still map)
    pub fn finish(&mut self, frame: &Frame) -> bool {
        // A sorting read back is taken in before the draws are listed: listed first, this frame would draw the pieces
        // in their new places with the buckets of the old ones
        let sorting = self.sort_pieces(frame);

        self.list_draws();
        self.list_pages(frame);
        self.pixels = pixels::prepare(frame, self.pixels.take(), (self.tiles(), &self.varied, &self.eye_tiles));

        let pixels = self.pixels.as_ref().map(pixels::ReliefPixels::colors);

        self.bound = [
            frame.images.icons.map(|(icons, _)| icons),
            frame.images.ground_depth,
            pixels,
        ];
        self.write_slots(frame, pixels.is_some());

        sorting
    }

    /// Its lists off the frame, in order, before its own: the ground points under its fills of colors of their own
    /// over the relief, then each such sublayer's pixels' colors, then the parts of the tile being sorted, each into its
    /// target (`Resources::offscreen`)
    #[must_use]
    pub fn stages(&self) -> Vec<&DrawList> {
        let mut stages: Vec<&DrawList> = self
            .pixels
            .as_ref()
            .map_or_else(Vec::new, |pixels| pixels.stages().collect());

        stages.push(&self.parts_list);
        stages.extend(self.pages.lists());
        stages
    }

    /// Over the relief, a tile's line pieces sorted by the parts they are drawn in (`renderer::parts`: each sublayer's
    /// pieces laid out by bucket, each bucket drawn with the vertices of its parts alone), one tile at a time: the
    /// sorting under way taken in once read back, else one started for a tile whose lines show and whose relief
    /// changed since it was sorted, its pass listed in `parts_list`; whether one is under way
    fn sort_pieces(&mut self, frame: &Frame) -> bool {
        self.parts_list.clear(Passes::NONE);
        // Its lines are in the ground's pages, flat
        if self.paged {
            self.sorting = None;

            return false;
        }

        let Some(relief) = frame.relief else {
            self.sorting = None;

            return false;
        };
        let generation = relief.pages.pool.generation();

        if let Some((node, reading)) = &mut self.sorting {
            if !take_sorted(frame.gpu, reading, self.streaming.content_mut(*node)) {
                return true;
            }
            self.sorting = None;
        }

        let next = self.tiles().find(|(_, t)| {
            t.shown.1 && t.uploaded.pieces.size() > 0 && t.sorted.as_ref().is_none_or(|(at, _)| *at != generation)
        });

        self.sorting = next.and_then(|(node, tile)| {
            let count = (tile.uploaded.pieces.size() / size_of::<TilePiece>() as u64) as u32;
            // A target past the GPU's largest texture: drawn as they are, each piece with the relief's most parts
            let reading = PartsReading::start(frame.gpu, (&tile.uploaded.pieces, count), (tile.serial, generation));

            Some((node, reading.ok().flatten()?))
        });
        if let Some((node, reading)) = &self.sorting {
            self.parts_list.clear(Passes::NONE.with(Pass::Offscreen));
            self.parts_list.push_spans(
                Material::LineParts { tiles: true },
                (Handle(*node), Handle(0)),
                [reading.span()],
            );
        }

        self.sorting.is_some()
    }

    /// The fill sublayers of colors of their own (no pattern) shown over the relief whose features' colors vary
    fn varied_fills(&self) -> Vec<usize> {
        if !self.relief {
            return Vec::new();
        }

        (0..self.at.len())
            .filter(|&s| {
                let at = &self.at[s];

                at.kind == Kind::Fill
                    && !at.patterned
                    && at.shows
                    && self.tiles().any(|(_, t)| {
                        t.shown.0
                            && t.uploaded.sublayer_fills(s, true)[0].1 > t.uploaded.sublayer_fills(s, true)[0].0
                            && t.feature_ranges.get(s).is_some_and(|&r| t.features.colors_vary_in(r))
                    })
            })
            .collect()
    }

    /// The tiles holding the eye, and each tile's triangles of the `varied` sublayers (built on their first frame
    /// there) with their uniforms written
    fn prepare_relief_fills(&mut self, frame: &Frame) {
        let camera = frame.camera;
        let ((xh, xl), (yh, yl)) = (split(camera.center.x), split(camera.center.y));
        let (eye, altitude) = isard_map::camera::Camera::stand(frame.view, frame.view.eye);

        self.eye_tiles.clear();
        let eye_tiles: Vec<u32> = self
            .tiles()
            .filter_map(|(key, t)| {
                let (min, max) = (t.grid.min, t.grid.min + DVec2::splat(t.grid.size));

                (t.shown.0 && eye.cmpge(min).all() && eye.cmple(max).all() && altitude <= t.heights.1).then_some(key)
            })
            .collect();

        self.eye_tiles = eye_tiles;
        for tile in drawn_mut(&mut self.streaming, &self.drawn).filter(|t| t.shown.0) {
            for &s in &self.varied {
                let uniforms = size_of::<PixelUniforms>() as u64;
                let Some(relief) = tile.relief_fill(frame.gpu, s, uniforms) else {
                    continue;
                };
                let grid = &relief.grid;
                let ((gxh, gxl), (gyh, gyl)) = (split(grid.min.x), split(grid.min.y));

                frame.gpu.write(
                    &relief.uniforms,
                    0,
                    bytemuck::bytes_of(&PixelUniforms {
                        center_hi: [xh, yh],
                        center_lo: [xl, yl],
                        grid_min: [gxh, gyh, gxl, gyl],
                        grid: [grid.size as f32, grid.cols as f32, grid.rows as f32, 0.0],
                    }),
                );
            }
        }
    }

    /// Writes the sublayers' slots for this frame
    pub(crate) fn write_slots(&self, frame: &Frame, pixels: bool) {
        let camera = frame.camera;
        let whole = camera.zoom.floor();
        let values = TileFrame {
            zoom: camera.zoom,
            center: camera.center,
            size: camera.size,
            pixel_ratio: frame.pixel_ratio,
            inverse: frame.view.inverse.as_mat4().to_cols_array(),
            relief: self.relief && !self.paged,
            ground_depth: frame.images.ground_depth.is_some(),
            atlas: frame.images.icons.map_or((0, 0), |(_, size)| size),
            night: frame.night,
            pattern: pattern_origin(camera.center, whole),
        };
        let mut features = Vec::with_capacity(self.at.len() * tiles::SLOT as usize);
        let mut own = Vec::with_capacity(2 * self.at.len() * tiles::SLOT as usize);

        for (s, at) in self.at.iter().enumerate() {
            // The second color is a circle's stroke's, not the color at the end of the tile's zooms
            let zoom_colors = at.kind != Kind::Circle;
            // Its opacity at the frame's zoom, the same at every stop
            let opacity = LayerStyle {
                opacity: [[0.0; 4], [at.opacity; 4]],
                ..LayerStyle::default()
            };

            features.extend(tiles::slot(&FeatureUniforms::new(
                camera.zoom,
                frame.pixel_ratio,
                &opacity,
                None,
                zoom_colors,
            )));

            let translate = ground_translation(at, camera.zoom, camera.bearing);
            let layer = self.varied.iter().position(|&v| v == s).filter(|_| pixels);
            let blocks = || {
                tiles::slot(&BlockUniforms {
                    params: [f32::from(u8::from(self.facades)), 0.0, 0.0, frame.night],
                    pattern: values.pattern,
                    zoom: [
                        whole as f32,
                        (camera.zoom - whole) as f32,
                        values.atlas.0 as f32,
                        values.atlas.1 as f32,
                    ],
                })
            };

            own.extend(tiles::own_slots(at, &values, (translate, layer), blocks).as_flattened());
        }

        frame.gpu.write(&self.slots.features, 0, &features);
        frame.gpu.write(&self.slots.own, 0, &own);
    }

    /// Works out which tiles are in view (their fills, their lines, their blocks), builds the prisms on the first frame
    /// in relief, writes the tiles' anchors
    pub(crate) fn prepare_tiles(&mut self, frame: &Frame) {
        let view = frame.view;
        // On the tiles whose buildings show
        let drape = frame.drape.zip(self.drape);
        let relief = frame.relief;
        let volume = relief.is_some() && !self.paged;
        let (paged, side) = (self.paged, self.pages.side());
        let whole = relief.map_or((0.0, 0.0), |relief| {
            let exaggeration = f64::from(relief.exaggeration.max(1.0));
            let (bottom, top) = isard_graphic_engine::scene::shapes::prism_range(view.body.relief);

            (bottom * exaggeration, top * exaggeration)
        });
        let heights = visible::heights(view, relief.map(|relief| relief.exaggeration));
        // The blocks stand on the relief, up to `MAX_HEIGHT` above it
        let raised = (
            heights.0,
            heights.1 + MAX_HEIGHT * view.vertical * f64::from(relief.map_or(1.0, |relief| relief.exaggeration)),
        );

        // The picking pass numbers the layer's features in turn, tile after tile (in view or not); the numbering kept
        // for the picking requests drawn with this frame's buffers (`pick_nodes`)
        let mut base = 0u32;
        let mut nodes = Vec::with_capacity(self.pick_nodes.0.len());

        for tile_node in &self.drawn {
            let key = *tile_node;
            let Some(tile) = self.streaming.content_mut(key) else {
                continue;
            };

            tile.overlay.pick_base = base;
            nodes.push((base, key));
            base = base.wrapping_add(tile.features.count as u32);

            if volume && !tile.uploaded.prism {
                tile.build_prisms(frame.gpu);
            }
            // The prisms reach from the ground's lowest to its highest over the tile, read again when the relief
            // loads more
            tile.heights = relief.map_or((0.0, 0.0), |relief| {
                let generation = relief.pages.pool.generation();
                let min = tile.grid.min;
                let ground = match tile.ground {
                    Some((read_at, ground)) if read_at == generation => ground,
                    _ => {
                        let ground = relief.altitudes.height_range(min, min + DVec2::splat(tile.grid.size));

                        tile.ground = Some((generation, ground));

                        ground
                    }
                };

                prism_heights(ground, relief.exaggeration, tile.grid.size, view.body.radius, whole)
            });

            // The fills are drawn where they are (on no other copy of the world), the lines on the nearest copy
            let prism = (tile.heights.0 * view.vertical, tile.heights.1 * view.vertical);
            let fills = !visible::squares_in_view(&tile.grid, view, prism, 0.0, 0.0, !volume).is_empty();
            let shift = world_shift(tile.uploaded.origin, view.center);
            let lines = !visible::squares_in_view(&tile.grid, view, heights, shift, 0.0, true).is_empty();
            let blocks = tile.uploaded.block_ranges.iter().any(|r| r.1 > r.0)
                && !visible::squares_in_view(&tile.grid, view, raised, shift, 0.0, true).is_empty();

            tile.shown = (fills, lines, blocks);
            if fills || lines || blocks {
                let pad = DVec2::splat(DRAPE_MARGIN);
                let max = tile.grid.min + DVec2::splat(tile.grid.size);

                tile.overlay.heights = tile.heights;
                tile.overlay.prepare_draped(
                    frame,
                    tile.uploaded.origin,
                    (tile.grid.min - pad, max + pad),
                    drape.filter(|_| blocks),
                );
            }
            if paged {
                tile.page_overlay.pick_base = base;
                tile.page_overlay
                    .prepare_page(frame.gpu, &frame.camera, tile.uploaded.origin, side);
            }
        }
        self.pick_nodes = isard_graphic_engine::renderer::picking::Nodes(nodes);
    }

    /// The feature of its fills under `m` (Mercator) at `zoom`, the highest sublayer's first: its tile's key and its
    /// index there. The picking on the CPU (its fills are not drawn into the picking pass)
    #[must_use]
    pub fn pick_fill(&self, m: DVec2, zoom: f64) -> Option<(u32, u32)> {
        // The highest sublayer first, the last polygon drawn in it on top
        for (s, rule) in self.rules.iter().enumerate().rev() {
            let at_zoom = self.rule_at(rule, zoom);

            if rule.kind != Kind::Fill || !at_zoom.shows {
                continue;
            }

            let at = untranslated(&at_zoom, m, zoom, self.bearing);

            for (key, tile) in self.tiles() {
                let Some(part) = tile.fill_parts.get(s) else {
                    continue;
                };
                let polygons = tile.polygons.as_polygons();
                let hit = tile.picks[part.clone()].iter().rev().find(|p| p.holds(&polygons, at));

                if let Some(p) = hit
                    && (p.feature as usize) < tile.features.count
                {
                    return Some((key, p.feature));
                }
            }
        }

        None
    }

    /// The bytes of source tile `source` (its level, column and row) kept by one of its tiles, drawn or kept: its
    /// tiles past the source's deepest level share them
    #[must_use]
    pub fn source_tile(&self, source: [u32; 3]) -> Option<std::sync::Arc<[u8]>> {
        (0..self.streaming.tree().len() as u32)
            .filter_map(|node| self.streaming.content(node)?.features_read.as_ref())
            .find(|read| read.source_tile == source)
            .map(|read| read.source.clone())
    }

    /// Feature `index` of tile `key` (drawn, or kept since it was picked): its sublayer, its source layer and its
    /// properties, read from the tile's source; None for a tile let go, a background, or an index past its features
    ///
    /// # Errors
    ///
    /// The source tile is malformed
    pub fn feature(
        &self,
        key: u32,
        index: u32,
    ) -> Result<Option<(usize, isard_layers::vector_tiles::pick::PickedFeature)>, isard_layers::vector_tiles::mvt::Error>
    {
        let Some(tile) = self.streaming.content(key) else {
            return Ok(None);
        };
        let Some(sublayer) = tile
            .feature_ranges
            .iter()
            .position(|&(first, end)| (first..end).contains(&index))
        else {
            return Ok(None);
        };
        let Some(read) = &tile.features_read else {
            return Ok(None);
        };

        Ok(read.feature(index as usize)?.map(|feature| (sublayer, feature)))
    }
}

impl isard_map::map::layers::Layer for VectorLayer {
    fn drape(&self) -> Option<u32> {
        self.drape.map(|d| d.raster)
    }

    fn pickable(&self) -> bool {
        self.draw
    }
}

/// Once `reading` is read back: the pieces of `tile` sorted by their parts, written in their own buffer, if it is still
/// the tile sorted (not cut again meanwhile); whether it is done (failed too)
fn take_sorted(gpu: &dyn Gpu, reading: &mut PartsReading, tile: Option<&mut Tile>) -> bool {
    let (serial, generation) = reading.of();
    let Some(tile) = tile.filter(|t| t.serial == serial) else {
        return !matches!(reading.read(gpu, |_, _: &[TilePiece]| ()), Reading::Waiting);
    };
    let (pieces, buckets) = match reading.read(gpu, |parts, pieces| {
        sorted_by_parts(pieces, parts, &tile.uploaded.line_ranges)
    }) {
        Reading::Waiting => return false,
        Reading::Failed => return true,
        Reading::Done(sorted) => sorted,
    };

    gpu.write(&tile.uploaded.pieces, 0, bytemuck::cast_slice(&pieces));
    tile.sorted = Some((generation, buckets));

    true
}

/// The tiles of `nodes` (sorted, each once) among those `streaming` holds, to change, in order
fn drawn_mut<'a>(streaming: &'a mut Streaming<Tile>, nodes: &'a [u32]) -> impl Iterator<Item = &'a mut Tile> {
    streaming
        .contents_mut()
        .filter_map(move |(node, tile)| nodes.binary_search(&node).is_ok().then_some(tile))
}

const _: () = assert!(size_of::<TilePiece>() as u32 == PIECE_BYTES);

impl Resources for VectorLayer {
    fn mesh(&self, draw: &Draw) -> Option<Mesh<'_>> {
        // The ground points over the screen, a tile's box: no buffers
        if matches!(draw.material, Material::VectorGround | Material::VectorPixels { .. }) {
            return Some(Mesh {
                vertices: None,
                indices: None,
                instances: None,
                more: None,
                short: false,
            });
        }

        let tile = self.streaming.content(draw.mesh.0)?;

        match draw.material {
            Material::Blocks { .. } => Some(Mesh {
                vertices: Some(&tile.uploaded.blocks),
                indices: Some(&tile.uploaded.block_indices),
                instances: None,
                more: None,
                short: false,
            }),
            Material::TileFills { .. } => Some(Mesh {
                vertices: Some(&tile.uploaded.fill_vertices),
                indices: Some(&tile.uploaded.fill_indices),
                instances: None,
                more: None,
                short: false,
            }),
            Material::TileLines { .. } | Material::TileGlow | Material::LineParts { tiles: true } => Some(Mesh {
                vertices: Some(&tile.uploaded.pieces),
                indices: None,
                instances: None,
                more: None,
                short: false,
            }),
            Material::TileCircles => Some(Mesh {
                vertices: Some(&tile.uploaded.points),
                indices: None,
                instances: None,
                more: None,
                short: false,
            }),
            // Not a vector tile's: the ground's, the backdrop's, another layer's
            Material::Custom(_)
            | Material::Ground { .. }
            | Material::Space
            | Material::Atmosphere
            | Material::Globe
            | Material::Shade
            | Material::Circles
            | Material::Lines { .. }
            | Material::Fills { .. }
            | Material::Volumes
            | Material::Network { .. }
            | Material::Flow
            | Material::Symbols { .. }
            | Material::Models { .. }
            | Material::Tiles3d { .. }
            | Material::TilePoints
            | Material::Points { .. }
            | Material::Edl
            | Material::Splats
            | Material::SplatsAlone
            | Material::SplatsCompose
            | Material::FillFeatures
            | Material::LineParts { tiles: false }
            | Material::NetworkHeat
            | Material::HeatBlur
            | Material::HeatLay
            | Material::DepthCopy
            | Material::ViewshedCompare
            | Material::ViewshedTint
            | Material::ViewshedVolume
            | Material::Panorama
            | Material::Projector
            | Material::Quad
            | Material::Outline { .. }
            | Material::VectorGround
            | Material::VectorPixels { .. }
            | Material::RasterMask { .. }
            | Material::RasterReprojection
            | Material::ComposePage => None,
        }
    }

    /// A draw's tile's anchor and features (`mesh`), at its sublayer's slots, and the layer's group at the draw's
    /// slot of the sublayers' (`bindings`: the sublayer's own, or its outlines')
    fn offscreen(&self, list: &DrawList) -> Option<isard_graphic_engine::renderer::graph::Target<'_>> {
        if let Some((_, reading)) = self
            .sorting
            .as_ref()
            .filter(|_| std::ptr::eq(list, &raw const self.parts_list))
        {
            return Some(reading.target());
        }

        if let Some(target) = self.pages.target(list) {
            return Some(target);
        }

        self.pixels.as_ref()?.target(list)
    }

    fn offscreen_view(&self, list: &DrawList) -> Option<&isard_rhi::memory::Buffer> {
        self.pages.view(list)
    }

    fn bindings(&self, draw: &Draw) -> Option<Bindings<'_>> {
        if draw.material == Material::VectorGround {
            return Some(Bindings::VectorGround {
                points: self.pixels.as_ref()?.points_group()?,
            });
        }

        let tile = self.streaming.content(draw.mesh.0)?;
        let slot = draw.bindings.0 as usize;

        // A tile's box over sublayer `slot`'s fills: its anchor, its features at the sublayer's slot, its triangles
        if matches!(draw.material, Material::VectorPixels { .. }) {
            let relief = tile.relief_fills.get(slot)?.as_ref()?;

            return Some(Bindings::VectorPixels {
                overlay: tile.overlay.bindings(),
                features: tile.features_group(&self.slots.features, slot),
                pixels: relief.pixels_group(self.pixels.as_ref()?.points()),
            });
        }

        // Its fills and lines over the relief are drawn into the ground's pages alone: their anchor there
        let in_page = self.paged && matches!(draw.material, Material::TileFills { .. } | Material::TileLines { .. });
        let overlay = if in_page { &tile.page_overlay } else { &tile.overlay };

        Some(Bindings::Tiles {
            overlay: overlay.bindings(),
            features: tile.features_group(&self.slots.features, slot / 2),
            sublayer: self.sublayer_bindings(slot),
        })
    }
}

/// A tile's grid of one square over the extent `min`..`max`
fn tile_grid(min: DVec2, max: DVec2) -> Grid {
    let size = (max - min).max_element();

    Grid {
        min,
        size: if size > 0.0 { size } else { EMPTY_SIZE },
        cols: 1,
        rows: 1,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_tile_with_no_extent_has_a_grid_still() {
        let grid = tile_grid(DVec2::ZERO, DVec2::ZERO);

        assert!(grid.size > 0.0);
        assert_eq!((grid.cols, grid.rows), (1, 1));
    }
}
