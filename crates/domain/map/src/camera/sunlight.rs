//! The sun as a frame's shadows and night take it: from its azimuth and altitude, the direction toward it in the local
//! frame, the color of its light and of the sky's in the shadows (`sunlight`), and the orthographic view along its rays
//! the shadows' depth map is drawn with (`sun_view`, `shadow_frame`). Where the sun stands at a date is
//! `crate::time::sun`; the drawing is the renderer's (`isard_graphic_engine::renderer::shadows`).

use super::View;
use glam::{DQuat, DVec3};
use isard_graphic_engine::renderer::shadows::{ShadowFrame, Sun};

/// Radius of the ground the sun's map covers around the view's center, in distances from the camera to the center:
/// isard's own
const REACH: f64 = 1.6;
/// The tallest things the sun's map holds (metres): a tower's
const TALLEST_METRES: f64 = 1000.0;

/// The sun at `azimuth` (degrees clockwise from north) and `altitude` (degrees above the horizon), its shadows'
/// `opacity` (0 to 1; none under the horizon or not a number), how dark the `night` is (0 to 1); None: neither shadows
/// nor night, nothing drawn
#[must_use]
pub fn sunlight(azimuth: f64, altitude: f64, opacity: f32, night: f32) -> Option<Sun> {
    let shadows = azimuth.is_finite() && altitude.is_finite() && altitude > 0.0 && opacity > 0.0;
    let night = if night.is_finite() { night.clamp(0.0, 1.0) } else { 0.0 };

    (shadows || night > 0.0).then(|| Sun {
        toward: shadows.then(|| toward_sun(azimuth, altitude.min(90.0))),
        opacity: opacity.min(1.0),
        night,
        light: light_colors(altitude),
    })
}

/// The view of `sun` over the ground around `view`'s center (from straight above without its shadows)
#[must_use]
pub fn sun_view(view: &View, sun: &Sun) -> View {
    let center = DVec3::new(0.0, 0.0, view.lift);
    // `toward` counts from the true north, the local frame from the projection's
    let turn = DQuat::from_rotation_z(-view.convergence(view.center));

    view_along_rays(
        view,
        turn * sun.toward.unwrap_or(DVec3::Z),
        center,
        view.center_distance * REACH,
        TALLEST_METRES * view.vertical,
    )
}

/// What the darkening pass reads of `view` and of the sun's (`sun_view`), over a canvas of `size` (device pixels);
/// `flat`: the ground the plane z = 0 where nothing was drawn
#[must_use]
pub fn shadow_frame<'a>(view: &'a View, sun: &'a View, size: (u32, u32), flat: bool) -> ShadowFrame<'a> {
    ShadowFrame {
        inverse: &view.inverse,
        eye: view.eye,
        vertical: view.vertical,
        sun: &sun.view_proj,
        sun_radius: view.center_distance * REACH,
        sun_depth: sun.far,
        size,
        flat,
    }
}

/// Toward the sun (x east, y south, z up; the true ones) from its azimuth (degrees clockwise from north) and its
/// altitude (degrees above the horizon)
fn toward_sun(azimuth: f64, altitude: f64) -> DVec3 {
    let (a, h) = (azimuth.to_radians(), altitude.to_radians());

    DVec3::new(a.sin() * h.cos(), -a.cos() * h.cos(), h.sin())
}

/// The color of the sun's light at an altitude (degrees above the horizon) and of the sky's light in the shadows,
/// multiplied into the frame: nearly white high up, golden under 15°, orange at the horizon, the shadows bluer as the
/// sun sinks (its light crossing more air, the sky's blue left to the shade). The colors are isard's own, chosen by eye
fn light_colors(altitude: f64) -> [[f32; 3]; 2] {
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

/// A view along the sun's rays: an orthographic box over the disc of `radius` around `center` (local frame), reaching
/// `height` above it and as far below; its depth range spans what stands in the disc
fn view_along_rays(view: &View, toward: DVec3, center: DVec3, radius: f64, height: f64) -> View {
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
    use crate::camera::Camera;

    #[test]
    fn the_sun_s_light_warms_as_it_sinks_and_the_shadows_turn_blue() {
        let [high, high_sky] = light_colors(60.0);
        let [low, low_sky] = light_colors(3.0);

        // High up nearly white; low, its blue gone first
        assert!(high[2] > 0.9 && low[2] < 0.7 && low[0] > 0.99);
        // The shadows bluer than the sun's light, the more so low down
        assert!(high_sky[2] > high_sky[0] && low_sky[0] < high_sky[0]);
        // Between two stops: between their colors; under the horizon, the horizon's
        let [mid, _] = light_colors(10.0);

        assert!(mid[2] > light_colors(5.0)[0][2] && mid[2] < light_colors(15.0)[0][2]);
        assert_eq!(light_colors(-4.0), light_colors(0.0));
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
        let view = Camera::new(2.35, 48.85, 16.0).view();
        let center = DVec3::new(0.0, 0.0, view.lift);
        let sun = view_along_rays(&view, toward_sun(135.0, 40.0), center, 1000.0, 300.0);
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

    #[test]
    fn the_shadows_turn_with_the_true_north_in_a_projected_view() {
        // At 135° E of the polar grid, up on screen is the south; in Brittany, Lambert-93's north is 5° off the true one
        for (code, lon, lat) in [(3413, 135.0, 75.0), (2154, -4.5, 48.4)] {
            let mut camera = Camera::new(lon, lat, 14.0);

            (camera.width, camera.height) = (800.0, 600.0);
            camera.plane = isard_geodesy::projection::Projection::from_epsg(code);

            let view = camera.view();
            let sun = sunlight(180.0, 30.0, 0.5, 0.0).expect("a sun casting shadows");
            let eye = sun_view(&view, &sun).eye;
            // A place to the south, where the sun is
            let south = view.position(isard_geodesy::crs::mercator(lon, lat - 0.01), 0.0);
            let turned = eye.truncate().angle_to(south.truncate()).to_degrees();

            assert!(turned.abs() < 0.5, "{code}: {turned}° off");
        }
    }

    #[test]
    fn no_sun_without_shadows_nor_night() {
        assert!(sunlight(180.0, -5.0, 0.6, 0.0).is_none());
        assert!(sunlight(f64::NAN, f64::NAN, 0.0, f32::NAN).is_none());

        // Under the horizon at night: no direction, the tint alone
        let night = sunlight(180.0, -5.0, 0.6, 2.0);

        assert!(night.is_some_and(|s| s.toward.is_none() && (s.night - 1.0).abs() < f32::EPSILON));
        assert!(sunlight(180.0, 35.0, 0.6, 0.0).is_some_and(|s| s.toward.is_some()));
    }
}
