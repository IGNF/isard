//! What isard asks of the outside world, and how the browser and a native application give it.
//!
//! - `ports`: the traits the other crates call, without knowing where they run: `Fetch` (the bytes at a URL), `Clock`
//!   (the time and a wait), `Tasks` (work away from the frame's thread), `ImageDecode` (an encoded image decoded off
//!   the frame's thread), `VideoDecode` (a video's frame at a time) and `Cache` (where the native network keeps
//!   its answers).
//! - `web` (feature `web`): the browser's, from a page or a worker: `fetch` with the page's request rules, `setTimeout`,
//!   `performance.now()`, `createImageBitmap` (`web::images`), the console (`web::console`), the page's values read and
//!   plain objects given back, an error answered instead of thrown (`web::values`), a failed request carried between
//!   a worker and the page (`web::failures`).
//! - `native` (feature `native`): HTTPS on the calling thread with an HTTP cache on disk or in memory, the
//!   thread's own sleep, `Tasks` on threads, images decoded on threads (`native::images`), the tasks, the clock and the
//!   network of a thread that never waits (`native::local`: the application's, which draws), the standard error
//!   (`native::console`), a video file's frames from the operating system's decoder (`native::video`: `AVFoundation` on
//!   Apple's systems, none elsewhere yet).
//! - `retry`: requests asked again when they fail for a reason that may pass (`Retried`).
//! - `url`: a URL resolved against the document holding it (a tileset's content, an OGC API's links).
//!
//! A crate that downloads takes an `impl Fetch`; the entry point (a WebAssembly module of `bindings/`, the native
//! application) chooses the implementation. Only here does the network appear, and `web_sys` and `js_sys` too but for
//! `isard-rhi`'s images made from the browser's own and the bindings.

pub mod ports;
pub mod retry;
pub mod url;

#[cfg(feature = "native")]
pub mod native;
#[cfg(feature = "web")]
pub mod web;

#[cfg(any(
    all(target_arch = "wasm32", feature = "web"),
    all(not(target_arch = "wasm32"), feature = "native")
))]
pub mod platform;

pub use ports::cache::Cache;
pub use ports::clock::Clock;
pub use ports::fetch::{Answer, Fetch, FetchError, IntoBytes, Priority, Request, SILENCE, Timeout};
pub use ports::image_decode::{DecodeError, DecodeSize, Decoded, ImageDecode, edges};
pub use ports::tasks::{HostedTasks, Output, Task, Tasks, next_task_id};
pub use ports::video_decode::{VideoDecode, VideoError, VideoFrame};
pub use retry::Retried;

/// FNV-1a, 64 bits: the name of a cached entry's file natively, the fingerprint of a source's blank tiles
#[must_use]
pub fn fnv1a(bytes: &[u8]) -> u64 {
    bytes.iter().fold(0xcbf2_9ce4_8422_2325, |h, &b| {
        (h ^ u64::from(b)).wrapping_mul(0x0000_0100_0000_01b3)
    })
}
