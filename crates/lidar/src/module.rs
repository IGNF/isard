//! The point cloud module (`isard_points_bg.wasm`): what the decoding workers run on the chunks of a COPC file, loaded
//! with the first point cloud. Nothing of the engine: the LAZ decoder, the records to vertices (`decode`: a COPC chunk,
//! an EPT node's whole file, a Potree node); the files of a vector tile of `LiDAR HD`'s tiles (`files`).

use crate::frame::Grid;
use crate::points::Layout;
use wasm_bindgen::prelude::*;

/// The vertices (`STRIDE` bytes each, see `points`) of a COPC chunk of `count` points. `laz`: the data of the LAZ
/// VLR; `layout`: format, record length, scale and offset of the header; `grid`: the positions of the node's square
/// (`Grid::numbers`)
#[wasm_bindgen(js_name = decodeCopc)]
pub fn decode_copc(chunk: &[u8], laz: &[u8], layout: &[f64], grid: &[f64], count: u32) -> Result<Vec<u8>, JsValue> {
    let error = |e: String| JsValue::from_str(&e);

    crate::decode::copc(
        chunk,
        laz,
        &Layout::parse(layout).map_err(error)?,
        &Grid::parse(grid).map_err(error)?,
        count,
    )
    .map_err(error)
}

/// The vertices of a whole LAS or LAZ file (an EPT node), its layout read from its header. `grid`: the positions of
/// the node's square (`Grid::numbers`)
#[wasm_bindgen(js_name = decodeLazFile)]
pub fn decode_laz_file(file: &[u8], grid: &[f64]) -> Result<Vec<u8>, JsValue> {
    let error = |e: String| JsValue::from_str(&e);

    crate::decode::laz_file(file, &Grid::parse(grid).map_err(error)?).map_err(error)
}

/// The vertices of a Potree 2.0 node's `count` points, as its layout stores them (`potree::Layout::numbers`),
/// decompressed first when `BROTLI`. `grid`: the positions of the node's square (`Grid::numbers`)
#[wasm_bindgen(js_name = decodePotree)]
pub fn decode_potree(bytes: &[u8], layout: &[f64], grid: &[f64], count: u32) -> Result<Vec<u8>, JsValue> {
    let error = |e: String| JsValue::from_str(&e);

    crate::decode::potree(
        bytes,
        &crate::potree::Layout::parse(layout).map_err(error)?,
        &Grid::parse(grid).map_err(error)?,
        count,
    )
    .map_err(error)
}

/// The files of a vector tile of `LiDAR HD`'s tiles (`tile`: its zoom, column and row), as bytes (`files::to_bytes`):
/// read in the decoding workers, the engine carrying no vector tile decoder
#[wasm_bindgen(js_name = readLidarHdTile)]
pub fn read_lidar_hd_tile(bytes: &[u8], tile: &[u32]) -> Result<Vec<u8>, JsValue> {
    let [z, x, y] = *tile else {
        return Err(JsValue::from_str("a tile: zoom, column, row"));
    };

    crate::files::lidar_hd_tile(bytes, (z, x, y))
        .map(|files| crate::files::to_bytes(&files))
        .map_err(|e| JsValue::from_str(&e))
}
