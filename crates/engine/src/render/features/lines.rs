//! Line layer: polylines styled per feature (color, or a value through the layer's ramp; width as zoom stops), with
//! round caps and joins, dashes and a layer opacity: rivers, outlines, routes, casings (a wider line under another).
//!
//! The geometry is that of the network layer (`geo::mesh::pieces`): each polyline is an edge whose line is its points, cut
//! into pieces sorted by square, so only the squares in view are drawn, and in relief the pieces stand on the ground
//! and the hills hide them. Each piece is a quad (a strip of parts in relief) built on screen, wide enough for its
//! round caps: two pieces meeting at a point overlap in a round join. A translucent layer draws through the stencil,
//! so that the overlaps of its joins are not blended twice.

use crate::engine::Engine;
use crate::layer::{Frame, Layer};
use crate::render::drape::Drape;
use crate::render::features::{self, FeatureUniforms, Features, Layout};
use crate::render::gl::{self, DepthState, Objects, bytes, unit};
use crate::render::overlay::{
    self, LINE, LINE_DEPTH_BIAS, Overlay, PIECE_ATTRIBUTES, PIECE_STRIDE as STRIDE, RELIEF_SEGMENTS,
};
use geo::mesh::pieces::{self, Grid, Visible};
use glam::DVec2;
use glow::HasContext;
use wasm_bindgen::prelude::*;

/// The vertex shader of a line program (after `LINE` and the feature styles): also the vector tiles' lines
pub(crate) const VERTEX: &str = r"
uniform float u_slop;
// Drawn as light at night (alpha > 0; see the fragment shader)
uniform vec4 u_glow;
// Added to the picking ids: the features of the batches before (0 for a line layer)
uniform uint u_pick_base;
// Per line: its feature and its length (Mercator)
uniform highp sampler2D u_lines;
layout(location = 2) in uint a_line;
flat out vec4 v_color;
flat out float v_half;
flat out float v_length;
flat out uint v_id;
// Whether the piece's start and its end are the ends of its line (their caps), else joins with the next piece
flat out vec2 v_ends;
// How near the eye the piece is against the view's center (1 there or nearer, toward 0 far away): the glow at night
// narrower and fainter far away, where the streets crowd
flat out float v_near;
out float v_across;
out float v_along;
// Distance along the line, in line widths (the dashes)
out float v_dash;

#ifdef BENDS
// The vector tiles' lines: the direction their line comes from at the piece's start and goes on in at its end
// (diamond angles in Mercator, `pieces::diamond`), their joins as `line-join` says (0 round, 1 miter, 2 bevel) and their offset (`line-offset`, the
// feature's second size: CSS pixels, to the right of the line)
layout(location = 3) in vec2 a_bends;
uniform int u_join;
// A miter longer than this many line widths is bevelled
uniform float u_miter_limit;
// How far the line moves on screen (`line-translate`: clip units, times w)
uniform vec2 u_translate;
// How far its edge fades (`line-blur`, device pixels: the feature's, in its zoom range's third number)
flat out float v_blur;
// Its pattern (`line-pattern`) from the icon atlas: its place there (texels) in the feature's second color, its image
// pixels per CSS pixel in its zoom range's fourth number (0: none; its color then gives its opacity alone)
uniform vec2 u_atlas_size;
flat out vec4 v_pattern;
flat out float v_pattern_ratio;
// The turn at each end (cosine, sine towards `v_across`), seen from the piece going out of it: the start's first
flat out vec4 v_turns;
// Whether each end is mitered (1) or bevelled (0)
flat out vec2 v_miters;

// The direction of a diamond angle (not of unit length)
vec2 diamond(float t) {
  return t < 1.0 ? vec2(1.0 - t, t) : t < 2.0 ? vec2(1.0 - t, 2.0 - t) : t < 3.0 ? vec2(t - 3.0, 2.0 - t) : vec2(t - 3.0, t - 4.0);
}

