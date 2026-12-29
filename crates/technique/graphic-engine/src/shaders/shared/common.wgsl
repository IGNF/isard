// What several of the engine's own modules share, put before them (`COMMON`); not in `VIEW`, which an application's
// WGSL follows: these names stay the application's

// The corner `i` (0 to 2) of the one triangle covering the screen, in clip space: the screen is -1 to 1, the triangle
// past it
fn fullscreen(i: u32) -> vec2<f32> {
  return vec2<f32>(f32((i << 1u) & 2u), f32(i & 2u)) * 2.0 - 1.0;
}

// A number from 0 to 1 at a point, the same at the same point (a hash without sines: the same on every GPU)
fn hash(q: vec3<f32>) -> f32 {
  var p = fract(q * vec3<f32>(0.1031, 0.1030, 0.0973));

  p += dot(p, p.yxz + 33.33);

  return fract((p.x + p.y) * p.z);
}

// The point of the local frame at `ndc` and the clip depth `z` (-1 to 1) of a view whose clip space `inverse` takes
// back
fn unprojected(inverse: mat4x4<f32>, ndc: vec2<f32>, z: f32) -> vec3<f32> {
  let p = inverse * vec4<f32>(ndc, z, 1.0);

  return p.xyz / p.w;
}
