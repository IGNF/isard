//! The map itself, besides its camera: its layers in their drawing order, its clock and its sun, what outlives the
//! engine drawing it (a page's engine is made again after a GPU loss). This `Map` is the host's own state, generic over
//! what the host holds of a layer; the legacy engine's `Map` is the engine's, tied to its GPU layers and budgets.
//!
//! - `layers`: the layers in their drawing order, each with its id, the labels kept over the others (`Layers`)
//! - `description`: what changes from one description of the map to the next (`map.setSpec`)
//! - `api`: the map's settings and its methods of time the SDKs are generated from

#[cfg(isard_api)]
pub mod api;
pub mod description;
pub mod layers;

use crate::time::clock::Clock;
use crate::time::sun::Sun;
use layers::Layers;

/// The map: its layers (`T`: what its host holds of each), its clock, the sun set
pub struct Map<T> {
    /// Its layers in their drawing order
    pub layers: Layers<T>,
    /// Its time, set by hand or running
    pub clock: Clock,
    /// The sun casting shadows (`setSun`); none without
    pub sun: Option<Sun>,
}

impl<T> Map<T> {
    /// A map without layers nor sun, its clock stopped at `time` (milliseconds since 1970)
    #[must_use]
    pub fn new(time: f64) -> Self {
        Self {
            layers: Layers::default(),
            clock: Clock::new(time),
            sun: None,
        }
    }

    /// Whether its sun follows its clock: told again at each change of the time
    #[must_use]
    pub fn sun_follows_clock(&self) -> bool {
        self.sun.is_some_and(|sun| sun.clock)
    }
}
