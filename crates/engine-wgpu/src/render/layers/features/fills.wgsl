// A fill layer (after `view.wgsl` and the feature styles): the triangles of its polygons, drawn as they are on flat
// ground; over the relief the prisms of a shadow volume, from below the lowest ground to above the highest. Its
// features in colors of their own, each pixel colored by its own feature (`fragment_feature`), not by whichever prism's
// face meets it first

struct Fill {
  // The camera center (Mercator) in two parts, as the positions
  center_hi: vec2<f32>,
  center_lo: vec2<f32>,
  // Bottom and top of the prisms over the body's whole relief (metres), 1 when drawn as a volume, 1 when held to the
  // ground under each square (`fill_heights`)
  heights: vec4<f32>,
}

@group(1) @binding(0) var<uniform> fill: Fill;
// The relief's ground alone from the camera in a color (24 bits, alpha 0 where nothing was drawn: `depth_color`), and
// each pixel's feature over the relief (its number + 1, 0 for none: `fragment_feature`)
@group(1) @binding(1) var ground_depth: texture_2d<f32>;
@group(1) @binding(2) var pixel_features: texture_2d<u32>;
// Bottom and top of each square's prisms (metres), held to the ground under it
@group(1) @binding(3) var fill_heights: texture_2d<f32>;

struct Vertex {
  // Position (Mercator) in two parts, feature, level (0 bottom of the prism, 1 top; in relief, 2 × its square + that)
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
  // Its square's prism, held to the ground under it, or the body's whole relief
  let level = u32(round(v.level));
  let range = select(
    fill.heights.xy,
    textureLoad(fill_heights, table_texel(level / 2u), 0).xy,
    fill.heights.w > 0.5,
  );
  let h = select(0.0, mix(range.x, range.y, f32(level % 2u)), volume);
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

// The relief's depth at a pixel, 1 where it has none
fn ground_at(p: vec2<i32>) -> f32 {
  let packed = textureLoad(ground_depth, p, 0);

  if (packed.a < 0.5) {
    return 1.0;
  }

  let bytes = vec3<u32>(round(packed.rgb * 255.0));

  return f32(bytes.x | (bytes.y << 8u) | (bytes.z << 16u)) / 16777215.0;
}

// Each pixel's feature over the relief, from the prisms' faces: the prisms are disjoint, the ray through a pixel
// leaves the one holding its ground point through one of its faces, and a prism wholly behind that point has all its
// faces farther. So the nearest face behind the ground is its feature's (whatever the faces' winding): those in front
// of the ground left out here, the depth test keeping the nearest
@fragment
fn fragment_feature(in: FillOut) -> @location(0) u32 {
  if (in.position.z <= ground_at(vec2<i32>(in.position.xy))) {
    discard;
  }

  return in.feature + 1u;
}

// The feature of the pixel (`fragment_feature`), none: the face's
fn pixel_feature(in: FillOut) -> u32 {
  let n = textureLoad(pixel_features, vec2<i32>(in.position.xy), 0).r;

  return select(in.feature, n - 1u, n > 0u);
}

// The counted ground in its pixel's feature's color
@fragment
fn fragment_varied(in: FillOut) -> @location(0) vec4<f32> {
  var c = feature_color(pixel_feature(in), 0u);

  c.a *= layer_opacity();

  return c;
}

// The counted ground into the features' ids the effects read, its pixel's feature
@fragment
fn fragment_ids_varied(in: FillOut) -> @location(0) vec4<f32> {
  return pick_color(pixel_feature(in));
}
