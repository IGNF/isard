//! Extrusion layer: polygons raised into blocks (buildings), with depth, lit by the side they face and darker towards
//! their foot (`MapLibre`'s vertical gradient). Each block takes its feature's color, or its value through the layer's
//! ramp: water at a building, or the travel time to it read from a network layer's node values (two nodes and the
//! cost from each, per building), so that the buildings recolor with the network in the same frame, at no cost.
//!
//! The geometry comes in batches, added and removed by key: the tiles of a tiled source (one batch per tile, the
//! application loading them), or one batch for all. Each batch has its own feature textures; the ramp and the
//! layer-wide style are shared. In relief, a wall's foot stands on the ground under it and the roof at the given height
//! over the ground at the block's centroid. A translucent layer is drawn in two passes, depth then color, so that each
//! pixel shows its nearest face only.
//!
//! The blocks of a batch are sorted by square of a grid over their centroids (`geo::mesh::shapes::chunk_blocks`), each one's
//! triangles together: only the squares in view are drawn, a batch of a whole city as a tile's.

use crate::engine::Engine;
use crate::layer::{Frame, Layer};
use crate::render::drape::{self, DRAPE_MARGIN, Drape, DrapeUniforms};
use crate::render::features::{FeatureUniforms, Features, LayerStyle, Layout, fills};
use crate::render::gl::{self, DepthState, Objects, Projection, bytes, unit};
use crate::render::network::NetworkLayer;
use crate::render::overlay::{self, ANCHOR, Anchor};
use geo::mesh::pieces::{Grid, Look, Visible};
use geo::mesh::shapes::{self, Polygons};
use glam::DVec2;
use glow::HasContext;
use std::collections::BTreeMap;
use wasm_bindgen::prelude::*;

/// The vertex shader of an extrusion program (after the projection, the drape, the anchor and the feature styles):
/// also the vector tiles' blocks
pub(crate) const VERTEX: &str = r"
// The same depth in every program of the blocks: their lights at night are drawn on the very surfaces drawn
// (`gl::lights_on_drawn`)
invariant gl_Position;
uniform uint u_pick_base;
// Colored by a network's node values: two nodes and the costs to reach the block from them (RGBA32F per feature)
uniform bool u_linked;
uniform highp sampler2D u_anchors;
uniform highp sampler2D u_network;
uniform float u_linked_max;
layout(location = 0) in vec2 a_offset;
layout(location = 1) in vec2 a_centroid;
layout(location = 2) in uint a_feature;
// 0: foot of a wall, 1: top of a wall, 2: roof, 3: gable wall
layout(location = 3) in float a_level;
layout(location = 4) in float a_shade;
layout(location = 5) in float a_along;
// How far under its roof's top the vertex lies, how high its roof stands (metres; 0, 0: flat)
layout(location = 6) in vec2 a_roof;
flat out vec4 v_color;
flat out uint v_id;
out float v_shade;
// 0 at the foot of the walls, 1 at their top and over the roof
out float v_level;
// 1 on the roof, 0 on the walls (the windows and the patterns' walls)
out float v_roof;
// For the lit windows at night: where the building stands (a cell of some 40 m), its base and height, the distance
// along its wall (metres)
flat out vec2 v_place;
flat out vec2 v_heights;
out float v_along;
// 1 for a landmark (a vector tile's building holding a theatre, a museum, a church…: its style's zoom range's third
// number): no office windows, floodlit at night
flat out float v_landmark;

#ifdef PATTERNS
// The vector tiles' blocks: a feature's pattern (`fill-extrusion-pattern`) from the icon atlas, its place there in its
// second color, its image pixels per CSS pixel in its zoom range's fourth number (0: none; its color then gives its
// opacity alone)
uniform vec2 u_atlas_size;
// The batch's origin in CSS pixels of the world at the whole zoom under the camera's and at the next (modulo 65536)
uniform vec4 u_pattern_origin;
flat out vec4 v_pattern;
flat out float v_pattern_ratio;
// Where the pixel lies, in CSS pixels of the world at the two zooms: on the ground (the roofs), along the wall and up it
out vec4 v_pattern_at;
out vec4 v_wall_at;
#endif

float node(float i) {
  uint k = uint(i);
  float t = texelFetch(u_network, table_texel(k), 0).r;
  return t >= 0.0 && t < 1e29 ? t : 1e30;
}

