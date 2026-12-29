// The view of the frame, shared by the pipelines of the ground and the layers (group 0): its matrix, the eye, the
// globe's frame, the body. `project_up`: position in the local frame of a point given on the plane (pixels from the
// center) and in Mercator, blended between the plane and the sphere like `View::position`, `h` metres above the
// ellipsoid (along the vertical of the plane or the normal of the sphere)

struct View {
  matrix: mat4x4<f32>,
  // The eye; w: its distance to the center standing at its altitude (the depth, clip w, of what is drawn at the
  // center's scale)
  eye: vec4<f32>,
  // The globe's axes at the center; w: the globe factor (1 the sphere, 0 the plane), its radius (pixels), the size
  // of the world (pixels)
  east: vec4<f32>,
  north: vec4<f32>,
  up: vec4<f32>,
  // The body's circumference and radius (metres); the ordinal of the layer drawn in a picking pass (0: the frame); 1
  // for a view other than the camera's (the sun's depth map, a probe's, a viewshed's cube)
  body: vec4<f32>,
  // The plane of a projected CRS in place of Web Mercator's (`PlaneFrame`). A conic one (Lambert-93…, `ConicFrame`):
  // the cone's constant, ρ at the center (pixels), θ at the center, the ellipsoid's eccentricity; then the
  // eccentricity's term of the center's isometric latitude, pixels per metre, 1. A transverse one (a UTM zone,
  // `TransverseFrame`): its series' first two coefficients (pixels, real and imaginary parts); the eccentricity's term,
  // pixels per metre, 2, the eccentricity; the third and fourth coefficients; the fifth. Zeros on Web Mercator's plane
  plane: array<vec4<f32>, 4>,
  // The clipping volume (`renderer::view::Clip`): its center (w: 0 without one, 1 what is outside it cut, 2 what is
  // inside), its axes across, along and up (unit; w: their half lengths, a cylinder's radius across), the color of the
  // faces its cut opens (w: 1 to fill them), its shape (x: 0 a box, 1 a cylinder, 2 a prism on a polygon; y: the
  // polygon's vertices), the polygon's vertices across and along (local units, two a vec4)
  clip: array<vec4<f32>, 14>,
}

@group(0) @binding(0) var<uniform> view: View;

// Where a vertex goes to be hidden (outside the clip volume)
const HIDDEN: vec4<f32> = vec4<f32>(2.0, 2.0, 2.0, 1.0);

// The pipeline cut by the clipping volume (`Material::clipped`, `Kernel::clipped`): without it, no `discard` is left in
// the shader, which would cost the GPU its hidden surface removal in every frame
override CLIPPED: bool = false;

// A point across and along within the clipping volume's polygon (crossings of a ray along across)
fn in_polygon(q: vec2<f32>) -> bool {
  let n = u32(view.clip[5].y);
  var inside = false;
  var j = n - 1u;

  for (var i = 0u; i < n; i += 1u) {
    let a = select(view.clip[6u + i / 2u].xy, view.clip[6u + i / 2u].zw, i % 2u == 1u);
    let b = select(view.clip[6u + j / 2u].xy, view.clip[6u + j / 2u].zw, j % 2u == 1u);

    if ((a.y > q.y) != (b.y > q.y) && q.x < (b.x - a.x) * (q.y - a.y) / (b.y - a.y) + a.x) {
      inside = !inside;
    }

    j = i;
  }

  return inside;
}

// A point of the local frame cut by the clipping volume: outside it, or inside it
fn clipped(p: vec3<f32>) -> bool {
  let mode = view.clip[0].w;

  if (!CLIPPED || mode < 0.5) {
    return false;
  }

  let d = p - view.clip[0].xyz;
  let q = vec2<f32>(dot(d, view.clip[1].xyz), dot(d, view.clip[2].xyz));
  let shape = view.clip[5].x;
  var inside = abs(dot(d, view.clip[3].xyz)) <= view.clip[3].w;

  if (shape < 0.5) {
    inside = inside && abs(q.x) <= view.clip[1].w && abs(q.y) <= view.clip[2].w;
  } else if (shape < 1.5) {
    inside = inside && dot(q, q) <= view.clip[1].w * view.clip[1].w;
  } else {
    inside = inside && in_polygon(q);
  }

  return inside == (mode > 1.5);
}

