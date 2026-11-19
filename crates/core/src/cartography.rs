//! Cartography: the basemaps. The fills, lines and buildings of a vector tile (`vector_tiles`, also run in the basemap
//! workers by the tessellation module), what a layer of vector tiles drawn as geometry keeps (`vector_layer`), the
//! labels (`symbols`), a projected CRS's own tiling (`grid`) and the window of a raster in that grid over a tile of the
//! ground (`window`). The raster tiles' pool is the base's (`raster`), the relief's altitudes the relief's; the
//! buildings are extruded by `city::extrusion`.

pub mod grid;
pub mod symbols;
pub mod vector_layer;
pub mod vector_tiles;
pub mod window;
