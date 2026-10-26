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
//!
//! A tile and its prisms are in `tile`, the JavaScript API in `bindings`.

use crate::layer::{Frame, Layer};
use crate::render::drape::Drape;
use crate::render::extrusions::{self, BlockProgram};
use crate::render::features::fills;
use crate::render::features::{self as features_mod, FeatureUniforms, Features, LayerStyle, Layout};
use crate::render::features::{circles, lines};
use crate::render::gl::{self, DepthState, Objects, Projection, bytes, unit};
use crate::render::overlay::{self, LINE, LINE_DEPTH_BIAS, Overlay, PIECE_ATTRIBUTES, RELIEF_SEGMENTS};
use geo::mesh::pieces::{self, Grid};
use geo::mesh::shapes::{self, OwnedPolygons};
use geo::mesh::vector_tiles::{self, TileFills, TileLines, TilePiece};
use geo::view::camera::TILE_SIZE;
use glam::DVec2;
use glow::HasContext;
use std::collections::BTreeMap;

mod bindings;
mod tile;

use tile::{PendingBlocks, Tile, prism_heights, ranges};

/// The bytes of a large tile's blocks uploaded at a time, a part at install then as many a frame as the page's share of
/// it lets (`VectorLayer::upload`)
const BLOCK_PART: usize = 1 << 21;

/// What a sublayer draws
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// Polygons (a style's `fill` and `background` layers)
    Fill,
    /// Polylines (a style's `line` layers)
    Line,
    /// Polygons raised into blocks (a style's `fill-extrusion` layers): their height and base height are the features'
    Extrusion,
    /// Points drawn as circles facing the screen (a style's `circle` layers): their radius and stroke width are the
    /// features' sizes, their stroke color their second color
    Circle,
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
    /// The joins of its lines' pieces: 0 round, 1 miter, 2 bevel
    pub join: u8,
    /// A miter longer than this many line widths is bevelled (`line-miter-limit`)
    pub miter_limit: f32,
    /// Its lines glow at night (streets)
    pub lit: bool,
    /// How far its fills or lines are moved on screen (CSS pixels, x right, y down: `fill-translate`,
    /// `line-translate`), turning with the map unless `translate_viewport` (`*-translate-anchor`)
    pub translate: [f32; 2],
    pub translate_viewport: bool,
    /// Its fills have patterns (`fill-pattern`): over the relief they read the ground's depth
    pub patterned: bool,
    /// Zoom range and visibility (the opacity is the features')
    pub style: LayerStyle,
}

/// A point (Mercator) in CSS pixels of the world at the `whole` zoom and at the next, worked out in f64 (modulo 65536:
/// exact in the shader; `features::PATTERN_PLACE`)
fn pattern_origin(m: DVec2, whole: f64) -> [f32; 4] {
    let at = |zoom: f64| (m * TILE_SIZE * 2f64.powf(zoom)) % 65536.0;
    let (a, b) = (at(whole), at(whole + 1.0));

    [a.x as f32, a.y as f32, b.x as f32, b.y as f32]
}

/// A vector (x, y) turned by `degrees` (clockwise on a screen whose y runs down)
fn rotate((x, y): (f64, f64), degrees: f64) -> (f64, f64) {
    let (sin, cos) = degrees.to_radians().sin_cos();

    (x * cos - y * sin, x * sin + y * cos)
}

impl Sublayer {
    /// Its translation in clip units (what a clip position moves by, times its w): turned with the map's bearing unless
    /// anchored to the viewport
    fn clip_translation(&self, frame: &Frame) -> [f32; 2] {
        let [x, y] = self.translate.map(f64::from);
        let (x, y) = if self.translate_viewport {
            (x, y)
        } else {
            // A vector of the map's frame (east, south) on the screen of a camera turned by its bearing
            rotate((x, y), -frame.camera.bearing)
        };

        // Screen y runs down, clip y up
        [
            (2.0 * x / frame.camera.width) as f32,
            (-2.0 * y / frame.camera.height) as f32,
        ]
    }

