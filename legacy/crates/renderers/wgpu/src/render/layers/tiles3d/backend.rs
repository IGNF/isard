//! wgpu's part in a 3D Tiles layer's loading (`isard_engine::tiles3d::TileBackend`): natively the engine's uploads
//! through the GPU's memory; in a browser the bitmaps it decoded and the textures its workers transcoded copied here
//! (mipmapped by an encoder of the frame's uploads, the bitmaps closed once submitted)

use super::gpu::GpuMesh;
use isard_layers::city::tiles3d::content::Mesh;
use isard_rhi::wgpu::memory::Memory;
#[cfg(target_arch = "wasm32")]
use isard_rhi::wgpu::mips::Mips;
#[cfg(target_arch = "wasm32")]
use std::rc::Rc;

/// wgpu's part in a 3D Tiles layer: its device and queue, in a browser the bitmaps' mipmaps, the frame's uploads'
/// encoder and what they copy through
pub struct WgpuTiles {
    #[cfg_attr(not(target_arch = "wasm32"), expect(dead_code, reason = "the browser's uploads"))]
    device: wgpu::Device,
    #[cfg_attr(not(target_arch = "wasm32"), expect(dead_code, reason = "the browser's uploads"))]
    queue: wgpu::Queue,
    /// The bitmaps' mipmaps, the engine's
    #[cfg(target_arch = "wasm32")]
    mips: Rc<Mips>,
    /// The frame's uploads' encoder (the bitmaps' mipmaps), the bitmaps copied
    #[cfg(target_arch = "wasm32")]
    encoder: Option<wgpu::CommandEncoder>,
    #[cfg(target_arch = "wasm32")]
    copied: Vec<web_sys::ImageBitmap>,
}

impl WgpuTiles {
    /// Its device and queue, in a browser the engine's mipmaps (`shared`'s)
    pub fn new(device: &wgpu::Device, queue: &wgpu::Queue, shared: &crate::render::Shared) -> Self {
        #[cfg(not(target_arch = "wasm32"))]
        let _ = shared;

        Self {
            device: device.clone(),
            queue: queue.clone(),
            #[cfg(target_arch = "wasm32")]
            mips: shared.mips(device),
            #[cfg(target_arch = "wasm32")]
            encoder: None,
            #[cfg(target_arch = "wasm32")]
            copied: Vec::new(),
        }
    }

    /// What the browser's uploads need, borrowed from it
    #[cfg(target_arch = "wasm32")]
    fn upload<'a>(&'a mut self, memory: &'a Memory) -> Option<super::gpu::Upload<'a>> {
        Some(super::gpu::Upload {
            memory,
            device: &self.device,
            queue: &self.queue,
            mips: &self.mips,
            encoder: self.encoder.as_mut()?,
            copied: &mut self.copied,
        })
    }
}

impl isard_engine::tiles3d::TileBackend for WgpuTiles {
    type Gpu<'g> = Memory;

    /// The frame's uploads' encoder, in a browser (the bitmaps' mipmaps)
    #[cfg(target_arch = "wasm32")]
    fn begin(&mut self, _: &Memory) {
        self.encoder = Some(self.device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("3d tiles"),
        }));
    }

    /// Natively the engine's; in a browser the images its workers prepared made here (they compress, not this thread)
    fn upload(
        &mut self,
        memory: &Memory,
        (mesh, images): (&Mesh, super::Images),
        (frame, compress): (u64, bool),
    ) -> GpuMesh {
        #[cfg(target_arch = "wasm32")]
        {
            let _ = compress;
            let mut up = self
                .upload(memory)
                .unwrap_or_else(|| unreachable!("the uploads' encoder made by `begin`"));

            super::gpu::upload(&mut up, mesh, images, frame)
        }
        #[cfg(not(target_arch = "wasm32"))]
        {
            isard_engine::tiles3d::upload_mesh(memory, (mesh, images), (frame, compress))
        }
    }

    /// The uploads submitted, their mipmaps after them; the bitmaps closed
    #[cfg(target_arch = "wasm32")]
    fn end(&mut self, _: &Memory) {
        if let Some(encoder) = self.encoder.take() {
            self.queue.submit([encoder.finish()]);
        }
        for bitmap in self.copied.drain(..) {
            bitmap.close();
        }
    }
}
