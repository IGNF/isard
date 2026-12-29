// A circle layer (after `view.wgsl`, `overlay.wgsl` and the feature styles): each point an instanced quad, the disc
// worked out per pixel, its edge fading over its blur (MapLibre's `circle-blur`). Facing the screen or lying on the
// ground; in relief standing on the ground, the hills hiding them; on the globe, hidden past its horizon

// Circles in relief are pulled towards the camera by this fraction of their distance
const DEPTH_BIAS: f32 = 0.003;

struct Circles {
  // x: 1 lying on the ground, else facing the screen; z: the layer's blur (a share of the circle with its stroke)
  params: vec4<f32>,
}

@group(3) @binding(0) var<uniform> circles: Circles;

struct Point {
  @builtin(vertex_index) index: u32,
  // Offset from the layer's origin (Mercator) in two parts, feature
  @location(0) point: vec2<f32>,
  @location(1) feature: u32,
  @location(2) point_lo: vec2<f32>,
}

struct CircleOut {
  @builtin(position) position: vec4<f32>,
  @location(0) @interpolate(flat) fill: vec4<f32>,
  @location(1) @interpolate(flat) stroke: vec4<f32>,
  // Radius, outer radius (with the stroke) and the width its edge fades over, device pixels
  @location(2) @interpolate(flat) radii: vec3<f32>,
  @location(3) offset: vec2<f32>,
  // Its feature (the picking pass)
  @location(4) @interpolate(flat) feature: u32,
}

// Its blur, a share of the circle with its stroke: a vector tile's feature's own, else the layer's
fn circle_blur(f: u32) -> f32 {
  if (OF_VECTOR_TILES) { return style_texel(f, 5u).z; }

  return circles.params.z;
}

@vertex
fn vertex(p: Point) -> CircleOut {
  var out: CircleOut;

  out.position = HIDDEN;
  let f = p.feature;
  let radius = feature_size(f, 0u) * pixel_ratio();
  let stroke = max(feature_size(f, 1u), 0.0) * pixel_ratio();
  let outer = radius + stroke;
  let opacity = layer_opacity();

  out.fill = feature_color(f, 0u);
  out.stroke = feature_color(f, 1u);
  out.fill.a *= opacity;
  out.stroke.a *= opacity;

  if (!feature_visible(f) || outer <= 0.0 || opacity <= 0.0) {
    return out;
  }

  // Corner of the quad, one pixel of antialiasing around
  let corner = vec2<f32>(f32(p.index & 1u), f32(p.index >> 1u)) * 2.0 - 1.0;
  let extent = outer + 1.0;
  let merc = anchor.origin + p.point;
  let point = plane_of_parts(p.point, p.point_lo);

  // Past the horizon of the globe, hidden by the body
  if (behind_globe(project_up(point, merc, 0.0))) {
    return out;
  }

  let h = altitude(merc);
  var c: vec4<f32>;

  if (circles.params.x > 0.5) {
    // Pixels at the camera's scale, laid on the ground around the point
    let moved = corner * extent / pixel_ratio();

    c = view.matrix * vec4<f32>(project_up(point + moved, merc + moved / view.up.w, h), 1.0);
  } else {
    c = view.matrix * vec4<f32>(project_up(point, merc, h), 1.0);
    // A vector style's circles as MapLibre's (`circle-pitch-scale: map`): the style's size at the center's distance,
    // smaller further away (`view.eye.w`, the depth at the center's scale); the others the same size everywhere
    let depth = select(c.w, view.eye.w, OF_VECTOR_TILES);

    c = vec4<f32>(c.xy + corner * extent / anchor.viewport * depth, c.zw);
  }

  c.z -= depth_bias();
  out.position = c;
  out.offset = corner * extent;
  out.radii = vec3<f32>(radius, radius + stroke, max(circle_blur(f), 0.0) * (radius + stroke));
  out.feature = f;

  return out;
}

@fragment
fn fragment(in: CircleOut) -> @location(0) vec4<f32> {
  let d = length(in.offset);
  let w = max(fwidth(d), 1e-3);
  // The edge fades over the larger of its blur and a pixel, as MapLibre's, and the fill into the stroke over the same
  // width; each ends half a pixel past its radius, where MapLibre's end at it (isard's own: half covered at the radius)
  let fade = max(in.radii.z, w);
  let outside = smoothstep(in.radii.y + w * 0.5 - fade, in.radii.y + w * 0.5, d);

  if (outside >= 1.0) {
    discard;
  }

  // Fill inside the radius, stroke beyond (none if the stroke is thin to nothing)
  let stroked = select(
    0.0,
    smoothstep(in.radii.x + w * 0.5 - fade, in.radii.x + w * 0.5, d),
    in.radii.y > in.radii.x,
  );
  // Mixed premultiplied, as MapLibre's: a transparent fill gives the stroke none of its color
  let c = mix(vec4<f32>(in.fill.rgb * in.fill.a, in.fill.a), vec4<f32>(in.stroke.rgb * in.stroke.a, in.stroke.a), stroked);

  return vec4<f32>(c.rgb / max(c.a, 1e-4), c.a * (1.0 - outside));
}

// The picking pass: the feature's color over its disc
@fragment
fn fragment_pick(in: CircleOut) -> @location(0) vec4<f32> {
  // As large as the frame draws it: a pick at a point answers what is drawn there (`features/lines.wgsl`)
  if (length(in.offset) > in.radii.y) {
    discard;
  }

  return pick_color(pick_base() + in.feature);
}
