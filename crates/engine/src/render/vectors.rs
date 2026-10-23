//! Vector tiles drawn as geometry: the fills, lines and buildings of a vector style's tiles, tessellated and drawn on
//! the globe and the relief as the fill, line and extrusion layers draw theirs, sharp at any zoom and pitch, restyled
//! without building the tiles again, picked by feature.
//!
//! One layer holds the style layers drawn (its sublayers: fill, line or extrusion, their zoom range, visibility and
//! dashes) and the tiles (batches by key), each with the geometry of every sublayer, one after the other, and one
//! feature table: a feature is a feature of the tile in one style layer (its color, and its width or its height and
//! base height, given by the page as for an extrusion layer). The three programs are shared by every tile. A frame draws sublayer after sublayer, each over every tile in view, so
//! that the style's order holds across the tiles: the stencil of a translucent line or of a fill in relief (a shadow
//! volume, see `features::fills`) spans the whole sublayer.
//!
//! The page clips the geometry to its tile: the tiles meet at their edges without overlapping. Lines and buildings are
//! picked on the GPU, fills on the CPU (the ground position under the cursor tested against the polygons), the features of the tiles
//! numbered one after the other in key order.

use crate::engine::Engine;
use crate::layer::{Frame, Layer};
use crate::render::drape::{self, Drape, DrapeUniforms};
use crate::render::extrusions;
use crate::render::features::fills::{self, Pick};
use crate::render::features::lines;
use crate::render::features::{self as features_mod, FeatureUniforms, Features, LayerStyle, Layout};
use crate::render::gl::{self, DepthState, Objects, Projection, bytes};
use crate::render::overlay::{
    self, ANCHOR, Anchor, LINE, LINE_DEPTH_BIAS, Overlay, PIECE_ATTRIBUTES, PIECE_STRIDE, RELIEF_SEGMENTS,
};
use geo::mesh::pieces::{self, Grid};
use geo::mesh::shapes::{self, OwnedPolygons, Polygons};
use geo::mesh::vector_tiles::{self, Polylines, TileFills, TileLines};
use glam::DVec2;
use glow::HasContext;
use std::collections::BTreeMap;
use std::ops::Range;
use wasm_bindgen::prelude::*;

/// What a sublayer draws
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// Polygons (a style's `fill` and `background` layers)
    Fill,
    /// Polylines (a style's `line` layers)
    Line,
    /// Polygons raised into blocks (a style's `fill-extrusion` layers): their height and base height are the features'
    Extrusion,
}

/// A style layer drawn: what it draws, its dashes (lines), its zoom range and visibility
#[derive(Clone, Copy, Debug)]
pub struct Sublayer {
    /// Fill, line or extrusion
    pub kind: Kind,
    /// Dash, gap, dash, gap (line widths); 0: solid
    pub dash: [f32; 4],
    /// The caps of its lines' ends: 0 butt, 1 round, 2 square
    pub cap: u8,
    /// Its lines glow at night (streets)
    pub lit: bool,
    /// Zoom range and visibility (the opacity is the features')
    pub style: LayerStyle,
}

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
    /// Line pieces (`pieces::Piece`), as bytes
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

/// A tile: its feature table, its fills (triangles of each sublayer, the prism's once in relief), its lines (pieces
/// of each sublayer), its blocks (triangles of each raised sublayer), their GL objects
struct Tile {
    features: Features,
    origin: DVec2,
    /// One square over the tile's extent: whether it is in view
    grid: Grid,
    fill_vao: glow::VertexArray,
    fill_vertices: glow::Buffer,
    fill_indices: glow::Buffer,
    polygons: OwnedPolygons,
    /// Feature of each polygon, and the polygons of each sublayer
    polygon_feature: Vec<u32>,
    fill_parts: Vec<Range<usize>>,
    /// Per sublayer: its top cap, then the rest of its prism (indices)
    fill_ranges: Vec<[(u32, u32); 2]>,
    picks: Vec<Pick>,
    prism: bool,
    line_vao: glow::VertexArray,
    line_buffer: glow::Buffer,
    line_table: glow::Texture,
    /// Per sublayer: its pieces
    line_ranges: Vec<(u32, u32)>,
    block_vao: glow::VertexArray,
    block_vertices: glow::Buffer,
    block_indices: glow::Buffer,
    /// Per sublayer: its blocks' triangles
    block_ranges: Vec<(u32, u32)>,
    /// Per sublayer: whether it is raised (its polygons are blocks, not fills)
    raised: Vec<u8>,
    drape: Drape,
    /// The ground's lowest and highest altitudes over the tile, and the relief's generation they were read at
    ground: Option<(u64, (f32, f32))>,
    /// Bottom and top of its prisms in relief (metres, exaggerated)
    heights: (f64, f64),
    /// In view in the last frame: its fills, its lines, its blocks
    shown: (bool, bool, bool),
}

