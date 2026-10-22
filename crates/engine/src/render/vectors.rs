//! Vector tiles drawn as geometry: the fills and lines of a vector style's tiles, tessellated and drawn on the globe
//! and the relief as the fill and line layers draw theirs, sharp at any zoom and pitch, restyled without building the
//! tiles again, picked by feature.
//!
//! One layer holds the style layers drawn (its sublayers: fill or line, their zoom range, visibility and dashes) and
//! the tiles (batches by key), each with the geometry of every sublayer, one after the other, and one feature table:
//! a feature is a feature of the tile in one style layer (its color and width, given by the page as for a line layer).
//! The two programs are shared by every tile. A frame draws sublayer after sublayer, each over every tile in view, so
//! that the style's order holds across the tiles: the stencil of a translucent line or of a fill in relief (a shadow
//! volume, see `features::fills`) spans the whole sublayer.
//!
//! The page clips the geometry to its tile: the tiles meet at their edges without overlapping. Lines are picked on the
//! GPU, fills on the CPU (the ground position under the cursor tested against the polygons), the features of the tiles
//! numbered one after the other in key order.

use crate::engine::Engine;
use crate::layer::{Frame, Layer};
use crate::render::drape::Drape;
use crate::render::features::fills::{self, Pick};
use crate::render::features::lines::{self, Polylines};
use crate::render::features::{self as features_mod, FeatureUniforms, Features, LayerStyle, Layout};
use crate::render::gl::{self, DepthState, Objects, Projection, bytes};
use crate::render::overlay::{self, LINE, LINE_DEPTH_BIAS, Overlay, PIECE_ATTRIBUTES, PIECE_STRIDE, RELIEF_SEGMENTS};
use geo::pieces::{self, Grid};
use geo::shapes::{self, OwnedPolygons, Polygons};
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
}

/// A style layer drawn: what it draws, its dashes (lines), its zoom range and visibility
#[derive(Clone, Copy, Debug)]
pub struct Sublayer {
    /// Fill or line
    pub kind: Kind,
    /// Dash, gap, dash, gap (line widths); 0: solid
    pub dash: [f32; 4],
    /// Zoom range and visibility (the opacity is the features')
    pub style: LayerStyle,
}

/// Fill geometry of a tile: the polygons of every sublayer, one after the other
pub struct TileFills<'a> {
    /// The polygons, Mercator 0-1
    pub polygons: Polygons<'a>,
    /// Feature of each polygon (in the tile's table)
    pub feature: &'a [u32],
    /// First polygon of each sublayer, and the end
    pub start: &'a [u32],
}

/// Line geometry of a tile: the polylines of every sublayer, one after the other
pub struct TileLines<'a> {
    /// The polylines, Mercator 0-1, each with its feature
    pub lines: Polylines<'a>,
    /// First line of each sublayer, and the end
    pub start: &'a [u32],
}

/// The parts of a sequence of `start` (first item of each part, and the end) as ranges, clamped to `len` items and
/// never running backwards
fn parts(start: &[u32], len: usize) -> Vec<Range<usize>> {
    let mut end = 0;

    start
        .windows(2)
        .map(|w| {
            let first = (w[0] as usize).min(len).max(end);
            let last = (w[1] as usize).min(len).max(first);

            end = last;

            first..last
        })
        .collect()
}

