//! A tile's line pieces sorted by the parts they are drawn in over the relief (`features::parts`): each sublayer's
//! pieces laid out by bucket, each bucket drawn with the vertices of its parts alone (`VectorLayer::record_lines`). A
//! tile is sorted again as the relief under it changes, one at a time.

use super::Tile;
use crate::render::draw::memory::Memory;
use crate::render::layers::features::parts::{PartsPipeline, PartsReading, Read};
use isard_core::cartography::vector_tiles::{TilePiece, sorted_by_parts};
use isard_core::draw::gpu::Gpu;

/// A tile's sorting under way: the tile, its pieces' parts being read
pub(super) struct Sorting {
    key: u32,
    reading: PartsReading,
}

impl Sorting {
    /// Starts sorting tile `key` (its overlay prepared this frame, `overlay` its group), the relief at `generation`
    pub(super) fn start(
        (gpu, memory): ((&wgpu::Device, &wgpu::Queue), &Memory),
        pipeline: &PartsPipeline,
        (key, tile, overlay): (u32, &Tile, &wgpu::BindGroup),
        generation: u64,
    ) -> Option<Self> {
        let reading = PartsReading::start(
            gpu,
            pipeline,
            (
                memory.objects().buffer(&tile.pieces),
                size_of::<TilePiece>() as u64,
                overlay,
            ),
            (tile.serial, generation),
        )?;

        Some(Self { key, reading })
    }

    /// The tile it sorts
    pub(super) fn key(&self) -> u32 {
        self.key
    }

    /// Once read back: the tile's pieces sorted, uploaded in the place of its pieces if it is still the one sorted (not
    /// cut again meanwhile); whether it is done (failed too)
    pub(super) fn finish(&self, gpu: &dyn Gpu, tile: Option<&mut Tile>) -> bool {
        let (serial, generation) = self.reading.of();
        let Some(tile) = tile.filter(|t| t.serial == serial) else {
            return !matches!(self.reading.read(|_, _: &[TilePiece]| ()), Read::Waiting);
        };
        let (pieces, buckets) = match self
            .reading
            .read(|parts, pieces| sorted_by_parts(pieces, parts, &tile.line_ranges))
        {
            Read::Waiting => return false,
            Read::Failed => return true,
            Read::Done(sorted) => sorted,
        };

        // In their own buffer, as many
        gpu.write(&tile.pieces, 0, bytemuck::cast_slice(&pieces));
        tile.sorted = Some((generation, buckets));

        true
    }
}
