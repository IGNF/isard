//! The GPU time of the parts of a frame (`setGpuTiming`, read by `map.report()` and `bun run profile`), measured by
//! the renderer's wgpu (`isard_rhi::wgpu::frame::Wgpu::set_timed`): a timed frame draws each part in a pass of its own
//! (`isard_graphic_engine::renderer::graph::timed_part`), its samples kept from one to the next. Off until asked for.

use super::Engine;
use isard_rhi::encode::TimedPart;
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

    /// The GPU time of the last frame measured: its number, then each part's code, layer id (-1 for none) and
    /// milliseconds. A part timed in several passes (a layer's off the frame, the scene's depths and its shadows) comes
    /// once, their sum, where the first came
    #[wasm_bindgen(js_name = gpuTimings)]
    #[must_use]
    pub fn gpu_timings(&self) -> Vec<f64> {
        let Some((frame, passes)) = self.wgpu.times() else {
            return Vec::new();
        };
        let parts = summed(passes)
            .into_iter()
            .flat_map(|(part, ms)| [f64::from(part.kind), part.item.map_or(-1.0, f64::from), ms]);

        std::iter::once(frame as f64).chain(parts).collect()
    }
}

/// The time of each part over its passes, where its first one came
fn summed(passes: Vec<(TimedPart, f64)>) -> Vec<(TimedPart, f64)> {
    let mut parts: Vec<(TimedPart, f64)> = Vec::new();

    for (part, ms) in passes {
        match parts.iter_mut().find(|(known, _)| *known == part) {
            Some((_, sum)) => *sum += ms,
            None => parts.push((part, ms)),
        }
    }

    parts
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_part_of_several_passes_comes_once_with_their_sum() {
        let layer = TimedPart { kind: 2, item: Some(5) };
        let ground = TimedPart { kind: 1, item: None };

        assert_eq!(
            summed(vec![(layer, 3.0), (ground, 1.5), (layer, 0.5)]),
            [(layer, 3.5), (ground, 1.5)]
        );
    }
}
