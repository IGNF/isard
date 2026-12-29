// An eye's picture of an immersive session, drawn off the headset's texture, copied into it over the whole target
@group(0) @binding(1) var eye: texture_2d<f32>;
@group(0) @binding(2) var eye_sampler: sampler;

struct Out {
  @builtin(position) position: vec4<f32>,
  @location(0) uv: vec2<f32>,
}

@vertex
fn vertex(@builtin(vertex_index) i: u32) -> Out {
  let p = fullscreen(i);

  return Out(vec4<f32>(p, 0.0, 1.0), vec2<f32>(0.5 + 0.5 * p.x, 0.5 - 0.5 * p.y));
}

@fragment
fn fragment(in: Out) -> @location(0) vec4<f32> {
  return textureSampleLevel(eye, eye_sampler, in.uv, 0.0);
}

struct Ray {
  @builtin(position) position: vec4<f32>,
  @location(0) color: vec4<f32>,
}

@vertex
fn ray_vertex(@location(0) position: vec4<f32>, @location(1) color: vec4<f32>) -> Ray {
  return Ray(position, color);
}

@fragment
fn ray_fragment(in: Ray) -> @location(0) vec4<f32> {
  return in.color;
}