impl Tile {
    fn delete(&self, gl: &glow::Context) {
        // SAFETY: objects owned by this tile, not used afterwards
        unsafe {
            gl.delete_vertex_array(self.fill_vao);
            gl.delete_buffer(self.fill_vertices);
            gl.delete_buffer(self.fill_indices);
            gl.delete_vertex_array(self.line_vao);
            gl.delete_buffer(self.line_buffer);
            gl.delete_texture(self.line_table);
            gl.delete_vertex_array(self.block_vao);
            gl.delete_buffer(self.block_vertices);
            gl.delete_buffer(self.block_indices);
        }
        self.features.delete(gl);
        self.drape.delete(gl);
    }

    /// Uploads the fills' vertices (as bytes) and triangles
    fn upload_fills(&self, gl: &glow::Context, vertices: &[u8], indices: &[u32]) {
        // SAFETY: uploads into buffers owned by this tile
        unsafe {
            gl.bind_vertex_array(Some(self.fill_vao));
            gl.bind_buffer(glow::ARRAY_BUFFER, Some(self.fill_vertices));
            gl.buffer_data_u8_slice(glow::ARRAY_BUFFER, vertices, glow::STATIC_DRAW);
            gl.bind_buffer(glow::ELEMENT_ARRAY_BUFFER, Some(self.fill_indices));
            gl.buffer_data_u8_slice(glow::ELEMENT_ARRAY_BUFFER, bytes(indices), glow::STATIC_DRAW);
            gl.bind_vertex_array(None);
        }
    }

    /// Triangulates the polygons again with their prisms (a tile made flat, drawn in relief) and uploads them
    fn build_prisms(&mut self, gl: &glow::Context) {
        let polygons = self.polygons.as_polygons();
        let (vertices, indices, ranges) =
            vector_tiles::fill_mesh(&polygons, &self.polygon_feature, &self.fill_parts, &self.raised, true);

        self.upload_fills(gl, bytes(&vertices), &indices);
        self.fill_ranges = ranges;
        self.prism = true;
    }

    /// The fill ranges of sublayer `s`: its top cap, and the rest of its prism in relief
    fn fill_ranges(&self, s: usize, volume: bool) -> [(u32, u32); 2] {
        self.fill_ranges
            .get(s)
            .map_or([(0, 0); 2], |&[top, rest]| [top, if volume { rest } else { (0, 0) }])
    }
}

/// Metres a margin of the prisms adds, below and above what they must hold
const PRISM_MARGIN: f64 = 10.0;
/// Grid cells across a tile of the ground (`gl::GRID`)
const GROUND_CELLS: f64 = crate::render::gl::GRID as f64;

/// How far a chord `length` metres long sags under a sphere of `radius`
fn sag(length: f64, radius: f64) -> f64 {
    length * length / (8.0 * radius)
}

/// Bottom and top of the prisms of a tile `size` across (Mercator) in relief (metres, exaggerated as the ground is):
/// the ground's lowest and highest altitudes over it (`ground`, before exaggeration), the bottom lowered by how far the
/// ground's chords sag under the globe (the ground drawn at most one level coarser than the tile: 16 cells across
/// twice its size) and by its skirts (5 % of a tile of its size), the top raised by how far the fills' own chords sag
/// (cut at `shapes::SQUARE`); never past the body's whole range (`whole`), which holds any ground. Tight prisms are
/// what keeps the shadow volumes cheap: their walls cover the screen in a tilted view
fn prism_heights(ground: (f32, f32), exaggeration: f32, size: f64, radius: f64, whole: (f64, f64)) -> (f64, f64) {
    let e = f64::from(exaggeration);
    let (lo, hi) = (f64::from(ground.0) * e, f64::from(ground.1) * e);
    let (lo, hi) = (lo.min(hi), lo.max(hi));
    // Metres across the tile at the equator: no less anywhere else
    let metres = size * std::f64::consts::TAU * radius;
    let ground_chord = 2.0 * metres / GROUND_CELLS * std::f64::consts::SQRT_2;
    let fill_chord = metres.min(shapes::SQUARE * std::f64::consts::TAU * radius) * std::f64::consts::SQRT_2;
    let bottom = lo - sag(ground_chord, radius) - 0.05 * metres - PRISM_MARGIN;
    let top = hi + sag(fill_chord, radius) + PRISM_MARGIN;

    (bottom.max(whole.0).min(lo), top.min(whole.1).max(hi))
}

/// Pairs of numbers read as `N` ranges (first, end) each: the ranges of each sublayer as the page sends them (`install`
/// clamps them to what they index)
fn ranges<const N: usize>(numbers: &[u32]) -> Vec<[(u32, u32); N]> {
    numbers
        .chunks_exact(2 * N)
        .map(|c| std::array::from_fn(|k| (c[2 * k], c[2 * k + 1])))
        .collect()
}

/// The fill program and its uniforms
struct FillProgram {
    program: glow::Program,
    uniforms: [Option<glow::UniformLocation>; 5],
    projection: Projection,
    features: FeatureUniforms,
}

/// The line program and its uniforms
struct LineProgram {
    overlay: Overlay,
    uniforms: [Option<glow::UniformLocation>; 9],
    features: FeatureUniforms,
}

