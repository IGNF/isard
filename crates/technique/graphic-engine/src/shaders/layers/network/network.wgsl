// A network layer (after `view.wgsl`, `overlay.wgsl`, `TABLE_WGSL` and `HEAT_SCALE`): each piece of an edge
// (`scene::pieces`) an instanced strip facing the screen, its ends pushed out by half its half width; in relief in
// parts that follow the ground. The value at a point of an edge worked out from its nodes' values and its costs: per
// pixel for the lines, at the vertices for the halo (a wide soft glow needs no meeting point of two fronts to the
// pixel, and its pixels are many)

// Pulled towards the camera by this fraction of their distance in relief, as the line layers
const DEPTH_BIAS: f32 = 0.002;

struct Network {
  // The pass: the width (device pixels), the opacity, 1 for the halo (else the lines), the parts of a piece
  draw: vec4<f32>,
  // The highest value shown, the contour interval (0: none), the share of the maximum the colors fade out over, 1 with
  // costs (else the values interpolated along the edges)
  style: vec4<f32>,
  // The color of the unreached parts, straight alpha
  unreached: vec4<f32>,
}

@group(2) @binding(0) var<uniform> network: Network;
// Per node its value (R32F); per edge its nodes (RG32UI), its costs from A then from B (RG32F), its width factor (R32F)
@group(2) @binding(1) var node_values: texture_2d<f32>;
@group(2) @binding(2) var edge_nodes: texture_2d<u32>;
@group(2) @binding(3) var edge_costs: texture_2d<f32>;
@group(2) @binding(4) var edge_scales: texture_2d<f32>;
@group(2) @binding(5) var ramp: texture_2d<f32>;
@group(2) @binding(6) var ramp_sampler: sampler;

struct Piece {
  @builtin(vertex_index) index: u32,
  // From, to (Mercator offsets); fractions of the edge's length at both ends; the edge
  @location(0) piece: vec4<f32>,
  @location(1) fractions: vec2<f32>,
  @location(2) edge: u32,
}

struct NetworkOut {
  @builtin(position) position: vec4<f32>,
  @location(0) fraction: f32,
  // The values of its nodes, its costs
  @location(1) @interpolate(flat) ends: vec4<f32>,
  // Across the strip, and its half width (device pixels)
  @location(2) across: f32,
  @location(3) @interpolate(flat) half_width: f32,
  @location(4) halo_value: f32,
  // Its edge (the picking pass)
  @location(5) @interpolate(flat) edge: u32,
}

fn max_value() -> f32 { return network.style.x; }
fn with_costs() -> bool { return network.style.w > 0.5; }

// The value at `f` along an edge (0 at node A, 1 at node B), `ends` its nodes' values and its costs; negative:
// unreached
fn value_at(f: f32, ends: vec4<f32>) -> f32 {
  let ta = ends.x;
  let tb = ends.y;
  let ra = ta >= 0.0 && ta < 1e29;
  let rb = tb >= 0.0 && tb < 1e29;

  if (!with_costs()) {
    return select(-1.0, mix(ta, tb, f), ra && rb);
  }

  // The quickest way here: from A forwards or from B backwards
  var t = 1e30;

  if (ra && ends.z < 1e29) { t = ta + f * ends.z; }
  if (rb && ends.w < 1e29) { t = min(t, tb + (1.0 - f) * ends.w); }
  return select(t, -1.0, t >= 1e29);
}

// Faded out over the last share of the maximum (`style.z`), for a value reached
fn fade(v: f32) -> f32 {
  let m = max_value();

  return select(1.0, 1.0 - smoothstep(m * (1.0 - network.style.z), m, v), network.style.z > 0.0);
}

fn ramp_rgb(t: f32) -> vec3<f32> {
  return textureSampleLevel(ramp, ramp_sampler, vec2<f32>((clamp(t, 0.0, 1.0) * 255.0 + 0.5) / 256.0, 0.5), 0.0).rgb;
}

// Clip position of the point at `t` along the piece, standing on the ground in relief
fn piece_clip(p: Piece, t: f32) -> vec4<f32> {
  let offset = mix(p.piece.xy, p.piece.zw, t);
  let merc = anchor.origin + offset;
  var c = view.matrix * vec4<f32>(project_up(plane_of(offset), merc, altitude(merc)), 1.0);

  c.z -= depth_bias();

  return c;
}

// A piece farther from the eye than this many times its length does not reach behind it, whatever the relief under it:
// its ends are not looked at
const EYE_REACH: f32 = 8.0;

