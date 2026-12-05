//! The map of isard, pure: no GPU, no browser, no I/O, tested natively. For now its camera and its time; the layers,
//! their order and the navigation join it with the slices that port them (`docs/contribute/target.md`).
//!
//! - `camera`: the camera as the page sets it (`MapLibre` conventions), the view of a frame it makes (Web Mercator,
//!   the globe, the flat views of a projected CRS, the first person), rays and the ground under a point, framing a box,
//!   the eye kept above the ground, and the uniforms the renderer reads (`view_uniforms`)
//! - `time`: the map's time in milliseconds since 1970 (UTC), as JavaScript's `Date` counts them: ISO and CF dates,
//!   series of steps, the map's clock, the sun's position
//!
//! The SDK reaches it through the map module (`isard_map_bg.wasm`), whose JavaScript boundary lives in its own crate,
//! `isard-bindings-map` (`bindings/map`).

#![forbid(unsafe_code)]

pub mod camera;
pub mod time;