/// The block program (an extrusion layer's, or its lit windows') and its uniforms
struct BlockProgram {
    program: glow::Program,
    uniforms: [Option<glow::UniformLocation>; 7],
    /// The windows': how dark the night is, pixels per metre
    night: [Option<glow::UniformLocation>; 2],
    anchor: Anchor,
    projection: Projection,
    drape: DrapeUniforms,
    features: FeatureUniforms,
}

impl BlockProgram {
    /// The program of `fragment` over the extrusion layer's vertex shader, and its uniforms
    fn new(objects: &mut Objects, gl: &glow::Context, layout: &str, fragment: &str) -> Result<Self, String> {
        let program = objects.program(
            &gl::vertex_shader(&[gl::PROJECT, drape::ALTITUDE, ANCHOR, layout, extrusions::VERTEX]),
            &gl::fragment_shader(&[fragment]),
        )?;
        let uniforms = gl::uniforms(gl, program, extrusions::UNIFORMS);

        gl::sampler_units(
            gl,
            program,
            &[
                (uniforms[2].as_ref(), extrusions::ANCHORS_UNIT),
                (uniforms[3].as_ref(), extrusions::NETWORK_UNIT),
            ],
        );

        Ok(Self {
            program,
            uniforms,
            night: gl::uniforms(gl, program, ["u_night", "u_vertical"]),
            anchor: Anchor::new(gl, program),
            projection: Projection::new(gl, program),
            drape: DrapeUniforms::new(gl, program),
            features: FeatureUniforms::new(gl, program),
        })
    }
}

/// The light of the streets at night (warm, as sodium and LED lamps mixed), and how far it spreads past a line's width
/// (CSS pixels)
const STREET_LIGHT: [f32; 3] = [1.0, 0.72, 0.38];
const STREET_GLOW_PX: f64 = 10.0;

/// The features' styles of every tile: a color, a line's width or a block's height and base height, then the color
/// at the last zoom of the tile's range (the colors follow the camera's zoom)
const LAYOUT: Layout = Layout::CIRCLE;

/// A layer of vector tiles drawn as geometry: its sublayers (the style layers), its tiles (by key), the three programs
/// they share
pub struct VectorLayer {
    fill: FillProgram,
    line: LineProgram,
    block: BlockProgram,
    windows: BlockProgram,
    sublayers: Vec<Sublayer>,
    tiles: BTreeMap<u32, Tile>,
}

impl VectorLayer {
    /// An empty layer: no sublayer until `set_sublayers`, no tile until `set_tile`
    pub fn new(gl: &glow::Context) -> Result<Self, String> {
        // Everything created is deleted again if a step fails
        let mut objects = Objects::new(gl);
        let layout = LAYOUT.glsl();
        let fill_program = objects.program(
            &gl::vertex_shader(&[gl::PROJECT, &layout, fills::VERTEX]),
            &gl::fragment_shader(&[fills::FRAGMENT]),
        )?;
        let overlay = Overlay::new(&mut objects, gl, &[LINE, &layout, lines::VERTEX], &[lines::FRAGMENT])?;
        let line_program = overlay.program;
        let block = BlockProgram::new(&mut objects, gl, &layout, extrusions::FRAGMENT)?;
        let windows = BlockProgram::new(&mut objects, gl, &layout, extrusions::WINDOWS)?;

        objects.keep();

        let line_uniforms = gl::uniforms(gl, line_program, lines::UNIFORMS);

        gl::sampler_units(gl, line_program, &[(line_uniforms[1].as_ref(), lines::LINES_UNIT)]);

        Ok(Self {
            fill: FillProgram {
                program: fill_program,
                uniforms: gl::uniforms(gl, fill_program, fills::UNIFORMS),
                projection: Projection::new(gl, fill_program),
                features: FeatureUniforms::new(gl, fill_program),
            },
            line: LineProgram {
                overlay,
                uniforms: line_uniforms,
                features: FeatureUniforms::new(gl, line_program),
            },
            block,
            windows,
            sublayers: Vec::new(),
            tiles: BTreeMap::new(),
        })
    }

    /// The style layers drawn, in order
    pub fn set_sublayers(&mut self, sublayers: Vec<Sublayer>) {
        self.sublayers = sublayers;
    }

    /// Per sublayer, whether it is raised (its polygons extruded into blocks)
    pub fn raised(&self) -> Vec<u8> {
        self.sublayers
            .iter()
            .map(|s| u8::from(s.kind == Kind::Extrusion))
            .collect()
    }

