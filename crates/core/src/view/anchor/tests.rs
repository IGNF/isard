use super::*;
use crate::view::camera::{Camera, mercator};

fn view(lon: f64, lat: f64, zoom: f64, pitch: f64) -> View {
    let mut camera = Camera::new(lon, lat, zoom);

    camera.width = 800.0;
    camera.height = 600.0;
    camera.pitch = pitch;

    camera.view()
}

#[test]
fn the_horizon_hides_the_far_side_of_the_globe() {
    // The shader's test in f32, against View::faces_camera
    let behind = |v: &View, p: glam::DVec3| {
        let [x, y, z, w] = horizon(v);
        let q = (p - v.sphere_center()).as_vec3();

        q.dot(glam::Vec3::new(x, y, z)) <= w
    };
    let mut camera = Camera::new(-80.0, 0.0, 1.2);

    camera.globe = true;
    camera.width = 640.0;
    camera.height = 400.0;

    let v = camera.view();

    for lon in (-180..180).step_by(5) {
        for lat in (-80..=80).step_by(10) {
            let m = mercator(f64::from(lon), f64::from(lat));
            let p = v.position(m, -(m.x - v.center.x).round());

            assert_eq!(behind(&v, p), !v.faces_camera(p), "{lon} {lat}");
        }
    }

    // Gale crater, on the far side of Tharsis; Valles Marineris in front
    let at = |lon: f64, lat: f64| {
        let m = mercator(lon, lat);

        v.position(m, -(m.x - v.center.x).round())
    };

    assert!(behind(&v, at(137.44, -4.59)));
    assert!(!behind(&v, at(-59.2, -13.9)));

    // On the plane, nothing hidden
    let flat = view(-80.0, 0.0, 12.0, 60.0);

    assert!(!behind(&flat, flat.position(mercator(-79.0, 0.5), 0.0)));
}

#[test]
fn split_keeps_the_low_bits() {
    let x = 0.507_123_456_789_012_3;
    let (hi, lo) = split(x);

    assert!((f64::from(hi) + f64::from(lo) - x).abs() < 1e-15);
    assert!((f64::from(hi) - x).abs() > 1e-10);
}

#[test]
fn camera_relative_offsets_stay_exact_far_from_the_origin() {
    // A layer as wide as France, its origin in the middle; the camera at zoom 22 over Lille
    let origin = mercator(2.5, 46.5);
    let v = view(3.06, 50.63, 22.0, 0.0);
    let point = mercator(3.060_01, 50.630_01);
    let offset = ((point - origin).as_vec2(), (point - origin));
    let camera = camera_offset(&v, origin);
    let ((xh, xl), (yh, yl)) = (split(camera.x), split(camera.y));
    // The shader's arithmetic, in f32
    let plane = |o: f32, h: f32, l: f32| ((o - h) - l) * v.world_size as f32;
    let gpu = DVec2::new(
        f64::from(plane(offset.0.x, xh, xl)),
        f64::from(plane(offset.0.y, yh, yl)),
    );
    let exact = (point - v.center) * v.world_size;

    // Within a pixel; the old `origin_px + offset * world` was off by several
    assert!((gpu - exact).length() < 1.0, "{gpu} {exact}");

    let old = (origin - v.center).as_vec2() * v.world_size as f32 + offset.0 * v.world_size as f32;

    assert!((old.as_dvec2() - exact).length() > 1.0);
}

#[test]
fn points_and_bounds() {
    let p = points(&[0.1, 0.2, 0.3, 0.05, 0.9]);

    assert_eq!(p, [DVec2::new(0.1, 0.2), DVec2::new(0.3, 0.05)]);
    assert_eq!(bounds(&p), Some((DVec2::new(0.1, 0.05), DVec2::new(0.3, 0.2))));
    assert_eq!(bounds(&[]), None);

    // Points not numbers are left out
    let q = [DVec2::new(f64::INFINITY, 0.0), DVec2::new(0.2, 0.4), DVec2::NAN];

    assert_eq!(bounds(&q), Some((DVec2::new(0.2, 0.4), DVec2::new(0.2, 0.4))));
    assert_eq!(bounds(&q[2..]), None);
}
