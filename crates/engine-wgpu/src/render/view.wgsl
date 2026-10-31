// The view of the frame, shared by the pipelines of the ground and the layers (group 0): its matrix, the eye, the
// globe's frame, the body. `project_up`: position in the local frame of a point given on the plane (pixels from the
// center) and in Mercator, blended between the plane and the sphere like `View::position`, `h` metres above the
// ellipsoid (along the vertical of the plane or the normal of the sphere)

struct View {
  matrix: mat4x4<f32>,
  eye: vec4<f32>,
  // The globe's axes at the center; w: the globe factor (1 the sphere, 0 the plane), its radius (pixels), the size
  // of the world (pixels)
  east: vec4<f32>,
  north: vec4<f32>,
  up: vec4<f32>,
  // The body's circumference and radius (metres); the ordinal of the layer drawn in a picking pass (0: the frame); 1
  // for a view other than the camera's (the sun's depth map, a probe's, a viewshed's cube)
  body: vec4<f32>,
}

@group(0) @binding(0) var<uniform> view: View;

// Drawn from a view other than the camera's (`engine::scene`'s sun, `engine::surface`'s probe, a viewshed's cube):
// what works out its matrix in f64 for the camera (3D Tiles) multiplies its own by the view's
fn off_camera() -> bool {
  return view.body.w > 0.5;
}

// Drawn in a picking pass (`engine::pick`)
fn picking() -> bool {
  return view.body.z > 0.0;
}

// The picking pass's color of a feature: its number + 1 (24 bits, little end in red), the layer's ordinal in alpha
fn pick_color(feature: u32) -> vec4<f32> {
  let n = feature + 1u;
  return vec4<f32>(f32(n & 255u), f32((n >> 8u) & 255u), f32((n >> 16u) & 255u), view.body.z) / 255.0;
}

fn latitude(merc: vec2<f32>) -> f32 {
  return atan(sinh(3.1415927 * (1.0 - 2.0 * merc.y)));
}

fn project_up(plane: vec2<f32>, merc: vec2<f32>, h: f32) -> vec3<f32> {
  let lat = latitude(merc);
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

// A scene's depth (`engine::scene`) in a color, 24 bits, alpha 1 where drawn: the WebGL2 fallback cannot read a depth
// texture back
@fragment
fn fragment_depth(@builtin(position) position: vec4<f32>) -> @location(0) vec4<f32> {
  let d = u32(clamp(position.z, 0.0, 1.0) * 16777215.0);
  return vec4<f32>(f32(d & 0xffu), f32((d >> 8u) & 0xffu), f32(d >> 16u), 255.0) / 255.0;
}
