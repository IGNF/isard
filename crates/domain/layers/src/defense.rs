//! Domain · defense — what a military plan shows on the map (`isard/military`).
//!
//! - `tactical`: the tactical graphics, the lines and areas of a plan from their symbol code and control points
//! - `symbols`: a unit's, an equipment's or an installation's symbol drawn as an image from its symbol code
//!   (MIL-STD-2525, APP-6), with the feature `military-symbols`; the SDK's `defense/symbols.ts` still asks milsymbol
//! - `sidc`: the symbol code read in either form, for both

mod sidc;
#[cfg(feature = "military-symbols")]
pub mod symbols;
pub mod tactical;
