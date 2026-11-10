// A circle layer (after `view.wgsl`, `overlay.wgsl` and the feature styles): each point an instanced quad, the disc
// worked out per pixel. Facing the screen or lying on the ground; in relief standing on the ground, the hills hiding
// them; on the globe, hidden past its horizon

// Circles in relief are pulled towards the camera by this fraction of their distance
const DEPTH_BIAS: f32 = 0.003;

struct Circles {
  // 1 lying on the ground, else facing the screen; extra radius (device pixels)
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
  // Radius and outer radius (with the stroke), device pixels
  @location(2) @interpolate(flat) radii: vec2<f32>,
  @location(3) offset: vec2<f32>,
  // Its feature (the picking pass)
  @location(4) @interpolate(flat) feature: u32,
}

// Device pixels a circle is widened by in the picking pass: a small one is easy to hit
const PICK_SLOP: f32 = 8.0;

@vertex
fn vertex(p: Point) -> CircleOut {
  var out: CircleOut;

  out.position = HIDDEN;
  let f = p.feature;
  let radius = feature_size(f, 0u) * pixel_ratio();
  let stroke = max(feature_size(f, 1u), 0.0) * pixel_ratio();
  let outer = radius + stroke + circles.params.y + select(0.0, PICK_SLOP, picking());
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
    let plane = point + corner * extent / pixel_ratio();

    c = view.matrix * vec4<f32>(project_up(plane, merc, h), 1.0);
  } else {
    c = view.matrix * vec4<f32>(project_up(point, merc, h), 1.0);
    c = vec4<f32>(c.xy + corner * extent / anchor.viewport * c.w, c.zw);
  }

  c.z -= depth_bias();
  out.position = c;
  out.offset = corner * extent;
  out.radii = vec2<f32>(radius, radius + stroke);
  out.feature = f;

  return out;
}

@fragment
fn fragment(in: CircleOut) -> @location(0) vec4<f32> {
  let d = length(in.offset);
  let w = max(fwidth(d), 1e-3);
  let outside = smoothstep(in.radii.y - w * 0.5, in.radii.y + w * 0.5, d);

  if (outside >= 1.0) {
    discard;
  }

  // Fill inside the radius, stroke beyond (none if the stroke is thin to nothing)
  let stroked = select(0.0, smoothstep(in.radii.x - w * 0.5, in.radii.x + w * 0.5, d), in.radii.y > in.radii.x);
  let c = mix(in.fill, in.stroke, stroked);

  return vec4<f32>(c.rgb, c.a * (1.0 - outside));
}

// The picking pass: the feature's color over its disc, widened
@fragment
fn fragment_pick(in: CircleOut) -> @location(0) vec4<f32> {
  if (length(in.offset) > in.radii.y + PICK_SLOP) {
    discard;
  }

  return pick_color(pick_base() + in.feature);
}