// Clip position of a point off the piece (Mercator offset), standing on the ground in relief
vec4 offset_clip(vec2 offset) {
  vec2 merc = u_origin + offset;
  vec4 c = u_matrix * vec4(project_up(plane_of(offset), merc, altitude(merc)), 1.0);
  c.z -= u_depth_bias;
  return c;
}

// Direction on screen (device pixels, y up) from clip position a to b; `fallback` if they meet or one is behind
vec2 toward(vec4 a, vec4 b, vec2 fallback) {
  if (a.w <= 0.0 || b.w <= 0.0) return fallback;
  vec2 d = b.xy / b.w * u_viewport - a.xy / a.w * u_viewport;
  return length(d) > 1e-6 ? normalize(d) : fallback;
}

// The miter of two unit normals: along their bisector, as long as the corner of two strips a unit wide reaches
vec2 miter(vec2 a, vec2 b) { return (a + b) / max(1.0 + dot(a, b), 0.1); }

// `strip_vertex` for a piece whose ends join the pieces around it, `offset` device pixels to the right of its line:
// its ends moved along the miters with the pieces before and after (so that offset lines still meet), pushed out
// far enough for a miter; its length on screen between them, and how far its ends are pushed out (half widths)
bool bent_vertex(float width, float offset, out StripVertex v, out float len, out float cap_length) {
  vec4 c0 = piece_clip(0.0);
  vec4 c1 = piece_clip(1.0);
  vec2 u = toward(c0, c1, vec2(1.0, 0.0));
  vec2 n = vec2(-u.y, u.x);
  float l = length(a_piece.zw - a_piece.xy);
  vec2 back = a_piece.xy - l * normalize(diamond(a_bends.x));
  vec2 ahead = a_piece.zw + l * normalize(diamond(a_bends.y));
  vec2 u0 = a_fractions.x > 0.0 ? toward(offset_clip(back), c0, u) : u;
  vec2 u1 = a_fractions.y < 1.0 ? toward(c1, offset_clip(ahead), u) : u;
  v_turns = vec4(dot(u0, u), dot(u0, n), dot(u1, u), dot(u1, n));
  // MapLibre's limit: the miter against the width, 1 / cos(turn / 2)
  float limit = max(u_miter_limit, 1.0);
  v_miters = vec2(
    u_join == 1 && sqrt(max(0.5 + 0.5 * v_turns.x, 0.0)) * limit >= 1.0 ? 1.0 : 0.0,
    u_join == 1 && sqrt(max(0.5 + 0.5 * v_turns.z, 0.0)) * limit >= 1.0 ? 1.0 : 0.0
  );
  cap_length = u_join == 1 ? max(1.0, sqrt(limit * limit - 1.0)) : 1.0;
  vec2 m0 = miter(n, vec2(-u0.y, u0.x));
  vec2 m1 = miter(n, vec2(-u1.y, u1.x));
  len = length((c1.xy / c1.w * u_viewport - offset * m1) - (c0.xy / c0.w * u_viewport - offset * m0));

  int k = gl_VertexID >> 1;
  v.side = float(gl_VertexID & 1) * 2.0 - 1.0;
  float step = 1.0 / float(u_segments);
  v.t = float(k) * step;
  v.cap = k == 0 ? -1.0 : k == u_segments ? 1.0 : 0.0;
  v.half_width = width * 0.5 + 1.0;
  vec4 c = piece_clip(v.t);
  vec4 prev = k > 0 ? piece_clip(v.t - step) : c;
  vec4 next = k < u_segments ? piece_clip(v.t + step) : c;
  if (c.w <= 0.0 || prev.w <= 0.0 || next.w <= 0.0) return false;
  vec2 dir = toward(prev, next, u);
  vec2 normal = vec2(-dir.y, dir.x);
  // The normal is to the left (y up): the offset goes the other way
  vec2 across = k == 0 ? m0 : k == u_segments ? m1 : normal;
  vec2 s = c.xy / c.w * u_viewport - across * offset + normal * v.side * v.half_width
    + dir * v.cap * v.half_width * cap_length;
  gl_Position = vec4(s / u_viewport * c.w + u_translate * c.w, c.z, c.w);
  return true;
}
#endif

