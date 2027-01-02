//! Vector tiles drawn as geometry, without a GPU: the fills, lines, circles and buildings of a vector style's tiles,
//! held on the GPU by handle through its memory port, said in a draw list each frame by the graphic engine
//! (`isard_graphic_engine::renderer::tiles::list_draws`) with their groups described (`Bindings::Tiles`). A backend
//! draws the list, and the lists of its fills and lines into the ground's pages off the frame (`stages`), on flat ground
//! as over the relief.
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
//! The layer holds the streaming of its tiles (`Streaming<Tile>`): the draw list it says names each tile's meshes by
//! node, resolved at draw time, so the contents must be reachable from it.

pub mod tile;

use crate::Frame;
use crate::city::extrusion::BlockUniforms;
use crate::vector_tiles::geometry::TilePiece;
use crate::vector_tiles::style_layers::{feature_ranges, ground_translation, pattern_origin, untranslated};
use glam::DVec2;
use isard_data::style::layer::LayerStyle;
use isard_data::style::layer::{Kind, LayerAtZoom, LayerRule};
use isard_graphic_engine::renderer::draw::{Bindings, Draw, DrawList, Material, Mesh, Passes, Resources};
use isard_graphic_engine::renderer::feature_tables::{FeatureTables, FeatureUniforms, Layout};
use isard_graphic_engine::renderer::graph::Layering;
use isard_graphic_engine::renderer::graph::Listed;
use isard_graphic_engine::renderer::ground_pages::{GroundPages, LayerPages, PageContent, PageScale, tile_zoom};
use isard_graphic_engine::renderer::material::PIECE_BYTES;
use isard_graphic_engine::renderer::overlay::{DRAPE_MARGIN, DrapeStyle};
use isard_graphic_engine::renderer::pages::bounds;
use isard_graphic_engine::renderer::tiles::{self, SublayerSlots, TileFrame};
use isard_graphic_engine::scene::fill_heights::{body_range, fill_heights};
use isard_graphic_engine::scene::pieces::Grid;
use isard_graphic_engine::scene::world_shift;
use isard_graphic_engine::streaming::Streaming;
use isard_map::camera::tiles::key_tile;
use isard_map::camera::visible;
use isard_map::map::layer::FrameScene;
use isard_rhi::memory::{Gpu, Group, Object};
use std::ops::Range;
use tile::Tile;

/// Highest block above its ground, metres, to bound the tiles in view (the tallest towers are lower)
const MAX_HEIGHT: f64 = 1000.0;
/// Memory of the vector tiles kept on the GPU out of view per layer (bytes): a pan back or a zoom out and in again
/// shows them without a download. The mesh of a Liberty tile of
/// Paris (`tests/fixtures/vector-tile-geometry.json`) is 13.6 MB at level 14, 3.9 MB at 15, 0.9 MB at 16, 0.1 MB at
/// 17 and under 0.13 MB at 18: 256 MB keeps some 256 tiles of a city's levels 16 to 18, where `vector-3d` draws
pub const KEPT_BYTES: usize = 256 << 20;
/// The side of the grid of a tile with no extent yet (no fill nor line: its points come after it)
pub(crate) const EMPTY_SIZE: f64 = 1e-9;

/// The features' styles of every tile: a color, a line's width and offset or a block's height and base height, the
/// zoom range it shows over, then the color at the last zoom of the tile's range
pub const LAYOUT: Layout = Layout::VECTOR;

