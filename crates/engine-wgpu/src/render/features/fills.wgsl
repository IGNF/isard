// A fill layer (after `view.wgsl` and the feature styles): the triangles of its polygons, drawn as they are on flat
// ground; over the relief the prisms of a shadow volume, from below the lowest ground to above the highest

struct Fill {
  // The camera center (Mercator) in two parts, as the positions
  center_hi: vec2<f32>,
  center_lo: vec2<f32>,
  // Bottom and top of the prisms (metres), 1 when drawn as a volume
  heights: vec4<f32>,
}

@group(1) @binding(0) var<uniform> fill: Fill;

struct Vertex {
  // Position (Mercator) in two parts, feature, level (0 bottom of the prism, 1 top)
  @location(0) hi: vec2<f32>,
  @location(1) lo: vec2<f32>,
  @location(2) feature: u32,
  @location(3) level: f32,
}

struct FillOut {
  @builtin(position) position: vec4<f32>,
  @location(0) @interpolate(flat) color: vec4<f32>,
  @location(1) @interpolate(flat) feature: u32,
}

@vertex
fn vertex(v: Vertex) -> FillOut {
  var out: FillOut;
  let f = v.feature;
  out.color = feature_color(f, 0u);
  out.feature = f;
  out.color.a *= layer_opacity();
  if (!feature_visible(f)) {
    out.position = vec4<f32>(2.0, 2.0, 2.0, 1.0);
    return out;
  }
  // The offset from the camera center, part by part: exact even for a polygon as large as the world
  let d = (v.hi - fill.center_hi) + (v.lo - fill.center_lo);
  let merc = v.hi + v.lo;
  let volume = fill.heights.z > 0.5;
  let h = select(0.0, mix(fill.heights.x, fill.heights.y, v.level), volume);
  var c = view.matrix * vec4<f32>(project_up(d * view.up.w, merc, h), 1.0);
  // The prisms reach past the far plane: kept on it rather than clipped, so that their far faces still count behind
  // the ground
  if (volume && c.w > 0.0) {
    c.z = min(c.z, c.w * 0.999999);
  }
  out.position = c;
  return out;
}

@fragment
fn fragment(in: FillOut) -> @location(0) vec4<f32> {
  return in.color;
}

// Into the features' ids the effects read (`Layer::encode_ids`): the feature's number, the layer's ordinal
@fragment
fn fragment_ids(in: FillOut) -> @location(0) vec4<f32> {
  return pick_color(in.feature);
}
