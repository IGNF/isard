//! The native host: a monotonic clock (`Instant`), the engine's tasks run on the application's thread when it calls
//! `run_tasks` (in its event loop, or until the map is loaded), its messages on the standard error, the network and the
//! image decoder the application gives (`set_network`, `set_decoder`: both answer later, so that an application can
//! run them on threads of its own), the tiles it draws itself (`Tiles`, `Caps`). A map is drawn into a window
//! (`Engine::windowed`) or headless, its frames read back (`Engine::headless`, `read_frame`).

use super::{Aborts, DecodedImage, DrawsCaps, DrawsTiles, Fetch, HEIGHTS_BYTES, Host, TileRequest};
use crate::Engine;
pub use isard_core::view::tiles::TileId;
use std::cell::{Cell, RefCell};
use std::io::Write;
use std::pin::Pin;
use std::rc::Rc;
use std::task::{Context, Poll, Waker};
use std::time::Instant;

/// The native host
pub struct Native;

/// A task or an answer on its way, on this thread
pub type LocalFuture<T> = Pin<Box<dyn Future<Output = T>>>;

/// A decoded image: RGBA8, straight alpha, rows from the top
#[derive(Clone)]
pub struct Image {
    width: u32,
    height: u32,
    pixels: Rc<[u8]>,
}

impl Image {
    /// An image of `width` × `height` pixels; None unless `pixels` holds 4 bytes each
    #[must_use]
    pub fn new(width: u32, height: u32, pixels: Vec<u8>) -> Option<Self> {
        (pixels.len() == width as usize * height as usize * 4).then(|| Self {
            width,
            height,
            pixels: pixels.into(),
        })
    }

    /// Its pixels: RGBA8, rows from the top
    #[must_use]
    pub fn pixels(&self) -> &[u8] {
        &self.pixels
    }

    /// Its width and height
    #[must_use]
    pub const fn dimensions(&self) -> (u32, u32) {
        (self.width, self.height)
    }
}

impl DecodedImage for Image {
    fn size(&self) -> (u32, u32) {
        (self.width, self.height)
    }

    fn copy_into(&self, queue: &wgpu::Queue, destination: wgpu::TexelCopyTextureInfo, size: wgpu::Extent3d) {
        queue.write_texture(
            destination,
            &self.pixels,
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(self.width * 4),
                rows_per_image: Some(self.height),
            },
            size,
        );
    }

    fn close(&self) {}
}

/// The abort of a request: its future checks it (`Aborts::aborted`)
#[derive(Clone, Default)]
pub struct Abort(Rc<Cell<bool>>);

impl Aborts for Abort {
    fn start() -> Option<Self> {
        Some(Self::default())
    }

    fn abort(&self) {
        self.0.set(true);
    }

    fn aborted(&self) -> bool {
        self.0.get()
    }
}

/// The raster tiles an application draws itself (`addRaster`'s `loader`): an image of `size` × `size`, or a relief's
/// 256 × 256 altitudes; `Fetch::Missing` for no tile here
pub trait Tiles {
    /// A tile's image
    fn image(&self, tile: TileId, size: u32, abort: &Abort) -> LocalFuture<Result<Image, Fetch>>;

    /// A tile's altitudes, rows from the north
    fn heights(&self, tile: TileId, abort: &Abort) -> LocalFuture<Result<Vec<f32>, Fetch>>;
}

/// The polar caps an application draws itself (`addRaster`'s `caps`): a pole's image (`pole` 0 the north, 1 the
/// south), `size` pixels a side
pub trait Caps {
    /// A pole's image
    fn cap(&self, pole: u32, size: u32, abort: &Abort) -> LocalFuture<Result<Image, Fetch>>;
}

/// An application's raster tiles: the same when it is the same loader
#[derive(Clone)]
pub struct TileLoader(pub Rc<dyn Tiles>);

impl PartialEq for TileLoader {
    fn eq(&self, other: &Self) -> bool {
        Rc::ptr_eq(&self.0, &other.0)
    }
}

/// An application's polar caps
#[derive(Clone)]
pub struct CapLoader(pub Rc<dyn Caps>);

impl DrawsTiles<Image, Abort> for TileLoader {
    async fn image(&self, tile: TileId, size: u32, abort: &Abort) -> Result<Image, Fetch> {
        sized(self.0.image(tile, size, abort).await?, size)
    }

