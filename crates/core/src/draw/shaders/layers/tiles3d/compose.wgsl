// The splats drawn off the frame (`Material::SplatsAlone`) laid over it (`Material::SplatsCompose`) in the frame's pass: a triangle over the screen, each
// pixel's premultiplied color read where it stands (the same size)

// At binding 1, its group the layer's tables (`Bindings::SplatsCompose`, no uniforms)
@group(0) @binding(1) var splats: texture_2d<f32>;

@vertex
fn vertex(@builtin(vertex_index) i: u32) -> @builtin(position) vec4<f32> {
  let p = fullscreen(i);

  return vec4<f32>(p, 0.0, 1.0);
}

@fragment
fn fragment(@builtin(position) position: vec4<f32>) -> @location(0) vec4<f32> {
  return textureLoad(splats, vec2<i32>(position.xy), 0);
}
