//! The weather's exports: the flows of a field drawn as trails (`flow`), the wind between the buildings
//! (`street_wind`), a model's file read into grids for the page (`grids`)

pub mod flow;
#[cfg(target_arch = "wasm32")]
pub mod grids;
pub mod street_wind;
