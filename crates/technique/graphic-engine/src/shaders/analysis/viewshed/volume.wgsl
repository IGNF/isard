// The coverage volume over the frame, after the tint, as the hook of a filter over the frame (`filter.wgsl`): alpha
// blended, a haze in space. What some observer sees in the visible color, what one reaches hidden in the hidden color,
// fainter

fn filter_color(pixel: vec2<i32>) -> vec4<f32> {
  let a = textureLoad(accumulation, pixel, 0).ba;
  let seen = a.x;
  let hidden = 0.4 * a.y * (1.0 - seen);
  let alpha = tint.hidden.w * (seen + hidden);

  if (alpha <= 0.0) {
    discard;
  }

  let color = (tint.visible.rgb * seen + tint.hidden.rgb * hidden) / max(seen + hidden, 1e-6);

  return vec4<f32>(color, alpha);
}
