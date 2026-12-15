//! The data the engine draws, with their style, without knowing where they come from: no MapLibre style, no tile
//! format. The domain crates fill them; the engine draws them.
//!
//! - `features`: the value of a feature's property, whatever format it was read from
//! - `grids`: values on a grid of longitudes and latitudes (a model's field)
//! - `zip`: the entries of a zip archive (a zipped Shapefile, a SOG file)
//! - `style`: the style of each feature as the engine draws it, a named layout per primitive (fill, line, circle,
//!   extrusion)
//!
//! The other modules (the rest of `features`, the rest of `style`: its rules and `Binding`) come here as they
//! are ported: see `docs/contribute/target.md`.

#![forbid(unsafe_code)]

pub mod features;
pub mod grids;
pub mod style;
pub mod zip;
