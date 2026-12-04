//! What to draw, without a GPU: the geometry of fills and lines made ready to upload, in Mercator. A domain module
//! gives it polygons and lines in Mercator [0, 1]; the renderer uploads what comes out.
//!
//! - `clip`: rings and lines cut to a box (a tile)
//! - `simplify`: lines simplified (Douglas–Peucker)
//! - `shapes`: polygons triangulated, cut along a grid of squares, with their prisms over the relief
//! - `pieces`: lines cut into straight pieces sorted by square of a grid
//! - `polylines`: polylines made into pieces and the table of their lines
//! - `rig`: a model's rig posed at a clip's time
//! - `sublayers`: a vector layer's style layers in its tiles: their translation on the ground, their patterns' origin,
//!   their features' and parts' ranges
//!
//! The rest of the scene (circles, text, particles) comes here as it is ported: see `docs/contribute/target.md`.

pub mod clip;
pub mod pieces;
pub mod polylines;
pub mod rig;
pub mod shapes;
pub mod simplify;
pub mod sublayers;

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

#[cfg(test)]
mod tests {
    use super::*;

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