    /// Where a point of the ground was before its translation (Mercator), as the picking on the CPU tests it, under a
    /// camera at `zoom` turned by `bearing` (degrees)
    fn untranslated(&self, m: DVec2, zoom: f64, bearing: f64) -> DVec2 {
        let [x, y] = self.translate.map(f64::from);
        // Anchored to the viewport: the screen's vector back in the map's frame (east, south)
        let (x, y) = if self.translate_viewport {
            rotate((x, y), bearing)
        } else {
            (x, y)
        };

        m - DVec2::new(x, y) / (TILE_SIZE * 2f64.powf(zoom))
    }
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

/// The fill program and its uniforms: those of a fill layer's, then the patterns' and the translation's
struct FillProgram {
    program: glow::Program,
    uniforms: [Option<glow::UniformLocation>; 5],
    patterns: [Option<glow::UniformLocation>; 9],
    projection: Projection,
    features: FeatureUniforms,
}

/// The line program and its uniforms: those of a line layer's, then the joins', the translation's and the patterns'
struct LineProgram {
    overlay: Overlay,
    uniforms: [Option<glow::UniformLocation>; 9],
    joins: [Option<glow::UniformLocation>; 4],
    features: FeatureUniforms,
}

/// Binds the icon atlas (the patterns' images) to `unit` and sets its size on the program in use (none: 0, 0, no
/// pattern drawn)
fn bind_atlas(frame: &Frame, unit: u32, size_uniform: Option<&glow::UniformLocation>) {
    let (atlas, size) = frame.icons.map_or((None, (0, 0)), |(t, s)| (Some(t), s));
    let gl = frame.gl;

    // SAFETY: a binding and a uniform on the program in use, the atlas owned by the engine
    unsafe {
        gl.active_texture(glow::TEXTURE0 + unit);
        gl.bind_texture(glow::TEXTURE_2D, atlas);
        gl.active_texture(glow::TEXTURE0);
        gl.uniform_2_f32(size_uniform, size.0 as f32, size.1 as f32);
    }
}

/// Sets the whole zoom under the camera's and the fraction past it on the program in use (the patterns fade from one's
/// to the next's); the whole zoom
fn set_pattern_zoom(
    frame: &Frame,
    whole_uniform: Option<&glow::UniformLocation>,
    fraction_uniform: Option<&glow::UniformLocation>,
) -> f64 {
    let zoom = frame.camera.zoom;
    let whole = zoom.floor();

    // SAFETY: uniforms on the program in use
    unsafe {
        frame.gl.uniform_1_f32(whole_uniform, whole as f32);
        frame.gl.uniform_1_f32(fraction_uniform, (zoom - whole) as f32);
    }

    whole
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

/// The circle program and its uniforms: those of a circle layer's, then the first picking id of a tile
struct CircleProgram {
    overlay: Overlay,
    uniforms: [Option<glow::UniformLocation>; 4],
    pick_base: Option<glow::UniformLocation>,
    features: FeatureUniforms,
}

/// The fill program draws the features' patterns (`fills::VERTEX`)
const PATTERNS: &str = "#define PATTERNS\n";
/// The patterns' texture unit (the icon atlas)
const FILL_PATTERN_UNIT: u32 = unit::OWN[0];
/// The ground's depth under the patterns over the relief
const GROUND_DEPTH_UNIT: u32 = unit::OWN[1];
/// The lines' patterns' texture unit (the icon atlas; the first is the line table's)
const LINE_PATTERN_UNIT: u32 = unit::OWN[1];

/// The line program draws its pieces' joins and offset from their bends (`lines::VERTEX`)
const BENDS: &str = "#define BENDS\n";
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
        // Everything created is deleted again if a step fails
        let mut objects = Objects::new(gl);
        let layout = LAYOUT.glsl();
        let fill_program = objects.program(
            &gl::vertex_shader(&[
                gl::PROJECT,
                &layout,
                PATTERNS,
                features_mod::PATTERN_PLACE,
                fills::VERTEX,
            ]),
            &gl::fragment_shader(&[
                PATTERNS,
                features_mod::PATTERN,
                features_mod::PATTERN_PLACE,
                fills::FRAGMENT,
            ]),
        )?;
        let overlay = Overlay::new(
            &mut objects,
            gl,
            &[LINE, &layout, BENDS, lines::VERTEX],
            &[BENDS, lines::FRAGMENT],
        )?;
        let line_program = overlay.program;
        let circle_overlay = Overlay::new(&mut objects, gl, &[&layout, circles::VERTEX], &[circles::FRAGMENT])?;
        let circle_program = circle_overlay.program;
        let [pick_base] = gl::uniforms(gl, circle_program, ["u_pick_base"]);
        // The blocks with their patterns (`fill-extrusion-pattern`), the windows over them
        let patterned = format!("{PATTERNS}{layout}{}", features_mod::PATTERN_PLACE);
        let block_fragment = format!("{PATTERNS}{}{}", features_mod::PATTERN, extrusions::FRAGMENT);
        let block = BlockProgram::new(&mut objects, gl, &patterned, &block_fragment)?;
        let windows = BlockProgram::new(&mut objects, gl, &patterned, extrusions::WINDOWS)?;

        objects.keep();

        let line_uniforms = gl::uniforms(gl, line_program, lines::UNIFORMS);

        let [line_atlas] = gl::uniforms(gl, line_program, ["u_atlas"]);

        gl::sampler_units(
            gl,
            line_program,
            &[
                (line_uniforms[1].as_ref(), lines::LINES_UNIT),
                (line_atlas.as_ref(), LINE_PATTERN_UNIT),
            ],
        );
        let [atlas, ground_depth] = gl::uniforms(gl, fill_program, ["u_atlas", "u_ground_depth"]);

        gl::sampler_units(
            gl,
            fill_program,
            &[
                (atlas.as_ref(), FILL_PATTERN_UNIT),
                (ground_depth.as_ref(), GROUND_DEPTH_UNIT),
            ],
        );

        Ok(Self {
            fill: FillProgram {
                program: fill_program,
                uniforms: gl::uniforms(gl, fill_program, fills::UNIFORMS),
                patterns: gl::uniforms(
                    gl,
                    fill_program,
                    [
                        "u_atlas_size",
                        "u_pattern_zoom",
                        "u_pattern_center",
                        "u_zoom_fraction",
                        "u_translate",
                        "u_ground",
                        "u_inverse",
                        "u_screen",
                        "u_world_size",
                    ],
                ),
                projection: Projection::new(gl, fill_program),
                features: FeatureUniforms::new(gl, fill_program),
            },
            line: LineProgram {
                overlay,
                uniforms: line_uniforms,
                joins: gl::uniforms(
                    gl,
                    line_program,
                    ["u_join", "u_miter_limit", "u_translate", "u_atlas_size"],
                ),
                features: FeatureUniforms::new(gl, line_program),
            },
            block,
            windows,
            circle: CircleProgram {
                overlay: circle_overlay,
                uniforms: gl::uniforms(gl, circle_program, circles::UNIFORMS),
                pick_base,
                features: FeatureUniforms::new(gl, circle_program),
            },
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
            .map(|(p, &feature)| circles::Point {
                offset: [(p.x - origin.x) as f32, (p.y - origin.y) as f32],
                feature,
            })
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
                let pad = DVec2::splat(1e-6);
                let max = tile.grid.min + DVec2::splat(tile.grid.size);

                tile.drape.update(frame.gl, tile.grid.min - pad, max + pad, source);
            }
        }
    }