/// A tile: its feature table, its fills (triangles of each sublayer, the prism's once in relief), its lines (pieces
/// of each sublayer), their GL objects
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
    drape: Drape,
    /// In view in the last frame: its fills, its lines
    shown: (bool, bool),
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
        }
        self.features.delete(gl);
        self.drape.delete(gl);
    }

    /// Triangulates the polygons sublayer by sublayer (with the prism once drawn in relief) and uploads them
    fn upload_fills(&mut self, gl: &glow::Context) {
        let polygons = self.polygons.as_polygons();
        let mut vertices: Vec<shapes::Vertex> = Vec::new();
        let mut indices: Vec<u32> = Vec::new();

        self.fill_ranges.clear();
        for part in &self.fill_parts {
            // The polygons of the sublayer (their offsets are into every ring and point)
            let starts = polygons.polygon_start.get(part.start..=part.end).unwrap_or_default();
            let sub = Polygons {
                points: polygons.points,
                ring_start: polygons.ring_start,
                polygon_start: starts,
            };
            let mesh = shapes::triangulate_with(&sub, shapes::SQUARE, self.prism);
            let (base, first) = (vertices.len() as u32, indices.len() as u32);

            // Polygon numbers of the sublayer to features
            vertices.extend(mesh.vertices.iter().map(|v| {
                shapes::Vertex {
                    feature: self
                        .polygon_feature
                        .get(part.start + v.feature as usize)
                        .copied()
                        .unwrap_or(u32::MAX),
                    ..*v
                }
            }));
            indices.extend(mesh.indices.iter().map(|i| i + base));

            let top = first + mesh.top as u32;

            self.fill_ranges.push([(first, top), (top, indices.len() as u32)]);
        }
        // SAFETY: uploads into buffers owned by this tile
        unsafe {
            gl.bind_vertex_array(Some(self.fill_vao));
            gl.bind_buffer(glow::ARRAY_BUFFER, Some(self.fill_vertices));
            gl.buffer_data_u8_slice(glow::ARRAY_BUFFER, bytes(&vertices), glow::STATIC_DRAW);
            gl.bind_buffer(glow::ELEMENT_ARRAY_BUFFER, Some(self.fill_indices));
            gl.buffer_data_u8_slice(glow::ELEMENT_ARRAY_BUFFER, bytes(&indices), glow::STATIC_DRAW);
            gl.bind_vertex_array(None);
        }
    }

    /// The fill ranges of sublayer `s`: its top cap, and the rest of its prism in relief
    fn fill_ranges(&self, s: usize, volume: bool) -> [(u32, u32); 2] {
        self.fill_ranges
            .get(s)
            .map_or([(0, 0); 2], |&[top, rest]| [top, if volume { rest } else { (0, 0) }])
    }
}

/// The pieces of the lines of every sublayer around `origin`, one sublayer after the other: the pieces, the line table
/// (feature and length of each line) and the pieces of each sublayer
fn build_lines(geometry: &TileLines, origin: DVec2) -> (Vec<pieces::Piece>, Vec<f32>, Vec<(u32, u32)>) {
    let points = overlay::points(geometry.lines.points);
    let count = geometry
        .lines
        .start
        .len()
        .saturating_sub(1)
        .min(geometry.lines.feature.len());
    let mut all = Vec::new();
    let mut table = Vec::new();
    let mut ranges = Vec::new();

    for part in parts(geometry.start, count) {
        let sub = Polylines {
            points: geometry.lines.points,
            start: geometry.lines.start.get(part.start..=part.end).unwrap_or_default(),
            feature: &geometry.lines.feature[part.clone()],
        };
        let (built, sub_table) = lines::build_at(&sub, &points, origin);
        // The pieces point at the lines of the sublayer: past those of the sublayers before in the table
        let offset = (table.len() / 2) as u32;
        let first = all.len() as u32;

        all.extend(built.pieces.iter().map(|p| pieces::Piece {
            edge: p.edge + offset,
            ..*p
        }));
        table.extend(sub_table);
        ranges.push((first, all.len() as u32));
    }

    (all, table, ranges)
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
    uniforms: [Option<glow::UniformLocation>; 7],
    features: FeatureUniforms,
}

/// A layer of vector tiles drawn as geometry: its sublayers (the style layers), its tiles (by key), the two programs
/// they share
pub struct VectorLayer {
    fill: FillProgram,
    line: LineProgram,
    sublayers: Vec<Sublayer>,
    tiles: BTreeMap<u32, Tile>,
}

