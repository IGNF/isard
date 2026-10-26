//! Fill layer: polygons (holes included) filled per feature (color, or a value through the layer's ramp), with a layer
//! opacity: basins, veils, flood areas, a mask with a hole over the rest of the world.
//!
//! On flat ground the triangles (`geo::mesh::shapes`) are drawn as they are. Over the relief a fill must lie on the ground,
//! hills and valleys alike, at any size: it is drawn as a shadow volume. Each polygon becomes a prism from below the
//! lowest ground to above the highest; the faces of the prisms that lie behind the ground are counted in the stencil
//! (z-fail: back faces add, front faces subtract), which leaves a count on exactly the ground inside a prism; the
//! prisms are then drawn once more, coloring the counted pixels and clearing the count. The cost is a few full-screen
//! passes at worst, whatever the relief, and the edges are exact to the pixel.
//!
//! The triangles are cut along a grid fine enough for the layer (`geo::mesh::shapes::square_for`) and sorted by square,
//! their order kept within a square (triangles of different squares never overlap): only the squares in view are
//! drawn, flat or in relief. On flat ground only the top cap is built and uploaded; the prism is, from the polygons
//! the layer keeps, on its first frame in relief.
//!
//! Picking is done on the CPU: the ground position under the cursor tested against the polygons.

use crate::engine::Engine;
use crate::layer::{Frame, Layer};
use crate::render::features::{FeatureUniforms, Features, Layout};
use crate::render::gl::{self, Objects, Projection, bytes};
use crate::render::overlay;
use geo::mesh::pieces::{self, Grid, Visible};
use geo::mesh::shapes::{self, Mesh, OwnedPolygons, Polygons};
use glam::DVec2;
use glow::HasContext;
use wasm_bindgen::prelude::*;

/// The vertex shader of a fill program (after the feature styles): also the vector tiles' fills
pub(crate) const VERTEX: &str = r"
uniform mat4 u_matrix;
// Camera center, Mercator, in two parts (as the positions)
uniform vec2 u_center_hi;
uniform vec2 u_center_lo;
// Bottom and top of the prisms (metres); 0, 0: flat
uniform vec2 u_heights;
uniform bool u_volume;
layout(location = 0) in vec2 a_hi;
layout(location = 1) in vec2 a_lo;
layout(location = 2) in uint a_feature;
layout(location = 3) in float a_level;
flat out vec4 v_color;

#ifdef PATTERNS
// The vector tiles' fills: a feature's pattern (`fill-pattern`) from the icon atlas (premultiplied): its place there
// (texels: x, y, width, height) in the feature's second style texel, its image pixels per CSS pixel in the third (0:
// none)
uniform highp sampler2D u_atlas;
uniform vec2 u_atlas_size;
// The camera center in CSS pixels of the world at the whole zoom under the camera's and at the next (modulo 65536: the
// patterns anchored to the world, exact around the view; `PATTERN_PLACE`)
uniform vec4 u_pattern_center;
// How far the fill moves on screen (`fill-translate`: clip units, times w)
uniform vec2 u_translate;
flat out vec4 v_pattern;
flat out float v_pattern_ratio;
// Where the pixel lies in CSS pixels of the world at the two zooms
out vec4 v_pattern_at;
// The pattern's average: over the relief where the ground under a pixel is unknown (on the globe)
flat out vec4 v_average;

// The average of a pattern: what a fill over the relief shows (its pixels on the ground unknown there)
vec4 pattern_average(vec4 rect) {
  vec4 sum = vec4(0.0);
  for (int k = 0; k < 16; k++) {
    vec2 t = (vec2(float(k % 4), float(k / 4)) + 0.5) / 4.0;
    sum += texelFetch(u_atlas, ivec2(rect.xy + t * rect.zw), 0);
  }
  sum /= 16.0;
  return vec4(sum.rgb / max(sum.a, 1e-4), sum.a);
}
#endif

