//! The copy of each elevation tile kept on the CPU (`KeptTile`), and what the map reads of them without waiting for
//! the GPU (`KeptAltitudes`): the altitude under a point (the camera, `elevationAt`, what stands on the ground), the
//! range of altitudes over an extent, the lowest and highest ground of each tile for the tiles' selection over the relief
//! (`ReliefTops`), the ancestor a tile's no-data is filled from.

use crate::camera::tiles::TileId;
use glam::DVec2;
use std::collections::HashMap;

/// Side of an elevation tile, altitudes
pub const SIDE: usize = 256;
/// Side of the copy of an elevation tile kept on the CPU, to know the altitude under a point
pub const KEPT_SIDE: usize = 32;
/// Side of the grid of lowest and highest altitudes kept for an elevation tile (blocks of 32 pixels): how high the
/// ground may stand over an area (`KeptAltitudes::height_range`)
pub const RANGE_CELLS: usize = 8;

/// Tiles whose lowest and highest ground is remembered, their ancestors counted (some 20 bytes each): past it, only
/// those of the tiles still in the pool are
const KNOWN_TILES: usize = 4096;

/// How low and how high the ground of a tile goes (metres), as far as the tiles loaded once tell. It is remembered
/// after a tile leaves the pool: forgotten, a tile left out of view by its own ground would be back in view by its
/// parent's, loaded again, left out again, without end
struct Ground {
    low: f32,
    high: f32,
    /// The tile itself was loaded, not only finer ones inside it
    whole: bool,
}

/// Adds what the copy `kept` of `tile` tells of its ground, and of its ancestors'
fn learn(ground: &mut HashMap<TileId, Ground>, tile: TileId, kept: &KeptTile) {
    let (low, high) = kept
        .ranges
        .iter()
        .fold((f32::INFINITY, f32::NEG_INFINITY), |(low, high), &[l, h]| {
            (low.min(l), high.max(h))
        });

    if !low.is_finite() || !high.is_finite() {
        return;
    }
    for t in std::iter::successors(Some(tile), |t| t.parent()) {
        let known = ground.entry(t).or_insert(Ground {
            low,
            high,
            whole: false,
        });

        known.low = known.low.min(low);
        known.high = known.high.max(high);
        known.whole |= t == tile;
    }
}

/// The copy of an elevation tile kept on the CPU, rows from the north
pub struct KeptTile {
    /// Altitudes subsampled to `KEPT_SIDE`² (the mean of each block)
    pub heights: Box<[f32]>,
    /// Lowest and highest altitude of each block of a `RANGE_CELLS`² grid
    pub ranges: Box<[[f32; 2]]>,
}

impl From<Box<[f32]>> for KeptTile {
    /// The subsampled altitudes alone, the ranges of their own blocks (the tests' tiles)
    fn from(heights: Box<[f32]>) -> Self {
        let ranges = block_ranges(&heights, KEPT_SIDE);

        Self { heights, ranges }
    }
}

/// The kept copies of the elevation tiles of a relief's pool, by tile
pub struct KeptAltitudes {
    /// Shallowest zoom of the source's tiles
    pub min_z: u8,
    /// Deepest zoom of the source's tiles
    pub max_z: u8,
    slots: HashMap<TileId, KeptTile>,
    /// The ground of the tiles loaded once
    ground: HashMap<TileId, Ground>,
}

impl KeptAltitudes {
    /// No copy yet, for tiles of zoom `min_z` to `max_z`
    #[must_use]
    pub fn new(min_z: u8, max_z: u8) -> Self {
        Self {
            min_z,
            max_z,
            slots: HashMap::new(),
            ground: HashMap::new(),
        }
    }

    /// Keeps the copy `heights` of `tile`, whose altitudes just went into the relief's pool
    pub fn install(&mut self, tile: TileId, heights: KeptTile) {
        if self.ground.len() >= KNOWN_TILES {
            self.ground.clear();
            for (&tile, kept) in &self.slots {
                learn(&mut self.ground, tile, kept);
            }
        }
        learn(&mut self.ground, tile, &heights);
        self.slots.insert(tile, heights);
    }

