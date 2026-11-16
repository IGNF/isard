// The vector tiles' lines (after `features/lines.wgsl` and the declarations of `vectors.rs`): their joins as
// `line-join` says (round, miter, bevel), their offset (`line-offset`, the feature's second size), their translation along the ground,
// their blur (`line-blur`) and their pattern (`line-pattern`) from the icon atlas

struct Bent {
  @builtin(vertex_index) index: u32,
  @location(0) piece: vec4<f32>,
  @location(1) fractions: vec2<f32>,
  @location(2) line: u32,
  // The direction its line comes from at the piece's start and goes on in at its end (diamond angles in Mercator,
  // `pieces::diamond`)
  @location(3) bends: vec2<f32>,
}

struct BentOut {
  @builtin(position) position: vec4<f32>,
  @location(0) @interpolate(flat) color: vec4<f32>,
  @location(1) @interpolate(flat) shape: vec4<f32>,
  @location(2) at: vec3<f32>,
  // The turn at each end (cosine, sine towards `at.x`), seen from the piece going out of it: the start's first
  @location(3) @interpolate(flat) turns: vec4<f32>,
  // Whether each end is mitered (1) or bevelled (0)
  @location(4) @interpolate(flat) miters: vec2<f32>,
  // How far its edge fades (device pixels), its pattern's image pixels per CSS pixel (0: none)
  @location(5) @interpolate(flat) extra: vec2<f32>,
  // Its pattern's place in the icon atlas (texels)
  @location(6) @interpolate(flat) pattern: vec4<f32>,
  // Its feature (the picking pass)
  @location(7) @interpolate(flat) feature: u32,
  // How near the eye the piece is against the view's center (1 there or nearer, toward 0 far away): the glow at night
  @location(8) @interpolate(flat) near: f32,
}

// Vertices a bucket of sorted pieces is drawn past per part it allows (`VectorLayer::sort_pieces`): more than a piece
// of `RELIEF_SEGMENTS` parts takes
const PARTS_STRIDE: u32 = 32u;
// The parts a piece over the relief is drawn in at most (`lines::RELIEF_SEGMENTS`)
const RELIEF_SEGMENTS: i32 = 8;
// Pieces a row of the parts pass's target holds (`VectorLayer::sort_pieces`)
const PARTS_ROW: u32 = 1024u;

// The light of the streets at night: warm, as sodium and LED lamps mixed
const STREET_LIGHT: vec3<f32> = vec3<f32>(1.0, 0.72, 0.38);

// The direction of a diamond angle (not of unit length)
fn diamond(t: f32) -> vec2<f32> {
  if (t < 1.0) {
    return vec2<f32>(1.0 - t, t);
  }

  if (t < 2.0) {
    return vec2<f32>(1.0 - t, 2.0 - t);
  }

  if (t < 3.0) {
    return vec2<f32>(t - 3.0, 2.0 - t);
  }

  return vec2<f32>(t - 3.0, t - 4.0);
}

// Clip position of a point off the piece (Mercator offset), standing on the ground in relief
fn offset_clip(offset: vec2<f32>) -> vec4<f32> {
  let merc = anchor.origin + offset;
  var c = view.matrix * vec4<f32>(project_up(plane_of(offset), merc, altitude(merc)), 1.0);

  c.z -= depth_bias();

  return c;
}

// Direction on screen (device pixels, y up) from clip position a to b; `fallback` if they meet or one is behind
fn toward(a: vec4<f32>, b: vec4<f32>, fallback: vec2<f32>) -> vec2<f32> {
  if (a.w <= 0.0 || b.w <= 0.0) {
    return fallback;
  }

  let d = screen(b) - screen(a);

  return select(fallback, normalize(d), length(d) > 1e-6);
}

// The miter of two unit normals: along their bisector, as long as the corner of two strips a unit wide reaches
fn miter(a: vec2<f32>, b: vec2<f32>) -> vec2<f32> {
  return (a + b) / max(1.0 + dot(a, b), 0.1);
}

