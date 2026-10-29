//! The GPU time of the parts of a frame (`setGpuTiming`), for profiling: a timer query
//! (`EXT_disjoint_timer_query_webgl2`) around each part, read a few frames later without waiting for the GPU. Built
//! with the `gpu-timing` feature only (`PROFILE=1 bun run build`): without it the frame's parts are marked for nothing
//! (`gpu_begin`, `gpu_end` and `gpu_poll` empty), the engines shipped none the larger

use super::Engine;
#[cfg(feature = "gpu-timing")]
use glow::HasContext;
#[cfg(feature = "gpu-timing")]
use wasm_bindgen::prelude::*;

/// `GPU_DISJOINT_EXT`: the GPU's clock jumped (a power state, another page) since it was last asked, the times read
/// meanwhile are wrong
#[cfg(feature = "gpu-timing")]
const GPU_DISJOINT: u32 = 0x8FBB;

/// A part of the frame timed on its own
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Part {
    /// The sky and the globe's base
    Backdrop,
    /// The raster layers composited over the relief (the ground under every layer, or a stack of them)
    Ground,
    /// A layer, by its id
    Layer(u32),
    /// The sun's shadows, the night and the lights
    Shadows,
    #[cfg_attr(
        not(feature = "tiles3d"),
        expect(dead_code, reason = "the panoramas are drawn by the 3D Tiles engine only")
    )]
    Panorama,
    Viewshed,
}

#[cfg(feature = "gpu-timing")]
impl Part {
    /// Its code and its layer's id (-1 for none), as `gpuTimings` gives them: backdrop 0, ground 1, layer 2, shadows 3,
    /// panorama 4, viewshed 5
    fn code(self) -> [f64; 2] {
        match self {
            Self::Backdrop => [0.0, -1.0],
            Self::Ground => [1.0, -1.0],
            Self::Layer(id) => [2.0, f64::from(id)],
            Self::Shadows => [3.0, -1.0],
            Self::Panorama => [4.0, -1.0],
            Self::Viewshed => [5.0, -1.0],
        }
    }
}

/// The queries of the frames drawn and the times read
#[cfg(feature = "gpu-timing")]
#[derive(Default)]
pub(super) struct GpuTiming {
    /// Queries sent, not read yet: their frame and part
    pending: Vec<(u64, Part, glow::Query)>,
    /// A query is running (they cannot nest: a part inside another is left untimed)
    running: bool,
    /// Times read (ms) of frames whose other parts are still pending
    read: Vec<(u64, Part, f64)>,
    /// The last frame whose parts were all read: its number and the time of each part (ms)
    last: Option<(u64, Vec<(Part, f64)>)>,
}

#[cfg(feature = "gpu-timing")]
impl GpuTiming {
    /// Reads the queries the GPU has answered; a frame whose parts are all read becomes the last one. After a jump of
    /// the GPU's clock, the times read are dropped
    fn poll(&mut self, gl: &glow::Context) {
        // SAFETY: queries owned by this struct, on the live context
        unsafe {
            let mut answered = Vec::new();

            self.pending.retain(|&(frame, part, query)| {
                if gl.get_query_parameter_u32(query, glow::QUERY_RESULT_AVAILABLE) == 0 {
                    return true;
                }

                let ns = gl.get_query_parameter_u32(query, glow::QUERY_RESULT);

                gl.delete_query(query);
                answered.push((frame, part, f64::from(ns) / 1e6));

                false
            });
            if answered.is_empty() {
                return;
            }
            if gl.get_parameter_i32(GPU_DISJOINT) != 0 {
                self.read.clear();

                return;
            }
            self.read.extend(answered);
        }

        // The newest frame no query of which is pending any more
        let complete = self
            .read
            .iter()
            .map(|&(frame, _, _)| frame)
            .filter(|frame| !self.pending.iter().any(|(f, _, _)| f == frame))
            .max();

        if let Some(frame) = complete {
            let parts = self
                .read
                .iter()
                .filter(|&&(f, _, _)| f == frame)
                .map(|&(_, part, ms)| (part, ms))
                .collect();

            self.read.retain(|&(f, _, _)| f > frame);
            self.last = Some((frame, parts));
        }
    }

