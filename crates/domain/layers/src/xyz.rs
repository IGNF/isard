//! Rasters served as tiles (XYZ, WMTS, OGC API - Tiles), their sources ported here one notion at a time (slice 12 of
//! the migration):
//!
//! - `tile_matrix_set`: the levels a raster is served in, read from a WMTS's capabilities or OGC's JSON

pub mod tile_matrix_set;
