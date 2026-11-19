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
        let view = crate::view::camera::Camera::new(2.35, 48.85, 16.0).view();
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
