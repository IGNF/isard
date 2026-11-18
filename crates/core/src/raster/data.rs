//! What arrives in a tile, made ready for the pool: the altitudes cleaned of the server's no-data and raised to the
//! ellipsoid, their coarse copy for the CPU; the URL of a tile; the depth read back by the picking. Pure functions,
//! tested natively.

use super::cache::Coarse;
use super::{CPU_HEIGHTS, RANGE_CELLS, TILE};
use crate::view::camera::lon_lat;
use crate::view::tiles::TileId;
use glam::DVec2;
use isard_geodesy::body::Body;
use isard_geodesy::geoid;

/// Altitudes this far below the lowest ground of the body are the server's no-data (-99999 on the Géoplateforme,
/// -32768 in 16-bit rasters): under -1250 m on the Earth
const NO_DATA_MARGIN: f64 = 800.0;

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

/// Levels of the relief: coarser, it would not show; finer, even a 1 m grid (RGE ALTI) gains nothing at a 16 × 16 mesh
const TERRAIN_MIN_Z: u8 = 6;
const TERRAIN_MAX_Z: u8 = 15;

/// First and last levels of the relief of a body, `max_z` asked (the finest by default): from level 6 on the Earth,
/// as many levels coarser as the body's relief is larger for its size (it shows from further away: level 3 on the
/// Moon and Mars)
#[must_use]
pub fn terrain_levels(body: &Body, max_z: Option<u8>) -> (u8, u8) {
    let coarser = body.relief_scale().log2().round().clamp(0.0, f64::from(TERRAIN_MIN_Z));
    let min_z = TERRAIN_MIN_Z - coarser as u8;

    (min_z, max_z.unwrap_or(TERRAIN_MAX_Z).clamp(min_z, TERRAIN_MAX_Z))
}

/// Whether the altitudes of a relief are raised by the French geoid: when asked (not by default: the altitudes as
/// served), and only on the Earth, whose geoid it is
#[must_use]
pub fn terrain_geoid(geoid: Option<bool>, body: &Body) -> bool {
    geoid.unwrap_or(false) && body.is_earth()
}

/// Below this, an altitude of the body is no-data
#[must_use]
pub fn no_data(body: &Body) -> f32 {
    (body.relief.0 - NO_DATA_MARGIN) as f32
}

/// The 1-bit validity mask an `ArcGIS` image service appends to its raw grids (`format=bsq`), one bit per pixel, rows
/// from the north, most significant bit first: the pixels it marks invalid turn into no-data
pub fn apply_mask(heights: &mut [f32], mask: &[u8]) {
    for (k, h) in heights.iter_mut().enumerate() {
        if mask.get(k / 8).is_some_and(|byte| byte & (0x80 >> (k % 8)) == 0) {
            *h = f32::NAN;
        }
    }
}

/// Pixels around a no-data pixel taken as no-data too: a server resampling its grid mixes its no-data (-99999) into
/// them, pits of hundreds of metres along the edge of its coverage
const NO_DATA_BAND: usize = 2;

/// No-data (outside the coverage, under `below`, not a number) marked as NaN, with the band of pixels around it, for
/// `fill_no_data` to fill once the tile is uploaded, when the coarser tiles loaded around it are known
pub fn mark_no_data(heights: &mut [f32], below: f32) {
    let size = TILE as usize;
    let void: Vec<bool> = heights.iter().map(|&h| h <= below || !h.is_finite()).collect();

    // Most tiles: served whole
    if !void.contains(&true) {
        return;
    }
    if heights.len() != size * size {
        for (h, _) in heights.iter_mut().zip(&void).filter(|(_, v)| **v) {
            *h = f32::NAN;
        }

        return;
    }

    for (k, h) in heights.iter_mut().enumerate() {
        let (i, j) = (k % size, k / size);
        let (i0, i1) = (i.saturating_sub(NO_DATA_BAND), (i + NO_DATA_BAND).min(size - 1));
        let (j0, j1) = (j.saturating_sub(NO_DATA_BAND), (j + NO_DATA_BAND).min(size - 1));

        if (j0..=j1).any(|b| void[b * size + i0..=b * size + i1].contains(&true)) {
            *h = f32::NAN;
        }
    }
}