void main() {
  uint f = a_feature;
  v_color = feature_color(f, 0u);
  v_color.a *= layer_opacity();
  if (!feature_visible(f)) { gl_Position = vec4(2.0, 2.0, 2.0, 1.0); return; }
  // The offset from the camera center, part by part: exact even for a polygon as large as the world
  vec2 d = (a_hi - u_center_hi) + (a_lo - u_center_lo);
#ifdef PATTERNS
  v_pattern = style_texel(f, 2u);
  v_pattern_ratio = u_atlas_size.x > 0.0 ? style_texel(f, 3u).x : 0.0;
  v_pattern_at = pattern_place(d, u_pattern_center);
  v_average = v_pattern_ratio > 0.0 && u_volume ? pattern_average(v_pattern) : vec4(0.0);
#endif
  vec2 merc = a_hi + a_lo;
  float h = u_volume ? mix(u_heights.x, u_heights.y, a_level) : 0.0;
  vec4 c = u_matrix * vec4(project_up(d * u_world, merc, h), 1.0);
  // The prisms reach past the far plane: kept on it rather than clipped (depth clamp), so that their far faces
  // still count behind the ground
  if (u_volume && c.w > 0.0) c.z = min(c.z, c.w * 0.999999);
#ifdef PATTERNS
  c.xy += u_translate * c.w;
#endif
  gl_Position = c;
}";

/// The fragment shader of a fill program
pub(crate) const FRAGMENT: &str = r"
flat in vec4 v_color;
out vec4 color;
#ifdef PATTERNS
uniform bool u_volume;
uniform vec4 u_pattern_center;
// Over the relief on a flat view: the ground's depth (a depth texture of the screen), what turns a pixel back into the
// local frame, the screen's size (device pixels) and the world's (pixels of the local frame)
uniform bool u_ground;
uniform highp sampler2D u_ground_depth;
uniform mat4 u_inverse;
uniform vec2 u_screen;
uniform float u_world_size;
in vec4 v_pattern_at;
flat in vec4 v_average;
#endif

void main() {
  color = v_color;
#ifdef PATTERNS
  if (v_pattern_ratio > 0.0) {
    vec4 at = v_pattern_at;
    if (u_volume) {
      // The prism's face drawn is not the ground: the ground under the pixel from its depth, or the average
      if (!u_ground) {
        color = vec4(v_average.rgb, v_average.a * v_color.a);
        return;
      }
      vec2 uv = gl_FragCoord.xy / u_screen;
      vec4 p = u_inverse * vec4(uv * 2.0 - 1.0, texture(u_ground_depth, uv).r * 2.0 - 1.0, 1.0);
      vec2 d = p.xy / p.w / u_world_size;
      at = pattern_place(d, u_pattern_center);
    }
    vec4 c = pattern_faded(at);
    color = vec4(c.rgb, c.a * v_color.a);
  }
#endif
}";

gl::uniform_struct! {
    /// Uniforms of a fill program (besides the projection's and the feature styles')
    pub(crate) struct FillUniforms {
        matrix: "u_matrix",
        center_hi: "u_center_hi",
        center_lo: "u_center_lo",
        heights: "u_heights",
        volume: "u_volume",
    }
}

/// Prisms from this far below the body's lowest ground (metres): the chords of the globe sagging under the sphere
/// (-3250 m on the Earth)
const BOTTOM_MARGIN: f64 = 2800.0;
/// …to this high above its highest, times the exaggeration (9400 m on the Earth, above Everest)
const TOP_MARGIN: f64 = 500.0;

/// Altitudes the prisms reach from and to (metres, before exaggeration)
pub(crate) fn prism_range(body: &geo::body::geodesy::Body) -> (f64, f64) {
    (body.relief.0 - BOTTOM_MARGIN, body.relief.1 + TOP_MARGIN)
}

/// Whether a point lies inside a polygon's rings, even-odd (the holes cut out)
pub(crate) fn contains<'a>(rings: impl Iterator<Item = &'a [DVec2]>, p: DVec2) -> bool {
    let mut inside = false;

    for ring in rings {
        let n = ring.len();

        for i in 0..n {
            let (a, b) = (ring[i], ring[(i + 1) % n]);

            if (a.y > p.y) != (b.y > p.y) && p.x < a.x + (p.y - a.y) / (b.y - a.y) * (b.x - a.x) {
                inside = !inside;
            }
        }
    }

    inside
}

/// A polygon as the picking tests it: its feature, its bounds (empty without a point), its rings (`polygon_rings`)
pub(crate) struct Pick {
    /// The feature of the polygon
    pub(crate) feature: u32,
    /// Lower bound of its points (infinite without one)
    pub(crate) min: DVec2,
    /// Upper bound of its points
    pub(crate) max: DVec2,
    /// Its rings among the polygons'
    pub(crate) rings: std::ops::Range<usize>,
}

