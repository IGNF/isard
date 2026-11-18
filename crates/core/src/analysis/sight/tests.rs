use super::*;

#[test]
fn the_middle_pixel_sees_along_the_line() {
    let view = crate::view::camera::Camera::new(0.0, 0.0, 17.0).view();
    let (from, to) = (DVec3::new(0.0, 0.0, 2.0), DVec3::new(300.0, 400.0, 2.0));
    let sight = super::view(&view, (from, to), 1.0).expect("a line");
    let project = |q: DVec3| {
        let c = sight.view_proj * q.extend(1.0);

        c.truncate() / c.w
    };

    // A point along the line: the middle of the view, its depth giving back its fraction
    let at = project(from.lerp(to, 0.4));

    assert!(at.x.abs() < 1e-9 && at.y.abs() < 1e-9);
    assert!((fraction(&sight, (from, to), f64::midpoint(at.z, 1.0)) - 0.4).abs() < 1e-6);
    // The end within the far plane, a point beside the line out of the view
    assert!(project(to).z < 1.0);
    assert!(project(from.lerp(to, 0.5) + DVec3::Z * 10.0).y > 1.0);
    // Straight up: a view still
    assert!(super::view(&view, (from, from + DVec3::Z * 50.0), 1.0).is_some());
    assert!(super::view(&view, (from, from), 1.0).is_none());
}

#[test]
fn an_end_on_a_surface_is_seen() {
    // Nothing in the way, the end on the ground, a summit grazed three metres short of it on a kilometre; a hill ten
    // metres short
    assert!(sees(f64::INFINITY, 1000.0) && sees(0.997, 1000.0));
    assert!(!sees(0.99, 1000.0));
}
