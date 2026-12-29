// A symbol layer (after `view.wgsl`, `overlay.wgsl` and `table.rs`'s WGSL): a glyph or an icon per instanced quad
// facing the screen or lying on the ground, around its label's anchor, scaled and turned as its placement says
// (`isard_layers::labels::placement`); the glyph's signed distance turned into its fill and halo, an icon premultiplied
// or a distance field taking the icon color

// Labels are pulled towards the camera by this fraction of their distance (on the relief, on a roof)
const DEPTH_BIAS: f32 = 0.01;

struct Symbols {
  // Size of a page of the glyph atlas, size of the icon atlas (texels)
  sizes: vec4<f32>,
  // The pixel ratio, the layer's opacity, how dark the night is (0 to 1), 1 through parallel rays
  misc: vec4<f32>,
  // What puts the scene's depths back into distances (near and far planes, local units per metre), 1 to hide a
  // label behind the solid scene
  depths: vec4<f32>,
}

@group(2) @binding(0) var<uniform> symbols: Symbols;
// Per label: offset and height, fill, halo, halo width, icon color (5 texels)
@group(2) @binding(1) var labels: texture_2d<f32>;
// Per label, this frame: what shows and turns, angle on screen, text scale, icon scale (for a text on the ground, the
// Mercator length of a pixel of the ground there)
@group(2) @binding(2) var visible: texture_2d<f32>;
// Per glyph of the curved texts: its offset from its anchor (CSS pixels, of the ground for a text on it) and its angle
// (radians, clockwise)
@group(2) @binding(3) var glyphs: texture_2d<f32>;
// Per label: its text's and its icon's opacity as they fade in and out
@group(2) @binding(4) var fade: texture_2d<f32>;
@group(2) @binding(5) var glyph_atlas: texture_2d_array<f32>;
@group(2) @binding(6) var icon_atlas: texture_2d<f32>;
@group(2) @binding(7) var atlas_sampler: sampler;
// The solid scene's depth from the camera in a color (24 bits, alpha 0 where nothing was drawn: `fragment_depth`)
@group(3) @binding(1) var scene_depth: texture_2d<f32>;

struct Quad {
  @builtin(vertex_index) index: u32,
  @location(0) label: u32,
  @location(1) rect: vec4<f32>,
  @location(2) uv: vec4<f32>,
  // Font scale of a glyph; -1 for an icon, -2 for a signed distance field icon
  @location(3) scale: f32,
  // Turn of an icon about the anchor (radians, clockwise); a curved text's glyph's slot in the glyph table
  @location(4) angle: f32,
}

// The outline of a glyph or of a distance field icon in its texels (192 of 255, as MapLibre's glyphs), and the pixels
// of distance the texels hold
const SDF_EDGE: f32 = 0.75;
const SDF_RADIUS: f32 = 8.0;
// How far an edge fades on each side of the outline, a share of the distance from one pixel to the next: isard's own,
// about a pixel and a half in all
const EDGE_WIDTH: f32 = 0.7;

struct SymbolOut {
  @builtin(position) position: vec4<f32>,
  @location(0) uv: vec2<f32>,
  // Page of the glyph atlas
  @location(1) @interpolate(flat) page: i32,
  // A glyph's fill, an icon's color (its opacity in alpha)
  @location(2) @interpolate(flat) fill: vec4<f32>,
  @location(3) @interpolate(flat) halo: vec4<f32>,
  // Halo edge in distance units, and the font scale
  @location(4) @interpolate(flat) edges: vec2<f32>,
  // 0: a glyph, 1: an icon, 2: a signed distance field icon
  @location(5) @interpolate(flat) kind: f32,
}

// The distance along the view of a depth of the scene (0 at the near plane, 1 at the far one): perspective, or
// through parallel rays (`misc.w`), linear
fn distance_of(depth: f32) -> f32 {
  let near = symbols.depths.x;
  let far = symbols.depths.y;

  if (symbols.misc.w > 0.5) {
    return near + depth * (far - near);
  }

  return near * far / (far - depth * (far - near));
}