    async fn heights(&self, tile: TileId, abort: &Abort) -> Result<Vec<f32>, Fetch> {
        let heights = self.0.heights(tile, abort).await?;

        if heights.len() == HEIGHTS_BYTES.0 / 4 {
            Ok(heights)
        } else {
            Err(Fetch::Transient)
        }
    }
}

impl DrawsCaps<Image, Abort> for CapLoader {
    async fn cap(&self, pole: u32, size: u32, abort: &Abort) -> Result<Image, Fetch> {
        sized(self.0.cap(pole, size, abort).await?, size)
    }
}

/// An image of `size` × `size`: one of another size is an error (a texture's slot takes that size only)
fn sized(image: Image, size: u32) -> Result<Image, Fetch> {
    if image.size() == (size, size) {
        Ok(image)
    } else {
        Err(Fetch::Transient)
    }
}

/// The application network's answer to a request: its status, its body, and the seconds the server asks to wait
/// before asking again (a 429's `Retry-After`), when it says
pub struct Answer {
    /// Its HTTP status
    pub status: u16,
    /// Its body
    pub body: Vec<u8>,
    /// Seconds to wait before asking again (`Retry-After`), when the server says
    pub retry_after: Option<f64>,
}

impl Answer {
    /// An answer of `status` and `body`, no `Retry-After`
    #[must_use]
    pub const fn new(status: u16, body: Vec<u8>) -> Self {
        Self {
            status,
            body,
            retry_after: None,
        }
    }
}

/// The network: what a request by URL gets
pub trait Network {
    /// The answer to a GET of `url`, its status and body; None for a network error. `range`: its bytes from the
    /// start to the end of the range only (an HTTP range request, 206 when the server takes it: a point cloud's head,
    /// pages and nodes); `reload`: past any cache
    fn get(
        &self,
        url: &str,
        range: Option<std::ops::Range<u64>>,
        reload: bool,
        abort: &Abort,
    ) -> LocalFuture<Option<Answer>>;
}

/// The image decoder: an image's bytes (PNG, JPEG, WebP…) decoded, off the frame's thread where the application can
pub trait Decoder {
    /// The image of `bytes` at `size` × `size` (another size resized), or at its own size without (a model's
    /// texture), straight alpha; None if it cannot be read
    fn decode(&self, bytes: Vec<u8>, size: Option<u32>) -> LocalFuture<Option<Image>>;
}

thread_local! {
    /// The application's network and image decoder (`set_network`, `set_decoder`)
    static NETWORK: RefCell<Option<Rc<dyn Network>>> = const { RefCell::new(None) };
    static DECODER: RefCell<Option<Rc<dyn Decoder>>> = const { RefCell::new(None) };
    /// The engine's tasks on this thread (`spawn`), run by `run_tasks`
    static TASKS: RefCell<Vec<LocalFuture<()>>> = const { RefCell::new(Vec::new()) };
}

/// The network the requests by URL go through; none: such tiles are missing
pub fn set_network(network: Option<Rc<dyn Network>>) {
    NETWORK.with(|n| *n.borrow_mut() = network);
}

/// The decoder of the images fetched by URL; none: such tiles are missing
pub fn set_decoder(decoder: Option<Rc<dyn Decoder>>) {
    DECODER.with(|d| *d.borrow_mut() = decoder);
}

/// Runs the engine's tasks as far as they go now (tiles arrived, timers due), each task polled once: tasks they
/// started run at the next call. The tasks left
pub fn run_tasks() -> usize {
    let mut tasks = TASKS.with(RefCell::take);
    let mut context = Context::from_waker(Waker::noop());

    tasks.retain_mut(|task| task.as_mut().poll(&mut context).is_pending());
    TASKS.with(|t| {
        let mut started = t.borrow_mut();

        tasks.append(&mut started);
        *started = tasks;

        started.len()
    })
}

/// A file fetched by URL through the application's network (a model's glTF or GLB), its body
///
/// # Errors
///
/// Without a network, on a network error or an error status
pub async fn fetch_file(url: &str) -> Result<Vec<u8>, String> {
    fetch_bytes(url, false, &Abort::default()).await
}

