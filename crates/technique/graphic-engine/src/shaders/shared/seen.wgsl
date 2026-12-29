// Whether an eye sees a point, told by the depths of the solid scene drawn from it (a viewshed's cube, a projector's
// image): what the two compare the same way (`compare.wgsl`, `projectors.wgsl`). The depth held that way is compared
// with the point's own, brought nearer by a margin: without it a surface would hide itself, the same texel holding one
// depth for all the ground it covers. A wider margin sees through thin walls, a narrower one leaves dark bands on what
// is seen. Its numbers were set by eye, not measured

// Texels of the depths the margin holds on a surface facing the eye: the four compared lie up to a texel and a half
// away from the point
const MARGIN_TEXELS: f32 = 1.5;
// Texels it grows by at most as the surface turns away (the tangent of its angle, some 88 degrees there): past it, the
// ground at the horizon would be seen through the hills before it
const MARGIN_SLOPE: f32 = 24.0;
// The share of the distance it holds besides: the rounding of the depths and of the matrices, which grows with it
const MARGIN_SHARE: f32 = 0.002;
// The part of the range past which what the eye sees fades out, rather than stopping at a hard edge
const RANGE_FADE: f32 = 0.92;

// How much of a point at the depth `reference` is seen: the four `depths` round it (left to right, top to bottom), each
// seeing it when it holds one as far or farther, weighted by how near they are (`f`: where between them), as a linear
// filter would
fn seen_between(depths: vec4<f32>, f: vec2<f32>, reference: f32) -> f32 {
  let s = select(vec4<f32>(0.0), vec4<f32>(1.0), vec4<f32>(reference) <= depths);

  return mix(mix(s.x, s.y, f.x), mix(s.z, s.w, f.x), f.y);
}

// The margin of a point `distance` away on a surface turned to the eye by `facing` (the cosine of its angle: 1 facing
// it), against depths of `side` texels over 90 degrees; half a metre (`metre`: the local frame's units in one) at
// least. A texel covers more of a surface seen at a grazing angle: the margin grows with the slope
fn seen_margin(distance: f32, facing: f32, side: f32, metre: f32) -> f32 {
  let texel = distance * 2.0 / side;
  // 0.02: no division by zero on a surface seen by its edge, the slope capped well before
  let slope = min(sqrt(max(1.0 - facing * facing, 0.0)) / max(facing, 0.02), MARGIN_SLOPE);

  return 0.5 * metre + texel * (MARGIN_TEXELS + slope) + MARGIN_SHARE * distance;
}

// What is left of the eye's sight at `distance` of a `range`: 1, then fading to 0 at its end
fn seen_in_range(distance: f32, range: f32) -> f32 {
  return 1.0 - smoothstep(RANGE_FADE * range, range, distance);
}
