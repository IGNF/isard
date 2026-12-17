//! The parts pieces of lines are drawn in over the relief, told by the GPU (#424): drawn as they came, each piece took
//! the vertices of the most parts (`scene::pieces::RELIEF_SEGMENTS`), every one of them working its piece out again,
//! though most lie on ground smooth enough for one. A pass over the relief tells each piece's parts into a texel of a
//! target (`Material::LineParts`: `lines.wgsl`'s `vertex_parts`, off the frame), read back with the pieces as the GPU
//! holds them (`PartsReading`): their layer lays them out by bucket (`scene::pieces::BUCKETS`, `by_parts`), each bucket
//! drawn with the vertices of its parts alone.
//!
//! The pass is a draw like any other: the layer lists it (`PartsReading::span`) in a list of its own the frame the
//! reading starts, into the reading's target (`PartsReading::target`, its `Resources::offscreen`); the target and the
//! pieces are read back through the GPU's memory (`Gpu::read`, `Gpu::read_buffer`), on every backend.

use crate::renderer::draw::Span;
use crate::renderer::graph::Target;
use crate::scene::pieces::{BUCKETS, PARTS_STRIDE, RELIEF_SEGMENTS};
use isard_rhi::encode::DepthOps;
use isard_rhi::memory::{Buffer, Gpu, Image, Read, TargetFormat};
use std::borrow::Cow;

/// Pieces a row of the parts pass's target holds (`lines.wgsl`'s `PARTS_ROW`)
pub const PARTS_ROW: u32 = 1024;

const _: () = assert!(RELIEF_SEGMENTS == BUCKETS[3]);
const _: () = assert!(2 * (BUCKETS[3] + 1) <= PARTS_STRIDE);

/// A reading under way: what it reads for (a serial telling its layer's pieces, the relief's generation), its pieces'
/// count, the target their parts are drawn into, and the parts and the pieces read back, kept as each arrives
pub struct PartsReading {
    serial: u64,
    generation: u64,
    count: u32,
    target: Image,
    reads: [Read; 2],
    arrived: [Option<Vec<u8>>; 2],
}

impl PartsReading {
    /// Starts reading the parts of the `count` pieces of `pieces` for `serial` and the relief at `generation`: its
    /// target made, the parts and the pieces asked of the memory, read once the frame has drawn the pass (`span`,
    /// listed by the caller this frame). None without pieces
    ///
    /// # Errors
    ///
    /// When the target passes the GPU's largest texture
    pub fn start(
        gpu: &dyn Gpu,
        (pieces, count): (&Buffer, u32),
        (serial, generation): (u64, u64),
    ) -> Result<Option<Self>, String> {
        if count == 0 {
            return Ok(None);
        }

        let rows = count.div_ceil(PARTS_ROW);
        let target = gpu.target(TargetFormat::Ids, (PARTS_ROW, rows))?;
        let reads = [gpu.read(&target, (0, 0, PARTS_ROW, rows)), gpu.read_buffer(pieces)];

        Ok(Some(Self {
            serial,
            generation,
            count,
            target,
            reads,
            arrived: [None, None],
        }))
    }

    /// The pass's one span: each piece an instance, a small triangle over its texel, the target's rows told by the
    /// first vertex (`3 * rows`)
    #[must_use]
    pub fn span(&self) -> Span {
        let rows = self.count.div_ceil(PARTS_ROW);

        Span::instances((0, self.count), (3 * rows, 3 * rows + 3))
    }

    /// The target the pass draws into, cleared, kept to be read
    #[must_use]
    pub fn target(&self) -> Target<'_> {
        Target {
            colors: vec![&self.target],
            depth: None,
            layer: 0,
            load_colors: false,
            keep_colors: true,
            depth_ops: DepthOps::default(),
            mips: &[],
        }
    }

    /// The serial and the relief's generation it reads for
    #[must_use]
    pub fn of(&self) -> (u64, u64) {
        (self.serial, self.generation)
    }

    /// What `take` makes of each piece's parts and the pieces (`T`) once both are read back from `gpu`
    pub fn read<T: bytemuck::Pod, R>(&mut self, gpu: &dyn Gpu, take: impl FnOnce(&[u32], &[T]) -> R) -> Reading<R> {
        for (arrived, read) in self.arrived.iter_mut().zip(&self.reads) {
            if arrived.is_none() {
                match gpu.take(read) {
                    None => {}
                    Some(Ok(bytes)) => *arrived = Some(bytes),
                    Some(Err(_)) => return Reading::Failed,
                }
            }
        }

        let [Some(parts), Some(pieces)] = &self.arrived else {
            return Reading::Waiting;
        };
        let parts = seen::<u32>(&parts[..(self.count as usize * 4).min(parts.len())]);

        Reading::Done(take(&parts, &seen::<T>(pieces)))
    }
}

/// What a reading gave (`PartsReading::read`)
pub enum Reading<R> {
    /// Not read back yet
    Waiting,
    /// Could not be read
    Failed,
    /// What was made of the parts and the pieces
    Done(R),
}

/// `bytes` seen as `T`s: in place where aligned, else copied out
fn seen<T: bytemuck::Pod>(bytes: &[u8]) -> Cow<'_, [T]> {
    bytemuck::try_cast_slice(bytes).map_or_else(|_| Cow::Owned(bytemuck::pod_collect_to_vec(bytes)), Cow::Borrowed)
}
