// The sun's shadows and the night (after `const MAP`): a pass over the screen, each pixel put back in the local frame
// from the camera's depth of the solid scene and darkened where the sun's map holds something nearer the sun; the night
// tints all of it. Multiplied into the frame

struct Shade {
  // The camera's clip space (z from -1 to 1) to the local frame, the local frame to the sun's clip space (z from 0 to
  // 1)
  inverse: mat4x4<f32>,
  light: mat4x4<f32>,
  // Toward the sun (local frame, unit), 1 when it casts shadows
  sun: vec4<f32>,
  // The camera, how dark the night is (0 to 1)
  eye: vec4<f32>,
  // The center of the shadowed ground (x, y), a texel of the sun's map and the ground's radius (local frame)
  area: vec4<f32>,
  // A texel of the sun's map in depth units, the shadows' opacity, 1 when the ground is the plane z = 0 where nothing
  // was drawn (no relief), how far around a pixel the night looks for the sky (local frame)
  params: vec4<f32>,
  // The sun's light on what it reaches (white high up, golden low) and the sky's in the shadows (bluish)
  sun_light: vec4<f32>,
  sky_light: vec4<f32>,
  // The canvas (device pixels)
  size: vec4<f32>,
}

@group(0) @binding(0) var<uniform> shade: Shade;
// The camera's depth of the solid scene in a color (24 bits, alpha 0 where nothing was drawn: `fragment_depth`)
@group(0) @binding(1) var camera_depth: texture_2d<f32>;
@group(0) @binding(2) var nearest: sampler;
@group(0) @binding(3) var sun_map: texture_depth_2d;
@group(0) @binding(4) var compare: sampler_comparison;

// The blue the night tints the frame with
const NIGHT: vec3<f32> = vec3<f32>(0.16, 0.19, 0.33);
// How much darker the streets are than the roofs at night, where buildings hide all the sky they could
const SKY_DARK: f32 = 0.6;

struct Out {
  @builtin(position) position: vec4<f32>,
}

@vertex
fn vertex(@builtin(vertex_index) i: u32) -> Out {
  let p = fullscreen(i);
  var out: Out;

  out.position = vec4<f32>(p, 0.0, 1.0);

  return out;
}

// The local frame's point of a screen point (`ndc`) at the camera's clip depth `z` (-1 to 1)
fn unproject(ndc: vec2<f32>, z: f32) -> vec3<f32> {
  let p = shade.inverse * vec4<f32>(ndc, z, 1.0);

  return p.xyz / p.w;
}

// How faded the sun's map is at `p`: 1 inside, 0 at its edge and past it
fn inside(p: vec3<f32>) -> f32 {
  return 1.0 - smoothstep(0.75 * shade.area.w, shade.area.w, length(p.xy - shade.area.xy));
}

// The sun's map at a point of the local frame (in uniform control flow): whether it is lit (compared and filtered by
// the hardware) at `offset` texels, its depth less `margin`
fn lit(p: vec3<f32>, offset: vec2<f32>, margin: f32) -> f32 {
  let l = shade.light * vec4<f32>(p, 1.0);
  let s = l.xyz / l.w;
  let uv = vec2<f32>(s.x * 0.5 + 0.5, 0.5 - s.y * 0.5) + offset / MAP;

  return textureSampleCompare(sun_map, compare, uv, s.z - margin);
}

// The `k`-th of the twelve directions the sky is looked at in (x, y), and the share of the reach it is looked at from:
// every 60° at half of it, every 60° between those at all of it
fn sky_direction(k: i32) -> vec3<f32> {
  let far = k >= 6;
  let a = f32(k) * 1.0472 + select(0.0, 0.5236, far);

  return vec3<f32>(cos(a), sin(a), select(0.5, 1.0, far));
}