/// The same, `reload`: past the HTTP cache (a file that failed before), `abort` stopping it (a 3D tile out of view)
///
/// # Errors
///
/// Without a network, on a network error or an error status, once aborted
pub async fn fetch_bytes(url: &str, reload: bool, abort: &Abort) -> Result<Vec<u8>, String> {
    let network = NETWORK
        .with(|n| n.borrow().clone())
        .ok_or_else(|| format!("{url}: no network"))?;
    let Answer { status, body, .. } = network
        .get(url, None, reload, abort)
        .await
        .ok_or_else(|| format!("{url}: not answered"))?;

    super::status(status).map_err(|_| format!("{url}: status {status}"))?;

    Ok(body)
}

/// Answers of 429 (too many requests) a range is asked for again after, as the decoding workers do (`BUSY_ATTEMPTS`
/// and `BUSY_PAUSE_MS` in `packages/typescript/src/workers/decoder.worker.ts`): `BUSY_ATTEMPTS` attempts in all, after
/// the server's `Retry-After`, else `BUSY_PAUSE_MS` then twice as long each time
pub(crate) const BUSY_ATTEMPTS: u32 = 4;
const BUSY_PAUSE_MS: f64 = 1000.0;

/// `length` bytes of a file from `start` (an HTTP range request, as point clouds are read, as in a browser): a server
/// that ignores the range is an error unless the whole file is no longer than asked (a small file). `attempts`: asked
/// again after a 429 until then (1: once, as the page's own range requests; `BUSY_ATTEMPTS`: a node's, as the workers')
///
/// # Errors
///
/// Without a network, on a network error or an error status, once aborted, when the server ignores the range
pub(crate) async fn fetch_range(
    url: &str,
    start: u64,
    length: u64,
    (abort, attempts): (&Abort, u32),
) -> Result<Vec<u8>, String> {
    let network = NETWORK
        .with(|n| n.borrow().clone())
        .ok_or_else(|| format!("{url}: no network"))?;
    let end = start.saturating_add(length.max(1));
    let mut attempt = 1;
    let Answer { status, body, .. } = loop {
        let answer = network
            .get(url, Some(start..end), false, abort)
            .await
            .ok_or_else(|| format!("{url}: not answered"))?;

        if answer.status != 429 || attempt >= attempts || abort.aborted() {
            break answer;
        }

        let pause = answer
            .retry_after
            .filter(|seconds| *seconds > 0.0)
            .map_or(BUSY_PAUSE_MS * f64::from(1u32 << (attempt - 1)), |seconds| {
                seconds * 1000.0
            });

        <Native as Host>::sleep(pause).await;
        attempt += 1;
    };

    super::status(status).map_err(|_| format!("{url}: status {status}"))?;
    if status == 206 {
        return Ok(body);
    }
    if body.len() as u64 > length {
        return Err("the server ignores range requests (HTTP 206 expected)".into());
    }

    Ok(body[super::whole_file_part(start, length, body.len())].to_vec())
}

/// A job of the decoding threads
type Job = Box<dyn FnOnce() + Send>;

/// The decoding threads: what the page's decoding workers do in a browser (a point cloud's nodes decompressed and
/// positioned), off the thread drawing the frames; as many as the machine has cores but one, two at least
fn decoding_threads() -> &'static std::sync::Mutex<std::sync::mpsc::Sender<Job>> {
    static THREADS: std::sync::OnceLock<std::sync::Mutex<std::sync::mpsc::Sender<Job>>> = std::sync::OnceLock::new();

    THREADS.get_or_init(|| {
        let (jobs, queue) = std::sync::mpsc::channel::<Job>();
        let queue = std::sync::Arc::new(std::sync::Mutex::new(queue));
        let count = std::thread::available_parallelism().map_or(2, |n| n.get().saturating_sub(1).max(2));

        for n in 0..count {
            let queue = queue.clone();

            // A thread that cannot start leaves its jobs to the others
            let _ = std::thread::Builder::new()
                .name(format!("isard decoding {n}"))
                .spawn(move || {
                    while let Ok(job) = queue.lock().map_err(|_| ()).and_then(|q| q.recv().map_err(|_| ())) {
                        job();
                    }
                });
        }

        std::sync::Mutex::new(jobs)
    })
}

