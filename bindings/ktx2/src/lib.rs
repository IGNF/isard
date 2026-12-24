//! The KTX2 module (`isard_ktx2_bg.wasm`): the 3D Tiles module's exports (`bindings/tiles3d`) built with KTX2 images
//! (Basis Universal, `KHR_texture_basisu`) transcoded for the GPU (`isard-graphic-engine::formats::ktx2`, basisu). The
//! decoding workers load it with the first file the 3D Tiles module hands over for its KTX2 images and run the same task
//! on it (its Draco geometry, if any, decoded by the Draco module as for the 3D Tiles module).

pub use isard_bindings_tiles3d::*;