@vertex
fn vertex_bent(b: Bent) -> BentOut {
  var out: BentOut;

  out.position = HIDDEN;
  // Moved along the ground by its translation (Mercator, `line.joins.zw`)
  let piece = b.piece + line.joins.zwzw;
  // A tile's pieces sorted by their parts over the relief (`VectorLayer::sort_pieces`): a bucket of up to `bucket` parts
  // drawn `bucket * PARTS_STRIDE` on, its vertices that many; else the sublayer's segments
  let bucket = b.index / PARTS_STRIDE;
  let index = b.index % PARTS_STRIDE;
  let segments = select(i32(line.params.x), i32(bucket), bucket > 0u);
  let p = Piece(index, piece, b.fractions, b.line);
  let lift = vec2<f32>(0.0);
  let entry = textureLoad(line_table, table_texel(p.line), 0).xy;
  let f = u32(entry.x);
  let c0 = piece_clip(p, lift, false, 0.0);
  let c1 = piece_clip(p, lift, false, 1.0);
  // The piece's scale in the ground's perspective against the view's center: a street lies on the ground, as wide as
  // its style says at the center, wider nearer the eye and narrower farther (MapLibre's lines, the raster basemap's)
  let perspective = clamp((view.matrix * vec4<f32>(0.0, 0.0, 0.0, 1.0)).w / max(0.5 * (c0.w + c1.w), 1e-6), 0.0, 8.0);
  // How near the camera the piece is (the glow narrower far away)
  let near = min(perspective, 1.0);
  // Widened by the glow (`params.z`, narrower far away) or the picking's slop
  let width = feature_size(f, 0u) * pixel_ratio() * perspective + line.params.z * near + select(0.0, PICK_SLOP, picking());
  var color = feature_color(f, 0u);

  color.a *= layer_opacity();
  // A pattern: the alpha of its color alone (its second color holds the pattern's place)
  let ratio = select(0.0, style_texel(f, 5u).w, line.atlas.x > 0.0);

  if (ratio > 0.0) {
    color = vec4<f32>(0.0, 0.0, 0.0, style_texel(f, 0u).a * layer_opacity());
  }

  if (!feature_visible(f) || width <= 0.0 || color.a <= 0.0 || c0.w <= 0.0 || c1.w <= 0.0) {
    return out;
  }

  // Its offset, device pixels to the right of its line, in the same perspective
  let offset = feature_size(f, 1u) * pixel_ratio() * perspective;
  // Its ends moved along the miters with the pieces before and after (so that offset lines still meet), pushed out
  // far enough for a miter
  let u = toward(c0, c1, vec2<f32>(1.0, 0.0));
  let n = vec2<f32>(-u.y, u.x);
  let l = length(piece.zw - piece.xy);
  let back = piece.xy - l * normalize(diamond(b.bends.x));
  let ahead = piece.zw + l * normalize(diamond(b.bends.y));
  let u0 = select(u, toward(offset_clip(back), c0, u), b.fractions.x > 0.0);
  let u1 = select(u, toward(c1, offset_clip(ahead), u), b.fractions.y < 1.0);
  let turns = vec4<f32>(dot(u0, u), dot(u0, n), dot(u1, u), dot(u1, n));
  // MapLibre's limit: the miter against the width, 1 / cos(turn / 2)
  let join = i32(line.joins.x);
  let limit = max(line.joins.y, 1.0);
  let miters = vec2<f32>(
    select(0.0, 1.0, join == 1 && sqrt(max(0.5 + 0.5 * turns.x, 0.0)) * limit >= 1.0),

    select(0.0, 1.0, join == 1 && sqrt(max(0.5 + 0.5 * turns.z, 0.0)) * limit >= 1.0)
  );
  let cap_length = select(1.0, max(1.0, sqrt(limit * limit - 1.0)), join == 1);
  let m0 = miter(n, vec2<f32>(-u0.y, u0.x));
  let m1 = miter(n, vec2<f32>(-u1.y, u1.x));
  let len = length((screen(c1) - offset * m1) - (screen(c0) - offset * m0));

  let point = strip_point(i32(index >> 1u), segments, p);
  let parts = point.y;
  let k = point.x;
  let side = f32(index & 1u) * 2.0 - 1.0;
  let step = 1.0 / f32(parts);
  let t = f32(k) * step;
  let cap = select(select(0.0, 1.0, k == parts), -1.0, k == 0);
  let half_width = width * 0.5 + 1.0;
  let c = piece_clip(p, lift, false, t);
  let prev = select(c, piece_clip(p, lift, false, t - step), k > 0);
  let next = select(c, piece_clip(p, lift, false, t + step), k < parts);

  if (c.w <= 0.0 || prev.w <= 0.0 || next.w <= 0.0) {
    return out;
  }

  let dir = toward(prev, next, u);
  let normal = vec2<f32>(-dir.y, dir.x);
  // The normal is to the left (y up): the offset goes the other way
  let across = select(select(normal, m1, k == parts), m0, k == 0);
  let s = screen(c) - across * offset + normal * side * half_width + dir * cap * half_width * cap_length;

  out.position = vec4<f32>(s / anchor.viewport * c.w, c.z, c.w);

  let pushed = half_width * cap_length;
  let along = select(select(t * len, len + pushed, cap > 0.0), -pushed, cap < 0.0);
  let dash = mix(p.fractions.x, p.fractions.y, t) * entry.y * view.up.w * pixel_ratio() / max(width, 1e-3);

  out.color = color;
  out.shape = vec4<f32>(width, len, select(0.0, 1.0, p.fractions.x <= 0.0), select(0.0, 1.0, p.fractions.y >= 1.0));
  out.at = vec3<f32>(side * half_width, along, dash);
  out.turns = turns;
  out.miters = miters;
  out.extra = vec2<f32>(max(style_texel(f, 5u).z, 0.0) * pixel_ratio(), ratio);
  out.pattern = style_texel(f, STYLE_TEXELS - 1u);
  out.feature = f;
  out.near = near;

  return out;
}

