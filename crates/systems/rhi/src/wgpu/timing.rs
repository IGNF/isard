//! The time of the parts of a frame on the GPU: WebGPU writes timestamps at the start and the end of a pass only, so a
//! frame measured draws each part in a pass of its own (`Commands::frame_pass`), slower than one pass. The timestamps are
//! resolved into a buffer read a few frames later, without waiting for the GPU; a frame not measured costs nothing more.
//!
//! On a GPU drawing by tiles (Apple's) the passes overlap and each loads and stores the samples: the parts add up to more
//! than the frame, to compare from one measure to another.

use super::memory::{Mapped, map_to_read};
use crate::encode::TimedPart;
use std::cell::RefCell;

/// Parts of a frame timed at most
const PARTS: u32 = 128;

/// A frame measured: its number, its parts and their time (ms)
pub type Times = (u64, Vec<(TimedPart, f64)>);

/// The parts of the frame being encoded: their timestamps' pairs in the query set, in order
pub struct FrameParts<'a> {
    queries: &'a wgpu::QuerySet,
    /// The parts begun so far
    pub parts: Vec<TimedPart>,
}

impl<'a> FrameParts<'a> {
    /// The timestamps of the pass of a new part; None past `PARTS`
    pub fn next(&mut self, part: TimedPart) -> Option<wgpu::RenderPassTimestampWrites<'a>> {
        let first = 2 * self.parts.len() as u32;

        (first < 2 * PARTS).then(|| {
            self.parts.push(part);
            wgpu::RenderPassTimestampWrites {
                query_set: self.queries,
                beginning_of_pass_write_index: Some(first),
                end_of_pass_write_index: Some(first + 1),
            }
        })
    }
}

/// A frame's timestamps on their way back: its number, its parts, the buffer they are copied into and whether it is
/// mapped
struct Pending {
    frame: u64,
    parts: Vec<TimedPart>,
    buffer: wgpu::Buffer,
    mapped: Mapped,
}

impl Pending {
    /// Its parts and their times (ms), read from its buffer mapped, a timestamp being `period` nanoseconds; None when
    /// the buffer gives nothing to read
    fn times(&self, period: f32) -> Option<Vec<(TimedPart, f64)>> {
        let range = self.buffer.slice(..).get_mapped_range().ok()?;
        let stamps = range.as_chunks::<8>().0.iter().map(|&bytes| u64::from_le_bytes(bytes));
        let stamps: Vec<u64> = stamps.take(2 * self.parts.len()).collect();

        Some(
            self.parts
                .iter()
                .zip(stamps.as_chunks::<2>().0)
                .map(|(&part, &[start, end])| (part, end.saturating_sub(start) as f64 * f64::from(period) / 1e6))
                .collect(),
        )
    }
}

/// The times of the parts of the frames: the query set and the resolve buffer, the frames waiting for their times, the
/// last frame read
pub struct Timing {
    queries: wgpu::QuerySet,
    resolve: wgpu::Buffer,
    pending: RefCell<Vec<Pending>>,
    /// Buffers mapped and read, used again
    spare: RefCell<Vec<wgpu::Buffer>>,
    last: RefCell<Option<Times>>,
}

impl Timing {
    /// On `device`; None when it has no timestamps (`timestamp-query`)
    #[must_use]
    pub fn new(device: &wgpu::Device) -> Option<Self> {
        if !device.features().contains(wgpu::Features::TIMESTAMP_QUERY) {
            return None;
        }

        Some(Self {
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
            last: RefCell::new(None),
        })
    }

    /// The parts of a frame to encode
    #[must_use]
    pub fn frame(&self) -> FrameParts<'_> {
        FrameParts {
            queries: &self.queries,
            parts: Vec::new(),
        }
    }

    /// The frame's timestamps resolved and copied into a buffer to read (`poll`), after its passes
    pub fn finish(
        &self,
        device: &wgpu::Device,
        encoder: &mut wgpu::CommandEncoder,
        (frame, parts): (u64, Vec<TimedPart>),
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
            mapped: Mapped::default(),
        });

        Some(buffer)
    }

    /// Maps the buffer of the frame just submitted
    pub fn map(&self, buffer: &wgpu::Buffer) {
        if let Some(pending) = self.pending.borrow().iter().find(|p| &p.buffer == buffer) {
            map_to_read(buffer, &pending.mapped);
        }
    }

    /// Reads the frames whose buffers are mapped, a timestamp being `period` nanoseconds: the last one read becomes the
    /// last frame
    pub fn poll(&self, period: f32) {
        let (ready, waiting): (Vec<_>, Vec<_>) =
            self.pending.take().into_iter().partition(|p| p.mapped.get().is_some());

        *self.pending.borrow_mut() = waiting;
        for pending in ready {
            if pending.mapped.get() == Some(true) {
                let parts = pending.times(period);

                pending.buffer.unmap();

                let mut last = self.last.borrow_mut();

                if let Some(parts) = parts
                    && last.as_ref().is_none_or(|(frame, _)| *frame < pending.frame)
                {
                    *last = Some((pending.frame, parts));
                }
            }
            self.spare.borrow_mut().push(pending.buffer);
        }
    }

    /// The last frame measured
    #[must_use]
    pub fn last(&self) -> Option<Times> {
        self.last.borrow().clone()
    }
}

/// No more measured, between two frames: destroyed, as a browser keeps the memory of what is only dropped (`memory`)
impl Drop for Timing {
    fn drop(&mut self) {
        self.queries.destroy();
        self.resolve.destroy();
        for buffer in self.spare.get_mut() {
            buffer.destroy();
        }
        for pending in self.pending.get_mut() {
            pending.buffer.destroy();
        }
    }
}
