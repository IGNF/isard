//! 3D Tiles (OGC): their tileset read into tiles (`tileset`, with their bounding volumes in `volume` and implicit
//! tiling in `implicit`), the contents of their tiles read into meshes (`content`: b3dm, i3dm, cmpt, pnts of 3D Tiles
//! 1.0, binary glTF of 3D Tiles 1.1, SOG splats with the feature `sog`) and the properties of their features
//! (`metadata`). The traversal on `graphic-engine::streaming`, the tasks and the layer come here as they are ported
//! (slice 20 of `docs/contribute/target.md`).

pub mod content;
pub mod implicit;
pub mod metadata;
pub mod tileset;
pub mod volume;
