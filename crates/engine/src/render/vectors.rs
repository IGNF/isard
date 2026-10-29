//! Vector tiles drawn as geometry: the fills, lines and buildings of a vector style's tiles, tessellated and drawn on
//! the globe and the relief as the fill, line and extrusion layers draw theirs, sharp at any zoom and pitch, restyled
//! without building the tiles again, picked by feature.
//!
//! One layer holds the style layers drawn (its sublayers: fill, line or extrusion, their zoom range, visibility and
//! dashes) and the tiles (batches by key), each with the geometry of every sublayer, one after the other, and one
//! feature table: a feature is a feature of the tile in one style layer (its color, and its width or its height and
//! base height, given by the page as for an extrusion layer). The programs are shared by every tile. A frame draws
//! sublayer after sublayer, each over every tile in view, so that the style's order holds across the tiles: the
//! stencil of a translucent line or of a fill in relief (a shadow volume, see `features::fills`) spans the whole
//! sublayer.
//!
//! The page clips the geometry to its tile: the tiles meet at their edges without overlapping. Lines and buildings are
//! picked on the GPU, fills on the CPU (the ground position under the cursor tested against the polygons), the
//! features of the tiles numbered one after the other in key order.
//!
//! A tile and its prisms are in `tile`, the programs in `programs`, the drawing of a sublayer in `draw`, the
//! JavaScript API in `bindings`.

use crate::layer::{Frame, Layer};
use crate::render::drape::{DRAPE_MARGIN, Drape};
use crate::render::extrusions::{self, BlockProgram};
use crate::render::features::circles::{self};
use crate::render::features::fills::{self};
use crate::render::features::{Features, Layout, index_texture};
use crate::render::gl::{self, DepthState, Objects, bytes};
use crate::render::overlay::{self, PIECE_ATTRIBUTES};
use geo::mesh::pieces::{self, Grid};
use geo::mesh::shapes::{self, OwnedPolygons};
use geo::mesh::vector_tiles::{self, TileFills, TileLines, TilePiece};
use glam::DVec2;
use glow::HasContext;
use std::collections::BTreeMap;

mod bindings;
mod draw;
mod programs;
mod tile;

pub use geo::mesh::vector_layer::{Kind, Sublayer};
use geo::mesh::vector_layer::{clamp_range, prism_heights};
use programs::{CircleProgram, FillProgram, LineProgram, Programs};
use tile::{PendingBlocks, Tile};

/// The bytes of a large tile's blocks uploaded at a time, a part at install then as many a frame as the page's share of
/// it lets (`VectorLayer::upload`)
const BLOCK_PART: usize = 1 << 21;

/// A tile ready for the GPU, as `install` takes it: from `vector_tiles::tessellate` (the geometry given alone) or from
/// the basemap workers (the tessellation module), its vertices and pieces as the bytes the buffers take
pub struct ReadyTile<'a> {
    /// Fill vertices (`shapes::Vertex`), as bytes
    pub vertices: &'a [u8],
    /// Fill triangles
    pub indices: &'a [u32],
    /// Per sublayer: its top cap, then the rest of its prism (indices: first, end)
    pub fill_ranges: Vec<[(u32, u32); 2]>,
    /// Whether the prisms were built
    pub prism: bool,
    /// Line pieces with their bends (`vector_tiles::TilePiece`), as bytes
    pub pieces: &'a [u8],
    /// Feature and length of each line
    pub line_table: &'a [f32],
    /// Per sublayer: its pieces (first, end)
    pub line_ranges: Vec<(u32, u32)>,
    /// Blocks of the raised sublayers (`shapes::Block`), as bytes
    pub blocks: &'a [u8],
    /// Their triangles
    pub block_indices: &'a [u32],
    /// Per sublayer: its blocks' triangles (first, end)
    pub block_ranges: Vec<(u32, u32)>,
    /// Lower corner of the tile's points
    pub min: DVec2,
    /// Upper corner
    pub max: DVec2,
}

/// Uploads `data` into `buffer` and enables the first `count` attributes of `vao` as attributes of each instance
/// (their pointers set at each draw, `gl::draw_instances`)
fn per_instance(gl: &glow::Context, (vao, buffer): (glow::VertexArray, glow::Buffer), data: &[u8], count: usize) {
    // SAFETY: state and upload of objects owned by the caller, on the live context
    unsafe {
        gl.bind_vertex_array(Some(vao));
        gl.bind_buffer(glow::ARRAY_BUFFER, Some(buffer));
        gl.buffer_data_u8_slice(glow::ARRAY_BUFFER, data, glow::STATIC_DRAW);
        for location in 0..count as u32 {
            gl.enable_vertex_attrib_array(location);
            gl.vertex_attrib_divisor(location, 1);
        }
        gl.bind_vertex_array(None);
    }
}

