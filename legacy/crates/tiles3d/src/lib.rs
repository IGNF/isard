//! 3D Tiles: the tiles' fades and the decoding module the workers run (the tileset read by
//! `isard_layers::city::tiles3d::source` and streamed by `isard_graphic_engine::streaming`, the contents read by
//! `isard_layers::city::tiles3d::content`, slice 20). No GPU, no I/O: tested natively.
//!
//! - `js` (feature `js`): the features' properties as JavaScript, for the engines
//! - `module` (feature `module`): the entry points of the 3D Tiles module (`isard_tiles3d_bg.wasm`), run by the
//!   decoding workers: the engines do not hold them

#![forbid(unsafe_code)]

#[cfg(feature = "js")]
pub mod js;
#[cfg(feature = "module")]
mod module;