    /// Adds or replaces the tile `key` from its geometry alone, `feature_count` features (black until styled): made
    /// ready for the GPU here (`vector_tiles::tessellate`, flat: the prisms come with the first frame in relief)
    pub fn set_tile(
        &mut self,
        gl: &glow::Context,
        key: u32,
        fills: &TileFills,
        lines: &TileLines,
        feature_count: usize,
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

        self.install(gl, key, &ready, fills, feature_count)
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
        feature_count: usize,
    ) -> Result<(), String> {
        if !ready.vertices.len().is_multiple_of(size_of::<shapes::Vertex>())
            || !ready.pieces.len().is_multiple_of(size_of::<pieces::Piece>())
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
        let piece_count = (ready.pieces.len() / size_of::<pieces::Piece>()) as u32;
        let clamp = |(first, end): (u32, u32), len: u32| {
            let first = first.min(len);

            (first, end.min(len).max(first))
        };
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
        let line_table = objects.adopt_texture(features_mod::index_texture(gl, ready.line_table)?);
        let block_vao = objects.vertex_array()?;
        let block_vertices = objects.buffer()?;
        let block_indices = objects.buffer()?;
        let features = Features::new(gl, feature_count, LAYOUT)?;

        objects.keep();

        // SAFETY: state setup and uploads of objects just created on the live context
        unsafe {
            gl.bind_vertex_array(Some(fill_vao));
            gl.bind_buffer(glow::ARRAY_BUFFER, Some(fill_vertices));
            fills::shape_attributes(gl, size_of::<shapes::Vertex>() as i32);
            gl.bind_buffer(glow::ELEMENT_ARRAY_BUFFER, Some(fill_indices));
            gl.bind_vertex_array(Some(line_vao));
            gl.bind_buffer(glow::ARRAY_BUFFER, Some(line_buffer));
            gl.buffer_data_u8_slice(glow::ARRAY_BUFFER, ready.pieces, glow::STATIC_DRAW);
            for location in 0..3 {
                gl.enable_vertex_attrib_array(location);
                gl.vertex_attrib_divisor(location, 1);
            }
            gl.bind_vertex_array(None);
        }
        extrusions::upload_block_bytes(
            gl,
            block_vao,
            (block_vertices, block_indices),
            ready.blocks,
            ready.block_indices,
        );

        let polygon_count = fills.polygons.polygon_start.len().saturating_sub(1);
        let size = (max - min).max_element();
        let tile = Tile {
            features,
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
            block_vao,
            block_vertices,
            block_indices,
            block_ranges,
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
                let pad = DVec2::splat(1e-6);
                let max = tile.grid.min + DVec2::splat(tile.grid.size);

                tile.drape.update(frame.gl, tile.grid.min - pad, max + pad, source);
            }
        }
    }

    /// Draws the fills of sublayer `s` over every tile in view
    fn draw_fills(&self, frame: &Frame, s: usize, style: &LayerStyle) {
        let &Frame {
            gl,
            camera,
            view,
            pixel_ratio,
            relief,
            ..
        } = frame;
        let volume = relief.is_some();
        let fill = &self.fill;
        let [matrix, center_hi, center_lo, heights, volume_u] = &fill.uniforms;
        let ((xh, xl), (yh, yl)) = (overlay::split(camera.center.x), overlay::split(camera.center.y));

        let ranges = |t: &Tile| Some(t.fill_ranges(s, volume)).filter(|r| t.shown.0 && r[0].1 > r[0].0);

        if !self.tiles.values().any(|t| ranges(t).is_some()) {
            return;
        }
        // SAFETY: uniforms on the program in use
        unsafe {
            gl.use_program(Some(fill.program));
            gl.uniform_matrix_4_f32_slice(matrix.as_ref(), false, &gl::mat4(&view.view_proj));
            gl.uniform_2_f32(center_hi.as_ref(), xh, yh);
            gl.uniform_2_f32(center_lo.as_ref(), xl, yl);
            gl.uniform_1_i32(volume_u.as_ref(), i32::from(volume));
            fill.projection.set(gl, view);
            gl.disable(glow::CULL_FACE);
        }
        // The sublayer's style, once for all its tiles; each tile then gives its prisms' heights and binds its features'
        // textures
        Features::set_uniforms(gl, &fill.features, camera.zoom, pixel_ratio, style, None);
        fill.features.zoom_colors(gl, true);

        let draw = || {
            for (tile, ranges) in self.tiles.values().filter_map(|t| Some((t, ranges(t)?))) {
                tile.features.bind_textures(gl, false);
                // SAFETY: a uniform of the program in use, a vertex array owned by the tile
                unsafe {
                    gl.uniform_2_f32(heights.as_ref(), tile.heights.0 as f32, tile.heights.1 as f32);
                    gl.bind_vertex_array(Some(tile.fill_vao));
                }
                fills::draw_ranges(gl, &[&ranges]);
            }
        };

        if volume {
            fills::draw_volume(gl, draw);
        } else {
            draw();
        }
        // SAFETY: state set back on the live context
        unsafe {
            gl.bind_vertex_array(None);
            gl.enable(glow::CULL_FACE);
        }
    }

    /// Draws the lines of sublayer `s` over every tile in view; `pick`: the picking pass, with this layer number;
    /// `glow`: as light at night, this color and strength, wider than the lines (the caller adds it to the frame)
    fn draw_lines(&self, frame: &Frame, s: usize, sublayer: &Sublayer, pick: Option<u8>, glow: Option<[f32; 4]>) {
        let &Frame {
            gl,
            camera,
            pixel_ratio,
            relief,
            ..
        } = frame;
        let line = &self.line;
        let [segments, _, dash, layer, pick_u, slop, pick_base, cap, glow_u] = &line.uniforms;
        let parts = if relief.is_some() { RELIEF_SEGMENTS } else { 1 };
        let ranges = |t: &Tile| t.line_ranges.get(s).copied().filter(|r| r.1 > r.0);

        if !self.tiles.values().any(|t| t.shown.1 && ranges(t).is_some()) {
            return;
        }

        // Translucent: each pixel blended once, across the tiles (the joins overlap, and the lines cut at a tile's
        // edge meet there)
        let translucent = pick.is_none()
            && glow.is_none()
            && (sublayer.style.translucent() || self.tiles.values().any(|t| t.features.colors_translucent()));

        // SAFETY: state changes on the live context, set back below
        unsafe {
            if translucent {
                gl.clear_stencil(0);
                gl.clear(glow::STENCIL_BUFFER_BIT);
                gl.enable(glow::STENCIL_TEST);
                gl.stencil_func(glow::EQUAL, 0, 0xff);
                gl.stencil_op(glow::KEEP, glow::KEEP, glow::INCR);
            }
        }

        // The view and the sublayer's style, once for all its tiles; each tile then gives its origin, drape, first
        // picking id and textures
        line.overlay.begin_view(frame, LINE_DEPTH_BIAS);
        // SAFETY: uniforms on the program in use (`begin_view`)
        unsafe {
            gl.uniform_1_i32(segments.as_ref(), parts);
            gl.uniform_4_f32_slice(dash.as_ref(), &sublayer.dash);
            gl.uniform_1_i32(cap.as_ref(), i32::from(sublayer.cap.min(2)));
            gl.uniform_1_f32(layer.as_ref(), f32::from(pick.unwrap_or(0)));
            gl.uniform_1_i32(pick_u.as_ref(), i32::from(pick.is_some()));
            let extra = if glow.is_some() {
                (STREET_GLOW_PX * pixel_ratio) as f32
            } else if pick.is_some() {
                lines::PICK_SLOP
            } else {
                0.0
            };

            gl.uniform_1_f32(slop.as_ref(), extra);
            gl.uniform_4_f32_slice(glow_u.as_ref(), &glow.unwrap_or([0.0; 4]));
        }
        Features::set_uniforms(gl, &line.features, camera.zoom, pixel_ratio, &sublayer.style, None);
        line.features.zoom_colors(gl, true);

        let mut base = 0u32;

        for tile in self.tiles.values() {
            let first = base;

            // Tiles out of view are skipped (their features still count for the picking ids)
            base = base.wrapping_add(tile.features.count as u32);

            let Some(range) = ranges(tile).filter(|_| tile.shown.1) else {
                continue;
            };

            line.overlay.begin_batch(frame, tile.origin, &tile.drape);

            // SAFETY: draw with objects owned by this layer and its tile
            unsafe {
                gl.uniform_1_u32(pick_base.as_ref(), first);
                gl.active_texture(glow::TEXTURE0 + lines::LINES_UNIT);
                gl.bind_texture(glow::TEXTURE_2D, Some(tile.line_table));
                // Leaves the first unit active
                tile.features.bind_textures(gl, false);
                gl.bind_vertex_array(Some(tile.line_vao));
                gl.bind_buffer(glow::ARRAY_BUFFER, Some(tile.line_buffer));
                gl::draw_instances(gl, &PIECE_ATTRIBUTES, PIECE_STRIDE, 2 * (parts + 1), &[range]);
            }
        }
        // SAFETY: state set back on the live context
        unsafe {
            gl.bind_vertex_array(None);
            gl.disable(glow::STENCIL_TEST);
        }
    }
}

