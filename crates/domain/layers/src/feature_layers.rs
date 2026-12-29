//! The feature layers: lines, circles and fills of features the application gives (GeoJSON, a GeoArrow table), styled
//! feature by feature: their data placed on the map and their draws.
//!
//! - `read`: a layer's data read into columns (`isard-data::features`), its positions converted from their CRS to
//!   Mercator
//! - `style`: a layer's style evaluated feature by feature (constants, zoom stops, expressions, the application's
//!   values), the features its filter and the map's time keep, its ramp
//! - `values`: the expressions of a style the page evaluates for its features at once (labels, volumes, roofs)
//! - `identities`: the features' geometry types and ids, which the expressions of both may read
//! - `circles`, `lines`, `fills`: the three layers, each its geometry on the GPU, its feature tables
//!   (`isard_graphic_engine::renderer::feature_tables`) and the draw it lists each frame for the squares in view
//! - `sources`: the services their features come from (a WFS, OGC API - Features): the requests and the paging
//! - `follow`: a WFS followed as the camera moves, tile by tile at one level, streamed as the view's tiles are
//! - `tables`: the feature tables of a map's layer, whatever its kind, for a style or values written into them
//! - `api`: the layers of the public API, declared for wasm-facade (never compiled)

#[cfg(isard_api)]
pub mod api;
pub mod circles;
pub mod fills;
pub mod follow;
pub mod identities;
pub mod lines;
pub mod read;
pub mod sources;
pub mod style;
pub mod tables;
pub mod values;
