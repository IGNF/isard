//! Vector tiles drawn as geometry, without a GPU: the fills, lines, circles and buildings of a vector style's tiles,
//! tessellated (`isard_core::cartography::vector_tiles`), held on the GPU by handle through its memory port, said in a
//! draw list each frame (`Material::Blocks` of `Blocks::Tiles`, `TileFills`, `TileLines`, `TileGlow`,
//! `TileCircles`) with their groups described (`Bindings::Tiles`). A backend draws the list, and adds its own passes:
//! `isard-wgpu` the pixels' colors of the fills over the relief and the sorting of the lines by their parts.
//!
//! One layer holds the rules of the style layers drawn (its sublayers: `isard_data::style::layer::LayerRule`,
//! evaluated at each frame's zoom) and its source's tree streamed (`isard_graphic_engine::streaming`), each node's
//! content a tile (`content[node]` of the tree), each with the geometry of every sublayer, one after the
//! other, and one feature table. A frame draws sublayer after sublayer, each over every tile in view, so that the style's order holds across the tiles: a
//! translucent line sublayer takes one stencil reference for all its tiles, a fill sublayer in relief one shadow
//! volume. Its sublayers' uniforms are in two buffers, a slot of `SLOT` bytes a sublayer, read at their offsets: the
//! feature uniforms (in each tile's group, 2) and the uniforms of what the sublayer draws (in the layer's group, 3,
//! with the icon atlas of the patterns).
//!
//! The page clips the geometry to its tile: the tiles meet at their edges without overlapping. A tile is in `tile`.
//!
//! During the transition this layer holds the streaming of its tiles (`Streaming<Tile>`): the draw list it says names
//! each tile's meshes by node, resolved at draw time, so the contents must be reachable from it. The content lives in
//! its node and nothing of it in `isard-layers`; its final holder is `isard-map` (slice 8b).

pub mod pixels;
pub mod tile;

use crate::Frame;
use crate::city::extrusions::BlockUniforms;
use crate::features::{FeatureUniforms, Features};
use crate::overlay::{DRAPE_MARGIN, DrapeStyle};
use glam::DVec2;
use isard_core::mesh::pieces::{self, PARTS_STRIDE, RELIEF_SEGMENTS};
use isard_core::mesh::shapes::prisms::prism_heights;
use isard_core::style::{LayerStyle, Layout};
use isard_core::view::anchor;
use isard_data::style::layer::{Kind, LayerAtZoom, LayerRule};
use isard_graphic_engine::renderer::draw::{
    Bindings, Blocks, Draw, DrawList, Material, Mesh, Pass, Passes, Resources, Span,
};
use isard_graphic_engine::renderer::material::PIECE_BYTES;
use isard_graphic_engine::scene::pieces::Grid;
use isard_graphic_engine::streaming::Streaming;
use isard_layers::vector_tiles::mesh::TilePiece;
use isard_layers::vector_tiles::style_layers::{feature_ranges, ground_translation, pattern_origin, untranslated};
use isard_rhi::memory::{Gpu, Object};
use isard_rhi::memory::{Group, Handle};
use std::ops::Range;
use tile::Tile;

/// Bytes of a sublayer's slot in the layer's uniform buffers (the offset alignment of uniform bindings)
pub const SLOT: u64 = isard_rhi::memory::UNIFORM_SLOT as u64;
/// Highest block above its ground, metres, to bound the tiles in view (the tallest towers are lower)
const MAX_HEIGHT: f64 = 1000.0;
/// How far the light of a lit street spreads past its width at night (CSS pixels)
const STREET_GLOW_PX: f64 = 10.0;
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

/// A line sublayer's slot, as the vector tiles' line declarations read it (`isard_graphic_engine::shaders`)
#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct LineSlot {
    dash: [f32; 4],
    params: [f32; 4],
    joins: [f32; 4],
    atlas: [f32; 4],
}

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

/// A fill sublayer's slot, as `vectors/fills.wgsl` reads it
#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct FillSlot {
    center_hi: [f32; 2],
    center_lo: [f32; 2],
    pattern: [f32; 4],
    zoom: [f32; 4],
    translate: [f32; 4],
    inverse: [f32; 16],
    screen: [f32; 4],
    /// Its layer of the pixels' colors over the relief, -1 for none
    pixels: [f32; 4],
}

