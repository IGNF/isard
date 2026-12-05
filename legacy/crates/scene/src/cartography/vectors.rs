//! Vector tiles drawn as geometry, without a GPU: the fills, lines, circles and buildings of a vector style's tiles,
//! tessellated (`isard_core::cartography::vector_tiles`), held on the GPU by handle through its memory port, said in a
//! draw list each frame (`Material::Blocks` of `Blocks::Tiles`, `TileFills`, `TileLines`, `TileGlow`,
//! `TileCircles`) with their groups described (`Bindings::Tiles`). A backend draws the list, and adds its own passes:
//! `isard-wgpu` the pixels' colors of the fills over the relief and the sorting of the lines by their parts.
//!
//! One layer holds the rules of the style layers drawn (its sublayers: `isard_data::style::layer::LayerRule`,
//! evaluated at each frame's zoom) and the tiles (by key), each with the geometry of every sublayer, one after the
//! other, and one feature table. A frame draws sublayer after sublayer, each over every tile in view, so that the style's order holds across the tiles: a
//! translucent line sublayer takes one stencil reference for all its tiles, a fill sublayer in relief one shadow
//! volume. Its sublayers' uniforms are in two buffers, a slot of `SLOT` bytes a sublayer, read at their offsets: the
//! feature uniforms (in each tile's group, 2) and the uniforms of what the sublayer draws (in the layer's group, 3,
//! with the icon atlas of the patterns).
//!
//! The page clips the geometry to its tile: the tiles meet at their edges without overlapping. A tile is in `tile`.

pub mod pixels;
pub mod tile;

use crate::Frame;
use crate::city::extrusions::BlockUniforms;
use crate::features::{FeatureUniforms, Features};
use crate::overlay::{DRAPE_MARGIN, DrapeStyle, Overlay};
use glam::DVec2;
use isard_core::mesh::pieces::{self, PARTS_STRIDE, RELIEF_SEGMENTS};
use isard_core::mesh::points::Point;
use isard_core::mesh::shapes::prisms::prism_heights;
use isard_core::style::{LayerStyle, Layout};
use isard_core::view::anchor;
use isard_data::style::layer::{Kind, LayerAtZoom, LayerRule};
use isard_graphic_engine::renderer::draw::{
    Bindings, Blocks, Draw, DrawList, Material, Mesh, Pass, Passes, Resources, Span,
};
use isard_graphic_engine::renderer::material::PIECE_BYTES;
use isard_graphic_engine::scene::pieces::Grid;
use isard_graphic_engine::scene::shapes;
use isard_graphic_engine::scene::shapes::OwnedPolygons;
use isard_layers::city::extrusion;
use isard_layers::vector_tiles::mesh as vector_tiles;
use isard_layers::vector_tiles::mesh::{TileFills, TilePiece};
use isard_layers::vector_tiles::style_layers::{
    clamp_range, feature_ranges, ground_translation, pattern_origin, untranslated,
};
use isard_rhi::memory::{BufferUse, Gpu, Object, TableFormat};
use isard_rhi::memory::{Group, Handle};
use std::collections::HashMap;
use std::ops::Range;
use tile::{Tile, Tiles};

/// Bytes of a sublayer's slot in the layer's uniform buffers (the offset alignment of uniform bindings)
pub const SLOT: u64 = isard_rhi::memory::UNIFORM_SLOT as u64;
/// Highest block above its ground, metres, to bound the tiles in view (the tallest towers are lower)
const MAX_HEIGHT: f64 = 1000.0;
/// How far the light of a lit street spreads past its width at night (CSS pixels)
const STREET_GLOW_PX: f64 = 10.0;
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

/// A tile ready for the GPU, as `install` takes it: from `vector_tiles::tessellate` (the geometry given alone) or from
/// the basemap workers (the vector tiles module), its vertices and pieces as the bytes the buffers take
pub struct ReadyTile<'a> {
    /// Fill vertices (`shapes::Vertex`), as bytes, and their triangles
    pub vertices: &'a [u8],
    /// Their triangles
    pub indices: &'a [u32],
    /// Per sublayer: its top cap, then the rest of its prism (indices: first, end)
    pub fill_ranges: Vec<[(u32, u32); 2]>,
    /// Whether the prisms were built
    pub prism: bool,
    /// Line pieces with their bends (`vector_tiles::TilePiece`), as bytes; feature and length of each line; per
    /// sublayer its pieces
    pub pieces: &'a [u8],
    /// Feature and length of each line
    pub line_table: &'a [f32],
    /// Per sublayer, its pieces
    pub line_ranges: Vec<(u32, u32)>,
    /// Blocks of the raised sublayers (`extrusion::Block`), as bytes, their triangles, per sublayer its triangles
    pub blocks: &'a [u8],
    /// Their triangles
    pub block_indices: &'a [u32],
    /// Per sublayer, its blocks' triangles
    pub block_ranges: Vec<(u32, u32)>,
    /// The extent of its points
    pub min: DVec2,
    /// Its north-east corner (`min` the other)
    pub max: DVec2,
}