impl Pick {
    /// Whether `m` lies in the polygon (`polygons`: those it was made from)
    pub(crate) fn holds(&self, polygons: &Polygons, m: DVec2) -> bool {
        m.x >= self.min.x
            && m.y >= self.min.y
            && m.x <= self.max.x
            && m.y <= self.max.y
            && contains(polygons.rings(self.rings.clone()), m)
    }
}

/// The polygons as the picking tests them
pub(crate) fn picks_of(polygons: &Polygons, feature: &[u32]) -> Vec<Pick> {
    shapes::polygon_rings(polygons)
        .enumerate()
        .map(|(p, rings)| {
            let (min, max) = polygons
                .rings(rings.clone())
                .flatten()
                .fold((DVec2::INFINITY, DVec2::NEG_INFINITY), |(a, b), &q| {
                    (a.min(q), b.max(q))
                });

            Pick {
                feature: feature.get(p).copied().unwrap_or(u32::MAX),
                min,
                max,
                rings,
            }
        })
        .collect()
}

/// A fill layer: its triangles sorted by grid square (the top cap, then the prism's bottom cap and walls once in relief)
/// and the GL objects that draw them
pub struct FillLayer {
    /// Per-feature style (color, values) and visibility
    pub features: Features,
    program: glow::Program,
    uniforms: FillUniforms,
    projection: Projection,
    feature_uniforms: FeatureUniforms,
    vao: glow::VertexArray,
    vertices: glow::Buffer,
    indices: glow::Buffer,
    /// Index count of the top cap
    all: i32,
    /// The polygons: tested by the picking, and the prism built from them in relief
    polygons: OwnedPolygons,
    picks: Vec<Pick>,
    /// The side of the squares the triangles are cut along (`shapes::square_for`)
    square: f64,
    /// The prism (the bottom cap and the walls) is uploaded with the top cap: since the first frame in relief
    prism: bool,
    /// The grid the triangles are sorted by, and the first index of each square in the top cap and in the rest (the
    /// bottom cap and the walls, empty without the prism), with the ends
    grid: Grid,
    top_start: Vec<u32>,
    rest_start: Vec<u32>,
    /// The squares in view and their ranges of the top cap, and of the rest, kept from frame to frame
    visible: Visible,
    rest: Vec<(u32, u32)>,
}

impl FillLayer {
    /// Triangulates and uploads the polygons (Mercator 0-1) and the feature of each (index below `feature_count`); the
    /// prism waits for the first frame in relief
    pub fn new(gl: &glow::Context, polygons: &Polygons, feature: &[u32], feature_count: usize) -> Result<Self, String> {
        // Everything created is deleted again if a step fails
        let mut objects = Objects::new(gl);
        let program = objects.program(
            &gl::vertex_shader(&[gl::PROJECT, &Layout::FILL.glsl(), VERTEX]),
            &gl::fragment_shader(&[FRAGMENT]),
        )?;
        let vao = objects.vertex_array()?;
        let vertices = objects.buffer()?;
        let indices = objects.buffer()?;

        // SAFETY: state setup of objects just created on a live context
        unsafe {
            gl.bind_vertex_array(Some(vao));
            gl.bind_buffer(glow::ARRAY_BUFFER, Some(vertices));

            let stride = size_of::<shapes::Vertex>() as i32;

            shape_attributes(gl, stride);
            gl.bind_buffer(glow::ELEMENT_ARRAY_BUFFER, Some(indices));
            gl.bind_vertex_array(None);
        }

        let features = Features::new(gl, feature_count, Layout::FILL)?;

        objects.keep();

        let mut layer = Self {
            features,
            program,
            uniforms: FillUniforms::locate(gl, program),
            projection: Projection::new(gl, program),
            feature_uniforms: FeatureUniforms::new(gl, program),
            vao,
            vertices,
            indices,
            all: 0,
            polygons: OwnedPolygons::default(),
            picks: Vec::new(),
            square: shapes::SQUARE,
            prism: false,
            grid: Grid::over(DVec2::ZERO, DVec2::ZERO, 1.0),
            top_start: vec![0, 0],
            rest_start: vec![0, 0],
            visible: Visible::default(),
            rest: Vec::new(),
        };

        layer.set_geometry(gl, polygons, feature);

        Ok(layer)
    }

    /// Replaces the polygons; `feature`: the feature of each polygon
    pub fn set_geometry(&mut self, gl: &glow::Context, polygons: &Polygons, feature: &[u32]) {
        let (min, max) = overlay::bounds(polygons.points).unwrap_or((DVec2::ZERO, DVec2::ZERO));

        self.square = shapes::square_for(min, max);
        self.polygons = OwnedPolygons::new(polygons);
        self.picks = picks_of(polygons, feature);
        self.upload(gl);
    }