    /// Draws the fills of sublayer `s` over every tile in view
    fn draw_fills(&self, frame: &Frame, s: usize, sublayer: &Sublayer) {
        let style = &sublayer.style;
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
        let [
            atlas_size,
            pattern_zoom,
            pattern_center,
            zoom_fraction,
            translate,
            ground,
            inverse,
            screen,
            world_size,
        ] = &fill.patterns;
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
            // The patterns, and the camera center in pixels of the world at the whole zoom under the camera's and at the
            // next, worked out in f64 (modulo 65536: exact in the shader)
            bind_atlas(frame, FILL_PATTERN_UNIT, atlas_size.as_ref());
            let whole = set_pattern_zoom(frame, pattern_zoom.as_ref(), zoom_fraction.as_ref());
            gl.uniform_4_f32_slice(pattern_center.as_ref(), &pattern_origin(camera.center, whole));
            let [tx, ty] = sublayer.clip_translation(frame);

            gl.uniform_2_f32(translate.as_ref(), tx, ty);
            // Over the relief on a flat view, the ground under each pixel from its depth (`Frame::ground_depth`)
            let ground_depth = frame.ground_depth.filter(|_| view.globe.factor <= 0.0);

            gl.uniform_1_i32(ground.as_ref(), i32::from(ground_depth.is_some()));
            gl.active_texture(glow::TEXTURE0 + GROUND_DEPTH_UNIT);
            gl.bind_texture(glow::TEXTURE_2D, ground_depth);
            gl.active_texture(glow::TEXTURE0);
            gl.uniform_matrix_4_f32_slice(inverse.as_ref(), false, &gl::mat4(&view.inverse));
            gl.uniform_2_f32(
                screen.as_ref(),
                (camera.width * pixel_ratio) as f32,
                (camera.height * pixel_ratio) as f32,
            );
            gl.uniform_1_f32(world_size.as_ref(), view.world_size as f32);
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
            && (sublayer.style.translucent() || self.tiles.values().any(|t| t.features.zoom_colors_translucent()));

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
            gl.uniform_1_i32(line.joins[0].as_ref(), i32::from(sublayer.join.min(2)));
            gl.uniform_1_f32(line.joins[1].as_ref(), sublayer.miter_limit);
            let [tx, ty] = sublayer.clip_translation(frame);

            gl.uniform_2_f32(line.joins[2].as_ref(), tx, ty);
            bind_atlas(frame, LINE_PATTERN_UNIT, line.joins[3].as_ref());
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

        // Tiles out of view are skipped (their features still count for the picking ids)
        for (tile, first) in self.tiles_with_ids() {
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
                gl::draw_instances(gl, &TILE_PIECE_ATTRIBUTES, TILE_PIECE_STRIDE, 2 * (parts + 1), &[range]);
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
    /// The tiles in their order, each with the first picking id of its features (those of the tiles before it count,
    /// in view or not)
    fn tiles_with_ids(&self) -> impl Iterator<Item = (&Tile, u32)> {
        self.tiles.values().scan(0u32, |base, tile| {
            let first = *base;

            *base = base.wrapping_add(tile.features.count as u32);

            Some((tile, first))
        })
    }

    /// Draws the circles of sublayer `s` over every tile in view, facing the screen; `pick`: the picking pass, with
    /// this layer number
    fn draw_circles(&self, frame: &Frame, s: usize, sublayer: &Sublayer, pick: Option<u8>) {
        let &Frame {
            gl,
            camera,
            pixel_ratio,
            ..
        } = frame;
        let circle = &self.circle;
        let [on_ground, layer, pick_u, slop] = &circle.uniforms;
        let ranges = |t: &Tile| t.circle_ranges.get(s).copied().filter(|r| r.1 > r.0);

        if !self.tiles.values().any(|t| t.shown.1 && ranges(t).is_some()) {
            return;
        }

        circle.overlay.begin_view(frame, circles::DEPTH_BIAS);
        // SAFETY: uniforms on the program in use (`begin_view`)
        unsafe {
            gl.uniform_1_f32(on_ground.as_ref(), 0.0);
            gl.uniform_1_f32(layer.as_ref(), f32::from(pick.unwrap_or(0)));
            gl.uniform_1_i32(pick_u.as_ref(), i32::from(pick.is_some()));
            gl.uniform_1_f32(slop.as_ref(), if pick.is_some() { circles::PICK_SLOP } else { 0.0 });
        }
        Features::set_uniforms(gl, &circle.features, camera.zoom, pixel_ratio, &sublayer.style, None);
        // The second color is the stroke's, not the color at the end of the tile's zooms
        circle.features.zoom_colors(gl, false);

        for (tile, first) in self.tiles_with_ids() {
            let Some(range) = ranges(tile).filter(|_| tile.shown.1) else {
                continue;
            };

            circle.overlay.begin_batch(frame, tile.origin, &tile.drape);
            // SAFETY: draw with objects owned by this layer and its tile
            unsafe {
                gl.uniform_1_u32(circle.pick_base.as_ref(), first);
                tile.features.bind_textures(gl, false);
                gl.bind_vertex_array(Some(tile.circle_vao));
                gl.bind_buffer(glow::ARRAY_BUFFER, Some(tile.circle_buffer));
                gl::draw_instances(gl, &circles::ATTRIBUTES, circles::STRIDE, 4, &[range]);
            }
        }
        // SAFETY: state set back on the live context
        unsafe { gl.bind_vertex_array(None) };
    }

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
            block.anchor.set_view(gl, view, viewport, 0.0);
            gl.uniform_1_f32(layer.as_ref(), f32::from(pick.unwrap_or(0)));
            gl.uniform_1_i32(pick_u.as_ref(), i32::from(pick.is_some()));
            gl.uniform_1_i32(linked.as_ref(), 0);
            gl.uniform_1_f32(linked_max.as_ref(), 0.0);
            gl.uniform_1_i32(block.facades.as_ref(), i32::from(self.facades));
            block.projection.set(gl, view);
        }
        Features::set_uniforms(gl, &block.features, camera.zoom, pixel_ratio, style, None);
        block.features.zoom_colors(gl, true);

        let [atlas_size, pattern_zoom, origin_at, zoom_fraction] = &block.patterns;

        bind_atlas(frame, extrusions::BLOCK_PATTERN_UNIT, atlas_size.as_ref());
        let whole = set_pattern_zoom(frame, pattern_zoom.as_ref(), zoom_fraction.as_ref());

        // Tiles out of view are skipped (their features still count for the picking ids)
        for (tile, first) in self.tiles_with_ids() {
            let Some((start, end)) = tile.block_ranges.get(s).copied().filter(|r| tile.shown.2 && r.1 > r.0) else {
                continue;
            };

            block.anchor.set_origin(gl, view, tile.origin);
            // SAFETY: a uniform of the program in use
            unsafe { gl.uniform_4_f32_slice(origin_at.as_ref(), &pattern_origin(tile.origin, whole)) };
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
        let translucent = style.translucent() || self.tiles.values().any(|t| t.features.zoom_colors_translucent());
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
                    let night_u = &self.windows.night;

                    // SAFETY: uniforms of the windows' program (in use once `draw_blocks_with` has begun)
                    unsafe { gl.use_program(Some(self.windows.program)) };
                    // SAFETY: as above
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

#[cfg(test)]
mod tests {
    use super::*;

    fn translated(translate: [f32; 2], translate_viewport: bool) -> Sublayer {
        Sublayer {
            kind: Kind::Fill,
            dash: [0.0; 4],
            cap: 0,
            join: 0,
            miter_limit: 2.0,
            lit: false,
            translate,
            translate_viewport,
            patterned: false,
            style: LayerStyle::default(),
        }
    }

    #[test]
    fn the_picking_undoes_a_translation_where_it_was_drawn() {
        let m = DVec2::new(0.5, 0.5);
        // 512 CSS pixels at zoom 0: the whole world
        let close = |a: DVec2, b: DVec2| (a - b).length() < 1e-12;

        // Anchored to the map: east by 128 pixels, whatever the bearing
        let map = translated([128.0, 0.0], false);

        assert!(close(map.untranslated(m, 0.0, 90.0), DVec2::new(0.25, 0.5)));
        // Anchored to the viewport: right on the screen, south once the camera looks east (bearing 90)
        let viewport = translated([128.0, 0.0], true);

        assert!(close(viewport.untranslated(m, 0.0, 0.0), DVec2::new(0.25, 0.5)));
        assert!(close(viewport.untranslated(m, 0.0, 90.0), DVec2::new(0.5, 0.25)));
        // Half as far in Mercator one zoom in
        assert!(close(map.untranslated(m, 1.0, 0.0), DVec2::new(0.375, 0.5)));
    }
}
