//! Point clouds: COPC (Cloud Optimized Point Cloud: a LAZ 1.4 file whose points are grouped in the nodes of an
//! octree, each node a LAZ chunk read by an HTTP range request), the traversal of its octree for a view, and the points
//! ready for the GPU. No WebGL, no I/O: tested natively.
//!
//! - `las`: the LAS 1.4 header and its variable length records (the COPC info, the LAZ items, the WKT of the CRS)
//! - `copc`: the COPC info, the hierarchy pages and the octree they describe (`Hierarchy`), loaded page by page
//! - `ept`: an EPT's metadata and hierarchy files, as COPC's info and pages (the same octree)
//! - `potree`: a Potree 2.0's metadata and hierarchy chunks, as COPC's, and its nodes' points (DEFAULT, BROTLI)
//! - `potree1`: a Potree 1.x's metadata and hierarchy files, as EPT's, its nodes' files decoded as `potree`'s
//! - `traversal`: the nodes to draw and to load for a view, by screen-space error within a point budget
//! - `frame`: the coordinates of the file (its CRS) to ECEF offsets, through a grid of positions computed exactly
//! - `points`: the records of a chunk to the vertices of the GPU (`STRIDE` bytes each)
//! - `stream`: what the engines' layers share apart from the GPU: the style, the requests' rate, the nodes' grids
//! - `files`: a cloud cut in files: those over the view, the nearest first; a VPC's; `LiDAR HD`'s tiles'
//! - `style`: the default classes and ramp of the altitudes, the textures drawn from them
//! - `laz` (feature `laz`): the LAZ decompression of a chunk, by the `laz` crate
//! - `decode` (feature `laz`): a node's points to vertices, as the decoding workers and the native engine decode them
//! - `module` (feature `module`): the entry point of the point cloud module, run by the decoding workers
//!
//! The engine holds all of it but the LAZ decoder, which is the point cloud module of its own (`isard_points_bg.wasm`),
//! loaded by the decoding workers with the first point cloud: the engines do not grow by it.
//!
//! Every size and offset read from the network is checked before it is used or allocated: a malformed file is an
//! error, never a panic.

#![forbid(unsafe_code)]

pub mod copc;
#[cfg(feature = "laz")]
pub mod decode;
pub mod ept;
pub mod files;
pub mod frame;
pub mod las;
#[cfg(any(feature = "laz", test))]
pub mod laz;
#[cfg(feature = "module")]
mod module;
pub mod points;
pub mod potree;
pub mod potree1;
pub mod stream;
pub mod style;
pub mod traversal;
