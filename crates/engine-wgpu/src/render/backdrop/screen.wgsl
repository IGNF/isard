// One triangle covering the screen, and the ray through each of its points: the sky's passes

struct Out {
  @builtin(position) position: vec4<f32>,
  @location(0) ndc: vec2<f32>,
}

@vertex
fn screen(@builtin(vertex_index) i: u32) -> Out {
  // One triangle covering the screen
  let p = vec2<f32>(f32((i << 1u) & 2u), f32(i & 2u)) * 2.0 - 1.0;

  return Out(vec4<f32>(p, 1.0, 1.0), p);
}

// The direction of the ray through a point of the screen, in the local frame
fn ray(inverse: mat4x4<f32>, ndc: vec2<f32>) -> vec3<f32> {
  let near = inverse * vec4<f32>(ndc, -1.0, 1.0);
  let far = inverse * vec4<f32>(ndc, 1.0, 1.0);

  return normalize(far.xyz / far.w - near.xyz / near.w);
}

