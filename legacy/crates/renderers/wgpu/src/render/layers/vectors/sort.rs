//! A tile's line pieces sorted by the parts they are drawn in over the relief (`features::parts`): each sublayer's
//! pieces laid out by bucket, each bucket drawn with the vertices of its parts alone (`VectorLayer::record_lines`). A
//! tile is sorted again as the relief under it changes, one at a time.

use crate::render::layers::features::parts::{PartsPipeline, PartsReading, Read};
use isard_layers::vector_tiles::mesh::{TilePiece, sorted_by_parts};
use isard_rhi::memory::Gpu;
use isard_rhi::wgpu::memory::Memory;
use isard_scene::cartography::vectors::tile::Tile;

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
                memory.objects().buffer(&tile.uploaded.pieces),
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
            .read(|parts, pieces| sorted_by_parts(pieces, parts, &tile.uploaded.line_ranges))
        {
            Read::Waiting => return false,
            Read::Failed => return true,
            Read::Done(sorted) => sorted,
        };

        // In their own buffer, as many
        gpu.write(&tile.uploaded.pieces, 0, bytemuck::cast_slice(&pieces));
        tile.sorted = Some((generation, buckets));

        true
    }
}
