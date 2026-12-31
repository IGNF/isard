// Eye-Dome Lighting, after Potree's shader (`edl.fs`, itself adapted from Christian Boucheny's for CloudCompare):
// the points drawn into targets of their own, laid over the frame, the log of the depth compared with eight neighbours
// at `radius` pixels, a point behind them darkened, one in front of them left as it is; the depth written as the
// points'

struct Edl {
  // The distance (units of the local frame) of a depth d: (x + y d) / (z + w d) (`edl::distance_of_depth`)
  distance: vec4<f32>,
  // The strength, the radius (device pixels)
  params: vec4<f32>,
}

@group(0) @binding(0) var<uniform> edl: Edl;
@group(0) @binding(1) var edl_color: texture_2d<f32>;
// The points' depth packed in 24 bits, alpha 0 where there is none (`points.wgsl`'s `fragment_into_edl`)
@group(0) @binding(2) var edl_depth: texture_2d<f32>;

struct ScreenOut {
  @builtin(position) position: vec4<f32>,
}

@vertex
fn vertex_screen(@builtin(vertex_index) i: u32) -> ScreenOut {
  let p = fullscreen(i);
  var out: ScreenOut;

  out.position = vec4<f32>(p, 0.0, 1.0);

  return out;
}

// What a strength of 1 multiplies the mean of the depths' differences by, as Potree's shader does, so that its
// strengths give the same look here
const EDL_SCALE: f32 = 300.0;

// The depth at a pixel, 1 where there is no point
fn depth_at(p: vec2<i32>) -> f32 {
  return unpack_depth(textureLoad(edl_depth, p, 0));
}

// The log of the distance of a depth; a pixel at least: through parallel rays, points are drawn behind the eye too
fn log_depth(d: f32) -> f32 {
  return log2(max((edl.distance.x + edl.distance.y * d) / (edl.distance.z + edl.distance.w * d), 1.0));
}

struct LaidOut {
  @location(0) color: vec4<f32>,
  @builtin(frag_depth) depth: f32,
}

@fragment
fn fragment_edl(in: ScreenOut) -> LaidOut {
  let p = vec2<i32>(in.position.xy);
  let d = depth_at(p);

  if (d >= 1.0) {
    discard;
  }

  let depth = log_depth(d);
  var sum = 0.0;
  let size = vec2<i32>(textureDimensions(edl_depth)) - 1;

  for (var i = 0; i < 8; i += 1) {
    let a = f32(i) * 0.7853982;
    let q = clamp(p + vec2<i32>(round(vec2<f32>(cos(a), sin(a)) * edl.params.y)), vec2<i32>(0), size);
    let n = depth_at(q);

    // A neighbour without a point counts for nothing
    if (n < 1.0) {
      sum += max(0.0, depth - log_depth(n));
    }
  }

  let shade = exp(-sum / 8.0 * EDL_SCALE * edl.params.x);
  var out: LaidOut;

  out.color = vec4<f32>(textureLoad(edl_color, p, 0).rgb * shade, 1.0);
  out.depth = d;

  return out;
}