    /// Builds the mesh of the polygons (with the prism once the layer was drawn in relief) and uploads it
    fn upload(&mut self, gl: &glow::Context) {
        let square = self.square;
        let mut mesh: Mesh = shapes::triangulate_with(&self.polygons.as_polygons(), square, self.prism);
        let chunks = shapes::chunk(&mut mesh, square);

        // Polygon numbers to features
        for v in &mut mesh.vertices {
            v.feature = self.picks.get(v.feature as usize).map_or(u32::MAX, |p| p.feature);
        }
        self.grid = chunks.grid;
        self.top_start = chunks.top;
        self.rest_start = chunks.rest;
        self.visible.invalidate();
        // SAFETY: uploads into buffers owned by this layer
        unsafe {
            gl.bind_vertex_array(Some(self.vao));
            gl.bind_buffer(glow::ARRAY_BUFFER, Some(self.vertices));
            gl.buffer_data_u8_slice(glow::ARRAY_BUFFER, bytes(&mesh.vertices), glow::STATIC_DRAW);
            gl.bind_buffer(glow::ELEMENT_ARRAY_BUFFER, Some(self.indices));
            gl.buffer_data_u8_slice(glow::ELEMENT_ARRAY_BUFFER, bytes(&mesh.indices), glow::STATIC_DRAW);
            gl.bind_vertex_array(None);
        }
        self.all = mesh.top as i32;
    }

    fn set_uniforms(&self, frame: &Frame, volume: bool) {
        let &Frame {
            gl,
            camera,
            view,
            pixel_ratio,
            relief,
            ..
        } = frame;
        let FillUniforms {
            matrix,
            center_hi,
            center_lo,
            heights,
            volume: volume_u,
        } = &self.uniforms;
        let ((xh, xl), (yh, yl)) = (overlay::split(camera.center.x), overlay::split(camera.center.y));
        let exaggeration = relief.map_or(1.0, |(_, e)| e);
        let (bottom, top) = prism_range(&view.body);

        // SAFETY: uniforms on the program in use
        unsafe {
            gl.use_program(Some(self.program));
            gl.uniform_matrix_4_f32_slice(matrix.as_ref(), false, &gl::mat4(&view.view_proj));
            gl.uniform_2_f32(center_hi.as_ref(), xh, yh);
            gl.uniform_2_f32(center_lo.as_ref(), xl, yl);
            gl.uniform_2_f32(
                heights.as_ref(),
                bottom as f32 * exaggeration.max(1.0),
                top as f32 * exaggeration.max(1.0),
            );
            gl.uniform_1_i32(volume_u.as_ref(), i32::from(volume));
            self.projection.set(gl, view);
            self.features.bind(gl, &self.feature_uniforms, camera.zoom, pixel_ratio);
            gl.bind_vertex_array(Some(self.vao));
        }
    }
}

/// Draws ranges of the index buffer (first index, end), the vertex array bound by `FillLayer::set_uniforms`
pub(crate) fn draw_ranges(gl: &glow::Context, ranges: &[&[(u32, u32)]]) {
    for &(first, end) in ranges.iter().copied().flatten() {
        // SAFETY: a draw of indices inside the index buffer, the vertex array bound by `set_uniforms`
        unsafe {
            gl.draw_elements(
                glow::TRIANGLES,
                (end - first) as i32,
                glow::UNSIGNED_INT,
                first as i32 * 4,
            );
        }
    }
}

