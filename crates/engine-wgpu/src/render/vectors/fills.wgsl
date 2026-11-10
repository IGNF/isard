// The vector tiles' fills (after `view.wgsl`, `overlay.wgsl` and the feature styles): drawn as they are on flat
// ground, over the relief as the prisms of a shadow volume (their bottom and top the tile's, `anchor.bias.zw`); their
// pattern (`fill-pattern`) from the icon atlas, faded from the whole zoom's to the next's as MapLibre's, over the relief
// read on the ground under the pixel, on the plane and on the globe; their translation along the ground
// (`fill-translate`)

// The fills are not pulled towards the camera
const DEPTH_BIAS: f32 = 0.0;

struct Fill {
  // The camera center (Mercator) in two parts, as the positions
  center_hi: vec2<f32>,
  center_lo: vec2<f32>,
  // The camera center in CSS pixels of the world at the whole zoom under the camera's and at the next (modulo 65536:
  // the patterns anchored to the world, exact around the view)
  pattern: vec4<f32>,
  // The whole zoom, the fraction past it, 1 when drawn as a volume, 1 with the relief's depth (`ground_depth`)
  zoom: vec4<f32>,
  // The translation along the ground (Mercator), the icon atlas's size (0: no pattern)
  translate: vec4<f32>,
  // Clip space (WebGL's, z from -1 to 1) to the local frame, the canvas (device pixels): a pixel's ground from the
  // relief's depth
  inverse: mat4x4<f32>,
  screen: vec4<f32>,
}

@group(3) @binding(0) var<uniform> fill: Fill;
@group(3) @binding(1) var icon_atlas: texture_2d<f32>;
// The relief's ground alone from the camera in a color (24 bits, alpha 0 where nothing was drawn: `fragment_depth`)
@group(3) @binding(2) var ground_depth: texture_2d<f32>;

struct Vertex {
  @location(0) hi: vec2<f32>,
  @location(1) lo: vec2<f32>,
  @location(2) feature: u32,
  @location(3) level: f32,
}

struct FillOut {
  @builtin(position) position: vec4<f32>,
  @location(0) @interpolate(flat) color: vec4<f32>,
  // Its pattern's place in the atlas (texels: x, y, width, height), its image pixels per CSS pixel (0: none) and its
  // average (over the relief, where no ground is under a pixel: past the globe's edge)
  @location(1) @interpolate(flat) pattern: vec4<f32>,
  @location(2) @interpolate(flat) ratio: f32,
  @location(3) @interpolate(flat) average: vec4<f32>,
  // Where the pixel lies in CSS pixels of the world at the two zooms
  @location(4) at: vec4<f32>,
  @location(5) @interpolate(flat) feature: u32,
}

// The pattern's pixel at a place (CSS pixels of the world at a whole zoom), repeated
fn pattern_at(at: vec2<f32>, pattern: vec4<f32>, ratio: f32) -> vec4<f32> {
  let p = at * ratio;
  let texel = p - pattern.zw * floor(p / pattern.zw);

  return textureLoad(icon_atlas, vec2<i32>(pattern.xy + texel), 0);
}

// The average of a pattern (straight alpha)
fn pattern_average(rect: vec4<f32>) -> vec4<f32> {
  var sum = vec4<f32>(0.0);

  for (var k = 0; k < 16; k++) {
    let t = (vec2<f32>(f32(k % 4), f32(k / 4)) + 0.5) / 4.0;

    sum += textureLoad(icon_atlas, vec2<i32>(rect.xy + t * rect.zw), 0);
  }

  sum /= 16.0;

  return vec4<f32>(sum.rgb / max(sum.a, 1e-4), sum.a);
}

// Steps of Newton's method finding the ground under a pixel while the globe blends into the plane
const BLEND_STEPS: i32 = 3;

