//! The map as its application keeps it across the engines drawing it (a page's engine is made again after a GPU
//! loss): its layers in their drawing order, its clock and its sun. `Model` is the host's own state, generic over what
//! the host holds of a layer; the map an engine draws is `super::Map`.

use super::layers::Layers;
use crate::time::clock::Clock;
use crate::time::sun::Sun;
use isard_graphic_engine::streaming::quality::{MapQuality, Quality};

/// The map's model: its layers (`T`: what its host holds of each), its clock, the sun set
pub struct Model<T> {
    /// Its layers in their drawing order
    pub layers: Layers<T>,
    /// Its time, set by hand or running
    pub clock: Clock,
    /// The sun casting shadows (`setSun`); none without
    pub sun: Option<Sun>,
    /// What it draws less of on a device that cannot keep up (`setQuality`); `High` until its application says
    pub quality: MapQuality,
}

impl<T> Model<T> {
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

    /// Whether its sun follows its clock: given again to the map at each change of the time
    #[must_use]
    pub fn sun_follows_clock(&self) -> bool {
        self.sun.is_some_and(|sun| sun.clock)
    }
}