void main() {
  uint f = a_feature;
  float height = feature_size(f, 0u);
  float base = feature_size(f, 1u);
  float value = 1e30;
  if (u_linked) {
    vec4 a = texelFetch(u_anchors, table_texel(f), 0);
    value = min(node(a.x) + a.z, node(a.y) + a.w);
    if (value > u_linked_max) value = 1e30;
  } else {
    value = texelFetch(u_values, table_texel(f), 0).r;
  }
  // Through the ramp by its value, else its color (following the zoom for the vector tiles' blocks)
  v_color = ramp_color(u_ramp_range.z > 0.5 ? style_texel(f, 0u) : feature_color(f, 0u), value);
  v_color.a *= layer_opacity();
  v_landmark = 0.0;
#ifdef PATTERNS
  v_landmark = style_texel(f, 5u).z;
  v_pattern_ratio = u_atlas_size.x > 0.0 ? style_texel(f, 5u).w : 0.0;
  v_pattern = style_texel(f, STYLE_TEXELS - 1u);
  if (v_pattern_ratio > 0.0) v_color = vec4(1.0, 1.0, 1.0, style_texel(f, 0u).a * layer_opacity());
#endif
  if (!feature_visible(f) || height <= 0.0) { gl_Position = vec4(2.0, 2.0, 2.0, 1.0); return; }
  vec2 merc = u_origin + a_offset;
  // The roof within the building, at most half of its height over its base; the walls up to it
  float roof = min(a_roof.y, 0.5 * max(height - base, 0.0));
  float squeeze = a_roof.y > 0.0 ? roof / a_roof.y : 0.0;
  float top = height - roof;
  float over = a_level > 1.5 ? height - a_roof.x * squeeze : a_level > 0.5 ? top : base;
  // The foot on the ground under it, the walls' top and the roof over the ground at the centroid
  float h = a_level > 0.5 ? altitude(u_origin + a_centroid) + over : altitude(merc) + base;
  gl_Position = u_matrix * vec4(project_up(plane_of(a_offset), merc, h), 1.0);
  v_shade = a_shade;
  v_level = min(a_level, 1.0);
  v_roof = a_level > 1.5 && a_level < 2.5 ? 1.0 : 0.0;
  v_id = u_pick_base + f + 1u;
  v_place = mod(floor((u_origin + a_centroid) * 1048576.0), 4096.0);
  v_heights = vec2(base, top);
  // Mercator to metres at its latitude
  float metres = u_body.x * cos(atan(sinh(3.1415927 * (1.0 - 2.0 * merc.y))));
  v_along = a_along * metres;
#ifdef PATTERNS
  v_pattern_at = pattern_place(a_offset, u_pattern_origin);
  // Up the wall from its foot, in the same pixels as along it
  vec2 wall = vec2(a_along, (over - base) / metres) * pattern_world();
  v_wall_at = vec4(wall, wall * 2.0);
#endif
}";

/// GLSL of the fragment shaders of the blocks: a wall's windows, a grid of bays (3 m) and floors (3.2 m) along the wall
/// and up from its foot (`v_along`, `v_heights`), the same by day (the facades, glass) and at night (the lit windows)
pub(crate) const FACADE: &str = r"
flat in vec2 v_place;
flat in vec2 v_heights;
in float v_level;
in float v_along;
flat in float v_landmark;

float hash(vec3 p) {
  p = fract(p * vec3(0.1031, 0.1030, 0.0973));
  p += dot(p, p.yxz + 33.33);
  return fract((p.x + p.y) * p.z);
}

// How much of a window covers this point of a wall, its edges smoothed over a pixel; its bay and floor (`id`), how
// far up the wall (metres) and how near (`near`: 0 as the windows shrink to `fade.y` of a bay a pixel, from `fade.x`,
// where they would shimmer)
float window_at(out vec2 id, out float metres, out float near, vec2 fade) {
  metres = mix(v_heights.x, v_heights.y, v_level) - v_heights.x;
  vec2 cell = vec2(v_along / 3.0, metres / 3.2);
  id = floor(cell);
  vec2 f = fract(cell);
  float edge = 0.5 * max(fwidth(cell.x), fwidth(cell.y));
  near = 1.0 - smoothstep(fade.x, fade.y, edge);
  // None past the top of the wall
  if (metres > v_heights.y - v_heights.x - 0.5) return 0.0;
  return smoothstep(0.25 - edge, 0.25 + edge, f.x) * smoothstep(0.75 + edge, 0.75 - edge, f.x)
    * smoothstep(0.3 - edge, 0.3 + edge, f.y) * smoothstep(0.8 + edge, 0.8 - edge, f.y);
}
";

/// The fragment shader of the lit windows at night, drawn added over the blocks once the night has darkened the
/// frame: floors of 3.2 metres, bays of 3 metres along each wall (counted along its line from a fixed point: they
/// stay on the wall as the view moves and in any tile), about one window in three lit, the same ones from frame to
/// frame (a hash of the floor, the bay and where the building stands)
pub(crate) const WINDOWS: &str = r"
// How dark the night is (0 to 1)
uniform float u_night;
in float v_roof;
in float v_shade;
out vec4 color;

