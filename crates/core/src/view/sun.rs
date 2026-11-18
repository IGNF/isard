//! The sun over the local frame: toward it from its azimuth and altitude, the color of its light and of the sky's in
//! the shadows, the orthographic view along its rays the shadows' depth map is drawn with

use crate::view::camera::View;
use glam::DVec3;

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
    // As far again past the center, the lowest things in the disc in front of the far plane
    let far = distance + radius + height * 2.0;
    let eye = center + toward * distance;
    let up = if toward.z.abs() > 0.9 { DVec3::Y } else { DVec3::Z };
    let projection = glam::dcamera::rh::proj::opengl::orthographic(-radius, radius, -radius, radius, 0.0, far);
    let mut sun = view.clone();

    sun.view_proj = projection * glam::dcamera::rh::view::look_to_mat4(eye, -toward, up);
    sun.inverse = sun.view_proj.inverse();
    sun.eye = eye;
    sun.near = 0.0;
    sun.far = far;

    sun
}

#[cfg(test)]
mod tests;
