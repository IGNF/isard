// The color of a raster draped on a 3D layer at `at` (cells of the layer's page table from its first cell, `first`, at
// `level`; `style`: the opacity and the saturation): its tile's texel found in integers, exact at any level; straight
// alpha, transparent off the table or before any tile. The table, the pool and the sampler are the shader's own
// bindings (`draped::wgsl`)
fn draped_color(at: vec2<f32>, first: vec2<u32>, level: u32, style: vec2<f32>) -> vec4<f32> {
  let cell = vec2<i32>(floor(at));
  let size = vec2<i32>(textureDimensions(DRAPED_PAGE));

  if (any(cell < vec2<i32>(0)) || any(cell >= size)) {
    return vec4<f32>(0.0);
  }

  let entry = textureLoad(DRAPED_PAGE, cell, 0);

  if (entry.b == 0u) {
    return vec4<f32>(0.0);
  }

  // The cell within its tile, `entry.g` levels up: the low bits of its number
  let shift = level - entry.g;
  let within = (first + vec2<u32>(cell)) & vec2<u32>((1u << shift) - 1u);
  let uv = (vec2<f32>(within) + fract(at)) / f32(1u << shift);
  // Half a texel inside the tile: the next one in the pool is another place
  let half_texel = 0.5 / f32(textureDimensions(DRAPED_POOL).x);
  let c = textureSampleLevel(DRAPED_POOL, DRAPED_SAMPLER, clamp(uv, vec2<f32>(half_texel), vec2<f32>(1.0 - half_texel)), i32(entry.r), 0.0);
  let grey = dot(c.rgb, vec3<f32>(0.299, 0.587, 0.114));

  return vec4<f32>(mix(vec3<f32>(grey), c.rgb, style.y), c.a * style.x);
}

// A face near vertical (`n` its normal, up its z): a wall, which a raster draped on the roofs leaves
fn is_wall(n: vec3<f32>) -> bool {
  return abs(n.z) < 0.35;
}