// The distance along the view of a clip position: its w in the perspective, its depth through parallel rays
fn distance_along(c: vec4<f32>) -> f32 {
  if (symbols.misc.w > 0.5) {
    return distance_of(c.z / c.w);
  }

  return c.w;
}

// The scene's depth at a pixel (1 where nothing was drawn)
fn scene_depth_at(p: vec2<i32>) -> f32 {
  let size = vec2<i32>(textureDimensions(scene_depth)) - 1;
  let packed = textureLoad(scene_depth, clamp(p, vec2<i32>(0), size), 0);

  return unpack_depth(packed);
}

// Whether something solid stands before a label's anchor (its clip position): the scene's depth read at five pixels
// around it, hidden where three stand nearer than the label by more than some metres, so that a label on a roof, or
// between walls a pixel away, does not waver from frame to frame
fn behind_scene(c: vec4<f32>) -> bool {
  if (c.w <= 0.0) {
    return false;
  }

  let ndc = c.xy / c.w;

  if (any(abs(ndc) > vec2<f32>(1.0))) {
    return false;
  }

  // Pixels from the top left, as the texture's rows
  let size = vec2<f32>(textureDimensions(scene_depth));
  let at = vec2<i32>(floor(vec2<f32>(ndc.x * 0.5 + 0.5, 0.5 - ndc.y * 0.5) * size));
  let distance = distance_along(c);
  let margin = max(3.0 * symbols.depths.z, 0.02 * distance);
  // The anchor and two pixels around it
  var taps = array<vec2<i32>, 5>(vec2<i32>(0), vec2<i32>(2, 0), vec2<i32>(-2, 0), vec2<i32>(0, 2), vec2<i32>(0, -2));
  var nearer = 0;

  for (var k = 0; k < 5; k += 1) {
    if (distance_of(scene_depth_at(at + taps[k])) < distance - margin) {
      nearer += 1;
    }
  }

  return nearer >= 3;
}

@vertex
fn vertex(q: Quad) -> SymbolOut {
  var out: SymbolOut;

  out.position = HIDDEN;
  // Placed this frame: what shows and turns, the angle on screen, the text's and the icon's scales
  let state = textureLoad(visible, table_texel(q.label), 0);
  let bits = u32(state.x);
  let icon = q.scale < 0.0;
  let faded = textureLoad(fade, table_texel(q.label), 0);
  let opacity = select(faded.x, faded.y, icon);

  if ((bits & select(1u, 2u, icon)) == 0u || opacity <= 0.0) {
    return out;
  }

  let scale = select(state.z, state.w, icon);
  let row = q.label * 5u;
  // Its offset from the origin, and its height over the ground
  let head = textureLoad(labels, table_texel(row), 0).xyz;
  let offset = head.xy;

  out.fill = textureLoad(labels, table_texel(row + select(1u, 4u, icon)), 0);
  out.halo = textureLoad(labels, table_texel(row + 2u), 0);
  out.fill.a *= opacity;
  out.halo.a *= opacity;
  let halo_width = textureLoad(labels, table_texel(row + 3u), 0).x;
  let merc = anchor.origin + offset;
  // On the copy of the world nearest to the center, as its placement (`isard_layers::labels::placement`) put it
  var c = view.matrix * vec4<f32>(project_up(plane_of_nearest(offset), merc, altitude(merc) + head.z), 1.0);

  // Hidden whole when something solid stands before its anchor (a building, a tree), not cut where its text overlaps
  // a wall
  if (symbols.depths.w > 0.5 && behind_scene(c)) {
    return out;
  }

  c.z -= depth_bias();
  let corner = vec2<f32>(f32(q.index & 1u), f32(q.index >> 1u));
  var p = (q.rect.xy + corner * q.rect.zw) * scale;
  var angle = q.angle;
  var shift = vec2<f32>(0.0);

  if (!icon && (bits & 32u) != 0u) {
    // A glyph of a curved text: turned about its own middle, at its place along the line
    let glyph = textureLoad(glyphs, table_texel(u32(q.angle)), 0);

    p.x -= (q.rect.x + 0.5 * q.rect.z) * scale;
    angle = glyph.z;
    shift = glyph.xy;
  } else if ((bits & select(4u, 8u, icon)) != 0u) {
    angle += state.y + select(0.0, 3.14159265, icon && (bits & 16u) != 0u);
  }

  let cs = cos(angle);
  let sn = sin(angle);
  let turned = vec2<f32>(p.x * cs - p.y * sn, p.x * sn + p.y * cs) + shift;

  if (!icon && (bits & 64u) != 0u) {
    // On the ground: its corner projected from there, at its own depth where it is nearer than its anchor (the ground
    // there would hide it), else at its anchor's as the labels that face the screen (the ground may rise behind it)
    let moved = turned * state.w;
    let plane = plane_of_nearest(offset) + moved * view.up.w;
    let corner_at = view.matrix * vec4<f32>(project_up(plane, merc + moved, altitude(merc) + head.z), 1.0);

    let depth = min(c.z / c.w * corner_at.w, corner_at.z - depth_bias());

    out.position = vec4<f32>(corner_at.xy, depth, corner_at.w);
  } else {
    let px = turned * symbols.misc.x;

    // Screen y runs down, clip y up
    out.position = vec4<f32>(c.xy + vec2<f32>(px.x, -px.y) / anchor.viewport * c.w, c.zw);
  }
  out.kind = select(0.0, -q.scale, icon);

  if (icon) {
    out.uv = mix(q.uv.xy, q.uv.zw, corner) / symbols.sizes.zw;

    return out;
  }

  // The pages are stacked in the atlas coordinates: the page from the top of the glyph (half a texel in, safe from
  // rounding), then the place in it
  let atlas = symbols.sizes.xy;
  let page = floor((q.uv.y + 0.5) / atlas.y);

  out.page = i32(page);
  out.uv = (mix(q.uv.xy, q.uv.zw, corner) - vec2<f32>(0.0, page * atlas.y)) / atlas;
  let font = q.scale * scale;

  out.edges = vec2<f32>(SDF_EDGE - halo_width / (font * SDF_RADIUS), font);

  return out;
}