void main() {
  if (u_night <= 0.0) discard;
  // A landmark floodlit: warm light from the foot of its walls fading up them, each face as lit as it faces the
  // lights (its shade), its roof in their glow
  if (v_landmark > 0.5) {
    float up = clamp(v_level, 0.0, 1.0);
    float light = v_roof > 0.5 ? 0.2 : mix(1.5, 0.35, sqrt(up)) * (0.55 + (v_shade - 0.72) * 2.5);
    color = vec4(vec3(1.0, 0.74, 0.4) * light * u_night, 0.0);
    return;
  }
  // The roofs and the gables have none
  if (v_roof > 0.5 || v_level > 0.999) discard;
  vec2 id;
  float metres, near;
  // Bright points on the dark walls: faded sooner than the glass by day (from bays of 6 pixels to 2), smaller they
  // would sparkle as the view moves; farther, a faint even glow where they are (thousands of windows would add up
  // into a glare)
  float window = window_at(id, metres, near, vec2(0.08, 0.25));
  float lit = step(0.66, hash(vec3(id.x + 0.37 * v_place.y, id.y, v_place.x)));
  // Not the ground floor's shop fronts, none past the top of the wall
  float floors = step(3.2, metres) * step(metres, v_heights.y - v_heights.x - 0.5);
  float a = window * lit * step(1.0, id.y) * near * u_night;
  float glow = 0.035 * floors * (1.0 - near) * u_night;
  if (a + glow <= 0.01) discard;
  // Warm light, some windows bluer (screens), drawn with additive blending
  vec3 warm = vec3(1.0, 0.78, 0.45);
  vec3 tint = mix(warm, vec3(0.75, 0.85, 1.0), step(0.85, hash(vec3(id.yx, v_place.x + 7.0 * v_place.y))));
  color = vec4((tint * a + warm * glow) * 0.85, 0.0);
}";

/// The fragment shader of an extrusion program
pub(crate) const FRAGMENT: &str = r"
uniform float u_layer;
uniform bool u_pick;
// The walls' windows drawn (`FACADE`)
uniform bool u_facades;
flat in vec4 v_color;
flat in uint v_id;
in float v_shade;
in float v_roof;
out vec4 color;
#ifdef PATTERNS
in vec4 v_pattern_at;
in vec4 v_wall_at;
#endif

void main() {
  if (u_pick) {
    color = pick_color(v_id, u_layer);
    return;
  }
  vec4 c = v_color;
#ifdef PATTERNS
  // Its pattern on the roofs as on the ground, on the walls along them and up
  if (v_pattern_ratio > 0.0) {
    vec4 p = pattern_faded(v_roof > 0.5 ? v_pattern_at : v_wall_at);
    c = vec4(p.rgb, p.a * v_color.a);
  }
#endif
  // Darker towards the foot of the walls (the roofs, at level 1 all over, are not)
  float gradient = mix(0.82, 1.0, clamp(v_level, 0.0, 1.0));
  vec3 rgb = c.rgb * v_shade * gradient;
  // A landmark's walls have no office windows
  if (u_facades && v_landmark < 0.5 && v_roof < 0.5 && v_level < 0.999) {
    vec2 id;
    float metres, near;
    float window = window_at(id, metres, near, vec2(0.25, 0.5));
    // Glass, some panes lighter (the sky in them) or darker (blinds), lit by the side the wall faces; far away, the
    // quarter of the wall the windows cover as an even tone
    vec3 glass = mix(vec3(0.2, 0.25, 0.32), vec3(0.45, 0.52, 0.62), hash(vec3(id.yx + 3.0, v_place.x + v_place.y)));
    rgb = mix(rgb, glass * (0.55 + 0.45 * v_shade), 0.8 * mix(0.25, window, near));
  }
  color = vec4(rgb, c.a);
}";

gl::uniform_struct! {
    /// Uniforms of a block program (besides the anchor, the projection, the drape and the feature styles)
    pub(crate) struct BlockUniforms {
        pick_base: "u_pick_base",
        linked: "u_linked",
        anchors: "u_anchors",
        network: "u_network",
        linked_max: "u_linked_max",
        layer: "u_layer",
        pick: "u_pick",
        /// The windows': how dark the night is
        night: "u_night",
        atlas: "u_atlas",
        /// The blocks': whether their walls show their windows (`FACADE`)
        facades: "u_facades",
    }
}

