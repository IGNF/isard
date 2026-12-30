// One triangle covering the screen, and the ray through each of its points: the sky's passes

struct Out {
  @builtin(position) position: vec4<f32>,
  @location(0) ndc: vec2<f32>,
}

@vertex
fn screen(@builtin(vertex_index) i: u32) -> Out {
  // One triangle covering the screen
  let p = fullscreen(i);

  return Out(vec4<f32>(p, 1.0, 1.0), p);
}

// The direction of the ray through a point of the screen, in the local frame
fn ray(inverse: mat4x4<f32>, ndc: vec2<f32>) -> vec3<f32> {
  return normalize(unprojected(inverse, ndc, 1.0) - unprojected(inverse, ndc, -1.0));
}