/// A layer of vector tiles drawn as geometry: its sublayers (the style layers), its tiles (by key), their uniforms,
/// the draw list of a frame: a draw per sublayer and tile with something of it in view, its mesh the tile's handle,
/// its bindings its slot of the sublayers' (`sublayer_bindings`)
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
    /// The tiles, by key
    pub tiles: Tiles,
    /// Tiles out of view kept on the GPU (the streaming does not draw them: `isard_engine::vector_tiles`), with the
    /// frame they left in: shown again at once if the view comes back to them (a zoom out and in again), let go past
    /// the streaming's budget or, the least recent first, past the map's memory budget
    pub parked: HashMap<u32, (Tile, u64)>,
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
            tiles: Tiles::default(),
            parked: HashMap::new(),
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

    /// The feature tables of one tile, or of all
    pub fn features(&mut self, key: Option<u32>) -> Vec<&mut Features> {
        match key {
            Some(key) => self.tiles.get_mut(key).map(|t| &mut t.features).into_iter().collect(),
            None => self.tiles.values_mut().map(|t| &mut t.features).collect(),
        }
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

    /// GPU memory of its tiles, in view and kept (bytes): what the map's budget counts
    #[must_use]
    pub fn bytes(&self) -> usize {
        self.tiles
            .values()
            .chain(self.parked.values().map(|(tile, _)| tile))
            .map(Tile::bytes)
            .sum()
    }

    /// GPU memory of tile `key` (bytes), 0 if it has none
    #[must_use]
    pub fn tile_bytes(&self, key: u32) -> usize {
        self.tiles.by_key(key).map_or(0, Tile::bytes)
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

        // The list made again: the handles of the tiles let go of since the last one can be given again
        self.list.clear(Passes::NONE);
        self.parts.clear();
        self.tiles.release();
        // The list of the frame before refilled: no allocation a frame
        let mut at = std::mem::take(&mut self.at);

        at.clear();
        at.extend(self.rules.iter().map(|r| self.rule_at(r, zoom)));
        self.at = at;
        self.draw = !self.tiles.is_empty() && self.at.iter().any(|at| at.shows);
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
                    && (at.opacity < 1.0 || self.tiles.values().any(|t| t.translucent(s)));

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
        self.pixels = pixels::prepare(frame, self.pixels.take(), (&self.tiles, &self.varied, &self.eye_tiles));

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
                    && self.tiles.values().any(|t| {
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
        self.eye_tiles.extend(self.tiles.iter().filter_map(|(key, _, t)| {
            let (min, max) = (t.grid.min, t.grid.min + DVec2::splat(t.grid.size));

            (t.shown.0 && eye.cmpge(min).all() && eye.cmple(max).all() && altitude <= t.heights.1).then_some(key)
        }));

        for tile in self.tiles.values_mut().filter(|t| t.shown.0) {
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

        self.tiles.for_each_mut(|key, tile| {
            tile.overlay.pick_base = base;
            nodes.push((base, key));
            base = base.wrapping_add(tile.features.count as u32);

            if volume && !tile.prism {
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
            let shift = anchor::shift(tile.origin, view);
            let lines = !pieces::squares_in_view(&tile.grid, view, heights, shift, 0.0, true).is_empty();
            let blocks = tile.block_ranges.iter().any(|r| r.1 > r.0)
                && !pieces::squares_in_view(&tile.grid, view, raised, shift, 0.0, true).is_empty();

            tile.shown = (fills, lines, blocks);
            if fills || lines || blocks {
                let pad = DVec2::splat(DRAPE_MARGIN);
                let max = tile.grid.min + DVec2::splat(tile.grid.size);

                tile.overlay.heights = tile.heights;
                tile.overlay.prepare_draped(
                    frame,
                    tile.origin,
                    (tile.grid.min - pad, max + pad),
                    drape.filter(|_| blocks),
                );
            }
        });
        self.pick_nodes = isard_graphic_engine::renderer::picking::Nodes(nodes);
    }

    /// Whether sublayer `s` has fills to draw this frame
    #[must_use]
    pub fn has_fills(&self, s: usize) -> bool {
        self.tiles.values().any(|t| {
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
                for (_, handle, tile) in self.tiles.iter() {
                    list.push_spans(material, (handle, slot), self.line_spans(tile, s));
                }
            };

            match (at.kind, shown) {
                (_, None) => {}
                (Kind::Fill, Some(_)) => {
                    let material = Material::TileFills { volume: self.relief };

                    for (_, handle, tile) in self.tiles.iter().filter(|(_, _, t)| t.shown.0) {
                        list.push(material, (handle, own), &tile.fill_ranges(s, self.relief));
                    }
                }
                (Kind::Line, Some(translucent)) => lines(&mut list, Material::TileLines { translucent }, own),
                (Kind::Circle, Some(_)) => {
                    for (_, handle, tile) in self.tiles.iter() {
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

                    for (_, handle, tile) in self.tiles.iter() {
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

            for (key, _, tile) in self.tiles.iter() {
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

    /// What tells the features of tile `key` apart for the picking (`TileFeatures`), once installed
    pub fn set_tile_features(&mut self, key: u32, features: isard_layers::vector_tiles::pick::TileFeatures) {
        if let Some(tile) = self.tiles.get_mut(key) {
            tile.features_read = Some(features);
        }
    }

    /// The bytes of source tile `source` (its level, column and row) kept by one of its tiles, drawn or parked: its
    /// tiles past the source's deepest level share them
    #[must_use]
    pub fn source_tile(&self, source: [u32; 3]) -> Option<std::sync::Arc<[u8]>> {
        self.tiles
            .values()
            .chain(self.parked.values().map(|(tile, _)| tile))
            .filter_map(|tile| tile.features_read.as_ref())
            .find(|read| read.source_tile == source)
            .map(|read| read.source.clone())
    }

    /// Feature `index` of tile `key` (drawn, or parked since it was picked): its sublayer, its source layer and its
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
        let tile = self
            .tiles
            .iter()
            .find(|(k, _, _)| *k == key)
            .map(|(_, _, tile)| tile)
            .or_else(|| self.parked.get(&key).map(|(tile, _)| tile));
        let Some(tile) = tile else {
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

    /// Adds or replaces the tile `key` ready for the GPU (`ready`, checked: buffers of whole vertices and pieces,
    /// ranges clamped to them), `fills` its polygons (with their prisms built later if needed)
    ///
    /// # Errors
    ///
    /// When its features or lines need a table past the GPU's largest texture, or its vertices, pieces or blocks are
    /// cut short
    pub fn install(
        &mut self,
        gpu: &dyn Gpu,
        key: u32,
        ready: &ReadyTile,
        (fills, feature_sublayer): (&TileFills, &[u16]),
    ) -> Result<(), String> {
        if !ready.vertices.len().is_multiple_of(size_of::<shapes::Vertex>())
            || !ready.pieces.len().is_multiple_of(size_of::<TilePiece>())
            || !ready.blocks.len().is_multiple_of(size_of::<extrusion::Block>())
        {
            return Err("vector tiles: vertices, pieces or blocks cut short".into());
        }

        let index_count = ready.indices.len() as u32;
        let piece_count = (ready.pieces.len() / size_of::<TilePiece>()) as u32;
        let block_count = ready.block_indices.len() as u32;
        let features = Features::new(gpu, feature_sublayer.len(), LAYOUT)?;
        let line_table = gpu.table(TableFormat::Rg32Float, ready.line_table.len() / 2)?;

        gpu.write_table(&line_table, bytemuck::cast_slice(ready.line_table));
        let block_ranges = ready
            .block_ranges
            .iter()
            .map(|&r| clamp_range(r, block_count))
            .collect();
        // A large tile's blocks (a pitched view's far tiles of a city: 10 MB and more) at once, mapped at creation: a
        // copy into memory of their own. Written into the queue (`write_buffer`), even a part a frame, they filled the
        // page's transfer buffer and held it until the GPU process caught up
        let blocks = gpu.buffer(BufferUse::Vertices, ready.blocks);
        let polygon_count = fills.polygons.polygon_start.len().saturating_sub(1);
        let (min, max) = (ready.min, ready.max);
        let overlay = Overlay::new(gpu);
        let mut tile = Tile {
            features,
            feature_ranges: feature_ranges(feature_sublayer),
            origin: (min + max) / 2.0,
            grid: tile_grid(min, max),
            overlay,
            fill_vertices: gpu.buffer(BufferUse::Vertices, &[]),
            fill_indices: gpu.buffer(BufferUse::Indices, &[]),
            polygons: OwnedPolygons::new(&fills.polygons),
            polygon_feature: fills.feature.to_vec(),
            picks: isard_graphic_engine::scene::shapes::picks_of(&fills.polygons, fills.feature),
            fill_parts: vector_tiles::parts(fills.start, polygon_count),
            fill_ranges: ready
                .fill_ranges
                .iter()
                .map(|&[top, rest]| [clamp_range(top, index_count), clamp_range(rest, index_count)])
                .collect(),
            prism: ready.prism,
            // Read back to be sorted by their parts over the relief (`sort`)
            pieces: gpu.buffer(BufferUse::Instances, ready.pieces),
            line_table,
            line_ranges: ready.line_ranges.iter().map(|&r| clamp_range(r, piece_count)).collect(),
            blocks,
            block_indices: gpu.buffer(BufferUse::Indices, bytemuck::cast_slice(ready.block_indices)),
            block_ranges,
            points: gpu.buffer(BufferUse::Vertices, &[]),
            circle_ranges: Vec::new(),
            raised: self.raised(),
            ground: None,
            heights: (0.0, 0.0),
            shown: (false, false, false),
            relief_fills: Vec::new(),
            sorted: None,
            serial: tile::next_serial(),
            features_read: None,
        };

        tile.upload_fills(gpu, ready.vertices, ready.indices);
        self.parked.remove(&key);
        self.tiles.insert(key, tile);

        Ok(())
    }

    /// The points of tile `key` (Mercator, interleaved), each with its feature, `start` the first of each sublayer
    /// (and the end): the circle sublayers draw theirs. A tile of points alone takes their extent as its own
    pub fn set_points(&mut self, gpu: &dyn Gpu, key: u32, (points, feature, start): (&[f64], &[u32], &[u32])) {
        let Some(tile) = self.tiles.get_mut(key) else {
            return;
        };
        let mercator = isard_graphic_engine::scene::points(points);
        let count = mercator.len().min(feature.len());

        // No fill nor line: its extent is nowhere yet
        if tile.grid.size <= EMPTY_SIZE
            && let Some((min, max)) = isard_graphic_engine::scene::bounds(&mercator[..count])
        {
            tile.origin = (min + max) / 2.0;
            tile.grid = tile_grid(min, max);
            tile.overlay.invalidate();
        }

        let origin = tile.origin;
        let data: Vec<Point> = mercator[..count]
            .iter()
            .zip(feature)
            .map(|(p, &feature)| Point::new(*p - origin, feature))
            .collect();

        tile.circle_ranges = start
            .windows(2)
            .map(|w| clamp_range((w[0], w[1]), count as u32))
            .collect();
        tile.points = gpu.buffer(BufferUse::Vertices, bytemuck::cast_slice(&data));
    }

    /// Lets go of tile `key` (nothing if there is none); `keep`: kept on the GPU, not drawn (`parked`, from `frame`),
    /// until `restore` shows it again or the map's memory budget unloads it
    pub fn remove(&mut self, key: u32, keep: bool, frame: u64) {
        let tile = self.tiles.remove(key);

        self.parked.remove(&key);
        if let (Some(tile), true) = (tile, keep) {
            self.parked.insert(key, (tile, frame));
        }
    }

    /// Shows again tile `key`, kept by `remove`: false if it is not kept (never, or unloaded since)
    pub fn restore(&mut self, key: u32) -> bool {
        let Some((tile, _)) = self.parked.remove(&key) else {
            return false;
        };

        self.tiles.insert(key, tile);

        true
    }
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

        let tile = self.tiles.get(draw.mesh)?;

        match draw.material {
            Material::Blocks { .. } => Some(Mesh {
                vertices: Some(&tile.blocks),
                indices: Some(&tile.block_indices),
                instances: None,
                more: None,
                short: false,
            }),
            Material::TileFills { .. } => Some(Mesh {
                vertices: Some(&tile.fill_vertices),
                indices: Some(&tile.fill_indices),
                instances: None,
                more: None,
                short: false,
            }),
            Material::TileLines { .. } | Material::TileGlow => Some(Mesh {
                vertices: Some(&tile.pieces),
                indices: None,
                instances: None,
                more: None,
                short: false,
            }),
            Material::TileCircles => Some(Mesh {
                vertices: Some(&tile.points),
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

        let tile = self.tiles.get(draw.mesh)?;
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
}
