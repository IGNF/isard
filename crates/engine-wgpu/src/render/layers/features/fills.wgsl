// A fill layer (after `view.wgsl` and the feature styles): the triangles of its polygons, drawn as they are on flat
// ground; over the relief the prisms of a shadow volume, from below the lowest ground to above the highest. Its
// features in colors of their own, each pixel colored by its own feature (`fragment_pixel_feature`), not by whichever
// prism's face meets it first

struct Fill {
  // The camera center (Mercator) in two parts, as the positions
  center_hi: vec2<f32>,
  center_lo: vec2<f32>,
  // Bottom and top of the prisms over the body's whole relief (metres), 1 when drawn as a volume, 1 when held to the
  // ground under each square (`fill_heights`)
  heights: vec4<f32>,
  // Clip space (WebGL's, z from -1 to 1) to the local frame, the canvas (device pixels): a pixel's ground from the
  // relief's depth
  inverse: mat4x4<f32>,
  screen: vec4<f32>,
  // The grid the triangles are sorted by: its north-west corner (Mercator) in two parts (hi in xy, lo in zw), the side
  // of a square, its columns and rows
  grid_min: vec4<f32>,
  grid: vec4<f32>,
}

@group(1) @binding(0) var<uniform> fill: Fill;
// The relief's ground alone from the camera in a color (24 bits, alpha 0 where nothing was drawn: `depth_color`), and
// each pixel's feature over the relief (its number + 1, 0 for none: `fragment_pixel_feature`)
@group(1) @binding(1) var ground_depth: texture_2d<f32>;
@group(1) @binding(2) var pixel_features: texture_2d<u32>;
// Bottom and top of each square's prisms (metres), held to the ground under it
@group(1) @binding(3) var fill_heights: texture_2d<f32>;
// In relief, the triangles of the top cap (4 texels each: its corners' Mercator in two parts as f32 bits, then its
// feature), sorted by square and in the painter's order within one; each square's first triangle and its end
@group(1) @binding(4) var fill_triangles: texture_2d<u32>;
@group(1) @binding(5) var fill_squares: texture_2d<u32>;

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

// The share of a triangle's area a point lies on the inner side of each edge by (barycentric coordinates, of either
// winding); a hair outside counted in, so that no pixel falls between two triangles of a polygon
fn in_triangle(p: vec2<f32>, a: vec2<f32>, b: vec2<f32>, c: vec2<f32>) -> bool {
  let area = (b.x - a.x) * (c.y - a.y) - (b.y - a.y) * (c.x - a.x);

  if (area == 0.0) {
    return false;
  }

  let u = ((b.x - p.x) * (c.y - p.y) - (b.y - p.y) * (c.x - p.x)) / area;
  let v = ((c.x - p.x) * (a.y - p.y) - (c.y - p.y) * (a.x - p.x)) / area;
  let w = 1.0 - u - v;

  return min(u, min(v, w)) >= -1e-4;
}

// A corner of triangle `t` against the camera center (Mercator), part by part
fn triangle_corner(t: u32, k: u32) -> vec2<f32> {
  let v = bitcast<vec4<f32>>(textureLoad(fill_triangles, table_texel(t * 4u + k), 0));

  return (v.xy - fill.center_hi) + (v.zw - fill.center_lo);
}

// A triangle covering the screen, a pass's every pixel
@vertex
fn vertex_screen(@builtin(vertex_index) i: u32) -> @builtin(position) vec4<f32> {
  return vec4<f32>(f32(i & 1u) * 4.0 - 1.0, f32(i >> 1u) * 4.0 - 1.0, 0.0, 1.0);
}

// Each pixel's feature over the relief: its ground point (from the relief's depth) found in its square of the grid,
// then tested against that square's triangles from the last drawn back, the first holding it kept: as on flat ground,
// the last polygon drawn on top, the polygons disjoint or overlapping. A pass over the screen: the relief's height
// costs nothing, each pixel tests the few triangles of its square
@fragment
fn fragment_pixel_feature(@builtin(position) position: vec4<f32>) -> @location(0) u32 {
  let depth = ground_at(vec2<i32>(position.xy));

  if (depth >= 1.0) {
    return 0u;
  }

  let uv = position.xy / fill.screen.xy;
  let p = fill.inverse * vec4<f32>(uv.x * 2.0 - 1.0, 1.0 - uv.y * 2.0, depth * 2.0 - 1.0, 1.0);
  let g = ground_offset(p.xyz / p.w, fill.center_hi + fill.center_lo);
  // Its square, from the grid's corner part by part
  let cell = floor(((fill.center_hi - fill.grid_min.xy) + (fill.center_lo - fill.grid_min.zw) + g) / fill.grid.x);

  if (cell.x < 0.0 || cell.y < 0.0 || cell.x >= fill.grid.y || cell.y >= fill.grid.z) {
    return 0u;
  }

  let range = textureLoad(fill_squares, table_texel(u32(cell.y) * u32(fill.grid.y) + u32(cell.x)), 0).xy;

  for (var t = range.y; t > range.x; t--) {
    let n = t - 1u;
    let feature = textureLoad(fill_triangles, table_texel(n * 4u + 3u), 0).x;

    if (feature_visible(feature)
      && in_triangle(g, triangle_corner(n, 0u), triangle_corner(n, 1u), triangle_corner(n, 2u))) {
      return feature + 1u;
    }
  }

  return 0u;
}

// The feature of the pixel (`fragment_pixel_feature`), none: the face's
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
