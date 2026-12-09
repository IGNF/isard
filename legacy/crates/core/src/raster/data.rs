//! What arrives in an elevation tile, made ready for the pool: the coarse copy the pool keeps on the CPU. The
//! altitudes themselves, cleaned and raised to the ellipsoid: `relief`. Pure functions, tested natively.

use super::cache::Coarse;
use super::{CPU_HEIGHTS, RANGE_CELLS, TILE};
use glam::DVec2;
use isard_map::camera::tiles::TileId;

/// Altitude at a Mercator point of `tile` from its coarse copy (`CPU_HEIGHTS`² altitudes, rows from the north):
/// bilinear, the samples at the cell centers
#[must_use]
pub fn bilinear(coarse: &[f32], tile: TileId, m: DVec2) -> f64 {
    let n = f64::from(1u32 << tile.z);
    let side = CPU_HEIGHTS as f64;
    let p = ((m * n - DVec2::new(f64::from(tile.x), f64::from(tile.y))) * side - 0.5)
        .clamp(DVec2::ZERO, DVec2::splat(side - 1.0));
    let (i, f) = (p.floor(), p - p.floor());
    let at = |x: f64, y: f64| {
        let (x, y) = ((x as usize).min(CPU_HEIGHTS - 1), (y as usize).min(CPU_HEIGHTS - 1));

        f64::from(coarse[y * CPU_HEIGHTS + x])
    };
    let top = at(i.x, i.y) * (1.0 - f.x) + at(i.x + 1.0, i.y) * f.x;
    let bottom = at(i.x, i.y + 1.0) * (1.0 - f.x) + at(i.x + 1.0, i.y + 1.0) * f.x;

    top * (1.0 - f.y) + bottom * f.y
}

/// The copy of an elevation tile kept on the CPU (`Coarse`): its altitudes subsampled, and the lowest and highest
/// altitude of each block of its `RANGE_CELLS`² grid
#[must_use]
pub fn coarse(heights: &[f32]) -> Coarse {
    Coarse {
        heights: subsample(heights),
        ranges: block_ranges(heights, TILE as usize),
    }
}

/// The lowest and highest altitude of each block of the `RANGE_CELLS`² grid over a square of altitudes `side` across,
/// rows from the north
pub(super) fn block_ranges(heights: &[f32], side: usize) -> Box<[[f32; 2]]> {
    let block = side / RANGE_CELLS;

    (0..RANGE_CELLS * RANGE_CELLS)
        .map(|k| {
            let (bx, by) = (k % RANGE_CELLS * block, k / RANGE_CELLS * block);

            (by..by + block)
                .flat_map(|y| heights[y * side + bx..][..block].iter().copied())
                .fold([f32::INFINITY, f32::NEG_INFINITY], |[lo, hi], h| [lo.min(h), hi.max(h)])
        })
        .collect()
}

/// `CPU_HEIGHTS`² altitudes out of a full 256 × 256 grid: the mean of each block
#[must_use]
pub fn subsample(heights: &[f32]) -> Box<[f32]> {
    let block = TILE as usize / CPU_HEIGHTS;
    let mut out = vec![0f32; CPU_HEIGHTS * CPU_HEIGHTS];

    for (k, value) in out.iter_mut().enumerate() {
        let (bx, by) = (k % CPU_HEIGHTS * block, k / CPU_HEIGHTS * block);
        let sum: f32 = (0..block)
            .flat_map(|y| (0..block).map(move |x| heights[(by + y) * TILE as usize + bx + x]))
            .sum();

        *value = sum / (block * block) as f32;
    }

    out.into_boxed_slice()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn subsampling_averages_blocks() {
        let size = TILE as usize;
        let heights: Vec<f32> = (0..size * size).map(|k| (k % size / 8) as f32).collect();
        let s = subsample(&heights);

        assert_eq!(s.len(), CPU_HEIGHTS * CPU_HEIGHTS);
        // Columns of 8 pixels of the same value: each block keeps it
        assert_eq!(s[0], 0.0);
        assert_eq!(s[5], 5.0);
        assert_eq!(s[CPU_HEIGHTS + 7], 7.0);
    }

    #[test]
    fn the_coarse_copy_keeps_the_lowest_and_highest_of_each_block() {
        let size = TILE as usize;
        // A single peak and a single pit, which the means smooth out
        let mut heights = vec![100f32; size * size];

        heights[3 * size + 5] = 900.0;
        heights[200 * size + 250] = -20.0;

        let c = coarse(&heights);

        assert_eq!(c.ranges.len(), RANGE_CELLS * RANGE_CELLS);
        assert_eq!(c.ranges[0], [100.0, 900.0]);
        assert_eq!(c.ranges[6 * RANGE_CELLS + 7], [-20.0, 100.0]);
        assert_eq!(c.ranges[1], [100.0, 100.0]);
        assert!(c.heights[0] < 900.0);
    }
}
