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
#[cfg(target_arch = "wasm32")]
use wasm_bindgen::JsValue;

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
    /// The frame's uploads' encoder (the bitmaps' mipmaps), the typed arrays copied through, the bitmaps copied
    #[cfg(target_arch = "wasm32")]
    encoder: Option<wgpu::CommandEncoder>,
    #[cfg(target_arch = "wasm32")]
    bytes: Vec<u8>,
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
            bytes: Vec::new(),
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
            scratch: &mut self.bytes,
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

    /// Natively the engine's; in a browser its bitmaps copied here (the workers compress, not this thread)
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

    #[cfg(target_arch = "wasm32")]
    fn upload_decoded(&mut self, memory: &Memory, decoded: &JsValue, frame: u64) -> Result<GpuMesh, String> {
        let mut up = self.upload(memory).ok_or("no encoder for the uploads")?;

        super::gpu::upload_decoded(&mut up, decoded, frame).map_err(|e| format!("{e:?}"))
    }

    /// The uploads submitted, their mipmaps after them; the bitmaps closed; the scratch buffer kept for the next
    /// tiles, not a city's largest one
    #[cfg(target_arch = "wasm32")]
    fn end(&mut self, _: &Memory) {
        if let Some(encoder) = self.encoder.take() {
            self.queue.submit([encoder.finish()]);
        }
        for bitmap in self.copied.drain(..) {
            bitmap.close();
        }
        if self.bytes.capacity() > 16 << 20 {
            self.bytes = Vec::new();
        }
    }
}