gl::uniform_struct! {
    /// The vector tiles' patterns (`PATTERNS`; none in the other programs): the atlas's size, the whole zoom, the batch's
    /// origin, the fraction of the zoom
    pub(crate) struct PatternUniforms {
        atlas_size: "u_atlas_size",
        pattern_zoom: "u_pattern_zoom",
        pattern_origin: "u_pattern_origin",
        zoom_fraction: "u_zoom_fraction",
    }
}

/// Highest block above its ground, metres, to bound the batches in view (the tallest towers are lower)
pub(crate) const MAX_HEIGHT: f64 = 1000.0;

/// Texture units of the anchors and the network values
pub(crate) const ANCHORS_UNIT: u32 = unit::OWN[0];
pub(crate) const NETWORK_UNIT: u32 = unit::OWN[1];
/// Texture unit of the vector tiles' patterns (the icon atlas)
pub(crate) const BLOCK_PATTERN_UNIT: u32 = unit::OWN[2];

struct Batch {
    features: Features,
    vao: glow::VertexArray,
    vertices: glow::Buffer,
    indices: glow::Buffer,
    count: i32,
    origin: DVec2,
    min: DVec2,
    max: DVec2,
    anchors: Option<glow::Texture>,
    drape: Drape,
    /// The grid its blocks are sorted by, the first index of each square (and the end), how far a block reaches out
    /// of its centroid (Mercator)
    grid: Grid,
    start: Vec<u32>,
    reach: f64,
    /// The squares in view and their indices, kept from frame to frame
    visible: Visible,
}

impl Batch {
    fn delete(&self, gl: &glow::Context) {
        // SAFETY: objects owned by this batch, not used afterwards
        unsafe {
            gl.delete_vertex_array(self.vao);
            gl.delete_buffer(self.vertices);
            gl.delete_buffer(self.indices);

            if let Some(anchors) = self.anchors {
                gl.delete_texture(anchors);
            }
        }
        self.features.delete(gl);
        self.drape.delete(gl);
    }
}

/// Uploads a batch's blocks into its buffers and sets up its vertex array: offset and centroid (vec2 each), feature,
/// level (foot 0, roof 1) and shade (`shapes::Block`)
fn upload_blocks(
    gl: &glow::Context,
    vao: glow::VertexArray,
    buffers: (glow::Buffer, glow::Buffer),
    blocks: &shapes::Blocks,
) {
    upload_block_bytes(gl, vao, buffers, bytes(&blocks.vertices), &blocks.indices);
}

/// Uploads blocks given as bytes (`shapes::Block`, as the vector tiles' come) and their triangles, and sets up the
/// vertex array as `upload_blocks`
pub(crate) fn upload_block_bytes(
    gl: &glow::Context,
    vao: glow::VertexArray,
    buffers: (glow::Buffer, glow::Buffer),
    vertex_bytes: &[u8],
    triangles: &[u32],
) {
    upload_block_parts(gl, vao, buffers, (vertex_bytes, vertex_bytes.len()), triangles);
}

/// As `upload_block_bytes`, the vertex buffer made `size` bytes long and only its first bytes (`first`) uploaded: the
/// rest by `gl.buffer_sub_data` later (a large tile's blocks over several frames)
pub(crate) fn upload_block_parts(
    gl: &glow::Context,
    vao: glow::VertexArray,
    (vertices, indices): (glow::Buffer, glow::Buffer),
    (first, size): (&[u8], usize),
    triangles: &[u32],
) {
    // SAFETY: state setup and uploads of objects owned by the caller on the live context
    unsafe {
        gl.bind_vertex_array(Some(vao));
        gl.bind_buffer(glow::ARRAY_BUFFER, Some(vertices));
        if first.len() == size {
            gl.buffer_data_u8_slice(glow::ARRAY_BUFFER, first, glow::STATIC_DRAW);
        } else {
            gl.buffer_data_size(glow::ARRAY_BUFFER, size as i32, glow::STATIC_DRAW);
            gl.buffer_sub_data_u8_slice(glow::ARRAY_BUFFER, 0, first);
        }

        let stride = size_of::<shapes::Block>() as i32;

        // The attributes of a fill's vertex, then the shade, the distance along the wall and the roof
        fills::shape_attributes(gl, stride);
        gl.enable_vertex_attrib_array(4);
        gl.vertex_attrib_pointer_f32(4, 1, glow::FLOAT, false, stride, 24);
        gl.enable_vertex_attrib_array(5);
        gl.vertex_attrib_pointer_f32(5, 1, glow::FLOAT, false, stride, 28);
        gl.enable_vertex_attrib_array(6);
        gl.vertex_attrib_pointer_f32(6, 2, glow::FLOAT, false, stride, 32);
        gl.bind_buffer(glow::ELEMENT_ARRAY_BUFFER, Some(indices));
        gl.buffer_data_u8_slice(glow::ELEMENT_ARRAY_BUFFER, bytes(triangles), glow::STATIC_DRAW);
        gl.bind_vertex_array(None);
    }
}

