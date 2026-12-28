//! What to draw, without a GPU: the geometry of fills and lines made ready to upload, in Mercator. A domain module
//! gives it polygons and lines in Mercator [0, 1]; the renderer uploads what comes out.
//!
//! - `clip`: rings and lines cut to a box (a tile)
//! - `simplify`: lines simplified (Douglas–Peucker)
//! - `shapes`: polygons triangulated, cut along a grid of squares, with their prisms over the relief
//! - `pieces`: lines cut into straight pieces sorted by square of a grid
//! - `prisms`: the range of heights a tile's fills span over the relief
//! - `polylines`: polylines made into pieces and the table of their lines
//! - `sorted_points`: points sorted by square of a grid, a circle layer's
//! - `stops`: a size following the zoom (a label's, a line's width), the four stops the shaders read
//! - `rig`: a model's rig posed at a clip's time
//! - `lines`: places along a tile's lines, and the lines of one text joined, for the labels along them
//! - `solids`: small flat-shaded solids made in code (revolved, boxes), the models drawn without a file
//! - `text`: a label's text shaped with signed distance field glyphs into its quads, its ink and layout boxes
//! - `flow`: the particles of a field (winds, currents) and the way they move
//! - `tile_grid`: the mesh every tile of the ground is drawn as
//!
//! See `docs/contribute/decisions.md` for what belongs to this level.

pub mod clip;
pub mod flow;
pub mod lines;
pub mod pieces;
pub mod polylines;
pub mod prisms;
pub mod rig;
pub mod shapes;
pub mod simplify;
pub mod solids;
pub mod sorted_points;
pub mod stops;
pub mod text;
pub mod tile_grid;

use glam::DVec2;

/// An f64 as two f32 whose sum is it to about 1e-14: a position far from its origin kept exact on the GPU, where the
/// difference with the camera's (in two parts too) is taken first
#[must_use]
pub fn split(x: f64) -> (f32, f32) {
    let hi = x as f32;

    (hi, (x - f64::from(hi)) as f32)
}

/// Whole worlds to add to x so that what stands at `origin` is drawn on the copy of the world nearest to `center`
/// (Mercator)
#[must_use]
pub fn world_shift(origin: DVec2, center: DVec2) -> f64 {
    -(origin.x - center.x).round()
}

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

    #[test]
    fn split_keeps_the_low_bits() {
        let x = 0.507_123_456_789_012_3;
        let (hi, lo) = split(x);

        assert!((f64::from(hi) + f64::from(lo) - x).abs() < 1e-15);
        assert!((f64::from(hi) - x).abs() > 1e-10);
    }

    #[test]
    fn a_layer_is_drawn_on_the_copy_of_the_world_nearest_the_center() {
        let center = DVec2::new(0.02, 0.5);

        // The layer just west of the antimeridian, the center just east of it: drawn one world to the west
        assert_eq!(world_shift(DVec2::new(0.98, 0.5), center), -1.0);
        assert_eq!(world_shift(DVec2::new(0.3, 0.5), center), 0.0);
    }
}