    /// Deletes the queries not read; the timing is not used afterwards
    fn delete(&mut self, gl: &glow::Context) {
        // SAFETY: queries owned by this struct, on the live context
        unsafe {
            if self.running {
                gl.end_query(glow::TIME_ELAPSED);
            }
            for (_, _, query) in self.pending.drain(..) {
                gl.delete_query(query);
            }
        }
    }
}

#[cfg(feature = "gpu-timing")]
impl Engine {
    /// Starts timing a part of the frame, if the GPU timing is on and no part is being timed
    pub(super) fn gpu_begin(&mut self, part: Part) {
        let frame = self.frame;
        let Some(timing) = self.gpu_timing.as_mut().filter(|t| !t.running) else {
            return;
        };

        // SAFETY: a query created and begun on the live context, ended by `gpu_end`
        unsafe {
            if let Ok(query) = self.gl.create_query() {
                self.gl.begin_query(glow::TIME_ELAPSED, query);
                timing.pending.push((frame, part, query));
                timing.running = true;
            }
        }
    }

    /// Ends the part being timed
    pub(super) fn gpu_end(&mut self) {
        if let Some(timing) = self.gpu_timing.as_mut().filter(|t| t.running) {
            // SAFETY: the query begun by `gpu_begin`
            unsafe { self.gl.end_query(glow::TIME_ELAPSED) };
            timing.running = false;
        }
    }

    /// Reads what the GPU has answered of the frames before, at the start of a frame
    pub(super) fn gpu_poll(&mut self) {
        if let Some(timing) = self.gpu_timing.as_mut() {
            timing.poll(&self.gl);
        }
    }
}

/// Without the `gpu-timing` feature: nothing timed
#[cfg(not(feature = "gpu-timing"))]
impl Engine {
    #[expect(clippy::unused_self, reason = "the same calls as with the feature")]
    pub(super) fn gpu_begin(&mut self, _part: Part) {}

    #[expect(clippy::unused_self, reason = "the same calls as with the feature")]
    pub(super) fn gpu_end(&mut self) {}

    #[expect(clippy::unused_self, reason = "the same calls as with the feature")]
    pub(super) fn gpu_poll(&mut self) {}
}

#[cfg(feature = "gpu-timing")]
#[wasm_bindgen]
impl Engine {
    /// Times the parts of each frame on the GPU (`gpuTimings`), for profiling; false if the browser cannot
    #[wasm_bindgen(js_name = setGpuTiming)]
    pub fn set_gpu_timing(&mut self, on: bool) -> bool {
        if !on {
            if let Some(mut timing) = self.gpu_timing.take() {
                timing.delete(&self.gl);
            }

            return false;
        }

        let supported = self
            .raw
            .get_extension("EXT_disjoint_timer_query_webgl2")
            .ok()
            .flatten()
            .is_some();

        if supported && self.gpu_timing.is_none() {
            self.gpu_timing = Some(GpuTiming::default());
        }

        supported
    }

    /// The GPU time of the last frame measured: its number, then each part's code, layer id and milliseconds
    #[wasm_bindgen(js_name = gpuTimings)]
    #[must_use]
    pub fn gpu_timings(&self) -> Vec<f64> {
        self.gpu_timing
            .as_ref()
            .and_then(|t| t.last.as_ref())
            .map(|(frame, parts)| {
                std::iter::once(*frame as f64)
                    .chain(parts.iter().flat_map(|&(part, ms)| {
                        let [code, id] = part.code();

                        [code, id, ms]
                    }))
                    .collect()
            })
            .unwrap_or_default()
    }
}