void main() {
  vec2 line = texelFetch(u_lines, table_texel(a_line), 0).xy;
  uint f = uint(line.x);
  vec4 c0 = piece_clip(0.0);
  vec4 c1 = piece_clip(1.0);
  v_near = clamp((u_matrix * vec4(0.0, 0.0, 0.0, 1.0)).w / max(0.5 * (c0.w + c1.w), 1e-6), 0.0, 1.0);
  float width = feature_size(f, 0u) * u_pixel_ratio + u_slop * (u_glow.a > 0.0 ? v_near : 1.0);
  v_color = feature_color(f, 0u);
  v_color.a *= layer_opacity();
#ifdef BENDS
  // A pattern: the alpha of its color alone (its second color holds the pattern's place)
  if (u_atlas_size.x > 0.0 && style_texel(f, 5u).w > 0.0) v_color = vec4(0.0, 0.0, 0.0, style_texel(f, 0u).a * layer_opacity());
#endif
  if (!feature_visible(f) || width <= 0.0 || v_color.a <= 0.0) { hide(); return; }
  StripVertex v;
  // Device pixels, as the strip
  float len;
  float cap_length = 1.0;
#ifdef BENDS
  float offset = feature_size(f, 1u) * u_pixel_ratio;
  v_blur = max(style_texel(f, 5u).z, 0.0) * u_pixel_ratio;
  v_pattern_ratio = u_atlas_size.x > 0.0 ? style_texel(f, 5u).w : 0.0;
  v_pattern = style_texel(f, STYLE_TEXELS - 1u);
  if (c0.w <= 0.0 || c1.w <= 0.0 || !bent_vertex(width, offset, v, len, cap_length)) { hide(); return; }
#else
  // Both ends pushed out by a half width: room for the round caps
  if (c0.w <= 0.0 || c1.w <= 0.0 || !strip_vertex(width, 1.0, v)) { hide(); return; }
  len = length(c1.xy / c1.w * u_viewport - c0.xy / c0.w * u_viewport);
#endif
  v_length = len;
  float pushed = v.half_width * cap_length;
  v_along = v.cap < 0.0 ? -pushed : v.cap > 0.0 ? len + pushed : v.t * len;
  v_across = v.side * v.half_width;
  v_half = width;
  v_dash = mix(a_fractions.x, a_fractions.y, v.t) * line.y * u_world * u_pixel_ratio / max(width, 1e-3);
  v_id = u_pick_base + f + 1u;
  v_ends = vec2(a_fractions.x <= 0.0 ? 1.0 : 0.0, a_fractions.y >= 1.0 ? 1.0 : 0.0);
}";

/// The fragment shader of a line program: also the vector tiles' lines
pub(crate) const FRAGMENT: &str = r"
// Dash, gap, dash, gap (line widths): the second pair only when its dash is over 0
uniform vec4 u_dash;
uniform float u_layer;
uniform bool u_pick;
// The caps at the ends of the lines: 0 butt, 1 round, 2 square (the joins between pieces stay round)
uniform int u_cap;
// Drawn as light at night (alpha > 0: its strength): this color, brightest along the middle, added to the frame
uniform vec4 u_glow;
flat in vec4 v_color;
flat in float v_half;
flat in float v_length;
flat in uint v_id;
flat in vec2 v_ends;
flat in float v_near;
in float v_across;
in float v_along;
in float v_dash;
out vec4 color;
#ifdef BENDS
uniform int u_join;
uniform highp sampler2D u_atlas;
flat in vec4 v_turns;
flat in vec2 v_miters;
flat in float v_blur;
flat in vec4 v_pattern;
flat in float v_pattern_ratio;
#endif