@vertex
fn vertex(p: Piece) -> NetworkOut {
  var out: NetworkOut;

  out.position = HIDDEN;
  let halo = network.draw.z > 0.5;
  let nodes = textureLoad(edge_nodes, table_texel(p.edge), 0).xy;
  let costs = select(vec2<f32>(0.0), textureLoad(edge_costs, table_texel(p.edge), 0).xy, with_costs());

  // An edge closed both ways is not drawn
  if (with_costs() && costs.x >= 1e29 && costs.y >= 1e29) {
    return out;
  }

  let ends = vec4<f32>(
    textureLoad(node_values, table_texel(nodes.x), 0).r,
    textureLoad(node_values, table_texel(nodes.y), 0).r,
    costs,
  );
  // The halo of an edge reached at neither end within the maximum draws nothing: out of the clip space, it costs no
  // pixel (a million wide quads zoomed out would saturate the graphics card)
  let near_a = ends.x >= 0.0 && ends.x <= max_value();
  let near_b = ends.y >= 0.0 && ends.y <= max_value();

  if (halo && !near_a && !near_b) {
    return out;
  }

  let width = network.draw.x * textureLoad(edge_scales, table_texel(p.edge), 0).r;
  let segments = u32(network.draw.w);
  let k = p.index >> 1u;
  let side = f32(p.index & 1u) * 2.0 - 1.0;
  let step = 1.0 / f32(segments);
  let t = f32(k) * step;
  let cap = select(select(0.0, 1.0, k == segments), -1.0, k == 0u);
  let half_width = width * 0.5 + 1.0;
  // Along the piece, or along its part in front of the eye when it passes under the camera (`eye_span`)
  var at = t;
  var part = step;
  var c = piece_clip(p, t);

  if (c.w < EYE_REACH * length(p.piece.zw - p.piece.xy) * view.up.w) {
    let w0 = piece_clip(p, 0.0).w;
    let w1 = piece_clip(p, 1.0).w;
    var span = eye_span(w0, w1);

    if (span.y <= span.x) {
      return out;
    }

    if (span.x > 0.0 || span.y < 1.0) {
      span = eye_span_settled(span, w0, w1, piece_clip(p, select(span.y, span.x, span.x > 0.0)).w);
      at = mix(span.x, span.y, t);
      part = (span.y - span.x) * step;
      c = piece_clip(p, at);
    }
  }

  let prev = select(c, piece_clip(p, at - part), k > 0u);
  let next = select(c, piece_clip(p, at + part), k < segments);

  if (c.w <= 0.0 || prev.w <= 0.0 || next.w <= 0.0) {
    return out;
  }

  out.position = strip_position(c, prev, next, vec3<f32>(side, cap, 0.5), half_width);
  out.fraction = mix(p.fractions.x, p.fractions.y, at);
  out.ends = ends;
  out.across = side * half_width;
  out.half_width = half_width;
  out.halo_value = select(0.0, value_at(out.fraction, ends), halo);
  out.edge = p.edge;

  return out;
}

// The lines: each pixel colored by its value through the ramp (contours, faded before the maximum), the unreached
// parts in their color
@fragment
fn fragment(in: NetworkOut) -> @location(0) vec4<f32> {
  let v = value_at(in.fraction, in.ends);
  // Before any branch: the derivatives need every pixel of the quad
  let w = fwidth(v);
  let reached = v >= 0.0 && v <= max_value();
  // The strip is drawn a pixel wider on each side: half covered where the line's own edge is
  let edge = clamp(in.half_width - abs(in.across) - 0.5, 0.0, 1.0);
  var rgb = select(network.unreached.rgb, ramp_rgb(v / max_value()), reached);
  let alpha = select(network.unreached.a, fade(v), reached);
  let contour = network.style.y;

  // A value the same all along crosses no contour
  if (reached && contour > 0.0 && w > 0.0) {
    let d = abs(fract(v / contour + 0.5) - 0.5) * contour;

    rgb *= mix(0.45, 1.0, smoothstep(w * 0.5, w * 1.5, d));
  }

  return vec4<f32>(rgb, alpha * edge * network.draw.y);
}

// The halo drawn wide over the frame (in relief, the hills hiding it): a quadratic falloff from the middle of the
// line, so that overlapping streets add up and fill the blocks
@fragment
fn fragment_halo(in: NetworkOut) -> @location(0) vec4<f32> {
  let v = in.halo_value;

  if (!(v >= 0.0 && v <= max_value())) {
    discard;
  }

  let d = 1.0 - clamp(abs(in.across) / in.half_width, 0.0, 1.0);

  return vec4<f32>(ramp_rgb(v / max_value()), d * d * network.draw.y * fade(v));
}

// The halo as a heat map: the reached lines thin, summed into a target of `HEAT_SCALE` of the canvas (a texel
// 1 / `HEAT_SCALE` device pixels), each its ramp's color times its weight (its coverage, faded before the maximum), and
// the weight; blurred then laid under the lines (`heat.wgsl`)
@fragment
fn fragment_heat(in: NetworkOut) -> @location(0) vec4<f32> {
  let v = in.halo_value;

  if (!(v >= 0.0 && v <= max_value())) {
    discard;
  }

  let w = clamp((in.half_width - abs(in.across)) * HEAT_SCALE, 0.0, 1.0) * fade(v);

  return vec4<f32>(ramp_rgb(v / max_value()) * w, w);
}

// The picking pass: the edge's color over its line
@fragment
fn fragment_pick(in: NetworkOut) -> @location(0) vec4<f32> {
  // The strip is drawn a pixel wider than the line on each side; a line under a pixel wide keeps one, else it would
  // pass between the pixels' centers
  if (abs(in.across) > max(in.half_width - 1.0, 0.5)) {
    discard;
  }

  return pick_color(pick_base() + in.edge);
}