/// `job`'s answer, worked out by a decoding thread (`decoding_threads`), as a browser's decoding workers do; None if
/// it could not be handed over
pub(crate) fn off_thread<T: Send + 'static>(job: impl FnOnce() -> T + Send + 'static) -> LocalFuture<Option<T>> {
    let answer = std::sync::Arc::new(std::sync::Mutex::new(None));
    let slot = answer.clone();
    let sent = decoding_threads().lock().is_ok_and(|jobs| {
        jobs.send(Box::new(move || {
            let out = job();

            if let Ok(mut slot) = slot.lock() {
                *slot = Some(out);
            }
        }))
        .is_ok()
    });

    if !sent {
        return Box::pin(std::future::ready(None));
    }

    Box::pin(std::future::poll_fn(move |_| {
        match answer.lock().ok().and_then(|mut a| a.take()) {
            Some(out) => Poll::Ready(Some(out)),
            None => Poll::Pending,
        }
    }))
}

/// An image of a file (a model's texture: PNG, JPEG…) decoded at its own size, straight alpha; None without a decoder
/// or if it cannot be read
pub async fn decode_file_image(bytes: Vec<u8>) -> Option<Image> {
    let decoder = DECODER.with(|d| d.borrow().clone())?;

    decoder.decode(bytes, None).await
}

/// The answer to a GET of a tile's URL through the application's network, its status sorted
async fn get(request: &TileRequest<'_>) -> Result<Vec<u8>, Fetch> {
    let Some(network) = NETWORK.with(|n| n.borrow().clone()) else {
        return Err(Fetch::Missing);
    };
    let Answer { status, body, .. } = network
        .get(request.url, None, request.reload, request.abort)
        .await
        .ok_or(Fetch::Transient)?;

    request.responded.set(true);
    super::status(status)?;

    Ok(body)
}

impl Host for Native {
    type Image = Image;
    type Abort = Abort;
    type TileLoader = TileLoader;
    type CapLoader = CapLoader;

    fn now() -> f64 {
        thread_local! {
            static START: Instant = Instant::now();
        }

        START.with(|start| start.elapsed().as_secs_f64() * 1000.0)
    }

    fn sleep(ms: f64) -> impl Future<Output = ()> + 'static {
        let until = Self::now() + ms;

        std::future::poll_fn(move |_| {
            if Self::now() >= until {
                Poll::Ready(())
            } else {
                Poll::Pending
            }
        })
    }

    fn spawn(task: impl Future<Output = ()> + 'static) {
        TASKS.with(|t| t.borrow_mut().push(Box::pin(task)));
    }

    fn warn(message: &str) {
        let _ = writeln!(std::io::stderr(), "warning: {message}");
    }

    fn error(message: &str) {
        let _ = writeln!(std::io::stderr(), "error: {message}");
    }

    async fn fetch_image(request: &TileRequest<'_>, size: u32, blank: &[(u32, u64)]) -> Result<Image, Fetch> {
        let body = get(request).await?;

        if super::is_blank(&body, blank) {
            return Err(Fetch::Missing);
        }

        let decoder = DECODER.with(|d| d.borrow().clone()).ok_or(Fetch::Missing)?;

        sized(decoder.decode(body, Some(size)).await.ok_or(Fetch::Transient)?, size)
    }

    async fn fetch_heights(request: &TileRequest<'_>) -> Result<(Vec<f32>, Option<Vec<u8>>), Fetch> {
        let body = get(request).await?;
        let (grid, mask) = HEIGHTS_BYTES;

        if body.len() != grid && body.len() != grid + mask {
            return Err(Fetch::Transient);
        }

        let heights = body[..grid]
            .as_chunks::<4>()
            .0
            .iter()
            .map(|&b| f32::from_le_bytes(b))
            .collect();

        Ok((heights, (body.len() > grid).then(|| body[grid..].to_vec())))
    }
}

/// Runs a future to its end on this thread: the device's requests, which a native backend answers at once
fn block_on<F: Future>(future: F) -> F::Output {
    let mut future = std::pin::pin!(future);
    let mut context = Context::from_waker(Waker::noop());

    loop {
        if let Poll::Ready(output) = future.as_mut().poll(&mut context) {
            return output;
        }
        std::thread::yield_now();
    }
}

