//! The map of isard, pure: no GPU, no browser, no I/O, tested natively. Its camera, its navigation, its ground, its
//! layers in their drawing order with the loop of a frame over them, its time and its report; what each layer shows and
//! loads is `isard-layers`'
//!
//! - `camera`: the camera as the page sets it (`MapLibre` conventions), the view of a frame it makes (Web Mercator,
//!   the globe, the flat views of a projected CRS, the first person), rays and the ground under a point, framing a box,
//!   the eye kept above the ground, and the uniforms the renderer reads (`renderer::view::Uniforms`)
//! - `ground`: the relief's altitude under a point, what the camera and its navigation ask of the map (`ReliefAltitude`)
//! - `map`: what outlives an engine: the layers' order (`map::layers::Layers`), the clock, the sun
//! - `navigation`: what moves the camera: the user's gestures (drag, zoom at a point, turns round a pivot), who placed
//!   it last, the relief it follows, its eye kept clear of the relief and the buildings (`Navigation`)
//! - `report`: what `GeoMap.report` recorded, read: the frames, the GPU's time, the servers, the causes of slowness
//! - `time`: the map's time in milliseconds since 1970 (UTC), as JavaScript's `Date` counts them: ISO and CF dates,
//!   series of steps, the map's clock, the sun's position
//!
//! The SDK reaches it through the map module (`isard_map_bg.wasm`), whose JavaScript boundary lives in its own crate,
//! `isard-bindings-map` (`bindings/map`).

#![forbid(unsafe_code)]

pub mod camera;
pub mod ground;
pub mod map;
pub mod navigation;
pub mod report;
pub mod time;