impl VectorLayer {
    /// An empty layer: no sublayer until `set_sublayers`, no tile until `set_tile`
    pub fn new(gl: &glow::Context) -> Result<Self, String> {
        // Everything created is deleted again if a step fails
        let mut objects = Objects::new(gl);
        let layout = Layout::LINE.glsl();
        let fill_program = objects.program(
            &gl::vertex_shader(&[gl::PROJECT, &layout, fills::VERTEX]),
            &gl::fragment_shader(&[fills::FRAGMENT]),
        )?;
        let overlay = Overlay::new(&mut objects, gl, &[LINE, &layout, lines::VERTEX], &[lines::FRAGMENT])?;
        let line_program = overlay.program;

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
            sublayers: Vec::new(),
            tiles: BTreeMap::new(),
        })
    }

    /// The style layers drawn, in order
    pub fn set_sublayers(&mut self, sublayers: Vec<Sublayer>) {
        self.sublayers = sublayers;
    }

    /// Adds or replaces the tile `key`: its fills and lines, `feature_count` features (black until styled)
    pub fn set_tile(
        &mut self,
        gl: &glow::Context,
        key: u32,
        fills: &TileFills,
        lines: &TileLines,
        feature_count: usize,
    ) -> Result<(), String> {
        let others: usize = self
            .tiles
            .iter()
            .filter(|(k, _)| **k != key)
            .map(|(_, t)| t.features.count)
            .sum();

        overlay::pick_ids_fit(others + feature_count, "vector tiles");

        let line_points = overlay::points(lines.lines.points);
        let extent = [overlay::bounds(fills.polygons.points), overlay::bounds(&line_points)]
            .into_iter()
            .flatten()
            .reduce(|(a, b), (c, d)| (a.min(c), b.max(d)));
        let (min, max) = extent.unwrap_or((DVec2::ZERO, DVec2::ZERO));
        let origin = (min + max) / 2.0;
        let (pieces, table, line_ranges) = build_lines(lines, origin);

        // Everything created is deleted again if a step fails
        let mut objects = Objects::new(gl);
        let fill_vao = objects.vertex_array()?;
        let fill_vertices = objects.buffer()?;
        let fill_indices = objects.buffer()?;
        let line_vao = objects.vertex_array()?;
        let line_buffer = objects.buffer()?;
        let line_table = objects.adopt_texture(features_mod::index_texture(gl, &table)?);
        let features = Features::new(gl, feature_count, Layout::LINE)?;

        objects.keep();

        // SAFETY: state setup and uploads of objects just created on the live context
        unsafe {
            gl.bind_vertex_array(Some(fill_vao));
            gl.bind_buffer(glow::ARRAY_BUFFER, Some(fill_vertices));
            fills::shape_attributes(gl, size_of::<shapes::Vertex>() as i32);
            gl.bind_buffer(glow::ELEMENT_ARRAY_BUFFER, Some(fill_indices));
            gl.bind_vertex_array(Some(line_vao));
            gl.bind_buffer(glow::ARRAY_BUFFER, Some(line_buffer));
            gl.buffer_data_u8_slice(glow::ARRAY_BUFFER, bytes(&pieces), glow::STATIC_DRAW);
            for location in 0..3 {
                gl.enable_vertex_attrib_array(location);
                gl.vertex_attrib_divisor(location, 1);
            }
            gl.bind_vertex_array(None);
        }

        let polygon_count = fills.polygons.polygon_start.len().saturating_sub(1);
        let size = (max - min).max_element();
        let mut tile = Tile {
            features,
            origin,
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
            fill_parts: parts(fills.start, polygon_count),
            fill_ranges: Vec::new(),
            picks: fills::picks_of(&fills.polygons, fills.feature),
            prism: false,
            line_vao,
            line_buffer,
            line_table,
            line_ranges,
            drape: Drape::new(),
            shown: (false, false),
        };

        tile.upload_fills(gl);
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

    /// Whether a sublayer of this kind shows at this zoom
    fn any_shows(&self, kind: Kind, zoom: f64) -> bool {
        self.sublayers.iter().any(|s| s.kind == kind && s.style.shows(zoom))
    }

    /// Works out which tiles are in view (their fills, their lines), builds the prisms on the first frame in relief,
    /// updates the drapes of the lines
    fn prepare(&mut self, frame: &Frame) {
        let (view, relief) = (frame.view, frame.relief);
        let volume = relief.is_some();
        let prism = relief.map_or((0.0, 0.0), |(_, e)| {
            let k = view.vertical * f64::from(e.max(1.0));
            let (bottom, top) = fills::prism_range(&view.body);

            (bottom * k, top * k)
        });
        let heights = overlay::heights(view, relief);

        for tile in self.tiles.values_mut() {
            if volume && !tile.prism {
                tile.prism = true;
                tile.upload_fills(frame.gl);
            }

            // The fills are drawn where they are (on no other copy of the world), the lines on the nearest copy
            let fills = !pieces::squares_in_view(&tile.grid, view, prism, 0.0, 0.0, !volume).is_empty();
            let shift = overlay::shift(tile.origin, view);
            let lines = !pieces::squares_in_view(&tile.grid, view, heights, shift, 0.0, true).is_empty();

            tile.shown = (fills, lines);
            if let Some((source, _)) = relief
                && lines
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
        let exaggeration = relief.map_or(1.0, |(_, e)| e).max(1.0);
        let (bottom, top) = fills::prism_range(&view.body);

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
            gl.uniform_2_f32(
                heights.as_ref(),
                bottom as f32 * exaggeration,
                top as f32 * exaggeration,
            );
            gl.uniform_1_i32(volume_u.as_ref(), i32::from(volume));
            fill.projection.set(gl, view);
            gl.disable(glow::CULL_FACE);
        }

        let draw = || {
            for (tile, ranges) in self.tiles.values().filter_map(|t| Some((t, ranges(t)?))) {
                tile.features
                    .bind_with(gl, &fill.features, camera.zoom, pixel_ratio, style);
                // SAFETY: a vertex array owned by the tile
                unsafe { gl.bind_vertex_array(Some(tile.fill_vao)) };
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

    /// Draws the lines of sublayer `s` over every tile in view; `pick`: the picking pass, with this layer number
    fn draw_lines(&self, frame: &Frame, s: usize, sublayer: &Sublayer, pick: Option<u8>) {
        let &Frame {
            gl,
            camera,
            pixel_ratio,
            relief,
            ..
        } = frame;
        let line = &self.line;
        let [segments, _, dash, layer, pick_u, slop, pick_base] = &line.uniforms;
        let parts = if relief.is_some() { RELIEF_SEGMENTS } else { 1 };
        let ranges = |t: &Tile| t.line_ranges.get(s).copied().filter(|r| r.1 > r.0);

        if !self.tiles.values().any(|t| t.shown.1 && ranges(t).is_some()) {
            return;
        }

        // Translucent: each pixel blended once, across the tiles (the joins overlap, and the lines cut at a tile's
        // edge meet there)
        let translucent = pick.is_none()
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

        let mut base = 0u32;

        for tile in self.tiles.values() {
            let first = base;

            // Tiles out of view are skipped (their features still count for the picking ids)
            base = base.wrapping_add(tile.features.count as u32);

            let Some(range) = ranges(tile).filter(|_| tile.shown.1) else {
                continue;
            };

            line.overlay.begin(frame, tile.origin, LINE_DEPTH_BIAS, &tile.drape);

            // SAFETY: draw with objects owned by this layer and its tile
            unsafe {
                gl.uniform_1_i32(segments.as_ref(), parts);
                gl.uniform_4_f32_slice(dash.as_ref(), &sublayer.dash);
                gl.uniform_1_f32(layer.as_ref(), f32::from(pick.unwrap_or(0)));
                gl.uniform_1_i32(pick_u.as_ref(), i32::from(pick.is_some()));
                gl.uniform_1_f32(slop.as_ref(), if pick.is_some() { lines::PICK_SLOP } else { 0.0 });
                gl.uniform_1_u32(pick_base.as_ref(), first);
                tile.features
                    .bind_with(gl, &line.features, camera.zoom, pixel_ratio, &sublayer.style);
                gl.active_texture(glow::TEXTURE0 + lines::LINES_UNIT);
                gl.bind_texture(glow::TEXTURE_2D, Some(tile.line_table));
                gl.active_texture(glow::TEXTURE0);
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
                Kind::Fill => self.draw_fills(frame, s, &sublayer.style),
                Kind::Line => {
                    let depth = DepthState::over_ground(gl, frame.relief.is_some());

                    self.draw_lines(frame, s, sublayer, None);
                    drop(depth);
                }
            }
        }

        false
    }

    fn pickable(&self) -> bool {
        true
    }

    fn draw_pick(&self, frame: &Frame, layer: u8) {
        let zoom = frame.camera.zoom;

        if !self.any_shows(Kind::Line, zoom) {
            return;
        }

        // Hidden by the hills as on screen (the picking pass drew the ground's depth)
        let _depth = DepthState::over_ground(frame.gl, frame.relief.is_some());

        for (s, sublayer) in self.sublayers.iter().enumerate() {
            if sublayer.kind == Kind::Line && sublayer.style.shows(zoom) {
                self.draw_lines(frame, s, sublayer, Some(layer));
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

    /// The style layers of a vector tile layer, in drawing order: per layer, its kind (0 fill, 1 line), its zoom range
    /// (two numbers: shown from the first, included, to the second, excluded), whether it shows (0 or 1), its dashes
    /// (four numbers: dash, gap, dash, gap, in line widths; 0: solid)
    #[wasm_bindgen(js_name = setVectorSublayers)]
    pub fn set_vector_sublayers(&mut self, id: u32, kinds: &[u8], zooms: &[f64], visible: &[u8], dashes: &[f32]) {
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
                    kind: if kind == 1 { Kind::Line } else { Kind::Fill },
                    dash,
                    style: LayerStyle {
                        min_zoom: zoom(0, 0.0),
                        max_zoom: zoom(1, 24.0),
                        visible: visible.get(i).is_none_or(|&v| v != 0),
                        ..LayerStyle::default()
                    },
                }
            })
            .collect();

        if let Some((layer, _)) = self.layer_mut::<VectorLayer>(id) {
            layer.set_sublayers(sublayers);
        }
    }

    /// Adds or replaces tile `key` of a vector tile layer: its polygons as for `addFills` (`fill_start`: the first
    /// polygon of each sublayer, and the end), its lines as for `addLines` (`line_start`: the first line of each
    /// sublayer, and the end), `feature_count` features, styled as a line layer's (`setFeatureStyle` with the key)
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
        let points = overlay::points(points);

        if let Some((layer, gl)) = self.layer_mut::<VectorLayer>(id) {
            let fills = TileFills {
                polygons: Polygons {
                    points: &points,
                    ring_start,
                    polygon_start,
                },
                feature: polygon_feature,
                start: fill_start,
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
    fn parts_are_clamped_and_never_run_backwards() {
        assert_eq!(parts(&[0, 2, 5], 5), vec![0..2, 2..5]);
        // Past the items, backwards, empty: clamped
        assert_eq!(parts(&[0, 9, 3, 3], 4), vec![0..4, 4..4, 4..4]);
        assert_eq!(parts(&[], 3), Vec::<Range<usize>>::new());
        assert_eq!(parts(&[0], 3), Vec::<Range<usize>>::new());
    }

    #[test]
    fn lines_are_built_sublayer_by_sublayer() {
        // Two sublayers: one line, then two
        let points = [0.5, 0.5, 0.5001, 0.5, 0.5, 0.5, 0.5, 0.5001, 0.5, 0.5, 0.5001, 0.5001];
        let geometry = TileLines {
            lines: Polylines {
                points: &points,
                start: &[0, 2, 4, 6],
                feature: &[0, 1, 2],
            },
            start: &[0, 1, 3],
        };
        let (all, table, ranges) = build_lines(&geometry, DVec2::splat(0.5));

        assert_eq!(table.len(), 6);
        assert_eq!(&table[..1], &[0.0]);
        assert_eq!((table[2], table[4]), (1.0, 2.0));
        assert_eq!(ranges.len(), 2);
        assert_eq!(ranges[0].0, 0);
        assert_eq!(ranges[0].1, ranges[1].0);
        assert_eq!(ranges[1].1 as usize, all.len());
        // The pieces of the second sublayer point at its lines, after the first one's
        for p in &all[ranges[0].0 as usize..ranges[0].1 as usize] {
            assert_eq!(p.edge, 0);
        }
        for p in &all[ranges[1].0 as usize..ranges[1].1 as usize] {
            assert!(p.edge == 1 || p.edge == 2, "{}", p.edge);
        }
    }

    #[test]
    fn malformed_tile_lines_do_not_panic() {
        let points = [0.5, 0.5, 0.6, 0.5];

        for (start, feature, sublayers) in [
            (&[][..], &[][..], &[][..]),
            (&[0, 2], &[0], &[0, 5]),
            (&[0, u32::MAX], &[0], &[0, 1]),
            (&[0, 2], &[], &[0, 1]),
        ] {
            let geometry = TileLines {
                lines: Polylines {
                    points: &points,
                    start,
                    feature,
                },
                start: sublayers,
            };
            let (_, table, ranges) = build_lines(&geometry, DVec2::splat(0.5));

            assert_eq!(ranges.len(), sublayers.len().saturating_sub(1));
            assert!(table.len() <= 2);
        }
    }
}
