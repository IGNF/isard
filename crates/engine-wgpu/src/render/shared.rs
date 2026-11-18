//! What the pipelines share: the view's uniforms and WGSL (`view`, `common.wgsl`), the features' table, the tile
//! grid, the tiles' loading state (`loading`), the labels' overlay, the rasters draped on meshes, mipmaps, the
//! uniforms and textures the page gives its own WGSL (`inputs`)

pub mod draped;
pub mod grid;
pub mod inputs;
pub mod loading;
#[cfg(target_arch = "wasm32")]
pub mod mips;
pub mod overlay;
pub mod table;
pub mod view;
