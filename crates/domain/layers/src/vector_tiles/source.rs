//! A source of vector tiles as the engine streams it, and its tiles past its deepest level.
//!
//! - `VectorTileSource`: the source's tiles as a quadtree of `graphic_engine::spatial`, which
//!   `graphic_engine::streaming` traverses: one root, four children per tile down to the deepest level drawn, each
//!   node's key its level, column and row (`tile_key`, `key_tile`).
//! - `Deeper`: a tile past the source's deepest level (overzoom, as MapLibre does) is cut from its tile of the deepest
//!   level, its features' points scaled into its units. The one place of that arithmetic: the styles of a tile
//!   (`styles`), and the former base's cut of the native application (`isard_core::cartography::vector_tiles::cut`).

use glam::DVec2;
use isard_geodesy::body::Body;
use isard_graphic_engine::spatial::{HAS_CONTENT, Node};
use isard_graphic_engine::streaming::Source;

/// A tile is refined once it covers more than this on screen (CSS pixels): twice the 362 pixels of the ground's
/// tiles, as the vector tiles always were. The geometric error of a level is its tiles' size over this, so that the
/// streaming's threshold of one pixel gives the same rule
pub const REFINE_PIXELS: f64 = 724.0;
/// The deepest level a key holds (its column and row in 29 bits each)
pub const MAX_LEVEL: u8 = 29;
/// The deepest level a layer's tiles are cut at, past its source's deepest level (overzoom, as MapLibre does)
pub const OVERZOOM_LEVEL: u8 = 18;

/// The key of tile `z/x/y` in the tree: its level, column and row packed (`MAX_LEVEL` at most)
#[must_use]
pub fn tile_key(z: u8, x: u32, y: u32) -> u64 {
    (u64::from(z) << 58) | (u64::from(x) << 29) | u64::from(y)
}

/// The tile `z/x/y` of a key (`tile_key`)
#[must_use]
pub fn key_tile(key: u64) -> (u8, u32, u32) {
    let mask = (1 << 29) - 1;

    ((key >> 58) as u8, ((key >> 29) & mask) as u32, (key & mask) as u32)
}

/// The tile the tile of `key` is cut from (level, column, row): its own, or that of the source's deepest level
/// `max_zoom` past it
#[must_use]
pub fn source_tile(key: u64, max_zoom: u8) -> [u32; 3] {
    let (z, x, y) = key_tile(key);
    let d = z.saturating_sub(max_zoom);

    [u32::from(z - d), x >> d, y >> d]
}

/// A source's tiles as a quadtree: from level 0 down to `deepest` (past the source's own deepest level, cut from its
/// tiles), with content from `first_level` (above it the source has nothing to draw: no tile is downloaded)
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct VectorTileSource {
    /// The first level whose tiles have content
    pub first_level: u8,
    /// The deepest level of the tiles drawn
    pub deepest: u8,
}

impl VectorTileSource {
    /// The tiles of a source whose deepest level is `max_zoom`, with content from `first_level`: cut down to
    /// `OVERZOOM_LEVEL` past it
    #[must_use]
    pub fn new(first_level: u8, max_zoom: u8) -> Self {
        Self {
            first_level,
            deepest: max_zoom.max(OVERZOOM_LEVEL),
        }
    }

    /// Tile `z/x/y` as a node: its bounding sphere in Mercator (the world 0 to 1, the tree's origin at its corner), its
    /// geometric error, its content
    fn node(self, z: u8, x: u32, y: u32) -> Node {
        let size = 1.0 / f64::from(1u32 << z);
        let center = [f64::from(x) + 0.5, f64::from(y) + 0.5].map(|c| c * size);

        Node {
            key: tile_key(z, x, y),
            bounds: [
                center[0] as f32,
                center[1] as f32,
                0.0,
                (size * std::f64::consts::FRAC_1_SQRT_2) as f32,
            ],
            error: (size * Body::EARTH.circumference() / REFINE_PIXELS) as f32,
            flags: if z >= self.first_level { HAS_CONTENT } else { 0 },
        }
    }
}

impl Source for VectorTileSource {
    fn roots(&self, out: &mut Vec<Node>) {
        out.push(self.node(0, 0, 0));
    }

    /// Its four children, north-west, north-east, south-west, south-east; none at the deepest level
    fn children(&self, key: u64, out: &mut Vec<Node>) {
        let (z, x, y) = key_tile(key);

        if z >= self.deepest.min(MAX_LEVEL) {
            return;
        }

        for (dx, dy) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
            out.push(self.node(z + 1, 2 * x + dx, 2 * y + dy));
        }
    }
}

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
    fn a_tile_key_holds_its_level_column_and_row() {
        let deepest = (1u32 << 29) - 1;

        assert_eq!(key_tile(tile_key(18, 132_000, 90_000)), (18, 132_000, 90_000));
        assert_eq!(key_tile(tile_key(29, deepest, deepest)), (29, deepest, deepest));
    }

    #[test]
    fn the_tree_goes_four_children_per_tile_down_to_the_deepest_level_with_content_from_the_first() {
        let source = VectorTileSource {
            first_level: 2,
            deepest: 18,
        };
        let mut nodes = Vec::new();

        source.roots(&mut nodes);
        assert_eq!(nodes.len(), 1);
        assert_eq!(nodes[0].flags & HAS_CONTENT, 0);

        nodes.clear();
        source.children(tile_key(1, 1, 0), &mut nodes);
        assert_eq!(
            nodes.iter().map(|n| key_tile(n.key)).collect::<Vec<_>>(),
            [(2, 2, 0), (2, 3, 0), (2, 2, 1), (2, 3, 1)]
        );
        assert!(nodes.iter().all(|n| n.flags & HAS_CONTENT != 0));
        // A level's error: its size over the pixels of a refined tile, halved a level down
        assert!((f64::from(nodes[0].error) - Body::EARTH.circumference() / 4.0 / REFINE_PIXELS).abs() < 1.0);

        nodes.clear();
        source.children(tile_key(18, 0, 0), &mut nodes);
        assert_eq!(nodes.len(), 0);
    }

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