/// A layer of vector tiles drawn as geometry: its sublayers (the style layers), its source's tree and the tiles its
/// nodes hold, their uniforms, the draw list of a frame: a draw per sublayer and tile with something of it in view,
/// its mesh the tile's node (`Handle(node)`), its bindings its slot of the sublayers' (`sublayer_bindings`)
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
    /// Per sublayer, a slot: its feature uniforms (`FeatureUniforms`)
    feature_slots: isard_rhi::memory::Buffer,
    /// Per sublayer, two slots: what it draws (`LineSlot`, `FillSlot`…), then its fills' outlines (a `LineSlot`)
    sublayer_slots: isard_rhi::memory::Buffer,
    /// Sublayers the slots hold
    capacity: usize,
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
    /// How the last frame numbered its features in the picking pass: per tile its first number
    pub pick_nodes: isard_graphic_engine::renderer::picking::Nodes,
}

/// A buffer of `slots` uniform slots, in the GPU's memory
fn slots(gpu: &dyn isard_rhi::memory::Gpu, slots: usize) -> isard_rhi::memory::Buffer {
    gpu.uniforms(slots as u64 * SLOT)
}

/// The bytes of a slot holding `value`
fn slot<T: bytemuck::Pod>(value: &T) -> [u8; SLOT as usize] {
    let mut bytes = [0u8; SLOT as usize];
    let value = bytemuck::bytes_of(value);

    bytes[..value.len()].copy_from_slice(value);

    bytes
}

