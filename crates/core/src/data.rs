//! Data: the exchange formats read in Rust. The protobuf wire format (`pbf`), which the vector tiles and the glyph
//! ranges are written in; the Mapbox Vector Tiles (`mvt`), read by a native application (the browser's workers read
//! theirs in the SDK's `data/mvt.ts`); URLs resolved against their document's (`url`).

pub mod mvt;
pub(crate) mod pbf;
pub mod url;
