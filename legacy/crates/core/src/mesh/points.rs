//! Points made ready for the GPU, for the circle layers: offsets from the middle of their bounds in two f32 parts (exact
//! for a layer as large as the world), sorted by square of a grid over them so that only the squares in view are drawn

use isard_graphic_engine::scene::pieces;

use crate::view::anchor;
use glam::DVec2;
use isard_graphic_engine::scene;
use isard_graphic_engine::scene::pieces::Grid;

/// Squares of the culling grid along the longer side of the layer
const SQUARES_ACROSS: f64 = 32.0;
/// Smallest square of the culling grid, Mercator (about 100 m at the equator)
const MIN_SQUARE: f64 = 100.0 / 40_075_016.686;

/// A point as uploaded: its offset from the origin (Mercator) in two parts (`anchor::split`), its feature
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, bytemuck::Pod, bytemuck::Zeroable)]
pub struct Point {
    /// Its offset (Mercator), f32
    pub offset: [f32; 2],
    /// What `offset` leaves of it
    pub offset_lo: [f32; 2],
    /// Its feature
    pub feature: u32,
}

const _: () = assert!(
    size_of::<Point>() == isard_graphic_engine::renderer::material::POINT_BYTES as usize,
    "a vector tile's circle as the renderer's material reads it"
);

impl Point {
    /// A point at `offset` from the origin
    #[must_use]
    pub fn new(offset: DVec2, feature: u32) -> Self {
        let ((x, x_lo), (y, y_lo)) = (anchor::split(offset.x), anchor::split(offset.y));

        Self {
            offset: [x, y],
            offset_lo: [x_lo, y_lo],
            feature,
        }
    }
}

/// Points sorted by square of their culling grid, offsets from the middle of their bounds
pub struct Sorted {
    /// Lower bound of the points
    pub min: DVec2,
    /// Upper bound of the points
    pub max: DVec2,
    /// The culling grid
    pub grid: Grid,
    /// The first point of each of its squares, and the end
    pub start: Vec<u32>,
    /// The points, square after square
    pub data: Vec<Point>,
}

impl Sorted {
    /// The origin of the offsets: the middle of the bounds
    #[must_use]
    pub fn origin(&self) -> DVec2 {
        (self.min + self.max) / 2.0
    }
}

/// Points (Mercator, interleaved) and their features sorted by square of a grid over them, in their order within a
/// square; the points that are not numbers left out (one at infinity would stretch the grid to nothing)
#[must_use]
pub fn sort(points: &[f64], feature: &[u32]) -> Sorted {
    let (merc, feature): (Vec<DVec2>, Vec<u32>) = scene::points(points)
        .into_iter()
        .zip(feature.iter().copied())
        .filter(|(p, _)| p.is_finite())
        .unzip();
    let (min, max) = scene::bounds(&merc).unwrap_or((DVec2::ZERO, DVec2::ZERO));
    let origin = (min + max) / 2.0;
    let extent = (max - min).max_element();
    let grid = Grid::over(min, max, (extent / SQUARES_ACROSS).max(MIN_SQUARE));
    let squares: Vec<u32> = merc.iter().map(|&p| grid.square(p)).collect();
    let (order, start) = pieces::sort_by_square(&squares, grid.len());
    let data = order
        .iter()
        .map(|&k| Point::new(merc[k as usize] - origin, feature[k as usize]))
        .collect();

    Sorted {
        min,
        max,
        grid,
        start,
        data,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn points_not_numbers_are_left_out() {
        let points = [
            0.5,
            0.5,
            f64::INFINITY,
            0.5,
            0.25,
            f64::NAN,
            0.5001,
            0.5002,
            -f64::INFINITY,
            1e308,
        ];
        let sorted = sort(&points, &[0, 1, 2, 3, 4]);

        assert_eq!(sorted.data.len(), 2);
        assert!(sorted.grid.len() <= 33 * 33, "{}", sorted.grid.len());
        assert_eq!(*sorted.start.last().unwrap(), 2);

        let mut features: Vec<u32> = sorted.data.iter().map(|p| p.feature).collect();

        features.sort_unstable();
        assert_eq!(features, [0, 3]);
        assert!(sorted.max.x - sorted.min.x < 1e-3);
        // Fewer features than points: the points without one are left out; none at all
        assert_eq!(sort(&points, &[0]).data.len(), 1);

        let none = sort(&[], &[]);

        assert!(none.data.is_empty() && none.grid.len() == 1 && none.start == [0, 0]);
    }
}
