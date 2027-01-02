//! The data types the map displays and their sources, each in its module: what to show and by which rules. The
//! engine (`isard-graphic-engine`) draws them; a module here sets its parameters and does not rewrite it.
//!
//! - `mvt`: a Mapbox Vector Tile (MVT 2.1) read into columns, and written; a format alone, which the styles, the
//!   vector tiles, the labels, the trees and the `LiDAR` HD index read
//! - `vector_tiles`: vector tiles, the styles of their features, their cut and their drawing
//! - `maplibre_style`: a MapLibre style, its expressions and filters, translated into the style of each feature the
//!   engine draws (`isard-data::style`)
//! - `backdrop`: the space, the sky and the sphere of the body, behind and under the tiles
//! - `city`: extruded buildings and their roofs, models, 3D Tiles, Gaussian splats, trees and street lamps, volumes
//! - `tile_template`: a tile's URL from its source's template, which the rasters, the relief, the vector tiles and the
//!   street wind write
//! - `xyz`: tiles by level, column and row: a tile's bytes (downloaded, or read from a `PMTiles` or `MBTiles` archive),
//!   the tile matrix sets rasters are served in (WMTS, OGC's JSON), the raster layer
//! - `relief`: the relief: its sources, their altitudes made ready, the altitude under a point
//! - `coordinate_grids`: the coordinate grids over the map, MGRS and a projected CRS's, their lines and labels for a
//!   view
//! - `feature_layers`: lines, circles and fills of the application's features (GeoJSON, GeoArrow): their data read
//!   and placed, their draws listed each frame
//! - `lidar` (feature `lidar`): point clouds, their formats read (COPC, EPT, Potree, LAS and LAZ), their points placed
//!   and made into vertices, their colors, the files of a cloud cut in tiles
//! - `fields` (feature `fields`): a weather or ocean model's files (GRIB2, classic NetCDF) read into grids, the flows
//! - `labels`: what to label, the glyphs read, the labels placed together
//! - `imagery`: panoramas, photos and videos thrown from the camera that took them
//! - `networks`: a network of edges colored by a value per node: its style, its levels of detail, its layer
//! - `custom`: a layer an application draws with its own WGSL, at an anchor
//! - `defense`: military symbols, their images on the map, and a plan's tactical graphics, from their codes
//! - `layered_map` (feature `layered_map`): the map with these layers and its frame, the same for every host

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
#[cfg(feature = "layered_map")]
pub mod layered_map;
#[cfg(feature = "lidar")]
pub mod lidar;
pub mod maplibre_style;
pub mod mvt;
pub mod networks;
pub mod relief;
mod style_json;
#[cfg(any(feature = "fields", feature = "lidar", feature = "tiles3d"))]
mod task_words;
pub mod tile_template;
pub mod vector_tiles;
pub mod xyz;

/// What a layer over the ground reads to prepare a frame (`isard_graphic_engine::renderer::frame::LayerFrame`): the
/// map's view and the relief's altitudes kept on the CPU
pub type Frame<'a> = isard_graphic_engine::renderer::frame::LayerFrame<
    'a,
    isard_map::camera::View,
    isard_map::ground::kept::KeptAltitudes,
>;
