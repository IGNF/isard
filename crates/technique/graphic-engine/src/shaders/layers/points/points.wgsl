// A point cloud's points (after `view.wgsl`): each one a quad facing the screen, an instance of its node's vertices
// (`meshes::vertices::points`), colored by its RGB, its class (a palette, which also hides classes), its altitude (a
// ramp) or its intensity (grey), sized in pixels or by the spacing of its level (an adaptive size: the spacing of the
// deepest level drawn all over its node, projected at its distance; Potree finds the level of each point, and draws it
// 1.7 times as large), square or round

struct Node {
  // Model-view-projection of the node's anchor (relative to the camera)
  matrix: mat4x4<f32>,
  // The anchor's frame in the view's local frame (the clipping volume's)
  local: mat4x4<f32>,
  // The vertical at the anchor (ECEF axes), the anchor's altitude (metres, the base of the elevation ramp)
  up: vec4<f32>,
  // The spacing of its points in device pixels at a unit of distance (0: a fixed size); the handle of its first point
  // in the picking pass
  spacing: vec4<f32>,
}

struct Look {
  // Size, largest size (device pixels), what the color comes from (0 RGB, 1 class, 2 altitude, 3 intensity)
  size: vec4<f32>,
  // The range mapped onto the ramp, 1 for discs, half the viewport's width
  range: vec4<f32>,
  // Half the viewport's height
  viewport: vec4<f32>,
}

@group(1) @binding(0) var<uniform> node: Node;
@group(1) @binding(1) var<uniform> look: Look;
// The colors of the 256 classes (alpha 0 hides one), the ramp
@group(1) @binding(2) var palette: texture_2d<f32>;
@group(1) @binding(3) var ramp: texture_2d<f32>;
@group(1) @binding(4) var linear: sampler;

struct Point {
  @builtin(vertex_index) index: u32,
  @builtin(instance_index) instance: u32,
  @location(0) position: vec3<f32>,
  // RGB and the class
  @location(1) color: vec4<f32>,
  // The intensity, and the returns
  @location(2) intensity: vec2<u32>,
}

struct PointOut {
  @builtin(position) position: vec4<f32>,
  @location(0) color: vec3<f32>,
  @location(1) corner: vec2<f32>,
  // Its handle in the picking pass
  @location(2) @interpolate(flat) id: u32,
}

@vertex
fn vertex(p: Point) -> PointOut {
  var out: PointOut;

  out.id = u32(node.spacing.y) + p.instance;
  let kind = u32(p.color.a * 255.0 + 0.5);
  let shade = textureLoad(palette, vec2<i32>(i32(kind), 0), 0);
  let mode = u32(look.size.z);

  // A hidden class, or a point the clipping volume cuts: out of the clip volume
  if (shade.a < 0.5 || clipped((node.local * vec4<f32>(p.position, 1.0)).xyz)) {
    out.position = HIDDEN;

    return out;
  }

  let c = node.matrix * vec4<f32>(p.position, 1.0);
  var rgb = p.color.rgb;
  let span = max(look.range.y - look.range.x, 1e-6);

  if (mode == 1u) {
    rgb = shade.rgb;
  } else if (mode == 2u) {
    // Above the anchor's horizontal plane, then above the ground, which curves away from it (a point's distance to the
    // vertical, squared, over twice the body's radius)
    let above = dot(p.position, node.up.xyz);
    let h = node.up.w + above + (dot(p.position, p.position) - above * above) / (2.0 * view.body.y);
    let t = clamp((h - look.range.x) / span, 0.0, 1.0);

    rgb = textureSampleLevel(ramp, linear, vec2<f32>((t * 255.0 + 0.5) / 256.0, 0.5), 0.0).rgb;
  } else if (mode == 3u) {
    let t = clamp((f32(p.intensity.x) - look.range.x) / span, 0.0, 1.0);

    // Grey, the dark ones lifted (0.7: chosen by eye)
    rgb = vec3<f32>(pow(t, 0.7));
  }

  let size = select(look.size.x, clamp(node.spacing.x / c.w, look.size.x, look.size.y), node.spacing.x > 0.0);

  out.corner = vec2<f32>(f32(p.index & 1u), f32(p.index >> 1u)) * 2.0 - 1.0;
  out.position = c + vec4<f32>(out.corner * size * 0.5 / vec2<f32>(look.range.w, look.viewport.x) * c.w, 0.0, 0.0);
  out.color = rgb;

  return out;
}

@fragment
fn fragment(in: PointOut) -> @location(0) vec4<f32> {
  if (look.range.z > 0.5 && dot(in.corner, in.corner) > 1.0) {
    discard;
  }

  return vec4<f32>(in.color, 1.0);
}

// The picking pass: the point's handle, numbered after the nodes before
@fragment
fn fragment_pick(in: PointOut) -> @location(0) vec4<f32> {
  if (look.range.z > 0.5 && dot(in.corner, in.corner) > 1.0) {
    discard;
  }

  return pick_color(in.id);
}

// Into the EDL's targets: the color, and the depth packed in 24 bits (`edl.wgsl` reads it)
struct IntoEdl {
  @location(0) color: vec4<f32>,
  @location(1) depth: vec4<f32>,
}

@fragment
fn fragment_into_edl(in: PointOut) -> IntoEdl {
  if (look.range.z > 0.5 && dot(in.corner, in.corner) > 1.0) {
    discard;
  }

  var out: IntoEdl;

  out.color = vec4<f32>(in.color, 1.0);
  out.depth = isard_pack_depth(in.position.z);

  return out;
}
