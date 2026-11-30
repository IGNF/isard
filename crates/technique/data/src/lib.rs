//! The data the engine draws, with their style, without knowing where they come from: no MapLibre style, no tile
//! format. The domain crates fill them; the engine draws them.
//!
//! - `style`: the style of each feature as the engine draws it, a named layout per primitive (fill, line, circle,
//!   extrusion)
//!
//! The other modules (`features`, `grids`, the rest of `style`: its rules and `Binding`) come here as they are ported:
//! see `docs/contribute/target.md`.

#![forbid(unsafe_code)]

pub mod style;
