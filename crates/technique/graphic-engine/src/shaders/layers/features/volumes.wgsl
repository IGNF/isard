// A volume layer (after `view.wgsl`, `overlay.wgsl`, the feature styles and the declaration of `volume_heights`, per
// feature its floor and ceiling and what each is above): the prisms' vertices stood at their floor's or ceiling's
// height over the ground, the sea or the ellipsoid, translucent, shaded by how they face up, the floor's and ceiling's edges
// drawn along the walls

// A floor on the ground is pulled towards the camera by this fraction of its distance (`depth_bias`): the relief under
// it is interpolated between the vertices of its mesh, and would show through it
const DEPTH_BIAS: f32 = 0.002;

struct VolumeIn {
  // Offset from the layer's origin (Mercator) in two parts
  @location(0) hi: vec2<f32>,
  @location(1) lo: vec2<f32>,
  @location(2) feature: u32,
  // 0 on the floor, 1 on the ceiling
  @location(3) level: f32,
  // Metres of the sea level above the ellipsoid there (0 where the relief is not raised by the geoid)
  @location(4) sea: f32,
}

struct VolumeOut {
  @builtin(position) position: vec4<f32>,
  @location(0) @interpolate(flat) color: vec4<f32>,
  // The outline's color and width (device pixels)
  @location(1) @interpolate(flat) outline: vec4<f32>,
  // Position in the local frame: the faces' normals
  @location(2) local: vec3<f32>,
  @location(3) level: f32,
  @location(4) @interpolate(flat) feature: u32,
}

@vertex
fn vertex(v: VolumeIn) -> VolumeOut {
  var out: VolumeOut;

  out.position = HIDDEN;
  let f = v.feature;
  var color = feature_color(f, 0u);

  color.a *= layer_opacity();
  if (!feature_visible(f) || (color.a <= 0.0 && !picking())) {
    return out;
  }

  // Floor, ceiling (metres), what each is above: the ground (0), the sea (1) or the ellipsoid (2)
  let heights = textureLoad(volume_heights, table_texel(f), 0);
  let ceiling = v.level > 0.5;
  let height = select(heights.x, heights.y, ceiling);
  let reference = select(heights.z, heights.w, ceiling);
  let ground = reference < 0.5;
  let merc = anchor.origin + v.hi + v.lo;
  let relief = anchor.page.w;
  let above_ellipsoid = height + select(0.0, v.sea, reference < 1.5);
  let h = select(above_ellipsoid * select(1.0, relief, relief > 0.0), altitude(merc) + height, ground);
  let p = project_up(plane_of_parts(v.hi, v.lo), merc, h);

  out.position = view.matrix * vec4<f32>(p, 1.0);
  if (ground && height <= 0.0) {
    out.position.z -= depth_bias();
  }
  out.color = color;
  out.outline = vec4<f32>(feature_color(f, 1u).rgb, feature_size(f, 0u) * pixel_ratio());
  out.local = p;
  out.level = v.level;
  out.feature = f;

  return out;
}

@fragment
fn fragment(in: VolumeOut) -> @location(0) vec4<f32> {
  // Before any branch: the derivatives need every pixel of the quad
  let normal = cross(dpdx(in.local), dpdy(in.local));
  let across = fwidth(in.level);
  let facing = select(1.0, abs(dot(normalize(normal), vertical_at(in.local))), dot(normal, normal) > 0.0);
  // The caps lit, the walls darker
  var color = vec4<f32>(in.color.rgb * (0.72 + 0.28 * facing), in.color.a);

  // On a wall (its level varies across it), the floor's and ceiling's edges: pixels from either
  if (across > 1e-6 && in.outline.w > 0.0) {
    let pixels = min(in.level, 1.0 - in.level) / across;
    let line = clamp(in.outline.w * 0.5 - pixels + 0.5, 0.0, 1.0);

    // Mixed premultiplied: a transparent volume gives its outline none of its color
    color = mix(vec4<f32>(color.rgb * color.a, color.a), vec4<f32>(in.outline.rgb, 1.0), line);
    color = vec4<f32>(color.rgb / max(color.a, 1e-4), color.a);
  }

  return color;
}

@fragment
fn fragment_pick(in: VolumeOut) -> @location(0) vec4<f32> {
  return pick_color(pick_base() + in.feature);
}
