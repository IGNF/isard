//! What the engine asks of its host, its ports: the time and its tasks (`Host::now`, `sleep`, `spawn`), the console,
//! the requests and their abort (`Abort`), the raster tiles a request brings (`fetch_encoded_image`, decoded by
//! `isard_system`'s `ImageDecode` port through `decode_image`; `fetch_heights`), the tiles an application draws itself
//! (`TileLoader`, `CapLoader`), the images copied into textures (`Image`). The surface is the device's (`gpu::Gpu`: a
//! canvas, a window or a texture).
//!
//! Each port is a trait implemented by each host, the host chosen when the crate is built: the browser in WebAssembly
//! (`web`), the native one elsewhere (`native`). Calls go straight to it (`Platform`), nothing dynamic on a frame's
//! paths nor in the module. The 3D Tiles loader (`setTileLoader`) is the page's port of the same kind, its decoding
//! done in the page's workers.

use isard_map::camera::tiles::TileId;
use std::cell::Cell;

#[cfg(not(target_arch = "wasm32"))]
pub mod native;
#[cfg(target_arch = "wasm32")]
pub mod web;

/// The host the crate is built for
#[cfg(not(target_arch = "wasm32"))]
pub type Platform = native::Native;
/// The host the crate is built for
#[cfg(target_arch = "wasm32")]
pub type Platform = web::Browser;

/// A decoded image of the host
pub type Image = <Platform as Host>::Image;
/// The abort of a host's request
pub type Abort = <Platform as Host>::Abort;
/// The tiles an application draws itself
pub type TileLoader = <Platform as Host>::TileLoader;
/// The polar caps an application draws itself
pub type CapLoader = <Platform as Host>::CapLoader;
/// What reads a decoded image's edges off the page's main thread
pub type Decoders = <Platform as Host>::Decoders;

/// An export's error: a JavaScript value in a browser, thrown to the page; a message natively
#[cfg(target_arch = "wasm32")]
pub type Error = wasm_bindgen::JsValue;
/// An export's error: a JavaScript value in a browser, thrown to the page; a message natively
#[cfg(not(target_arch = "wasm32"))]
pub type Error = String;

/// Why a tile could not be had
pub enum Fetch {
    /// No tile at this place (404, 204): final
    Missing,
    /// Network error, server error, decoding error: worth a retry
    Transient,
    /// The server asks for fewer requests (429, 503): retried later, the source slowing down
    Throttled,
}

/// A raster tile's request
pub struct TileRequest<'a> {
    /// The tile's URL
    pub url: &'a str,
    /// Its abort
    pub abort: &'a Abort,
    /// Set once its server answered (its body may still be on the way): a request answered is given more time
    pub responded: &'a Cell<bool>,
    /// Past the HTTP cache: a tile that failed before (the cache may hold the error)
    pub reload: bool,
    /// Asked first (a tile at the screen's center)
    pub urgent: bool,
}

/// What the engine asks of its host
pub trait Host {
    /// A decoded image, straight alpha
    type Image: DecodedImage;
    /// An encoded image (a raster tile's answer), where the host holds it: the browser's `Blob`, bytes natively
    type Encoded;
    /// The abort of a request
    type Abort: Aborts;
    /// Draws an application's raster tiles (`addRaster`'s `loader`)
    type TileLoader: DrawsTiles<Self::Image, Self::Abort>;
    /// Draws an application's polar caps (`addRaster`'s `caps`)
    type CapLoader: DrawsCaps<Self::Image, Self::Abort>;
    /// What reads a decoded image's edges off the page's main thread: the page's decoding workers in a browser
    /// (`setTileLoader`'s pool, none without workers); nothing natively, the decoded pixels at hand
    type Decoders: Clone + Default + 'static;

    /// Milliseconds on a monotonic, sub-millisecond clock: for time budgets within a frame, the tiles' ages, the fades
    fn now() -> f64;

    /// Resolves after `ms` milliseconds
    fn sleep(ms: f64) -> impl Future<Output = ()> + 'static;

    /// Runs a task to its end, on this thread
    fn spawn(task: impl Future<Output = ()> + 'static);

    /// A warning for whoever develops with the engine
    fn warn(message: &str);

    /// An error for whoever develops with the engine
    fn error(message: &str);

    /// A raster tile's encoded image, its server's answer. An answer of one of the source's `blank` tiles (byte
    /// length, FNV-1a 64: `is_blank`) is no tile
    fn fetch_encoded_image(
        request: &TileRequest,
        blank: &[(u32, u64)],
    ) -> impl Future<Output = Result<Self::Encoded, Fetch>>;

    /// An encoded image decoded off the frame's thread at `size` × `size` (another size resized), through the
    /// `ImageDecode` port of `isard_system`; `edges`: its four edges' pixels read too, through these decoders
    /// (`isard_system::edges`), None where they cannot (a browser without decoding workers). A decoding error is
    /// worth a retry
    fn decode_image(
        encoded: Self::Encoded,
        size: u32,
        edges: Option<&Self::Decoders>,
        abort: &Self::Abort,
    ) -> impl Future<Output = Result<(Self::Image, Option<Vec<u8>>), Fetch>>;

    /// A raster tile's altitudes: 256 × 256 little-endian f32, rows from the north, and the validity mask an `ArcGIS`
    /// image service may send after them (1 bit a pixel). A server error may come as a 200 with an XML exception:
    /// only a grid counts
    fn fetch_heights(request: &TileRequest) -> impl Future<Output = Result<(Vec<f32>, Option<Vec<u8>>), Fetch>>;
}

/// A decoded image of the host, copied into textures
pub trait DecodedImage {
    /// Its width and height (pixels)
    fn size(&self) -> (u32, u32);