/// Bytes per line piece (`vector_tiles::TilePiece`)
const TILE_PIECE_STRIDE: i32 = 36;
/// The attributes of a line piece: a piece's (`overlay::PIECE_ATTRIBUTES`), then its bends
const TILE_PIECE_ATTRIBUTES: [gl::Attribute; 4] = [
    PIECE_ATTRIBUTES[0],
    PIECE_ATTRIBUTES[1],
    PIECE_ATTRIBUTES[2],
    (3, 2, true, 28),
];
const _: () = assert!(TILE_PIECE_STRIDE as usize == size_of::<TilePiece>());

/// The light of the streets at night (warm, as sodium and LED lamps mixed), and how far it spreads past a line's width
/// (CSS pixels)
const STREET_LIGHT: [f32; 3] = [1.0, 0.72, 0.38];
const STREET_GLOW_PX: f64 = 10.0;

/// The features' styles of every tile: a color, a line's width and offset or a block's height and base height, the zoom
/// range it shows over (its filter evaluated at each zoom), then the color at the last zoom of the tile's range (the
/// colors follow the camera's zoom)
const LAYOUT: Layout = Layout::VECTOR;

/// A layer of vector tiles drawn as geometry: its sublayers (the style layers), its tiles (by key), the three programs
/// they share
pub struct VectorLayer {
    fill: FillProgram,
    line: LineProgram,
    block: BlockProgram,
    windows: BlockProgram,
    circle: CircleProgram,
    sublayers: Vec<Sublayer>,
    tiles: BTreeMap<u32, Tile>,
    /// The bearing of the last frame drawn (degrees): the picking on the CPU undoes the translations on the screen
    bearing: f64,
    /// Its buildings' walls show their windows (`setFacades`)
    pub facades: bool,
}

impl VectorLayer {
    /// An empty layer: no sublayer until `set_sublayers`, no tile until `set_tile`
    pub fn new(gl: &glow::Context) -> Result<Self, String> {
        let Programs {
            fill,
            line,
            block,
            windows,
            circle,
        } = Programs::new(gl)?;

        Ok(Self {
            fill,
            line,
            block,
            windows,
            circle,
            sublayers: Vec::new(),
            tiles: BTreeMap::new(),
            bearing: 0.0,
            facades: false,
        })
    }

    /// The style layers drawn, in order
    pub fn set_sublayers(&mut self, sublayers: Vec<Sublayer>) {
        self.sublayers = sublayers;
    }

    /// The points of tile `key` (Mercator, interleaved), each with its feature, `start` the first of each sublayer
    /// (and the end): the circle sublayers draw theirs. A tile of points alone takes their extent as its own
    pub fn set_points(&mut self, gl: &glow::Context, key: u32, points: &[f64], feature: &[u32], start: &[u32]) {
        let Some(tile) = self.tiles.get_mut(&key) else {
            return;
        };
        let merc = vector_tiles::points(points);
        let count = merc.len().min(feature.len());

        // No fill nor line: its extent is nowhere yet
        if tile.grid.size <= 1e-9
            && let Some((min, max)) = vector_tiles::bounds(&merc[..count])
        {
            let size = (max - min).max_element();

            tile.origin = (min + max) / 2.0;
            tile.grid = Grid {
                min,
                size: if size > 0.0 { size } else { 1e-9 },
                cols: 1,
                rows: 1,
            };
        }

        let origin = tile.origin;
        let data: Vec<circles::Point> = merc[..count]
            .iter()
            .zip(feature)
            .map(|(p, &feature)| circles::Point::new(*p - origin, feature))
            .collect();

        tile.circle_ranges = start
            .windows(2)
            .map(|w| {
                let first = w[0].min(count as u32);

                (first, w[1].min(count as u32).max(first))
            })
            .collect();
        // SAFETY: an upload into a buffer owned by the tile, on the live context
        unsafe {
            gl.bind_buffer(glow::ARRAY_BUFFER, Some(tile.circle_buffer));
            gl.buffer_data_u8_slice(glow::ARRAY_BUFFER, bytes(&data), glow::STATIC_DRAW);
            gl.bind_buffer(glow::ARRAY_BUFFER, None);
        }
    }

