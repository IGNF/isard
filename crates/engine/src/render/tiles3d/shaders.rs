//! The shaders of a 3D Tiles layer (over `gl::vertex_shader` and `gl::fragment_shader`) and their uniforms

use crate::render::gl;

/// The meshes: positions around the tile's anchor, in f32, the matrix worked out in f64; each vertex's feature, the
/// same over a face (`flat`: never a blend of two features' numbers); its place in the drape's table (`v_drape`)
pub(super) const VERTEX: &str = r"uniform mat4 u_matrix;
// The tile's frame (`FACE`; `draw::set_anchor`): its rows 2 and 3 the drape's, the anchor's cells in the table (w) and
// their change by metre along the ECEF axes (xyz)
uniform vec4 u_frame[4];
layout(location = 0) in vec3 a_position;
layout(location = 1) in vec2 a_uv;
layout(location = 7) in float a_feature;
out vec2 v_uv;
out vec3 v_position;
out vec2 v_drape;
flat out float v_feature;
void main() {
  v_uv = a_uv;
  v_position = a_position;
  v_drape = vec2(dot(u_frame[2].xyz, a_position) + u_frame[2].w, dot(u_frame[3].xyz, a_position) + u_frame[3].w);
  v_feature = a_feature;
  gl_Position = u_matrix * vec4(a_position, 1.0);
}";

/// The picking pass: each feature of a tile its handle, the tile's first one (`u_base`) plus the feature
pub(super) const PICK_VERTEX: &str = r"uniform mat4 u_matrix;
layout(location = 0) in vec3 a_position;
layout(location = 7) in float a_feature;
flat out float v_feature;
void main() {
  v_feature = a_feature;
  gl_Position = u_matrix * vec4(a_position, 1.0);
}";

/// The handle + 1 in RGB (24 bits, little end in red: `pick_color`) and the layer in alpha, as the other picking passes
pub(super) const PICK_FRAGMENT: &str = r"
uniform float u_base;
uniform float u_count;
uniform float u_layer;
flat in float v_feature;
out vec4 color;
void main() {
  highp uint id = uint(u_base + clamp(floor(v_feature + 0.5), 0.0, u_count - 1.0)) + 1u;
  color = pick_color(id, u_layer);
}";

/// GLSL before the meshes' fragment shaders: a face's normal and light as the blocks' (`extrusions::FACADE`), a wall's
/// windows. An untextured mesh tells nothing of its buildings (no foot, no top): its walls are its faces near vertical,
/// their bays counted along the wall in the tile anchor's frame, their floors up from the ellipsoid
pub(super) const FACE: &str = r"
// The tile anchor's frame, set in one call a tile: its up (ECEF axes, unit) and its height over the ellipsoid (metres);
// a number of the tile's own (the windows' hash), its drape's table (its level + 1, 0 without; its first cell); the
// drape's rows (`VERTEX`)
uniform vec4 u_frame[4];
in vec3 v_position;

// The anchor's east, north and up (ECEF axes): east and north follow from up, east level (`geodesy::enu`)
mat3 anchor_axes() {
  vec3 up = u_frame[0].xyz;
  vec3 level = vec3(-up.y, up.x, 0.0);
  vec3 east = length(level) > 1e-6 ? normalize(level) : vec3(1.0, 0.0, 0.0);
  return mat3(east, cross(up, east), up);
}

float hash(vec3 p) {
  p = fract(p * vec3(0.1031, 0.1030, 0.0973));
  p += dot(p, p.yxz + 33.33);
  return fract((p.x + p.y) * p.z);
}

// The face's normal toward the camera, in the anchor's east, north and up: from the screen derivatives (flat faces)
vec3 face_normal() {
  vec3 n = normalize(cross(dFdx(v_position), dFdy(v_position)));
  return n * anchor_axes();
}

// A face near vertical: a wall
bool is_wall(vec3 n) {
  return abs(n.z) < 0.35;
}

// The light on a face as on the blocks: a wall 0.72 to 0.92, the brightest facing the north-west; a roof 0.6 to 1
float face_shade(vec3 n) {
  vec2 light = vec2(-0.7071, 0.7071);
  vec2 h = n.xy / max(length(n.xy), 1e-6);
  if (is_wall(n)) return 0.72 + 0.2 * max(dot(h, light), 0.0);
  return clamp(0.8 + 0.2 * abs(n.z) + 0.15 * dot(n.xy, light), 0.6, 1.0);
}

// How much of a window covers this point of a wall facing `n`, its edges smoothed over a pixel: bays of 3 m along the
// wall, floors of 3.2 m; its bay and floor (`id`), its wall (`wall`: its plane, for the hash) and how near (`near`: 0
// as the windows shrink to `fade.y` of a bay a pixel, from `fade.x`, where they would shimmer)
float window_at(vec3 n, out vec2 id, out float wall, out float near, vec2 fade) {
  vec3 p = v_position * anchor_axes();
  vec2 h = n.xy / max(length(n.xy), 1e-6);
  vec2 cell = vec2(dot(p.xy, vec2(-h.y, h.x)) / 3.0, (p.z + u_frame[0].w) / 3.2);
  id = floor(cell);
  wall = floor(dot(p.xy, h) + 0.5) + u_frame[1].x;
  vec2 f = fract(cell);
  float edge = 0.5 * max(fwidth(cell.x), fwidth(cell.y));
  near = 1.0 - smoothstep(fade.x, fade.y, edge);
  return smoothstep(0.25 - edge, 0.25 + edge, f.x) * smoothstep(0.75 + edge, 0.75 - edge, f.x)
    * smoothstep(0.3 - edge, 0.3 + edge, f.y) * smoothstep(0.8 + edge, 0.8 - edge, f.y);
}
";

