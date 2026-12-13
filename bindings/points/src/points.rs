//! The point cloud module (`isard_points_bg.wasm`): what the decoding workers run on a point cloud's nodes, loaded with
//! the first point cloud. A node decoded into the GPU's vertices (`isard_layers::lidar::points`: a COPC chunk, an EPT
//! or Potree 1.x node's whole LAS or LAZ file, a Potree 2.0 node); the files of a vector tile of `LiDAR HD`'s index
//! (`isard_layers::lidar::files::lidar_hd`), the engine carrying no vector tile decoder.

use isard_layers::lidar::files::{self, lidar_hd};
use isard_layers::lidar::frame::PositionGrid;
use isard_layers::lidar::points::{self, Layout};
use isard_layers::lidar::potree;
use wasm_bindgen::prelude::*;

/// A Rust error as the exception the worker catches
#[expect(
    clippy::needless_pass_by_value,
    reason = "called as `map_err(error)` on the `String` errors of isard-layers"
)]
fn error(message: String) -> JsValue {
    JsValue::from_str(&message)
}

/// The vertices (`STRIDE` bytes each, `isard_graphic_engine::renderer::meshes::vertices::points`) of a COPC chunk of
/// `count` points. `laz`: the data of the LAZ VLR; `layout`: format, record length, scale and offset of the header
/// (`Layout::numbers`); `grid`: the positions of the node's square (`PositionGrid::numbers`)
///
/// # Errors
///
/// Malformed numbers, or a chunk the LAZ decoder cannot read
#[wasm_bindgen(js_name = decodeCopc)]
pub fn decode_copc(chunk: &[u8], laz: &[u8], layout: &[f64], grid: &[f64], count: u32) -> Result<Vec<u8>, JsValue> {
    let layout = Layout::parse(layout).map_err(error)?;
    let grid = PositionGrid::parse(grid).map_err(error)?;

    points::copc_vertices(chunk, laz, &layout, &grid, count).map_err(error)
}

/// The vertices of a whole LAS or LAZ file (an EPT node, a Potree 1.x node), its layout read from its header. `grid`:
/// the positions of the node's square (`PositionGrid::numbers`)
///
/// # Errors
///
/// A malformed grid, or a file that is neither LAS nor LAZ
#[wasm_bindgen(js_name = decodeLazFile)]
pub fn decode_laz_file(file: &[u8], grid: &[f64]) -> Result<Vec<u8>, JsValue> {
    let grid = PositionGrid::parse(grid).map_err(error)?;

    points::laz_file_vertices(file, &grid).map_err(error)
}

/// The vertices of a Potree 2.0 node's `count` points, as its layout stores them (`potree::Layout::numbers`),
/// decompressed first when `BROTLI` (the Potree module). `grid`: the positions of the node's square
/// (`PositionGrid::numbers`)
///
/// # Errors
///
/// Malformed numbers, a node shorter than its points, or `BROTLI` in the point cloud module
#[wasm_bindgen(js_name = decodePotree)]
pub fn decode_potree(bytes: &[u8], layout: &[f64], grid: &[f64], count: u32) -> Result<Vec<u8>, JsValue> {
    let layout = potree::Layout::parse(layout).map_err(error)?;
    let grid = PositionGrid::parse(grid).map_err(error)?;

    points::potree_vertices(bytes, &layout, &grid, count).map_err(error)
}

/// The files of a vector tile of `LiDAR HD`'s index (`tile`: its zoom, column and row), as bytes (`files::to_bytes`)
///
/// # Errors
///
/// A tile that is not three numbers, or a malformed vector tile
#[wasm_bindgen(js_name = readLidarHdTile)]
pub fn read_lidar_hd_tile(bytes: &[u8], tile: &[u32]) -> Result<Vec<u8>, JsValue> {
    let [z, x, y] = *tile else {
        return Err(JsValue::from_str("a tile: zoom, column, row"));
    };

    lidar_hd::read_index_tile(bytes, (z, x, y))
        .map(|found| files::to_bytes(&found))
        .map_err(error)
}