    /// Per sublayer, whether it is raised (its polygons extruded into blocks)
    pub fn raised(&self) -> Vec<u8> {
        self.sublayers
            .iter()
            .map(|s| u8::from(s.kind == Kind::Extrusion))
            .collect()
    }

    /// Adds or replaces the tile `key` from its geometry alone, its features' sublayers (black until styled): made
    /// ready for the GPU here (`vector_tiles::tessellate`, flat: the prisms come with the first frame in relief)
    pub fn set_tile(
        &mut self,
        gl: &glow::Context,
        key: u32,
        fills: &TileFills,
        lines: &TileLines,
        feature_sublayer: &[u16],
    ) -> Result<(), String> {
        let mesh = vector_tiles::tessellate(fills, lines, false);
        let ready = ReadyTile {
            vertices: bytes(&mesh.vertices),
            indices: &mesh.indices,
            fill_ranges: mesh.fill_ranges.clone(),
            prism: mesh.prism,
            pieces: bytes(&mesh.pieces),
            line_table: &mesh.line_table,
            line_ranges: mesh.line_ranges.clone(),
            blocks: bytes(&mesh.blocks),
            block_indices: &mesh.block_indices,
            block_ranges: mesh.block_ranges.clone(),
            min: mesh.min,
            max: mesh.max,
        };

        self.install(gl, key, &ready, fills, feature_sublayer)
    }

    /// Adds or replaces the tile `key` ready for the GPU (`ready`, checked: buffers of whole vertices and pieces,
    /// ranges clamped to them), `fills` its polygons (picked on the CPU, with their prisms built later if needed)
    ///
    /// # Errors
    ///
    /// When `ready` holds partial vertices or pieces, or a WebGL object cannot be created
    pub fn install(
        &mut self,
        gl: &glow::Context,
        key: u32,
        ready: &ReadyTile,
        fills: &TileFills,
        feature_sublayer: &[u16],
    ) -> Result<(), String> {
        let feature_count = feature_sublayer.len();

        if !ready.vertices.len().is_multiple_of(size_of::<shapes::Vertex>())
            || !ready.pieces.len().is_multiple_of(size_of::<TilePiece>())
            || !ready.blocks.len().is_multiple_of(size_of::<shapes::Block>())
        {
            return Err("vector tiles: vertices, pieces or blocks cut short".into());
        }

        let others: usize = self
            .tiles
            .iter()
            .filter(|(k, _)| **k != key)
            .map(|(_, t)| t.features.count)
            .sum();

        overlay::pick_ids_fit(others + feature_count, "vector tiles");

        let index_count = ready.indices.len() as u32;
        let piece_count = (ready.pieces.len() / size_of::<TilePiece>()) as u32;
        let clamp = clamp_range;
        let fill_ranges = ready
            .fill_ranges
            .iter()
            .map(|&[top, rest]| [clamp(top, index_count), clamp(rest, index_count)])
            .collect();
        let line_ranges = ready.line_ranges.iter().map(|&r| clamp(r, piece_count)).collect();
        let block_count = ready.block_indices.len() as u32;
        let block_ranges = ready.block_ranges.iter().map(|&r| clamp(r, block_count)).collect();
        let (min, max) = (ready.min, ready.max);

        // Everything created is deleted again if a step fails
        let mut objects = Objects::new(gl);
        let fill_vao = objects.vertex_array()?;
        let fill_vertices = objects.buffer()?;
        let fill_indices = objects.buffer()?;
        let line_vao = objects.vertex_array()?;
        let line_buffer = objects.buffer()?;
        let line_table = objects.adopt_texture(index_texture(gl, ready.line_table)?);
        let block_vao = objects.vertex_array()?;
        let block_vertices = objects.buffer()?;
        let block_indices = objects.buffer()?;
        let circle_vao = objects.vertex_array()?;
        let circle_buffer = objects.buffer()?;
        let features = Features::new(gl, feature_count, LAYOUT)?;

        objects.keep();

        // SAFETY: state setup and uploads of objects just created on the live context
        unsafe {
            gl.bind_vertex_array(Some(fill_vao));
            gl.bind_buffer(glow::ARRAY_BUFFER, Some(fill_vertices));
            fills::shape_attributes(gl, size_of::<shapes::Vertex>() as i32);
            gl.bind_buffer(glow::ELEMENT_ARRAY_BUFFER, Some(fill_indices));
        }
        per_instance(gl, (line_vao, line_buffer), ready.pieces, TILE_PIECE_ATTRIBUTES.len());
        // Its points come after (`set_points`)
        per_instance(gl, (circle_vao, circle_buffer), &[], circles::ATTRIBUTES.len());
        let (block_ranges, pending) =
            upload_first_blocks(gl, block_vao, (block_vertices, block_indices), ready, block_ranges);

        let polygon_count = fills.polygons.polygon_start.len().saturating_sub(1);
        let size = (max - min).max_element();
        let tile = Tile {
            features,
            feature_ranges: geo::mesh::vector_layer::feature_ranges(feature_sublayer),
            origin: (min + max) / 2.0,
            grid: Grid {
                min,
                size: if size > 0.0 { size } else { 1e-9 },
                cols: 1,
                rows: 1,
            },
            fill_vao,
            fill_vertices,
            fill_indices,
            polygons: OwnedPolygons::new(&fills.polygons),
            polygon_feature: fills.feature.to_vec(),
            fill_parts: vector_tiles::parts(fills.start, polygon_count),
            fill_ranges,
            picks: fills::picks_of(&fills.polygons, fills.feature),
            prism: ready.prism,
            line_vao,
            line_buffer,
            line_table,
            line_ranges,
            circle_vao,
            circle_buffer,
            circle_ranges: Vec::new(),
            block_vao,
            block_vertices,
            block_indices,
            block_ranges,
            pending,
            raised: self.raised(),
            drape: Drape::new(),
            ground: None,
            heights: (0.0, 0.0),
            shown: (false, false, false),
        };

        tile.upload_fills(gl, ready.vertices, ready.indices);
        if let Some(old) = self.tiles.insert(key, tile) {
            old.delete(gl);
        }

        Ok(())
    }

