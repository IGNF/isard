//! A source's tiles past its deepest level (overzoom, as MapLibre does): a tile `d` levels deeper is cut from its tile
//! of the deepest level, its features' points scaled into its units. The one place of that arithmetic: the styles of a
//! tile (`styles`), and the former base's cut of the native application (`isard_core::cartography::vector_tiles::cut`).

use glam::DVec2;

/// Where a tile is among those of its source tile: `levels` deeper, at column and row `offset` among the
/// `2^levels × 2^levels` the source tile holds, `extent` tile units across both
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Deeper {
    /// Levels past the source tile's
    pub levels: u32,
    /// Its column and row among the source tile's children at that level
    pub offset: (u32, u32),
    /// Tile units across a tile
    pub extent: f64,
}

impl Deeper {
    /// A point of the source tile in this tile's units
    #[must_use]
    pub fn point(&self, [x, y]: [i32; 2]) -> DVec2 {
        let scale = f64::from(1u32 << self.levels.min(24));
        let origin = DVec2::new(f64::from(self.offset.0), f64::from(self.offset.1)) * self.extent;

        DVec2::new(f64::from(x), f64::from(y)) * scale - origin
    }

    /// Whether points of the source tile (a feature's, a part's) have a part in this tile: their bounds not outside it
    /// nor along its edge
    pub fn holds<'a>(&self, points: impl IntoIterator<Item = &'a [i32; 2]>) -> bool {
        let (min, max) = points
            .into_iter()
            .map(|&p| self.point(p))
            .fold((DVec2::INFINITY, DVec2::NEG_INFINITY), |(lo, hi), p| {
                (lo.min(p), hi.max(p))
            });

        max.x > 0.0 && max.y > 0.0 && min.x < self.extent && min.y < self.extent
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_deeper_tile_holds_the_points_scaled_into_it() {
        // One level deeper, the south-east quarter: (3000, 3000) of 4096 lands at (1904, 1904)
        let quarter = Deeper {
            levels: 1,
            offset: (1, 1),
            extent: 4096.0,
        };
        let part = [[3000, 3000], [3100, 3000], [3100, 3100]];

        assert_eq!(quarter.point(part[0]), DVec2::new(1904.0, 1904.0));
        assert!(quarter.holds(&part));
        assert!(
            !Deeper {
                offset: (0, 0),
                ..quarter
            }
            .holds(&part)
        );
        // Along its edge only: none of it
        assert!(!quarter.holds(&[[2048, 0], [2048, 4096]]));
    }
}
