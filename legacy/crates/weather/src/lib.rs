//! Weather: the particles of the flow layers (wind maps, currents) carried by a field of velocities, drawn by the
//! engine's flow layer. No GPU, no I/O: tested natively. Slice 22 moved its readers to `isard_layers::fields` (the
//! grids in `isard_data::grids`) and the street wind to `isard_analysis::street_wind`; the particles go to
//! `isard_graphic_engine::scene` next, and this crate with them.

#![forbid(unsafe_code)]

pub mod flow;
