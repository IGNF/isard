//! Where things are on the screen and what the GPU gets from them: the camera and its views (the flat views placed by
//! `isard-geodesy`'s projections, the bodies its ellipsoids), the geometry made ready for
//! the GPU, and each trade's computations in its own folder. No GPU, no I/O: tested natively.
//!
//! The base, which every trade uses:
//!
//! - `view`: what the camera sees: the camera and its projections, anchors, the sun
//! - `loading`: the loading state of the tiles of the layers loaded by tree (3D Tiles, point clouds), the GPU memory
//!   budget they share
//! - `draw`: what the draw lists of the renderer (`isard_graphic_engine::renderer`) take from the camera and the tiles:
//!   the view's uniforms, a layer's anchor over the ground, the page's effects
//! - `raster`: what a raster layer's mask leaves of a tile (slice 15)

#![forbid(unsafe_code)]

pub mod draw;
pub mod loading;
pub mod raster;
pub mod view;
