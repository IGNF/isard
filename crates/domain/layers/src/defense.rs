//! Domain · defense — what a military plan shows on the map (`isard/military`).
//!
//! - `tactical`: the tactical graphics, the lines and areas of a plan from their symbol code and control points
//! - `symbol_images`: the units' symbols on the map, one image per symbol code asked of a provider (the contract
//!   "SIDC → image": milsymbol on the web, `symbols` or the application's own natively), and what a layer keeps of
//!   each: its name among the map's images, its offset
//! - `symbols`: a unit's, an equipment's or an installation's symbol drawn as an image from its symbol code
//!   (MIL-STD-2525, APP-6), with the feature `military-symbols`; the SDK's `defense/symbols.ts` still asks milsymbol
//! - `sidc`: the symbol code read in either form, for the tactical graphics and the symbols drawn
//! - `api`: `addMilitarySymbols` and `addTacticalGraphics` of the public API, declared for wasm-facade (never compiled)

#[cfg(isard_api)]
pub mod api;
mod sidc;
pub mod symbol_images;
#[cfg(feature = "military-symbols")]
pub mod symbols;
pub mod tactical;