/// The block program (an extrusion layer's, or its lit windows') and its uniforms
pub(crate) struct BlockProgram {
    pub(crate) program: glow::Program,
    pub(crate) uniforms: BlockUniforms,
    pub(crate) patterns: PatternUniforms,
    pub(crate) anchor: Anchor,
    pub(crate) projection: Projection,
    pub(crate) drape: DrapeUniforms,
    pub(crate) features: FeatureUniforms,
}

impl BlockProgram {
    /// The program of `fragment` over the extrusion layer's vertex shader, and its uniforms
    pub(crate) fn new(objects: &mut Objects, gl: &glow::Context, layout: &str, fragment: &str) -> Result<Self, String> {
        let program = objects.program(
            &gl::vertex_shader(&[gl::PROJECT, drape::ALTITUDE, ANCHOR, layout, VERTEX]),
            &gl::fragment_shader(&[FACADE, fragment]),
        )?;
        let uniforms = BlockUniforms::locate(gl, program);

        gl::sampler_units(
            gl,
            program,
            &[
                (uniforms.anchors.as_ref(), ANCHORS_UNIT),
                (uniforms.network.as_ref(), NETWORK_UNIT),
                (uniforms.atlas.as_ref(), BLOCK_PATTERN_UNIT),
            ],
        );

        Ok(Self {
            program,
            uniforms,
            patterns: PatternUniforms::locate(gl, program),
            anchor: Anchor::new(gl, program),
            projection: Projection::new(gl, program),
            drape: DrapeUniforms::new(gl, program),
            features: FeatureUniforms::new(gl, program),
        })
    }

    /// Puts the program in use for a frame: the view, the picking pass (`pick`: this layer number), the linked
    /// network's highest value, the walls' windows (`facades`)
    pub(crate) fn begin(&self, frame: &Frame, pick: Option<u8>, linked_max: f32, facades: bool) {
        let &Frame {
            gl,
            camera,
            view,
            pixel_ratio,
            ..
        } = frame;
        let u = &self.uniforms;

        // SAFETY: uniforms on the program put in use
        unsafe {
            gl.use_program(Some(self.program));
            self.anchor
                .set_view(gl, view, (camera.width * pixel_ratio, camera.height * pixel_ratio), 0.0);
            gl.uniform_1_f32(u.layer.as_ref(), f32::from(pick.unwrap_or(0)));
            gl.uniform_1_i32(u.pick.as_ref(), i32::from(pick.is_some()));
            gl.uniform_1_f32(u.linked_max.as_ref(), linked_max);
            gl.uniform_1_i32(u.facades.as_ref(), i32::from(facades));
            self.projection.set(gl, view);
        }
    }
}

/// An extrusion layer: its batches (by key) of blocks, with their own feature textures, and the program and ramp they
/// share
pub struct ExtrusionLayer {
    block: BlockProgram,
    /// The lit windows at night
    windows: BlockProgram,
    batches: BTreeMap<u32, Batch>,
    /// Shared by the batches
    pub layer: LayerStyle,
    ramp: Option<(Vec<u8>, f32, f32)>,
    /// The network whose node values color the blocks: its id, its values texture, the highest value shown
    link: Option<(u32, glow::Texture, f32)>,
    /// Its walls show their windows (`setFacades`)
    pub facades: bool,
}

impl ExtrusionLayer {
    /// An empty layer: no batch until `set_batch`
    pub fn new(gl: &glow::Context) -> Result<Self, String> {
        // Everything created is deleted again if a step fails
        let mut objects = Objects::new(gl);
        let layout = crate::render::features::glsl(Layout::EXTRUSION);
        let block = BlockProgram::new(&mut objects, gl, &layout, FRAGMENT)?;
        let windows = BlockProgram::new(&mut objects, gl, &layout, WINDOWS)?;

        objects.keep();

        Ok(Self {
            block,
            windows,
            batches: BTreeMap::new(),
            layer: LayerStyle::default(),
            ramp: None,
            link: None,
            facades: false,
        })
    }

