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
