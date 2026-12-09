//! The window of a raster in its own grid (a projected CRS's tiling, `cartography::grid`) over one tile of the
//! ground: what each of a few cells draws, the ground's fragments finding their tile through it.

use glam::DVec2;
use isard_graphic_engine::renderer::pages::MAX_TABLE_LEVEL;
use isard_graphic_engine::renderer::pages::Sample;
use isard_map::camera::tiles::TileId;

/// Most cells a window takes across and down: a ground tile and a tile of the grid are both about `tile_px` on screen,
/// a ground tile's footprint some 3 to 4 cells across (the meridians' convergence turning it a few degrees); 8 leaves
/// room for one level finer
pub const WINDOW_SIDE: u32 = 8;

/// Texels a cell of a window takes (`Window::texels`)
pub const CELL_TEXELS: usize = 3;

/// What a raster in its own grid draws over one tile of the ground: the cells of one level of the grid covering the
/// tile's footprint, each what the raster's cache gives for it (its tile or the deepest loaded ancestor, the stand-in
/// it fades in over). Rows from the north
#[derive(Debug, PartialEq)]
pub struct Window {
    /// Level of the cells (a cell is a tile of the grid at that level)
    pub level: u8,
    /// Tile x and y of the first cell (north-west corner)
    pub first: (u32, u32),
    /// Cells across and down, each 1 to `WINDOW_SIDE`
    pub size: (u32, u32),
    /// `size.0 * size.1` cells, row after row
    pub cells: Vec<Sample>,
}

/// The window over the footprint `min`..`max` (the grid's normalised units, corners in any order) at level `level`,
/// coarser while the footprint spans more than `WINDOW_SIDE` cells, each cell `sample`d (the raster's cache for that
/// tile); None for a footprint off the grid
#[must_use]
pub fn window(min: DVec2, max: DVec2, level: u8, mut sample: impl FnMut(TileId) -> Sample) -> Option<Window> {
    // Before min and max, which drop a NaN
    if !(min.is_finite() && max.is_finite()) {
        return None;
    }

    let (min, max) = (min.min(max), min.max(max));

    if max.x <= 0.0 || max.y <= 0.0 || min.x >= 1.0 || min.y >= 1.0 {
        return None;
    }

    let cell = |m: f64, level: u8| (m.clamp(0.0, 1.0 - 1e-12) * f64::from(1u32 << level)) as u32;
    let span = |level: u8| {
        (
            cell(max.x, level) - cell(min.x, level) + 1,
            cell(max.y, level) - cell(min.y, level) + 1,
        )
    };
    let mut level = level.min(MAX_TABLE_LEVEL);

    while level > 0 && {
        let (w, h) = span(level);

        w > WINDOW_SIDE || h > WINDOW_SIDE
    } {
        level -= 1;
    }

    let first = (cell(min.x, level), cell(min.y, level));
    let size = span(level);
    let cells = (0..size.1)
        .flat_map(|j| (0..size.0).map(move |i| (i, j)))
        .map(|(i, j)| sample(TileId::new(level, first.0 + i, first.1 + j)))
        .collect();

    Some(Window {
        level,
        first,
        size,
        cells,
    })
}