impl VectorLayer {
    /// Draws the blocks of sublayer `s` over every tile in view (depth tested and written); `pick`: the picking pass,
    /// with this layer number
    fn draw_blocks(&self, frame: &Frame, s: usize, style: &LayerStyle, pick: Option<u8>) {
        self.draw_blocks_with(&self.block, frame, s, style, pick);
    }

    /// Draws the blocks of sublayer `s` with `block` (the blocks' program, or their windows')
    fn draw_blocks_with(&self, block: &BlockProgram, frame: &Frame, s: usize, style: &LayerStyle, pick: Option<u8>) {
        let &Frame {
            gl,
            camera,
            view,
            pixel_ratio,
            relief,
            ..
        } = frame;
        let [pick_base, linked, _, _, linked_max, layer, pick_u] = &block.uniforms;
        let viewport = (camera.width * pixel_ratio, camera.height * pixel_ratio);

        // SAFETY: uniforms on the program in use
        unsafe {
            gl.use_program(Some(block.program));
            block.anchor.set_view(gl, view, viewport, false, 0.0);
            gl.uniform_1_f32(layer.as_ref(), f32::from(pick.unwrap_or(0)));
            gl.uniform_1_i32(pick_u.as_ref(), i32::from(pick.is_some()));
            gl.uniform_1_i32(linked.as_ref(), 0);
            gl.uniform_1_f32(linked_max.as_ref(), 0.0);
            block.projection.set(gl, view);
        }
        Features::set_uniforms(gl, &block.features, camera.zoom, pixel_ratio, style, None);
        block.features.zoom_colors(gl, true);

        let mut base = 0u32;

        for tile in self.tiles.values() {
            let first = base;

            // Tiles out of view are skipped (their features still count for the picking ids)
            base = base.wrapping_add(tile.features.count as u32);

            let Some((start, end)) = tile.block_ranges.get(s).copied().filter(|r| tile.shown.2 && r.1 > r.0) else {
                continue;
            };

            block.anchor.set_origin(gl, view, tile.origin);
            tile.drape.bind(gl, &block.drape, relief);
            // Leaves the first unit active: the values and the ramp bound too (the shader reads them, uncolored)
            tile.features.bind_textures(gl, true);
            // SAFETY: draw with objects owned by this layer and its tile
            unsafe {
                gl.uniform_1_u32(pick_base.as_ref(), first);
                gl.bind_vertex_array(Some(tile.block_vao));
                gl.draw_elements(
                    glow::TRIANGLES,
                    (end - start) as i32,
                    glow::UNSIGNED_INT,
                    start as i32 * 4,
                );
            }
        }
        // SAFETY: state set back on the live context
        unsafe { gl.bind_vertex_array(None) };
    }

