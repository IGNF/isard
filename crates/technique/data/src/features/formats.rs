//! The formats features are read from, each into columns (`Features`), never into an object per feature: the bytes or
//! buffers in, the columns out, the positions in the data's CRS.
//!
//! - `geojson`: GeoJSON's bytes
//! - `geoarrow`: a GeoArrow geometry column's buffers (an Arrow table's, a GeoParquet file's)
//! - `wkb`: Well-Known Binary geometries (a GeoArrow column of WKB, a `GeoPackage`'s blobs)
//! - `kml`, `gpx`: KML's placemarks, GPX's waypoints, routes and tracks (their XML tree: `xml`)
//! - `csv`: CSV's rows, their points or their WKT geometries (`wkt`)
//! - `encoding`: the encodings of the texts of a CSV and a Shapefile
//! - `shapefile`: a Shapefile's parts, or its zip archive
//! - `topojson`: a TopoJSON topology's object

pub mod csv;
mod encoding;
pub mod geoarrow;
pub mod geojson;
pub mod gpx;
pub mod kml;
pub mod shapefile;
pub mod topojson;
pub mod wkb;
pub mod wkt;
mod xml;

/// How deep a file may nest its elements (XML, a WKB or WKT collection): deeper would overflow the stack of what goes
/// through them. `serde_json` holds JSON at the same
const MAX_DEPTH: usize = 128;
