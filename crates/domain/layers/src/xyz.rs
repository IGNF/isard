//! Tiles named by level, column and row (the XYZ scheme of the web's tiled maps): what a tile is, wherever it lies.
//!
//! - `download`: a tile's bytes through the `Fetch` port (`isard-system`), its timeouts and its quick retries, read
//!   from its archive when its URL names one (`pmtiles://`, `mbtiles://`); every layer of tiles downloads through it
//! - `archive`: the files that hold tiles, read in place by range requests: `PMTiles` v3 (`archive::pmtiles`),
//!   `MBTiles` (`archive::mbtiles`) and a `GeoPackage`'s tile tables (`archive::geopackage`), both on
//!   `graphic_engine::formats::sqlite`
//! - `cog`: a Cloud-Optimized `GeoTIFF` (on `graphic_engine::formats::tiff`): its levels as a grid, its tiles as
//!   images or values
//! - `tile_matrix_set`: the levels a raster is served in, read from a WMTS's capabilities or OGC's JSON
//! - `source`: a source's tiles as the quadtree the engine streams (`XyzSource`), a tile's key in it
//! - `template`: a tile's URL from its source's template
//! - `reprojection`: a source in another grid (Lambert-93, longitudes and latitudes, a WMS in its CRS) planned into
//!   Web Mercator tiles: which source tiles each one draws from, and where its points fall in them
//! - `nitf`: a NITF file's images, each a grid of its own placed by its corners, its tiles made from its blocks
//!   (`nitf://<file>/<image>/{z}/{x}/{y}`)
//! - `geoplateforme`: the Géoplateforme's WMTS and WMS layers as templates, its raster basemaps by name
//! - `basemaps`: every basemap's sea color under its tiles and the basemaps' former names
//! - `api`: the raster layer of the public API (`map.addRaster`), declared for wasm-facade and never compiled

#[cfg(isard_api)]
pub mod api;
pub mod archive;
pub mod basemaps;
pub mod cog;
pub mod download;
pub mod geoplateforme;
pub mod ground;
pub mod nitf;
pub mod reprojection;
pub mod source;
pub mod template;
pub mod tile_matrix_set;
