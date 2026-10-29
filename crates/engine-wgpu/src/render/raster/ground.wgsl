// The ground: up to four raster layers composited over each other in one instanced draw (straight alpha, fading in
// over their stand-ins, saturation, swipe columns), over the relief, then the fog; premultiplied out. After `view.wgsl`

struct Stack {
  opacity: vec4<f32>,
  saturation: vec4<f32>,
  // The columns of the canvas each layer shows in (device pixels, from the left): all of it but a layer of a swipe
  clip: array<vec4<f32>, 2>,
  // Fog of the atmosphere: its color, then the vertical exaggeration (0: flat)
  fog: vec4<f32>,
  // The distances where the fog starts and is full (none if the second is 0), the layers drawn
  range: vec4<f32>,
}

@group(1) @binding(0) var<uniform> stack: Stack;
@group(1) @binding(1) var tiles_sampler: sampler;
@group(1) @binding(2) var tiles0: texture_2d_array<f32>;
@group(1) @binding(3) var tiles1: texture_2d_array<f32>;
@group(1) @binding(4) var tiles2: texture_2d_array<f32>;
@group(1) @binding(5) var tiles3: texture_2d_array<f32>;
@group(1) @binding(6) var heights: texture_2d_array<f32>;

struct Tile {
  @location(0) grid: vec2<f32>,
  @location(1) rect: vec4<f32>,
  @location(2) merc: vec4<f32>,
  // Per layer: uv rect of the tile, uv rect of its stand-in, (slot of the tile, slot of the stand-in, fade)
  @location(3) uv0: vec4<f32>,
  @location(4) back0: vec4<f32>,
  @location(5) slot0: vec3<f32>,
  @location(6) uv1: vec4<f32>,
  @location(7) back1: vec4<f32>,
  @location(8) slot1: vec3<f32>,
  @location(9) uv2: vec4<f32>,
  @location(10) back2: vec4<f32>,
  @location(11) slot2: vec3<f32>,
  @location(12) uv3: vec4<f32>,
  @location(13) back3: vec4<f32>,
  @location(14) slot3: vec3<f32>,
  // Heights: offset and scale of this tile in its elevation tile, slot of that tile (< 0: none)
  @location(15) height: vec4<f32>,
}

struct Out {
  // The same depth for every pipeline drawing the ground
  @invariant @builtin(position) position: vec4<f32>,
  @location(0) uv0: vec4<f32>,
  @location(1) uv1: vec4<f32>,
  @location(2) uv2: vec4<f32>,
  @location(3) uv3: vec4<f32>,
  @location(4) @interpolate(flat) slot0: vec3<f32>,
  @location(5) @interpolate(flat) slot1: vec3<f32>,
  @location(6) @interpolate(flat) slot2: vec3<f32>,
  @location(7) @interpolate(flat) slot3: vec3<f32>,
  @location(8) distance: f32,
  // Position on the plane (pixels from the camera center): the ground layers find the Mercator position from it
  @location(9) plane: vec2<f32>,
}

fn uv(g: vec2<f32>, front: vec4<f32>, back: vec4<f32>) -> vec4<f32> {
  return vec4<f32>(mix(front.xy, front.zw, g), mix(back.xy, back.zw, g));
}

// Altitude (metres) at a point of the tile, bilinear between the samples (R32Float cannot be filtered everywhere)
fn height(g: vec2<f32>, h: vec4<f32>) -> f32 {
  let relief = stack.fog.w;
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
  let p = project_up(plane, merc, height(g, tile.height) - skirt * max(0.05 * width, 60.0 * stack.fog.w));

  var out: Out;
  out.position = view.matrix * vec4<f32>(p, 1.0);
  out.uv0 = uv(g, tile.uv0, tile.back0);
  out.uv1 = uv(g, tile.uv1, tile.back1);
  out.uv2 = uv(g, tile.uv2, tile.back2);
  out.uv3 = uv(g, tile.uv3, tile.back3);
  out.slot0 = tile.slot0;
  out.slot1 = tile.slot1;
  out.slot2 = tile.slot2;
  out.slot3 = tile.slot3;
  out.distance = distance(p, view.eye.xyz);
  out.plane = plane;
  return out;
}

// One layer, straight alpha: the tile mixed with its stand-in while it fades in; slot < 0 = none
fn layer(tiles: texture_2d_array<f32>, uv: vec4<f32>, slot: vec3<f32>, k: u32, x: f32) -> vec4<f32> {
  // Sampled whatever the slot (no derivative: one level, sampled at it), then dropped
  let front = textureSampleLevel(tiles, tiles_sampler, uv.xy, i32(max(slot.x, 0.0)), 0.0);
  let back = textureSampleLevel(tiles, tiles_sampler, uv.zw, i32(max(slot.y, 0.0)), 0.0);
  let clip = stack.clip[k / 2u];
  let columns = select(clip.xy, clip.zw, (k & 1u) == 1u);
  var c = select(vec4<f32>(0.0), front, slot.x >= 0.0);
  if (x < columns.x || x > columns.y) {
    return vec4<f32>(0.0);
  }
  if (slot.z < 1.0) {
    c = select(vec4<f32>(c.rgb, c.a * slot.z), mix(back, c, slot.z), slot.y >= 0.0);
  }
  let grey = dot(c.rgb, vec3<f32>(0.299, 0.587, 0.114));
  return vec4<f32>(mix(vec3<f32>(grey), c.rgb, stack.saturation[k]), c.a * stack.opacity[k]);
}

// Over operator, premultiplied result
fn over(acc: vec4<f32>, c: vec4<f32>) -> vec4<f32> {
  return vec4<f32>(c.rgb * c.a + acc.rgb * (1.0 - c.a), c.a + acc.a * (1.0 - c.a));
}

@fragment
fn fragment(in: Out) -> @location(0) vec4<f32> {
  let x = in.position.x;
  let count = u32(stack.range.z);
  var acc = over(vec4<f32>(0.0), layer(tiles0, in.uv0, in.slot0, 0u, x));
  if (count > 1u) {
    acc = over(acc, layer(tiles1, in.uv1, in.slot1, 1u, x));
  }
  if (count > 2u) {
    acc = over(acc, layer(tiles2, in.uv2, in.slot2, 2u, x));
  }
  if (count > 3u) {
    acc = over(acc, layer(tiles3, in.uv3, in.slot3, 3u, x));
  }
  if (stack.range.y > 0.0) {
    acc = vec4<f32>(mix(acc.rgb, stack.fog.rgb * acc.a, smoothstep(stack.range.x, stack.range.y, in.distance)), acc.a);
  }
  return acc;
}
