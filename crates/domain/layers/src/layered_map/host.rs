//! The host a map's layers report to (`isard_map::map::host::LayerHost`), on the platform's clock, console and
//! tasks (`isard_system::platform`). A frame is asked for by the engine's own callback.

use isard_system::platform;
use std::marker::PhantomData;
use std::rc::Rc;

/// The clock, the console and the tasks of the platform, and the way to ask for a frame of the engine whose raster
/// layers' host is `H`
pub struct LayersHost<H> {
    /// Asks the engine for a frame
    pub redraw: Rc<dyn Fn()>,
    host: PhantomData<H>,
}

impl<H> LayersHost<H> {
    /// The layers' host of an engine whose frames are asked for by `redraw`
    #[must_use]
    pub fn new(redraw: Rc<dyn Fn()>) -> Self {
        Self {
            redraw,
            host: PhantomData,
        }
    }
}

impl<H> isard_map::map::host::LayerHost for LayersHost<H> {
    fn now(&self) -> f64 {
        platform::now()
    }

    fn redraw(&self) {
        (self.redraw)();
    }

    fn redraw_at(&self, at: f64) {
        let redraw = self.redraw.clone();
        let delay = at - platform::now();

        platform::spawn(async move {
            if delay > 0.0 {
                platform::sleep(delay).await;
            }
            redraw();
        });
    }

    fn error(&self, message: &str) {
        platform::error(message);
    }

    fn warn(&self, message: &str) {
        platform::warn(message);
    }
}
