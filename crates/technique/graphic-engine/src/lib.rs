//! How isard draws and computes, without knowing what a map is: no longitude, no date, no data format with a map's
//! meaning, no MapLibre style. The domain crates set its parameters; it never imports them.
//!
//! - `formats`: the generic binary formats, read without giving a map's meaning to what they hold (protobuf today)
//!
//! The other modules of the engine (`spatial`, `streaming`, `scene`, `renderer`, `shaders`, `time`) come here as they
//! are ported: see `docs/contribute/target.md`.

#![forbid(unsafe_code)]

pub mod formats;
