//! The SOG module (`isard_sog_bg.wasm`): the 3D Tiles module's exports (`bindings/tiles3d`) built with SOG files read
//! (`isard-layers`' feature `sog`, their WebP images decoded), so that the 3D Tiles module does not carry the WebP
//! decoder. The decoding workers load it with the first SOG file and run its `runTiles3dTask` on it.

pub use isard_bindings_tiles3d::*;