// A face seen from behind through the volume's cut: the section of a closed mesh (a wall, a floor), filled with the
// section's color, lit a little by how it faces the eye so that its edges read
fn section(front: bool) -> bool {
  return CLIPPED && !front && view.clip[0].w > 0.5 && view.clip[4].w > 0.5;
}

// `n`: the face's normal (either way), worked out before any branch
fn section_color(n: vec3<f32>, local: vec3<f32>) -> vec4<f32> {
  let facing = abs(dot(n, normalize(view.eye.xyz - local)));

  return vec4<f32>(view.clip[4].rgb * (0.75 + 0.25 * facing), 1.0);
}

// Drawn from a view other than the camera's (the sun's, a probe's, a viewshed's cube):
// what works out its matrix in f64 for the camera (3D Tiles) multiplies its own by the view's
fn off_camera() -> bool {
  return view.body.w > 0.5;
}

// Drawn in a picking pass (`renderer::picking`)
fn picking() -> bool {
  return view.body.z > 0.0;
}

// The picking pass's color of a feature: its number + 1 (24 bits, little end in red), the layer's ordinal in alpha;
// nothing's for a number that does not fit (`PICK_ID_MAX`), which would read as another feature
fn pick_color(feature: u32) -> vec4<f32> {
  if (feature >= 0xffffffu) {
    return vec4<f32>(0.0);
  }

  let n = feature + 1u;

  return vec4<f32>(f32(n & 255u), f32((n >> 8u) & 255u), f32((n >> 16u) & 255u), view.body.z) / 255.0;
}

fn latitude(merc: vec2<f32>) -> f32 {
  return atan(sinh(3.1415927 * (1.0 - 2.0 * merc.y)));
}

// e^x − 1, exact for the small x of a point near the center
fn expm1(x: f32) -> f32 {
  if (abs(x) < 1e-2) {
    return x * (1.0 + x * (0.5 + x * (1.0 / 6.0 + x / 24.0)));
  }

  return exp(x) - 1.0;
}

// How much longer a point's radius from the cone's apex is than the center's, a share of the center's: ρ / ρc − 1, from
// its Mercator offset from the center (`d`) and the sine of its latitude (only for the ellipsoid's small term)
fn isard_conic_growth(d: vec2<f32>, sin_lat: f32) -> f32 {
  let e = view.plane[0].w;
  let dpsi = -6.2831853 * d.y - (e * atanh(e * sin_lat) - view.plane[1].x);

  return expm1(-view.plane[0].x * dpsi);
}

// A point's place on a conic projection's plane (pixels from the center, x east, y south), from its Mercator offset
// from the center (`d`, the precise part) and its latitude (only for the ellipsoid's small term): ρ = ρc e^(−n Δψ),
// θ = θc + n Δλ (`conic.rs`), their differences written so that nothing large cancels
fn conic_offset(d: vec2<f32>, lat: f32) -> vec2<f32> {
  let c0 = view.plane[0];
  let n = c0.x;
  let q = isard_conic_growth(d, sin(lat));

  let b = n * 6.2831853 * d.x;
  let theta = c0.z + b;
  let s = 2.0 * sin(0.5 * b);
  let mid = c0.z + 0.5 * b;

  return c0.y * vec2<f32>(q * sin(theta) + s * cos(mid), q * cos(theta) - s * sin(mid));
}

// The product of two complex numbers (real, imaginary)
fn isard_cmul(a: vec2<f32>, b: vec2<f32>) -> vec2<f32> {
  return vec2<f32>(a.x * b.x - a.y * b.y, a.x * b.y + a.y * b.x);
}

// A point's isometric offset to the view's center, Δψ + i Δλ, from its Mercator offset (`d`) and its latitude (only
// for the ellipsoid's small term), as `conic_offset` takes it
fn isard_isometric_offset(d: vec2<f32>, lat: f32) -> vec2<f32> {
  let e = view.plane[1].w;

  return vec2<f32>(-6.2831853 * d.y - (e * atanh(e * sin(lat)) - view.plane[1].x), 6.2831853 * d.x);
}

// A point's place on a transverse projection's plane (pixels from the center, x east, y south): its series in the
// isometric offset δ (`TransverseFrame`), northing + i easting, summed from its highest term (Horner)
fn isard_series_offset(d: vec2<f32>, lat: f32) -> vec2<f32> {
  let delta = isard_isometric_offset(d, lat);

  var w = view.plane[3].xy;

  w = isard_cmul(w, delta) + view.plane[2].zw;
  w = isard_cmul(w, delta) + view.plane[2].xy;
  w = isard_cmul(w, delta) + view.plane[0].zw;
  w = isard_cmul(w, delta) + view.plane[0].xy;
  w = isard_cmul(w, delta);

  return vec2<f32>(w.y, -w.x);
}

