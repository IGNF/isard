// A fill layer (after `view.wgsl` and the feature styles): the triangles of its polygons, drawn as they are, into the
// frame on flat ground and into the ground's composed pages over the relief (from the page's own view)

struct Fill {
  // The camera center (Mercator) in two parts, as the positions
  center_hi: vec2<f32>,
  center_lo: vec2<f32>,
}

@group(1) @binding(0) var<uniform> fill: Fill;

struct Vertex {
  // Position (Mercator) in two parts, feature
  @location(0) hi: vec2<f32>,
  @location(1) lo: vec2<f32>,
  @location(2) feature: u32,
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

  out.position = view.matrix * vec4<f32>(project_up(d * view.up.w, v.hi + v.lo, 0.0), 1.0);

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
