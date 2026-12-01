//! Raster tiles (WMTS / XYZ in Web Mercator, 256 px tiles): `RasterSource` loads and keeps the tiles of one layer,
//! `RasterPass` draws a stack of up to four layers in a single pass, as in the WebGL2 engine.
//!
//! All the tiles of a source live in one texture array (a fixed pool of slots, recycled least recently used first).
//! Images are decoded by the host (the browser's `createImageBitmap`, off the main thread) and copied straight into
//! their slot, a few per frame so a burst of arrivals never stalls a frame. While a tile loads, its nearest loaded
//! ancestor (or its loaded descendants, when zooming out) stands in. Requests for tiles that left the view are aborted.
//!
//! An elevation source (raw altitudes, in an `R32Float` pool) gives the relief: the vertex shader lifts the grid of every
//! tile by the heights read in it, three levels coarser than the imagery, and a skirt under the tile edges hides the
//! cracks between levels.
//!
//! - `isard_core::raster::cache`: which tile is in which slot, failures, what to draw and load (pure, shared)
//! - `isard_core::raster::data`: the URLs of the tiles, their coarse copy on the CPU (pure, shared); `isard_core::relief`:
//!   the altitudes made ready for the pool
//! - `isard_core::raster::mask`: what a layer's mask leaves of a tile (pure, shared)
//! - `fetch`: the downloads
//! - `mask`: the masks applied in the pools
//! - `pass`: the GPU pass, its shader `ground.wgsl`

pub mod caps;
pub(crate) mod pass;

pub use isard_engine::raster::*;
pub use pass::RasterPass;
pub(crate) use pass::empty;

use crate::host::CapLoader;
use crate::render::copy::CopyImage;
use isard_rhi::memory::Image;
use isard_rhi::wgpu::memory::Memory;
use isard_scene::ground::GroundSource;

/// A raster source on wgpu: the engine's (`isard_engine::raster`), its polar caps with it
pub type RasterSource = isard_engine::raster::RasterSource<caps::Caps>;

/// A raster source's polar caps on wgpu (`caps::Caps`): where its grid reaches past Web Mercator's tiles
pub trait SourceCaps {
    /// The loader of its polar caps, none: the globe's color past Web Mercator's tiles
    fn set_caps(&mut self, device: &wgpu::Device, loader: Option<CapLoader>);

    /// Its polar caps to draw: on the ground, shown
    fn caps(&self) -> Option<&caps::Caps>;

    /// Its polar caps' images loaded and written for the frame's globe
    fn prepare_caps(&mut self, queue: &wgpu::Queue, ctx: &DrawContext);

    /// Frees the images copied into the pool and the caps this frame, once the frame is submitted
    fn release_all(&mut self);
}

impl SourceCaps for RasterSource {
    fn set_caps(&mut self, device: &wgpu::Device, loader: Option<CapLoader>) {
        match (&mut self.caps, loader) {
            (Some(caps), Some(loader)) => caps.set_loader(loader),
            (caps, loader) => *caps = loader.map(|loader| caps::Caps::new(device, loader)),
        }
    }

    fn caps(&self) -> Option<&caps::Caps> {
        let look = self.look();
        let shows = self.options.ground && look.opacity > 0.0;

        self.caps.as_ref().filter(|caps| shows && caps.ready.contains(&true))
    }

    fn prepare_caps(&mut self, queue: &wgpu::Queue, ctx: &DrawContext) {
        let look = self.look();

        if let Some(caps) = &mut self.caps {
            caps.prepare(
                queue,
                ctx.view.globe.factor,
                [look.opacity, look.saturation],
                ctx.redraw,
            );
        }
    }

    fn release_all(&mut self) {
        self.release();
        if let Some(caps) = &mut self.caps {
            caps.release();
        }
    }
}

/// The memory as the raster sources write it (`Uploads`): a host's image copied into a pool's slot through the queue (a
/// browser's image bitmap, a native app's pixels)
pub struct HostImages<'a>(pub &'a Memory);

impl Uploads for HostImages<'_> {
    fn gpu(&self) -> &dyn isard_rhi::memory::Gpu {
        self.0
    }

    fn copy_image(&self, image: &crate::host::Image, (pool, slot): (&Image, u32), size: u32) {
        let Some(texture) = self.0.objects().array(pool).cloned() else {
            return;
        };

        image.copy_into(
            self.0.queue(),
            wgpu::TexelCopyTextureInfo {
                texture: &texture,
                mip_level: 0,
                origin: wgpu::Origin3d { x: 0, y: 0, z: slot },
                aspect: wgpu::TextureAspect::All,
            },
            wgpu::Extent3d {
                width: size,
                height: size,
                depth_or_array_layers: 1,
            },
        );
    }
}