impl Window {
    /// Its cells for the GPU, `CELL_TEXELS` texels each, row after row: the front's slot (-1: none) and the place of
    /// the cell in its tile (u, v of its north-west corner, its side, 0 to 1); the stand-in's the same; the fade, 0, 0,
    /// 0. A fragment's place in its cell, 0 to 1, times the side plus the corner is its place in the tile's texture
    #[must_use]
    pub fn texels(&self) -> Vec<[f32; 4]> {
        let part = |slot: Option<(u16, [f32; 4])>| {
            slot.map_or([-1.0, 0.0, 0.0, 0.0], |(slot, uv)| {
                [f32::from(slot), uv[0], uv[1], uv[2] - uv[0]]
            })
        };

        self.cells
            .iter()
            .flat_map(|s| [part(s.front), part(s.back), [s.fade, 0.0, 0.0, 0.0]])
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cartography::grid::Grid;
    use crate::view::tiles::{Previous, select_lifted};
    use isard_geodesy::projection::Projection;
    use isard_map::camera::Camera;
    use isard_map::camera::tiles::ReliefTops;

    /// A cache that has level 7's tile (3, 4) in slot 9, its parent in slot 2, nothing else
    fn cache(tile: TileId) -> Sample {
        let loaded = TileId::new(7, 3, 4);
        let parent = TileId::new(6, 1, 2);
        let ancestor = std::iter::successors(Some(tile), |t| t.parent()).find(|t| *t == loaded || *t == parent);

        match ancestor {
            Some(a) if a == loaded => Sample {
                front: Some((
                    9,
                    isard_graphic_engine::renderer::pages::crop((tile.z, tile.x, tile.y), (a.z, a.x, a.y)),
                )),
                back: None,
                fade: 1.0,
            },
            Some(a) => Sample {
                front: Some((
                    2,
                    isard_graphic_engine::renderer::pages::crop((tile.z, tile.x, tile.y), (a.z, a.x, a.y)),
                )),
                back: None,
                fade: 1.0,
            },
            None => Sample::NONE,
        }
    }

    #[test]
    fn a_window_s_cells_are_what_the_cache_draws_its_tile_or_an_ancestor_standing_in() {
        // Level 8 over the footprint of level 7's tiles (3, 4) and (2, 4): 4 cells across, 2 down
        let (min, max) = (
            DVec2::new(2.0 / 128.0, 4.0 / 128.0),
            DVec2::new(3.99 / 128.0, 4.99 / 128.0),
        );
        let w = window(min, max, 8, cache).unwrap();

        assert_eq!((w.level, w.first, w.size), (8, (4, 8), (4, 2)));
        // (4, 8) at level 8 is the north-west quarter of (2, 4) at 7: its parent (1, 2) at 6 stands in
        assert_eq!(w.cells[0].front, Some((2, [0.0, 0.0, 0.25, 0.25])));
        // (6, 8) the north-west quarter of (3, 4), loaded
        assert_eq!(w.cells[2].front, Some((9, [0.0, 0.0, 0.5, 0.5])));
        assert_eq!(w.cells[7].front, Some((9, [0.5, 0.5, 1.0, 1.0])));
    }

    #[test]
    fn a_wide_footprint_takes_a_coarser_level_and_none_is_off_the_grid() {
        let w = window(DVec2::new(0.1, 0.1), DVec2::new(0.3, 0.2), 12, |_| Sample::NONE).unwrap();

        assert!(w.size.0 <= WINDOW_SIDE && w.size.1 <= WINDOW_SIDE);
        assert_eq!(w.level, 5);
        assert!(window(DVec2::new(1.1, 0.1), DVec2::new(1.3, 0.2), 12, |_| Sample::NONE).is_none());
        assert!(window(DVec2::new(f64::NAN, 0.1), DVec2::new(0.3, 0.2), 12, |_| Sample::NONE).is_none());
    }

    #[test]
    fn its_texels_give_each_cell_its_slot_and_place_in_its_tile() {
        let w = window(
            DVec2::new(4.0 / 256.0, 8.0 / 256.0),
            DVec2::new(4.5 / 256.0, 8.5 / 256.0),
            8,
            cache,
        )
        .unwrap();
        let texels = w.texels();

        assert_eq!(texels.len(), CELL_TEXELS);
        assert_eq!(texels[0], [2.0, 0.0, 0.0, 0.25]);
        assert_eq!(texels[1], [-1.0, 0.0, 0.0, 0.0]);
        assert_eq!(texels[2], [1.0, 0.0, 0.0, 0.0]);
    }

    /// The Géoplateforme's Lambert-93 sets (`2154_10cm_6_20`, `2154_5cm_6_22`…): one pyramid from (0, 12 000 000), its
    /// level 0's tile 209 715.2 m a pixel, 256 pixels
    fn lambert93() -> Grid {
        Grid::new(
            Projection::from_epsg(2154).unwrap(),
            DVec2::new(0.0, 12_000_000.0),
            209_715.2 * 256.0,
        )
    }

    /// A camera over Paris in a Lambert-93 view, 1280 × 720
    fn paris(zoom: f64, pitch: f64) -> Camera {
        let mut c = Camera::new(2.35, 48.85, zoom);

        c.width = 1280.0;
        c.height = 720.0;
        c.pitch = pitch;
        c.plane = Projection::from_epsg(2154);

        c
    }

    #[test]
    fn a_ground_tile_s_window_level_is_the_finest_of_the_plan_over_it() {
        let grid = lambert93();
        let c = paris(15.0, 60.0);
        let view = c.view();
        let plan: Vec<TileId> = grid
            .select(
                &view,
                (6, 20),
                362.0,
                f64::INFINITY,
                (&ReliefTops::default(), &Previous::default()),
            )
            .into_iter()
            .map(|s| s.tile)
            .collect();
        // The ground tile under the center: the one Mercator's selection draws there
        let m = view.center;
        let ground = select_lifted(
            &view,
            (0, 19),
            362.0,
            f64::INFINITY,
            (&ReliefTops::default(), &Previous::default()),
        );
        let under = ground
            .iter()
            .map(|s| s.tile)
            .find(|t| {
                let (a, b) = t.bounds();

                (a.x..b.x).contains(&m.x) && (a.y..b.y).contains(&m.y)
            })
            .unwrap();
        let footprint = grid.footprint(under).unwrap();
        let level = grid.finest_over(footprint, &plan).unwrap();
        let (min, max) = footprint;
        let w = window(min, max, level, |_| Sample::NONE).unwrap();

        // Near the center, the plan's tiles are about the ground tile's size: its window a few cells, at that level
        assert!((16..=18).contains(&level), "{level}");
        assert_eq!(w.level, level);
        assert!(
            w.size.0 <= 4 && w.size.1 <= 4,
            "{under:?} at level {level}: {:?}",
            w.size
        );
        assert_eq!(grid.finest_over((DVec2::splat(0.9), DVec2::splat(0.95)), &plan), None);
    }

    #[test]
    fn every_ground_tile_s_window_keeps_the_plan_s_level_flat_and_tilted() {
        let grid = lambert93();

        for (zoom, pitch) in [(15.0, 0.0), (15.0, 60.0), (12.0, 45.0), (17.5, 70.0)] {
            let view = paris(zoom, pitch).view();
            let none = (&ReliefTops::default(), &Previous::default());
            let plan: Vec<TileId> = grid
                .select(&view, (6, 20), 362.0, f64::INFINITY, none)
                .into_iter()
                .map(|s| s.tile)
                .collect();
            let ground = select_lifted(&view, (0, 19), 362.0, f64::INFINITY, none);
            let (mut kept, mut largest) = (0, 0);

            for s in &ground {
                let footprint = grid.footprint(s.tile).unwrap();
                let Some(level) = grid.finest_over(footprint, &plan) else {
                    continue;
                };
                let (min, max) = footprint;
                let w = window(min, max, level, |_| Sample::NONE).unwrap();

                kept += usize::from(w.level == level);
                largest = largest.max(w.size.0.max(w.size.1));
            }

            // Coarsened windows draw blurred: none expected
            assert_eq!(
                kept,
                ground.len(),
                "zoom {zoom} pitch {pitch}: {kept} of {} kept, {largest} cells at most",
                ground.len()
            );
        }
    }
}