    /// Lets go of the copy of `tile`, gone from the pool; how low and how high its ground goes stays known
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

    /// The nearest ancestor of a tile with its altitudes loaded, and their kept copy: what goes on where the tile's
    /// coverage stops (`altitudes::fill_no_data`)
    #[must_use]
    pub fn ancestor_heights(&self, tile: TileId) -> Option<(TileId, &[f32])> {
        let mut ancestor = tile.parent();

        while let Some(a) = ancestor {
            if let Some(kept) = self.slots.get(&a) {
                return Some((a, &kept.heights));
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
    pub fn height_range(&self, min: DVec2, max: DVec2) -> (f32, f32) {
        let cells = RANGE_CELLS as f64;
        let size = (max - min).max_element();
        let mut covered = false;
        let [lo, hi] = self
            .slots
            .iter()
            .fold([f32::INFINITY, f32::NEG_INFINITY], |range, (tile, kept)| {
                let n = f64::from(1u32 << tile.z);
                let corner = DVec2::new(f64::from(tile.x), f64::from(tile.y));
                // The extent in the tile's units (0 to 1 across it)
                let (start, end) = (min * n - corner, max * n - corner);

                // The extent in the tile's blocks, one more on each side
                let (first, last) = ((start * cells).floor() - 1.0, (end * cells).floor() + 1.0);

                if last.x < 0.0 || last.y < 0.0 || first.x >= cells || first.y >= cells {
                    return range;
                }
                covered |= start.min_element() >= 0.0 && end.max_element() <= 1.0 && 2.0 * size <= 1.0 / n;

                let (first, last) = (first.max(DVec2::ZERO), last.min(DVec2::splat(cells - 1.0)));

                (first.y as usize..=last.y as usize)
                    .flat_map(|y| (first.x as usize..=last.x as usize).map(move |x| y * RANGE_CELLS + x))
                    .filter_map(|k| kept.ranges.get(k))
                    .fold(range, |[lo, hi], &[l, h]| [lo.min(l), hi.max(h)])
            });

        match (lo.is_finite() && hi.is_finite(), covered) {
            (false, _) => (0.0, 0.0),
            (true, true) => (lo, hi),
            (true, false) => (lo.min(0.0), hi.max(0.0)),
        }
    }

    /// The highest altitude (metres, times `scale`) of each elevation tile loaded once, and of each of their ancestors
    /// the highest of those inside it (`ReliefTops`)
    #[must_use]
    pub fn tops(&self, scale: f32) -> HashMap<TileId, f32> {
        self.ground
            .iter()
            .map(|(&tile, ground)| (tile, ground.high * scale))
            .collect()
    }

    /// The lowest altitude (metres, times `scale`) of each elevation tile loaded once, or of a finer one inside it if
    /// lower. A tile never loaded has none, even with finer ones loaded inside it: the rest of its ground is not known
    #[must_use]
    pub fn lows(&self, scale: f32) -> HashMap<TileId, f32> {
        self.ground
            .iter()
            .filter(|(_, ground)| ground.whole)
            .map(|(&tile, ground)| (tile, ground.low * scale))
            .collect()
    }

    /// Altitude (metres) at a Mercator point, from the finest elevation tile loaded there; None if none is. Near the
    /// tile's edge its neighbours are read too, as `MapLibre` does (`DEMData.backfillBorder`): no step from a tile to the
    /// next on a slope. A neighbour not loaded at that level leaves the tile's own edge
    #[must_use]
    pub fn altitude(&self, m: DVec2) -> Option<f64> {
        if !m.is_finite() {
            return None;
        }

        // Across the antimeridian x wraps around the world (a point of another copy of the world), y stops at the
        // poles
        let m = DVec2::new(m.x.rem_euclid(1.0), m.y).clamp(DVec2::ZERO, DVec2::splat(1.0 - 1e-9));

        for z in (self.min_z..=self.max_z).rev() {
            let n = f64::from(1u32 << z);
            let tile = TileId::new(z, (m.x * n) as u32, (m.y * n) as u32);
            let Some(heights) = self.slots.get(&tile).map(|kept| &*kept.heights) else {
                continue;
            };
            let side = KEPT_SIDE as i32;

            return Some(interpolate(tile, m, |x, y| {
                let beside = |v: i32| i32::from(v >= side) - i32::from(v < 0);
                let (dx, dy) = (beside(x), beside(y));
                let kept = if (dx, dy) == (0, 0) {
                    Some(heights)
                } else {
                    // Past the last column, the first: the world goes round
                    let column = (tile.x + n as u32).wrapping_add_signed(dx) % n as u32;

                    tile.y
                        .checked_add_signed(dy)
                        .and_then(|row| self.slots.get(&TileId::new(z, column, row)))
                        .map(|kept| &*kept.heights)
                };

                match kept {
                    Some(kept) => sample(kept, x - dx * side, y - dy * side),
                    None => sample(heights, x, y),
                }
            }));
        }

        None
    }
}

/// Altitude at a Mercator point of `tile` from its kept copy alone (`KEPT_SIDE`² altitudes, rows from the north):
/// bilinear, the samples at the cell centers, the edge's one past them
#[must_use]
pub fn bilinear(kept: &[f32], tile: TileId, m: DVec2) -> f64 {
    interpolate(tile, m, |x, y| sample(kept, x, y))
}

/// The altitude of column `x` and row `y` of a kept copy, the edge's outside it
fn sample(kept: &[f32], x: i32, y: i32) -> f64 {
    let within = |v: i32| v.clamp(0, KEPT_SIDE as i32 - 1) as usize;

    f64::from(kept[within(y) * KEPT_SIDE + within(x)])
}

/// Bilinear interpolation at a Mercator point of `tile` between the four altitudes around it, given by `at` from their
/// column and row in the tile's kept copy (-1 or `KEPT_SIDE` in the tile beside it)
fn interpolate(tile: TileId, m: DVec2, at: impl Fn(i32, i32) -> f64) -> f64 {
    let n = f64::from(1u32 << tile.z);
    let p = (m * n - DVec2::new(f64::from(tile.x), f64::from(tile.y))) * KEPT_SIDE as f64 - 0.5;
    let (i, f) = (p.floor(), p - p.floor());
    let (x, y) = (i.x as i32, i.y as i32);
    let top = at(x, y) * (1.0 - f.x) + at(x + 1, y) * f.x;
    let bottom = at(x, y + 1) * (1.0 - f.x) + at(x + 1, y + 1) * f.x;

    top * (1.0 - f.y) + bottom * f.y
}

/// The copy of an elevation tile kept on the CPU (`KeptTile`): its altitudes subsampled, and the lowest and highest
/// altitude of each block of its `RANGE_CELLS`² grid
#[must_use]
pub fn kept_tile(heights: &[f32]) -> KeptTile {
    KeptTile {
        heights: subsample(heights),
        ranges: block_ranges(heights, SIDE),
    }
}

/// The lowest and highest altitude of each block of the `RANGE_CELLS`² grid over a square of altitudes `side` across,
/// rows from the north
fn block_ranges(heights: &[f32], side: usize) -> Box<[[f32; 2]]> {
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

/// `KEPT_SIDE`² altitudes out of a full 256 × 256 grid: the mean of each block
#[must_use]
pub fn subsample(heights: &[f32]) -> Box<[f32]> {
    let block = SIDE / KEPT_SIDE;
    let mut out = vec![0f32; KEPT_SIDE * KEPT_SIDE];

    for (k, value) in out.iter_mut().enumerate() {
        let (bx, by) = (k % KEPT_SIDE * block, k / KEPT_SIDE * block);
        let sum: f32 = (0..block)
            .flat_map(|y| (0..block).map(move |x| heights[(by + y) * SIDE + bx + x]))
            .sum();

        *value = sum / (block * block) as f32;
    }

    out.into_boxed_slice()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn altitudes_come_from_the_finest_tile_bilinear() {
        let mut cache = KeptAltitudes::new(0, 20);
        let (coarse, fine) = (TileId::new(2, 1, 1), TileId::new(3, 2, 2));
        let flat = vec![10.0; KEPT_SIDE * KEPT_SIDE].into_boxed_slice();
        // A slope along x in the fine tile
        let slope: Box<[f32]> = (0..KEPT_SIDE * KEPT_SIDE).map(|k| (k % KEPT_SIDE) as f32).collect();

        cache.install(coarse, flat.into());
        assert_eq!(cache.altitude(DVec2::new(0.3, 0.3)), Some(10.0));
        cache.install(fine, slope.into());

        // The middle of the fine tile, between samples 15 and 16
        let h = cache.altitude(DVec2::new(0.3125, 0.3125)).unwrap();

        assert!((h - 15.5).abs() < 1e-9, "{h}");
        // Elsewhere in the coarse tile
        assert_eq!(cache.altitude(DVec2::new(0.4, 0.4)), Some(10.0));
        assert_eq!(cache.altitude(DVec2::new(0.9, 0.9)), None);
    }

    #[test]
    fn height_ranges_hold_every_level_loaded_over_the_extent() {
        let mut cache = KeptAltitudes::new(0, 20);
        let (coarse, fine) = (TileId::new(2, 1, 1), TileId::new(3, 2, 2));
        let flat: Box<[f32]> = vec![300.0; KEPT_SIDE * KEPT_SIDE].into_boxed_slice();
        // The fine tile rises along x, 0 to 31 m
        let slope: Box<[f32]> = (0..KEPT_SIDE * KEPT_SIDE).map(|k| (k % KEPT_SIDE) as f32).collect();
        // A small extent in the west of the fine tile
        let (min, max) = (DVec2::new(0.251, 0.26), DVec2::new(0.255, 0.264));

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
            cache.height_range(DVec2::new(0.4, 0.4), DVec2::new(0.401, 0.401)),
            (300.0, 300.0)
        );
    }

    #[test]
    fn a_slope_goes_on_from_a_tile_to_the_next() {
        let mut cache = KeptAltitudes::new(0, 20);
        let side = KEPT_SIDE as f64;
        // One metre a column and ten a row, over the four tiles around the middle of the world
        let slope = |x: u32, y: u32| -> Box<[f32]> {
            (0..KEPT_SIDE * KEPT_SIDE)
                .map(|k| {
                    (x as usize * KEPT_SIDE + k % KEPT_SIDE + 10 * (y as usize * KEPT_SIDE + k / KEPT_SIDE)) as f32
                })
                .collect()
        };
        let at = |column: f64, row: f64| DVec2::new(column + 0.5, row + 0.5) / (4.0 * side);
        let edge = 2.0 * side - 0.5;

        cache.install(TileId::new(2, 1, 1), slope(1, 1).into());
        // Alone, the tile's last column and row to its edge
        assert_eq!(cache.altitude(at(edge - 0.1, 40.0)), Some(63.0 + 400.0));

        for (x, y) in [(2, 1), (1, 2), (2, 2)] {
            cache.install(TileId::new(2, x, y), slope(x, y).into());
        }

        for (column, row) in [
            (edge, 40.0),
            (edge - 0.3, 40.0),
            (edge + 0.3, 40.0),
            (40.0, edge + 0.2),
            (edge, edge),
        ] {
            let h = cache.altitude(at(column, row)).unwrap();

            assert!((h - column - 10.0 * row).abs() < 1e-6, "{column}, {row}: {h}");
        }
    }

    #[test]
    fn altitudes_wrap_across_the_antimeridian() {
        let mut cache = KeptAltitudes::new(0, 20);
        // Two tiles at the ends of the world, west at 100 m, east at 900 m
        let (west, east) = (TileId::new(3, 0, 3), TileId::new(3, 7, 3));

        cache.install(west, vec![100.0; KEPT_SIDE * KEPT_SIDE].into_boxed_slice().into());
        cache.install(east, vec![900.0; KEPT_SIDE * KEPT_SIDE].into_boxed_slice().into());

        let y = 3.5 / 8.0;

        // Just east of the antimeridian, on the next copy of the world: the western tile, not the eastern one
        assert_eq!(cache.altitude(DVec2::new(1.01, y)), Some(100.0));
        // Just west of it, on the copy before
        assert_eq!(cache.altitude(DVec2::new(-0.01, y)), Some(900.0));
        assert_eq!(cache.altitude(DVec2::new(0.99, y)), Some(900.0));
        // On it, halfway between them
        assert_eq!(cache.altitude(DVec2::new(1.0, y)), Some(500.0));
        assert_eq!(cache.altitude(DVec2::new(f64::NAN, y)), None);
        assert_eq!(cache.altitude(DVec2::new(f64::INFINITY, y)), None);
    }

    #[test]
    fn subsampling_averages_blocks() {
        let size = SIDE;
        let heights: Vec<f32> = (0..size * size).map(|k| (k % size / 8) as f32).collect();
        let s = subsample(&heights);

        assert_eq!(s.len(), KEPT_SIDE * KEPT_SIDE);
        // Columns of 8 pixels of the same value: each block keeps it
        assert_eq!(s[0], 0.0);
        assert_eq!(s[5], 5.0);
        assert_eq!(s[KEPT_SIDE + 7], 7.0);
    }

    #[test]
    fn the_coarse_copy_keeps_the_lowest_and_highest_of_each_block() {
        let size = SIDE;
        // A single peak and a single pit, which the means smooth out
        let mut heights = vec![100f32; size * size];

        heights[3 * size + 5] = 900.0;
        heights[200 * size + 250] = -20.0;

        let c = kept_tile(&heights);

        assert_eq!(c.ranges.len(), RANGE_CELLS * RANGE_CELLS);
        assert_eq!(c.ranges[0], [100.0, 900.0]);
        assert_eq!(c.ranges[6 * RANGE_CELLS + 7], [-20.0, 100.0]);
        assert_eq!(c.ranges[1], [100.0, 100.0]);
        assert!(c.heights[0] < 900.0);
    }

    #[test]
    fn a_tile_loaded_is_as_low_as_the_finer_ones_inside_it_and_one_not_loaded_has_no_lowest() {
        let flat = |height: f32| KeptTile::from(vec![height; KEPT_SIDE * KEPT_SIDE].into_boxed_slice());
        let mut kept = KeptAltitudes::new(0, 14);
        let top = TileId::new(8, 130, 90);
        let between = top.children()[2];
        let valley = between.children()[1];

        kept.install(top, flat(900.0));
        kept.install(valley, flat(400.0));

        assert_eq!(kept.lows(1.5), HashMap::from([(top, 600.0), (valley, 600.0)]));
    }

    #[test]
    fn a_tile_s_ground_stays_known_once_the_tile_is_let_go() {
        let flat = |height: f32| KeptTile::from(vec![height; KEPT_SIDE * KEPT_SIDE].into_boxed_slice());
        let mut kept = KeptAltitudes::new(0, 14);
        let parent = TileId::new(8, 130, 90);
        let plateau = parent.children()[2];

        kept.install(parent, flat(300.0));
        kept.install(plateau, flat(1200.0));

        let (tops, lows) = (kept.tops(1.0), kept.lows(1.0));

        kept.remove(plateau);
        assert_eq!((kept.tops(1.0), kept.lows(1.0)), (tops, lows));
        assert_eq!(kept.lows(1.0)[&plateau], 1200.0);
    }

    #[test]
    fn the_ground_remembered_is_bounded() {
        let flat = |height: f32| KeptTile::from(vec![height; KEPT_SIDE * KEPT_SIDE].into_boxed_slice());
        let mut kept = KeptAltitudes::new(0, 14);
        let first = TileId::new(14, 0, 0);

        kept.install(first, flat(100.0));
        for x in 1..6000 {
            let tile = TileId::new(14, x, 0);

            kept.install(tile, flat(100.0));
            kept.remove(tile);
        }
        assert!(kept.tops(1.0).len() <= KNOWN_TILES + 15);
        assert!(kept.lows(1.0).contains_key(&first), "still in the pool");
    }
}
