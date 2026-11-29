//! The generic binary formats: each read without giving a map's meaning to what it holds. The formats that carry a
//! map's data (MVT, COPC, `tileset.json`) are read in the domain, on top of these.
//!
//! - `protobuf`: the protobuf wire format, field by field (read by the vector tiles and the glyphs)

pub mod protobuf;
