//! The sun's shadows: the solid scene (the relief, buildings, trees and models, 3D Tiles) drawn from the sun into a
//! depth map, an orthographic view along its rays over the ground around the view's center; then once more from the
//! camera into a depth texture. A pass over the screen puts each pixel back in the local frame from that depth (the
//! plane z = 0 where nothing was drawn, without relief) and darkens it where the sun's map holds something nearer the
//! sun: the ground behind a building, and its walls on the shaded side. Multiplied into the frame: the
//! colors and the shading under the shadows stay.
//!
//! Drawn before the labels, which stay as they are. The shadows fade out toward the edge of the sun's map, which
//! follows the camera; what the frame did not select (tiles out of the camera's view) casts no shadow.
//!
//! At night (the sun under the horizon, or as the page says) the same pass tints the whole frame, the sky included,
//! in the blue of the night, the shadows fading with the sun's light; then each layer adds its lights to it
//! (`Layer::draw_lights`: lit windows, glowing streets), which the tint does not darken. Without the sun, its map is
//! drawn from straight above: the heights of what stands around each pixel, whose share of the sky (blocked by what
//! rises over it nearby) lights it, so that the streets between the buildings are darker than their roofs.

use super::Engine;
use super::viewshed::UNPROJECT;
use crate::render::gl::{self, DepthTarget, Objects};
use geo::view::camera::View;
use glam::DVec3;
use glow::HasContext;
use wasm_bindgen::prelude::*;

/// Pixels of a side of the sun's depth map
const MAP: i32 = 2048;

/// Radius of the ground the sun's map covers around the view's center, in distances from the camera to the center
const REACH: f64 = 1.6;

/// How far around a pixel the night looks for the sky the buildings hide (metres): a street's width or two
const SKY_METRES: f64 = 25.0;

/// The darkening pass, after `UNPROJECT`
fn fragment() -> String {
    format!("#version 300 es\nprecision highp float;\nconst float MAP = {MAP:?}.0;\n{UNIFORMS}{UNPROJECT}{MAIN}")
}

const UNIFORMS: &str = r"precision highp sampler2D;
precision highp sampler2DShadow;
uniform sampler2D u_depth;
uniform sampler2DShadow u_sun_map;
uniform mat4 u_inverse;
// The local frame to the sun's clip space
uniform mat4 u_light;
// Toward the sun (local frame, unit), and the camera
uniform vec3 u_sun;
uniform vec3 u_eye;
// The center of the shadowed ground (x, y), a texel of the sun's map and the ground's radius (pixels of the local
// frame)
uniform vec4 u_area;
// A texel of the sun's map in depth units, the shadows' opacity
uniform vec2 u_texel_opacity;
// The ground taken as the plane z = 0 where nothing was drawn (no relief)
uniform float u_flat;
// Whether the sun casts shadows; how dark the night is (0 to 1)
uniform bool u_shadows;
uniform float u_night;
// The sun's light on what it reaches (white high up, golden low) and the sky's in the shadows (bluish)
uniform vec3 u_sun_light;
uniform vec3 u_sky_light;
// Without the sun, its map drawn from straight above: how far around a pixel the sky is looked for (local frame)
uniform float u_sky_radius;
";

const MAIN: &str = r"
// The blue the night tints the frame with
const vec3 NIGHT = vec3(0.16, 0.19, 0.33);

// How much darker the streets are than the roofs at night, where buildings hide all the sky they could
const float SKY_DARK = 0.6;

// The surface on this pixel (local frame) and its normal on screen, turned toward the camera; false where nothing was
// drawn (the ground the plane z = 0 without relief)
bool surface(out vec3 p, out vec3 normal) {
  float depth = texture(u_depth, v_ndc * 0.5 + 0.5).r;
  if (depth < 1.0) {
    p = unproject(depth * 2.0 - 1.0);
  } else {
    vec3 a = unproject(-1.0);
    vec3 b = unproject(1.0);
    if (u_flat < 0.5 || a.z <= b.z || a.z * b.z > 0.0) return false;
    p = mix(a, b, a.z / (a.z - b.z));
  }
  normal = normalize(cross(dFdx(p), dFdy(p)));
  if (dot(normal, u_eye - p) < 0.0) normal = -normal;
  return true;
}