/// A layer of vector tiles drawn as geometry: its sublayers (the style layers), its source's tree and the tiles its
/// nodes hold, their uniforms, the draw list of a frame: a draw per sublayer and tile with something of it in view,
/// its mesh the tile's node (`Handle(node)`), its bindings its slot of the sublayers' (`SublayerSlots::group`)
#[expect(
    clippy::struct_excessive_bools,
    reason = "independent states of the layer: shown, draped, facades, drawn this frame, in relief"
)]
pub struct VectorLayer {
    /// The rules of the style layers drawn, in order (`set_rules`), and how many times they were set
    rules: Vec<LayerRule>,
    rules_set: u64,
    /// The whole layer shown (the application's `setVisible`), over each style layer's visibility
    pub shown: bool,
    /// Its opacity as a whole, over its features' (the application's `setOpacity`): the opacity of the ground's draw
    /// of its pages, so what it draws into the frame (its blocks, its circles) keeps its own
    pub opacity: f32,
    /// Whether the picking answers its features (the application's basemap and archives are not picked)
    pub pickable: bool,
    /// Its first fills drawn under the raster layers of the ground's pages, not over them (the backgrounds of a style
    /// before its `raster` layers, which the application adds under it): how many sublayers from the first
    pub under: usize,
    /// Per sublayer, its rule at this frame's zoom, the layer's own state folded into whether it shows: what the frame
    /// draws at the camera's zoom, its fills and lines at the camera's level (`picked_zoom`: the frame draws its
    /// lines for the picking alone)
    at: Vec<LayerAtZoom>,
    /// What `at` was worked out for: the rules as set, the layer shown or not, the camera's level. While they hold,
    /// its fills and lines are not evaluated again: a hundred rules a frame else
    at_for: Option<(u64, bool, i64)>,
    /// Its fills and lines at each zoom the ground's pages were drawn at (`PageLevel`), kept while the rules and
    /// `shown` hold (`levels_for`), `KEPT_LEVELS` at most
    levels: Vec<PageLevel>,
    levels_for: (u64, bool),
    /// The zooms this frame's pages are drawn at (indices into `levels`), in the order of their slots
    used_levels: Vec<usize>,
    /// Per page of this frame, which of `used_levels` it is drawn at
    page_levels: Vec<usize>,
    /// The tiles drawn and their features' styles as `tiles_translucent` and `list` read them last (a fingerprint)
    tiles_for: u64,
    /// Per sublayer, whether a feature of a tile drawn has a translucent color (`Tile::translucent`)
    tiles_translucent: Vec<bool>,
    /// What `list` was made for (a fingerprint: the tiles, which are in view, the sublayers shown); none: to make
    list_for: Option<u64>,
    /// The camera's center and bearing at the last frame that drew pages: what its fills' and lines' slots are
    /// written with, the same until pages are drawn again
    page_camera: (DVec2, f64),
    /// The sublayers' slots as last written (the feature uniforms, what they draw): written again when they change
    written: (Vec<u8>, Vec<u8>),
    /// Its source's tree, each node's tile in it, and which nodes the view wants (`super::loading`
    /// brings it to each frame's view). The tiles out of view stay on the GPU, shown again at once if the view comes
    /// back to them (a zoom out and in again), let go past the streaming's budget (`KEPT_BYTES`) or, the least recently
    /// drawn first, past the map's memory budget
    pub streaming: Streaming<Tile>,
    /// The nodes drawn this frame, in order (the drawing's, the picking's numbers)
    drawn: Vec<u32>,
    /// Its source is said (`loading::VectorTileLoading::set_source`): its tree is the source's, brought to each view
    pub sourced: bool,
    /// Its buildings' walls show their windows (`setFacades`)
    pub facades: bool,
    /// A raster layer draped on its buildings' roofs, or every face (`setDrape`)
    pub drape: Option<DrapeStyle>,
    /// Its sublayers' uniforms: their feature uniforms (`FeatureUniforms`), what they draw (`tiles::own_slots`)
    slots: SublayerSlots,
    /// What its group (3) binds besides the sublayers' slots, this frame: the icon atlas
    bound: [Option<Object>; 1],
    /// The camera's bearing this frame (degrees): the picking on the CPU undoes the translations anchored to the screen
    bearing: f64,
    /// This frame: drawn at all, in relief, per sublayer whether it shows and is translucent
    pub draw: bool,
    /// Drawn over the relief this frame
    pub relief: bool,
    /// Per sublayer: whether it shows this frame, and translucent (each pixel blended once)
    pub shows: Vec<(bool, bool)>,
    /// The draws of this frame, and per sublayer its two parts among them (`list_draws`)
    pub list: DrawList,
    /// Per sublayer: its own draws, then its fills' outlines or its lit lines' glow (`DrawList::count` before and
    /// after)
    pub parts: Vec<[Range<usize>; 2]>,
    /// How the last frame numbered its features in the picking pass: per tile its first number
    pub pick_nodes: isard_graphic_engine::renderer::picking::Nodes,
    /// Its fills and lines are drawn into the ground's pages (`page_content`), not into the frame: this frame's
    /// pages and its lists into them, the sublayers drawn there (as `at` and `shows`)
    pages: LayerPages,
}

impl VectorLayer {
    /// An empty layer: no sublayer until its `rules` are set, no tile until a tile comes
    #[must_use]
    pub fn new(gpu: &dyn Gpu) -> Self {
        Self {
            rules: Vec::new(),
            rules_set: 0,
            shown: true,
            opacity: 1.0,
            pickable: true,
            under: 0,
            at: Vec::new(),
            at_for: None,
            levels: Vec::new(),
            levels_for: (0, true),
            used_levels: Vec::new(),
            page_levels: Vec::new(),
            tiles_for: 0,
            tiles_translucent: Vec::new(),
            list_for: None,
            page_camera: (DVec2::ZERO, 0.0),
            written: (Vec::new(), Vec::new()),
            streaming: Streaming::new(glam::DVec3::ZERO, 1.0, KEPT_BYTES),
            drawn: Vec::new(),
            sourced: false,
            facades: false,
            drape: None,
            slots: SublayerSlots::new(gpu),
            bound: [None; 1],
            draw: false,
            bearing: 0.0,
            relief: false,
            shows: Vec::new(),
            pick_nodes: isard_graphic_engine::renderer::picking::Nodes::default(),
            list: DrawList::default(),
            parts: Vec::new(),
            pages: LayerPages::default(),
        }
    }

