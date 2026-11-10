// The tint over the frame, from the observers' accumulation (red: seen by some observer; green: within the reach of
// one): multiplied into the frame, the scene keeping its textures and shading under the colors, brightened to their
// strongest channel so that they color rather than darken

struct Tint {
  visible: vec4<f32>,
  // w: the opacity
  hidden: vec4<f32>,
}

@group(0) @binding(0) var<uniform> tint: Tint;
@group(0) @binding(1) var accumulation: texture_2d<f32>;

fn bright(c: vec3<f32>) -> vec3<f32> {
  return c / max(max(c.r, c.g), max(c.b, 1e-3));
}

@fragment
fn fragment_tint(in: Screen) -> @location(0) vec4<f32> {
  let a = textureLoad(accumulation, vec2<i32>(in.position.xy), 0).rg;

  if (a.g <= 0.0) {
    discard;
  }

  let color = mix(bright(tint.hidden.rgb), bright(tint.visible.rgb), clamp(a.r / a.g, 0.0, 1.0));

  return vec4<f32>(mix(vec3<f32>(1.0), color, tint.hidden.w * a.g), 1.0);
}
