//! What the base keeps of the raster tiles until their slice takes it: what a raster layer's mask leaves of a tile
//! (`raster`, slice 15). No GPU, no I/O: tested natively.

#![forbid(unsafe_code)]

pub mod raster;
