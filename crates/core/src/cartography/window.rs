//! The window of a raster in its own grid (a projected CRS's tiling, `cartography::grid`) over one tile of the
//! ground: what each of a few cells draws, the ground's fragments finding their tile through it.

use crate::raster::cache::Sample;
use crate::raster::page::MAX_LEVEL;
use crate::view::tiles::TileId;
use glam::DVec2;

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
mod tests;
