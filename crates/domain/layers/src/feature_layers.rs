//! The feature layers: lines, circles and fills of features the application gives (GeoJSON, a GeoArrow table), styled
//! feature by feature. Ported from the former base as slice 17 goes; today their data placed on the map.
//!
//! - `read`: a layer's data read into columns (`isard-data::features`), its positions converted from their CRS to
//!   Mercator

pub mod read;