    /// Adds or replaces the batch `key`: polygons and the feature of each, `feature_count` features, their `roofs`
    pub fn set_batch(
        &mut self,
        gl: &glow::Context,
        key: u32,
        polygons: &Polygons,
        feature: &[u32],
        feature_count: usize,
        roofs: shapes::Roofs,
    ) -> Result<(), String> {
        let others: usize = self
            .batches
            .iter()
            .filter(|(k, _)| **k != key)
            .map(|(_, b)| b.features.count)
            .sum();

        overlay::pick_ids_fit(others + feature_count, "extrusion layer");

        let (min, max) = overlay::bounds(polygons.points).unwrap_or((DVec2::ZERO, DVec2::ZERO));
        let origin = (min + max) / 2.0;
        let mut blocks = shapes::extrude_in(polygons, origin, None, roofs);
        let chunks = shapes::chunk_blocks(&mut blocks);

        // Polygon numbers to features
        for v in &mut blocks.vertices {
            v.feature = feature.get(v.feature as usize).copied().unwrap_or(u32::MAX);
        }

        // Everything created is deleted again if a step fails
        let mut objects = Objects::new(gl);
        let vao = objects.vertex_array()?;
        let vertices = objects.buffer()?;
        let indices = objects.buffer()?;
        let mut features = Features::new(gl, feature_count, Layout::EXTRUSION)?;

        objects.keep();
        features.set_ramp(gl, self.ramp.as_ref().map(|(rgba, lo, hi)| (rgba.as_slice(), *lo, *hi)));

        upload_blocks(gl, vao, (vertices, indices), &blocks);

        let batch = Batch {
            features,
            vao,
            vertices,
            indices,
            count: blocks.indices.len() as i32,
            origin,
            min,
            max,
            anchors: None,
            drape: Drape::new(),
            grid: chunks.grid,
            start: chunks.start,
            reach: chunks.reach,
            visible: Visible::default(),
        };

        if let Some(old) = self.batches.insert(key, batch) {
            old.delete(gl);
        }

        Ok(())
    }

    /// Removes the batch `key` and deletes its GL objects (nothing if there is none)
    pub fn remove_batch(&mut self, gl: &glow::Context, key: u32) {
        if let Some(old) = self.batches.remove(&key) {
            old.delete(gl);
        }
    }

    /// The feature textures of one batch, or of all
    pub fn features(&mut self, key: Option<u32>) -> Vec<&mut Features> {
        match key {
            Some(key) => self
                .batches
                .get_mut(&key)
                .map(|b| &mut b.features)
                .into_iter()
                .collect(),
            None => self.batches.values_mut().map(|b| &mut b.features).collect(),
        }
    }

    /// Ramp of every batch, present and future
    pub fn set_ramp(&mut self, gl: &glow::Context, ramp: Option<(&[u8], f32, f32)>) {
        self.ramp = ramp.map(|(rgba, lo, hi)| (rgba.to_vec(), lo, hi));

        for b in self.batches.values_mut() {
            b.features.set_ramp(gl, ramp);
        }
    }

    /// Per feature of batch `key`: the two network nodes and the costs from them (4 floats per feature)
    pub fn set_anchors(&mut self, gl: &glow::Context, key: u32, anchors: &[f32]) -> Result<(), String> {
        let Some(batch) = self.batches.get_mut(&key) else {
            return Ok(());
        };
        let n = batch.features.count;
        let mut padded = vec![0f32; n * 4];

        for (i, a) in anchors.as_chunks::<4>().0.iter().take(n).enumerate() {
            padded[i * 4..i * 4 + 4].copy_from_slice(a);
        }

        let texture = if let Some(texture) = batch.anchors {
            texture
        } else {
            let texture = gl::table_texture(gl, glow::RGBA32F, n)?;

            batch.anchors = Some(texture);

            texture
        };

        gl::upload_into(gl, texture, glow::RGBA32F, bytes(&padded), n);

        Ok(())
    }

    /// How a batch looks for its squares in view: its blocks stand on the relief, up to `MAX_HEIGHT` above it, and
    /// reach `reach` out of their centroids
    fn look(frame: &Frame, batch: &Batch) -> Look {
        let (view, relief) = (frame.view, frame.relief);
        let (low, high) = overlay::heights(view, relief);
        let heights = (
            low,
            high + MAX_HEIGHT * view.vertical * f64::from(relief.map_or(1.0, |(_, e)| e)),
        );

        (heights, overlay::shift(batch.origin, view), batch.reach, true)
    }

    /// Draws the squares in view of each batch (worked out by `draw`; anew for the picking pass if the view changed)
    fn draw_blocks(&self, frame: &Frame, pick: Option<u8>) {
        self.draw_blocks_with(&self.block, frame, pick);
    }

