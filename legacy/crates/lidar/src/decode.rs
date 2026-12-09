//! A node's points decoded to vertices (`STRIDE` bytes each), as the decoding workers decode them (the point
//! cloud module, `module`) and the native engine does on its own thread: a COPC chunk, a LAS or LAZ file, a Potree
//! node. One implementation, the browser's and the native's.

use crate::frame::Grid;
use crate::points::{Layout, vertices};
use isard_graphic_engine::renderer::meshes::vertices::points::{STRIDE, push};

/// The vertices of a COPC chunk of `count` points. `laz`: the data of the LAZ VLR; `layout`: format, record length,
/// scale and offset of the header; `grid`: the positions of the node's square
///
/// # Errors
///
/// A chunk the LAZ decoder cannot read, or of records shorter than the layout
pub fn copc(chunk: &[u8], laz: &[u8], layout: &Layout, grid: &Grid, count: u32) -> Result<Vec<u8>, String> {
    let records = crate::laz::decompress(chunk, laz, layout.record_length, count as usize)?;

    vertices(&records, layout, grid)
}

/// The vertices of a whole LAS or LAZ file (an EPT node, a Potree 1.x node), its layout read from its header
///
/// # Errors
///
/// A file that is neither, or that the LAZ decoder cannot read
pub fn laz_file(file: &[u8], grid: &Grid) -> Result<Vec<u8>, String> {
    let (layout, records) = crate::laz::decompress_file(file)?;

    vertices(&records, &layout, grid)
}

/// The vertices of a Potree node's `count` points, as its layout stores them, decompressed first when `BROTLI` (with
/// the feature `brotli`)
///
/// # Errors
///
/// A node shorter than its points, or BROTLI without the feature
pub fn potree(bytes: &[u8], layout: &crate::potree::Layout, grid: &Grid, count: u32) -> Result<Vec<u8>, String> {
    let points = crate::potree::decode(bytes, layout, count as usize)?;
    let mut out = Vec::with_capacity(points.len() * STRIDE);

    for ([x, y, z], attributes) in &points {
        push(&mut out, grid.point(*x, *y, *z).as_vec3().to_array(), attributes);
    }

    Ok(out)
}
