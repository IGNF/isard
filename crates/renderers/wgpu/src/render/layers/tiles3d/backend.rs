//! wgpu's part in a 3D Tiles layer's loading (`isard_engine::tiles3d::TileBackend`): natively the engine's uploads
//! through the GPU's memory; in a browser the bitmaps it decoded and the textures its workers transcoded copied here
//! (mipmapped by an encoder of the frame's uploads, the bitmaps closed once submitted); the WebGL2 fallback's splats
//! sorted on the CPU (in a decoding worker, or here within `splats::BUDGET` a frame)

use super::draw::Pipelines;
use super::gpu::{GpuMesh, Splats};
use super::splats;
use crate::render::draw::memory::Memory;
use std::rc::Rc;
use tiles3d::decode::Mesh;
#[cfg(target_arch = "wasm32")]
use wasm_bindgen::JsValue;

/// wgpu's part in a 3D Tiles layer: its device and queue, its pipelines (the bitmaps' mipmaps, the fallback's splats'
/// layout), in a browser the frame's uploads' encoder and what they copy through; the fallback's sorts
pub struct WgpuTiles {
    #[cfg_attr(not(target_arch = "wasm32"), expect(dead_code, reason = "the browser's uploads"))]
    device: wgpu::Device,
    queue: wgpu::Queue,
    /// The bitmaps' mipmaps, the fallback's splats' layout and pipeline
    #[cfg_attr(
        not(any(target_arch = "wasm32", feature = "webgl")),
        expect(dead_code, reason = "the browser's uploads, the fallback's splats")
    )]
    pub(super) pipelines: Rc<Pipelines>,
    /// The frame's uploads' encoder (the bitmaps' mipmaps), the typed arrays copied through, the bitmaps copied
    #[cfg(target_arch = "wasm32")]
    encoder: Option<wgpu::CommandEncoder>,
    #[cfg(target_arch = "wasm32")]
    bytes: Vec<u8>,
    #[cfg(target_arch = "wasm32")]
    copied: Vec<web_sys::ImageBitmap>,
    /// The fallback's sorts: what they work in, the splats left to sort this frame
    sorting: (Vec<u32>, tiles3d::vertices::SplatSorting),
    budget: usize,
    /// The page's decoding workers sorting the fallback's splats, the orders they sent back, what asks for a frame
    #[cfg(target_arch = "wasm32")]
    loader: Option<JsValue>,
    #[cfg(target_arch = "wasm32")]
    splat_inbox: splats::SortInbox,
    #[cfg_attr(not(target_arch = "wasm32"), expect(dead_code, reason = "the workers' sorts"))]
    redraw: Rc<dyn Fn()>,
}

impl WgpuTiles {
    /// Its device and queue, its pipelines made with the first layer, the page's decoding workers if any
    pub fn new(
        (device, queue, pipelines): (&wgpu::Device, &wgpu::Queue, Rc<Pipelines>),
        #[cfg(target_arch = "wasm32")] loader: Option<JsValue>,
        redraw: &Rc<dyn Fn()>,
    ) -> Self {
        Self {
            device: device.clone(),
            queue: queue.clone(),
            pipelines,
            #[cfg(target_arch = "wasm32")]
            encoder: None,
            #[cfg(target_arch = "wasm32")]
            bytes: Vec::new(),
            #[cfg(target_arch = "wasm32")]
            copied: Vec::new(),
            sorting: Default::default(),
            budget: splats::BUDGET,
            #[cfg(target_arch = "wasm32")]
            loader,
            #[cfg(target_arch = "wasm32")]
            splat_inbox: Rc::default(),
            redraw: redraw.clone(),
        }
    }

    /// What the browser's uploads need, borrowed from it
    #[cfg(target_arch = "wasm32")]
    fn upload<'a>(&'a mut self, memory: &'a Memory) -> Option<super::gpu::Upload<'a>> {
        Some(super::gpu::Upload {
            memory,
            device: &self.device,
            queue: &self.queue,
            splat_layout: &self.pipelines.splat_layout,
            mips: &self.pipelines.mips,
            encoder: self.encoder.as_mut()?,
            scratch: &mut self.bytes,
            copied: &mut self.copied,
        })
    }
}

impl isard_engine::tiles3d::TileBackend for WgpuTiles {
    type Gpu<'g> = Memory;
    type Extra = Splats;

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

    fn begin_sorts(&mut self) {
        self.budget = splats::BUDGET;
    }

    /// The fallback's splats (WebGPU and natively, none: the scene's sorted on the GPU), ordered along `direction`;
    /// those it turned from sorted again: in a worker when there is a pool, else here within the frame's budget, the
    /// nearest tiles first (asked in that order)
    fn sort(&mut self, _: &Memory, extra: &mut Splats, direction: [f32; 3]) -> bool {
        if splats::PROJECTED {
            return false;
        }

        let mut waits = false;

        isard_scene::city::splats::order_pieces(&mut extra.0, direction, |piece| piece.bounds);
        for piece in &mut extra.0 {
            #[cfg(target_arch = "wasm32")]
            splats::receive(piece, &self.queue);
            if !splats::turned(piece, direction) {
                continue;
            }
            #[cfg(target_arch = "wasm32")]
            if let Some(loader) = &self.loader {
                if piece.worker.is_none() {
                    piece.worker = splats::WorkerSort::new(loader, &self.splat_inbox);
                }
                if piece.worker.is_some() {
                    splats::sort_in_worker(piece, direction, &self.redraw);
                    continue;
                }
            }
            if self.budget == 0 {
                waits = true;
                continue;
            }
            splats::resort(piece, direction, &self.queue, &mut self.sorting);
            self.budget = self.budget.saturating_sub(piece.count as usize);
        }

        waits
    }
}