    /// Draws the batches as `draw_blocks` with `program` (the blocks', or their windows')
    fn draw_blocks_with(&self, program: &BlockProgram, frame: &Frame, pick: Option<u8>) {
        let &Frame {
            gl,
            camera,
            view,
            pixel_ratio,
            relief,
            ..
        } = frame;
        let BlockUniforms { pick_base, linked, .. } = &program.uniforms;

        program.begin(frame, pick, self.link.map_or(0.0, |(_, _, max)| max), self.facades);
        // SAFETY: draws with objects owned by this layer (and the linked network's values texture)
        unsafe {
            gl.active_texture(glow::TEXTURE0 + NETWORK_UNIT);
            gl.bind_texture(glow::TEXTURE_2D, self.link.map(|(_, t, _)| t));

            let mut base = 0u32;

            for batch in self.batches.values() {
                let first = base;

                // Batches out of view are skipped (their features still count for the picking ids)
                base = base.wrapping_add(batch.features.count as u32);
                if batch.count == 0 {
                    continue;
                }

                let ranges = if pick.is_some() {
                    overlay::pick_ranges(
                        &batch.visible,
                        &batch.grid,
                        &batch.start,
                        view,
                        Self::look(frame, batch),
                    )
                } else {
                    std::borrow::Cow::Borrowed(batch.visible.ranges())
                };

                if ranges.is_empty() {
                    continue;
                }
                program.anchor.set_origin(gl, view, batch.origin);
                gl.uniform_1_u32(pick_base.as_ref(), first);

                let is_linked = self.link.is_some() && batch.anchors.is_some();

                gl.uniform_1_i32(linked.as_ref(), i32::from(is_linked));
                gl.active_texture(glow::TEXTURE0 + ANCHORS_UNIT);
                gl.bind_texture(glow::TEXTURE_2D, batch.anchors);
                gl.active_texture(glow::TEXTURE0);
                batch.drape.bind(gl, &program.drape, relief);
                batch.features.bind(gl, &program.features, camera.zoom, pixel_ratio);
                gl.bind_vertex_array(Some(batch.vao));

                for &(first, end) in ranges.iter() {
                    gl.draw_elements(
                        glow::TRIANGLES,
                        (end - first) as i32,
                        glow::UNSIGNED_INT,
                        first as i32 * 4,
                    );
                }
            }
            gl.bind_vertex_array(None);
        }
    }

    fn shows(&self, zoom: f64) -> bool {
        !self.batches.is_empty() && self.layer.shows(zoom)
    }
}

impl Layer for ExtrusionLayer {
    fn draw(&mut self, frame: &Frame) -> bool {
        if !self.shows(frame.camera.zoom) {
            return false;
        }
        for batch in self.batches.values_mut() {
            batch.features.layer = self.layer;
            if let Some((source, _)) = frame.relief {
                let pad = DVec2::splat(DRAPE_MARGIN);

                batch.drape.update(frame.gl, batch.min - pad, batch.max + pad, source);
            }

            let look = Self::look(frame, batch);

            batch.visible.update(&batch.grid, &batch.start, frame.view, look);
        }

        let gl = frame.gl;
        // A translucent color too (a feature's, or the ramp's): the faces behind would show through
        let translucent = self.layer.translucent() || self.batches.values().any(|b| b.features.colors_translucent());
        let depth = DepthState::solid(gl);

        if translucent {
            // Depth first: then each pixel is colored by its nearest face only
            // SAFETY: state changes on the live context, set back below and by the guard
            unsafe { gl.color_mask(false, false, false, false) };
            self.draw_blocks(frame, None);

            // SAFETY: state changes on the live context (the colors written again, only where the depth just drawn is),
            // set back by the guard
            unsafe {
                gl.color_mask(true, true, true, true);
                gl.depth_func(glow::EQUAL);
                gl.depth_mask(false);
            }
        }
        self.draw_blocks(frame, None);
        drop(depth);

        false
    }

    fn pickable(&self) -> bool {
        true
    }

    fn draw_lights(&self, frame: &Frame, night: f32) {
        if !self.shows(frame.camera.zoom) {
            return;
        }

        let gl = frame.gl;
        let night_u = &self.windows.uniforms.night;

        gl::begin_lights(gl);
        gl::lights_on_drawn(gl);
        // SAFETY: uniforms of the windows' program
        unsafe {
            gl.use_program(Some(self.windows.program));
            gl.uniform_1_f32(night_u.as_ref(), night);
        }
        self.draw_blocks_with(&self.windows, frame, None);
        gl::end_lights(gl);
    }

    fn draw_depth(&self, frame: &Frame) {
        // The picking pass's geometry: its colors are not written
        self.draw_pick(frame, 0);
    }

    fn draw_pick(&self, frame: &Frame, layer: u8) {
        if !self.shows(frame.camera.zoom) {
            return;
        }

        // The blocks hide one another and what is drawn after them, and are hidden by the hills, as on screen
        let _depth = DepthState::solid(frame.gl);

        self.draw_blocks(frame, Some(layer));
    }

    fn forget(&mut self, id: u32) {
        if self.link.is_some_and(|(network, _, _)| network == id) {
            self.link = None;
        }
    }

