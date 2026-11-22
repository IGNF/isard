// A network's halo as a heat map (`network.wgsl`'s `fragment_heat`): blurred in two passes (across, then down), then
// laid over the frame under the lines

struct Blur {
  // The texel step of the pass: (1, 0) across, (0, 1) down
  step: vec2<i32>,
  // Taps each side, and the gaussian's sigma (texels)
  radius: i32,
  sigma: f32,
  // The laying: the opacity's scale
  k: f32,
  pad0: f32,
  pad1: f32,
  pad2: f32,
}

// Its uniforms at 0, the sampler at 1 (the backend's), the source map at 2 (`Bindings::Heat`)
@group(0) @binding(0) var<uniform> blur: Blur;
@group(0) @binding(1) var heat_sampler: sampler;
@group(0) @binding(2) var source: texture_2d<f32>;

struct ScreenOut {
  @builtin(position) position: vec4<f32>,
  @location(0) uv: vec2<f32>,
}

// One triangle over the whole target
@vertex
fn vertex(@builtin(vertex_index) i: u32) -> ScreenOut {
  let p = fullscreen(i);
  var out: ScreenOut;

  out.position = vec4<f32>(p, 0.0, 1.0);
  out.uv = vec2<f32>(p.x * 0.5 + 0.5, 0.5 - p.y * 0.5);

  return out;
}

// One pass of the separable gaussian, its weights normalized
@fragment
fn fragment_blur(in: ScreenOut) -> @location(0) vec4<f32> {
  let size = vec2<i32>(textureDimensions(source));
  let at = vec2<i32>(in.position.xy);
  var sum = vec4<f32>(0.0);
  var total = 0.0;

  for (var d = -blur.radius; d <= blur.radius; d += 1) {
    let w = exp(-f32(d * d) / (2.0 * blur.sigma * blur.sigma));

    sum += textureLoad(source, clamp(at + blur.step * d, vec2<i32>(0), size - 1), 0) * w;
    total += w;
  }

  return sum / total;
}

// Laid over the frame: the mean color of the lines around, its opacity growing with their weight as blended layers
// do (1 - exp(-k·weight)), premultiplied
@fragment
fn fragment_lay(in: ScreenOut) -> @location(0) vec4<f32> {
  let acc = textureSampleLevel(source, heat_sampler, in.uv, 0.0);
  let a = 1.0 - exp(-blur.k * acc.a);

  return vec4<f32>(acc.rgb / max(acc.a, 1e-6) * a, a);
}
