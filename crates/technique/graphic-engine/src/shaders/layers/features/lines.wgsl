// A line layer (after `view.wgsl`, `overlay.wgsl`, the feature styles and the declarations of `line`, its uniforms:
// dash, params, and `line_table`, per line its feature and its length: `LINE_DECLARATIONS`): each piece of a line (`isard_graphic_engine::scene::pieces`)
// an instanced strip of `segments` parts facing the screen, wide enough for its round caps: two pieces meeting at a
// point overlap in a round join. In relief the pieces stand on the ground, in parts that follow its bumps

// Lines in relief are pulled towards the camera by this fraction of their distance: the ground under them is
// interpolated between the vertices of its mesh and can rise a little above the line
const DEPTH_BIAS: f32 = 0.002;

struct Piece {
  @builtin(vertex_index) index: u32,
  // From, to (Mercator offsets); fractions of the line's length at both ends; the line
  @location(0) piece: vec4<f32>,
  @location(1) fractions: vec2<f32>,
  @location(2) line: u32,
}

struct LineOut {
  @builtin(position) position: vec4<f32>,
  @location(0) @interpolate(flat) color: vec4<f32>,
  // The width (device pixels), the piece's length on screen, whether its start and its end are the ends of its line
  // (their caps), else joins with the next piece
  @location(1) @interpolate(flat) shape: vec4<f32>,
  // Across the piece and along it (device pixels), along its line in line widths (the dashes)
  @location(2) at: vec3<f32>,
  // Its feature (the picking pass)
  @location(3) @interpolate(flat) feature: u32,
}

// Device pixels a line is widened by in the picking pass: a thin line is easy to hit
const PICK_SLOP: f32 = 8.0;

// How far (metres) the relief may stray from a part of a piece in relief, between its ends: a piece as straight as its
// ground in fewer parts than `segments`, one on flat ground (a GPU draws thin triangles of a few pixels at a high cost)
const PART_TOLERANCE: f32 = 0.25;

// The point along piece `p` of the strip's vertex pair `k` (0 to `segments`) and the piece's parts: as many as the
// relief's bend along it asks, at its quarters against the straight line between its ends (n parts stray about n²
// Vertices a bucket of sorted pieces is drawn past per part it allows (`parts`): more than a piece
// of `RELIEF_SEGMENTS` parts takes
const PARTS_STRIDE: u32 = 32u;
// The parts a piece over the relief is drawn in at most (`lines::RELIEF_SEGMENTS`)
const RELIEF_SEGMENTS: i32 = 8;
// Pieces a row of the parts pass's target holds (`parts`)
const PARTS_ROW: u32 = 1024u;

// times less), at most `segments`; the pairs past them on the same points
fn strip_point(k: i32, segments: i32, p: Piece) -> vec2<i32> {
  var parts = 1;

  if (segments > 1) {
    let a = anchor.origin + p.piece.xy;
    let b = anchor.origin + p.piece.zw;
    let h0 = altitude(a);
    let h1 = altitude(b);
    let bend = max(
      abs(altitude(mix(a, b, 0.5)) - 0.5 * (h0 + h1)),
      max(abs(altitude(mix(a, b, 0.25)) - mix(h0, h1, 0.25)), abs(altitude(mix(a, b, 0.75)) - mix(h0, h1, 0.75)))
    );

    parts = clamp(i32(ceil(sqrt(bend / PART_TOLERANCE))), 1, segments);
  }

  return vec2<i32>(k * parts / segments, parts);
}

// Clip position of the point at `t` along the piece, standing on the ground in relief (lifted to its heights in space:
// `lift`, metres at its ends)
fn piece_clip(p: Piece, lift: vec2<f32>, lifted: bool, t: f32) -> vec4<f32> {
  let offset = mix(p.piece.xy, p.piece.zw, t);
  let merc = anchor.origin + offset;
  var h = altitude(merc);

  if (lifted) {
    let l = mix(lift.x, lift.y, t);
    let relief = anchor.page.w;

    h = select(h + l, l * select(1.0, relief, relief > 0.0), line.params.w > 0.5);
  }

  var c = view.matrix * vec4<f32>(project_up(plane_of(offset), merc, h), 1.0);

  c.z -= depth_bias();

  return c;
}

// How far in front of the eye a piece is cut, against its farther end's depth (clip w)
const EYE_MARGIN: f32 = 1e-3;

