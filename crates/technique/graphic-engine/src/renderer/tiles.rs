//! A vector tile's buffers on the GPU, without knowing what a map is: what its task made ready (`ReadyTile`: the
//! fills' triangles, the lines' pieces and their table, the buildings' blocks, the circles, each sublayer's range of
//! them) uploaded at the frame's upload step (`frame::upload`) into the buffers its draws name (`UploadedTile`).
//!
//! The tile itself is the content of its node in its layer's tree (`spatial::SpatialTree::content`), held by the
//! engine beside the domain's layer: these buffers, with what the picking reads of it and the parts not yet ported.

use super::material::Point;
use crate::scene::{bounds, points};
use glam::DVec2;
use isard_rhi::memory::{Buffer, BufferUse, Gpu, Table, TableFormat};

/// A vector tile as its task made it, ready to upload: its buffers as bytes, each sublayer's range of them (first,
/// end), checked against the buffers' lengths
pub struct ReadyTile<'a> {
    /// Fill vertices (`scene::shapes::Vertex`), as bytes
    pub vertices: &'a [u8],
    /// Their triangles
    pub indices: &'a [u32],
    /// Per sublayer: its top cap, then the rest of its prism (indices)
    pub fill_ranges: Vec<[(u32, u32); 2]>,
    /// Whether the prisms were built (the fills drawn in relief)
    pub prism: bool,
    /// Line pieces with their bends (`PIECE_BYTES` each), as bytes
    pub pieces: &'a [u8],
    /// Feature and length of each line
    pub line_table: &'a [f32],
    /// Per sublayer, its pieces
    pub line_ranges: Vec<(u32, u32)>,
    /// Blocks of the raised sublayers (`material::BLOCK_ATTRIBUTES`' layout), as bytes
    pub blocks: &'a [u8],
    /// Their triangles
    pub block_indices: &'a [u32],
    /// Per sublayer, its blocks' triangles
    pub block_ranges: Vec<(u32, u32)>,
    /// Its circles' points (Mercator, interleaved)
    pub circle_points: &'a [f64],
    /// Each point's feature
    pub circle_feature: &'a [u32],
    /// Per sublayer, its points
    pub circle_ranges: Vec<(u32, u32)>,
    /// The south-west corner of its fills and lines (Mercator)
    pub min: DVec2,
    /// Their north-east corner
    pub max: DVec2,
}

impl ReadyTile<'_> {
    /// Its extent (Mercator): that of its fills and lines, else of its circles (a tile of points alone)
    #[must_use]
    pub fn extent(&self) -> (DVec2, DVec2) {
        if (self.max - self.min).max_element() > 0.0 {
            return (self.min, self.max);
        }

        bounds(&points(self.circle_points)).unwrap_or((self.min, self.max))
    }
}

/// A vector tile's buffers on the GPU, each sublayer's range of them; its circles offsets from `origin`
pub struct UploadedTile {
    /// The middle of its extent (Mercator): the origin of its circles' offsets, and its anchor's
    pub origin: DVec2,
    /// Its fills' vertices (`scene::shapes::Vertex`)
    pub fill_vertices: Buffer,
    /// Their triangles
    pub fill_indices: Buffer,
    /// Per sublayer: its top cap, then the rest of its prism (indices)
    pub fill_ranges: Vec<[(u32, u32); 2]>,
    /// Whether its fills' prisms are built (drawn in relief)
    pub prism: bool,
    /// Its line pieces (`PIECE_BYTES` each)
    pub pieces: Buffer,
    /// The table of its lines: each one's feature and length
    pub line_table: Table,
    /// Per sublayer: its pieces
    pub line_ranges: Vec<(u32, u32)>,
    /// Its blocks
    pub blocks: Buffer,
    /// Their triangles
    pub block_indices: Buffer,
    /// Per sublayer: its blocks' triangles
    pub block_ranges: Vec<(u32, u32)>,
    /// Its circles (`Point`)
    pub points: Buffer,
    /// Per sublayer, its circles
    pub circle_ranges: Vec<(u32, u32)>,
}

