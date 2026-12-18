// A filter over the frame (after `screen.wgsl`): a triangle over the screen whose color at each pixel is the one the
// hook `filter_color` gives, blended into the frame as the material's step says (multiplied into it, laid over it).
// The module filling the hook comes before this one and declares at group 0 what it reads.
//
// The hook's signature is fixed:
//
//   fn filter_color(pixel: vec2<i32>) -> vec4<f32>
//
// `pixel` is the frame's pixel (device pixels from the top left). A pixel the filter leaves as it is: `discard`.

@fragment
fn fragment_filter(in: Screen) -> @location(0) vec4<f32> {
  return filter_color(vec2<i32>(in.position.xy));
}
