//! The data types the map displays and their sources, each in its module: what to show and by which rules. The
//! engine (`isard-graphic-engine`) draws them; a module here sets its parameters and does not rewrite it.
//!
//! - `vector_tiles`: vector tiles, their reading (MVT 2.1) into columns and the styles of their features
//! - `maplibre_style`: a MapLibre style, its expressions and filters, translated into the style of each feature the
//!   engine draws (`isard-data::style`)
//! - `city`: today which buildings are landmarks
//! - `xyz`: tiles by level, column and row: a tile's bytes (downloaded, or read from a `PMTiles` or `MBTiles` archive),
//!   the tile matrix sets rasters are served in (WMTS, OGC's JSON)
//! - `coordinate_grids`: the coordinate grids over the map, MGRS and a projected CRS's, their lines and labels for a
//!   view
//!
//! The other modules (`labels`, `lidar`, `fields`, `imagery`, `backdrop`, `relief`, `feature_layers`), the rest of
//! `xyz` (the raster layer) and the rest of `city` come here as they are ported: see `docs/contribute/target.md`.

#![forbid(unsafe_code)]

pub mod city;
pub mod coordinate_grids;
pub mod maplibre_style;
pub mod vector_tiles;
pub mod xyz;
