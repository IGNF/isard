//! The `Clock` port: the time of the platform, read (`now`: the time budgets within a frame, the tiles' ages, the
//! fades) and waited for (`sleep`: the pause before a download is tried again, a request given more time).

use std::time::Duration;

/// The time of the platform
pub trait Clock {
    /// Milliseconds on a monotonic, sub-millisecond clock, from a start of its own: only differences mean something
    fn now(&self) -> f64;

    /// Resolves after `duration`
    fn sleep(&self, duration: Duration) -> impl Future<Output = ()>;
}
