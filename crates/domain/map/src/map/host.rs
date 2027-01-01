//! What a layer loading its own data asks of the application holding the map: its clock, a frame when something arrived
//! or is due, its console

/// What a layer asks of the application holding it
pub trait LayerHost {
    /// The application's clock (ms)
    fn now(&self) -> f64;

    /// Asks for a frame (something arrived)
    fn redraw(&self);

    /// Asks for a frame at `at` (ms, `now`'s clock) though nothing moves: a request waiting for its turn, a retry after
    /// a failure
    fn redraw_at(&self, at: f64);

    /// Says an error in the application's console (a file that cannot be read)
    fn error(&self, message: &str);

    /// Says a warning in the application's console
    fn warn(&self, message: &str);

    /// Tells that something of the layer's source (at `url`) could not be loaded: called at each failure, retries
    /// included, the host telling a few of them (`super::failures::LayerFailures`)
    fn failed(&self, message: &str, _url: &str) {
        self.error(message);
    }

    /// Something of the layer arrived: its next failure may be told
    fn arrived(&self) {}
}
