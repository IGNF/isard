//! The relief's altitudes kept on the CPU until slice 14 moves them to `layers::relief`: the coarse copy of each
//! elevation tile in its source's pool (`Coarse`), what lifts the ground, the camera and the tiles' selection over the
//! relief (`altitude`, `height_range`, `tops`) and fills an elevation tile where its coverage stops
//! (`ancestor_heights`). Which tile is in which slot and what to draw and load is the streaming's
//! (`isard_graphic_engine::streaming`, `renderer::pages`).

use super::data::block_ranges;
use super::{CPU_HEIGHTS, RANGE_CELLS};
use isard_map::camera::tiles::TileId;
use std::collections::HashMap;

/// The copy of an elevation tile kept on the CPU, rows from the north
pub struct Coarse {
    /// Altitudes subsampled to `CPU_HEIGHTS`² (the mean of each block)
    pub heights: Box<[f32]>,
    /// Lowest and highest altitude of each block of a `RANGE_CELLS`² grid
    pub ranges: Box<[[f32; 2]]>,
}

impl From<Box<[f32]>> for Coarse {
    /// The subsampled altitudes alone, the ranges of their own blocks (the tests' tiles)
    fn from(heights: Box<[f32]>) -> Self {
        let ranges = block_ranges(&heights, CPU_HEIGHTS);

        Self { heights, ranges }
    }
}

/// The coarse copies of the elevation tiles of a relief's pool, by tile
pub struct Cache {
    /// Shallowest zoom of the source's tiles
    pub min_z: u8,
    /// Deepest zoom of the source's tiles
    pub max_z: u8,
    slots: HashMap<TileId, Coarse>,
}

impl Cache {
    /// No copy yet, for tiles of zoom `min_z` to `max_z`
    #[must_use]
    pub fn new(min_z: u8, max_z: u8) -> Self {
        Self {
            min_z,
            max_z,
            slots: HashMap::new(),
        }
    }

    /// Keeps the coarse copy of `tile`, just copied into the pool
    pub fn install(&mut self, tile: TileId, heights: Coarse) {
        self.slots.insert(tile, heights);
    }

    /// Lets go of the copy of `tile`, gone from the pool
    pub fn remove(&mut self, tile: TileId) {
        self.slots.remove(&tile);
    }

    /// Tiles with a copy
    #[must_use]
    pub fn len(&self) -> usize {
        self.slots.len()
    }

