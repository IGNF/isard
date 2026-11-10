// The ground's colors: up to four raster layers composited over each other (straight alpha, fading in over their
// stand-ins, saturation, swipe columns), then the fog; premultiplied out. After `vertex.wgsl`

@group(1) @binding(1) var tiles_sampler: sampler;
@group(1) @binding(2) var tiles0: texture_2d_array<f32>;
@group(1) @binding(3) var tiles1: texture_2d_array<f32>;
@group(1) @binding(4) var tiles2: texture_2d_array<f32>;
@group(1) @binding(5) var tiles3: texture_2d_array<f32>;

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

  // The ground alone (no raster layer): its depth, no color
  if (count == 0u) {
    return vec4<f32>(0.0);
  }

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