/// The no-data of a tile (`mark_no_data`) filled. In a tile partly served, each pixel takes the altitude of the
/// nearest pixel served: the ground goes on past the edge of the coverage, neither wall at a border nor pit at the
/// coast. A tile not served at all takes its nearest ancestor loaded (`ancestor`: that tile and its coarse copy,
/// `Coarse::heights`), else 0
pub fn fill_no_data(heights: &mut [f32], tile: TileId, ancestor: Option<(TileId, &[f32])>) {
    if !heights.iter().any(|h| h.is_nan()) {
        return;
    }

    let size = TILE as usize;

    if heights.len() == size * size && !heights.iter().all(|h| h.is_nan()) {
        nearest_fill(heights, size);

        return;
    }

    let (min, max) = tile.bounds();
    let at = |i: usize, lo: f64, hi: f64| lo + (hi - lo) * (i as f64 + 0.5) / size as f64;

    for (k, h) in heights.iter_mut().enumerate().filter(|(_, h)| h.is_nan()) {
        let m = DVec2::new(at(k % size, min.x, max.x), at(k / size, min.y, max.y));

        *h = ancestor.map_or(0.0, |(a, coarse)| bilinear(coarse, a, m) as f32);
    }
}

/// Each NaN of a square grid set to the value of the nearest pixel that is not (chamfer distances, two passes)
fn nearest_fill(heights: &mut [f32], size: usize) {
    let mut distance: Vec<f32> = heights
        .iter()
        .map(|h| if h.is_nan() { f32::INFINITY } else { 0.0 })
        .collect();
    let diagonal = std::f32::consts::SQRT_2;
    let mut relax = |k: usize, from: usize, step: f32| {
        if distance[from] + step < distance[k] {
            distance[k] = distance[from] + step;
            heights[k] = heights[from];
        }
    };

    for k in 0..size * size {
        let (i, j) = (k % size, k / size);

        if i > 0 {
            relax(k, k - 1, 1.0);
        }
        if j > 0 {
            relax(k, k - size, 1.0);
            if i > 0 {
                relax(k, k - size - 1, diagonal);
            }
            if i + 1 < size {
                relax(k, k - size + 1, diagonal);
            }
        }
    }
    for k in (0..size * size).rev() {
        let (i, j) = (k % size, k / size);

        if i + 1 < size {
            relax(k, k + 1, 1.0);
        }
        if j + 1 < size {
            relax(k, k + size, 1.0);
            if i + 1 < size {
                relax(k, k + size + 1, diagonal);
            }
            if i > 0 {
                relax(k, k + size - 1, diagonal);
            }
        }
    }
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

/// Altitudes of a tile to heights above the ellipsoid, those of 3D Tiles: plus the geoid height at each pixel center
pub fn to_ellipsoid(tile: TileId, heights: &mut [f32]) {
    let (min, max) = tile.bounds();
    // Mercator's y grows southward: `min` is the north-west corner
    let (north_west, south_east) = (lon_lat(min), lon_lat(max));

    if !geoid::reaches(north_west.x, south_east.y, south_east.x, north_west.y) {
        return;
    }

    let size = TILE as usize;
    let at = |k: usize, lo: f64, hi: f64| lo + (hi - lo) * (k as f64 + 0.5) / size as f64;
    let lons: Vec<f64> = (0..size)
        .map(|i| lon_lat(glam::DVec2::new(at(i, min.x, max.x), 0.5)).x)
        .collect();

    for (row, line) in heights.chunks_exact_mut(size).enumerate() {
        let lat = lon_lat(glam::DVec2::new(0.5, at(row, min.y, max.y))).y;

        for (h, &lon) in line.iter_mut().zip(&lons) {
            *h += geoid::height(lon, lat) as f32;
        }
    }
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
mod tests;