impl UploadedTile {
    /// `ready` written into `gpu`'s memory
    ///
    /// # Errors
    ///
    /// Its line table past the GPU's largest table
    pub fn upload(gpu: &dyn Gpu, ready: &ReadyTile) -> Result<Self, String> {
        let (min, max) = ready.extent();
        let origin = (min + max) / 2.0;
        let line_table = gpu.table(TableFormat::Rg32Float, ready.line_table.len() / 2)?;
        let circles: Vec<Point> = points(ready.circle_points)
            .iter()
            .zip(ready.circle_feature)
            .map(|(&p, &feature)| Point::new(p - origin, feature))
            .collect();

        gpu.write_table(&line_table, bytemuck::cast_slice(ready.line_table));

        Ok(Self {
            origin,
            fill_vertices: gpu.buffer(BufferUse::Vertices, ready.vertices),
            fill_indices: gpu.buffer(BufferUse::Indices, bytemuck::cast_slice(ready.indices)),
            fill_ranges: ready.fill_ranges.clone(),
            prism: ready.prism,
            pieces: gpu.buffer(BufferUse::Instances, ready.pieces),
            line_table,
            line_ranges: ready.line_ranges.clone(),
            // A large tile's blocks (a pitched view's far tiles of a city: 10 MB and more) at once, mapped at
            // creation: a copy into memory of their own. Written into the queue (`write_buffer`), even a part a
            // frame, they filled the page's transfer buffer and held it until the GPU process caught up
            blocks: gpu.buffer(BufferUse::Vertices, ready.blocks),
            block_indices: gpu.buffer(BufferUse::Indices, bytemuck::cast_slice(ready.block_indices)),
            block_ranges: ready.block_ranges.clone(),
            points: gpu.buffer(BufferUse::Vertices, bytemuck::cast_slice(&circles)),
            circle_ranges: ready.circle_ranges.clone(),
        })
    }

    /// Its fills' vertices (as bytes) and triangles uploaded again (made again with their prisms), their ranges
    pub fn upload_fills(&mut self, gpu: &dyn Gpu, (vertices, indices): (&[u8], &[u32]), ranges: Vec<[(u32, u32); 2]>) {
        self.fill_vertices = gpu.buffer(BufferUse::Vertices, vertices);
        self.fill_indices = gpu.buffer(BufferUse::Indices, bytemuck::cast_slice(indices));
        self.fill_ranges = ranges;
    }

    /// What its buffers hold on the GPU (bytes)
    #[must_use]
    pub fn bytes(&self) -> usize {
        let buffers: u64 = [
            &self.fill_vertices,
            &self.fill_indices,
            &self.pieces,
            &self.blocks,
            &self.block_indices,
            &self.points,
        ]
        .into_iter()
        .map(Buffer::size)
        .sum();

        buffers as usize + self.line_table.bytes()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ready(circle_points: &[f64], (min, max): (DVec2, DVec2)) -> ReadyTile<'_> {
        ReadyTile {
            vertices: &[],
            indices: &[],
            fill_ranges: Vec::new(),
            prism: false,
            pieces: &[],
            line_table: &[],
            line_ranges: Vec::new(),
            blocks: &[],
            block_indices: &[],
            block_ranges: Vec::new(),
            circle_points,
            circle_feature: &[],
            circle_ranges: Vec::new(),
            min,
            max,
        }
    }

    #[test]
    fn a_tile_of_points_alone_takes_their_extent_as_its_own() {
        let points = [0.25, 0.5, 0.75, 0.625];

        assert_eq!(
            ready(&points, (DVec2::ZERO, DVec2::ZERO)).extent(),
            (DVec2::new(0.25, 0.5), DVec2::new(0.75, 0.625))
        );
        assert_eq!(
            ready(&points, (DVec2::ZERO, DVec2::ONE)).extent(),
            (DVec2::ZERO, DVec2::ONE)
        );
    }
}
