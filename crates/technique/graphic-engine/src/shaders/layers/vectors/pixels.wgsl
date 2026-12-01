// The pixels' colors of a vector tiles' fill sublayer over the relief (after `view.wgsl`, `overlay.wgsl` and the
// feature styles), a pass before the frame's: each tile draws the box of its prisms, and each pixel it covers whose
// ground point (`vectors/ground.wgsl`, found once for all the tiles) lies in the tile looks in its square of the tile's
// grid, then tests that square's triangles from the last drawn back: the first holding it gives its feature's color (as on flat ground, the last polygon drawn on top). The
// fill's colors over the relief are then read here, not taken from whichever prism's face meets a pixel first

// The box's depth as it is: tested against the ground's
const DEPTH_BIAS: f32 = 0.0;

struct Pixels {
  // The camera center (Mercator) in two parts, as the positions
  center_hi: vec2<f32>,
  center_lo: vec2<f32>,
  // The grid the tile's triangles are sorted by: its north-west corner (Mercator) in two parts (hi in xy, lo in zw), the
  // side of a square, its columns and rows
  grid_min: vec4<f32>,
  grid: vec4<f32>,
}

@group(3) @binding(0) var<uniform> pixels: Pixels;
// The ground point under each pixel, against the camera center (`vectors/ground.wgsl`)
@group(3) @binding(1) var ground_points: texture_2d<u32>;
// The tile's triangles of the sublayer (4 texels each: its corners' Mercator in two parts as f32 bits, then its
// feature), sorted by square and in the painter's order within one; each square's first triangle and its end
@group(3) @binding(2) var fill_triangles: texture_2d<u32>;
@group(3) @binding(3) var fill_squares: texture_2d<u32>;

// The corners of the box (0 to 3 its bottom, 4 to 7 its top; x east, y south) its 12 triangles join
const BOX = array<u32, 36>(
  0u, 1u, 2u, 0u, 2u, 3u, 4u, 6u, 5u, 4u, 7u, 6u, 0u, 4u, 5u, 0u, 5u, 1u,
  1u, 5u, 6u, 1u, 6u, 2u, 2u, 6u, 7u, 2u, 7u, 3u, 3u, 7u, 4u, 3u, 4u, 0u,
);

// The box of the tile's prisms, from the ground's lowest under it to its highest: it covers every pixel whose ground
// point lies in the tile
@vertex
fn vertex(@builtin(vertex_index) i: u32) -> @builtin(position) vec4<f32> {
  let k = BOX[i];
  let corner = vec2<f32>(f32(((k + 1u) / 2u) % 2u), f32((k / 2u) % 2u)) * pixels.grid.yz * pixels.grid.x;
  // Its offset from the camera center, part by part
  let d = (pixels.grid_min.xy - pixels.center_hi) + (pixels.grid_min.zw - pixels.center_lo) + corner;
  let merc = pixels.grid_min.xy + pixels.grid_min.zw + corner;
  // A margin above and below: the faces at the ground's extremes would meet its depth there, and leave a pixel unmarked
  let pad = 0.05 * (anchor.bias.w - anchor.bias.z) + 20.0;
  let h = select(anchor.bias.z - pad, anchor.bias.w + pad, k >= 4u);
  var c = view.matrix * vec4<f32>(project_up(d * view.up.w, merc, h), 1.0);

  // The box reaches past the far plane: kept on it rather than clipped
  if (c.w > 0.0) {
    c.z = min(c.z, c.w * 0.999999);
  }

  return c;
}

// The faces of a tile's box in front of the ground: they mark the tile's pixels in the stencil, nothing drawn
@fragment
fn fragment_mark() -> @location(0) vec4<f32> {
  return vec4<f32>(0.0);
}

@fragment
fn fragment(@builtin(position) position: vec4<f32>) -> @location(0) vec4<f32> {
  let g = bitcast<vec2<f32>>(textureLoad(ground_points, vec2<i32>(position.xy), 0).xy);
  // Its square, from the grid's corner part by part
  let cell = floor(((pixels.center_hi - pixels.grid_min.xy) + (pixels.center_lo - pixels.grid_min.zw) + g) / pixels.grid.x);

  if (cell.x < 0.0 || cell.y < 0.0 || cell.x >= pixels.grid.y || cell.y >= pixels.grid.z) {
    discard;
  }

  let range = textureLoad(fill_squares, table_texel(u32(cell.y) * u32(pixels.grid.y) + u32(cell.x)), 0).xy;
  // The point against its square's north-west corner, as the triangles' corners are
  let q = g - (((pixels.grid_min.xy - pixels.center_hi) + (pixels.grid_min.zw - pixels.center_lo)) + cell * pixels.grid.x);

  for (var t = range.y; t > range.x; t--) {
    let ab = bitcast<vec4<f32>>(textureLoad(fill_triangles, table_texel((t - 1u) * 2u), 0));
    let c = textureLoad(fill_triangles, table_texel((t - 1u) * 2u + 1u), 0);
    let feature = c.z;

    if (feature_visible(feature) && in_triangle(q, ab.xy, ab.zw, bitcast<vec2<f32>>(c.xy))) {
      var color = feature_color(feature, 0u);

      color.a *= layer_opacity();

      return color;
    }
  }

  discard;

  return vec4<f32>(0.0);
}
