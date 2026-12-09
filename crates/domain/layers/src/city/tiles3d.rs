//! 3D Tiles (OGC): today the contents of their tiles read into meshes (`content`: b3dm, i3dm, cmpt, pnts of 3D Tiles
//! 1.0, binary glTF of 3D Tiles 1.1, SOG splats with the feature `sog`) and the properties of their features
//! (`metadata`). The tileset, its traversal on `graphic-engine::streaming`, its tasks and its layer come here as they
//! are ported (slice 20 of `docs/contribute/target.md`).

pub mod content;
pub mod metadata;