    /// No copy
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.slots.is_empty()
    }

    /// The nearest ancestor of a tile with its altitudes loaded, and their coarse copy: what goes on where the tile's
    /// coverage stops (`data::fill_no_data`)
    #[must_use]
    pub fn ancestor_heights(&self, tile: TileId) -> Option<(TileId, &[f32])> {
        let mut ancestor = tile.parent();

        while let Some(a) = ancestor {
            if let Some(coarse) = self.slots.get(&a) {
                return Some((a, &coarse.heights));
            }
            ancestor = a.parent();
        }

        None
    }

    /// Lowest and highest altitudes (metres) the ground may take over the Mercator extent `min`..`max`: those of the
    /// blocks of every elevation tile loaded over it (the ground may be drawn from any level), and of the blocks next
    /// to it (the ground is interpolated across them). 0 among them unless a loaded tile holds the whole extent and
    /// its next level's tile: the ground is flat where no tile is loaded, and drawn at most one level coarser
    #[must_use]
    pub fn height_range(&self, min: glam::DVec2, max: glam::DVec2) -> (f32, f32) {
        let cells = RANGE_CELLS as f64;
        let size = (max - min).max_element();
        let mut covered = false;
        let [lo, hi] = self
            .slots
            .iter()
            .fold([f32::INFINITY, f32::NEG_INFINITY], |range, (tile, coarse)| {
                let n = f64::from(1u32 << tile.z);
                let corner = glam::DVec2::new(f64::from(tile.x), f64::from(tile.y));
                // The extent in the tile's units (0 to 1 across it)
                let (start, end) = (min * n - corner, max * n - corner);

                // The extent in the tile's blocks, one more on each side
                let (first, last) = ((start * cells).floor() - 1.0, (end * cells).floor() + 1.0);

                if last.x < 0.0 || last.y < 0.0 || first.x >= cells || first.y >= cells {
                    return range;
                }
                covered |= start.min_element() >= 0.0 && end.max_element() <= 1.0 && 2.0 * size <= 1.0 / n;

                let (first, last) = (first.max(glam::DVec2::ZERO), last.min(glam::DVec2::splat(cells - 1.0)));

                (first.y as usize..=last.y as usize)
                    .flat_map(|y| (first.x as usize..=last.x as usize).map(move |x| y * RANGE_CELLS + x))
                    .filter_map(|k| coarse.ranges.get(k))
                    .fold(range, |[lo, hi], &[l, h]| [lo.min(l), hi.max(h)])
            });

        match (lo.is_finite() && hi.is_finite(), covered) {
            (false, _) => (0.0, 0.0),
            (true, true) => (lo, hi),
            (true, false) => (lo.min(0.0), hi.max(0.0)),
        }
    }

    /// The highest altitude (metres, times `scale`) of each elevation tile loaded, and of each of their ancestors the
    /// highest of those inside it (`ReliefTops`)
    #[must_use]
    pub fn tops(&self, scale: f32) -> HashMap<TileId, f32> {
        let mut tops: HashMap<TileId, f32> = HashMap::new();

        for (&tile, coarse) in &self.slots {
            let high = coarse.ranges.iter().map(|&[_, h]| h).fold(f32::NEG_INFINITY, f32::max) * scale;

            if high.is_finite() {
                for t in std::iter::successors(Some(tile), |t| t.parent()) {
                    let top = tops.entry(t).or_insert(high);

                    *top = top.max(high);
                }
            }
        }

        tops
    }

    /// Altitude (metres) at a Mercator point, from the finest elevation tile loaded there; None if none is
    #[must_use]
    pub fn altitude(&self, m: glam::DVec2) -> Option<f64> {
        if !m.is_finite() {
            return None;
        }

        // Across the antimeridian x wraps around the world (a point of another copy of the world), y stops at the
        // poles
        let m = glam::DVec2::new(m.x.rem_euclid(1.0), m.y).clamp(glam::DVec2::ZERO, glam::DVec2::splat(1.0 - 1e-9));

        for z in (self.min_z..=self.max_z).rev() {
            let n = f64::from(1u32 << z);
            let tile = TileId::new(z, (m.x * n) as u32, (m.y * n) as u32);
            let Some(heights) = self.slots.get(&tile).map(|coarse| &*coarse.heights) else {
                continue;
            };
            return Some(super::data::bilinear(heights, tile, m));
        }

        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn altitudes_come_from_the_finest_tile_bilinear() {
        let mut cache = Cache::new(0, 20);
        let (coarse, fine) = (TileId::new(2, 1, 1), TileId::new(3, 2, 2));
        let flat = vec![10.0; CPU_HEIGHTS * CPU_HEIGHTS].into_boxed_slice();
        // A slope along x in the fine tile
        let slope: Box<[f32]> = (0..CPU_HEIGHTS * CPU_HEIGHTS)
            .map(|k| (k % CPU_HEIGHTS) as f32)
            .collect();

        cache.install(coarse, flat.into());
        assert_eq!(cache.altitude(glam::DVec2::new(0.3, 0.3)), Some(10.0));
        cache.install(fine, slope.into());

        // The middle of the fine tile, between samples 15 and 16
        let h = cache.altitude(glam::DVec2::new(0.3125, 0.3125)).unwrap();

        assert!((h - 15.5).abs() < 1e-9, "{h}");
        // Elsewhere in the coarse tile
        assert_eq!(cache.altitude(glam::DVec2::new(0.4, 0.4)), Some(10.0));
        assert_eq!(cache.altitude(glam::DVec2::new(0.9, 0.9)), None);
    }

    #[test]
    fn height_ranges_hold_every_level_loaded_over_the_extent() {
        let mut cache = Cache::new(0, 20);
        let (coarse, fine) = (TileId::new(2, 1, 1), TileId::new(3, 2, 2));
        let flat: Box<[f32]> = vec![300.0; CPU_HEIGHTS * CPU_HEIGHTS].into_boxed_slice();
        // The fine tile rises along x, 0 to 31 m
        let slope: Box<[f32]> = (0..CPU_HEIGHTS * CPU_HEIGHTS)
            .map(|k| (k % CPU_HEIGHTS) as f32)
            .collect();
        // A small extent in the west of the fine tile
        let (min, max) = (glam::DVec2::new(0.251, 0.26), glam::DVec2::new(0.255, 0.264));

        // Nothing loaded: flat
        assert_eq!(cache.height_range(min, max), (0.0, 0.0));
        cache.install(fine, slope.into());
        // The fine tile's blocks there and next to them; 0 kept, no coarser tile holding it loaded
        let (lo, hi) = cache.height_range(min, max);

        assert_eq!(lo, 0.0);
        assert!(hi > 0.0 && hi < 16.0, "{hi}");
        cache.install(coarse, flat.into());
        // The coarse level too: up to 300 m
        assert_eq!(cache.height_range(min, max), (0.0, 300.0));
        // Elsewhere, over the coarse tile alone
        assert_eq!(
            cache.height_range(glam::DVec2::new(0.4, 0.4), glam::DVec2::new(0.401, 0.401)),
            (300.0, 300.0)
        );
    }

    #[test]
    fn altitudes_wrap_across_the_antimeridian() {
        let mut cache = Cache::new(0, 20);
        // Two tiles at the ends of the world, west at 100 m, east at 900 m
        let (west, east) = (TileId::new(3, 0, 3), TileId::new(3, 7, 3));

        cache.install(west, vec![100.0; CPU_HEIGHTS * CPU_HEIGHTS].into_boxed_slice().into());
        cache.install(east, vec![900.0; CPU_HEIGHTS * CPU_HEIGHTS].into_boxed_slice().into());

        let y = 3.5 / 8.0;

        // Just east of the antimeridian, on the next copy of the world: the western tile, not the eastern one
        assert_eq!(cache.altitude(glam::DVec2::new(1.01, y)), Some(100.0));
        // Just west of it, on the copy before
        assert_eq!(cache.altitude(glam::DVec2::new(-0.01, y)), Some(900.0));
        assert_eq!(cache.altitude(glam::DVec2::new(0.99, y)), Some(900.0));
        assert_eq!(cache.altitude(glam::DVec2::new(f64::NAN, y)), None);
        assert_eq!(cache.altitude(glam::DVec2::new(f64::INFINITY, y)), None);
    }
}
