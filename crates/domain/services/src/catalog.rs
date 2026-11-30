//! Catalogs: what a service offers, read from its own description, as it says it (no conversion into the map's grids,
//! which `isard-layers` makes from it):
//!
//! - `wmts`: a WMTS's capabilities (`GetCapabilities`): its layers, their formats, styles, extent and tile matrix sets
//!   with their limits, and those sets' matrices
//! - `ogc_api`: an OGC API's collections (`/collections`): their ids, titles, extents, CRSs and where their features
//!   and tiles are
//!
//! These are standards, not providers: a function each over the `Fetch` port, no trait to implement.

pub mod ogc_api;
pub mod wmts;
