//! 3D Tiles (OGC): their tileset read into tiles (`tileset`, with their bounding volumes in `volume` and implicit
//! tiling in `implicit`), the contents of their tiles read into meshes (`content`: b3dm, i3dm, cmpt, pnts of 3D Tiles
//! 1.0, binary glTF of 3D Tiles 1.1, SOG splats with the feature `sog`) and the properties of their features
//! (`metadata`); the tiles read as the source of their tree on `graphic-engine::streaming` (`source`); a tile's content
//! downloaded and decoded away from the frame's thread (`task`); the layer of the public API, declared for wasm-facade
//! (`api`); its style as the page gives it (`style`); the layer itself, its tiles streamed, uploaded and listed (`layer`).

#[cfg(isard_api)]
pub mod api;
pub mod content;
pub mod implicit;
pub mod layer;
pub mod metadata;
pub mod source;
pub mod style;
pub mod task;
pub mod tileset;
pub mod volume;
