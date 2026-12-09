//! What the base keeps of the raster tiles until their slices take it: the relief's altitudes kept on the CPU
//! (`cache`, slice 14) and the coarse copy of an elevation tile (`data`), what a layer's mask leaves of a tile
//! (`mask`, slice 15). Which tile is in which slot, what to draw and load is the streaming's
//! (`isard_graphic_engine::streaming`), the pool and its page table the renderer's (`renderer::pages`). The altitudes
//! themselves are the relief's (`relief`). Pure logic, tested natively.

pub mod cache;
pub mod data;
pub mod mask;

/// Side of a raster tile, pixels
pub const TILE: i32 = 256;
/// Side of the copy of an elevation tile kept on the CPU, to know the altitude under a point
pub const CPU_HEIGHTS: usize = 32;
/// Side of the grid of lowest and highest altitudes kept on the CPU for an elevation tile (blocks of 32 pixels): how
/// high the ground may stand over an area (`Cache::height_range`)
pub const RANGE_CELLS: usize = 8;
