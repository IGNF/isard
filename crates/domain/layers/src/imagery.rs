//! Domain · imagery — images of the world placed where they were taken: street-level panoramas, drone and aircraft
//! videos with their KLV metadata, images thrown onto the scene from the camera that took them. The drawing is the
//! graphic engine's (`renderer::projections`, the shaders of `shaders/media/`).
//!
//! - `klv`: a video's KLV metadata (MISB ST 0601) read from an MPEG-TS stream or from packets alone, and the camera of
//!   each packet, as a projector throws the video's frame
//! - `panorama`: a panorama's place, its frame and its cameras (intrinsics, radial distortion), each camera's matrix
//!   from the local frame of a view
//! - `panoramas`: the walk from panorama to panorama (the nearest to a point, the nearest ahead of the eye)
//! - `read`: a calibrated panorama set's files read (orientations turned to true north, cameras' calibration)
//! - `panoramax`: Panoramax's photos and sequences read from its STAC API through the `Fetch` port
//! - `photo`: a photo standing where it was taken, made into a glTF binary the model layer draws
//! - `projector`: a camera an image is thrown from, as the page gives it and as the view sees from it
//! - `layer`: the layers of the map they are (a set of panoramas, an image thrown or laid), what a frame draws of them
//! - `api`: the photos, videos and panoramas in the scene of the public API (`addProjectedImage`, `addVideo`,
//!   `addPanoramas`), never compiled

#[cfg(isard_api)]
pub mod api;
pub mod klv;
pub mod layer;
pub mod panorama;
pub mod panoramas;
pub mod panoramax;
pub mod photo;
pub mod projector;
pub mod read;

/// The latitude the images stop at, north and south (degrees): within Web Mercator's, which ends at 85.05
const LATITUDE_MAX: f64 = 85.0;
