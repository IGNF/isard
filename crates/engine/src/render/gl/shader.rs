//! GLSL shared by the programs: the full-screen vertex shader, the projection onto the plane or the sphere and its
//! uniforms, and the shaders of the layers built on `common()`

use super::{RAMP_TEXELS, TABLE_WIDTH};
use glow::HasContext;

/// The vertex shader of the passes over the whole screen: one triangle covering it, drawn with 3 vertices and no
/// attribute (an empty vertex array); `v_ndc` the normalized device coordinates of the pixel
pub const FULL_SCREEN_VERTEX: &str = r"#version 300 es
out vec2 v_ndc;
void main() {
  vec2 p = vec2(float((gl_VertexID << 1) & 2), float(gl_VertexID & 2)) * 2.0 - 1.0;
  v_ndc = p;
  gl_Position = vec4(p, 0.0, 1.0);
}";

/// GLSL shared by the layers: position in the local frame of a point given on the plane (pixels relative to the
/// center) and in Mercator, blended between the plane and the sphere like `View::position`; `project_up` lifts it
/// `h` metres above the ellipsoid (along the vertical of the plane or the normal of the sphere)
pub const PROJECT: &str = r"
uniform float u_globe;
uniform float u_radius;
uniform vec3 u_east;
uniform vec3 u_north;
uniform vec3 u_up;
uniform float u_world;
// The body: its circumference and radius (metres)
uniform vec2 u_body;

vec3 project_up(vec2 plane, vec2 merc, float h) {
  float lat = atan(sinh(3.1415927 * (1.0 - 2.0 * merc.y)));
  // Pixels per metre on the plane at this latitude (Web Mercator scale), as View::pixels_per_metre
  vec3 flat_ = vec3(plane, h * u_world / (u_body.x * cos(lat)));
  if (u_globe <= 0.0) return flat_;
  float lon = merc.x * 6.2831853 - 3.1415927;
  vec3 n = vec3(cos(lat) * cos(lon), cos(lat) * sin(lon), sin(lat));
  vec3 local = vec3(dot(n, u_east), -dot(n, u_north), dot(n, u_up));
  vec3 sphere = u_radius * (local + vec3(0.0, 0.0, -1.0)) + local * (h * u_radius / u_body.y);
  return mix(flat_, sphere, u_globe);
}

vec3 project(vec2 plane, vec2 merc) { return project_up(plane, merc, 0.0); }
";

super::uniform_struct! {
    /// Uniforms of `PROJECT`
    pub struct Projection {
        globe: "u_globe",
        radius: "u_radius",
        east: "u_east",
        north: "u_north",
        up: "u_up",
        world: "u_world",
        body: "u_body",
    }
}

impl Projection {
    /// Looks the uniforms up in `program` (one that includes `PROJECT`)
    pub fn new(gl: &glow::Context, program: glow::Program) -> Self {
        Self::locate(gl, program)
    }

    /// Call with the program in use
    pub fn set(&self, gl: &glow::Context, view: &geo::view::camera::View) {
        let Projection {
            globe: factor,
            radius,
            east,
            north,
            up,
            world,
            body,
        } = self;
        let g = &view.globe;

        // SAFETY: uniform uploads on the program in use
        unsafe {
            gl.uniform_1_f32(factor.as_ref(), g.factor as f32);
            gl.uniform_1_f32(radius.as_ref(), g.radius as f32);
            gl.uniform_1_f32(world.as_ref(), view.world_size as f32);
            gl.uniform_2_f32(body.as_ref(), view.body.circumference() as f32, view.body.radius as f32);

            for (location, axis) in [(east, g.east), (north, g.north), (up, g.up)] {
                gl.uniform_3_f32(location.as_ref(), axis.x as f32, axis.y as f32, axis.z as f32);
            }
        }
    }
}

/// GLSL shared by the programs of the layers, generated from the constants above: `table_texel(i)`, the texel of entry
/// `i` of a table; `ramp_uv(t)`, where a ramp holds the color at `t` (0 to 1, clamped); `pick_color(id, layer)`, the
/// color of the picking pass for an id (a feature's number + 1, 24 bits, little end in red) and a layer
#[must_use]
pub fn common() -> String {
    let last = RAMP_TEXELS - 1;

    format!(
        "ivec2 table_texel(highp uint i) {{ return ivec2(int(i & {mask}u), int(i >> {shift}u)); }}
vec2 ramp_uv(float t) {{ return vec2((clamp(t, 0.0, 1.0) * {last}.0 + 0.5) / {RAMP_TEXELS}.0, 0.5); }}
vec4 pick_color(highp uint id, float layer) {{
  return vec4(float(id & 255u), float((id >> 8) & 255u), float((id >> 16) & 255u), layer) / 255.0;
}}
",
        mask = TABLE_WIDTH - 1,
        shift = TABLE_WIDTH.trailing_zeros(),
    )
}

/// A vertex shader of the layers: `common()` then `parts`
#[must_use]
pub fn vertex_shader(parts: &[&str]) -> String {
    shader("#version 300 es\n", parts)
}

/// A fragment shader of the layers: high precision, `common()`, then `parts`
#[must_use]
pub fn fragment_shader(parts: &[&str]) -> String {
    shader("#version 300 es\nprecision highp float;\nprecision highp int;\n", parts)
}

fn shader(head: &str, parts: &[&str]) -> String {
    let mut source = head.to_owned() + &common();

    for part in parts {
        source.push_str(part);
    }

    source
}
