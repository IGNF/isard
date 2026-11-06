// An image laid on a quad in space (`engine::quads`, after `view.wgsl`): its four corners in the local frame, drawn in
// the frame's pass behind what stands before it; its texture coordinates projective (`uvq`), the image not broken
// along the diagonal of a quad that is not a parallelogram

struct Quad {
  // The corners (local frame) from the image's top left, clockwise; w their `q`
  corners: array<vec4<f32>, 4>,
  // The opacity
  style: vec4<f32>,
}

@group(1) @binding(0) var<uniform> quad: Quad;
@group(1) @binding(1) var image: texture_2d<f32>;
@group(1) @binding(2) var linear: sampler;

struct Out {
  @builtin(position) position: vec4<f32>,
  @location(0) uvq: vec3<f32>,
}

// A strip of two triangles: top left, top right, bottom left, bottom right (the corners 0, 1, 3, 2)
@vertex
fn vertex_quad(@builtin(vertex_index) i: u32) -> Out {
  let uv = vec2<f32>(f32(i & 1u), f32(i >> 1u));
  let corner = quad.corners[i ^ (i >> 1u)];
  var out: Out;

  out.position = view.matrix * vec4<f32>(corner.xyz, 1.0);
  out.uvq = vec3<f32>(uv, 1.0) * corner.w;

  return out;
}

@fragment
fn fragment_quad(in: Out) -> @location(0) vec4<f32> {
  let color = textureSample(image, linear, in.uvq.xy / in.uvq.z);

  return vec4<f32>(color.rgb, color.a * quad.style.x);
}