void main() {
  // Distance to the piece (pixels), round beyond its ends; at the end of its line, as its cap says
  float along = v_along < 0.0 ? -v_along : v_along > v_length ? v_along - v_length : 0.0;
  bool cap = along > 0.0 && (v_along < 0.0 ? v_ends.x : v_ends.y) > 0.5;
  float d = length(vec2(along, v_across));
  if (cap && u_cap == 0) d = max(along + v_half * 0.5, abs(v_across));
  if (cap && u_cap == 2) d = max(along, abs(v_across));
#ifdef BENDS
  if (along > 0.0 && !cap && u_join != 0) {
    // A miter or a bevel past an end: the strip carried on, up to the bisector with the next piece (a little past it,
    // where that piece meets it), seen from the piece going out of that end
    bool start = v_along < 0.0;
    vec2 turn = start ? v_turns.xy : v_turns.zw;
    vec2 q = vec2(along, start ? -v_across : v_across);
    vec2 bisector = vec2(1.0 + turn.x, turn.y);
    float cos_half = 0.5 * length(bisector);
    if (cos_half < 1e-3 || dot(q, bisector) / (2.0 * cos_half) > 0.5) discard;
    float half_width = v_half * 0.5;
    d = abs(v_across);
    if ((start ? v_miters.x : v_miters.y) < 0.5) {
      // Bevelled: cut along the line through the two strips' outer corners, which lies cos(turn / 2) half widths out
      float outer = turn.y >= 0.0 ? 1.0 : -1.0;
      vec2 out_dir = vec2(outer * turn.y, -outer * (1.0 + turn.x)) / (2.0 * cos_half);
      d = max(d, dot(q, out_dir) + half_width * (1.0 - cos_half));
    }
  }
#endif
  float alpha = clamp(v_half * 0.5 - d + 0.5, 0.0, 1.0);
#ifdef BENDS
  // Blurred: the edge fading over that many pixels
  if (v_blur > 1.0) alpha = clamp((v_half * 0.5 - d + 0.5) / v_blur, 0.0, 1.0);
#endif
  if (u_dash.x > 0.0) {
    float period = u_dash.x + u_dash.y + u_dash.z + u_dash.w;
    float p = mod(v_dash, period);
    float w = max(fwidth(v_dash), 1e-4);
    float on = smoothstep(-w, w, u_dash.x - p) * smoothstep(-w, w, p);
    if (u_dash.z > 0.0) {
      float q = p - u_dash.x - u_dash.y;
      on = max(on, smoothstep(-w, w, u_dash.z - q) * smoothstep(-w, w, q));
    }
    alpha *= on;
  }
  if (alpha <= 0.0) discard;
  if (u_glow.a > 0.0) {
    float k = clamp(1.0 - d / max(v_half * 0.5, 1e-3), 0.0, 1.0);
    color = vec4(u_glow.rgb * u_glow.a * alpha * k * k * v_near, 0.0);
    return;
  }
  if (u_pick) {
    if (alpha < 0.5) discard;
    color = pick_color(v_id, u_layer);
    return;
  }
  color = vec4(v_color.rgb, v_color.a * alpha);
#ifdef BENDS
  if (v_pattern_ratio > 0.0) {
    // As MapLibre: the pattern as tall as the line, repeated along it (`v_dash`: line widths along the line)
    vec2 size = v_pattern.zw;
    vec2 t = vec2(mod(v_dash * size.y / size.x, 1.0), clamp(v_across / v_half + 0.5, 0.0, 0.999));
    vec4 c = texelFetch(u_atlas, ivec2(v_pattern.xy + t * size), 0);
    color = vec4(c.rgb / max(c.a, 1e-4), c.a * v_color.a * alpha);
  }
#endif
}";

gl::uniform_struct! {
    /// Uniforms of a line program (besides `Overlay`'s)
    pub(crate) struct LineUniforms {
        segments: "u_segments",
        lines: "u_lines",
        dash: "u_dash",
        layer: "u_layer",
        pick: "u_pick",
        slop: "u_slop",
        pick_base: "u_pick_base",
        cap: "u_cap",
        glow: "u_glow",
        sea: "u_sea",
    }
}

/// The line layers' programs read the heights of their pieces (`overlay::LINE`): lines in space when they have some
const LIFTED: &str = "#define LIFTED\n";
/// Location of the heights of a piece's ends (`a_heights`)
const HEIGHTS_ATTRIBUTE: u32 = 4;