/// Textured or tinted, by the layer or by its feature; the untextured faces lit as the blocks are, their walls' windows
/// by day when the layer has facades
pub(super) const FRAGMENT: &str = r"uniform sampler2D u_texture;
uniform float u_textured;
uniform float u_opacity;
// The layer's color (alpha 1 when it has one): it tints the textures and is the color of the untextured meshes
uniform vec4 u_color;
// The tile's features' colors (`Tiles3dLayer::feature_colors`), RGBA8 by feature, read when `u_by_feature`: a feature
// with a color (alpha above 0) takes it in place of the layer's, exactly its own (an integer read, not a filtered one)
uniform highp sampler2D u_feature_colors;
uniform bool u_by_feature;
// The walls' windows drawn (`Tiles3dLayer::facades`)
uniform bool u_facades;
// The drape on all the faces, not only those looking up (`Tiles3dLayer::drape`)
uniform bool u_drape_all;
in vec2 v_uv;
in vec2 v_drape;
flat in float v_feature;
out vec4 color;
void main() {
  vec3 tint = u_color.a > 0.5 ? u_color.rgb : vec3(1.0);
  vec4 plain = u_color.a > 0.5 ? vec4(u_color.rgb, 1.0) : vec4(0.8, 0.8, 0.8, 1.0);
  if (u_by_feature) {
    vec4 own = texelFetch(u_feature_colors, table_texel(uint(max(v_feature, 0.0) + 0.5)), 0);
    if (own.a > 0.0) {
      tint = own.rgb;
      plain = vec4(own.rgb, 1.0);
    }
  }
  vec4 c = u_textured > 0.5 ? texture(u_texture, v_uv) * vec4(tint, 1.0) : plain;
  // Untextured (buildings without their photos): each face lit as the blocks are; a textured mesh has its light in its
  // photos
  if (u_textured < 0.5) {
    vec3 n = face_normal();
    float shade = face_shade(n);
    c.rgb *= shade;
    if (u_facades && is_wall(n)) {
      vec2 id;
      float wall, near;
      float window = window_at(n, id, wall, near, vec2(0.25, 0.5));
      // Glass, some panes lighter (the sky in them) or darker (blinds); far away, the quarter of the wall the windows
      // cover as an even tone
      vec3 glass = mix(vec3(0.2, 0.25, 0.32), vec3(0.45, 0.52, 0.62), hash(vec3(id.yx + 3.0, wall)));
      c.rgb = mix(c.rgb, glass * (0.55 + 0.45 * shade), 0.8 * mix(0.25, window, near));
    }
  }
  // The raster layer draped on the tile, over its faces looking up (the roofs) or all of them: its light in its pixels
  if (u_frame[1].y > 0.5 && (u_drape_all || !is_wall(face_normal()))) {
    vec4 d = drape_color(v_drape, uvec3(u_frame[1].zw, u_frame[1].y - 1.0));
    c.rgb = mix(c.rgb, d.rgb, d.a);
  }
  color = vec4(c.rgb, c.a * u_opacity);
}";

/// The lit windows at night, added over the untextured meshes' walls once the night has darkened the frame: about one
/// in three lit, the same ones from frame to frame, warm, some bluer (screens); far away, a faint even glow where they
/// are (thousands of windows would add up into a glare)
pub(super) const LIGHTS_FRAGMENT: &str = r"
// How dark the night is (0 to 1)
uniform float u_night;
out vec4 color;
void main() {
  vec3 n = face_normal();
  if (u_night <= 0.0 || !is_wall(n)) discard;
  vec2 id;
  float wall, near;
  float window = window_at(n, id, wall, near, vec2(0.08, 0.25));
  float lit = step(0.66, hash(vec3(id.x + 0.37 * wall, id.y, wall + 11.0)));
  float a = window * lit * near * u_night;
  float glow = 0.035 * (1.0 - near) * u_night;
  if (a + glow <= 0.01) discard;
  vec3 warm = vec3(1.0, 0.78, 0.45);
  vec3 tint = mix(warm, vec3(0.75, 0.85, 1.0), step(0.85, hash(vec3(id.yx, wall + 7.0))));
  color = vec4((tint * a + warm * glow) * 0.85, 0.0);
}";

/// The depth passes (the sun's map, the camera's depth for the shadows): the meshes' depth alone, no light, no window
pub(super) const DEPTH_FRAGMENT: &str = r"out vec4 color;
void main() {
  color = vec4(1.0);
}";

gl::uniform_struct! {
    /// Uniforms of the depth program: the matrix alone
    pub(super) struct DepthUniforms {
        matrix: "u_matrix",
    }
}

gl::uniform_struct! {
    /// Uniforms of the meshes' program
    pub(super) struct MeshUniforms {
        matrix: "u_matrix",
        texture: "u_texture",
        textured: "u_textured",
        opacity: "u_opacity",
        color: "u_color",
        feature_colors: "u_feature_colors",
        by_feature: "u_by_feature",
        facades: "u_facades",
        drape_all: "u_drape_all",
        frame: "u_frame",
    }
}

gl::uniform_struct! {
    /// Uniforms of the lit windows' program
    pub(super) struct LightUniforms {
        matrix: "u_matrix",
        night: "u_night",
        frame: "u_frame",
    }
}

gl::uniform_struct! {
    /// Uniforms of the picking program: the matrix, the tile's first handle and its count, the layer
    pub(super) struct PickUniforms {
        matrix: "u_matrix",
        base: "u_base",
        count: "u_count",
        layer: "u_layer",
    }
}
