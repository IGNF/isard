//! Cartography: the basemaps. The fills, lines and buildings of a vector tile (`vector_tiles`, also run in the basemap
//! workers by the tessellation module), what a layer of vector tiles drawn as geometry keeps (`vector_layer`), the
//! labels (`symbols`) and their glyphs (`glyphs`), a projected CRS's own tiling (`grid`) and the window of a raster
//! in that grid over a tile of the ground (`window`). The raster tiles' pool is the base's (`raster`), the relief's
//! altitudes the relief's; the buildings are extruded by `city::extrusion`; a source tile's polygons cut to the tile
//! drawn by `vector_tiles::cut`.

pub mod glyphs;
pub mod grid;
pub mod symbols;
pub mod vector_layer;
pub mod vector_tiles;
pub mod window;
