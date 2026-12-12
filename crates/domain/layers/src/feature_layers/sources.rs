//! The services a feature layer's features come from, each a standard: the requests written, the pages read as far as
//! choosing the next request (the features themselves are read where the page downloads them).
//!
//! - `wfs`: a WFS 2.0's `GetFeature` in GeoJSON, by box and by pages (`geoplateformeWfs`, `followWfs`'s tiles)
//! - `ogc_features`: OGC API - Features, a collection's items by box, CQL2 filter and CRS, paged by its links
//!   (`ogcFeatures`)

pub mod ogc_features;
pub mod wfs;
