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

pub mod caps;
#[cfg(target_arch = "wasm32")]
pub mod page;
pub(crate) mod pass;

pub use pass::RasterPass;
pub(crate) use pass::empty;

use isard_graphic_engine::renderer::ground::{self, GroundSource};
use isard_map::camera::View;
use std::rc::Rc;

/// A raster source on wgpu: the engine's (`isard_layers::xyz::layer`), its polar caps with it
pub type RasterLayer = isard_layers::xyz::layer::RasterLayer<crate::host::Platform, caps::Caps>;

/// A raster source's polar caps on wgpu (`caps::Caps`): where its grid reaches past Web Mercator's tiles
pub trait SourceCaps {
    /// Its polar caps from its grid and URL, where its grid reaches past Web Mercator's tiles; else none, the globe's
    /// color there; drawn as instances of the ground's grid `tiles`
    fn set_caps(&mut self, memory: &isard_rhi::wgpu::memory::Memory, tiles: Rc<ground::Grid>);

    /// Its polar caps to draw: on the ground, shown
    fn caps(&self) -> Option<&caps::Caps>;

    /// Its polar caps' images loaded and written for the globe of the frame's `view`; `redraw` asks for a frame as
    /// they arrive
    fn prepare_caps(&mut self, memory: &isard_rhi::wgpu::memory::Memory, view: &View, redraw: &Rc<dyn Fn()>);

    /// Frees the images copied into the pool and the caps this frame, once the frame is submitted
    fn release_all(&mut self);
}

/// A raster layer among the engine's layers: the map updates it before the others (`Layer::update`, in
/// `Map::prepare_slots`) and the ground draws its tiles, so it prepares and encodes nothing here
impl crate::layer::Layer for RasterLayer {
    fn prepare(&mut self, _frame: &crate::layer::Frame) -> bool {
        false
    }
}

impl SourceCaps for RasterLayer {
    fn set_caps(&mut self, memory: &isard_rhi::wgpu::memory::Memory, tiles: Rc<ground::Grid>) {
        let grid = self.options.grid.clone().filter(|grid| grid.reaches_caps());
        let url = self.options.url.clone();

        match (&mut self.caps, grid) {
            (Some(caps), Some(_)) => caps.set_url(url),
            (caps, grid) => *caps = grid.and_then(|grid| caps::Caps::new(memory, tiles, (grid, url)).ok()),
        }
    }

    fn caps(&self) -> Option<&caps::Caps> {
        let look = self.look();
        let shows = self.options.ground && look.opacity > 0.0;

        self.caps.as_ref().filter(|caps| shows && caps.shows())
    }

    fn prepare_caps(&mut self, memory: &isard_rhi::wgpu::memory::Memory, view: &View, redraw: &Rc<dyn Fn()>) {
        let look = self.look();

        if let Some(caps) = &mut self.caps {
            caps.prepare(memory, view.globe.factor, (look.opacity, look.saturation), redraw);
        }
    }

    fn release_all(&mut self) {
        isard_map::map::layer::Layer::frame_drawn(self);
        if let Some(caps) = &mut self.caps {
            caps.release();
        }
    }
}
