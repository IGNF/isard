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
//! - `template`: a tile's URL from its source's template
//! - `reprojection`: a source in another grid (Lambert-93, longitudes and latitudes, a WMS in its CRS) planned into
//!   Web Mercator tiles: which source tiles each one draws from, and where its points fall in them
//! - `tiles`: a raster's tiles without a network: its tree streamed by the view, its pool, what the ground draws
//! - `host`: what loading a raster's tiles asks of the application (`RasterHost`: requests, decoded images, loaders,
//!   clock), a request's timeouts; `native`: isard's own host natively (feature `native`)
//! - `attempt`: one attempt at a raster's tile through its host: an image, a mosaic of another grid's, altitudes
//! - `blank`: a server's answers for no data (white images past an orthophoto's coverage), counted as no tile
//! - `caps`: a raster layer's polar caps, each pole's image drawn from the layer's grid past Web Mercator's last latitude
//! - `grid`: a raster's source in another grid, its tiles planned as they are asked; `file_grid`: a grid read from
//!   its file with its first tile (a COG); `source_images`: the source images of another grid's tiles, kept for
//!   the neighbouring tiles
//! - `kept`: the values several tiles share (a file's head, a source image), made once and waited for
//! - `layer`: a raster layer (`RasterLayer`): its tiles asked of its host, taken as they arrive and copied into its
//!   pool within the frame's upload time; drawn by the ground, read as the relief (`crate::relief::layer`)
//! - `mask`: what a raster's mask (polygons) leaves of each tile: kept, left out or cut, with the cut's triangles
//! - `nitf`: a NITF file's images, each a grid of its own placed by its corners, its tiles made from its blocks
//!   (`nitf://<file>/<image>/{z}/{x}/{y}`)
//! - `geoplateforme`: the Géoplateforme's WMTS and WMS layers as templates, its raster basemaps by name
//! - `basemaps`: every basemap's sea color under its tiles and the basemaps' former names
//! - `api`: the raster layer of the public API (`map.addRaster`), declared for wasm-facade and never compiled

#[cfg(isard_api)]
pub mod api;
pub mod archive;
pub mod attempt;
pub mod basemaps;
pub mod blank;
pub mod caps;
pub mod cog;
pub mod download;
pub mod file_grid;
pub mod geoplateforme;
pub mod grid;
pub mod host;
pub mod kept;
pub mod layer;
pub mod mask;
#[cfg(feature = "native")]
pub mod native;
pub mod nitf;
pub mod reprojection;
#[cfg(all(test, feature = "native"))]
pub(crate) mod scripted;
pub mod source_images;
pub mod template;
pub mod tile_matrix_set;
pub mod tiles;