    /// Frees it once its copies are submitted: the browser's images live outside the wasm heap
    fn close(&self);

    /// It as the GPU's memory copies it (`isard_rhi::memory::Gpu::copy_image`)
    fn source(&self) -> isard_rhi::memory::ImageSource<'_>;
}

/// The abort of a host's request
pub trait Aborts: Clone + 'static {
    /// The abort of a new request; None if the host cannot make one
    fn start() -> Option<Self>;

    /// Aborts the request
    fn abort(&self);

    /// Whether the request was aborted
    fn aborted(&self) -> bool;
}

/// Draws an application's raster tiles: an image of `size` × `size` (another size resized), altitudes as a fetched
/// grid's; `Fetch::Missing` for no tile here
pub trait DrawsTiles<I, A>: Clone + PartialEq + 'static {
    /// A tile's image
    fn image(&self, tile: TileId, size: u32, abort: &A) -> impl Future<Output = Result<I, Fetch>>;

    /// A tile's 256 × 256 altitudes, rows from the north
    fn heights(&self, tile: TileId, abort: &A) -> impl Future<Output = Result<Vec<f32>, Fetch>>;
}

/// Draws an application's polar caps: a pole's image (`pole` 0 the north, 1 the south: an azimuthal view of it to
/// 85.05°), `size` pixels a side (another size resized)
pub trait DrawsCaps<I, A>: Clone + 'static {
    /// A pole's image
    fn cap(&self, pole: u32, size: u32, abort: &A) -> impl Future<Output = Result<I, Fetch>>;
}

/// The part of a whole file a server gave for a range request it ignored (200, the file no longer than asked: a small
/// file), as the range asked would have given it: `length` bytes from `start`, within the file's `len`. The browser's
/// range requests and the native ones alike
#[must_use]
pub fn whole_file_part(start: u64, length: u64, len: usize) -> std::ops::Range<usize> {
    let from = usize::try_from(start).unwrap_or(usize::MAX).min(len);

    from..from
        .saturating_add(usize::try_from(length).unwrap_or(usize::MAX))
        .min(len)
}

/// Milliseconds on the host's monotonic clock (`Host::now`)
#[must_use]
pub fn now() -> f64 {
    Platform::now()
}

/// Resolves after `ms` milliseconds (`Host::sleep`)
pub fn sleep(ms: f64) -> impl Future<Output = ()> + 'static {
    Platform::sleep(ms)
}

/// Runs a task on this thread (`Host::spawn`)
pub fn spawn(task: impl Future<Output = ()> + 'static) {
    Platform::spawn(task);
}

/// A warning (`Host::warn`)
pub fn warn(message: &str) {
    Platform::warn(message);
}

/// An error (`Host::error`)
pub fn error(message: &str) {
    Platform::error(message);
}

/// Whether a tile's body of `length` bytes may be one of a source's blank tiles (byte length, FNV-1a 64): its length
/// checked first, free, its bytes read and hashed only when it matches (`is_blank`)
#[must_use]
pub fn may_be_blank(length: usize, blank: &[(u32, u64)]) -> bool {
    blank.iter().any(|&(bytes, _)| bytes as usize == length)
}

/// Whether a tile's body is one of a source's blank tiles (a few kilobytes, a uniform image)
#[must_use]
pub fn is_blank(bytes: &[u8], blank: &[(u32, u64)]) -> bool {
    may_be_blank(bytes.len(), blank) && blank.contains(&(bytes.len() as u32, isard_system::fnv1a(bytes)))
}

/// A tile's response status sorted: missing (204, 404, 410: no tile there), throttled (429, 503), failed (another
/// status that is not a success)
///
/// # Errors
///
/// The status is not a success
pub fn status(code: u16) -> Result<(), Fetch> {
    match code {
        204 | 404 | 410 => Err(Fetch::Missing),
        429 | 503 => Err(Fetch::Throttled),
        200..=299 => Ok(()),
        _ => Err(Fetch::Transient),
    }
}

/// The bytes of a full grid of altitudes (`Host::fetch_heights`), and of the mask that may follow it
pub const HEIGHTS_BYTES: (usize, usize) = (
    (isard_core::raster::TILE * isard_core::raster::TILE * 4) as usize,
    (isard_core::raster::TILE * isard_core::raster::TILE / 8) as usize,
);
