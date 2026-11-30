//! The `Clock` port: today only a wait, the pause before a download is tried again. The frame's time
//! (`graphic-engine::time`) will read it here too when it is ported.

use std::time::Duration;

/// The time of the platform
pub trait Clock {
    /// Resolves after `duration`
    fn sleep(&self, duration: Duration) -> impl Future<Output = ()>;
}
