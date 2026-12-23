//! The Draco module (`isard_draco_bg.wasm`): the 3D Tiles module's exports (`bindings/tiles3d`) built with Draco
//! geometry decoded (`isard-graphic-engine::formats::draco`, draco-core), so that the 3D Tiles module does not carry the
//! decoder. The decoding workers load it with the first file the 3D Tiles module hands over for its Draco geometry and run
//! the same task on it, as Cesium and loaders.gl decode Draco in the format's worker.

pub use isard_bindings_tiles3d::*;
