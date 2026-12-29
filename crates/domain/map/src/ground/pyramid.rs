//! A tiled source's tiles as the engine streams them (`isard_graphic_engine::streaming`): a quadtree of Web Mercator
//! tiles, one root, four children per tile down to the source's deepest level, each node's key its level, column and
//! row (`crate::camera::tiles::tile_key`, `key_tile`), its geometric error its size over the pixels past which it
//! is refined. The rasters (`XyzSource`) and the vector tiles (`vector_tiles::source`) alike.

use crate::camera::tiles::{key_tile, tile_key};
use isard_geodesy::body::Body;
use isard_graphic_engine::spatial::{HAS_CONTENT, Node};
use isard_graphic_engine::streaming::Source;

/// The deepest level a key holds (its column and row in 29 bits each); the finest of the ground
/// and of the rasters drawn on it
pub const MAX_LEVEL: u8 = 29;
/// A raster tile is refined once it covers more than this on screen (CSS pixels): its tiles show between 181 and 362
/// pixels, 256-pixel images a little enlarged or reduced (√2 either
/// way of 256)
pub const RASTER_PIXELS: f64 = 362.0;
/// Side of a raster tile, pixels (`kept::SIDE`, an elevation tile's, as the images' calls take it)
pub const TILE: i32 = super::kept::SIDE as i32;

/// Tile `z/x/y` as a node: its bounding sphere in Mercator (the world 0 to 1, the tree's origin at its corner), its
/// geometric error (its size over `refine_pixels`, so that the streaming's threshold of one pixel refines it past
/// them), whether it has content
#[must_use]
pub fn tile_node((z, x, y): (u8, u32, u32), refine_pixels: f64, content: bool) -> Node {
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
        error: (size * Body::EARTH.circumference() / refine_pixels) as f32,
        flags: if content { HAS_CONTENT } else { 0 },
    }
}

/// The tiles of a raster source (images, altitudes) as a quadtree: from level 0 down to its deepest level, with
/// content from its first (above it the source has nothing: no tile is asked), refined past `refine_pixels`
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct XyzSource {
    /// The first level whose tiles have content
    pub first_level: u8,
    /// The deepest level of its tiles: a deeper view shows these enlarged
    pub deepest: u8,
    /// The size on screen past which a tile is refined (CSS pixels): `RASTER_PIXELS`, more for coarser tiles (the
    /// relief's)
    pub refine_pixels: f64,
}

impl Source for XyzSource {
    fn roots(&self, out: &mut Vec<Node>) {
        out.push(tile_node((0, 0, 0), self.refine_pixels, self.first_level == 0));
    }

    /// Its four children, north-west, north-east, south-west, south-east; none at the deepest level
    fn children(&self, key: u64, out: &mut Vec<Node>) {
        let (z, x, y) = key_tile(key);

        if z >= self.deepest.min(MAX_LEVEL) {
            return;
        }

        for (dx, dy) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
            out.push(tile_node(
                (z + 1, 2 * x + dx, 2 * y + dy),
                self.refine_pixels,
                z + 1 >= self.first_level,
            ));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_raster_s_tree_has_content_from_its_first_level_down_to_its_deepest() {
        let source = XyzSource {
            first_level: 3,
            deepest: 5,
            refine_pixels: RASTER_PIXELS,
        };
        let mut nodes = Vec::new();

        source.roots(&mut nodes);
        assert_eq!(nodes[0].flags & HAS_CONTENT, 0);
        nodes.clear();
        source.children(tile_key(2, 1, 1), &mut nodes);
        assert_eq!(
            nodes.iter().map(|n| key_tile(n.key)).collect::<Vec<_>>(),
            [(3, 2, 2), (3, 3, 2), (3, 2, 3), (3, 3, 3)]
        );
        assert!(nodes.iter().all(|n| n.flags & HAS_CONTENT != 0));
        nodes.clear();
        source.children(tile_key(5, 0, 0), &mut nodes);
        assert_eq!(nodes.len(), 0);
    }
}
