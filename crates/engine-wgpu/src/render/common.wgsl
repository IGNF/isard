// What several pipelines' shaders share, put before them (`view::COMMON`; in `view::WGSL` too)

// The corner `i` (0 to 2) of the one triangle covering the screen, in clip space: the screen is -1 to 1, the triangle
// past it
fn fullscreen(i: u32) -> vec2<f32> {
  return vec2<f32>(f32((i << 1u) & 2u), f32(i & 2u)) * 2.0 - 1.0;
}

// A depth in a color (24 bits, the low byte in red), 1 where nothing was drawn (alpha 0)
fn unpack(packed: vec4<f32>) -> f32 {
  let bytes = vec3<u32>(round(packed.rgb * 255.0));

  return select(1.0, f32(bytes.x | (bytes.y << 8u) | (bytes.z << 16u)) / 16777215.0, packed.a > 0.5);
}

// A number from 0 to 1 at a point, the same at the same point (a hash without sines: the same on every GPU)
fn hash(q: vec3<f32>) -> f32 {
  var p = fract(q * vec3<f32>(0.1031, 0.1030, 0.0973));

  p += dot(p, p.yxz + 33.33);

  return fract((p.x + p.y) * p.z);
}
