use super::*;

#[test]
fn numbers_and_their_defaults() {
    let p = Projector::new(&[2.0, 48.0, f64::NAN, 300.0, 90.0, -30.0]);

    assert!((p.observer.height - 10.0).abs() < 1e-12);
    assert!((p.observer.range - 300.0).abs() < 1e-12);
    assert!((p.cone.across - 60.0).abs() < 1e-12 && (p.cone.up - 40.0).abs() < 1e-12);
    assert!(p.roll.abs() < 1e-12);
    assert!(!p.above_sea);
}

#[test]
fn a_height_above_sea_level_leaves_the_ground_out() {
    let view = crate::view::camera::Camera::new(0.0, 0.0, 12.0).view();
    let numbers = [0.0, 0.0, 1000.0, 5000.0, 0.0, -30.0, 0.0, 20.0, 10.0];
    let ground = Projector::new(&numbers).eye(&view, 400.0).eye;
    let sea = Projector::new(&[&numbers[..], &[1.0]].concat()).eye(&view, 400.0).eye;

    // Above the ground, 400 m higher than above sea level
    assert!(ground.z > sea.z);
    assert!(Projector::new(&[&numbers[..], &[1.0]].concat()).above_sea);
}

#[test]
fn a_roll_turns_the_image_about_the_axis() {
    let mut p = Projector::new(&[0.0, 0.0, 10.0, 100.0, 90.0, 0.0, 0.0, 60.0, 40.0]);
    let [right, up, forward] = p.axes();

    // Looking east: the right south, the up up
    assert!((forward - DVec3::X).length() < 1e-9);
    assert!((right - DVec3::Y).length() < 1e-9 && (up - DVec3::Z).length() < 1e-9);
    // Its right side down by 90°: the right now down, the up south
    p.roll = 90.0;

    let [right, up, _] = p.axes();

    assert!((right - DVec3::NEG_Z).length() < 1e-9, "{right}");
    assert!((up - DVec3::Y).length() < 1e-9, "{up}");
}

#[test]
fn its_view_sees_along_its_axis_within_its_angles() {
    let view = crate::view::camera::Camera::new(0.0, 0.0, 17.0).view();
    let p = Projector::new(&[0.0, 0.0, 10.0, 100.0, 90.0, 0.0, 0.0, 90.0, 60.0]);
    let eye = Eye {
        eye: DVec3::ZERO,
        per_metre: 1.0,
        range: 100.0,
        near: 0.5,
        far: 105.0,
    };
    let m = p.view(&view, &eye).view_proj;
    let at = |q: DVec3| {
        let c = m * q.extend(1.0);

        c.truncate() / c.w
    };

    // Straight ahead: the middle of the image, between its planes
    let ahead = at(DVec3::new(50.0, 0.0, 0.0));

    assert!(ahead.x.abs() < 1e-9 && ahead.y.abs() < 1e-9 && ahead.z > -1.0 && ahead.z < 1.0);
    // 45° to its right (south): the image's right edge (mirrored: x = -1); 30° up: its top edge
    assert!((at(DVec3::new(50.0, 50.0, 0.0)).x + 1.0).abs() < 1e-9);
    assert!((at(DVec3::new(50.0, 0.0, 50.0 * 30f64.to_radians().tan())).y - 1.0).abs() < 1e-9);
}

#[test]
fn a_trapezoid_lays_its_image_in_perspective() {
    // A rectangle: the same q at each corner
    let rectangle = [DVec3::ZERO, DVec3::X * 2.0, DVec3::new(2.0, 1.0, 0.0), DVec3::Y];

    assert!(projective(rectangle).iter().all(|q| (q - 2.0).abs() < 1e-9));

    // A trapezoid, its top twice as long as its bottom (a rectangle seen at an angle): the middle of the image,
    // interpolated along a diagonal and divided by q, where the diagonals cross
    let trapezoid = [
        DVec3::new(0.0, 1.0, 0.0),
        DVec3::new(4.0, 1.0, 0.0),
        DVec3::new(3.0, 0.0, 0.0),
        DVec3::new(1.0, 0.0, 0.0),
    ];
    let q = projective(trapezoid);
    let (uv0, uv2) = ([0.0, 0.0], [1.0, 1.0]);
    // The crossing is 2/3 of the way from corner 0 to corner 2
    let f = 2.0 / 3.0;
    let mixed = |i: usize| (uv0[i] * q[0] * (1.0 - f) + uv2[i] * q[2] * f) / (q[0] * (1.0 - f) + q[2] * f);

    assert!((mixed(0) - 0.5).abs() < 1e-9 && (mixed(1) - 0.5).abs() < 1e-9);
}
