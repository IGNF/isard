//! Relief: the altitudes of an elevation tile made ready for the pool, cleaned of the server's no-data and raised to
//! the ellipsoid by the geoid, the levels a relief shows at on each body. The pool that keeps the tiles, imagery and
//! relief alike, is the base's (`raster`).

use crate::raster::TILE;
use crate::raster::data::bilinear;
use glam::DVec2;
use isard_geodesy::body::Body;
use isard_geodesy::crs::lon_lat;
use isard_geodesy::geoid;
use isard_map::camera::tiles::TileId;

/// Altitudes this far below the lowest ground of the body are the server's no-data (-99999 on the Géoplateforme,
/// -32768 in 16-bit rasters): under -1250 m on the Earth
const NO_DATA_MARGIN: f64 = 800.0;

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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::raster::CPU_HEIGHTS;

    #[test]
    fn the_geoid_only_when_asked_and_on_the_earth() {
        assert!(!terrain_geoid(None, &Body::EARTH));
        assert!(terrain_geoid(Some(true), &Body::EARTH));
        assert!(!terrain_geoid(Some(false), &Body::EARTH));
        assert!(!terrain_geoid(Some(true), &Body::MOON));
        assert!(!terrain_geoid(Some(true), &Body::MARS));
    }

    #[test]
    fn no_data_takes_the_nearest_altitude_served() {
        let size = TILE as usize;
        let below = no_data(&Body::EARTH);

        assert_eq!(below, -1250.0);

        // Served on the west half only, a slope rising east to 1254 m at its edge; past it, a pixel mixed with the
        // server's no-data (a pit)
        let mut h: Vec<f32> = (0..size * size)
            .map(|k| match k % size {
                i if i < 128 => 1000.0 + 2.0 * i as f32,
                128 => -700.0,
                _ => -99_999.0,
            })
            .collect();

        mark_no_data(&mut h, below);
        // The band along the edge marked, the pit with it
        assert!(h[127].is_nan() && h[128].is_nan() && !h[126].is_nan());
        fill_no_data(&mut h, TileId::new(10, 0, 0), None);
        // The ground goes on at the altitude of the edge: no pit, no wall
        assert_eq!(h[200], h[126]);
        assert!(h.iter().all(|&v| (1000.0..=1254.0).contains(&v)));

        // Nothing served and no ancestor: 0
        let mut all = vec![-99_999.0; size * size];

        mark_no_data(&mut all, below);
        fill_no_data(&mut all, TileId::new(0, 0, 0), None);
        assert!(all.iter().all(|&v| v == 0.0));
    }

    #[test]
    fn a_tile_not_served_takes_its_ancestor() {
        // Outside the coverage: the altitudes of its parent there (a slope rising east)
        let tile = TileId::new(3, 2, 2);
        let parent = tile.parent().unwrap();
        let coarse: Vec<f32> = (0..CPU_HEIGHTS * CPU_HEIGHTS)
            .map(|k| 1000.0 + 100.0 * (k % CPU_HEIGHTS) as f32)
            .collect();
        let size = TILE as usize;
        let mut h = vec![-99_999.0; size * size];

        mark_no_data(&mut h, no_data(&Body::EARTH));
        fill_no_data(&mut h, tile, Some((parent, &coarse)));

        let (min, max) = tile.bounds();
        let east = DVec2::new(max.x - (max.x - min.x) / 512.0, f64::midpoint(min.y, max.y));

        assert!((f64::from(h[size * 128 + size - 1]) - bilinear(&coarse, parent, east)).abs() < 1.0);
        assert!(h[size * 128 + size - 1] > h[size * 128] && h[size * 128] >= 1000.0);
    }

    #[test]
    fn deep_ground_of_other_bodies_is_data() {
        // Hellas and the South Pole-Aitken basin lie 8 and 9 km deep: data there; the 16-bit no-data is not
        let mut mars = vec![-8201.0, 21_241.0, -32_768.0, -1500.0];

        mark_no_data(&mut mars, no_data(&Body::MARS));
        assert!(!mars[0].is_nan() && mars[2].is_nan() && !mars[3].is_nan());

        let mut moon = vec![-9126.0, 10_767.0, -3.4e38];

        mark_no_data(&mut moon, no_data(&Body::MOON));
        assert!(!moon[0].is_nan() && moon[2].is_nan());
    }

    #[test]
    fn relief_starts_coarser_on_smaller_bodies() {
        assert_eq!(terrain_levels(&Body::EARTH, None), (6, 15));
        assert_eq!(terrain_levels(&Body::EARTH, Some(3)), (6, 6));
        assert_eq!(terrain_levels(&Body::EARTH, Some(20)), (6, 15));
        assert_eq!(terrain_levels(&Body::MOON, Some(8)), (3, 8));
        assert_eq!(terrain_levels(&Body::MARS, Some(8)), (3, 8));

        // A body flatter than the Earth starts at level 6 all the same
        let flat = Body {
            relief: (-10.0, 10.0),
            ..Body::MOON
        };

        assert_eq!(terrain_levels(&flat, None), (6, 15));
    }

    #[test]
    fn the_mask_marks_no_data() {
        // Ten pixels: the 2nd and the 10th invalid (bits 0), the mask's last byte only partly used
        let mut h: Vec<f32> = (0..10).map(|k| k as f32 * 100.0).collect();

        apply_mask(&mut h, &[0b1011_1111, 0b1000_0000]);
        assert!(h[1].is_nan() && h[9].is_nan());
        assert_eq!(h.iter().filter(|v| v.is_nan()).count(), 2);
        mark_no_data(&mut h, no_data(&Body::MARS));
        assert!(h[1].is_nan() && h[9].is_nan() && (h[8] - 800.0).abs() < 1e-6);
    }

    #[test]
    fn ellipsoid_heights_add_the_geoid() {
        // A tile over Paris: the geoid is some 40-50 m above the ellipsoid there
        let n = 1u32 << 10;
        let m = isard_geodesy::crs::mercator(2.35, 48.85);
        let tile = TileId::new(10, (m.x * f64::from(n)) as u32, (m.y * f64::from(n)) as u32);
        let mut h = vec![0f32; (TILE * TILE) as usize];

        to_ellipsoid(tile, &mut h);
        assert!(h.iter().all(|&v| v > 30.0 && v < 60.0), "{}", h[0]);
    }
}