// The span of piece `p` (0 to 1 along it) in front of the eye, its ends' clip positions `c0` and `c1`: all of it, or a
// piece passing under the camera (a tilted view close to the ground, past the source's deepest level its pieces tens of
// metres long) cut where it goes behind it, not left out; none (`x` past `y`) if it lies wholly behind. Its depth along
// it is near enough linear, the ground's heights met by a second step
fn eye_span(p: Piece, lift: vec2<f32>, lifted: bool, c0: vec4<f32>, c1: vec4<f32>) -> vec2<f32> {
  let near = EYE_MARGIN * max(c0.w, c1.w);

  if (c0.w >= near && c1.w >= near) {
    return vec2<f32>(0.0, 1.0);
  }

  if (max(c0.w, c1.w) <= 0.0) {
    return vec2<f32>(1.0, 0.0);
  }

  // From the end in front toward the one behind: where the depth meets the margin, then again from that point
  let start = c0.w < near;
  let front = select(c1.w, c0.w, c1.w < near);
  let t_front = select(1.0, 0.0, c1.w < near);
  let behind = select(c0.w, c1.w, c1.w < near);
  var t = t_front + (1.0 - 2.0 * t_front) * (front - near) / (front - behind);
  let w = piece_clip(p, lift, lifted, t).w;

  t = mix(t_front, t, clamp((front - near) / max(front - w, 1e-6), 0.0, 1.0));

  return select(vec2<f32>(0.0, t), vec2<f32>(t, 1.0), start);
}

fn line_vertex(p: Piece, lift: vec2<f32>, lifted: bool) -> LineOut {
  var out: LineOut;

  out.position = HIDDEN;
  let entry = textureLoad(line_table, table_texel(p.line), 0).xy;
  let f = u32(entry.x);
  let e0 = piece_clip(p, lift, lifted, 0.0);
  let e1 = piece_clip(p, lift, lifted, 1.0);
  // The part in front of the eye (`eye_span`)
  let span = eye_span(p, lift, lifted, e0, e1);
  // (branches, not `select`, which would sample the ground twice more for every piece)
  var c0 = e0;
  var c1 = e1;

  if (span.x > 0.0) {
    c0 = piece_clip(p, lift, lifted, span.x);
  }

  if (span.y < 1.0) {
    c1 = piece_clip(p, lift, lifted, span.y);
  }
  // In a page of the ground (`params.z`), a size of the style at the page's scale (`view.eye.w`: `draping`'s view)
  let scale = select(1.0, view.eye.w, line.params.z > 0.5);
  let width = feature_size(f, 0u) * pixel_ratio() * scale + select(0.0, PICK_SLOP, picking());
  var color = feature_color(f, 0u);

  color.a *= layer_opacity();

  if (!feature_visible(f) || width <= 0.0 || color.a <= 0.0 || span.y <= span.x || c0.w <= 0.0 || c1.w <= 0.0) {
    return out;
  }

  // The vertex of the strip: where along the piece (0 to 1), which side, which end (-1 start, 1 end, else 0); both
  // ends pushed out by a half width, one more pixel for the antialiasing: room for the round caps
  // Sorted by their parts over the relief (`parts`): a bucket of up to `bucket` parts drawn `bucket * PARTS_STRIDE` on
  let bucket = p.index / PARTS_STRIDE;
  let index = p.index % PARTS_STRIDE;
  let point = strip_point(i32(index >> 1u), select(i32(line.params.x), i32(bucket), bucket > 0u), p);
  let segments = point.y;
  let k = point.x;
  let side = f32(index & 1u) * 2.0 - 1.0;
  let step = 1.0 / f32(segments);
  let t = f32(k) * step;
  let cap = select(select(0.0, 1.0, k == segments), -1.0, k == 0);
  let half_width = width * 0.5 + 1.0;
  // Along the span in front of the eye (the whole piece but under the camera)
  let along_piece = (span.y - span.x) * step;
  let at_piece = mix(span.x, span.y, t);
  let c = piece_clip(p, lift, lifted, at_piece);
  let prev = select(c, piece_clip(p, lift, lifted, at_piece - along_piece), k > 0);
  let next = select(c, piece_clip(p, lift, lifted, at_piece + along_piece), k < segments);

  if (c.w <= 0.0 || prev.w <= 0.0 || next.w <= 0.0) {
    return out;
  }

  out.position = strip_position(c, prev, next, vec3<f32>(side, cap, 1.0), half_width);

  let len = length(screen(c1) - screen(c0));
  let along = select(select(t * len, len + half_width, cap > 0.0), -half_width, cap < 0.0);
  let dash = mix(p.fractions.x, p.fractions.y, at_piece) * entry.y * view.up.w * pixel_ratio() / max(width, 1e-3);

  out.color = color;
  // An end cut at the eye is no end of its line: no cap there
  out.shape = vec4<f32>(
    width,
    len,
    select(0.0, 1.0, p.fractions.x <= 0.0 && span.x <= 0.0),
    select(0.0, 1.0, p.fractions.y >= 1.0 && span.y >= 1.0)
  );
  out.at = vec3<f32>(side * half_width, along, dash);
  out.feature = f;

  return out;
}