    /// Uploads `BLOCK_PART` more bytes of tile `key`'s blocks; its blocks drawn once they are all there. Whether some
    /// are left
    pub fn upload(&mut self, gl: &glow::Context, key: u32) -> bool {
        let Some(tile) = self.tiles.get_mut(&key) else {
            return false;
        };
        let Some(pending) = tile.pending.as_mut() else {
            return false;
        };
        let end = (pending.done + BLOCK_PART).min(pending.bytes.len());

        // SAFETY: an upload into a buffer owned by the tile, made as long as its bytes
        unsafe {
            gl.bind_buffer(glow::ARRAY_BUFFER, Some(tile.block_vertices));
            gl.buffer_sub_data_u8_slice(
                glow::ARRAY_BUFFER,
                pending.done as i32,
                &pending.bytes[pending.done..end],
            );
            gl.bind_buffer(glow::ARRAY_BUFFER, None);
        }
        pending.done = end;
        if end < pending.bytes.len() {
            return true;
        }
        if let Some(done) = tile.pending.take() {
            tile.block_ranges = done.ranges;
        }

        false
    }

    /// Removes the tile `key` and deletes its GL objects (nothing if there is none)
    pub fn remove_tile(&mut self, gl: &glow::Context, key: u32) {
        if let Some(old) = self.tiles.remove(&key) {
            old.delete(gl);
        }
    }

    /// The feature textures of one tile, or of all
    pub fn features(&mut self, key: Option<u32>) -> Vec<&mut Features> {
        match key {
            Some(key) => self.tiles.get_mut(&key).map(|t| &mut t.features).into_iter().collect(),
            None => self.tiles.values_mut().map(|t| &mut t.features).collect(),
        }
    }

