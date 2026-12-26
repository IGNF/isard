//! The clock, the tasks of the frame's thread and the console of the platform the crate is built for: the browser's
//! in WebAssembly (`web`), isard's own natively (`native`). For the code of a host that is written once for both
//! and holds no port of its own, the raster layers' among them; the other layers take their clock and their console from
//! their host (`isard-map`'s `LayerHost`) instead.

use crate::Clock;
use std::time::Duration;

/// The clock of the platform the crate is built for, on the frame's thread
#[cfg(target_arch = "wasm32")]
const fn clock() -> crate::web::Browser {
    crate::web::Browser::new(None)
}

/// The clock of the platform the crate is built for, on the frame's thread
#[cfg(not(target_arch = "wasm32"))]
const fn clock() -> crate::native::local::Local {
    crate::native::local::Local
}

/// Milliseconds on a monotonic, sub-millisecond clock: for time budgets within a frame, the tiles' ages, the fades
#[must_use]
pub fn now() -> f64 {
    clock().now()
}

/// Resolves after `ms` milliseconds (at once for a time that is not one)
pub async fn sleep(ms: f64) {
    let duration = Duration::try_from_secs_f64(ms / 1000.0).unwrap_or_default();

    clock().sleep(duration).await;
}

/// Runs a task to its end, on this thread
pub fn spawn(task: impl Future<Output = ()> + 'static) {
    #[cfg(target_arch = "wasm32")]
    wasm_bindgen_futures::spawn_local(task);
    #[cfg(not(target_arch = "wasm32"))]
    crate::native::local::spawn(task);
}

#[cfg(not(target_arch = "wasm32"))]
pub use crate::native::console::{error, warn};
#[cfg(target_arch = "wasm32")]
pub use crate::web::console::{error, warn};