// How faded the sun's map is at `p`: 1 inside, 0 at its edge and past it
float inside(vec3 p) {
  return 1.0 - smoothstep(0.75 * u_area.w, u_area.w, length(p.xy - u_area.xy));
}

// The share of the sky hidden from `p` (0 to 1), the sun's map drawn from straight above: in twelve directions round
// it, at two distances, whether something stands over the line rising from it at 30°
float sky_hidden(vec3 p, vec3 normal) {
  vec3 from = p + normal * 1.5 * u_area.z;
  float hidden = 0.0;
  for (int k = 0; k < 12; k++) {
    float a = float(k) * 0.5236 + (k >= 6 ? 0.2618 : 0.0);
    float d = u_sky_radius * (k >= 6 ? 1.0 : 0.5);
    vec4 l = u_light * vec4(from + vec3(cos(a) * d, sin(a) * d, d * 0.577), 1.0);
    vec3 s = l.xyz / l.w * 0.5 + 0.5;
    hidden += 1.0 - texture(u_sun_map, vec3(s.xy, s.z - u_texel_opacity.x));
  }
  return hidden / 12.0 * inside(p);
}

// How much shadow lies on `p`: 0 where the sun reaches it
float shadow(vec3 p, vec3 normal) {
  if (length(p.xy - u_area.xy) > u_area.w) return 0.0;
  // The point tested is moved off its surface by a texel and a half of the sun's map, so that the surface does not
  // shade itself where the sun grazes it (a wall turned away from the sun is in the shade of its own building in the
  // sun's map)
  float facing = max(abs(dot(normal, u_sun)), 0.05);
  vec4 l = u_light * vec4(p + normal * 1.5 * u_area.z, 1.0);
  vec3 s = l.xyz / l.w * 0.5 + 0.5;
  // A margin against the map's own texels: more on surfaces the sun grazes
  float slope = min(sqrt(max(1.0 - facing * facing, 0.0)) / facing, 20.0);
  // Softer far away: the samples spread up to three times as wide past the view's center (a penumbra seen from
  // further), the margin with them
  float spread = 1.0 + 2.0 * smoothstep(0.6, 1.6, length(p - u_eye) / u_area.w);
  float reference = s.z - u_texel_opacity.x * (1.0 + slope) * spread;
  // Nine samples, each compared and filtered by the hardware: soft edges
  float lit = 0.0;
  for (int x = -1; x <= 1; x++) {
    for (int y = -1; y <= 1; y++) {
      lit += texture(u_sun_map, vec3(s.xy + vec2(x, y) * spread / MAP, reference));
    }
  }
  lit /= 9.0;
  return u_texel_opacity.y * (1.0 - lit) * inside(p);
}

void main() {
  vec3 p;
  vec3 normal;
  bool drawn = (u_shadows || u_night > 0.0) && surface(p, normal);
  float shade = u_shadows && drawn ? shadow(p, normal) : 0.0;
  // At night without the sun: the less sky, the darker
  float hidden = !u_shadows && u_night > 0.0 && drawn ? sky_hidden(p, normal) : 0.0;
  // In the sun its light's color, in the shadows the sky's, as dark as the shadows' opacity
  vec3 light = vec3(1.0);
  if (u_shadows && drawn) {
    float opacity = max(u_texel_opacity.y, 1e-3);
    light = mix(u_sun_light, u_sky_light * (1.0 - opacity), shade / opacity);
  }
  color = vec4(mix(vec3(1.0), NIGHT * (1.0 - SKY_DARK * hidden), u_night) * light, 1.0);
}";

/// The sun the page set: toward it in the local frame (x east, y south, z up) if it casts shadows, their opacity, how
/// dark the night is (0 to 1)
#[derive(Clone, Copy, Debug)]
pub(super) struct Sun {
    toward: Option<DVec3>,
    opacity: f32,
    night: f32,
    /// The colors of its light and of the sky's in the shadows (`sun_light`)
    light: [[f32; 3]; 2],
}

