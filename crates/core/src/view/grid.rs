//! The tiling of a projected plane: an OGC 2D tile matrix set in a projection a flat view draws (Lambert-93, the CC
//! zones, UTM…), its matrices halving from one level to the next from one origin, as the Géoplateforme's `2154_*` sets
//! are. Its tiles are `TileId`s of a quadtree over the normalised plane: level 0 one tile `side` metres across from the
//! top-left `origin`, `u` east and `v` south from 0 to 1. In a view whose plane is the grid's projection, a place of
//! the grid is an affine function of where it stands on the view's plane: a tile is a square there, drawn without
//! being reprojected.

use super::camera::{Plane, PlaneFrame, lon_lat};
use super::tiles::TileId;
use glam::DVec2;

/// A tile matrix set of a projected plane whose matrices halve from one origin
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Grid {
    /// The projection of its tiles
    pub plane: Plane,
    /// The top-left corner of its tiles (easting, northing, metres)
    pub origin: DVec2,
    /// The side of its level 0's one tile (metres): a tile of level `z` is `side / 2^z` across
    pub side: f64,
}

impl Grid {
    /// The grid of a projection, its top-left `origin` and its level 0's tile `side` (metres)
    #[must_use]
    pub fn new(plane: Plane, origin: DVec2, side: f64) -> Self {
        Self { plane, origin, side }
    }

    /// The normalised place (`u` east, `v` south, level 0's tile from 0 to 1) of an easting and northing
    #[must_use]
    pub fn normalised(&self, metres: DVec2) -> DVec2 {
        DVec2::new(metres.x - self.origin.x, self.origin.y - metres.y) / self.side
    }

    /// The easting and northing of a normalised place
    #[must_use]
    pub fn metres(&self, u: DVec2) -> DVec2 {
        DVec2::new(self.origin.x + u.x * self.side, self.origin.y - u.y * self.side)
    }

    /// The normalised place of a Mercator point (0 to 1, y south)
    #[must_use]
    pub fn from_mercator(&self, m: DVec2) -> DVec2 {
        let g = lon_lat(m);

        self.normalised(self.plane.forward(g.x, g.y))
    }

    /// The Mercator point of a normalised place
    #[must_use]
    pub fn to_mercator(&self, u: DVec2) -> DVec2 {
        let g = self.plane.inverse(self.metres(u));

        super::camera::mercator(g.x, g.y)
    }

    /// The tile of level `z` holding a normalised place; None out of the grid
    #[must_use]
    pub fn tile_at(&self, u: DVec2, z: u8) -> Option<TileId> {
        let n = f64::from(1u32 << z);
        let (x, y) = ((u.x * n).floor(), (u.y * n).floor());

        (x >= 0.0 && y >= 0.0 && x < n && y < n).then(|| TileId::new(z, x as u32, y as u32))
    }

    /// Whether a view's plane is the grid's projection: its tiles then squares on the plane, drawn as they are
    #[must_use]
    pub fn is_native_in(&self, frame: Option<&PlaneFrame>) -> bool {
        frame.is_some_and(|f| f.plane() == self.plane)
    }

    /// The affine map from the normalised grid to a view's plane whose projection is the grid's (pixels, x east, y
    /// south, from the view's center): `p = u * scale + offset`, the same scale on both axes. None for another plane
    #[must_use]
    pub fn on_plane(&self, frame: &PlaneFrame) -> Option<(f64, DVec2)> {
        if frame.plane() != self.plane {
            return None;
        }

        let ppm = frame.pixels_per_metre();
        let center = frame.center();

        Some((
            self.side * ppm,
            DVec2::new(self.origin.x - center.x, center.y - self.origin.y) * ppm,
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::view::camera::{Conic, mercator};

    /// The Géoplateforme's Lambert-93 sets (`2154_10cm_6_20`, `2154_5cm_6_22`…): one pyramid from (0, 12 000 000), its
    /// level 0's tile 209 715.2 m a pixel, 256 pixels
    fn lambert93() -> Grid {
        Grid::new(
            Plane::Conic(Conic::from_epsg(2154).unwrap()),
            DVec2::new(0.0, 12_000_000.0),
            209_715.2 * 256.0,
        )
    }

    #[test]
    fn the_pantheon_falls_in_its_lambert_93_tile() {
        let grid = lambert93();
        // The Panthéon, Paris: X 652 017.553 m, Y 6 860 884.965 m in Lambert-93 (PROJ's cs2cs)
        let u = grid.from_mercator(mercator(2.346_177, 48.846_222));
        let metres = grid.metres(u);

        assert!(
            metres.distance(DVec2::new(652_017.553, 6_860_884.965)) < 0.01,
            "{metres}"
        );

        // Level 19: 0.4 m a pixel, 102.4 m a tile
        let tile = grid.tile_at(u, 19).unwrap();

        assert_eq!(
            (tile.x, tile.y),
            ((652_017.553 / 102.4) as u32, ((12e6 - 6_860_884.965) / 102.4) as u32)
        );
        assert_eq!(grid.tile_at(DVec2::new(-0.1, 0.5), 3), None);
    }

    #[test]
    fn a_place_of_the_grid_is_where_the_view_puts_it_on_its_plane() {
        let grid = lambert93();

        for (center, zoom) in [((2.35, 48.85), 15.0), ((5.72, 45.19), 11.0), ((-1.55, 47.22), 8.0)] {
            let frame = PlaneFrame::new(grid.plane, mercator(center.0, center.1), 512.0 * 2f64.powf(zoom));
            let (scale, offset) = grid.on_plane(&frame).unwrap();

            for (lon, lat) in [(center.0, center.1), (center.0 + 0.3, center.1 - 0.2), (2.0, 46.5)] {
                let m = mercator(lon, lat);
                let p = grid.from_mercator(m) * scale + offset;

                assert!(
                    p.distance(frame.offset(m)) < 1e-3,
                    "{lon} {lat}: {p} {}",
                    frame.offset(m)
                );
            }
        }
    }

    #[test]
    fn a_tile_is_a_square_on_the_plane_and_comes_back_from_mercator() {
        let grid = lambert93();
        let frame = PlaneFrame::new(grid.plane, mercator(2.35, 48.85), 512.0 * 2f64.powi(14));
        let (scale, _) = grid.on_plane(&frame).unwrap();
        let tile = grid.tile_at(grid.from_mercator(mercator(2.35, 48.85)), 18).unwrap();
        let (min, max) = tile.bounds();

        // 204.8 m a tile at level 18, the same pixels both ways
        assert!(((max.x - min.x) * scale - 204.8 * frame.pixels_per_metre()).abs() < 1e-9);
        assert!(((max.y - min.y) * scale - 204.8 * frame.pixels_per_metre()).abs() < 1e-9);

        let corner = grid.to_mercator(min);

        assert!(grid.from_mercator(corner).distance(min) < 1e-12);
    }

    #[test]
    fn another_plane_is_not_the_grid_s() {
        let grid = lambert93();
        let cc49 = PlaneFrame::new(
            Plane::Conic(Conic::from_epsg(3949).unwrap()),
            mercator(2.35, 48.85),
            1e6,
        );

        assert!(grid.on_plane(&cc49).is_none());
        assert!(!grid.is_native_in(Some(&cc49)));
        assert!(!grid.is_native_in(None));
    }
}
