//! Computations on what the map shows, without a GPU or I/O: tested natively.
//!
//! - `street_wind`: the wind through a city's streets, as a potential flow round its buildings' footprints
//!
//! `visibility` (viewsheds, lines of sight, clipping) comes here as it is ported: see `docs/contribute/target.md`.

#![forbid(unsafe_code)]

pub mod street_wind;