/// Caps of a line's ends (`u_cap`)
pub(crate) const CAP_ROUND: i32 = 1;

/// Extra width in the picking pass, device pixels
pub(crate) const PICK_SLOP: f32 = 8.0;
/// Texture unit of the line table
pub(crate) const LINES_UNIT: u32 = unit::OWN[0];

/// Geometry of a line layer: polylines in Mercator, each with its feature
pub use geo::mesh::vector_tiles::Polylines;

/// The pieces of polylines (`geo::mesh::pieces`), the table of their lines (feature and length of each), their origin,
/// and the heights of the pieces' ends if the points have some (`heights`, one per point; empty: on the ground). Each
/// line is an edge from its first point to its last, along its points; `start` and `feature` as they come from the
/// page, whatever their lengths and values
fn build(geometry: &Polylines, heights: &[f64]) -> (pieces::Pieces, Vec<f32>, DVec2, Option<Vec<[f32; 2]>>) {
    let points = overlay::points(geometry.points);
    let origin = overlay::bounds(&points).map_or(DVec2::ZERO, |(min, max)| (min + max) / 2.0);
    let (built, table) = geo::mesh::vector_tiles::build_lines(geometry, &points, origin);
    let lifted = (!heights.is_empty())
        .then(|| geo::mesh::vector_tiles::piece_heights(geometry, &points, &built.pieces, heights));

    (built, table, origin, lifted)
}

/// A line layer: its polylines cut into pieces sorted by grid square, one instanced quad each, and the table of their
/// lines (feature, length) that the dashes and styles read
pub struct LineLayer {
    /// Per-feature style (color, width stops, values) and visibility
    pub features: Features,
    /// Dash and gap lengths, in line widths, then a second pair (0, 0 without); 0: solid
    pub dash: [f32; 4],
    overlay: Overlay,
    uniforms: LineUniforms,
    feature_uniforms: FeatureUniforms,
    vao: glow::VertexArray,
    buffer: glow::Buffer,
    /// The heights of the pieces' ends (`a_heights`), when the lines are in space
    heights: glow::Buffer,
    /// The lines are in space (`heights` holds their pieces')
    lifted: bool,
    /// Their heights are above the sea, else above the ground
    pub sea: bool,
    lines: glow::Texture,
    origin: DVec2,
    grid: Grid,
    start: Vec<u32>,
    /// The squares in view and their pieces, kept from frame to frame
    visible: Visible,
    drape: Drape,
    pieces: usize,
}

impl LineLayer {
    /// Cuts the polylines (Mercator 0-1) into pieces and uploads them with the line table; `feature_count` features.
    /// `heights` (metres, one per point; empty: on the ground) put them in space, above the sea if `sea`
    pub fn new(
        gl: &glow::Context,
        geometry: &Polylines,
        (heights, sea): (&[f64], bool),
        feature_count: usize,
    ) -> Result<Self, String> {
        overlay::pick_ids_fit(feature_count, "line layer");

        // Everything created is deleted again if a step fails
        let mut objects = Objects::new(gl);
        let overlay = Overlay::new(
            &mut objects,
            gl,
            &[LIFTED, LINE, &Layout::LINE.glsl(), VERTEX],
            &[FRAGMENT],
        )?;
        let program = overlay.program;
        let vao = objects.vertex_array()?;
        let buffer = objects.buffer()?;
        let heights_buffer = objects.buffer()?;
        let lines = objects.texture()?;

        // SAFETY: state setup of objects just created on a live context
        unsafe {
            gl.bind_vertex_array(Some(vao));
            gl.bind_buffer(glow::ARRAY_BUFFER, Some(buffer));
            for location in 0..3 {
                gl.enable_vertex_attrib_array(location);
                gl.vertex_attrib_divisor(location, 1);
            }
            // Enabled when the lines are in space (`set_geometry`); disabled, the heights read 0: on the ground
            gl.vertex_attrib_divisor(HEIGHTS_ATTRIBUTE, 1);
            gl.bind_vertex_array(None);
        }

        let features = Features::new(gl, feature_count, Layout::LINE)?;

        objects.keep();

        let uniforms = LineUniforms::locate(gl, program);

        gl::sampler_units(gl, program, &[(uniforms.lines.as_ref(), LINES_UNIT)]);

        let mut layer = Self {
            features,
            dash: [0.0; 4],
            overlay,
            uniforms,
            feature_uniforms: FeatureUniforms::new(gl, program),
            vao,
            buffer,
            heights: heights_buffer,
            lifted: false,
            sea,
            lines,
            origin: DVec2::ZERO,
            grid: Grid {
                min: DVec2::ZERO,
                size: 1.0,
                cols: 1,
                rows: 1,
            },
            start: vec![0, 0],
            visible: Visible::default(),
            drape: Drape::new(),
            pieces: 0,
        };

        if let Err(e) = layer.set_geometry(gl, geometry, heights) {
            layer.delete(gl);

            return Err(e);
        }

        Ok(layer)
    }

