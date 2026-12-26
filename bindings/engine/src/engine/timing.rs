//! The GPU time of the parts of a frame (`setGpuTiming`, read by `map.report()` and `bun run profile`), measured by
//! the renderer's wgpu (`isard_rhi::wgpu::frame::Wgpu::set_timed`): a timed frame draws each part in a pass of its own
//! (`isard_graphic_engine::renderer::graph::timed_part`), its samples kept from one to the next. Off until asked for.

use super::Engine;
use wasm_bindgen::prelude::*;

#[wasm_bindgen]
impl Engine {
    /// Times the parts of each frame on the GPU (`gpuTimings`); false if the device cannot
    /// (`timestamp-query`)
    #[wasm_bindgen(js_name = setGpuTiming)]
    pub fn set_gpu_timing(&mut self, on: bool) -> bool {
        self.wgpu.set_timed(on);
        (self.map_view.redraw)();

        isard_rhi::encode::Backend::timed(&self.wgpu)
    }

    /// The GPU time of the last frame measured: its number, then each part's code, layer id and milliseconds
    #[wasm_bindgen(js_name = gpuTimings)]
    #[must_use]
    pub fn gpu_timings(&self) -> Vec<f64> {
        self.wgpu
            .times()
            .map(|(frame, parts)| {
                std::iter::once(frame as f64)
                    .chain(
                        parts
                            .iter()
                            .flat_map(|&(part, ms)| [f64::from(part.kind), part.item.map_or(-1.0, f64::from), ms]),
                    )
                    .collect()
            })
            .unwrap_or_default()
    }
}
