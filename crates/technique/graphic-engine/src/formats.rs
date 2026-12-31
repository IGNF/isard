//! The generic formats: each read without giving a map's meaning to what it holds. The formats that carry a map's data
//! (MVT, COPC, `tileset.json`, the 3D Tiles containers) are read in the domain, on top of these.
//!
//! - `bmp`: RGBA pixels written as a BMP picture, for a platform's image decoder to read
//! - `bytes`: bytes read within bounds (little-endian numbers, slices, a JSON chunk's padding), and the reader of a
//!   file's range the formats read in place take
//! - `collada`: COLLADA documents (`.dae`) read into the same meshes as glTF's
//! - `draco`: Draco-compressed geometry, what is asked and what comes back; decoded in Rust with the feature `draco`
//! - `gltf`: glTF 2.0 binaries read into meshes (triangles, points, splats, the animations' rig)
//! - `html`: HTML reduced to its text, for the credits a file or a server gives
//! - `ktx2`: KTX2 (Basis Universal) images transcoded to a format the GPU reads (feature `ktx2`)
//! - `meshopt`: the buffer views of `EXT_meshopt_compression` decompressed
//! - `nitf`: NITF 2.1 files' images, their blocks decoded into pixels (uncompressed, JPEG, CADRG's and CIB's vector
//!   quantization), their corners
//! - `protobuf`: the protobuf wire format, field by field (read by the vector tiles and the glyphs)
//! - `sog`: Gaussian splats of a SOG file (a zip of lossless WebP images), as stored (feature `sog`)
//! - `sqlite`: `SQLite` files read in place, a page at a time (the tiles of an `MBTiles` file, a `GeoPackage`)
//! - `tiff`: TIFF and `BigTIFF` files read in place: their directories, a tile's bytes into its samples (LZW, Deflate,
//!   predictors)
//! - `texture`: opaque images compressed to BC1 or ETC1 with their mip levels
//! - `xml`: what the XML readers share (COLLADA's here, a WMTS's capabilities in `isard-services`): an event's text

pub mod bmp;
mod budget;
pub mod bytes;
pub mod collada;
pub mod draco;
pub mod gltf;
pub mod html;
#[cfg(feature = "ktx2")]
pub mod ktx2;
pub mod meshopt;
pub mod nitf;
pub mod protobuf;
#[cfg(feature = "sog")]
pub mod sog;
pub mod sqlite;
pub mod texture;
pub mod tiff;
pub mod xml;