/// A map drawn into a window, or headless into a texture of its own, its frames read back
impl Engine {
    /// A map drawn into `window` (`width` × `height` device pixels; `resize` gives its CSS size and pixel ratio) on the
    /// first adapter of Vulkan, Metal or DirectX 12 that draws into it; `antialias`: the 3D multisampled; `redraw`
    /// called when it needs a new frame
    ///
    /// # Errors
    ///
    /// No adapter for the window, or the device or its surface refused
    pub fn windowed<W>(
        window: std::sync::Arc<W>,
        (width, height): (u32, u32),
        antialias: bool,
        redraw: Rc<dyn Fn()>,
    ) -> Result<Self, String>
    where
        W: wgpu::WindowHandle + wgpu::rwh::HasDisplayHandle + std::fmt::Debug + 'static,
    {
        let mut descriptor = wgpu::InstanceDescriptor::new_with_display_handle(Box::new(window.clone()));

        descriptor.backends = wgpu::Backends::PRIMARY;

        let instance = wgpu::Instance::new(descriptor);
        let surface = instance.create_surface(window).map_err(|e| e.to_string())?;
        let gpu = block_on(crate::gpu::Gpu::new(
            &instance,
            Some(surface),
            (width, height),
            (antialias, wgpu::Limits::downlevel_defaults()),
        ))?;

        Ok(Self::with_gpu(gpu, redraw))
    }

    /// Answers what the device has done since the last call (buffers mapped for reading: the GPU's timings, picking,
    /// the depth's copies), without waiting: a browser does it between its tasks, an application once a frame
    pub fn poll_device(&self) {
        let _ = self.gpu.device.poll(wgpu::PollType::Poll);
    }

    /// A map of `width` × `height` pixels on the first adapter of Vulkan, Metal or DirectX 12; `antialias`: the 3D
    /// multisampled; `redraw` called when it needs a new frame
    ///
    /// # Errors
    ///
    /// No adapter (no GPU nor software renderer), or the device refused
    pub fn headless(width: u32, height: u32, antialias: bool, redraw: Rc<dyn Fn()>) -> Result<Self, String> {
        let mut descriptor = wgpu::InstanceDescriptor::new_without_display_handle();

        descriptor.backends = wgpu::Backends::PRIMARY;

        let instance = wgpu::Instance::new(descriptor);
        let gpu = block_on(crate::gpu::Gpu::new(
            &instance,
            None,
            (width, height),
            (antialias, wgpu::Limits::downlevel_defaults()),
        ))?;
        let mut engine = Self::with_gpu(gpu, redraw);

        engine.resize(f64::from(width), f64::from(height), 1.0);

        Ok(engine)
    }

    /// Waits until the GPU is done with the frames sent: a frame's whole time measured natively (`render`, then this)
    pub fn finish_gpu(&self) {
        let _ = self.gpu.device.poll(wgpu::PollType::wait_indefinitely());
    }

    /// The last frame drawn: RGBA8, rows from the top; None but headless
    #[must_use]
    pub fn read_frame(&self) -> Option<Image> {
        let crate::gpu::Target::Texture(texture) = &self.gpu.target else {
            return None;
        };
        let (device, queue) = (&self.gpu.device, &self.gpu.queue);
        let size = texture.size();
        // Rows of a copy into a buffer are aligned to 256 bytes
        let row = size.width * 4;
        let padded = row.div_ceil(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT) * wgpu::COPY_BYTES_PER_ROW_ALIGNMENT;
        let buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("read frame"),
            size: u64::from(padded * size.height),
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor::default());

        encoder.copy_texture_to_buffer(
            texture.as_image_copy(),
            wgpu::TexelCopyBufferInfo {
                buffer: &buffer,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(padded),
                    rows_per_image: Some(size.height),
                },
            },
            size,
        );
        queue.submit([encoder.finish()]);

        let mapped = crate::engine::Mapped::default();

        crate::engine::map_to_read(&buffer, &mapped);
        device.poll(wgpu::PollType::wait_indefinitely()).ok()?;
        if mapped.get() != Some(true) {
            return None;
        }

        let pixels = buffer
            .slice(..)
            .get_mapped_range()
            .ok()?
            .chunks_exact(padded as usize)
            .flat_map(|r| &r[..row as usize])
            .copied()
            .collect();

        Image::new(size.width, size.height, pixels)
    }
}
