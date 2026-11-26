//! The GPU time of the parts of a frame (`setGpuTiming`, read by `map.report()` and `bun run profile`): WebGPU writes
//! timestamps at the start and the end of a pass only, so a timed frame draws each part in a pass of its own (the
//! backdrop, the ground, each layer, the shadows; the scene's depths and the layers' passes off the frame are passes
//! already, each counted to its part), its samples kept from one to the next: slower than a frame drawn in one pass.
//! The timestamps are resolved into a buffer read a few frames later, without waiting for the GPU. On a device with
//! `timestamp-query` (WebGPU; not the WebGL2 fallback), off until asked for: a frame drawn untimed costs nothing more.
//! On a GPU drawing by tiles (Apple's) the passes overlap and each loads and stores the samples: the parts add up to
//! more than the frame, to compare from a move to another

use super::{Engine, map_to_read};
use std::cell::RefCell;
use wasm_bindgen::prelude::*;

/// Parts of a frame timed at most
const PARTS: u32 = 128;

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

/// The parts of the frame being encoded: their timestamps' pairs in the query set, in order
pub(super) struct FrameParts<'a> {
    queries: &'a wgpu::QuerySet,
    pub(super) parts: Vec<Part>,
}

impl<'a> FrameParts<'a> {
    /// The first of the two timestamps of a new part's pass; None past `PARTS`
    fn slot(&mut self, part: Part) -> Option<u32> {
        let k = self.parts.len() as u32;

        (k < PARTS).then(|| {
            self.parts.push(part);
            2 * k
        })
    }

    /// The timestamps of the pass of a new part; None past `PARTS`
    pub(super) fn next(&mut self, part: Part) -> Option<wgpu::RenderPassTimestampWrites<'a>> {
        self.slot(part).map(|k| wgpu::RenderPassTimestampWrites {
            query_set: self.queries,
            beginning_of_pass_write_index: Some(k),
            end_of_pass_write_index: Some(k + 1),
        })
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

    /// The timestamps of a compute pass (WebGPU's and native: the fallback has none)
    #[cfg_attr(feature = "webgl", expect(dead_code, reason = "no compute on the WebGL2 fallback"))]
    pub fn compute(&mut self) -> Option<wgpu::ComputePassTimestampWrites<'a>> {
        let layer = self.layer;
        let parts = self.parts.as_mut()?;
        let queries = parts.queries;

        parts
            .slot(Part::Layer(layer))
            .map(|k| wgpu::ComputePassTimestampWrites {
                query_set: queries,
                beginning_of_pass_write_index: Some(k),
                end_of_pass_write_index: Some(k + 1),
            })
    }
}

/// A frame's timestamps on their way back: its number, its parts, the buffer they are copied into and whether it is
/// mapped
struct Pending {
    frame: u64,
    parts: Vec<Part>,
    buffer: wgpu::Buffer,
    mapped: crate::engine::Mapped,
}

/// The query set and the resolve buffer, the frames waiting for their times, the last frame read
pub(super) struct Timing {
    queries: wgpu::QuerySet,
    resolve: wgpu::Buffer,
    pending: RefCell<Vec<Pending>>,
    /// Buffers mapped and read, used again
    spare: RefCell<Vec<wgpu::Buffer>>,
    last: Option<(u64, Vec<(Part, f64)>)>,
}

impl Timing {
    fn new(device: &wgpu::Device) -> Self {
        Self {
            queries: device.create_query_set(&wgpu::QuerySetDescriptor {
                label: Some("gpu timing"),
                ty: wgpu::QueryType::Timestamp,
                count: 2 * PARTS,
            }),
            resolve: device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("gpu timing"),
                size: u64::from(2 * PARTS) * 8,
                usage: wgpu::BufferUsages::QUERY_RESOLVE | wgpu::BufferUsages::COPY_SRC,
                mapped_at_creation: false,
            }),
            pending: RefCell::default(),
            spare: RefCell::default(),
            last: None,
        }
    }

    /// The parts of a frame to encode
    pub(super) fn frame(&self) -> FrameParts<'_> {
        FrameParts {
            queries: &self.queries,
            parts: Vec::new(),
        }
    }

    /// The frame's timestamps resolved and copied into a buffer to read (`poll`), after its passes
    pub(super) fn finish(
        &self,
        device: &wgpu::Device,
        encoder: &mut wgpu::CommandEncoder,
        (frame, parts): (u64, Vec<Part>),
    ) -> Option<wgpu::Buffer> {
        if parts.is_empty() {
            return None;
        }

        let bytes = parts.len() as u64 * 16;
        let buffer = self.spare.borrow_mut().pop().unwrap_or_else(|| {
            device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("gpu timing read"),
                size: u64::from(2 * PARTS) * 8,
                usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
                mapped_at_creation: false,
            })
        });

        encoder.resolve_query_set(&self.queries, 0..2 * parts.len() as u32, &self.resolve, 0);
        encoder.copy_buffer_to_buffer(&self.resolve, 0, &buffer, 0, bytes);
        self.pending.borrow_mut().push(Pending {
            frame,
            parts,
            buffer: buffer.clone(),
            mapped: crate::engine::Mapped::default(),
        });

        Some(buffer)
    }

    /// Maps the buffer of the frame just submitted
    pub(super) fn map(&self, buffer: &wgpu::Buffer) {
        if let Some(pending) = self.pending.borrow().iter().find(|p| &p.buffer == buffer) {
            map_to_read(buffer, &pending.mapped);
        }
    }

    /// Reads the frames whose buffers are mapped: the last one read becomes the last frame
    pub(super) fn poll(&mut self, period: f32) {
        let (ready, waiting): (Vec<_>, Vec<_>) =
            self.pending.take().into_iter().partition(|p| p.mapped.get().is_some());

        *self.pending.borrow_mut() = waiting;
        for pending in ready {
            if pending.mapped.get() == Some(true) {
                let times: Vec<u64> = pending
                    .buffer
                    .slice(..)
                    .get_mapped_range()
                    .ok()
                    .map(|range| bytemuck::cast_slice::<u8, u64>(&range[..pending.parts.len() * 16]).to_vec())
                    .unwrap_or_default();

                pending.buffer.unmap();
                if times.len() == 2 * pending.parts.len() {
                    let parts = pending
                        .parts
                        .iter()
                        .zip(times.as_chunks::<2>().0)
                        .map(|(&part, &[start, end])| {
                            (part, end.saturating_sub(start) as f64 * f64::from(period) / 1e6)
                        })
                        .collect();

                    if self.last.as_ref().is_none_or(|(f, _)| *f < pending.frame) {
                        self.last = Some((pending.frame, parts));
                    }
                }
            }
            self.spare.borrow_mut().push(pending.buffer);
        }
    }
}

#[wasm_bindgen]
impl Engine {
    /// Times the parts of each frame on the GPU (`gpuTimings`); false if the device cannot
    /// (`timestamp-query`)
    #[wasm_bindgen(js_name = setGpuTiming)]
    pub fn set_gpu_timing(&mut self, on: bool) -> bool {
        let supported = self.gpu.device.features().contains(wgpu::Features::TIMESTAMP_QUERY);

        self.timing = (on && supported).then(|| self.timing.take().unwrap_or_else(|| Timing::new(&self.gpu.device)));
        (self.redraw)();

        on && supported
    }

    /// The GPU time of the last frame measured: its number, then each part's code, layer id and milliseconds
    #[wasm_bindgen(js_name = gpuTimings)]
    #[must_use]
    pub fn gpu_timings(&self) -> Vec<f64> {
        self.timing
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
