//! A tile's line pieces sorted by the parts they are drawn in over the relief (`features::parts`): each sublayer's
//! pieces laid out by bucket, each bucket drawn with the vertices of its parts alone (`VectorLayer::record_lines`). A
//! tile is sorted again as the relief under it changes, one at a time.

use super::Tile;
use crate::render::layers::features::parts::{PartsPipeline, PartsReading, Read};
use geo::mesh::vector_tiles::{TilePiece, sorted_by_parts};
use wgpu::util::DeviceExt as _;

/// A tile's sorting under way: the tile, its pieces' parts being read
pub(super) struct Sorting {
    key: u32,
    reading: PartsReading,
}

impl Sorting {
    /// Starts sorting tile `key` (its overlay prepared this frame), the relief at `generation`
    pub(super) fn start(
        gpu: (&wgpu::Device, &wgpu::Queue),
        pipeline: &PartsPipeline,
        (key, tile): (u32, &Tile),
        generation: u64,
    ) -> Option<Self> {
        let reading = PartsReading::start(
            gpu,
            pipeline,
            (&tile.pieces, size_of::<TilePiece>() as u64, tile.overlay.group()),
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
    pub(super) fn finish(&self, device: &wgpu::Device, tile: Option<&mut Tile>) -> bool {
        let (parts, bytes) = match self.reading.read() {
            Read::Waiting => return false,
            Read::Failed => return true,
            Read::Done(parts, bytes) => (parts, bytes),
        };
        let (serial, generation) = self.reading.of();
        let Some(tile) = tile.filter(|t| t.serial == serial) else {
            return true;
        };
        let pieces: Vec<TilePiece> = bytemuck::pod_collect_to_vec(&bytes);
        let (pieces, buckets) = sorted_by_parts(&pieces, &parts, &tile.line_ranges);

        tile.pieces = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("vector pieces"),
            contents: bytemuck::cast_slice(&pieces),
            usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_SRC,
        });
        tile.sorted = Some((generation, buckets));

        true
    }
}
