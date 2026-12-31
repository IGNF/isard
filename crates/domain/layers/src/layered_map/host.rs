//! The host a map's layers report to (`isard_map::map::host::LayerHost`), on what the engine's raster host already
//! gives (`RasterHost`: the clock, the console, the tasks; a browser's or the native application's). A frame is asked
//! for by the engine's own callback.

use crate::xyz::host::RasterHost;
use isard_map::map::failures::{Failures, LayerFailures};
use std::marker::PhantomData;
use std::rc::Rc;

/// The clock, the console and the tasks of the raster host `H`, and the engine's way to ask for a frame
pub struct LayersHost<H> {
    /// Asks the engine for a frame
    pub redraw: Rc<dyn Fn()>,
    /// The layer's failures (`of_layer`)
    failures: LayerFailures,
    host: PhantomData<H>,
}

impl<H> LayersHost<H> {
    /// The layers' host of an engine whose frames are asked for by `redraw`
    #[must_use]
    pub fn new(redraw: Rc<dyn Fn()>) -> Self {
        Self {
            redraw,
            failures: LayerFailures::default(),
            host: PhantomData,
        }
    }

    /// The host of layer `id` alone, its failures told to `failures`
    #[must_use]
    pub fn of_layer(self, id: u32, failures: Failures) -> Self {
        Self {
            failures: LayerFailures::new(failures, id),
            ..self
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

    fn failed(&self, message: &str, url: &str) {
        if self.failures.tell(H::now(), message, url) {
            H::error(message);
        }
    }

    fn arrived(&self) {
        self.failures.arrived();
    }
}

#[cfg(all(test, feature = "native"))]
mod tests {
    use super::*;
    use crate::xyz::scripted::{self, Scripted};
    use isard_map::map::host::LayerHost;

    #[test]
    fn a_layer_s_failure_is_on_the_console_again_only_once_something_arrived_and_a_minute_passed() {
        let host = LayersHost::<Scripted>::new(Rc::new(|| {})).of_layer(3, Failures::default());
        let before = scripted::said().len();
        let said = || scripted::said().split_off(before);

        host.failed("HTTP 500", "https://t");
        scripted::pass(60_000.0);
        host.failed("HTTP 502", "https://t");
        assert_eq!(said(), ["HTTP 500"], "nothing arrived");

        host.arrived();
        host.failed("HTTP 503", "https://t");
        assert_eq!(said(), ["HTTP 500", "HTTP 503"]);
    }

    #[test]
    fn a_layer_s_failure_goes_to_who_listens_with_its_id_and_its_url() {
        let failures = Failures::default();
        let host = LayersHost::<Scripted>::new(Rc::new(|| {})).of_layer(3, failures.clone());
        let told = Rc::new(std::cell::RefCell::new(Vec::new()));
        let kept = told.clone();
        let said = scripted::said().len();

        failures.listen(Rc::new(move |failure| {
            kept.borrow_mut().push((failure.layer, failure.url.to_owned()));
        }));
        host.failed("HTTP 500", "https://t");
        assert_eq!(*told.borrow(), [(3, "https://t".to_owned())]);
        assert_eq!(scripted::said().len(), said, "the console left alone");
    }
}
