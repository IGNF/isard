//! Raster tiles (WMTS / XYZ in Web Mercator, 256 px tiles): `RasterLayer` loads and keeps the tiles of one layer,
//! `RasterPass` draws a stack of up to four layers in a single pass, as in the WebGL2 engine.
//!
//! All the tiles of a source live in one texture array (a fixed pool of slots, recycled least recently used first).
//! Images are decoded by the `ImageDecode` port (the browser's `createImageBitmap`, off the main thread) and copied
//! straight into their slot (`isard_rhi`'s `Gpu::copy_image`), a few per frame so a burst of arrivals never stalls a
//! frame. While a tile loads, its nearest loaded ancestor (or its loaded descendants, when zooming out) stands in.
//! Requests for tiles that left the view are aborted.
//!
//! An elevation source (raw altitudes, in an `R32Float` pool) gives the relief: the vertex shader lifts the grid of every
//! tile by the heights read in it, three levels coarser than the imagery, and a skirt under the tile edges hides the
//! cracks between levels.
//!
//! - `isard_graphic_engine::streaming`, `renderer::pages`: which tile is in which slot, what to draw and load
//! - `isard_layers::relief`: the altitudes made ready for the pool, their copy kept on the CPU
//! - `isard_layers::xyz::mask`: what a layer's mask leaves of a tile (pure, shared)
//! - `page`: the browser as a raster's host (`isard_layers::xyz::host::RasterHost`), the page's loaders and grids
//! - `mask`: the masks applied in the pools
//! - `pass`: the GPU pass, its shader `ground.wgsl`

#[cfg(target_arch = "wasm32")]
pub mod page;
pub(crate) mod pass;

pub use pass::RasterPass;
pub(crate) use pass::empty;

/// A raster source on wgpu: the engine's (`isard_layers::xyz::layer`), its polar caps with it
pub type RasterLayer =
    isard_layers::xyz::layer::RasterLayer<crate::host::Platform, isard_layers::xyz::caps::Caps<crate::host::Platform>>;

/// A raster layer among the engine's layers: the map updates it before the others (`Layer::update`, in
/// `Map::update`) and the ground draws its tiles, so it prepares and encodes nothing here
impl crate::layer::Layer for RasterLayer {
    fn prepare(&mut self, _frame: &crate::layer::Frame) -> bool {
        false
    }
}