    fn delete(&mut self, gl: &glow::Context) {
        for batch in self.batches.values() {
            batch.delete(gl);
        }
        // SAFETY: programs owned by this layer, not used afterwards
        unsafe {
            gl.delete_program(self.block.program);
            gl.delete_program(self.windows.program);
        }
    }
}

#[wasm_bindgen]
impl Engine {
    /// An empty extrusion layer: its blocks come in batches (`setExtrusionBatch`)
    ///
    /// # Errors
    ///
    /// Throws (to JavaScript) when a WebGL object cannot be created or a shader fails to compile (the error carries its
    /// info log)
    #[wasm_bindgen(js_name = addExtrusions)]
    pub fn add_extrusions(&mut self) -> Result<u32, JsValue> {
        let layer = ExtrusionLayer::new(&self.gl)?;

        Ok(self.add_layer(Box::new(layer)))
    }

    /// Adds or replaces batch `key` of an extrusion layer: polygons as for `addFills`, `feature_count` features (the
    /// feature style gives each its height and base height as its two sizes, metres), each polygon's roof (`Roofs`)
    ///
    /// # Errors
    ///
    /// Throws (to JavaScript) when a WebGL buffer or vertex array of the batch cannot be created, or when
    /// `feature_count` features need a table texture past the GPU's `MAX_TEXTURE_SIZE`
    #[wasm_bindgen(js_name = setExtrusionBatch)]
    #[expect(
        clippy::too_many_arguments,
        reason = "a wasm-bindgen export: its arguments are the JavaScript API"
    )]
    pub fn set_extrusion_batch(
        &mut self,
        id: u32,
        key: u32,
        points: &[f64],
        ring_start: &[u32],
        polygon_start: &[u32],
        feature: &[u32],
        feature_count: usize,
        roofs: &[u8],
        roof_heights: &[f32],
        metres: f64,
    ) -> Result<(), JsValue> {
        let points = overlay::points(points);

        if let Some((layer, gl)) = self.layer_mut::<ExtrusionLayer>(id) {
            let polygons = Polygons {
                points: &points,
                ring_start,
                polygon_start,
            };

            let roofs = shapes::Roofs {
                shapes: roofs,
                heights: roof_heights,
                metres,
                ..shapes::Roofs::default()
            };

            layer.set_batch(gl, key, &polygons, feature, feature_count, roofs)?;
        }

        Ok(())
    }

    /// Whether the buildings of an extrusion layer, or of a vector tiles layer, show their windows on their walls
    #[wasm_bindgen(js_name = setFacades)]
    pub fn set_facades(&mut self, id: u32, on: bool) {
        if let Some((layer, _)) = self.layer_mut::<ExtrusionLayer>(id) {
            layer.facades = on;
        } else if let Some((layer, _)) = self.layer_mut::<crate::render::vectors::VectorLayer>(id) {
            layer.facades = on;
        }
    }

    /// Removes batch `key` of an extrusion layer (nothing if there is none)
    #[wasm_bindgen(js_name = removeExtrusionBatch)]
    pub fn remove_extrusion_batch(&mut self, id: u32, key: u32) {
        if let Some((layer, gl)) = self.layer_mut::<ExtrusionLayer>(id) {
            layer.remove_batch(gl, key);
        }
    }

    /// Colors an extrusion layer by the node values of network layer `network` (undefined: by its own values):
    /// each block takes min(value(A) + cost from A, value(B) + cost from B) from its anchors (`setExtrusionAnchors`),
    /// through the layer's ramp, up to `max` (above: its own color)
    #[wasm_bindgen(js_name = linkExtrusionNetwork)]
    pub fn link_extrusion_network(&mut self, id: u32, network: Option<u32>, max: f32) {
        let values = network.and_then(|n| self.layer::<NetworkLayer>(n).map(|l| (n, l.values_texture())));

        if let Some((layer, _)) = self.layer_mut::<ExtrusionLayer>(id) {
            layer.link = values.map(|(n, texture)| (n, texture, max));
        }
    }

    /// Anchors of batch `key` on the linked network: per feature, node A, node B, cost from A, cost from B
    ///
    /// # Errors
    ///
    /// Throws (to JavaScript) when the batch's features need an anchor texture past the GPU's
    /// `MAX_TEXTURE_SIZE`, or when it cannot be created
    #[wasm_bindgen(js_name = setExtrusionAnchors)]
    pub fn set_extrusion_anchors(&mut self, id: u32, key: u32, anchors: &[f32]) -> Result<(), JsValue> {
        if let Some((layer, gl)) = self.layer_mut::<ExtrusionLayer>(id) {
            layer.set_anchors(gl, key, anchors)?;
        }

        Ok(())
    }
}
