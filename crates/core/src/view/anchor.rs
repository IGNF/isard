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
mod tests;