gl::uniform_struct! {
    /// Uniforms of the darkening pass
    struct ShadowUniforms {
        depth: "u_depth",
        sun_map: "u_sun_map",
        inverse: "u_inverse",
        light: "u_light",
        sun: "u_sun",
        eye: "u_eye",
        area: "u_area",
        texel_opacity: "u_texel_opacity",
        flat: "u_flat",
        shadows: "u_shadows",
        night: "u_night",
        sky_radius: "u_sky_radius",
        sun_light: "u_sun_light",
        sky_light: "u_sky_light",
    }
}

/// The GPU side: the sun's map, the screen's depth, the darkening pass
pub(super) struct Shadows {
    sun: Sun,
    program: glow::Program,
    uniforms: ShadowUniforms,
    vao: glow::VertexArray,
    map: glow::Texture,
    map_target: glow::Framebuffer,
    screen: DepthTarget,
    /// The frame the screen's depth was last drawn for
    screen_frame: std::cell::Cell<u64>,
}

impl Shadows {
    fn new(gl: &glow::Context, sun: Sun) -> Result<Self, String> {
        let mut objects = Objects::new(gl);
        let program = objects.program(gl::FULL_SCREEN_VERTEX, &fragment())?;
        let vao = objects.vertex_array()?;
        let map = objects.texture()?;
        let map_target = objects.framebuffer()?;

        objects.keep();

        let uniforms = ShadowUniforms::locate(gl, program);

        // SAFETY: storage and attachment of objects just created on the live context
        unsafe {
            gl.bind_texture(glow::TEXTURE_2D, Some(map));
            gl.tex_storage_2d(glow::TEXTURE_2D, 1, glow::DEPTH24_STENCIL8, MAP, MAP);
            gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_MIN_FILTER, glow::LINEAR as i32);
            gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_MAG_FILTER, glow::LINEAR as i32);
            gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_WRAP_S, glow::CLAMP_TO_EDGE as i32);
            gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_WRAP_T, glow::CLAMP_TO_EDGE as i32);
            gl.tex_parameter_i32(
                glow::TEXTURE_2D,
                glow::TEXTURE_COMPARE_MODE,
                glow::COMPARE_REF_TO_TEXTURE as i32,
            );
            gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_COMPARE_FUNC, glow::LEQUAL as i32);
            gl.bind_texture(glow::TEXTURE_2D, None);
            gl.bind_framebuffer(glow::FRAMEBUFFER, Some(map_target));
            gl.framebuffer_texture_2d(
                glow::FRAMEBUFFER,
                glow::DEPTH_STENCIL_ATTACHMENT,
                glow::TEXTURE_2D,
                Some(map),
                0,
            );
            gl.bind_framebuffer(glow::FRAMEBUFFER, None);
        }

        Ok(Self {
            sun,
            program,
            uniforms,
            vao,
            map,
            map_target,
            screen: DepthTarget::default(),
            screen_frame: std::cell::Cell::new(u64::MAX),
        })
    }

    /// The solid scene's depth seen from the camera, if drawn for `frame` (`draw_shadows`)
    pub(super) fn screen_depth(&self, frame: u64) -> Option<glow::Texture> {
        self.screen.texture().filter(|_| self.screen_frame.get() == frame)
    }

    /// How dark the night is, 0 to 1
    pub(super) fn night(&self) -> f32 {
        self.sun.night
    }

    /// Frees the GPU objects of the shadows
    pub(super) fn delete(&mut self, gl: &glow::Context) {
        // SAFETY: objects owned by the shadows, not used afterwards
        unsafe {
            gl.delete_program(self.program);
            gl.delete_vertex_array(self.vao);
            gl.delete_texture(self.map);
            gl.delete_framebuffer(self.map_target);
        }
        self.screen.delete(gl);
    }
}

