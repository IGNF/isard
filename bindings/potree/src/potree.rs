//! The Potree module (`isard_potree_bg.wasm`): the point cloud module's exports (`bindings/points`) built with Potree
//! 2.0's `BROTLI` nodes decoded (`isard-layers`' feature `brotli`), so that the point cloud module does not carry Brotli
//! and its dictionary. The decoding workers load it with the first `BROTLI` node and run its `runPointCloudTask` on it
//! (`pointCloudTaskNeedsBrotli`).

pub use isard_bindings_points::*;
