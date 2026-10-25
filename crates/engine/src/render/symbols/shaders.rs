//! The symbol layer's program: its shaders (a glyph or an icon per instanced quad facing the screen, the glyph's
//! signed distance turned into its fill and halo, an icon premultiplied or a distance field taking the icon color) and
//! the names of its uniforms.

/// Vertex shader: the quad of a glyph or icon around its label's anchor, scaled and turned as its placement says
pub(super) const VERTEX: &str = r"
uniform float u_pixel_ratio;
// Size of a page of the atlas, texels
uniform vec2 u_atlas_size;
uniform highp sampler2D u_labels;
uniform highp sampler2D u_visible;
// Per glyph of the curved texts: its offset from its anchor (CSS pixels) and its angle (radians, clockwise)
uniform highp sampler2D u_glyphs;
// Per label: its text's and its icon's opacity as they fade in and out
uniform highp sampler2D u_fade;
// Size of the icon atlas, texels
uniform vec2 u_icon_size;
layout(location = 0) in uint a_label;
layout(location = 1) in vec4 a_rect;
layout(location = 2) in vec4 a_uv;
// Font scale of a glyph; -1 for an icon, -2 for a signed distance field icon
layout(location = 3) in float a_scale;
// Turn of an icon about the anchor (radians, clockwise)
layout(location = 4) in float a_angle;
out vec2 v_uv;
// Page of the atlas
flat out float v_page;
// A glyph's fill, an icon's color (its opacity in alpha)
flat out vec4 v_fill;
flat out vec4 v_halo;
// Halo edge in distance units, and the font scale
flat out vec2 v_edges;
// 0: a glyph, 1: an icon, 2: a signed distance field icon
flat out float v_kind;

void main() {
  // Placed this frame: what shows and turns, the angle on screen, the text's and the icon's scales (see `place`)
  vec4 state = texelFetch(u_visible, table_texel(a_label), 0);
  uint bits = uint(state.x);
  bool icon = a_scale < 0.0;
  float fade = texelFetch(u_fade, table_texel(a_label), 0)[icon ? 1 : 0];
  if ((bits & (icon ? 2u : 1u)) == 0u || fade <= 0.0) { gl_Position = vec4(2.0, 2.0, 2.0, 1.0); return; }
  float scale = icon ? state.w : state.z;
  uint row = a_label * 5u;
  // Its offset from the origin, and its height over the ground
  vec3 head = texelFetch(u_labels, table_texel(row), 0).xyz;
  vec2 offset = head.xy;
  v_fill = texelFetch(u_labels, table_texel(row + (icon ? 4u : 1u)), 0);
  v_halo = texelFetch(u_labels, table_texel(row + 2u), 0);
  v_fill.a *= fade;
  v_halo.a *= fade;
  float halo_width = texelFetch(u_labels, table_texel(row + 3u), 0).x;
  vec2 merc = u_origin + offset;
  vec4 c = u_matrix * vec4(project_up(plane_of(offset), merc, altitude(merc) + head.z), 1.0);
  c.z -= u_depth_bias;
  vec2 corner = vec2(float(gl_VertexID & 1), float(gl_VertexID >> 1));
  vec2 q = (a_rect.xy + corner * a_rect.zw) * scale;
  float angle = a_angle;
  vec2 shift = vec2(0.0);
  if (!icon && (bits & 32u) != 0u) {
    // A glyph of a curved text: turned about its own middle, at its place along the line
    // Its slot in the glyph table, in place of a glyph's turn (it has none)
    vec4 glyph = texelFetch(u_glyphs, table_texel(uint(a_angle)), 0);
    q.x -= (a_rect.x + 0.5 * a_rect.z) * scale;
    angle = glyph.z;
    shift = glyph.xy;
  } else if ((bits & (icon ? 8u : 4u)) != 0u) {
    angle += state.y + (icon && (bits & 16u) != 0u ? 3.14159265 : 0.0);
  }
  float cs = cos(angle), sn = sin(angle);
  vec2 px = (vec2(q.x * cs - q.y * sn, q.x * sn + q.y * cs) + shift) * u_pixel_ratio;
  // Screen y runs down, clip y up
  c.xy += vec2(px.x, -px.y) / u_viewport * c.w;
  gl_Position = c;
  v_kind = icon ? -a_scale : 0.0;
  if (icon) {
    v_page = 0.0;
    v_uv = mix(a_uv.xy, a_uv.zw, corner) / u_icon_size;
    return;
  }
  // The pages are stacked in the atlas coordinates: the page from the top of the glyph (half a texel in, safe from
  // rounding), then the place in it
  float page = floor((a_uv.y + 0.5) / u_atlas_size.y);
  v_page = page;
  v_uv = (mix(a_uv.xy, a_uv.zw, corner) - vec2(0.0, page * u_atlas_size.y)) / u_atlas_size;
  float font = a_scale * scale;
  v_edges = vec2(0.75 - halo_width / (font * 8.0), font);
}";

