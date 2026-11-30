//! Cartography: the vector tiles' geometry made ready for the GPU moved to the target
//! (`isard_layers::vector_tiles::mesh`, re-exported here for the former base's callers). What stays here: the tiles
//! around the view the native application labels (`tiles_around`), until the vector tiles' traversal is ported.

use crate::view::camera::mercator;
use glam::DVec2;

/// Mercator points of interleaved coordinates, and the bounds of those that are numbers
pub use isard_graphic_engine::scene::{bounds, points};
pub use isard_layers::vector_tiles::mesh::*;

/// The tiles of level `z` in view, within a window around `center` (Mercator; a tilted view's bounds reach far), the
/// `max_tiles` nearest to the center first, as column and row (the SDK's `tilesAround`). `bounds` are the view's
/// (west, south, east, north, degrees); across the antimeridian the window's columns go on round the world, each tile
/// once
#[must_use]
pub fn tiles_around(z: u8, center: DVec2, bounds: [f64; 4], max_tiles: usize) -> Vec<(u32, u32)> {
    let n = f64::from(1u32 << z.min(30));
    let [west, south, east, north] = bounds;
    let tile = |lon: f64, lat: f64| (mercator(lon, lat) * n).floor();
    let (north_west, south_east) = (tile(west, north), tile(east, south));
    let c = center * n;
    let reach = (max_tiles as f64).sqrt().ceil() + 2.0;
    let (left, right) = (c.x.floor() - reach, c.x.floor() + reach);
    let (x0, x1) = if left < 0.0 || right > n - 1.0 {
        (left, right)
    } else {
        (left.max(north_west.x), right.min(south_east.x))
    };
    let (y0, y1) = (
        north_west.y.max(0.0).max(c.y.floor() - reach),
        south_east.y.min(n - 1.0).min(c.y.floor() + reach),
    );
    let mut wanted: Vec<(f64, f64)> = (y0 as i64..=y1 as i64)
        .flat_map(|y| (x0 as i64..=x1 as i64).map(move |x| (x as f64, y as f64)))
        .collect();
    let distance = |&(x, y): &(f64, f64)| (DVec2::new(x, y) + 0.5 - c).length();

    wanted.sort_by(|a, b| distance(a).total_cmp(&distance(b)));

    let mut seen = std::collections::HashSet::new();

    wanted
        .into_iter()
        .map(|(x, y)| (x.rem_euclid(n) as u32, y as u32))
        .filter(|tile| seen.insert(*tile))
        .take(max_tiles)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_tiles_around_come_nearest_first_within_the_view() {
        // Level 4, the center in tile (8, 5), a view over columns 8 to 10 and rows 4 to 6
        let center = DVec2::new(8.5, 5.5) / 16.0;
        let tiles = tiles_around(4, center, [0.0, 40.0, 45.0, 65.0], 9);

        assert_eq!(tiles[0], (8, 5));
        assert_eq!(tiles.len(), 9);
        assert!(
            tiles
                .iter()
                .all(|&(x, y)| (8..=10).contains(&x) && (4..=6).contains(&y)),
            "{tiles:?}"
        );
    }

    #[test]
    fn the_tiles_around_go_round_the_antimeridian_each_once() {
        // Level 2: the window from column -4 to 4 holds the whole world's columns
        let tiles = tiles_around(2, DVec2::new(0.01, 0.5), [-180.0, -85.0, 180.0, 85.0], 16);

        assert_eq!(tiles.len(), 16);
        assert!(tiles.contains(&(3, 1)) && tiles.contains(&(0, 2)));
    }
}