    /// Replaces the lines (the styles stay, by feature); `heights` as `new` takes them
    pub fn set_geometry(&mut self, gl: &glow::Context, geometry: &Polylines, heights: &[f64]) -> Result<(), String> {
        let (built, table, origin, lifted) = build(geometry, heights);
        // The new table first: if it cannot be made, the layer keeps its lines
        let lines = features::index_texture(gl, &table)?;

        // SAFETY: uploads into objects owned by this layer; the old table, replaced, is not used afterwards
        unsafe {
            gl.bind_buffer(glow::ARRAY_BUFFER, Some(self.buffer));
            gl.buffer_data_u8_slice(glow::ARRAY_BUFFER, bytes(&built.pieces), glow::STATIC_DRAW);
            gl.bind_buffer(glow::ARRAY_BUFFER, Some(self.heights));
            gl.buffer_data_u8_slice(
                glow::ARRAY_BUFFER,
                bytes(lifted.as_deref().unwrap_or_default()),
                glow::STATIC_DRAW,
            );
            gl.bind_vertex_array(Some(self.vao));
            if lifted.is_some() {
                gl.enable_vertex_attrib_array(HEIGHTS_ATTRIBUTE);
            } else {
                gl.disable_vertex_attrib_array(HEIGHTS_ATTRIBUTE);
            }
            gl.bind_vertex_array(None);
            gl.delete_texture(self.lines);
        }
        self.lifted = lifted.is_some();
        self.lines = lines;
        self.origin = origin;
        self.grid = built.grid;
        self.start = built.start;
        self.pieces = built.pieces.len();
        self.visible.invalidate();
        // The extent changed: a new page table
        self.drape.delete(gl);
        self.drape = Drape::new();

        Ok(())
    }