/// Fragment shader: a glyph's fill and halo from its signed distance, an icon's color
pub(super) const FRAGMENT: &str = r"
uniform mediump sampler2DArray u_atlas;
uniform mediump sampler2D u_icons;
uniform float u_opacity;
// How dark the night is (0 to 1): a dark text on a light halo turned light on a dark one, as the night's maps show
// their names
uniform float u_night;
in vec2 v_uv;
flat in float v_page;
flat in vec4 v_fill;
flat in vec4 v_halo;
flat in vec2 v_edges;
flat in float v_kind;
out vec4 color;

void main() {
  if (v_kind > 0.5) {
    // Premultiplied: its color back; a distance field icon (distance in alpha) takes the icon color
    vec4 t = texture(u_icons, v_uv);
    float g = max(fwidth(t.a) * 0.7, 1e-3);
    float a = (v_kind > 1.5 ? smoothstep(0.75 - g, 0.75 + g, t.a) : t.a) * v_fill.a;
    if (a <= 0.0) discard;
    color = vec4(v_kind > 1.5 ? v_fill.rgb : t.rgb / max(t.a, 1e-3), a * u_opacity);
    return;
  }
  float d = texture(u_atlas, vec3(v_uv, v_page)).r;
  float g = max(fwidth(d) * 0.7, 1e-3);
  float fill = smoothstep(0.75 - g, 0.75 + g, d);
  float halo = v_edges.x < 0.75 ? smoothstep(v_edges.x - g, v_edges.x + g, d) : 0.0;
  float a_fill = v_fill.a * fill;
  float a_halo = v_halo.a * halo * (1.0 - a_fill);
  float a = a_fill + a_halo;
  if (a <= 0.0) discard;
  vec3 text = v_fill.rgb;
  vec3 around = v_halo.rgb;
  const vec3 LUMA = vec3(0.299, 0.587, 0.114);
  if (u_night > 0.0 && dot(text, LUMA) < dot(around, LUMA)) {
    // Its hue kept, lifted toward a pale grey; the halo the night's dark blue
    text = mix(text, mix(vec3(0.88, 0.9, 0.95), text, 0.35), u_night);
    around = mix(around, vec3(0.07, 0.09, 0.17), u_night);
  }
  color = vec4((text * a_fill + around * a_halo) / a, a * u_opacity);
}";

/// The uniforms of the program, in the order of `SymbolLayer::uniforms`
pub(super) const UNIFORMS: [&str; 11] = [
    "u_pixel_ratio",
    "u_atlas_size",
    "u_labels",
    "u_visible",
    "u_atlas",
    "u_opacity",
    "u_icon_size",
    "u_icons",
    "u_night",
    "u_glyphs",
    "u_fade",
];

/// Vertex shader of the visibility pass: a point per label, at its texel of the target (`COLUMNS` across), 1 where
/// nothing solid stands before its anchor. The solid scene's depth read at five pixels around the anchor, put back
/// into distances (`u_depths`: near and far planes, pixels per metre): hidden where three stand nearer than the label by
/// more than some metres, so that a label on a roof, or between walls a pixel away, does not waver
pub(super) const VISIBILITY_VERTEX: &str = r"
uniform highp sampler2D u_labels;
uniform highp sampler2D u_scene_depth;
uniform vec2 u_target;
uniform vec3 u_depths;
out float v_seen;

// The distance along the view of a depth of the scene (an OpenGL perspective)
float distance_of(float depth) {
  float z = depth * 2.0 - 1.0;
  return 2.0 * u_depths.x * u_depths.y / (u_depths.y + u_depths.x - z * (u_depths.y - u_depths.x));
}

bool behind_scene(vec4 c) {
  if (c.w <= 0.0) return false;
  vec2 uv = c.xy / c.w * 0.5 + 0.5;
  if (any(lessThan(uv, vec2(0.0))) || any(greaterThan(uv, vec2(1.0)))) return false;
  // The anchor and two pixels around it
  const vec2 TAPS[5] = vec2[5](vec2(0.0), vec2(2.0, 0.0), vec2(-2.0, 0.0), vec2(0.0, 2.0), vec2(0.0, -2.0));
  float margin = max(3.0 * u_depths.z, 0.02 * c.w);
  int nearer = 0;
  for (int k = 0; k < 5; k++) {
    if (distance_of(texture(u_scene_depth, uv + TAPS[k] / (2.0 * u_viewport)).r) < c.w - margin) nearer++;
  }
  return nearer >= 3;
}

void main() {
  uint label = uint(gl_VertexID);
  vec3 head = texelFetch(u_labels, table_texel(label * 5u), 0).xyz;
  vec2 merc = u_origin + head.xy;
  vec4 c = u_matrix * vec4(project_up(plane_of(head.xy), merc, altitude(merc) + head.z), 1.0);
  v_seen = behind_scene(c) ? 0.0 : 1.0;
  vec2 at = vec2(float(label % uint(u_target.x)), float(label / uint(u_target.x))) + 0.5;
  gl_Position = vec4(at / u_target * 2.0 - 1.0, 0.0, 1.0);
  gl_PointSize = 1.0;
}
";

/// Fragment shader of the visibility pass
pub(super) const VISIBILITY_FRAGMENT: &str = r"
in float v_seen;
out vec4 color;
void main() { color = vec4(v_seen); }
";
