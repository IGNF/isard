//! Computations on what the map shows, and the draws they need, declared through the graphic engine: no backend, no
//! browser, no I/O, tested natively.
//!
//! - `street_wind`: the wind through a city's streets, as a potential flow round its buildings' footprints
//! - `visibility`: what points see (viewsheds, lines of sight) and the clipping volume cutting the 3D layers

#![forbid(unsafe_code)]

pub mod street_wind;
pub mod visibility;
