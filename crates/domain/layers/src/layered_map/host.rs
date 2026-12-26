//! The host a map's layers report to (`isard_map::map::host::LayerHost`), on what the engine's raster host already
//! gives (`RasterHost`: the clock, the console, the tasks; a browser's or the native application's). A frame is asked
//! for by the engine's own callback.

use crate::xyz::host::RasterHost;
use std::marker::PhantomData;
use std::rc::Rc;

/// The clock, the console and the tasks of the raster host `H`, and the engine's way to ask for a frame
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

impl<H: RasterHost> isard_map::map::host::LayerHost for LayersHost<H> {
    fn now(&self) -> f64 {
        H::now()
    }

    fn redraw(&self) {
        (self.redraw)();
    }

    fn redraw_at(&self, at: f64) {
        let redraw = self.redraw.clone();
        let delay = at - H::now();

        H::spawn(async move {
            if delay > 0.0 {
                H::sleep(delay).await;
            }
            redraw();
        });
    }

    fn error(&self, message: &str) {
        H::error(message);
    }

    fn warn(&self, message: &str) {
        H::warn(message);
    }
}