/// Toward the sun in the local frame (x east, y south, z up) from its azimuth (degrees clockwise from north) and its
/// altitude (degrees above the horizon)
#[must_use]
pub fn toward_sun(azimuth: f64, altitude: f64) -> DVec3 {
    let (a, h) = (azimuth.to_radians(), altitude.to_radians());

    DVec3::new(a.sin() * h.cos(), -a.cos() * h.cos(), h.sin())
}

/// The color of the sun's light at an altitude (degrees above the horizon) and of the sky's light in the shadows,
/// multiplied into the frame: nearly white high up, golden under 15°, orange at the horizon, the shadows bluer as the
/// sun sinks (its light crossing more air, the sky's blue left to the shade)
#[must_use]
pub fn sun_light(altitude: f64) -> [[f32; 3]; 2] {
    // Stops of altitude and the sun's color there, then the shadows'
    const STOPS: [(f64, [f32; 3], [f32; 3]); 4] = [
        (0.0, [1.0, 0.76, 0.56], [0.76, 0.8, 1.0]),
        (5.0, [1.0, 0.84, 0.68], [0.8, 0.84, 1.0]),
        (15.0, [1.0, 0.93, 0.84], [0.86, 0.9, 1.0]),
        (40.0, [1.0, 0.99, 0.97], [0.92, 0.94, 1.0]),
    ];
    let h = if altitude.is_finite() { altitude } else { 90.0 };
    let i = STOPS.iter().position(|s| s.0 >= h).unwrap_or(STOPS.len());

    if i == 0 {
        return [STOPS[0].1, STOPS[0].2];
    }
    if i == STOPS.len() {
        return [STOPS[i - 1].1, STOPS[i - 1].2];
    }

    let ((h0, sun0, sky0), (h1, sun1, sky1)) = (STOPS[i - 1], STOPS[i]);
    let t = ((h - h0) / (h1 - h0)) as f32;
    let mix = |a: [f32; 3], b: [f32; 3]| std::array::from_fn(|k| a[k] + (b[k] - a[k]) * t);

    [mix(sun0, sun1), mix(sky0, sky1)]
}

/// The sun's view: an orthographic box along its rays over the disc of `radius` around `center` (local frame),
/// reaching `height` above it and as far below; its depth range spans what stands in the disc
#[must_use]
pub fn sun_view(view: &View, toward: DVec3, center: DVec3, radius: f64, height: f64) -> View {
    let toward = toward.normalize();
    // Far enough up the rays that the tallest things in the disc are in front of the sun
    let distance = radius + height * 2.0;
    let eye = center + toward * distance;
    let up = if toward.z.abs() > 0.9 { DVec3::Y } else { DVec3::Z };
    let projection = glam::dcamera::rh::proj::opengl::orthographic(
        -radius,
        radius,
        -radius,
        radius,
        0.0,
        distance + radius + height * 2.0,
    );
    let mut sun = view.clone();

    sun.view_proj = projection * glam::dcamera::rh::view::look_to_mat4(eye, -toward, up);
    sun.inverse = sun.view_proj.inverse();
    sun.eye = eye;
    sun.near = 0.0;
    sun.far = distance + radius + height * 2.0;

    sun
}

impl Engine {
    /// Darkens the frame drawn so far where the sun does not reach and tints it at night, then adds the layers'
    /// lights at night, if a sun is set (`setSun`)
    pub(super) fn draw_shadows(&mut self, view: &View) {
        let Some(mut shadows) = self.shadows.take() else {
            return;
        };
        let size = (
            (self.camera.width * self.pixel_ratio).round() as i32,
            (self.camera.height * self.pixel_ratio).round() as i32,
        );

        if let Ok((target, depth)) = shadows.screen.at(&self.gl, size) {
            self.draw_shadow_passes(&shadows, view, (target, depth), size);
        }

        let night = shadows.sun.night;

        self.shadows = Some(shadows);
        if night > 0.0 {
            let frame = self.frame_state(view);

            // Each in its columns of the swipe, as the layer itself
            for (id, slot) in &self.layers {
                if let super::Slot::Layer(layer) = slot {
                    self.in_columns(*id, || layer.draw_lights(&frame, night));
                }
            }
            gl::reset_state(&self.gl);
        }
    }