impl VectorLayer {
    /// An empty layer: no sublayer until its `rules` are set, no tile until a tile comes
    #[must_use]
    pub fn new(gpu: &dyn Gpu) -> Self {
        let capacity = 64;

        Self {
            rules: Vec::new(),
            shown: true,
            flat_draped: false,
            at: Vec::new(),
            streaming: Streaming::new(glam::DVec3::ZERO, 1.0, KEPT_BYTES),
            drawn: Vec::new(),
            facades: false,
            drape: None,
            feature_slots: slots(gpu, capacity),
            sublayer_slots: slots(gpu, 2 * capacity),
            capacity,
            bound: [None; 3],
            draw: false,
            bearing: 0.0,
            relief: false,
            shows: Vec::new(),
            varied: Vec::new(),
            eye_tiles: Vec::new(),
            pixels: None,
            pick_nodes: isard_graphic_engine::renderer::picking::Nodes::default(),
            list: DrawList::default(),
            parts: Vec::new(),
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
    pub fn features(&mut self, key: Option<u32>) -> Vec<&mut Features> {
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

    /// Room for the sublayers' slots: larger buffers (twice as large as needed) when they have none (the groups
    /// binding them made again by the backend: they bind the buffers')
    pub(crate) fn reserve(&mut self, gpu: &dyn Gpu) {
        let n = self.rules.len();

        if n <= self.capacity {
            return;
        }
        self.capacity = 2 * n;
        self.feature_slots = slots(gpu, self.capacity);
        self.sublayer_slots = slots(gpu, 2 * self.capacity);
    }

    /// Its group (3) at the slot `slot` of the sublayers': the icon atlas, the relief's ground depth, the pixels'
    /// colors (`bound`)
    #[must_use]
    pub fn sublayer_bindings(&self, slot: usize) -> Group<'_> {
        Group::new(&self.sublayer_slots, &self.bound).at((slot as u64 * SLOT) as u32)
    }

    /// The group (2) of `tile`'s features at sublayer `s`'s slot of the layer's feature uniforms
    #[must_use]
    pub fn features_group<'a>(&'a self, tile: &'a Tile, s: usize) -> Group<'a> {
        tile.features_group(&self.feature_slots, s)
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
        let mut at = rule.at(zoom);

        at.shows &= self.shown && !(self.flat_draped && matches!(rule.kind, Kind::Fill | Kind::Line));

        at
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

        at.clear();
        at.extend(self.rules.iter().map(|r| self.rule_at(r, zoom)));
        self.at = at;
        self.draw = !self.drawn.is_empty() && self.at.iter().any(|at| at.shows);
        if !self.draw {
            return false;
        }

        self.relief = frame.relief.is_some();
        self.bearing = frame.camera.bearing;
        self.reserve(frame.gpu);
        self.prepare_tiles(frame);
        self.shows = self
            .at
            .iter()
            .enumerate()
            .map(|(s, at)| {
                let shows = at.shows;
                // A translucent color too (a feature's at either end of its tile's zooms): what overlaps shows through
                let translucent = shows
                    && matches!(at.kind, Kind::Line | Kind::Fill | Kind::Extrusion)
                    && (at.opacity < 1.0 || self.tiles().any(|(_, t)| t.translucent(s)));

                (shows, translucent)
            })
            .collect();
        self.varied = self.varied_fills();
        if frame.images.ground_depth.is_some() && !self.varied.is_empty() {
            self.prepare_relief_fills(frame);
        }

        true
    }

    /// Ends a frame: its draws listed (`list_draws`), the pixels' colors of its fills over the relief prepared (their
    /// lists off the frame: `stages`), its sublayers' uniforms written
    pub fn finish(&mut self, frame: &Frame) {
        self.list_draws();
        self.pixels = pixels::prepare(frame, self.pixels.take(), (self.tiles(), &self.varied, &self.eye_tiles));

        let pixels = self.pixels.as_ref().map(pixels::ReliefPixels::colors);

        self.bound = [
            frame.images.icons.map(|(icons, _)| icons),
            frame.images.ground_depth,
            pixels,
        ];
        self.write_slots(frame, pixels.is_some());
    }

    /// Its lists off the frame, in order, before its own: the ground points under its fills of colors of their own
    /// over the relief, then each such sublayer's pixels' colors, each into its target (`Resources::offscreen`)
    #[must_use]
    pub fn stages(&self) -> Vec<&DrawList> {
        self.pixels
            .as_ref()
            .map_or_else(Vec::new, |pixels| pixels.stages().collect())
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
                            && t.fill_ranges(s, true)[0].1 > t.fill_ranges(s, true)[0].0
                            && t.feature_ranges.get(s).is_some_and(|&r| t.features.colors_vary_in(r))
                    })
            })
            .collect()
    }

    /// The tiles holding the eye, and each tile's triangles of the `varied` sublayers (built on their first frame
    /// there) with their uniforms written
    fn prepare_relief_fills(&mut self, frame: &Frame) {
        let camera = frame.camera;
        let ((xh, xl), (yh, yl)) = (anchor::split(camera.center.x), anchor::split(camera.center.y));
        let (eye, altitude) = isard_core::view::camera::Camera::stand(frame.view, frame.view.eye);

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
                let ((gxh, gxl), (gyh, gyl)) = (anchor::split(grid.min.x), anchor::split(grid.min.y));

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
        let (width, height) = (camera.width, camera.height);
        let atlas = frame.images.icons.map_or((0, 0), |(_, size)| size);
        let atlas = [atlas.0 as f32, atlas.1 as f32, 0.0, 0.0];
        let whole = camera.zoom.floor();
        let ((xh, xl), (yh, yl)) = (anchor::split(camera.center.x), anchor::split(camera.center.y));
        let segments = if self.relief { RELIEF_SEGMENTS } else { 1 } as f32;
        let mut features = Vec::with_capacity(self.at.len() * SLOT as usize);
        let mut own = Vec::with_capacity(2 * self.at.len() * SLOT as usize);

        for (s, at) in self.at.iter().enumerate() {
            // The second color is a circle's stroke's, not the color at the end of the tile's zooms
            let zoom_colors = at.kind != Kind::Circle;
            // Its opacity at the frame's zoom, the same at every stop
            let opacity = LayerStyle {
                opacity: [[0.0; 4], [at.opacity; 4]],
                ..LayerStyle::default()
            };

            features.extend(slot(&FeatureUniforms::new(
                camera.zoom,
                frame.pixel_ratio,
                &opacity,
                None,
                zoom_colors,
            )));

            let t = ground_translation(at, camera.zoom, camera.bearing);
            let (tx, ty) = (t.x as f32, t.y as f32);
            let line = LineSlot {
                dash: at.dash,
                params: [segments, f32::from(at.cap as u8), 0.0, 0.0],
                joins: [f32::from(at.join as u8), at.miter_limit, tx, ty],
                atlas,
            };

            own.extend(match at.kind {
                Kind::Line => slot(&line),
                Kind::Fill => slot(&FillSlot {
                    center_hi: [xh, yh],
                    center_lo: [xl, yl],
                    pattern: pattern_origin(camera.center, whole),
                    zoom: [
                        whole as f32,
                        (camera.zoom - whole) as f32,
                        f32::from(u8::from(self.relief)),
                        f32::from(u8::from(frame.images.ground_depth.is_some())),
                    ],
                    translate: [tx, ty, atlas[0], atlas[1]],
                    inverse: frame.view.inverse.as_mat4().to_cols_array(),
                    screen: [
                        (width * frame.pixel_ratio) as f32,
                        (height * frame.pixel_ratio) as f32,
                        0.0,
                        0.0,
                    ],
                    pixels: [
                        self.varied
                            .iter()
                            .position(|&v| v == s)
                            .filter(|_| pixels)
                            .map_or(-1.0, |k| k as f32),
                        0.0,
                        0.0,
                        0.0,
                    ],
                }),
                // Facing the screen, no extra radius
                Kind::Circle => slot(&[0f32; 4]),
                Kind::Extrusion => slot(&BlockUniforms {
                    params: [f32::from(u8::from(self.facades)), 0.0, 0.0, frame.night],
                    pattern: pattern_origin(camera.center, whole),
                    zoom: [whole as f32, (camera.zoom - whole) as f32, atlas[0], atlas[1]],
                }),
            });
            // Its fills' outlines, as lines of the sublayer; a lit line sublayer's glow at night (its spread, its
            // strength)
            own.extend(slot(&if at.kind == Kind::Line && at.lit {
                LineSlot {
                    params: [segments, 1.0, (STREET_GLOW_PX * frame.pixel_ratio) as f32, 0.0],
                    atlas: [atlas[0], atlas[1], 0.55 * frame.night, 0.0],
                    ..line
                }
            } else {
                line
            }));
        }

        frame.gpu.write(&self.feature_slots, 0, &features);
        frame.gpu.write(&self.sublayer_slots, 0, &own);
    }

    /// Works out which tiles are in view (their fills, their lines, their blocks), builds the prisms on the first frame
    /// in relief, writes the tiles' anchors
    pub(crate) fn prepare_tiles(&mut self, frame: &Frame) {
        let view = frame.view;
        // On the tiles whose buildings show
        let drape = frame.drape.zip(self.drape);
        let relief = frame.relief;
        let volume = relief.is_some();
        let whole = relief.map_or((0.0, 0.0), |(_, exaggeration)| {
            let exaggeration = f64::from(exaggeration.max(1.0));
            let (bottom, top) = isard_graphic_engine::scene::shapes::prism_range(view.body.relief);

            (bottom * exaggeration, top * exaggeration)
        });
        let heights = anchor::heights(view, relief.map(|(_, e)| e));
        // The blocks stand on the relief, up to `MAX_HEIGHT` above it
        let raised = (
            heights.0,
            heights.1 + MAX_HEIGHT * view.vertical * f64::from(relief.map_or(1.0, |(_, e)| e)),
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
            tile.heights = relief.map_or((0.0, 0.0), |(source, exaggeration)| {
                let generation = source.generation();
                let min = tile.grid.min;
                let ground = match tile.ground {
                    Some((read_at, ground)) if read_at == generation => ground,
                    _ => {
                        let ground = source.height_range(min, min + DVec2::splat(tile.grid.size));

                        tile.ground = Some((generation, ground));

                        ground
                    }
                };

                prism_heights(ground, exaggeration, tile.grid.size, view.body.radius, whole)
            });

            // The fills are drawn where they are (on no other copy of the world), the lines on the nearest copy
            let prism = (tile.heights.0 * view.vertical, tile.heights.1 * view.vertical);
            let fills = !pieces::squares_in_view(&tile.grid, view, prism, 0.0, 0.0, !volume).is_empty();
            let shift = anchor::shift(tile.uploaded.origin, view);
            let lines = !pieces::squares_in_view(&tile.grid, view, heights, shift, 0.0, true).is_empty();
            let blocks = tile.uploaded.block_ranges.iter().any(|r| r.1 > r.0)
                && !pieces::squares_in_view(&tile.grid, view, raised, shift, 0.0, true).is_empty();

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
        }
        self.pick_nodes = isard_graphic_engine::renderer::picking::Nodes(nodes);
    }

    /// Whether sublayer `s` has fills to draw this frame
    #[must_use]
    pub fn has_fills(&self, s: usize) -> bool {
        self.tiles().any(|(_, t)| {
            let [(first, end), ..] = t.fill_ranges(s, self.relief);

            t.shown.0 && end > first
        })
    }

    /// The draw list of the frame (`prepare_tiles` done, `shows` worked out, the pieces sorted): per sublayer shown,
    /// a draw per tile with something of it in view, in the order of their keys, in two parts (`parts`): its fills,
    /// lines, circles or blocks, then its fills' outlines or its lit lines' glow. A draw's bindings are its slot of
    /// the sublayers' (`sublayer_bindings`): the sublayer's own, or its outlines' (its glow's)
    fn list_draws(&mut self) {
        // Out of the layer while it is made: its tiles and pieces read meanwhile
        let (mut list, mut parts) = (std::mem::take(&mut self.list), std::mem::take(&mut self.parts));

        list.clear(TILE_PASSES);
        parts.clear();
        for (s, at) in self.at.iter().enumerate() {
            // Each part of a sublayer its own runs: its stencil prepared anew (`DrawList::split`)
            list.split();

            let start = list.count();
            let shown = self
                .shows
                .get(s)
                .filter(|&&(shows, _)| shows)
                .map(|&(_, translucent)| translucent);
            let (own, outline) = (Handle(2 * s as u32), Handle(2 * s as u32 + 1));
            let lines = |list: &mut DrawList, material, slot| {
                for (node, tile) in self.tiles() {
                    let handle = Handle(node);

                    list.push_spans(material, (handle, slot), self.line_spans(tile, s));
                }
            };

            match (at.kind, shown) {
                (_, None) => {}
                (Kind::Fill, Some(_)) => {
                    let material = Material::TileFills { volume: self.relief };

                    for (node, tile) in self.tiles().filter(|(_, t)| t.shown.0) {
                        let handle = Handle(node);

                        list.push(material, (handle, own), &tile.fill_ranges(s, self.relief));
                    }
                }
                (Kind::Line, Some(translucent)) => lines(&mut list, Material::TileLines { translucent }, own),
                (Kind::Circle, Some(_)) => {
                    for (node, tile) in self.tiles() {
                        let handle = Handle(node);

                        if let Some(range) = tile.circles_shown(s) {
                            list.push_spans(Material::TileCircles, (handle, own), [Span::instances(range, (0, 4))]);
                        }
                    }
                }
                (Kind::Extrusion, Some(translucent)) => {
                    let material = Material::Blocks {
                        translucent,
                        source: Blocks::Tiles,
                    };

                    for (node, tile) in self.tiles() {
                        let handle = Handle(node);

                        if let Some(range) = tile.blocks_shown(s) {
                            list.push(material, (handle, own), &[range]);
                        }
                    }
                }
            }

            let middle = list.count();

            list.split();

            match (at.kind, shown) {
                // Its outlines (`fill-outline-color`), as lines of the sublayer
                (Kind::Fill, Some(translucent)) => lines(&mut list, Material::TileLines { translucent }, outline),
                (Kind::Line, Some(_)) if at.lit => lines(&mut list, Material::TileGlow, outline),
                _ => {}
            }
            parts.push([start..middle, middle..list.count()]);
        }
        (self.list, self.parts) = (list, parts);
    }

    /// The spans of `tile`'s pieces of sublayer `s` in view: over the relief, sorted by their parts, each bucket with
    /// the vertices of its parts, told by the first vertex (`lines.wgsl`'s `PARTS_STRIDE`); else all with the vertices
    /// of the most parts
    pub(crate) fn line_spans(&self, tile: &Tile, s: usize) -> impl Iterator<Item = Span> + use<> {
        let segments = if self.relief { RELIEF_SEGMENTS } else { 1 };
        let shown = tile.lines_shown(s);
        let buckets = tile
            .sorted
            .as_ref()
            .and_then(|(_, b)| b.get(s).copied())
            .filter(|_| self.relief && shown.is_some());
        let whole = shown
            .filter(|_| buckets.is_none())
            .map(|range| Span::instances(range, (0, 2 * (segments + 1))));
        let sorted = buckets.into_iter().flat_map(|buckets| {
            isard_graphic_engine::scene::pieces::BUCKETS
                .iter()
                .zip(buckets)
                .map(|(&parts, (start, count))| {
                    let first = parts * PARTS_STRIDE;

                    Span::instances((start, start + count), (first, first + 2 * (parts + 1)))
                })
        });

        whole.into_iter().chain(sorted)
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

/// The tiles of `nodes` (sorted, each once) among those `streaming` holds, to change, in order
fn drawn_mut<'a>(streaming: &'a mut Streaming<Tile>, nodes: &'a [u32]) -> impl Iterator<Item = &'a mut Tile> {
    streaming
        .contents_mut()
        .filter_map(move |(node, tile)| nodes.binary_search(&node).is_ok().then_some(tile))
}

/// The passes of the vector tiles' lists: their blocks', their lines' and circles' picking, their glow's lights
const TILE_PASSES: Passes = Passes::NONE
    .with(Pass::Color)
    .with(Pass::Depth)
    .with(Pass::Lights)
    .with(Pass::Pick);

/// The material of the vector tiles' blocks, solid (their passes: a translucent one's are the same)
pub const TILE_BLOCKS: Material = Material::Blocks {
    translucent: false,
    source: Blocks::Tiles,
};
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
            Material::TileLines { .. } | Material::TileGlow => Some(Mesh {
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
            | Material::NetworkHeat
            | Material::HeatBlur
            | Material::HeatLay
            | Material::DepthCopy
            | Material::VectorGround
            | Material::VectorPixels { .. }
            | Material::RasterMask { .. } => None,
        }
    }

    /// A draw's tile's anchor and features (`mesh`), at its sublayer's slots, and the layer's group at the draw's
    /// slot of the sublayers' (`bindings`: the sublayer's own, or its outlines')
    fn offscreen(&self, list: &DrawList) -> Option<isard_graphic_engine::renderer::graph::Target<'_>> {
        self.pixels.as_ref()?.target(list)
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
                features: tile.features_group(&self.feature_slots, slot),
                pixels: relief.pixels_group(self.pixels.as_ref()?.points()),
            });
        }

        Some(Bindings::Tiles {
            overlay: tile.overlay.bindings(),
            features: tile.features_group(&self.feature_slots, slot / 2),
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

    use isard_graphic_engine::spatial::{HAS_CONTENT, Node, SpatialTree};
    use isard_graphic_engine::streaming::{Measure, Source, View};
    use isard_layers::city::RoofMode;
    use isard_layers::maplibre_style::Style;
    use isard_layers::vector_tiles::packed::{Packed, pack};
    use isard_layers::vector_tiles::prepare::prepare;
    use isard_layers::vector_tiles::styles::TileAt;
    use serde_json::{Value as Json, json};
    use std::io::Read as _;

    /// The repository's root
    fn root() -> String {
        format!("{}/../../..", env!("CARGO_MANIFEST_DIR"))
    }

    /// A recording of the visual tests (`tests/visual/fixtures/*.gz`), ungzipped
    fn gunzipped(file: &str) -> Vec<u8> {
        let raw = std::fs::read(format!("{}/{file}", root())).expect("a recording");
        let mut out = Vec::new();

        flate2::read::GzDecoder::new(raw.as_slice())
            .read_to_end(&mut out)
            .expect("gzipped");

        out
    }

    /// A flat tree of one root a tile, every one in view and fine enough
    struct Roots(u32);

    impl Source for Roots {
        fn roots(&self, out: &mut Vec<Node>) {
            out.extend((0..self.0).map(|key| Node {
                key: u64::from(key),
                bounds: [0.0, 0.0, 0.0, 1.0],
                error: 0.0,
                flags: HAS_CONTENT,
            }));
        }

        fn children(&self, _key: u64, _out: &mut Vec<Node>) {}
    }

    struct Everything;

    impl View for Everything {
        fn measure<C>(&self, _tree: &SpatialTree<C>, node: u32) -> Option<Measure> {
            Some(Measure {
                error: 0.0,
                priority: f64::from(node),
            })
        }
    }

    /// The style layers of `style` drawn as geometry, as a style's text
    fn drawn_layers(style: &str) -> Vec<Json> {
        let style: Json = serde_json::from_slice(&gunzipped(style)).expect("style");

        style["layers"]
            .as_array()
            .expect("layers")
            .iter()
            .filter(|l| ["fill", "line", "circle", "fill-extrusion"].contains(&l["type"].as_str().unwrap_or_default()))
            .cloned()
            .collect()
    }

    /// Tile `at` of `tile` (a recording of source tile `source`) cut under `style`, its prisms built or not, uploaded
    fn tile(
        gpu: &dyn Gpu,
        (style, raised): (&Style, Vec<bool>),
        (tile, source, at): (&str, [u32; 3], [u32; 3]),
        prism: bool,
    ) -> Tile {
        let at = TileAt {
            z: at[0] as u8,
            x: at[1],
            y: at[2],
            source_max_zoom: source[0] as u8,
            deepest: 18,
            covered: &[],
        };
        let prepared = prepare(style, &gunzipped(tile), at, RoofMode::Data, prism).expect("a tile");
        let words = pack(&prepared, None);
        let packed = Packed::read(&words).expect("packed");
        let ready = packed.ready().expect("ready");
        let points = isard_graphic_engine::scene::points(packed.fill_points);
        let fills = isard_layers::vector_tiles::mesh::TileFills {
            polygons: isard_graphic_engine::scene::shapes::Polygons {
                points: &points,
                ring_start: packed.ring_start,
                polygon_start: packed.polygon_start,
            },
            feature: packed.fill_feature,
            start: packed.fill_start,
            raised: &[],
            tile: None,
            roofs: isard_layers::city::extrusion::Roofs::default(),
        };
        let uploaded = isard_graphic_engine::renderer::tiles::UploadedTile::upload(gpu, &ready).expect("uploaded");

        Tile::new(gpu, uploaded, (&fills, packed.sublayer), (ready.extent(), raised)).expect("a tile")
    }

    /// A layer of the style layers of `style` holding `tiles` in its nodes, drawn
    fn layer(gpu: &dyn Gpu, style: &str, tiles: &[([u32; 3], [u32; 3], &str)], prism: bool) -> VectorLayer {
        let drawn = drawn_layers(style);
        let parsed = Style::parse(&Json::Array(drawn.clone()).to_string()).expect("a style");
        let mut layer = VectorLayer::new(gpu);

        let own: Vec<isard_layers::maplibre_style::json::Json> = drawn
            .iter()
            .map(|l| isard_layers::maplibre_style::json::Json::parse(&l.to_string()).expect("JSON"))
            .collect();

        layer.rules = isard_layers::vector_tiles::rules::rules(&own, &[]).expect("rules");

        let mut contents: Vec<Option<Tile>> = tiles
            .iter()
            .map(|&(source, at, file)| Some(tile(gpu, (&parsed, layer.raised()), (file, source, at), prism)))
            .collect();

        while contents.iter().any(Option::is_some) {
            layer
                .streaming
                .update(&Roots(tiles.len() as u32), &Everything, (true, false), 0.0);
            for load in layer.streaming.take_work().load {
                let content = contents[load.node as usize].take().expect("asked once");
                let bytes = content.bytes();

                assert!(layer.streaming.loaded(load.node, content, bytes).is_ok());
            }
        }
        layer.streaming.show_loaded();
        layer.show_drawn(1);

        layer
    }

    /// `layer`'s draw list at `zoom`, its tiles' parts in view as `shown` (by node), over the relief or not; over the
    /// relief, the lines of the tiles of `sorted` sorted by their parts (four buckets of each sublayer's pieces)
    fn draws(layer: &mut VectorLayer, zoom: f64, relief: bool, shown: &[(bool, bool, bool)], sorted: &[u32]) -> Json {
        layer.relief = relief;
        layer.at = layer.rules.iter().map(|r| layer.rule_at(r, zoom)).collect();
        for (node, &shown) in shown.iter().enumerate() {
            let tile = layer.streaming.content_mut(node as u32).expect("a tile");

            tile.shown = shown;
            if sorted.contains(&(node as u32)) {
                let buckets = tile
                    .uploaded
                    .line_ranges
                    .iter()
                    .map(|&(first, end)| {
                        let quarter = (end - first) / 4;

                        [0, 1, 2, 3].map(|k| {
                            (
                                first + k * quarter,
                                if k == 3 { end - first - 3 * quarter } else { quarter },
                            )
                        })
                    })
                    .collect();

                tile.sorted = Some((0, buckets));
            }
        }
        layer.shows = layer
            .at
            .iter()
            .enumerate()
            .map(|(s, at)| {
                let translucent = at.shows
                    && matches!(at.kind, Kind::Line | Kind::Fill | Kind::Extrusion)
                    && (at.opacity < 1.0 || layer.tiles().any(|(_, t)| t.translucent(s)));

                (at.shows, translucent)
            })
            .collect();
        layer.list_draws();

        let list = &layer.list;
        let draws: Vec<Json> = list
            .draws()
            .iter()
            .map(|draw| {
                let spans: Vec<[u32; 4]> = list
                    .spans(draw)
                    .iter()
                    .map(|s| [s.first, s.end, s.vertices.0, s.vertices.1])
                    .collect();

                json!({
                    "material": format!("{:?}", draw.material),
                    "mesh": draw.mesh.0,
                    "bindings": draw.bindings.0,
                    "split": draw.split,
                    "spans": spans,
                })
            })
            .collect();
        let parts: Vec<[usize; 4]> = layer
            .parts
            .iter()
            .map(|[own, more]| [own.start, own.end, more.start, more.end])
            .collect();

        json!({ "passes": format!("{:?}", list.passes), "draws": draws, "parts": parts })
    }

    /// The draw lists of the characterization's cases, by name
    fn cases() -> Json {
        let gpu = isard_rhi::memory::Numbers::default();
        let liberty = "tests/visual/fixtures/1ccbbe201f3da17e3387.gz";
        let plan = "tests/visual/fixtures/ef7edac9aac7e5fdffd3.gz";
        let positron = "tests/visual/fixtures/e313979dcb8dc34d5fa0.gz";
        let paris = "tests/visual/fixtures/b2d19b54710781f19f62.gz";
        let paris_plan = "tests/visual/fixtures/89b67950a7878321de96.gz";
        let alps = "tests/visual/fixtures/e6f9d25cca85d76cdef3.gz";
        let world = "tests/visual/fixtures/1bd82b99cb537302d8b6.gz";
        let sea = "tests/visual/fixtures/061d47c20ed88a75358c.gz";
        let source = [14, 8298, 5636];
        let liberty_tiles = [
            (source, source, paris),
            (source, [16, 33194, 22546], paris),
            (source, [18, 132_768, 90_176], paris),
            ([12, 2123, 1474], [12, 2123, 1474], alps),
        ];
        let all = (true, true, true);
        let mut flat = layer(&gpu, liberty, &liberty_tiles, false);
        let mut relief = layer(&gpu, liberty, &liberty_tiles, true);
        let mut plan = layer(
            &gpu,
            plan,
            &[(source, source, paris_plan), (source, [18, 132_776, 90_184], paris_plan)],
            true,
        );
        let mut empty = layer(
            &gpu,
            positron,
            &[
                ([1, 0, 0], [1, 0, 0], world),
                ([1, 1, 0], [1, 1, 0], world),
                ([14, 8320, 5945], [16, 33281, 23782], sea),
            ],
            false,
        );

        json!({
            "Liberty, Paris and the Alps, flat, zoom 16, the Alps' lines alone in view":
                draws(&mut flat, 16.0, false, &[all, all, all, (false, true, false)], &[]),
            "Liberty, Paris and the Alps, flat, zoom 12.5": draws(&mut flat, 12.5, false, &[all; 4], &[]),
            "Liberty, Paris and the Alps, relief, zoom 16, level 16's lines sorted":
                draws(&mut relief, 16.0, true, &[all, all, (true, false, true), all], &[1]),
            "PLAN IGN, Paris, relief, zoom 17.3": draws(&mut plan, 17.3, true, &[all; 2], &[]),
            "Positron, the world and the sea, flat, zoom 16": draws(&mut empty, 16.0, false, &[all; 3], &[]),
        })
    }

    /// The draw list against its characterization (`tests/fixtures/vector-draws.json`, recorded once on the list made
    /// by the scene's layer before it moved to the graphic engine: `RECORD_VECTOR_DRAWS=1` records it again)
    #[test]
    fn the_draw_list_is_the_one_recorded() {
        let path = format!("{}/tests/fixtures/vector-draws.json", root());
        let cases = cases();

        if std::env::var_os("RECORD_VECTOR_DRAWS").is_some() {
            let fixture = json!({
                "$comment": "The draw lists of a vector tile layer (draws, spans, parts) on the tiles of vector-tile-geometry.json, recorded once on the scene's list before it moved to the graphic engine. A characterization, never edited by hand",
                "cases": cases,
            });

            std::fs::write(&path, serde_json::to_string_pretty(&fixture).expect("JSON") + "\n").expect("written");

            return;
        }

        let fixture: Json = serde_json::from_str(&std::fs::read_to_string(&path).expect("fixture")).expect("JSON");

        for (name, recorded) in fixture["cases"].as_object().expect("cases") {
            assert!(
                &cases[name] == recorded,
                "{name}: the draw list differs from the one recorded"
            );
        }
    }
}
