// The ground point under each pixel (after `view.wgsl`), a pass over the screen before the vector tiles' pixels' colors
// (`vectors/pixels.wgsl`): its offset from the camera center (Mercator), found once for every tile and sublayer, far
// off where no ground is under the pixel; as the bits of its two f32 (an integer target, renderable without any
// optional feature; kept from the WebGL2 era, a float target may be simpler under WebGPU, to measure)

struct Points {
  // The camera center (Mercator) in two parts, as the positions
  center_hi: vec2<f32>,
  center_lo: vec2<f32>,
  // Clip space (WebGL's, z from -1 to 1) to the local frame, the canvas (device pixels)
  inverse: mat4x4<f32>,
  screen: vec4<f32>,
}

@group(1) @binding(0) var<uniform> points: Points;
// The relief's ground alone from the camera in a color (`depth_color`)
@group(1) @binding(1) var ground_depth: texture_2d<f32>;

// Where no ground is under a pixel: no tile holds it
const NO_GROUND: f32 = 1e30;

@vertex
fn vertex(@builtin(vertex_index) i: u32) -> @builtin(position) vec4<f32> {
  return vec4<f32>(f32(i & 1u) * 4.0 - 1.0, f32(i >> 1u) * 4.0 - 1.0, 0.0, 1.0);
}

struct Point {
  @location(0) offset: vec2<u32>,
  // The ground's depth, which the tiles' boxes are tested against (`vectors/pixels.wgsl`)
  @builtin(frag_depth) depth: f32,
}

@fragment
fn fragment(@builtin(position) position: vec4<f32>) -> Point {
  let depth = unpack_depth(textureLoad(ground_depth, vec2<i32>(position.xy), 0));

  if (depth >= 1.0) {
    return Point(bitcast<vec2<u32>>(vec2<f32>(NO_GROUND)), 1.0);
  }

  let uv = position.xy / points.screen.xy;
  let p = points.inverse * vec4<f32>(uv.x * 2.0 - 1.0, 1.0 - uv.y * 2.0, depth * 2.0 - 1.0, 1.0);

  return Point(bitcast<vec2<u32>>(ground_offset(p.xyz / p.w, points.center_hi + points.center_lo)), depth);
}