    /// Draws the pieces of `ranges`; `pick`: the picking pass, with this layer number
    fn draw_ranges(&self, frame: &Frame, ranges: &[(u32, u32)], pick: Option<u8>) {
        let &Frame {
            gl,
            camera,
            pixel_ratio,
            relief,
            ..
        } = frame;
        let LineUniforms {
            segments,
            dash,
            layer,
            pick: pick_u,
            slop,
            pick_base,
            cap,
            sea,
            ..
        } = &self.uniforms;
        let parts = if relief.is_some() { RELIEF_SEGMENTS } else { 1 };

        self.overlay.begin(frame, self.origin, LINE_DEPTH_BIAS, &self.drape);

        // SAFETY: draw with objects owned by this layer
        unsafe {
            gl.uniform_1_i32(segments.as_ref(), parts);
            gl.uniform_4_f32_slice(dash.as_ref(), &self.dash);
            gl.uniform_1_u32(pick_base.as_ref(), 0);
            gl.uniform_1_i32(cap.as_ref(), CAP_ROUND);
            gl.uniform_1_f32(layer.as_ref(), f32::from(pick.unwrap_or(0)));
            gl.uniform_1_i32(pick_u.as_ref(), i32::from(pick.is_some()));
            gl.uniform_1_f32(slop.as_ref(), if pick.is_some() { PICK_SLOP } else { 0.0 });
            self.features.bind(gl, &self.feature_uniforms, camera.zoom, pixel_ratio);
            gl.active_texture(glow::TEXTURE0 + LINES_UNIT);
            gl.bind_texture(glow::TEXTURE_2D, Some(self.lines));
            gl.active_texture(glow::TEXTURE0);
            gl.uniform_1_i32(sea.as_ref(), i32::from(self.sea));
            gl.bind_vertex_array(Some(self.vao));
            if self.lifted {
                // The heights pointed at the first piece of each range, as `draw_instances` points the pieces
                for &range in ranges {
                    gl.bind_buffer(glow::ARRAY_BUFFER, Some(self.heights));
                    gl.vertex_attrib_pointer_f32(HEIGHTS_ATTRIBUTE, 2, glow::FLOAT, false, 8, range.0 as i32 * 8);
                    gl.bind_buffer(glow::ARRAY_BUFFER, Some(self.buffer));
                    gl::draw_instances(gl, &PIECE_ATTRIBUTES, STRIDE, 2 * (parts + 1), &[range]);
                }
            } else {
                gl.bind_buffer(glow::ARRAY_BUFFER, Some(self.buffer));
                gl::draw_instances(gl, &PIECE_ATTRIBUTES, STRIDE, 2 * (parts + 1), ranges);
            }
            gl.bind_vertex_array(None);
        }
    }

    fn update_drape(&mut self, frame: &Frame) {
        if let Some((source, _)) = frame.relief
            && self.pieces > 0
        {
            let size = DVec2::new(f64::from(self.grid.cols), f64::from(self.grid.rows)) * self.grid.size;

            self.drape.update(frame.gl, self.grid.min, self.grid.min + size, source);
        }
    }

    /// Whether the layer has anything to draw at this zoom
    fn shows(&self, frame: &Frame) -> bool {
        self.pieces > 0 && self.features.layer.shows(frame.camera.zoom)
    }
}

impl Layer for LineLayer {
    fn draw(&mut self, frame: &Frame) -> bool {
        if !self.shows(frame) {
            return false;
        }
        self.update_drape(frame);

        let look = overlay::look(self.origin, frame.view, frame.relief, 0.0);
        let mut visible = std::mem::take(&mut self.visible);
        let ranges = visible.update(&self.grid, &self.start, frame.view, look);
        let gl = frame.gl;
        // Translucent: each pixel blended once (the joins overlap)
        // A translucent color too (a feature's, or the ramp's): the joins would show as darker dots
        let translucent = self.features.translucent();
        let depth = DepthState::occluded(gl);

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
        self.draw_ranges(frame, ranges, None);
        self.visible = visible;
        // SAFETY: state change on the live context
        unsafe { gl.disable(glow::STENCIL_TEST) };
        drop(depth);

        false
    }

    fn pickable(&self) -> bool {
        true
    }

    fn draw_pick(&self, frame: &Frame, layer: u8) {
        if !self.shows(frame) {
            return;
        }

        let look = overlay::look(self.origin, frame.view, frame.relief, 0.0);
        let ranges = overlay::pick_ranges(&self.visible, &self.grid, &self.start, frame.view, look);
        // Hidden by the hills as on screen (the picking pass drew the ground's depth)
        let _depth = DepthState::occluded(frame.gl);

        self.draw_ranges(frame, &ranges, Some(layer));
    }

    fn delete(&mut self, gl: &glow::Context) {
        self.overlay.delete(gl, self.vao, self.buffer);
        // SAFETY: objects owned by this layer, not used afterwards
        unsafe {
            gl.delete_texture(self.lines);
            gl.delete_buffer(self.heights);
        }
        self.features.delete(gl);
        self.drape.delete(gl);
    }
}

