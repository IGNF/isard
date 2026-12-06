//! What arrives in a tile, made ready for the pool: the URL of a tile, the depth read back by the picking, the coarse
//! copy of an elevation tile the pool keeps on the CPU. The altitudes themselves, cleaned and raised to the ellipsoid:
//! `relief`. Pure functions, tested natively.

use super::cache::Coarse;
use super::{CPU_HEIGHTS, RANGE_CELLS, TILE};
use glam::DVec2;
use isard_geodesy::body::Body;
use isard_map::camera::tiles::TileId;

/// Depth in [0, 1] from an RGBA8 pixel of `shaders::DEPTH_FRAGMENT`
#[must_use]
pub fn unpack_depth(pixel: [u8; 4]) -> f64 {
    let [r, g, b, _] = pixel.map(|c| f64::from(c) / 255.0);

    r + g / 255.0 + b / 65025.0
}

/// The URL of a tile from a template: `{z}`, `{x}`, `{y}` or `{bbox}` (in the Mercator metres of `body`)
#[must_use]
pub fn tile_url(template: &str, tile: TileId, body: &Body) -> String {
    template
        .replace("{z}", &tile.z.to_string())
        .replace("{x}", &tile.x.to_string())
        .replace("{y}", &tile.y.to_string())
        .replace("{bbox}", &bbox(tile, body))
}

/// Box of a tile in the Mercator metres of the body (EPSG:3857 on the Earth), `west,south,east,north`, for a WMS
/// `GetMap` or an `ArcGIS` `exportImage`
#[must_use]
pub fn bbox(tile: TileId, body: &Body) -> String {
    let half = body.half_world();
    let (min, max) = tile.bounds();
    let x = |m: f64| -half + m * 2.0 * half;
    let y = |m: f64| half - m * 2.0 * half;

    format!("{},{},{},{}", x(min.x), y(max.y), x(max.x), y(min.y))
}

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
    fn depth_round_trips_through_the_packing() {
        // The shader's packing, in f64
        let pack = |z: f64| {
            let e = [z, z * 255.0, z * 65025.0].map(f64::fract);
            let r = e[0] - e[1] / 255.0;
            let g = e[1] - e[2] / 255.0;

            [r, g, e[2], 1.0].map(|c| (c * 255.0).round() as u8)
        };

        for z in [0.0, 0.25, 0.5, 0.731, 0.999] {
            assert!((unpack_depth(pack(z)) - z).abs() < 1e-5, "{z}");
        }
        assert_eq!(unpack_depth([0, 0, 0, 255]), 0.0);
    }

    #[test]
    fn urls_fill_the_template() {
        let t = TileId::new(3, 4, 2);

        assert_eq!(
            tile_url("https://t/{z}/{x}/{y}.png", t, &Body::EARTH),
            "https://t/3/4/2.png"
        );

        // The whole world at level 0: EPSG:3857 on the Earth, as written before the bodies
        let b = bbox(TileId::new(0, 0, 0), &Body::EARTH);

        assert_eq!(
            b,
            "-20037508.342789244,-20037508.342789244,20037508.342789244,20037508.342789244"
        );

        let v: Vec<f64> = bbox(t, &Body::EARTH).split(',').map(|s| s.parse().unwrap()).collect();

        assert!(v[0] < v[2] && v[1] < v[3]);

        // The Moon's Mercator metres: its half circumference
        let moon: Vec<f64> = bbox(TileId::new(1, 1, 0), &Body::MOON)
            .split(',')
            .map(|s| s.parse().unwrap())
            .collect();
        let half = std::f64::consts::PI * 1_737_400.0;

        assert!(moon[0].abs() < 1e-6 && moon[1].abs() < 1e-6, "{moon:?}");
        assert!(
            (moon[2] - half).abs() < 1e-6 && (moon[3] - half).abs() < 1e-6,
            "{moon:?}"
        );
    }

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
