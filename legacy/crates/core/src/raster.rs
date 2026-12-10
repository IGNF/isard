//! What the base keeps of the raster tiles until their slices take it: what a layer's mask leaves of a tile (`mask`,
//! slice 15). Which tile is in which slot, what to draw and load is the streaming's
//! (`isard_graphic_engine::streaming`), the pool and its page table the renderer's (`renderer::pages`). The altitudes
//! are the relief's (`isard_layers::relief`). Pure logic, tested natively.

pub mod mask;

/// Side of a raster tile, pixels
pub const TILE: i32 = 256;
