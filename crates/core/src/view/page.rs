//! Page table of a tile pool over an extent: for each cell of a fixed level, the deepest loaded tile covering it.
//! Layers draped on the relief look their altitudes up through it (`render::drape`). And the window of a raster in its
//! own grid over one tile of the ground (`window`): what each of a few cells draws, the ground's fragments finding
//! their tile through it.

use crate::view::tiles::TileId;
use glam::DVec2;

/// Largest side of the table, in cells: wider extents take a coarser level
pub const MAX_SIDE: u32 = 512;

/// Cells of the table: (slot, level, 1 if any) of the deepest tile at or above `level` covering each cell, rows from
/// the north
#[derive(Debug, PartialEq)]
pub struct Table {
    /// Tile level of the cells (a cell is a tile of that level)
    pub level: u8,
    /// Tile x and y of the first cell (north-west corner)
    pub first: (u32, u32),
    /// Cells across and down, each at least 1 and at most `MAX_SIDE`
    pub size: (u32, u32),
    /// `size.0 * size.1` cells, row after row: [slot, level, 1 if a tile covers it else 0, 0]
    pub cells: Vec<[u8; 4]>,
}

/// Finest level of a table (cells counted in u32)
const MAX_LEVEL: u8 = 30;

/// Builds the table of the Mercator extent `min`..`max` (corners in any order) from the tiles of a pool, finest level
/// `max_z`. Slots past 255 do not fit a cell: such tiles are left out (a coarser tile stands in).
#[must_use]
pub fn table(min: DVec2, max: DVec2, max_z: u8, tiles: impl Iterator<Item = (TileId, u16)>) -> Table {
    let (min, max) = (min.min(max), min.max(max));
    // NaN goes to 0 (`as` saturates)
    let cell = |m: f64, level: u8| (m.clamp(0.0, 1.0 - 1e-12) * f64::from(1u32 << level)) as u32;
    let mut level = max_z.min(MAX_LEVEL);
    let widest = |level: u8| {
        cell(max.x, level)
            .saturating_sub(cell(min.x, level))
            .max(cell(max.y, level).saturating_sub(cell(min.y, level)))
    };

    while level > 0 && widest(level) >= MAX_SIDE {
        level -= 1;
    }

    let first = (cell(min.x, level), cell(min.y, level));
    let size = (
        cell(max.x, level).saturating_sub(first.0) + 1,
        cell(max.y, level).saturating_sub(first.1) + 1,
    );
    let mut cells = vec![[0u8; 4]; (size.0 * size.1) as usize];
    // Coarse tiles first, finer ones painted over them
    let mut tiles: Vec<(TileId, u16)> = tiles.filter(|(tile, _)| tile.z <= level).collect();

    tiles.sort_by_key(|(tile, _)| tile.z);
    for (tile, slot) in tiles {
        let Ok(slot) = u8::try_from(slot) else { continue };
        let span = 1u32 << (level - tile.z);
        let (x0, y0) = (tile.x.saturating_mul(span), tile.y.saturating_mul(span));
        let (x1, y1) = (x0.saturating_add(span), y0.saturating_add(span));
        let (cx0, cx1) = (x0.max(first.0), x1.min(first.0 + size.0));
        let (cy0, cy1) = (y0.max(first.1), y1.min(first.1 + size.1));

        for y in cy0..cy1 {
            let row = ((y - first.1) * size.0) as usize;

            for x in cx0..cx1 {
                cells[row + (x - first.0) as usize] = [slot, tile.z, 1, 0];
            }
        }
    }

    Table {
        level,
        first,
        size,
        cells,
    }
}

/// The rows of a 3D tile's drape (a raster read through `cells`, a Mercator point to the cells of its page table): the
/// cells of the tile's `anchor` (ECEF) and their change by metre along the ECEF axes (central differences over a
/// metre), x then y, the mesh's offsets added in f32 as small numbers. Linear over the tile: Mercator's curvature puts
/// a point 500 m from the anchor some 2 cm off, 1 km away 9 cm
#[must_use]
pub fn drape_rows(cells: impl Fn(DVec2) -> DVec2, anchor: glam::DVec3) -> [f32; 8] {
    let at = |p: glam::DVec3| {
        let g = crate::body::geodesy::from_ecef(p);

        cells(crate::view::camera::mercator(g.x, g.y))
    };
    let d = |axis: glam::DVec3| (at(anchor + axis) - at(anchor - axis)) / 2.0;
    let (dx, dy, dz) = (d(glam::DVec3::X), d(glam::DVec3::Y), d(glam::DVec3::Z));
    let a = at(anchor);

    [dx.x, dy.x, dz.x, a.x, dx.y, dy.y, dz.y, a.y].map(|v| v as f32)
}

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
    pub cells: Vec<crate::raster::cache::Sample>,
}

