//! The formats features are read from, each into columns (`Features`), never into an object per feature: the bytes or
//! buffers in, the columns out, the positions in the data's CRS.
//!
//! - `geojson`: GeoJSON's bytes
//! - `geoarrow`: a GeoArrow geometry column's buffers (an Arrow table's, a GeoParquet file's)
//! - `wkb`: Well-Known Binary geometries (a GeoArrow column of WKB)
//!
//! The other formats (KML, GPX, CSV, Shapefile, TopoJSON) come here as they are ported (slice 17.2).

pub mod geoarrow;
pub mod geojson;
pub mod wkb;