/// The shadow volume: the faces of the prisms behind the ground counted in the stencil (z-fail, back faces add,
/// front faces subtract), then the counted ground colored once per pixel, the count cleared on the way; `draw` draws
/// the prisms (twice). The stencil and depth state set back after
pub(crate) fn draw_volume(gl: &glow::Context, mut draw: impl FnMut()) {
    // SAFETY: state changes on the live context, set back at the end
    unsafe {
        // Count the faces behind the ground
        gl.clear_stencil(0);
        gl.clear(glow::STENCIL_BUFFER_BIT);
        gl.enable(glow::STENCIL_TEST);
        gl.stencil_func(glow::ALWAYS, 0, 0xff);
        gl.stencil_op_separate(glow::BACK, glow::KEEP, glow::INCR_WRAP, glow::KEEP);
        gl.stencil_op_separate(glow::FRONT, glow::KEEP, glow::DECR_WRAP, glow::KEEP);
        gl.color_mask(false, false, false, false);
        gl.enable(glow::DEPTH_TEST);
        gl.depth_func(glow::LESS);
        gl.depth_mask(false);
    }
    draw();
    // SAFETY: state changes on the live context, set back at the end
    unsafe {
        // Color the counted ground, once per pixel
        gl.color_mask(true, true, true, true);
        gl.disable(glow::DEPTH_TEST);
        gl.stencil_func(glow::NOTEQUAL, 0, 0xff);
        gl.stencil_op(glow::ZERO, glow::ZERO, glow::ZERO);
    }
    draw();
    // SAFETY: the stencil test and the depth writes set back on the live context
    unsafe {
        gl.disable(glow::STENCIL_TEST);
        gl.depth_mask(true);
    }
}

impl Layer for FillLayer {
    fn draw(&mut self, frame: &Frame) -> bool {
        if self.all == 0 || !self.features.layer.shows(frame.camera.zoom) {
            return false;
        }

        let volume = frame.relief.is_some();

        if volume && !self.prism {
            self.prism = true;
            self.upload(frame.gl);
        }

        // The squares in view (the prisms of a volume reach through `prism_range`, and their faces past the far plane
        // still count: kept on it); the fills are drawn where they are, on no other copy of the world
        let heights = frame.relief.map_or((0.0, 0.0), |(_, e)| {
            let k = frame.view.vertical * f64::from(e.max(1.0));
            let (bottom, top) = prism_range(&frame.view.body);

            (bottom * k, top * k)
        });
        let mut visible = std::mem::take(&mut self.visible);
        let mut rest = std::mem::take(&mut self.rest);

        visible.update(&self.grid, &self.top_start, frame.view, (heights, 0.0, 0.0, !volume));

        let top = visible.ranges();

        if top.is_empty() {
            self.visible = visible;
            self.rest = rest;

            return false;
        }
        // The bottom caps and the walls too, in relief
        if volume {
            pieces::ranges_into(visible.squares(), &self.rest_start, &mut rest);
        } else {
            rest.clear();
        }

        let gl = frame.gl;

        self.set_uniforms(frame, volume);
        // SAFETY: state changes on the live context, set back at the end
        unsafe { gl.disable(glow::CULL_FACE) };
        if volume {
            draw_volume(gl, || draw_ranges(gl, &[top, &rest]));
        } else {
            draw_ranges(gl, &[top]);
        }
        // SAFETY: the state set back on the live context
        unsafe {
            gl.bind_vertex_array(None);
            gl.enable(glow::CULL_FACE);
        }
        self.visible = visible;
        self.rest = rest;

        false
    }

    fn picks_ground(&self) -> bool {
        self.all > 0
    }

    fn pick_ground(&self, m: DVec2, zoom: f64) -> Option<u32> {
        if !self.features.layer.shows(zoom) {
            return None;
        }

        // The last polygon drawn is on top
        let polygons = self.polygons.as_polygons();

        self.picks
            .iter()
            .rev()
            .find(|p| p.holds(&polygons, m))
            .map(|p| p.feature)
    }

    fn delete(&mut self, gl: &glow::Context) {
        // SAFETY: objects owned by this layer, not used afterwards
        unsafe {
            gl.delete_program(self.program);
            gl.delete_vertex_array(self.vao);
            gl.delete_buffer(self.vertices);
            gl.delete_buffer(self.indices);
        }
        self.features.delete(gl);
    }
}

#[wasm_bindgen]
impl Engine {
    /// Fill layer of `feature_count` features: polygons given by their points (Mercator [0, 1], interleaved), the first
    /// point of each ring (`ring_start`, one more entry than rings), the first ring of each polygon (`polygon_start`,
    /// one more entry than polygons; the first ring is the outer one, the others holes) and the feature of each polygon
    ///
    /// # Errors
    ///
    /// Throws (to JavaScript) when a WebGL object cannot be created or a shader fails to compile (the error carries its
    /// info log), or when `feature_count` features need a table texture past the GPU's `MAX_TEXTURE_SIZE`
    #[wasm_bindgen(js_name = addFills)]
    pub fn add_fills(
        &mut self,
        points: &[f64],
        ring_start: &[u32],
        polygon_start: &[u32],
        feature: &[u32],
        feature_count: usize,
    ) -> Result<u32, JsValue> {
        let points = overlay::points(points);
        let polygons = Polygons {
            points: &points,
            ring_start,
            polygon_start,
        };
        let layer = FillLayer::new(&self.gl, &polygons, feature, feature_count)?;

        Ok(self.add_layer(Box::new(layer)))
    }

