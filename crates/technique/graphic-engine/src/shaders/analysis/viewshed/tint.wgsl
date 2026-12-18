// The tint over the frame, from the observers' accumulation (`accumulation.wgsl`), as the hook of a filter over the
// frame (`filter.wgsl`): multiplied into the frame, the scene keeping its textures and shading under the colors,
// brightened to their strongest channel so that they color rather than darken

fn bright(c: vec3<f32>) -> vec3<f32> {
  return c / max(max(c.r, c.g), max(c.b, 1e-3));
}

fn filter_color(pixel: vec2<i32>) -> vec4<f32> {
  let a = textureLoad(accumulation, pixel, 0).rg;

  if (a.g <= 0.0) {
    discard;
  }

  let color = mix(bright(tint.hidden.rgb), bright(tint.visible.rgb), clamp(a.r / a.g, 0.0, 1.0));

  return vec4<f32>(mix(vec3<f32>(1.0), color, tint.hidden.w * a.g), 1.0);
}
