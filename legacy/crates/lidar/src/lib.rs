//! The style the page sets on a point cloud, as the engines' point cloud layers read it, until the layer moves to
//! `isard-layers::lidar` (slice 21.5). The formats, their points made into vertices, their colors, the files of a cloud
//! cut in tiles and its tree are `isard_layers::lidar`'s; which of its nodes are drawn and loaded,
//! `isard_graphic_engine::streaming`'s.
//!
//! - `stream`: the style the page sets, its numbers read

#![forbid(unsafe_code)]

pub mod stream;
