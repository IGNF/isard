//! The map of isard, pure: no GPU, no browser, no I/O, tested natively. For now its time alone; the layers, their
//! order and the camera join it with the slices that port them (`docs/contribute/target.md`).
//!
//! - `time`: the map's time in milliseconds since 1970 (UTC), as JavaScript's `Date` counts them: ISO and CF dates,
//!   series of steps, the map's clock, the sun's position
//!
//! The SDK reaches it through the map module (`isard_map_bg.wasm`), whose JavaScript boundary lives in its own crate,
//! `isard-bindings-map` (`bindings/map`).

#![forbid(unsafe_code)]

pub mod time;