@fragment
fn fragment(in: SymbolOut) -> @location(0) vec4<f32> {
  // Both atlases read before any branch: the derivatives need every pixel of the quad
  let t = textureSample(icon_atlas, atlas_sampler, in.uv);
  let d = textureSample(glyph_atlas, atlas_sampler, in.uv, in.page).r;
  let icon_edge = max(fwidth(t.a) * EDGE_WIDTH, 1e-3);
  let g = max(fwidth(d) * EDGE_WIDTH, 1e-3);
  let opacity = symbols.misc.y;

  if (in.kind > 0.5) {
    // Premultiplied: its color back; a distance field icon (distance in alpha) takes the icon color
    let a = select(t.a, smoothstep(SDF_EDGE - icon_edge, SDF_EDGE + icon_edge, t.a), in.kind > 1.5) * in.fill.a;

    if (a <= 0.0) {
      discard;
    }

    return vec4<f32>(select(t.rgb / max(t.a, 1e-3), in.fill.rgb, in.kind > 1.5), a * opacity);
  }

  let fill = smoothstep(SDF_EDGE - g, SDF_EDGE + g, d);
  let halo = select(0.0, smoothstep(in.edges.x - g, in.edges.x + g, d), in.edges.x < SDF_EDGE);
  let a_fill = in.fill.a * fill;
  let a_halo = in.halo.a * halo * (1.0 - a_fill);
  let a = a_fill + a_halo;

  if (a <= 0.0) {
    discard;
  }

  var text = in.fill.rgb;
  var around = in.halo.rgb;
  let luma = vec3<f32>(0.299, 0.587, 0.114);
  let night = symbols.misc.z;

  if (night > 0.0 && dot(text, luma) < dot(around, luma)) {
    // Its hue kept, lifted toward a pale grey; the halo the night's dark blue
    text = mix(text, mix(vec3<f32>(0.88, 0.9, 0.95), text, 0.35), night);
    around = mix(around, vec3<f32>(0.07, 0.09, 0.17), night);
  }

  return vec4<f32>((text * a_fill + around * a_halo) / a, a * opacity);
}
