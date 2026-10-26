//! What is drawn, and what the drawing shares.
//!
//! - The ground: `raster` (the raster pool and the ground pass, the relief: a pass of the frame, not a `Layer`),
//!   `backdrop` (the sky, the globe's base).
//! - The layers drawn over it (`layer::Layer`), one module each: `features` (lines, circles, fills: the base of the
//!   feature layers), `vectors`, `extrusions`, `network`, `symbols`, `flow`, `ground` (the application's GLSL over the
//!   ground), `custom`; with the `tiles3d` feature, `tiles3d`, `models`, `points`.
//! - What they share: `gl` (WebGL helpers: programs, uniforms, tables, depth state), `overlay` (positions relative to
//!   the camera, picking ids), `drape` (the relief under a draped layer).

pub(crate) mod backdrop;
pub(crate) mod custom;
pub(crate) mod drape;
pub(crate) mod extrusions;
pub(crate) mod features;
pub(crate) mod flow;
pub(crate) mod gl;
pub(crate) mod ground;
#[cfg(feature = "tiles3d")]
pub(crate) mod models;
pub(crate) mod network;
pub(crate) mod overlay;
#[cfg(feature = "tiles3d")]
pub(crate) mod points;
pub(crate) mod raster;
pub(crate) mod symbols;
#[cfg(feature = "tiles3d")]
pub(crate) mod tiles3d;
pub(crate) mod vectors;