    /// Works out which tiles are in view (their fills, their lines), builds the prisms on the first frame in relief,
    /// updates the drapes of the lines
    fn prepare(&mut self, frame: &Frame) {
        let (view, relief) = (frame.view, frame.relief);
        let volume = relief.is_some();
        let whole = relief.map_or((0.0, 0.0), |(_, e)| {
            let e = f64::from(e.max(1.0));
            let (bottom, top) = fills::prism_range(&view.body);

            (bottom * e, top * e)
        });
        let heights = overlay::heights(view, relief);
        // The blocks stand on the relief, up to `MAX_HEIGHT` above it
        let raised = (
            heights.0,
            heights.1 + extrusions::MAX_HEIGHT * view.vertical * f64::from(relief.map_or(1.0, |(_, e)| e)),
        );

        for tile in self.tiles.values_mut() {
            if volume && !tile.prism {
                tile.build_prisms(frame.gl);
            }
            // The prisms reach from the ground's lowest to its highest over the tile, read again when the relief
            // loads more
            tile.heights = relief.map_or((0.0, 0.0), |(source, e)| {
                let generation = source.generation();
                let min = tile.grid.min;
                let ground = match tile.ground {
                    Some((g, ground)) if g == generation => ground,
                    _ => {
                        let ground = source.height_range(min, min + DVec2::splat(tile.grid.size));

                        tile.ground = Some((generation, ground));

                        ground
                    }
                };

                prism_heights(ground, e, tile.grid.size, view.body.radius, whole)
            });

            // The fills are drawn where they are (on no other copy of the world), the lines on the nearest copy
            let prism = (tile.heights.0 * view.vertical, tile.heights.1 * view.vertical);
            let fills = !pieces::squares_in_view(&tile.grid, view, prism, 0.0, 0.0, !volume).is_empty();
            let shift = overlay::shift(tile.origin, view);
            let lines = !pieces::squares_in_view(&tile.grid, view, heights, shift, 0.0, true).is_empty();
            let blocks = tile.block_ranges.iter().any(|r| r.1 > r.0)
                && !pieces::squares_in_view(&tile.grid, view, raised, shift, 0.0, true).is_empty();

            tile.shown = (fills, lines, blocks);
            if let Some((source, _)) = relief
                && (lines || blocks)
            {
                let pad = DVec2::splat(DRAPE_MARGIN);
                let max = tile.grid.min + DVec2::splat(tile.grid.size);

                tile.drape.update(frame.gl, tile.grid.min - pad, max + pad, source);
            }
        }
    }
}

impl Layer for VectorLayer {
    fn draw(&mut self, frame: &Frame) -> bool {
        let zoom = frame.camera.zoom;

        if self.tiles.is_empty() || !self.sublayers.iter().any(|s| s.style.shows(zoom)) {
            return false;
        }
        self.prepare(frame);
        self.bearing = frame.camera.bearing;

        let gl = frame.gl;

        for (s, sublayer) in self.sublayers.iter().enumerate() {
            if !sublayer.style.shows(zoom) {
                continue;
            }
            match sublayer.kind {
                Kind::Fill => {
                    self.draw_fills(frame, s, sublayer);
                    // Its outlines (`fill-outline-color`), as lines of the sublayer
                    let depth = DepthState::occluded(gl);

                    self.draw_lines(frame, s, sublayer, None, None);
                    drop(depth);
                }
                Kind::Line => {
                    let depth = DepthState::occluded(gl);

                    self.draw_lines(frame, s, sublayer, None, None);
                    drop(depth);
                }
                Kind::Extrusion => self.draw_raised(frame, s, &sublayer.style),
                Kind::Circle => {
                    let depth = DepthState::occluded(gl);

                    self.draw_circles(frame, s, sublayer, None);
                    drop(depth);
                }
            }
        }

        false
    }

    fn pickable(&self) -> bool {
        true
    }

    fn wants_ground_depth(&self, zoom: f64) -> bool {
        self.sublayers
            .iter()
            .any(|s| s.kind == Kind::Fill && s.patterned && s.style.shows(zoom))
    }

    fn draw_lights(&self, frame: &Frame, night: f32) {
        let zoom = frame.camera.zoom;
        let gl = frame.gl;

        gl::begin_lights(gl);
        for (s, sublayer) in self.sublayers.iter().enumerate() {
            if !sublayer.style.shows(zoom) {
                continue;
            }
            match sublayer.kind {
                Kind::Extrusion => {
                    let night_u = &self.windows.uniforms.night;

                    // SAFETY: uniforms of the windows' program (in use once `draw_blocks_with` has begun)
                    unsafe { gl.use_program(Some(self.windows.program)) };
                    // SAFETY: a uniform of the windows' program, in use
                    unsafe {
                        gl.uniform_1_f32(night_u.as_ref(), night);
                    }
                    gl::lights_on_drawn(gl);
                    self.draw_blocks_with(&self.windows, frame, s, &sublayer.style, None);
                    gl::lights_over(gl);
                }
                Kind::Line if sublayer.lit => {
                    let [r, g, b] = STREET_LIGHT;

                    self.draw_lines(frame, s, sublayer, None, Some([r, g, b, 0.55 * night]));
                }
                _ => {}
            }
        }
        gl::end_lights(gl);
    }