// The series' derivative at a point (pixels per unit of δ, northing + i easting): its scale and its turn there
fn isard_series_slope(d: vec2<f32>, lat: f32) -> vec2<f32> {
  let delta = isard_isometric_offset(d, lat);

  var a = 5.0 * view.plane[3].xy;

  a = isard_cmul(a, delta) + 4.0 * view.plane[2].zw;
  a = isard_cmul(a, delta) + 3.0 * view.plane[2].xy;
  a = isard_cmul(a, delta) + 2.0 * view.plane[0].zw;

  return isard_cmul(a, delta) + view.plane[0].xy;
}

// The same as the origin of `isard_map::camera::View::enu_matrix`, worked out here a vertex: a change goes to both
fn project_up(plane: vec2<f32>, merc: vec2<f32>, h: f32) -> vec3<f32> {
  let lat = latitude(merc);

  if (view.plane[1].z > 1.5) {
    return vec3<f32>(isard_series_offset(plane / view.up.w, lat), h * view.plane[1].y);
  }

  if (view.plane[1].z > 0.5) {
    return vec3<f32>(conic_offset(plane / view.up.w, lat), h * view.plane[1].y);
  }

  // Pixels per metre on the plane at this latitude (Web Mercator scale), as View::pixels_per_metre
  let flat_ = vec3<f32>(plane, h * view.up.w / (view.body.x * cos(lat)));
  let factor = view.east.w;

  if (factor <= 0.0) {
    return flat_;
  }

  let radius = view.north.w;
  let lon = merc.x * 6.2831853 - 3.1415927;
  let n = vec3<f32>(cos(lat) * cos(lon), cos(lat) * sin(lon), sin(lat));
  let local = vec3<f32>(dot(n, view.east.xyz), -dot(n, view.north.xyz), dot(n, view.up.xyz));
  let sphere = radius * (local + vec3<f32>(0.0, 0.0, -1.0)) + local * (h * radius / view.body.y);

  return mix(flat_, sphere, factor);
}

// The vertical at a point of the local frame: up on the plane, from the sphere's center (0, 0, -radius) on the globe
fn vertical_at(p: vec3<f32>) -> vec3<f32> {
  let factor = view.east.w;

  if (factor <= 0.0) {
    return vec3<f32>(0.0, 0.0, 1.0);
  }

  return normalize(mix(vec3<f32>(0.0, 0.0, 1.0), normalize(p + vec3<f32>(0.0, 0.0, view.north.w)), factor));
}

// The color a solid surface leaves in a scene's depth, drawn at a pixel's `position`
fn depth_color(position: vec4<f32>) -> vec4<f32> {
  return isard_pack_depth(position.z);
}

@fragment
fn fragment_depth(@builtin(position) position: vec4<f32>) -> @location(0) vec4<f32> {
  return depth_color(position);
}

// Steps of Newton's method finding the ground under a pixel while the globe blends into the plane
const BLEND_STEPS: i32 = 3;

// Where a point of the local frame (`project_up`: on the ground, at its altitude) lies against the camera `center`
// (Mercator): on the plane read off directly, on the sphere along its radius, on the blend of the two found by Newton's
// method from the blend of both (the point's Mercator and its altitude, three unknowns for its three coordinates)
fn ground_offset(p: vec3<f32>, center: vec2<f32>) -> vec2<f32> {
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

// Whether `p` lies in the triangle `a`, `b`, `c`, of either winding: none of its barycentric coordinates is negative; a
// hair outside counts as in, so that no pixel falls between two triangles of a polygon
fn in_triangle(p: vec2<f32>, a: vec2<f32>, b: vec2<f32>, c: vec2<f32>) -> bool {
  let area = (b.x - a.x) * (c.y - a.y) - (b.y - a.y) * (c.x - a.x);

  if (area == 0.0) {
    return false;
  }

  let u = ((b.x - p.x) * (c.y - p.y) - (b.y - p.y) * (c.x - p.x)) / area;
  let v = ((c.x - p.x) * (a.y - p.y) - (c.y - p.y) * (a.x - p.x)) / area;
  let w = 1.0 - u - v;

  return min(u, min(v, w)) >= -1e-4;
}
