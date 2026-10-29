//! Where the layers drawn over the ground are anchored, shared by the engines: their positions kept in f32 as Mercator
//! offsets from an origin of their own (the center of their extent), the camera's offset from that origin given in two
//! parts (hi + lo). On the GPU the difference with a vertex is taken first, exact near the camera, and only then scaled
//! to pixels: a layer as wide as France stays still to the pixel at zoom 22, where `origin + offset × world` in f32
//! jittered by several pixels.

use crate::view::camera::View;
use glam::DVec2;

/// Mercator points of interleaved coordinates
#[must_use]
pub fn points(coordinates: &[f64]) -> Vec<DVec2> {
    coordinates
        .as_chunks::<2>()
        .0
        .iter()
        .map(|&[x, y]| DVec2::new(x, y))
        .collect()
}

/// Bounds of the points that are numbers, None for none
#[must_use]
pub fn bounds(points: &[DVec2]) -> Option<(DVec2, DVec2)> {
    let (min, max) = points
        .iter()
        .filter(|p| p.is_finite())
        .fold((DVec2::INFINITY, DVec2::NEG_INFINITY), |(a, b), &p| {
            (a.min(p), b.max(p))
        });

    min.is_finite().then_some((min, max))
}

/// Whole worlds to add to x so that a layer at `origin` is drawn on the copy of the world nearest to the center
#[must_use]
pub fn shift(origin: DVec2, view: &View) -> f64 {
    -(origin.x - view.center.x).round()
}

/// Lowest and highest altitudes (pixels of the local frame) a layer may stand at: 0 on flat ground, the range of the
/// body's relief times its exaggeration in relief
#[must_use]
pub fn heights(view: &View, exaggeration: Option<f32>) -> (f64, f64) {
    exaggeration.map_or((0.0, 0.0), |e| {
        let k = view.vertical * f64::from(e);
        let (low, high) = view.body.relief;

        (low * k, high * k)
    })
}

/// An f64 as two f32 whose sum is it to about 1e-14
#[must_use]
pub fn split(x: f64) -> (f32, f32) {
    let hi = x as f32;

    (hi, (x - f64::from(hi)) as f32)
}

/// The horizon of the globe as the shaders test it: the eye from the sphere's center and `View::faces_camera`'s bound
/// (a point `p` from the center is hidden when `p · eye <= w`); nothing hidden off the globe (w < 0)
#[must_use]
pub fn horizon(view: &View) -> [f32; 4] {
    if view.globe.factor <= 0.0 {
        return [0.0, 0.0, 0.0, -1.0];
    }

    let eye = view.eye - view.sphere_center();
    let r = view.globe.radius;

    [eye.x as f32, eye.y as f32, eye.z as f32, (0.98 * r * r) as f32]
}

/// The camera center's offset from a layer's origin, on the copy of the world nearest to the center (Mercator)
#[must_use]
pub fn camera_offset(view: &View, origin: DVec2) -> DVec2 {
    view.center - DVec2::new(origin.x + shift(origin, view), origin.y)
}

#[cfg(test)]
mod tests {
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
}