    fn draw_pick(&self, frame: &Frame, layer: u8) {
        let zoom = frame.camera.zoom;

        if !self.sublayers.iter().any(|s| s.style.shows(zoom)) {
            return;
        }

        for (s, sublayer) in self.sublayers.iter().enumerate() {
            if !sublayer.style.shows(zoom) {
                continue;
            }
            match sublayer.kind {
                Kind::Fill | Kind::Line => {
                    // Hidden by the hills as on screen (the picking pass drew the ground's depth)
                    let _depth = DepthState::occluded(frame.gl);

                    self.draw_lines(frame, s, sublayer, Some(layer), None);
                }
                Kind::Extrusion => {
                    // The blocks hide one another and what is drawn after them, as on screen
                    let _depth = DepthState::solid(frame.gl);

                    self.draw_blocks(frame, s, &sublayer.style, Some(layer));
                }
                Kind::Circle => {
                    let _depth = DepthState::occluded(frame.gl);

                    self.draw_circles(frame, s, sublayer, Some(layer));
                }
            }
        }
    }

    fn draw_depth(&self, frame: &Frame) {
        // The blocks' depth, for what is placed and picked over them (their colors are not written)
        let zoom = frame.camera.zoom;
        let _depth = DepthState::solid(frame.gl);

        for (s, sublayer) in self.sublayers.iter().enumerate() {
            if sublayer.kind == Kind::Extrusion && sublayer.style.shows(zoom) {
                self.draw_blocks(frame, s, &sublayer.style, Some(0));
            }
        }
    }

    fn picks_ground(&self) -> bool {
        !self.tiles.is_empty() && self.sublayers.iter().any(|s| s.kind == Kind::Fill)
    }

    fn pick_ground(&self, m: DVec2, zoom: f64) -> Option<u32> {
        // The highest sublayer first, the last polygon drawn in it on top
        for (s, sublayer) in self.sublayers.iter().enumerate().rev() {
            if sublayer.kind != Kind::Fill || !sublayer.style.shows(zoom) {
                continue;
            }

            let at = sublayer.untranslated(m, zoom, self.bearing);

            for (tile, first) in self.tiles_with_ids() {
                let Some(part) = tile.fill_parts.get(s) else {
                    continue;
                };
                let polygons = tile.polygons.as_polygons();
                let hit = tile.picks[part.clone()].iter().rev().find(|p| p.holds(&polygons, at));

                if let Some(p) = hit
                    && (p.feature as usize) < tile.features.count
                {
                    return Some(first.wrapping_add(p.feature));
                }
            }
        }

        None
    }

    fn delete(&mut self, gl: &glow::Context) {
        for tile in self.tiles.values() {
            tile.delete(gl);
        }
        // SAFETY: programs owned by this layer, not used afterwards
        unsafe {
            gl.delete_program(self.fill.program);
            gl.delete_program(self.line.overlay.program);
            gl.delete_program(self.circle.overlay.program);
            gl.delete_program(self.block.program);
            gl.delete_program(self.windows.program);
        }
    }
}

/// Uploads a tile's triangles and its blocks, a large tile's first part only (a pitched view's far tiles of a city:
/// 10 MB and more): uploaded at once, they held the page for tens of milliseconds and the GPU after. The ranges drawn
/// now (none until all the blocks are there), and what is left to upload (`VectorLayer::upload`)
fn upload_first_blocks(
    gl: &glow::Context,
    vao: glow::VertexArray,
    buffers: (glow::Buffer, glow::Buffer),
    ready: &ReadyTile,
    ranges: Vec<(u32, u32)>,
) -> (Vec<(u32, u32)>, Option<PendingBlocks>) {
    let first = ready.blocks.len().min(BLOCK_PART);

    extrusions::upload_block_parts(
        gl,
        vao,
        buffers,
        (&ready.blocks[..first], ready.blocks.len()),
        ready.block_indices,
    );
    if first == ready.blocks.len() {
        return (ranges, None);
    }

    let pending = PendingBlocks {
        bytes: ready.blocks.to_vec(),
        done: first,
        ranges,
    };

    (Vec::new(), Some(pending))
}
