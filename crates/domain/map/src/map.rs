//! The map itself, besides its camera: its layers in their drawing order, its clock and its sun, what outlives the
//! engine drawing it (a page's engine is made again after a GPU loss). This `Map` is the host's own state, generic over
//! what the host holds of a layer; the legacy engine's `Map` is the engine's, tied to its GPU layers.
//!
//! - `layer`: what the map asks of a layer, the one contract of a layer (`Layer`)
//! - `host`: what a layer loading its own data asks of the application (`LayerHost`)
//! - `update`: what the map tells its layers before a frame, the tiles it unloads past its memory budget after it
//! - `layers`: the layers in their drawing order, each with its id, the labels kept over the others (`Layers`)
//! - `api`: the map's settings, its methods of time and its description's keys the SDKs are generated from

#[cfg(isard_api)]
pub mod api;
pub mod host;
pub mod layer;
pub mod layers;
pub mod update;

use crate::time::clock::Clock;
use crate::time::sun::Sun;
use isard_graphic_engine::streaming::quality::{MapQuality, Quality};
use layers::Layers;

/// The map: its layers (`T`: what its host holds of each), its clock, the sun set
pub struct Map<T> {
    /// Its layers in their drawing order
    pub layers: Layers<T>,
    /// Its time, set by hand or running
    pub clock: Clock,
    /// The sun casting shadows (`setSun`); none without
    pub sun: Option<Sun>,
    /// What it draws less of on a device that cannot keep up (`setQuality`); `High` until its application says
    pub quality: MapQuality,
}

impl<T> Map<T> {
    /// A map without layers nor sun, its clock stopped at `time` (milliseconds since 1970)
    #[must_use]
    pub fn new(time: f64) -> Self {
        Self {
            layers: Layers::default(),
            clock: Clock::new(time),
            sun: None,
            quality: MapQuality::new(Some(Quality::High)),
        }
    }

    /// Whether its sun follows its clock: told again at each change of the time
    #[must_use]
    pub fn sun_follows_clock(&self) -> bool {
        self.sun.is_some_and(|sun| sun.clock)
    }
}
