//! Domain · defense — what a military plan shows on the map (`isard/military`).
//!
//! - `tactical`: the tactical graphics, the lines and areas of a plan from their symbol code and control points
//! - `symbols`: the units' symbols, one image per symbol code asked of the application's provider (the contract
//!   "SIDC → image"), and what a layer keeps of each: its name among the map's images, its offset
//! - `api`: `addMilitarySymbols` and `addTacticalGraphics` of the public API, declared for wasm-facade (never compiled)

#[cfg(isard_api)]
pub mod api;
pub mod symbols;
pub mod tactical;