    /// New polygons for a fill layer (same arguments as `addFills`, the same features)
    #[wasm_bindgen(js_name = setFills)]
    pub fn set_fills(&mut self, id: u32, points: &[f64], ring_start: &[u32], polygon_start: &[u32], feature: &[u32]) {
        let points = overlay::points(points);

        if let Some((layer, gl)) = self.layer_mut::<FillLayer>(id) {
            let polygons = Polygons {
                points: &points,
                ring_start,
                polygon_start,
            };

            layer.set_geometry(gl, &polygons, feature);
        }
    }
}

/// The four vertex attributes a fill's vertex (`shapes::Vertex`) and an extrusion's (`shapes::Block`) begin with, read
/// from the bound `ARRAY_BUFFER` into the bound vertex array, `stride` bytes per vertex: two vec2 (bytes 0 and 8), the
/// feature (uint, 16) and a float (20)
pub(crate) fn shape_attributes(gl: &glow::Context, stride: i32) {
    // SAFETY: attribute pointers into the buffer and vertex array the caller bound, on a live context
    unsafe {
        gl.enable_vertex_attrib_array(0);
        gl.vertex_attrib_pointer_f32(0, 2, glow::FLOAT, false, stride, 0);
        gl.enable_vertex_attrib_array(1);
        gl.vertex_attrib_pointer_f32(1, 2, glow::FLOAT, false, stride, 8);
        gl.enable_vertex_attrib_array(2);
        gl.vertex_attrib_pointer_i32(2, 1, glow::UNSIGNED_INT, stride, 16);
        gl.enable_vertex_attrib_array(3);
        gl.vertex_attrib_pointer_f32(3, 1, glow::FLOAT, false, stride, 20);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use geo::body::geodesy::Body;

    #[test]
    fn prisms_reach_through_the_relief_of_the_body() {
        // The Earth's from under the Dead Sea to above Everest; Mars's from under Hellas to above Olympus Mons
        assert_eq!(prism_range(&Body::EARTH), (-3250.0, 9400.0));

        let (bottom, top) = prism_range(&Body::MARS);

        assert!(bottom < -8201.0 - 2000.0 && top > 21_241.0, "{bottom} {top}");
    }

    #[test]
    fn polygons_hold_their_inside_holes_cut_out() {
        let square = |o: f64, s: f64| {
            vec![
                DVec2::new(o, o),
                DVec2::new(o + s, o),
                DVec2::new(o + s, o + s),
                DVec2::new(o, o + s),
            ]
        };
        let rings = [square(0.0, 1.0), square(0.25, 0.5)];
        let inside = |p: DVec2| contains(rings.iter().map(Vec::as_slice), p);

        assert!(inside(DVec2::new(0.1, 0.1)));
        assert!(!inside(DVec2::new(0.5, 0.5)));
        assert!(!inside(DVec2::new(1.5, 0.5)));
    }

    #[test]
    fn malformed_polygons_keep_only_the_rings_there_are() {
        let points = [DVec2::ZERO, DVec2::X, DVec2::ONE, DVec2::Y];
        // Polygon 0 claims every ring there could be, polygon 1 starts past the rings, polygons 2 and 3 run backwards
        // or start inside polygon 0: no ring is shared
        let polygons = Polygons {
            points: &points,
            ring_start: &[0, 4, u32::MAX],
            polygon_start: &[0, u32::MAX, 1, 0, u32::MAX],
        };
        let picks = picks_of(&polygons, &[3]);

        assert_eq!(picks.len(), 4);
        assert_eq!(picks[0].rings, 0..2);

        let rings: Vec<&[DVec2]> = polygons.rings(0..2).collect();

        assert!(rings[1].is_empty(), "the ring past the points is empty");
        assert!(contains(rings.into_iter(), DVec2::splat(0.5)));
        assert_eq!((picks[0].feature, picks[1].feature), (3, u32::MAX));
        for pick in &picks[1..] {
            assert!(pick.rings.is_empty() && !pick.min.is_finite());
        }

        let empty = Polygons {
            points: &[],
            ring_start: &[],
            polygon_start: &[],
        };

        assert!(picks_of(&empty, &[]).is_empty());
    }
}
