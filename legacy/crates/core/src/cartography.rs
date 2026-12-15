//! Cartography: the basemaps. The tiles around the view the native application labels (`vector_tiles`; the vector
//! tiles' geometry is the target's, `isard_layers::vector_tiles`), the labels (`symbols`; their glyphs are `isard_layers::labels::glyphs`'),
//! a projected CRS's own tiling (`grid`) and the window of a raster in that grid over a tile of the ground (`window`). The raster tiles' pool is the base's
//! (`raster`), the relief's altitudes the relief's.

pub mod grid;
pub mod symbols;
pub mod vector_tiles;
pub mod window;