// The share of the sky hidden from `p` (0 to 1), the sun's map drawn from straight above: in twelve directions
// round it (`sky_direction`), whether something stands over the line rising from it at 30°
fn sky_hidden(p: vec3<f32>, normal: vec3<f32>) -> f32 {
  let start = p + normal * 1.5 * shade.area.z;
  var hidden = 0.0;

  for (var k = 0; k < 12; k += 1) {
    let toward = sky_direction(k);
    let d = shade.params.w * toward.z;

    hidden += 1.0 - lit(start + vec3<f32>(toward.xy * d, d * 0.577), vec2<f32>(0.0), shade.params.x);
  }

  return hidden / 12.0 * inside(p);
}

// How much shadow lies on `p`: 0 where the sun reaches it, and past the sun's map (`inside`). Its samples in uniform
// control flow, as `sky_hidden`'s (no branch around them: WGSL takes `textureSampleCompare` in uniform control flow
// only)
fn shadow(p: vec3<f32>, normal: vec3<f32>) -> f32 {
  let facing = max(abs(dot(normal, shade.sun.xyz)), 0.05);
  // The point tested is moved off its surface by a texel and a half of the sun's map, so that the surface does not
  // shade itself where the sun grazes it
  let q = p + normal * 1.5 * shade.area.z;
  // A margin against the map's own texels: more on surfaces the sun grazes
  let slope = min(sqrt(max(1.0 - facing * facing, 0.0)) / facing, 20.0);
  // Softer far away: the samples spread up to three times as wide past the view's center
  let spread = 1.0 + 2.0 * smoothstep(0.6, 1.6, length(p - shade.eye.xyz) / shade.area.w);
  let margin = shade.params.x * (1.0 + slope) * spread;
  // Nine samples: soft edges
  var light = 0.0;

  for (var x = -1; x <= 1; x += 1) {
    for (var y = -1; y <= 1; y += 1) {
      light += lit(q, vec2<f32>(f32(x), f32(y)) * spread, margin);
    }
  }

  return shade.params.y * (1.0 - light / 9.0) * inside(p);
}

@fragment
fn fragment(in: Out) -> @location(0) vec4<f32> {
  // The surface on this pixel (local frame): the camera's depth, else the plane z = 0 without relief; its normal from
  // the screen derivatives, before any branch, turned toward the camera
  let uv = in.position.xy / shade.size.xy;
  let ndc = vec2<f32>(uv.x * 2.0 - 1.0, 1.0 - uv.y * 2.0);
  let packed = textureLoad(camera_depth, vec2<i32>(in.position.xy), 0);
  let depth = unpack_depth(packed);
  let a = unproject(ndc, -1.0);
  let b = unproject(ndc, 1.0);
  let on_plane = shade.params.z > 0.5 && a.z > b.z && a.z * b.z <= 0.0;
  let p = select(mix(a, b, a.z / (a.z - b.z)), unproject(ndc, depth * 2.0 - 1.0), depth < 1.0);
  var normal = normalize(cross(dpdx(p), dpdy(p)));

  normal = select(normal, -normal, dot(normal, shade.eye.xyz - p) < 0.0);
  let drawn = depth < 1.0 || on_plane;
  let shadows = shade.sun.w > 0.5;
  let night = shade.eye.w;

  // Branches on the uniforms alone (their samples stay in uniform control flow): the sun's shadows, else at night
  // the less sky, the darker
  var shaded = 0.0;
  var hidden = 0.0;

  if (shadows) {
    shaded = select(0.0, shadow(p, normal), drawn);
  } else if (night > 0.0) {
    hidden = select(0.0, sky_hidden(p, normal), drawn);
  }

  // In the sun its light's color, in the shadows the sky's, as dark as the shadows' opacity
  var light = vec3<f32>(1.0);

  if (shadows && drawn) {
    let opacity = max(shade.params.y, 1e-3);

    light = mix(shade.sun_light.rgb, shade.sky_light.rgb * (1.0 - opacity), shaded / opacity);
  }

  return vec4<f32>(mix(vec3<f32>(1.0), NIGHT * (1.0 - SKY_DARK * hidden), night) * light, 1.0);
}
