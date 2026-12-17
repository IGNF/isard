// The ground's vertex shader, shared by the raster pass and the ground layers (the same depth for every pipeline
// drawing the ground): the tiles of a draw over the plane, the globe or the relief, each reading one page. After
// `view.wgsl`

struct GroundDraw {
  // Opacity, saturation, then the columns of the canvas it shows in (device pixels, from the left): all of it but a
  // layer of a swipe
  look: vec4<f32>,
  // Fog of the atmosphere: its color, then the vertical exaggeration (0: flat)
  fog: vec4<f32>,
  // The distances where the fog starts and is full (none if the second is 0), 1 when a raster is drawn (0: the ground
  // alone), 1 when its pages are composed (premultiplied)
  range: vec4<f32>,
}

@group(1) @binding(0) var<uniform> ground_draw: GroundDraw;
@group(1) @binding(3) var heights: texture_2d_array<f32>;

struct Tile {
  @location(0) grid: vec2<f32>,
  @location(1) rect: vec4<f32>,
  @location(2) merc: vec4<f32>,
  // Its page: uv rect of the tile, uv rect of its stand-in, (slot of the tile, slot of the stand-in, fade)
  @location(3) front: vec4<f32>,
  @location(4) back: vec4<f32>,
  @location(5) slot: vec3<f32>,
  // Heights: offset and scale of this tile in its elevation tile, slot of that tile (< 0: none)
  @location(6) height: vec4<f32>,
}

struct Out {
  // The same depth for every pipeline drawing the ground
  @invariant @builtin(position) position: vec4<f32>,
  // Its page's uv, then its stand-in's
  @location(0) uv: vec4<f32>,
  @location(1) @interpolate(flat) slot: vec3<f32>,
  @location(2) distance: f32,
  // Position on the plane (pixels from the camera center): the ground layers find the Mercator position from it
  @location(3) plane: vec2<f32>,
}

fn uv(g: vec2<f32>, front: vec4<f32>, back: vec4<f32>) -> vec4<f32> {
  return vec4<f32>(mix(front.xy, front.zw, g), mix(back.xy, back.zw, g));
}

// Altitude (metres) at a point of the tile, bilinear between the samples (R32Float cannot be filtered everywhere)
fn height(g: vec2<f32>, h: vec4<f32>) -> f32 {
  let relief = ground_draw.fog.w;

  if (relief <= 0.0 || h.w < 0.0) {
    return 0.0;
  }

  let p = clamp((h.xy + g * h.z) * 256.0 - 0.5, vec2<f32>(0.0), vec2<f32>(255.0));
  let i = vec2<i32>(floor(p));
  let j = min(i + 1, vec2<i32>(255));
  let f = p - vec2<f32>(i);
  let s = i32(h.w);
  let h00 = textureLoad(heights, vec2<i32>(i.x, i.y), s, 0).r;
  let h10 = textureLoad(heights, vec2<i32>(j.x, i.y), s, 0).r;
  let h01 = textureLoad(heights, vec2<i32>(i.x, j.y), s, 0).r;
  let h11 = textureLoad(heights, vec2<i32>(j.x, j.y), s, 0).r;

  return mix(mix(h00, h10, f.x), mix(h01, h11, f.x), f.y) * relief;
}

@vertex
fn vertex(tile: Tile) -> Out {
  // Skirt vertices come shifted by +2: they hang under the edge, by 5 % of the tile width and 60 metres at least (the
  // steps between two elevation tiles, of two levels maybe, pass 5 % of a small tile on a steep slope: cracks)
  let skirt = select(0.0, 1.0, tile.grid.x > 1.5);
  let g = tile.grid - 2.0 * skirt;
  let merc = mix(tile.merc.xy, tile.merc.zw, g);
  let width = (tile.merc.z - tile.merc.x) * view.body.x * cos(latitude(merc));
  let plane = mix(tile.rect.xy, tile.rect.zw, g);
  let p = project_up(plane, merc, height(g, tile.height) - skirt * max(0.05 * width, 60.0 * ground_draw.fog.w));

  var out: Out;

  out.position = view.matrix * vec4<f32>(p, 1.0);
  out.uv = uv(g, tile.front, tile.back);
  out.slot = tile.slot;
  out.distance = distance(p, view.eye.xyz);
  out.plane = plane;

  return out;
}