@fragment
fn fragment_bent(in: BentOut) -> @location(0) vec4<f32> {
  // Before any branch: the derivatives need every pixel of the quad
  let w = max(fwidth(in.at.z), 1e-4);
  let half = in.shape.x * 0.5;
  let shape = line_distance(in.at.y, in.at.x, in.shape.y, half, in.shape.zw);
  var d = shape.x;
  let along = shape.y;

  if (along > 0.0 && shape.z < 0.5 && i32(line.joins.x) != 0) {
    // A miter or a bevel past an end: the strip carried on, up to the bisector with the next piece (a little past it,
    // where that piece meets it), seen from the piece going out of that end
    let start = in.at.y < 0.0;
    let turn = select(in.turns.zw, in.turns.xy, start);
    let q = vec2<f32>(along, select(in.at.x, -in.at.x, start));
    let bisector = vec2<f32>(1.0 + turn.x, turn.y);
    let cos_half = 0.5 * length(bisector);

    if (cos_half < 1e-3 || dot(q, bisector) / (2.0 * cos_half) > 0.5) {
      discard;
    }

    d = abs(in.at.x);

    if (select(in.miters.y, in.miters.x, start) < 0.5) {
      // Bevelled: cut along the line through the two strips' outer corners, which lies cos(turn / 2) half widths out
      let outer = select(-1.0, 1.0, turn.y >= 0.0);
      let out_dir = vec2<f32>(outer * turn.y, -outer * (1.0 + turn.x)) / (2.0 * cos_half);

      d = max(d, dot(q, out_dir) + half * (1.0 - cos_half));
    }
  }

  // Blurred: the edge fading over that many pixels
  let blur = in.extra.x;
  var alpha = select(clamp(half - d + 0.5, 0.0, 1.0), clamp((half - d + 0.5) / blur, 0.0, 1.0), blur > 1.0);

  alpha *= dashed(in.at.z, w);

  if (alpha <= 0.0) {
    discard;
  }

  if (in.extra.y > 0.0) {
    // As MapLibre: the pattern as tall as the line, repeated along it (`at.z`: line widths along the line)
    let size = in.pattern.zw;
    let t = vec2<f32>(fract(in.at.z * size.y / size.x), clamp(in.at.x / in.shape.x + 0.5, 0.0, 0.999));
    let c = textureLoad(icon_atlas, vec2<i32>(in.pattern.xy + t * size), 0);

    return vec4<f32>(c.rgb / max(c.a, 1e-4), c.a * in.color.a * alpha);
  }

  return vec4<f32>(in.color.rgb, in.color.a * alpha);
}

// The picking pass: the feature's color where the line (widened) covers the pixel, its joins round
@fragment
fn fragment_pick_bent(in: BentOut) -> @location(0) vec4<f32> {
  let half = in.shape.x * 0.5;

  if (line_distance(in.at.y, in.at.x, in.shape.y, half, in.shape.zw).x > half) {
    discard;
  }

  return pick_color(pick_base() + in.feature);
}

// The glow of a lit street at night (`line.atlas.z`: its strength; the line widened by its spread, `line.params.z`):
// the street light, brightest along the middle, fading far away, added to the frame
@fragment
fn fragment_glow_bent(in: BentOut) -> @location(0) vec4<f32> {
  let half = in.shape.x * 0.5;
  let d = line_distance(in.at.y, in.at.x, in.shape.y, half, in.shape.zw).x;
  let alpha = clamp(half - d + 0.5, 0.0, 1.0);
  // Brightest along the middle, fading out to the edge
  let k = clamp(1.0 - d / max(half, 1e-3), 0.0, 1.0);

  if (alpha * k <= 0.0) {
    discard;
  }

  return vec4<f32>(STREET_LIGHT * line.atlas.z * alpha * k * k * in.near, 0.0);
}

struct PartsOut {
  @builtin(position) position: vec4<f32>,
  @location(0) @interpolate(flat) parts: u32,
}

// The parts a tile's pieces are drawn in over the relief (`VectorLayer::sort_pieces`): each piece a small triangle over
// its own texel (`PARTS_ROW` a row), the target `rows` high (the draw's first vertex `3 * rows`); the relief alone read
// (group 1), without the sublayer's translation
@vertex
fn vertex_parts(b: Bent, @builtin(instance_index) instance: u32) -> PartsOut {
  let rows = f32(b.index / 3u);
  let corner = b.index % 3u;
  let p = Piece(0u, b.piece, b.fractions, b.line);
  let texel = vec2<f32>(f32(instance % PARTS_ROW), f32(instance / PARTS_ROW)) + 0.5;
  // Around the texel's center, inside it
  let around = select(select(vec2<f32>(-0.4, -0.4), vec2<f32>(0.8, -0.4), corner == 1u), vec2<f32>(-0.4, 0.8), corner == 2u);
  let at = (texel + around) / vec2<f32>(f32(PARTS_ROW), rows);

  return PartsOut(vec4<f32>(at.x * 2.0 - 1.0, 1.0 - at.y * 2.0, 0.0, 1.0), u32(strip_point(0, RELIEF_SEGMENTS, p).y));
}

@fragment
fn fragment_parts(in: PartsOut) -> @location(0) vec4<u32> {
  return vec4<u32>(in.parts, 0u, 0u, 0u);
}