#[wasm_bindgen]
impl Engine {
    /// Line layer of `feature_count` features: polylines given by their points (Mercator [0, 1], interleaved), the
    /// first point of each (`start`, one more entry than lines) and the feature each one belongs to
    ///
    /// # Errors
    ///
    /// Throws (to JavaScript) when a WebGL object cannot be created or a shader fails to compile (the error carries its
    /// info log), or when the features or the lines need a table texture past the GPU's `MAX_TEXTURE_SIZE`
    // `heights`: metres, one per point, the lines in space (above the ground, or the sea if `sea`); none: draped
    #[wasm_bindgen(js_name = addLines)]
    pub fn add_lines(
        &mut self,
        points: &[f64],
        start: &[u32],
        feature: &[u32],
        feature_count: usize,
        heights: Option<Vec<f64>>,
        sea: Option<bool>,
    ) -> Result<u32, JsValue> {
        let geometry = Polylines { points, start, feature };
        let heights = heights.unwrap_or_default();
        let layer = LineLayer::new(&self.gl, &geometry, (&heights, sea.unwrap_or(false)), feature_count)?;

        Ok(self.add_layer(Box::new(layer)))
    }

    /// New lines for a line layer (same arguments as `addLines`, the same features)
    ///
    /// # Errors
    ///
    /// Throws (to JavaScript) when the lines need a table texture past the GPU's `MAX_TEXTURE_SIZE`, or
    /// when it cannot be created; the layer then keeps its lines
    #[wasm_bindgen(js_name = setLines)]
    pub fn set_lines(
        &mut self,
        id: u32,
        points: &[f64],
        start: &[u32],
        feature: &[u32],
        heights: Option<Vec<f64>>,
        sea: Option<bool>,
    ) -> Result<(), JsValue> {
        if let Some((layer, gl)) = self.layer_mut::<LineLayer>(id) {
            layer.sea = sea.unwrap_or(false);
            layer.set_geometry(gl, &Polylines { points, start, feature }, &heights.unwrap_or_default())?;
        }

        Ok(())
    }

    /// Dashes of a line layer, in line widths (`MapLibre`'s `line-dasharray`); 0, 0: solid
    #[wasm_bindgen(js_name = setLineDash)]
    pub fn set_line_dash(&mut self, id: u32, dash: f32, gap: f32) {
        if let Some((layer, _)) = self.layer_mut::<LineLayer>(id) {
            layer.dash = [dash.max(0.0), gap.max(0.0), 0.0, 0.0];
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn malformed_lines_do_not_panic() {
        let points = [0.5, 0.5, 0.5001, 0.5, 0.5001, 0.5001, f64::INFINITY, 0.5];

        for (start, feature) in [
            (&[][..], &[][..]),
            (&[], &[1, 2]),
            (&[0], &[0]),
            (&[0, 3], &[]),
            (&[0, u32::MAX], &[0]),
            (&[u32::MAX, 0, 3], &[0, 1]),
            (&[3, 1, 4], &[0, 1]),
        ] {
            // With heights too: malformed starts read none past the points
            let (built, table, origin, heights) = build(
                &Polylines {
                    points: &points,
                    start,
                    feature,
                },
                &[1.0, 2.0, 3.0],
            );

            assert_eq!(heights.map(|h| h.len()), Some(built.pieces.len()), "{start:?}");
            let lines = start.len().saturating_sub(1).min(feature.len());

            assert_eq!(table.len(), lines * 2, "{start:?}");
            assert!(origin.is_finite());
            assert!(
                built
                    .pieces
                    .iter()
                    .all(|q| q.from.iter().chain(&q.to).all(|v| v.is_finite()))
            );
            assert_eq!(built.start.len(), built.grid.len() + 1);
        }

        // A good line: its pieces, its feature and length
        let (built, table, _, heights) = build(
            &Polylines {
                points: &points,
                start: &[0, 3],
                feature: &[7],
            },
            &[],
        );

        // No heights: on the ground
        assert!(heights.is_none());

        assert_ne!(built.pieces.len(), 0);
        assert_eq!(table[0], 7.0);
        assert!((f64::from(table[1]) - 0.0002).abs() < 1e-9);
    }
}