/// The window over the footprint `min`..`max` (the grid's normalised units, corners in any order) at level `level`,
/// coarser while the footprint spans more than `WINDOW_SIDE` cells, each cell `sample`d (the raster's cache for that
/// tile); None for a footprint off the grid
#[must_use]
pub fn window(
    min: DVec2,
    max: DVec2,
    level: u8,
    mut sample: impl FnMut(TileId) -> crate::raster::cache::Sample,
) -> Option<Window> {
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
    let mut level = level.min(MAX_LEVEL);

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

    #[test]
    fn deepest_tile_wins() {
        // Extent inside tile 10/512/340, table at level 12
        let (min, max) = (DVec2::new(0.5001, 0.3321), DVec2::new(0.5009, 0.3323));
        let tiles = [
            (TileId::new(6, 32, 21), 7u16),
            (TileId::new(12, (0.5001 * 4096.0) as u32, (0.3321 * 4096.0) as u32), 3),
        ];
        let t = table(min, max, 12, tiles.into_iter());

        assert_eq!(t.level, 12);
        assert_eq!(t.size, (4, 2));
        assert_eq!(t.cells[0], [3, 12, 1, 0]);
        assert_eq!(t.cells[1], [7, 6, 1, 0]);
    }

    #[test]
    fn wide_extents_take_coarser_levels() {
        let t = table(DVec2::new(0.4, 0.3), DVec2::new(0.6, 0.35), 15, std::iter::empty());

        assert!(t.size.0 <= MAX_SIDE && t.size.1 <= MAX_SIDE, "{:?}", t.size);
        assert!(t.level < 15);
        assert!(t.cells.iter().all(|c| c[2] == 0));
    }

    #[test]
    fn finer_tiles_than_the_table_are_left_out() {
        let t = table(
            DVec2::new(0.0, 0.0),
            DVec2::new(0.9, 0.9),
            15,
            [(TileId::new(15, 0, 0), 1u16)].into_iter(),
        );

        assert!(t.level < 15);
        assert!(t.cells.iter().all(|c| c[2] == 0));
    }

    #[test]
    fn odd_inputs_do_not_panic() {
        // Corners swapped, NaN, a slot past 255, a level past 31
        let t = table(
            DVec2::new(0.6, 0.4),
            DVec2::new(0.5, 0.3),
            40,
            [(TileId::new(0, 0, 0), 300u16)].into_iter(),
        );

        assert!(t.cells.iter().all(|c| c[2] == 0));

        let t = table(DVec2::NAN, DVec2::NAN, 12, std::iter::empty());

        assert_eq!(t.size, (1, 1));
    }

    #[test]
    fn the_drape_rows_follow_mercator_within_centimetres_over_a_tile() {
        use crate::view::camera;
        use glam::DVec3;

        // A table at level 20 over Paris; points 500 m from the anchor (30 m up: a roof) and 1 km
        let n = f64::from(1u32 << 20);
        let anchor_m = camera::mercator(2.3522, 48.8566);
        let first = (anchor_m * n).floor() - DVec2::splat(8.0);
        let cells = |m: DVec2| m * n - first;
        let anchor = crate::body::geodesy::to_ecef(2.3522, 48.8566, 35.0);
        let rows = drape_rows(cells, anchor);
        let [east, north, up] = crate::body::geodesy::enu(2.3522, 48.8566);
        // Metres of a cell there
        let metres = 40_075_016.686 * 48.8566_f64.to_radians().cos() / n;
        let off = |offset: DVec3| {
            let p = offset.as_vec3();
            let linear = DVec2::new(
                f64::from(rows[0] * p.x + rows[1] * p.y + rows[2] * p.z + rows[3]),
                f64::from(rows[4] * p.x + rows[5] * p.y + rows[6] * p.z + rows[7]),
            );
            let g = crate::body::geodesy::from_ecef(anchor + offset);

            (linear - cells(camera::mercator(g.x, g.y))).length() * metres
        };

        assert!(off(north * 500.0 + up * 30.0) < 0.03);
        assert!(off(east * 500.0) < 0.03);
        assert!(off(north * 1000.0) < 0.1);
        assert!(off(DVec3::ZERO) < 1e-3);
    }

    use crate::raster::cache::Sample;

    /// A cache that has level 7's tile (3, 4) in slot 9, its parent in slot 2, nothing else
    fn cache(tile: TileId) -> Sample {
        let loaded = TileId::new(7, 3, 4);
        let parent = TileId::new(6, 1, 2);
        let ancestor = std::iter::successors(Some(tile), |t| t.parent()).find(|t| *t == loaded || *t == parent);

        match ancestor {
            Some(a) if a == loaded => Sample {
                front: Some((9, crate::raster::cache::crop(tile, a))),
                back: None,
                fade: 1.0,
            },
            Some(a) => Sample {
                front: Some((2, crate::raster::cache::crop(tile, a))),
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
}
