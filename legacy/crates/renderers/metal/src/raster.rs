//! The Metal memory as the raster sources write it (`isard_engine::raster::Uploads`): a host's decoded image (RGBA8,
//! straight alpha) written into a raster pool's slot

use isard_rhi::memory::{Gpu, Image};
use isard_rhi::metal::memory::Memory;

/// The memory a raster source writes its tiles into
pub struct HostImages<'a>(pub &'a Memory);

impl isard_engine::raster::Uploads for HostImages<'_> {
    fn gpu(&self) -> &dyn Gpu {
        self.0
    }

    fn copy_image(&self, image: &isard_engine::host::Image, (pool, slot): (&Image, u32), _size: u32) {
        self.0.write_array(pool, slot, image.pixels());
    }
}
