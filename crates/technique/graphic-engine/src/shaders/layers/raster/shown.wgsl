// How a raster layer's tile shows, on the ground alone (`compose.wgsl`) or drawn into a composed page
// (`compose_page.wgsl`): straight alpha

// A tile's color `front` fading in (`fade`, 0 to 1) over its stand-in's `back`, or over nothing without one (its slot
// `stand_in` < 0)
fn fading_in(front: vec4<f32>, back: vec4<f32>, fade: f32, stand_in: f32) -> vec4<f32> {
  if (fade >= 1.0) {
    return front;
  }

  return select(vec4<f32>(front.rgb, front.a * fade), mix(back, front, fade), stand_in >= 0.0);
}

// A color at a `saturation`: 1 as it is, 0 its grey. The grey's weights are written again in `caps.wgsl`, `draped.wgsl`
// and `symbols.wgsl`: no file is common to them all, and the nearest, `view.wgsl`, comes before the applications' WGSL
// too, which may well declare a `luminance` of its own
fn saturated(rgb: vec3<f32>, saturation: f32) -> vec3<f32> {
  return mix(vec3<f32>(dot(rgb, vec3<f32>(0.299, 0.587, 0.114))), rgb, saturation);
}
