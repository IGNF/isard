// What several of the engine's own modules share, put before them (`COMMON`); not in `VIEW`, which an application's
// WGSL follows: these names stay the application's

// The corner `i` (0 to 2) of the one triangle covering the screen, in clip space: the screen is -1 to 1, the triangle
// past it
fn fullscreen(i: u32) -> vec2<f32> {
  return vec2<f32>(f32((i << 1u) & 2u), f32(i & 2u)) * 2.0 - 1.0;
}

// A number from 0 to 1 at a point, the same at the same point and on every GPU: the first component of `hash33` of
// Dave Hoskins' "Hash without Sine"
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

// A noise from 0 to 1 of a pixel, even over its neighbours (interleaved gradient noise, Jorge Jimenez, "Next Generation
// Post Processing in Call of Duty: Advanced Warfare", SIGGRAPH 2014)
fn gradient_noise(pixel: vec2<f32>) -> f32 {
  return fract(52.9829189 * fract(dot(pixel, vec2<f32>(0.06711056, 0.00583715))));
}
