//! The feature layers: lines, circles and fills of features the application gives (GeoJSON, a GeoArrow table), styled
//! feature by feature. Ported from the former base as slice 17 goes; today their data placed on the map and their
//! draws.
//!
//! - `read`: a layer's data read into columns (`isard-data::features`), its positions converted from their CRS to
//!   Mercator
//! - `circles`, `lines`, `fills`: the three layers, each its geometry on the GPU, its feature tables
//!   (`isard_graphic_engine::renderer::feature_tables`) and the draw it lists each frame for the squares in view

pub mod circles;
pub mod fills;
pub mod lines;
pub mod read;
