//! Domain · lidar — point clouds: their formats read (COPC, EPT, Potree 2.0 and 1.x, LAS and LAZ), their points placed
//! from the file's CRS and made into the GPU's vertices, their colors, the files of a cloud cut in tiles; does not know
//! how the octree is traversed (the graphic engine's `streaming`) or how the points are drawn (its `renderer`).
//!
//! - `las`: the LAS header (1.0 to 1.4) and its variable length records (the COPC info, the LAZ items, the WKT of the
//!   CRS)
//! - `laz` (feature `laz`): LAZ decompressed into point records, a COPC chunk or a whole file, by the `laz` crate
//! - `copc`: the COPC info and its hierarchy pages, the nodes' keys and cubes
//! - `ept`: an EPT's metadata and hierarchy files, as COPC's info and pages
//! - `potree`: a Potree 2.0's metadata, hierarchy chunks and nodes' points (`DEFAULT`, `BROTLI` with the feature
//!   `brotli`)
//! - `potree1`: a Potree 1.x's metadata, hierarchy files and nodes' files
//! - `frame`: the file's coordinates to ECEF, through a grid of positions computed exactly by the CRS
//! - `points`: a node's points, in any of these formats, made into the GPU's vertices
//! - `files`: a cloud cut in files, those of a VPC and of `LiDAR HD`'s index
//! - `task`: what the streaming asks for (a head, a page, a cell's files, a node's points) downloaded through the
//!   `Fetch` port and decoded, on the application's threads or the page's decoding workers alike
//! - `style`: the default classes and ramp of the altitudes, the textures drawn from them, the range of the intensities
//!
//! The LAZ decompression and Brotli are features: only the decoding workers' modules (`bindings/points`,
//! `bindings/potree`) and the native engine carry them. Every size and offset read from the network is checked before
//! it is used or allocated: a malformed file is an error, never a panic.

pub mod copc;
pub mod ept;
pub mod files;
pub mod frame;
pub mod las;
#[cfg(any(feature = "laz", test))]
pub mod laz;
pub mod points;
pub mod potree;
pub mod potree1;
pub mod source;
pub mod style;
pub mod task;
