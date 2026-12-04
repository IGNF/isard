//! 3D Tiles: the tileset tree and its traversal, the decoding of b3dm / pnts / i3dm / cmpt / glb content (the glTF read
//! by `isard_graphic_engine::formats`, Draco and KTX2 decoded by its modules in the workers and handed over), their
//! vertices for the GPU (the
//! tiles' loading state is `isard_core::loading`). No GPU, no I/O: tested natively.
//!
//! - `js` (feature `js`): the features' properties as JavaScript, for the engines
//! - `module` (feature `module`): the entry points of the 3D Tiles module (`isard_tiles3d_bg.wasm`), run by the
//!   decoding workers: the engines do not hold them

#![forbid(unsafe_code)]

pub mod decode;
pub mod fade;
#[cfg(feature = "js")]
pub mod js;
#[cfg(feature = "module")]
mod module;
pub mod tileset;
pub mod vertices;

