//! Point clouds' former traversal: the octree known page by page, the nodes to draw and to load for a view, the style
//! the page sets and the requests' rate. Their formats, their points made into vertices, their colors and the files of
//! a cloud cut in tiles are `isard_layers::lidar`'s; this crate calls them until the traversal moves to
//! `isard-graphic-engine::streaming` (slice 21.2) and the layer to `isard-layers::lidar` (slice 21.5).
//!
//! - `copc`: the octree a cloud's hierarchy pages describe (`Hierarchy`), loaded page by page
//! - `traversal`: the nodes to draw and to load for a view, by screen-space error within a point budget; the files of a
//!   cloud cut in tiles opened, the nearest the view's center first
//! - `stream`: what the engines' layers share apart from the GPU: the style, the requests' rate, the nodes placed and
//!   their grids
//! - `style`: `isard_layers::lidar::style`'s palette and ramp, for `isard_scene::lidar::points` until slice 21.3

#![forbid(unsafe_code)]

pub mod copc;
pub mod stream;
pub mod style;
pub mod traversal;
