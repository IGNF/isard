// The vector tiles' lines (after `features/lines.wgsl` and the declarations of `vectors.rs`): their joins as
// `line-join` says (round, miter, bevel), their offset (`line-offset`, the feature's second size), their translation
// along the ground, their blur (`line-blur`) and their pattern (`line-pattern`) from the icon atlas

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
  // A piece is drawn in one part, flat: over the relief the lines are in the ground's pages
  let index = b.index;
  let segments = i32(line.params.x);
  let p = Piece(index, piece, b.fractions, b.line);
  let lift = vec2<f32>(0.0);
  let entry = textureLoad(line_table, table_texel(p.line), 0).xy;
  let f = u32(entry.x);
  let e0 = piece_clip(p, lift, false, 0.0);
  let e1 = piece_clip(p, lift, false, 1.0);
  // The part in front of the eye: a street passing under the camera cut there (`piece_span`), its cut ends no ends
  let span = piece_span(p, lift, false, e0, e1);
  let cut = vec2<bool>(span.x > 0.0, span.y < 1.0);
  // (branches, not `select`, which would sample the ground twice more for every piece)
  var c0 = e0;
  var c1 = e1;

  if (cut.x) {
    c0 = piece_clip(p, lift, false, span.x);
  }

  if (cut.y) {
    c1 = piece_clip(p, lift, false, span.y);
  }
  // The piece's scale in the ground's perspective against the view's center: a street lies on the ground, as wide as
  // its style says at the center, wider nearer the eye and narrower farther (MapLibre's lines, the raster basemap's).
  // The center at its altitude (`view.eye.w`), not the sea level under it: over the relief, close to the ground, that
  // made the streets several times as wide as the style says
  let perspective = clamp(view.eye.w / max(0.5 * (c0.w + c1.w), 1e-6), 0.0, 8.0);
  // How near the camera the piece is (the glow narrower far away)
  let near = min(perspective, 1.0);
  // Widened by the glow (`params.z`, narrower far away); the picking pass as wide as the frame (`features/lines.wgsl`)
  let width = feature_size(f, 0u) * pixel_ratio() * perspective + line.params.z * near;
  var color = feature_color(f, 0u);

  color.a *= layer_opacity();
  // A pattern: the alpha of its color alone (its second color holds the pattern's place)
  let ratio = select(0.0, style_texel(f, 5u).w, line.atlas.x > 0.0);

  if (ratio > 0.0) {
    color = vec4<f32>(0.0, 0.0, 0.0, style_texel(f, 0u).a * layer_opacity());
  }

  if (!feature_visible(f) || width <= 0.0 || color.a <= 0.0 || span.y <= span.x || c0.w <= 0.0 || c1.w <= 0.0) {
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
  let u0 = select(u, toward(offset_clip(back), c0, u), b.fractions.x > 0.0 && !cut.x);
  let u1 = select(u, toward(c1, offset_clip(ahead), u), b.fractions.y < 1.0 && !cut.y);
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
  // Along the span in front of the eye (the whole piece but under the camera)
  let along_piece = (span.y - span.x) * step;
  let at_piece = mix(span.x, span.y, t);
  let c = piece_clip(p, lift, false, at_piece);
  let prev = select(c, piece_clip(p, lift, false, at_piece - along_piece), k > 0);
  let next = select(c, piece_clip(p, lift, false, at_piece + along_piece), k < parts);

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
  // In widths of this piece, its perspective counted: exact in the ground's pages, the only place dashed lines are
  // drawn (`tiles::list_draws`), seen from straight above. In a tilted view the dashes would break at each joint
  let dash = mix(p.fractions.x, p.fractions.y, at_piece) * entry.y * view.up.w * pixel_ratio() / max(width, 1e-3);

  out.color = color;
  out.shape = vec4<f32>(
    width,
    len,
    select(0.0, 1.0, p.fractions.x <= 0.0 && !cut.x),
    select(0.0, 1.0, p.fractions.y >= 1.0 && !cut.y)
  );
  out.at = vec3<f32>(side * half_width, along, dash);
  out.turns = turns;
  out.miters = miters;
  out.extra = vec2<f32>(max(style_texel(f, 5u).z, 0.0) * pixel_ratio(), ratio);
  out.pattern = style_texel(f, STYLE_TEXELS - 1u);
  out.feature = f;
  out.near = near;

  return out;
}

// How far past each of its ends a dash is drawn, in line widths, `across` line widths from the line's middle, for the
// line's cap (0 butt, 1 round, 2 square). As MapLibre's, a round cap rounds the dashes, a square one lengthens only the
// ends of the line
fn dash_reach(cap: i32, across: f32) -> f32 {
  return select(0.0, sqrt(max(0.25 - across * across, 0.0)), cap == 1);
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

  // The edge fades over a pixel, and over as many more as it is blurred (MapLibre's `line-blur`)
  var alpha = clamp((half - d + 0.5) / (max(in.extra.x, 0.0) + 1.0), 0.0, 1.0);

  // Round dashes reach less far towards the line's edges
  let across = in.at.x / max(in.shape.x, 1e-3);
  let cap = i32(line.params.y);

  alpha *= dashed(in.at.z, w, dash_reach(cap, across));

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

// The picking pass: the feature's color where the line covers the pixel, its joins round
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