@vertex
fn vertex(p: Piece) -> LineOut {
  return line_vertex(p, vec2<f32>(0.0), false);
}

// Lines in space: the heights of the piece's ends (metres)
@vertex
fn vertex_lifted(p: Piece, @location(3) heights: vec2<f32>) -> LineOut {
  return line_vertex(p, heights, true);
}

// The distance (pixels) of a point to its piece, `at` along it and `across`, round beyond its ends; at the end of its
// line (`ends`: whether its start and its end are), as its cap says (0 butt, 1 round, 2 square). The distance, how far
// past an end the point is, 1 past a cap
fn line_distance(at: f32, across: f32, len: f32, half: f32, ends: vec2<f32>) -> vec3<f32> {
  let along = select(select(0.0, at - len, at > len), -at, at < 0.0);
  let cap = along > 0.0 && select(ends.y, ends.x, at < 0.0) > 0.5;
  let kind = i32(line.params.y);
  var d = length(vec2<f32>(along, across));

  if (cap && kind == 0) {
    d = max(along + half, abs(across));
  }

  if (cap && kind == 2) {
    d = max(along, abs(across));
  }

  return vec3<f32>(d, along, select(0.0, 1.0, cap));
}

// How much of a dash covers a point `at` line widths along its line, `w` the derivative of `at` (1 without dashes)
fn dashed(at: f32, w: f32) -> f32 {
  let dash = line.dash;

  if (dash.x <= 0.0) {
    return 1.0;
  }

  let period = dash.x + dash.y + dash.z + dash.w;
  let p = at - period * floor(at / period);
  var on = smoothstep(-w, w, dash.x - p) * smoothstep(-w, w, p);

  if (dash.z > 0.0) {
    let q = p - dash.x - dash.y;

    on = max(on, smoothstep(-w, w, dash.z - q) * smoothstep(-w, w, q));
  }

  return on;
}

@fragment
fn fragment(in: LineOut) -> @location(0) vec4<f32> {
  // Before any branch: the derivatives need every pixel of the quad
  let w = max(fwidth(in.at.z), 1e-4);
  let half = in.shape.x * 0.5;
  let d = line_distance(in.at.y, in.at.x, in.shape.y, half, in.shape.zw).x;
  let alpha = clamp(half - d + 0.5, 0.0, 1.0) * dashed(in.at.z, w);

  if (alpha <= 0.0) {
    discard;
  }

  return vec4<f32>(in.color.rgb, in.color.a * alpha);
}

// The picking pass: the feature's color where the line (widened) covers the pixel, dashes or not
@fragment
fn fragment_pick(in: LineOut) -> @location(0) vec4<f32> {
  let half = in.shape.x * 0.5;

  if (line_distance(in.at.y, in.at.x, in.shape.y, half, in.shape.zw).x > half) {
    discard;
  }

  return pick_color(pick_base() + in.feature);
}

struct PartsOut {
  @builtin(position) position: vec4<f32>,
  @location(0) @interpolate(flat) parts: u32,
}

// The parts pieces of lines are drawn in over the relief (`parts`): each piece a small triangle over its own texel
// (`PARTS_ROW` a row), the target `rows` high (the draw's first vertex `3 * rows`); the relief alone read (group 1),
// without a translation
@vertex
fn vertex_parts(piece: Piece, @builtin(instance_index) instance: u32) -> PartsOut {
  let rows = f32(piece.index / 3u);
  let corner = piece.index % 3u;
  let p = Piece(0u, piece.piece, piece.fractions, piece.line);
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