// Where a point of the local frame (`project_up`: on the ground, at its altitude) lies against the camera center
// (Mercator): on the plane read off directly, on the sphere along its radius, on the blend of the two found by Newton's
// method from the blend of both (the point's Mercator and its altitude, three unknowns for its three coordinates)
fn ground_offset(p: vec3<f32>) -> vec2<f32> {
  let s = view.up.w;

  // A transverse plane: the series' first term undone at the center (northing + i easting over its coefficient), its
  // first order as a conic plane's below
  if (view.plane[1].z > 1.5) {
    let a = view.plane[0].xy;
    let w = vec2<f32>(-p.y, p.x);
    let delta = vec2<f32>(w.x * a.x + w.y * a.y, w.y * a.x - w.x * a.y) / dot(a, a);

    return vec2<f32>(delta.y, -delta.x) / 6.2831853;
  }

  // A conic plane: turned by the meridians' convergence at the center and scaled, as `conic_offset` is there (its
  // first order, within a pixel of a pattern's place across a city)
  if (view.plane[1].z > 0.5) {
    let c0 = view.plane[0];
    let sin_t = sin(c0.z);
    let cos_t = cos(c0.z);

    return vec2<f32>(cos_t * p.x - sin_t * p.y, sin_t * p.x + cos_t * p.y) / (c0.y * 6.2831853 * c0.x);
  }

  let on_plane = p.xy / s;
  let factor = view.east.w;

  if (factor <= 0.0) {
    return on_plane;
  }

  let radius = view.north.w;
  let q = p + vec3<f32>(0.0, 0.0, radius);
  let local = normalize(q);
  let n = local.x * view.east.xyz - local.y * view.north.xyz + local.z * view.up.xyz;
  let lat = asin(clamp(n.z, -1.0, 1.0));
  let center = fill.center_hi + fill.center_lo;
  var on_sphere = vec2<f32>(atan2(n.y, n.x) / 6.2831853 + 0.5, 0.5 - asinh(tan(lat)) / 6.2831853) - center;

  on_sphere.x -= round(on_sphere.x);

  if (factor >= 1.0) {
    return on_sphere;
  }

  // Metres from the local frame's units, on the plane and on the sphere
  let flat_metres = view.body.x * cos(latitude(center + on_plane)) / s;
  var d = mix(on_plane, on_sphere, factor);
  var h = mix(p.z * flat_metres, (length(q) / radius - 1.0) * view.body.y, factor);
  // The derivatives along the plane over a pixel of the world; along the vertical, `project_up`'s own (per metre)
  let e = 1.0 / s;

  for (var k = 0; k < BLEND_STEPS; k++) {
    let at = project_up(d * s, center + d, h);
    let dx = (project_up((d + vec2<f32>(e, 0.0)) * s, center + d + vec2<f32>(e, 0.0), h) - at) / e;
    let dy = (project_up((d + vec2<f32>(0.0, e)) * s, center + d + vec2<f32>(0.0, e), h) - at) / e;
    let lat_d = latitude(center + d);
    let lon_d = (center.x + d.x) * 6.2831853 - 3.1415927;
    let n_d = vec3<f32>(cos(lat_d) * cos(lon_d), cos(lat_d) * sin(lon_d), sin(lat_d));
    let up = vec3<f32>(dot(n_d, view.east.xyz), -dot(n_d, view.north.xyz), dot(n_d, view.up.xyz));
    let dh = mix(vec3<f32>(0.0, 0.0, s / (view.body.x * cos(lat_d))), up * radius / view.body.y, factor);
    let r = p - at;
    let det = dot(dx, cross(dy, dh));

    if (abs(det) < 1e-12) {
      break;
    }

    d += vec2<f32>(dot(r, cross(dy, dh)), dot(dx, cross(r, dh))) / det;
    h += dot(dx, cross(dy, r)) / det;
  }

  return d;
}

@vertex
fn vertex(v: Vertex) -> FillOut {
  var out: FillOut;
  let f = v.feature;

  out.color = feature_color(f, 0u);
  out.feature = f;
  out.color.a *= layer_opacity();

  if (!feature_visible(f)) {
    out.position = HIDDEN;

    return out;
  }

  // The offset from the camera center, part by part: exact even for a polygon as large as the world
  let d = (v.hi - fill.center_hi) + (v.lo - fill.center_lo);
  // Moved along the ground, its pattern with it
  let moved = d + fill.translate.xy;
  let volume = fill.zoom.z > 0.5;

  out.pattern = style_texel(f, 2u);
  out.ratio = select(0.0, style_texel(f, 3u).x, fill.translate.z > 0.0);
  let world = 512.0 * exp2(fill.zoom.x);

  out.at = vec4<f32>(d * world, d * world * 2.0) + fill.pattern;
  out.average = select(vec4<f32>(0.0), pattern_average(out.pattern), out.ratio > 0.0 && volume);
  let merc = v.hi + v.lo + fill.translate.xy;
  let h = select(0.0, mix(anchor.bias.z, anchor.bias.w, v.level), volume);
  var c = view.matrix * vec4<f32>(project_up(moved * view.up.w, merc, h), 1.0);

  // The prisms reach past the far plane: kept on it rather than clipped, so that their far faces still count behind
  // the ground
  if (volume && c.w > 0.0) {
    c.z = min(c.z, c.w * 0.999999);
  }

  out.position = c;

  return out;
}

@fragment
fn fragment(in: FillOut) -> @location(0) vec4<f32> {
  if (in.ratio <= 0.0) {
    return in.color;
  }

  var at = in.at;

  if (fill.zoom.z > 0.5) {
    // The prism's face drawn is not the ground: the ground under the pixel from the relief's depth, else its pattern's
    // average
    let packed = textureLoad(ground_depth, vec2<i32>(in.position.xy), 0);

    if (fill.zoom.w < 0.5 || packed.a < 0.5) {
      return vec4<f32>(in.average.rgb, in.average.a * in.color.a);
    }

    let bytes = vec3<u32>(round(packed.rgb * 255.0));
    let depth = f32(bytes.x | (bytes.y << 8u) | (bytes.z << 16u)) / 16777215.0;
    let uv = in.position.xy / fill.screen.xy;
    let p = fill.inverse * vec4<f32>(uv.x * 2.0 - 1.0, 1.0 - uv.y * 2.0, depth * 2.0 - 1.0, 1.0);
    // Its offset from the camera center (Mercator), before the fill's translation
    let d = ground_offset(p.xyz / p.w) - fill.translate.xy;
    let world = 512.0 * exp2(fill.zoom.x);

    at = vec4<f32>(d * world, d * world * 2.0) + fill.pattern;
  }

  // As MapLibre: the pattern of the whole zoom under the camera's fading into the next's, twice as fine
  let p = mix(pattern_at(at.xy, in.pattern, in.ratio), pattern_at(at.zw, in.pattern, in.ratio), fill.zoom.y);

  return vec4<f32>(p.rgb / max(p.a, 1e-4), p.a * in.color.a);
}

// Into the features' ids the effects read (`Layer::encode_ids`): the feature's number across the layer's tiles (its
// tile's first, `pick_base`), the layer's ordinal
@fragment
fn fragment_ids(in: FillOut) -> @location(0) vec4<f32> {
  return pick_color(pick_base() + in.feature);
}