    /// Draws a raised sublayer: its blocks hide one another and what is drawn after them; translucent, the depth first,
    /// so that each pixel shows its nearest face only
    fn draw_raised(&self, frame: &Frame, s: usize, style: &LayerStyle) {
        let gl = frame.gl;
        let translucent = style.translucent() || self.tiles.values().any(|t| t.features.colors_translucent());
        let depth = DepthState::solid(gl);

        if translucent {
            // SAFETY: state changes on the live context, set back below and by the guard
            unsafe { gl.color_mask(false, false, false, false) };
            self.draw_blocks(frame, s, style, None);
            // SAFETY: as above
            unsafe {
                gl.color_mask(true, true, true, true);
                gl.depth_func(glow::EQUAL);
                gl.depth_mask(false);
            }
        }
        self.draw_blocks(frame, s, style, None);
        drop(depth);
    }
}

impl Layer for VectorLayer {
    fn draw(&mut self, frame: &Frame) -> bool {
        let zoom = frame.camera.zoom;

        if self.tiles.is_empty() || !self.sublayers.iter().any(|s| s.style.shows(zoom)) {
            return false;
        }
        self.prepare(frame);

        let gl = frame.gl;

        for (s, sublayer) in self.sublayers.iter().enumerate() {
            if !sublayer.style.shows(zoom) {
                continue;
            }
            match sublayer.kind {
                Kind::Fill => {
                    self.draw_fills(frame, s, &sublayer.style);
                    // Its outlines (`fill-outline-color`), as lines of the sublayer
                    let depth = DepthState::over_ground(gl, frame.relief.is_some());

                    self.draw_lines(frame, s, sublayer, None, None);
                    drop(depth);
                }
                Kind::Line => {
                    let depth = DepthState::over_ground(gl, frame.relief.is_some());

                    self.draw_lines(frame, s, sublayer, None, None);
                    drop(depth);
                }
                Kind::Extrusion => self.draw_raised(frame, s, &sublayer.style),
            }
        }

        false
    }

    fn pickable(&self) -> bool {
        true
    }

    fn draw_lights(&self, frame: &Frame, night: f32) {
        let zoom = frame.camera.zoom;
        let gl = frame.gl;

        // Added to the darkened frame, behind what hides them (the blocks' own depth, a hair nearer)
        // SAFETY: state changes on the live context, set back below
        unsafe {
            gl.enable(glow::BLEND);
            gl.blend_func(glow::ONE, glow::ONE);
            gl.enable(glow::DEPTH_TEST);
            gl.depth_func(glow::LEQUAL);
            gl.depth_mask(false);
            gl.enable(glow::POLYGON_OFFSET_FILL);
            gl.polygon_offset(-1.0, -1.0);
        }
        for (s, sublayer) in self.sublayers.iter().enumerate() {
            if !sublayer.style.shows(zoom) {
                continue;
            }
            match sublayer.kind {
                Kind::Extrusion => {
                    let [night_u, vertical] = &self.windows.night;

                    // SAFETY: uniforms of the windows' program (in use once `draw_blocks_with` has begun)
                    unsafe { gl.use_program(Some(self.windows.program)) };
                    // SAFETY: as above
                    unsafe {
                        gl.uniform_1_f32(night_u.as_ref(), night);
                        gl.uniform_1_f32(vertical.as_ref(), frame.view.vertical as f32);
                    }
                    self.draw_blocks_with(&self.windows, frame, s, &sublayer.style, None);
                }
                Kind::Line if sublayer.lit => {
                    let [r, g, b] = STREET_LIGHT;

                    self.draw_lines(frame, s, sublayer, None, Some([r, g, b, 0.55 * night]));
                }
                _ => {}
            }
        }
        // SAFETY: state set back on the live context
        unsafe { gl.disable(glow::POLYGON_OFFSET_FILL) };
        gl::reset_state(gl);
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
                    let _depth = DepthState::over_ground(frame.gl, frame.relief.is_some());

                    self.draw_lines(frame, s, sublayer, Some(layer), None);
                }
                Kind::Extrusion => {
                    // The blocks hide one another and what is drawn after them, as on screen
                    let _depth = DepthState::solid(frame.gl);

                    self.draw_blocks(frame, s, &sublayer.style, Some(layer));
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

            let mut base = 0u32;

            for tile in self.tiles.values() {
                let first = base;

                base = base.wrapping_add(tile.features.count as u32);

                let Some(part) = tile.fill_parts.get(s) else {
                    continue;
                };
                let polygons = tile.polygons.as_polygons();
                let hit = tile.picks[part.clone()].iter().rev().find(|p| p.holds(&polygons, m));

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
            gl.delete_program(self.block.program);
            gl.delete_program(self.windows.program);
        }
    }
}