    /// The rules of the style layers drawn, in order
    #[must_use]
    pub fn rules(&self) -> &[LayerRule] {
        &self.rules
    }

    /// Other rules: what was worked out from the former ones is forgotten
    pub fn set_rules(&mut self, rules: Vec<LayerRule>) {
        self.rules = rules;
        self.rules_set += 1;
        self.at_for = None;
        self.list_for = None;
        self.written = (Vec::new(), Vec::new());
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

    /// The draw list of the frame and its parts (`tiles::list_draws`), over the tiles drawn: the list of the frame
    /// before while it would be the same (the same tiles, in view or not as they were, the same sublayers shown), as
    /// in most frames of a move; a draw a sublayer and a tile else
    fn list_draws(&mut self) {
        use std::hash::{Hash, Hasher};

        let mut made_for = std::collections::hash_map::DefaultHasher::new();

        self.tiles_for.hash(&mut made_for);
        self.shows.hash(&mut made_for);
        for at in &self.at {
            (at.kind as u8, at.lit).hash(&mut made_for);
        }
        for (_, tile) in self.tiles() {
            tile.shown.hash(&mut made_for);
        }

        let made_for = Some(made_for.finish());

        if self.list_for == made_for {
            return;
        }
        self.list_for = made_for;

        // Out of the layer while it is made: its tiles read meanwhile
        let (mut list, mut parts) = (std::mem::take(&mut self.list), std::mem::take(&mut self.parts));
        tiles::list_draws(
            (&mut list, &mut parts),
            (&self.at, &self.shows),
            &self.tiles().map(|(node, tile): (u32, &Tile)| tile.drawn(node)),
            tiles::Into::Frame,
        );
        (self.list, self.parts) = (list, parts);
    }

    /// What it draws into the ground's pages at `zoom`, the camera's `bearing` in degrees, in place of the frame (its
    /// fills and lines: `prepare` then lists them for the pages `take_pages` gives it; the map calls the three in that
    /// order at each frame, `crate::layered_map::frame`, `prepare_layers`): its tiles, each with its serial and its
    /// features' version, and what they are all drawn with (the rules; the bearing for a sublayer moved by pixels of the
    /// screen). The zoom is not in it: a page is drawn at its own tile's (`tile_zoom`), once. None
    /// while it draws none (hidden, no tile)
    #[must_use]
    pub fn page_content(&self, zoom: f64, bearing: f64) -> Option<PageContent> {
        use std::hash::{Hash, Hasher};

        if !self.shown || self.opacity <= 0.0 || self.drawn.is_empty() {
            return None;
        }

        let mut state = std::collections::hash_map::DefaultHasher::new();
        // Its fills and lines at the camera's level: those of the frame before while they hold (`at_for`)
        let held = self.at_for == Some((self.rules_set, self.shown, picked_zoom(zoom) as i64));
        // Moved by pixels of the screen: drawn again as the camera turns, a degree at a time
        let turns = self.rules.iter().enumerate().any(|(s, rule)| {
            matches!(rule.kind, Kind::Fill | Kind::Line) && rule.translate_viewport && {
                let at = if held { self.at[s] } else { self.rule_at(rule, zoom) };

                at.shows && at.translate.map(f32::to_bits) != [0.0_f32.to_bits(); 2]
            }
        });

        (self.rules_set, self.under, turns.then(|| bearing.round() as i64)).hash(&mut state);

        Some(PageContent {
            pieces: self
                .tiles()
                .map(|(_, tile)| {
                    (
                        (tile.grid.min, tile.grid.min + DVec2::splat(tile.grid.size)),
                        // The tile, and its features' styles as last written: a tile arriving or restyled draws
                        // again the pages it reaches into alone
                        tile.serial.rotate_left(32) ^ tile.features.version(),
                    )
                })
                .collect(),
            state: state.finish(),
            opacity: self.opacity,
            ..PageContent::default()
        })
    }

    /// The ground's pages composed this frame under it (`page_content`), for its lists to draw into: given by the map
    /// just before `prepare`
    pub fn take_pages(&mut self, pages: Option<&GroundPages>) {
        self.pages.take(pages);
    }

    /// Its lists into the frame's pages (`LayerPages`), each the fills and lines of its tiles reaching into the
    /// page, from the page's view (`stages`, `offscreen_view`)
    fn list_pages(&mut self, frame: &Frame) {
        // Out of the layer while its lists are made: its tiles read meanwhile
        let mut pages = std::mem::take(&mut self.pages);
        let mut parts = Vec::new();

        pages.begin(
            frame.gpu,
            PageScale {
                center: frame.camera.center,
                zoom: None,
                pixel_ratio: frame.pixel_ratio,
            },
        );
        self.read_levels(pages.tiles());
        for (k, ((min, max), list)) in pages.pages().enumerate() {
            // A quarter of a page round it: what a line's width, its caps and its joins reach past its points (128
            // texels of the page)
            let margin = (max - min) / 4.0;
            let within = Some((min - margin, max + margin));
            let over = self
                .tiles()
                .filter(|(_, tile)| {
                    let tile_max = tile.grid.min + DVec2::splat(tile.grid.size);

                    tile.grid.min.cmplt(max).all() && tile_max.cmpgt(min).all()
                })
                .map(|(node, tile): (u32, &Tile)| tiles::DrawnTile {
                    shown: (true, true, false),
                    within,
                    ..tile.drawn(node)
                });
            // The page's zoom: its slots after the frame's and those of the zooms listed before it this frame
            let rank = self.page_levels[k];
            let PageLevel { at, shows, .. } = &self.levels[self.used_levels[rank]];
            let first = ((rank + 1) * self.rules.len()) as u32;

            tiles::list_draws((list, &mut parts), (at, shows), &over, tiles::Into::Page { first });
        }
        self.pages = pages;
    }

    /// Its fills and lines at the zoom of each of the frame's pages (`tile_zoom` of their `tiles`) into `levels`, the
    /// zooms of this frame into `used_levels` and each page's place in them into `page_levels`: the rules are evaluated
    /// the first time a page asks for a zoom, whether each sublayer shows and is translucent with the tiles of this
    /// frame. A view holds two or three zooms (a tilted one up to a dozen): past `KEPT_LEVELS` they are evaluated
    /// again
    fn read_levels(&mut self, tiles: &[isard_graphic_engine::renderer::pages::Tile]) {
        if self.levels_for != (self.rules_set, self.shown) || self.levels.len() > KEPT_LEVELS {
            self.levels.clear();
            self.levels_for = (self.rules_set, self.shown);
        }
        self.page_levels.clear();
        self.used_levels.clear();
        for &tile in tiles {
            let zoom = tile_zoom(tile);
            let known = self
                .levels
                .iter()
                .position(|level| level.zoom.to_bits() == zoom.to_bits());
            let level = known.unwrap_or_else(|| {
                self.levels.push(PageLevel {
                    zoom,
                    at: self
                        .rules
                        .iter()
                        .map(|rule| tiles::sublayer_at(rule, zoom, self.shown))
                        .collect(),
                    shows: Vec::new(),
                });

                self.levels.len() - 1
            });

            let rank = self
                .used_levels
                .iter()
                .position(|&used| used == level)
                .unwrap_or_else(|| {
                    let PageLevel { at, shows, .. } = &mut self.levels[level];

                    for (s, at) in at.iter_mut().enumerate() {
                        at.under = s < self.under && at.kind == Kind::Fill;
                    }
                    shows.clear();
                    shows.extend(shown_translucent(at, &self.tiles_translucent));
                    self.used_levels.push(level);

                    self.used_levels.len() - 1
                });

            self.page_levels.push(rank);
        }
    }

    /// As a mask of raster layers (its polygons cut them): the areas (min, max; Mercator) of the tiles it wants that are
    /// still to come, none of its tiles drawn in their place. A raster layer it cuts waits there, rather than show
    /// whole outside a mask not known yet
    fn to_come(&self) -> Vec<(DVec2, DVec2)> {
        let streaming = &self.streaming;

        streaming
            .wanted()
            .iter()
            .filter(|&&node| streaming.may_come(node))
            .map(|&node| bounds(key_tile(streaming.tree().key(node))))
            .filter(|&(min, max)| {
                let center = (min + max) / 2.0;

                !self.tiles().any(|(_, tile)| {
                    center.cmpge(tile.grid.min).all()
                        && center.cmplt(tile.grid.min + DVec2::splat(tile.grid.size)).all()
                })
            })
            .collect()
    }

    /// Its opacity as a whole (`opacity`), kept within 0 and 1
    pub fn set_opacity(&mut self, opacity: f32) {
        self.opacity = opacity.clamp(0.0, 1.0);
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

    /// The tiles held but not drawn, each with its node: what the map's memory budget may let go of
    pub fn kept(&self) -> impl Iterator<Item = (u32, &Tile)> {
        (0..self.streaming.tree().len() as u32).filter_map(|node| {
            let tile = self.streaming.content(node)?;

            self.drawn.binary_search(&node).is_err().then_some((node, tile))
        })
    }

    /// The feature tables of one tile, or of all those drawn
    pub fn features(&mut self, key: Option<u32>) -> Vec<&mut FeatureTables> {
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

    /// Its group (3) at the slot `slot` of the sublayers': the icon atlas (`bound`)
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

    /// Whether it draws blocks at `zoom` (it stands in the scene's depth)
    #[must_use]
    pub fn solid(&self, zoom: f64) -> bool {
        self.rules
            .iter()
            .any(|rule| rule.kind == Kind::Extrusion && self.rule_at(rule, zoom).shows)
    }

    /// `rule` at the camera's `zoom`, shown only if the layer is: its fills and lines at the camera's level
    /// (`picked_zoom`)
    fn rule_at(&self, rule: &LayerRule, zoom: f64) -> LayerAtZoom {
        tiles::sublayer_at(rule, frame_zoom(rule.kind, zoom), self.shown)
    }

    /// Prepares a frame up to its draws (`finish` lists them): which tiles are in view, which sublayers show; whether
    /// it draws at all
    pub fn prepare(&mut self, frame: &Frame) -> bool {
        let zoom = frame.camera.zoom;

        let at_for = Some((self.rules_set, self.shown, picked_zoom(zoom) as i64));

        if self.at_for == at_for {
            // Its fills and lines hold at the camera's level; what the frame draws follows the camera's zoom
            for (at, rule) in self.at.iter_mut().zip(&self.rules) {
                if !matches!(rule.kind, Kind::Fill | Kind::Line) {
                    *at = tiles::sublayer_at(rule, zoom, self.shown);
                }
            }
        } else {
            // The list of the frame before refilled: no allocation a frame
            let mut at = std::mem::take(&mut self.at);

            at.clear();
            at.extend(self.rules.iter().map(|r| self.rule_at(r, zoom)));
            self.at = at;
            self.at_for = at_for;
        }
        for (s, at) in self.at.iter_mut().enumerate() {
            at.under = s < self.under && at.kind == Kind::Fill;
        }
        self.draw = !self.drawn.is_empty() && self.at.iter().any(|at| at.shows);
        if !self.draw {
            self.list.clear(Passes::NONE);
            self.parts.clear();
            self.list_for = None;
            self.pages.take(None);

            return false;
        }

        self.relief = frame.relief.is_some();
        self.bearing = frame.camera.bearing;
        self.prepare_tiles(frame);
        self.read_tiles();

        // The list of the frame before refilled: no allocation a frame
        let mut shows = std::mem::take(&mut self.shows);

        shows.clear();
        shows.extend(shown_translucent(&self.at, &self.tiles_translucent));
        self.shows = shows;

        true
    }

    /// Reads what holds while the tiles drawn and their features' styles do (`tiles_for`): per sublayer, whether a
    /// tile has a translucent color in it. Each sublayer of each tile is read then alone, not at each frame
    fn read_tiles(&mut self) {
        use std::hash::{Hash, Hasher};

        let mut tiles_for = std::collections::hash_map::DefaultHasher::new();

        self.rules_set.hash(&mut tiles_for);
        for (node, tile) in self.tiles() {
            (node, tile.serial, tile.features.version()).hash(&mut tiles_for);
        }

        let tiles_for = tiles_for.finish();

        if tiles_for == self.tiles_for && self.tiles_translucent.len() == self.rules.len() {
            return;
        }

        let translucent = (0..self.rules.len())
            .map(|s| self.tiles().any(|(_, tile)| tile.translucent(s)))
            .collect();

        self.tiles_for = tiles_for;
        self.tiles_translucent = translucent;
    }

    /// Ends a frame: its draws listed (`list_draws`), its lists into the ground's pages (`list_pages`),
    /// its sublayers' uniforms written
    pub fn finish(&mut self, frame: &Frame) {
        self.list_draws();
        if self.pages.any() {
            self.page_camera = (frame.camera.center, frame.camera.bearing);
        }
        self.list_pages(frame);
        self.bound = [frame.images.icons.map(|(icons, _)| icons)];
        self.write_slots(frame);
    }

    /// Its lists off the frame, before its own: its fills and lines into the ground's pages, each into
    /// its page (`Resources::offscreen`)
    pub fn stages(&self) -> impl Iterator<Item = &DrawList> {
        self.pages.lists()
    }

    /// Writes the sublayers' slots for this frame. The frame's own, when they changed since they were written: its
    /// lines' (picked in the frame) are of the camera's level and of the camera when pages were last drawn
    /// (`page_camera`), the same from a frame to the next of a move at a level; its blocks' follow the camera. Then
    /// those of each zoom this frame's pages are drawn at (`levels`), after them: a page is drawn once
    pub(crate) fn write_slots(&mut self, frame: &Frame) {
        let sublayers = self.rules.len();

        if self.slots.reserve(frame.gpu, sublayers * (1 + self.used_levels.len())) {
            self.written = (Vec::new(), Vec::new());
        }

        let (features, own) = self.slots_at(frame, &self.at, None);

        if features != self.written.0 {
            frame.gpu.write(&self.slots.features, 0, &features);
            self.written.0 = features;
        }
        if own != self.written.1 {
            frame.gpu.write(&self.slots.own, 0, &own);
            self.written.1 = own;
        }
        for (rank, &level) in self.used_levels.iter().enumerate() {
            let PageLevel { zoom, at, .. } = &self.levels[level];
            let (features, own) = self.slots_at(frame, at, Some(*zoom));
            let first = ((rank + 1) * sublayers) as u64 * tiles::SLOT;

            frame.gpu.write(&self.slots.features, first, &features);
            frame.gpu.write(&self.slots.own, 2 * first, &own);
        }
    }

    /// The slots of the sublayers `at` a zoom: their feature uniforms (a slot each), what they draw (two each). In the
    /// frame (no `page_zoom`): its blocks and circles at the camera's zoom, its lines at the camera's level, seen from
    /// the camera that drew pages last. In the pages drawn at `page_zoom`: seen from this frame's camera
    fn slots_at(&self, frame: &Frame, at: &[LayerAtZoom], page_zoom: Option<f64>) -> (Vec<u8>, Vec<u8>) {
        let camera = frame.camera;
        let whole = camera.zoom.floor();
        let atlas = frame.images.icons.map_or((0, 0), |(_, size)| size);
        let mut features = Vec::with_capacity(at.len() * tiles::SLOT as usize);
        let mut own = Vec::with_capacity(2 * at.len() * tiles::SLOT as usize);

        for at in at {
            let picked = page_zoom.is_none() && matches!(at.kind, Kind::Fill | Kind::Line);
            let (center, bearing) = if picked {
                self.page_camera
            } else {
                (camera.center, camera.bearing)
            };

            // The second color is a circle's stroke's, not the color at the end of the tile's zooms
            let zoom_colors = at.kind != Kind::Circle;
            // Its opacity at the zoom, the same at every stop
            let opacity = LayerStyle {
                opacity: [[0.0; 4], [at.opacity; 4]],
                ..LayerStyle::default()
            };
            let zoom = page_zoom.unwrap_or_else(|| frame_zoom(at.kind, camera.zoom));
            let values = TileFrame {
                zoom,
                center,
                pixel_ratio: frame.pixel_ratio,
                atlas,
                night: frame.night,
                pattern: pattern_origin(center, zoom.floor()),
            };

            features.extend(tiles::slot(
                &FeatureUniforms::new(zoom, frame.pixel_ratio, &opacity, None, zoom_colors).with_layer_color(at.color),
            ));

            let translate = ground_translation(at, zoom, bearing);
            let blocks = || {
                tiles::slot(&BlockUniforms {
                    params: [f32::from(u8::from(self.facades)), 0.0, 0.0, frame.night],
                    pattern: values.pattern,
                    zoom: [
                        whole as f32,
                        tiles::pattern_fade(camera.zoom),
                        values.atlas.0 as f32,
                        values.atlas.1 as f32,
                    ],
                })
            };

            own.extend(tiles::own_slots(at, &values, translate, blocks).as_flattened());
        }

        (features, own)
    }

    /// Works out which tiles are in view (their fills, their lines, their blocks), writes the tiles' anchors
    pub(crate) fn prepare_tiles(&mut self, frame: &Frame) {
        let view = frame.view;
        // On the tiles whose buildings show
        let drape = frame.drape.zip(self.drape);
        let relief = frame.relief;
        // Pages of the ground composed this frame: its tiles' anchors there written then alone
        let paging = self.pages.any().then(|| self.pages.side());
        let whole = relief.map_or((0.0, 0.0), |relief| {
            let exaggeration = f64::from(relief.exaggeration.max(1.0));
            let (bottom, top) = body_range(view.body.relief);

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

            // The fills lie between the ground's lowest and highest over the tile, read again when the relief loads
            // more
            let (lowest, highest) = relief.map_or((0.0, 0.0), |relief| {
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

                fill_heights(ground, relief.exaggeration, tile.grid.size, view.body.radius, whole)
            });

            // The fills are drawn where they are (on no other copy of the world), the lines on the nearest copy
            let on_ground = (lowest * view.vertical, highest * view.vertical);
            let fills = !visible::squares_in_view(&tile.grid, view, on_ground, 0.0, 0.0, true).is_empty();
            let shift = world_shift(tile.uploaded.origin, view.center);
            let lines = !visible::squares_in_view(&tile.grid, view, heights, shift, 0.0, true).is_empty();
            let blocks = tile.uploaded.block_ranges.iter().any(|r| r.1 > r.0)
                && !visible::squares_in_view(&tile.grid, view, raised, shift, 0.0, true).is_empty();

            tile.shown = (fills, lines, blocks);
            if fills || lines || blocks {
                let pad = DVec2::splat(DRAPE_MARGIN);
                let max = tile.grid.min + DVec2::splat(tile.grid.size);

                tile.overlay.prepare_draped(
                    frame,
                    tile.uploaded.origin,
                    (tile.grid.min - pad, max + pad),
                    drape.filter(|_| blocks),
                );
            }
            if let Some(side) = paging {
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
        if !self.pickable {
            return None;
        }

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
                let hit = tile.picks[part.clone()]
                    .iter()
                    .rev()
                    .find(|p| tile.draws_at(p.feature, zoom) && p.holds(&polygons, at));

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
    pub fn kept_source(&self, source: [u32; 3]) -> Option<std::sync::Arc<[u8]>> {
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
    ) -> Result<Option<(usize, crate::vector_tiles::pick::PickedFeature)>, crate::mvt::Error> {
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

impl isard_map::map::layer::Layer for VectorLayer {
    // Listed, then its sublayers' uniforms written (`finish`)
    fn update(&mut self, frame: &crate::Frame<'_>, _loading: &isard_map::map::update::FrameLoading<'_>) -> bool {
        if Self::prepare(self, frame) {
            self.finish(frame);
        }

        false
    }

    /// Its lists off the frame, each into its target, then its list of the frame
    fn lists<'a>(&'a self, scene: &mut FrameScene<'a>, layering: Layering) {
        scene.layers.extend(Self::stages(self).map(|list| Listed {
            list,
            resources: self,
            layering,
        }));
        scene.layers.push(Listed {
            list: &self.list,
            resources: self,
            layering,
        });
    }

    fn gpu_bytes(&self) -> usize {
        self.bytes()
    }

    // The tiles kept besides the view's: what the map may unload past its budget
    fn unloadable(
        &self,
        _frame: u64,
        layer: usize,
        out: &mut Vec<isard_graphic_engine::streaming::budgets::Unloadable<(usize, usize)>>,
    ) {
        out.extend(
            self.kept()
                .map(|(node, tile)| (tile.drawn_in, tile.bytes(), (layer, node as usize))),
        );
    }

    // Its streaming lets go of the tile, freed once the source's tasks are told
    fn unload(&mut self, tile: usize) {
        self.streaming.unload(tile as u32);
    }

    fn solid(&self, zoom: f64) -> bool {
        Self::solid(self, zoom)
    }

    fn page_content(
        &self,
        zoom: f64,
        bearing: f64,
        _relief: bool,
    ) -> Option<isard_graphic_engine::renderer::ground_pages::PageContent> {
        Self::page_content(self, zoom, bearing)
    }

    fn take_pages(&mut self, pages: Option<&isard_graphic_engine::renderer::ground_pages::GroundPages>) {
        Self::take_pages(self, pages);
    }

    fn cuts_with_polygons(&self) -> bool {
        true
    }

    fn polygons_to_come(&self) -> Option<Vec<(DVec2, DVec2)>> {
        (!self.rules.is_empty() && self.sourced).then(|| self.to_come())
    }

    fn pick_ground(&self, m: glam::DVec2, zoom: f64) -> Option<(Option<u32>, u32)> {
        Self::pick_fill(self, m, zoom).map(|(key, index)| (Some(key), index))
    }

    fn pick_nodes(&self) -> Option<isard_graphic_engine::renderer::picking::Nodes> {
        Some(self.pick_nodes.clone())
    }

    fn as_any_mut(&mut self) -> Option<&mut dyn std::any::Any> {
        Some(self)
    }

    fn as_any(&self) -> Option<&dyn std::any::Any> {
        Some(self)
    }

    fn drape(&self) -> Option<u32> {
        self.drape.map(|d| d.raster)
    }

    fn set_drape(&mut self, drape: Option<DrapeStyle>) {
        self.drape = drape;
    }

    fn pickable(&self) -> bool {
        self.draw && self.pickable
    }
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
            Material::TileLines { .. } | Material::TilePickedLines | Material::TileGlow => Some(Mesh {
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
            | Material::Caps
            | Material::Shade
            | Material::Circles
            | Material::Lines { .. }
            | Material::Fills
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
            | Material::NetworkHeat
            | Material::HeatBlur
            | Material::HeatLay
            | Material::DepthCopy
            | Material::Eye { .. }
            | Material::EyeRays { .. }
            | Material::ViewshedCompare
            | Material::ViewshedTint
            | Material::ViewshedVolume
            | Material::Panorama
            | Material::Projector
            | Material::Quad
            | Material::Outline { .. }
            | Material::RasterMask { .. }
            | Material::RasterReprojection
            | Material::ComposePage => None,
        }
    }

    fn offscreen(&self, list: &DrawList) -> Option<isard_graphic_engine::renderer::graph::Target<'_>> {
        self.pages.target(list)
    }

    fn offscreen_view(&self, list: &DrawList) -> Option<&isard_rhi::memory::Buffer> {
        self.pages.view(list)
    }

    fn bindings(&self, draw: &Draw) -> Option<Bindings<'_>> {
        let tile = self.streaming.content(draw.mesh.0)?;
        let slot = draw.bindings.0 as usize;

        // Its fills and lines are drawn into the ground's pages alone: their anchor there
        let in_page = matches!(draw.material, Material::TileFills { .. } | Material::TileLines { .. });
        let overlay = if in_page { &tile.page_overlay } else { &tile.overlay };

        Some(Bindings::Tiles {
            overlay: overlay.bindings(),
            features: tile.features_group(&self.slots.features, slot / 2),
            sublayer: self.sublayer_bindings(slot),
        })
    }
}

/// The zooms whose fills and lines a layer keeps evaluated (`VectorLayer::levels`)
const KEPT_LEVELS: usize = 16;

/// Its fills and lines at a zoom the ground's pages are drawn at: the sublayers there, as `VectorLayer::at` and
/// `VectorLayer::shows`
struct PageLevel {
    /// The zoom (`tile_zoom` of the pages' tiles)
    zoom: f64,
    at: Vec<LayerAtZoom>,
    shows: Vec<(bool, bool)>,
}

/// The zoom a line or a fill is picked at when the camera is at `zoom`: the camera's level, the zoom of the pages
/// round the middle of a view from above (`tile_zoom`). Held a whole level, the picking's slots are not written at
/// each frame of a zoom
fn picked_zoom(zoom: f64) -> f64 {
    zoom.round()
}

/// The zoom the frame reads a sublayer of `kind` at when the camera is at `zoom`: the camera's for what it draws,
/// the camera's level for the fills and lines (`picked_zoom`: drawn into the ground's pages, each at its own zoom)
fn frame_zoom(kind: Kind, zoom: f64) -> f64 {
    if matches!(kind, Kind::Fill | Kind::Line) {
        picked_zoom(zoom)
    } else {
        zoom
    }
}

/// Per sublayer `at` a zoom, whether it shows, and translucent: its opacity, its color or, when each feature has its own,
/// one in a tile drawn (`in_a_tile`: at either end of its tile's zooms), what overlaps showing through
fn shown_translucent<'a>(at: &'a [LayerAtZoom], in_a_tile: &'a [bool]) -> impl Iterator<Item = (bool, bool)> + 'a {
    at.iter().zip(in_a_tile).map(|(at, &in_a_tile)| {
        let color = at.color.map_or(in_a_tile, |[.., alpha]| alpha < 1.0);
        let translucent =
            at.shows && matches!(at.kind, Kind::Line | Kind::Fill | Kind::Extrusion) && (at.opacity < 1.0 || color);

        (at.shows, translucent)
    })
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
    use isard_rhi::memory::Numbers;

    #[test]
    fn a_shared_color_says_alone_whether_its_sublayer_is_translucent() {
        let translucent = |color: Option<[f32; 4]>, in_a_tile: bool| {
            let rule = LayerRule {
                color,
                ..LayerRule::new(Kind::Fill)
            };

            shown_translucent(&[rule.at(10.0)], &[in_a_tile]).collect::<Vec<_>>()
        };

        // The tiles keep the colors they were styled with: theirs are read only where each feature has its own
        assert_eq!(translucent(Some([1.0, 0.0, 0.0, 0.5]), false), [(true, true)]);
        assert_eq!(translucent(Some([1.0, 0.0, 0.0, 1.0]), true), [(true, false)]);
        assert_eq!(translucent(None, true), [(true, true)]);
        assert_eq!(translucent(None, false), [(true, false)]);
    }

    #[test]
    fn a_style_with_buildings_is_solid_where_it_draws_them() {
        let mut layer = VectorLayer::new(&Numbers::default());

        layer.set_rules(vec![
            LayerRule::new(Kind::Fill),
            LayerRule {
                min_zoom: 15.0,
                ..LayerRule::new(Kind::Extrusion)
            },
        ]);
        assert!(!layer.solid(6.0), "no building at this zoom");
        assert!(layer.solid(16.0));
        layer.shown = false;
        assert!(!layer.solid(16.0), "the layer hidden");
    }

    #[test]
    fn a_tile_with_no_extent_has_a_grid_still() {
        let grid = tile_grid(DVec2::ZERO, DVec2::ZERO);

        assert!(grid.size > 0.0);
        assert_eq!((grid.cols, grid.rows), (1, 1));
    }
}
