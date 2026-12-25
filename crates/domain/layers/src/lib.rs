//! The data types the map displays and their sources, each in its module: what to show and by which rules. The
//! engine (`isard-graphic-engine`) draws them; a module here sets its parameters and does not rewrite it.
//!
//! - `vector_tiles`: vector tiles, their reading (MVT 2.1) into columns and the styles of their features
//! - `maplibre_style`: a MapLibre style, its expressions and filters, translated into the style of each feature the
//!   engine draws (`isard-data::style`)
//! - `backdrop`: the space, the sky and the sphere of the body, behind and under the tiles
//! - `city`: today which buildings are landmarks
//! - `xyz`: tiles by level, column and row: a tile's bytes (downloaded, or read from a `PMTiles` or `MBTiles` archive),
//!   the tile matrix sets rasters are served in (WMTS, OGC's JSON)
//! - `relief`: the relief's altitudes, made ready and kept on the CPU, the altitude under a point
//! - `coordinate_grids`: the coordinate grids over the map, MGRS and a projected CRS's, their lines and labels for a
//!   view
//! - `feature_layers`: lines, circles and fills of the application's features (GeoJSON, GeoArrow): their data read
//!   and placed, their draws listed each frame
//! - `lidar` (feature `lidar`): point clouds, their formats read (COPC, EPT, Potree, LAS and LAZ), their points placed
//!   and made into vertices, their colors, the files of a cloud cut in tiles
//! - `fields` (feature `fields`): a weather or ocean model's files (GRIB2, classic NetCDF) read into grids
//! - `labels`: today the glyph ranges of the labels read
//! - `networks`: a network of edges colored by a value per node: its style, its levels of detail, its layer
//! - `custom`: a layer an application draws with its own WGSL, at an anchor
//! - `defense`: a military plan's tactical graphics, from their symbol codes and control points
//!
//! The other modules (the rest of `fields`, `imagery`), the rest of `lidar` (its traversal, tasks and
//! layer), of `feature_layers`, of `relief`
//! (its source and loading), of `xyz` (the raster layer), of `labels` and of `city` come here as they are ported: see
//! `docs/contribute/target.md`.

#![forbid(unsafe_code)]

pub mod backdrop;
pub mod city;
pub mod coordinate_grids;
pub mod custom;
pub mod defense;
pub mod feature_layers;
#[cfg(feature = "fields")]
pub mod fields;
pub mod imagery;
pub mod labels;
#[cfg(feature = "analysis")]
pub mod layered_map;
#[cfg(feature = "lidar")]
pub mod lidar;
pub mod maplibre_style;
pub mod networks;
pub mod relief;
pub mod vector_tiles;
pub mod xyz;

/// What a layer over the ground reads to prepare a frame (`isard_graphic_engine::renderer::frame::LayerFrame`): the
/// map's view and the relief's altitudes kept on the CPU
pub type Frame<'a> = isard_graphic_engine::renderer::frame::LayerFrame<
    'a,
    isard_map::camera::View,
    isard_map::ground::kept::KeptAltitudes,
>;