#[wasm_bindgen]
impl Engine {
    /// An empty layer of vector tiles drawn as geometry: its style layers come with `setVectorSublayers`, its tiles
    /// with `setVectorTile`
    ///
    /// # Errors
    ///
    /// Throws (to JavaScript) when a shader fails to compile (the error carries its info log)
    #[wasm_bindgen(js_name = addVectorTiles)]
    pub fn add_vector_tiles(&mut self) -> Result<u32, JsValue> {
        let layer = VectorLayer::new(&self.gl)?;

        Ok(self.add_layer(Box::new(layer)))
    }

    /// The style layers of a vector tile layer, in drawing order: per layer, its kind (0 fill, 1 line, 2 extrusion), its zoom range
    /// (two numbers: shown from the first, included, to the second, excluded), whether it shows (0 or 1), its dashes
    /// (four numbers: dash, gap, dash, gap, in line widths; 0: solid), its opacity as zoom stops (four zooms then four
    /// values; missing: opaque), the caps of its lines' ends (0 butt, 1 round, 2 square; missing: round), whether its
    /// lines glow at night (streets; 0 or 1)
    #[wasm_bindgen(js_name = setVectorSublayers)]
    #[expect(
        clippy::too_many_arguments,
        reason = "a wasm-bindgen export: its arguments are the JavaScript API"
    )]
    pub fn set_vector_sublayers(
        &mut self,
        id: u32,
        kinds: &[u8],
        zooms: &[f64],
        visible: &[u8],
        dashes: &[f32],
        opacities: &[f32],
        caps: &[u8],
        lit: &[u8],
    ) {
        let sublayers = kinds
            .iter()
            .enumerate()
            .map(|(i, &kind)| {
                let zoom = |k: usize, fallback: f64| {
                    zooms
                        .get(i * 2 + k)
                        .copied()
                        .filter(|z| !z.is_nan())
                        .unwrap_or(fallback)
                };
                let mut dash = [0f32; 4];

                for (k, d) in dash.iter_mut().enumerate() {
                    *d = dashes
                        .get(i * 4 + k)
                        .copied()
                        .filter(|d| d.is_finite())
                        .unwrap_or(0.0)
                        .max(0.0);
                }

                Sublayer {
                    kind: match kind {
                        1 => Kind::Line,
                        2 => Kind::Extrusion,
                        _ => Kind::Fill,
                    },
                    dash,
                    cap: caps.get(i).copied().unwrap_or(1).min(2),
                    lit: lit.get(i).is_some_and(|&l| l != 0),
                    style: LayerStyle {
                        min_zoom: zoom(0, 0.0),
                        max_zoom: zoom(1, 24.0),
                        visible: visible.get(i).is_none_or(|&v| v != 0),
                        ..LayerStyle::default()
                    }
                    .with_opacity(opacities.get(i * 8..)),
                }
            })
            .collect();

        if let Some((layer, _)) = self.layer_mut::<VectorLayer>(id) {
            layer.set_sublayers(sublayers);
        }
    }

    /// Adds or replaces tile `key` of a vector tile layer: its polygons as for `addFills` (`fill_start`: the first
    /// polygon of each sublayer, and the end; those of an extrusion sublayer raised into blocks), its lines as for
    /// `addLines` (`line_start`: the first line of each sublayer, and the end), `feature_count` features, styled as an
    /// extrusion layer's (`setFeatureStyle` with the key: a color, then a line's width or a block's height and base)
    ///
    /// # Errors
    ///
    /// Throws (to JavaScript) when a WebGL object of the tile cannot be created, or when its features or lines need a
    /// table texture past the GPU's `MAX_TEXTURE_SIZE`
    #[wasm_bindgen(js_name = setVectorTile)]
    #[expect(
        clippy::too_many_arguments,
        reason = "a wasm-bindgen export: its arguments are the JavaScript API"
    )]
    pub fn set_vector_tile(
        &mut self,
        id: u32,
        key: u32,
        points: &[f64],
        ring_start: &[u32],
        polygon_start: &[u32],
        polygon_feature: &[u32],
        fill_start: &[u32],
        line_points: &[f64],
        line_first: &[u32],
        line_feature: &[u32],
        line_start: &[u32],
        feature_count: usize,
    ) -> Result<(), JsValue> {
        let points = vector_tiles::points(points);

        if let Some((layer, gl)) = self.layer_mut::<VectorLayer>(id) {
            let raised = layer.raised();
            let fills = TileFills {
                polygons: Polygons {
                    points: &points,
                    ring_start,
                    polygon_start,
                },
                feature: polygon_feature,
                start: fill_start,
                raised: &raised,
            };
            let lines = TileLines {
                lines: Polylines {
                    points: line_points,
                    start: line_first,
                    feature: line_feature,
                },
                start: line_start,
            };

            layer.set_tile(gl, key, &fills, &lines, feature_count)?;
        }

        Ok(())
    }

    /// Adds or replaces tile `key` of a vector tile layer ready for the GPU, as the basemap workers make it (the
    /// tessellation module): its polygons as for `setVectorTile` (picked here; their prisms built here if drawn in
    /// relief while `prism` is false), the vertices of its fills (`shapes::Vertex` as bytes, each with its feature),
    /// their triangles, per sublayer its top cap and the rest of its prism (`fill_ranges`: four numbers, first and
    /// end of each), its line pieces (`pieces::Piece` as bytes), the line table (feature and length of each line),
    /// per sublayer its pieces (`line_ranges`: first, end), the blocks of its extrusion sublayers (`shapes::Block` as
    /// bytes), their triangles, per sublayer its blocks' triangles (`block_ranges`: first, end), the extent of its
    /// points (`bounds`: min x, min y, max x, max y), `feature_count` features
    ///
    /// # Errors
    ///
    /// Throws (to JavaScript) when the vertices, pieces or blocks are cut short, when a WebGL object of the tile cannot be
    /// created, or when its features or lines need a table texture past the GPU's `MAX_TEXTURE_SIZE`
    #[wasm_bindgen(js_name = setVectorTileMesh)]
    #[expect(
        clippy::too_many_arguments,
        reason = "a wasm-bindgen export: its arguments are the JavaScript API"
    )]
    pub fn set_vector_tile_mesh(
        &mut self,
        id: u32,
        key: u32,
        points: &[f64],
        ring_start: &[u32],
        polygon_start: &[u32],
        polygon_feature: &[u32],
        fill_start: &[u32],
        vertices: &[u8],
        indices: &[u32],
        fill_ranges: &[u32],
        prism: bool,
        pieces: &[u8],
        line_table: &[f32],
        line_ranges: &[u32],
        blocks: &[u8],
        block_indices: &[u32],
        block_ranges: &[u32],
        bounds: &[f64],
        feature_count: usize,
    ) -> Result<(), JsValue> {
        let points = vector_tiles::points(points);
        let corner = |k: usize| {
            DVec2::new(
                bounds.get(k).copied().unwrap_or(0.0),
                bounds.get(k + 1).copied().unwrap_or(0.0),
            )
        };
        let ready = ReadyTile {
            vertices,
            indices,
            fill_ranges: ranges::<2>(fill_ranges),
            prism,
            pieces,
            line_table,
            line_ranges: ranges::<1>(line_ranges).into_iter().map(|[r]| r).collect(),
            blocks,
            block_indices,
            block_ranges: ranges::<1>(block_ranges).into_iter().map(|[r]| r).collect(),
            min: corner(0),
            max: corner(2),
        };

        if let Some((layer, gl)) = self.layer_mut::<VectorLayer>(id) {
            let fills = TileFills {
                polygons: Polygons {
                    points: &points,
                    ring_start,
                    polygon_start,
                },
                feature: polygon_feature,
                start: fill_start,
                raised: &[],
            };

            layer.install(gl, key, &ready, &fills, feature_count)?;
        }

        Ok(())
    }

    /// Removes tile `key` of a vector tile layer (nothing if there is none)
    #[wasm_bindgen(js_name = removeVectorTile)]
    pub fn remove_vector_tile(&mut self, id: u32, key: u32) {
        if let Some((layer, gl)) = self.layer_mut::<VectorLayer>(id) {
            layer.remove_tile(gl, key);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prisms_hold_the_ground_of_their_tile_and_no_more() {
        let radius = geo::body::geodesy::Body::EARTH.radius;
        let whole = (-3250.0, 9400.0);
        // A tile of level 14 over Paris: 30 to 130 m
        let (bottom, top) = prism_heights((30.0, 130.0), 1.0, 1.0 / 16384.0, radius, whole);

        assert!(bottom < 30.0 && bottom > -200.0, "{bottom}");
        assert!(top > 130.0 && top < 150.0, "{top}");
        // Exaggerated as the ground is
        let (b2, t2) = prism_heights((30.0, 130.0), 2.0, 1.0 / 16384.0, radius, whole);

        assert!(b2 < 60.0 && t2 > 260.0);
        // A tile of level 3: the ground's chords sag past the body's whole range, held to it; the fills' chords cut at
        // `shapes::SQUARE` sag some 4 km
        let (b3, t3) = prism_heights((0.0, 100.0), 1.0, 1.0 / 8.0, radius, whole);

        assert_eq!(b3, -3250.0);
        assert!(t3 > 3000.0 && t3 < 5000.0, "{t3}");
    }
}