    fn draw_shadow_passes(
        &self,
        shadows: &Shadows,
        view: &View,
        (target, depth): (glow::Framebuffer, glow::Texture),
        size: (i32, i32),
    ) {
        let gl = &self.gl;
        let sun = shadows.sun;
        let center = DVec3::new(0.0, 0.0, view.lift);
        let radius = view.center_distance * REACH;
        // The tallest things around: a tower's 1000 metres
        let height = 1000.0 * view.vertical;
        let toward = sun.toward.unwrap_or(DVec3::Z);
        let sun_view = sun_view(view, toward, center, radius, height);
        let texel = 2.0 * radius / f64::from(MAP) / sun_view.far.max(1e-9);

        // SAFETY: offscreen passes on the live context (when the sun casts shadows, or from straight above at night),
        // then the darkening multiplied into the default framebuffer; the state set back after
        unsafe {
            if sun.toward.is_some() || sun.night > 0.0 {
                gl.bind_framebuffer(glow::FRAMEBUFFER, Some(shadows.map_target));
                gl.viewport(0, 0, MAP, MAP);
                self.draw_solid_depth(&sun_view);
                gl.bind_framebuffer(glow::FRAMEBUFFER, Some(target));
                gl.viewport(0, 0, size.0, size.1);
                self.draw_solid_depth(view);
                shadows.screen_frame.set(self.frame);
            }
            gl.bind_framebuffer(glow::FRAMEBUFFER, None);
            gl.viewport(0, 0, size.0, size.1);

            let ShadowUniforms {
                depth: depth_u,
                sun_map: map_u,
                inverse,
                light,
                sun: toward_u,
                eye,
                area,
                texel_opacity,
                flat,
                shadows: shadows_u,
                night,
                sky_radius,
                sun_light,
                sky_light,
            } = &shadows.uniforms;
            let t = toward.normalize();
            let flat_ground = self.terrain.is_none() && view.globe.factor <= 0.0;

            gl.use_program(Some(shadows.program));
            gl.uniform_1_i32(depth_u.as_ref(), 0);
            gl.uniform_1_i32(map_u.as_ref(), 1);
            gl.uniform_matrix_4_f32_slice(inverse.as_ref(), false, &gl::mat4(&view.inverse));
            gl.uniform_matrix_4_f32_slice(light.as_ref(), false, &gl::mat4(&sun_view.view_proj));
            gl.uniform_3_f32(toward_u.as_ref(), t.x as f32, t.y as f32, t.z as f32);
            gl.uniform_1_i32(shadows_u.as_ref(), i32::from(sun.toward.is_some()));
            gl.uniform_1_f32(night.as_ref(), sun.night);
            gl.uniform_1_f32(sky_radius.as_ref(), (SKY_METRES * view.vertical) as f32);
            gl.uniform_3_f32_slice(sun_light.as_ref(), &sun.light[0]);
            gl.uniform_3_f32_slice(sky_light.as_ref(), &sun.light[1]);
            gl.uniform_3_f32(eye.as_ref(), view.eye.x as f32, view.eye.y as f32, view.eye.z as f32);
            gl.uniform_4_f32(
                area.as_ref(),
                0.0,
                0.0,
                (2.0 * radius / f64::from(MAP)) as f32,
                radius as f32,
            );
            gl.uniform_2_f32(texel_opacity.as_ref(), texel as f32, sun.opacity);
            gl.uniform_1_f32(flat.as_ref(), if flat_ground { 1.0 } else { 0.0 });
            gl.active_texture(glow::TEXTURE0);
            gl.bind_texture(glow::TEXTURE_2D, Some(depth));
            gl.active_texture(glow::TEXTURE1);
            gl.bind_texture(glow::TEXTURE_2D, Some(shadows.map));
            gl.bind_vertex_array(Some(shadows.vao));
            gl.disable(glow::CULL_FACE);
            gl.disable(glow::DEPTH_TEST);
            gl.enable(glow::BLEND);
            gl.blend_func_separate(glow::DST_COLOR, glow::ZERO, glow::ZERO, glow::ONE);
            gl.draw_arrays(glow::TRIANGLES, 0, 3);
            gl.bind_vertex_array(None);
            gl.bind_texture(glow::TEXTURE_2D, None);
            gl.active_texture(glow::TEXTURE0);
            gl.bind_texture(glow::TEXTURE_2D, None);
        }
        gl::reset_state(gl);
    }
}

