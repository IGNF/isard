//! Cartography: the basemaps (the vector tiles are the target's, `isard_layers::vector_tiles`, the labels
//! `isard_layers::labels`'): a projected CRS's own tiling (`grid`) and the window of a raster in that grid over a tile of the ground (`window`). The raster tiles' pool is the base's
//! (`raster`), the relief's altitudes the relief's.

pub mod grid;
pub mod window;
