//! The GPU time of the parts of a frame (`setGpuTiming`, read by `map.report()` and `bun run profile`), measured by
//! `isard_rhi::wgpu::timing`: a timed frame draws each part in a pass of its own (the backdrop, the ground, each layer, the
//! shadows; the scene's depths and the layers' passes off the frame are passes already, each counted to its part), its
//! samples kept from one to the next. Off until asked for.

use super::Engine;
use wasm_bindgen::prelude::*;

/// The times of the engine's frames' parts
pub(super) type Timing = isard_rhi::wgpu::timing::Timing<Part>;
/// The parts of the frame being encoded
pub(super) type FrameParts<'a> = isard_rhi::wgpu::timing::FrameParts<'a, Part>;

/// A part of the frame timed on its own
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Part {
    /// The sky and the globe's base
    Backdrop,
    /// The raster layers composited over the relief (the ground under every layer, or a stack of them)
    Ground,
    /// A layer, by its id
    Layer(u32),
    /// The scene's depths, the sun's shadows, the night and the lights
    Shadows,
    /// A panorama's images
    Panorama,
    /// A viewshed's cubes, comparisons and tint, the lines of sight
    Viewshed,
    /// The projectors' depths and images, the quads'
    Projectors,
    /// The page's effects over the frame (`addEffect`)
    Effects,
}

impl Part {
    /// Its code and its layer's id (-1 for none), as `gpuTimings` gives them: backdrop 0, ground 1, layer 2, shadows 3,
    /// panorama 4, viewshed 5, projectors 6, effects 7
    fn code(self) -> [f64; 2] {
        match self {
            Self::Backdrop => [0.0, -1.0],
            Self::Ground => [1.0, -1.0],
            Self::Layer(id) => [2.0, f64::from(id)],
            Self::Shadows => [3.0, -1.0],
            Self::Panorama => [4.0, -1.0],
            Self::Viewshed => [5.0, -1.0],
            Self::Projectors => [6.0, -1.0],
            Self::Effects => [7.0, -1.0],
        }
    }
}

/// The timestamps of the passes a layer records off the frame (`Layer::offscreen`: a compute pass, a target of its
/// own), each timed as a part of that layer while the frame is timed; none otherwise
pub struct PassTimes<'p, 'a> {
    parts: Option<&'p mut FrameParts<'a>>,
    layer: u32,
}

impl<'p, 'a> PassTimes<'p, 'a> {
    pub(super) fn new(parts: Option<&'p mut FrameParts<'a>>, layer: u32) -> Self {
        Self { parts, layer }
    }

    /// The timestamps of a render pass
    pub fn render(&mut self) -> Option<wgpu::RenderPassTimestampWrites<'a>> {
        let layer = self.layer;

        self.parts.as_mut()?.next(Part::Layer(layer))
    }
}

#[wasm_bindgen]
impl Engine {
    /// Times the parts of each frame on the GPU (`gpuTimings`); false if the device cannot
    /// (`timestamp-query`)
    #[wasm_bindgen(js_name = setGpuTiming)]
    pub fn set_gpu_timing(&mut self, on: bool) -> bool {
        self.timing = if on {
            self.timing.take().or_else(|| Timing::new(&self.gpu.device))
        } else {
            None
        };
        (self.redraw)();

        self.timing.is_some()
    }

    /// The GPU time of the last frame measured: its number, then each part's code, layer id and milliseconds
    #[wasm_bindgen(js_name = gpuTimings)]
    #[must_use]
    pub fn gpu_timings(&self) -> Vec<f64> {
        self.timing
            .as_ref()
            .and_then(Timing::last)
            .map(|(frame, parts)| {
                std::iter::once(frame as f64)
                    .chain(parts.iter().flat_map(|&(part, ms)| {
                        let [code, id] = part.code();

                        [code, id, ms]
                    }))
                    .collect()
            })
            .unwrap_or_default()
    }
}