#[wasm_bindgen]
impl Engine {
    /// The sun casting shadows and the night: its azimuth (degrees clockwise from north) and altitude (degrees above
    /// the horizon), the shadows' opacity (0 to 1; none under the horizon or not a number), how dark the night is (0 to
    /// 1: the frame tinted, the lights of the layers on). Neither shadows nor night: nothing drawn
    ///
    /// # Errors
    ///
    /// Throws (to JavaScript) when a WebGL object cannot be created or the pass fails to compile
    #[wasm_bindgen(js_name = setSun)]
    pub fn set_sun(&mut self, azimuth: f64, altitude: f64, opacity: f32, night: f32) -> Result<(), JsValue> {
        let shadows = azimuth.is_finite() && altitude.is_finite() && altitude > 0.0 && opacity > 0.0;
        let night = if night.is_finite() { night.clamp(0.0, 1.0) } else { 0.0 };

        if !shadows && night <= 0.0 {
            if let Some(mut s) = self.shadows.take() {
                s.delete(&self.gl);
            }
            (self.redraw)();

            return Ok(());
        }

        let sun = Sun {
            toward: shadows.then(|| toward_sun(azimuth, altitude.min(90.0))),
            opacity: opacity.min(1.0),
            night,
            light: sun_light(altitude),
        };

        match &mut self.shadows {
            Some(s) => s.sun = sun,
            None => self.shadows = Some(Shadows::new(&self.gl, sun)?),
        }
        (self.redraw)();

        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_sun_s_light_warms_as_it_sinks_and_the_shadows_turn_blue() {
        let [high, high_sky] = sun_light(60.0);
        let [low, low_sky] = sun_light(3.0);

        // High up nearly white; low, its blue gone first
        assert!(high[2] > 0.9 && low[2] < 0.7 && low[0] > 0.99);
        // The shadows bluer than the sun's light, the more so low down
        assert!(high_sky[2] > high_sky[0] && low_sky[0] < high_sky[0]);
        // Between two stops: between their colors; under the horizon, the horizon's
        let [mid, _] = sun_light(10.0);

        assert!(mid[2] > sun_light(5.0)[0][2] && mid[2] < sun_light(15.0)[0][2]);
        assert_eq!(sun_light(-4.0), sun_light(0.0));
    }

    #[test]
    fn the_sun_is_where_its_azimuth_and_altitude_say() {
        // South, at 30° up: toward +y (south) and up
        let s = toward_sun(180.0, 30.0);

        assert!((s.y - 30f64.to_radians().cos()).abs() < 1e-12 && s.x.abs() < 1e-12);
        assert!((s.z - 0.5).abs() < 1e-12);
        // East, on the horizon
        let e = toward_sun(90.0, 0.0);

        assert!((e - DVec3::X).length() < 1e-12);
    }

    #[test]
    fn the_sun_s_view_holds_the_disc_and_what_stands_on_it() {
        let view = geo::view::camera::Camera::new(2.35, 48.85, 16.0).view();
        let center = DVec3::new(0.0, 0.0, view.lift);
        let sun = sun_view(&view, toward_sun(135.0, 40.0), center, 1000.0, 300.0);
        let inside = |p: DVec3| {
            let c = sun.view_proj * p.extend(1.0);
            let n = c.truncate() / c.w;

            n.abs().max_element() <= 1.0 + 1e-9
        };

        // The disc's edge on the ground and a tower's top in it, inside the box
        assert!(inside(center + DVec3::new(990.0, 0.0, 0.0)));
        assert!(inside(center + DVec3::new(0.0, -990.0, 300.0)));
        assert!(!inside(center + DVec3::new(1500.0, 1500.0, 0.0)));
    }
}
