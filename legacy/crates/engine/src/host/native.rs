//! The native host: a monotonic clock (`Instant`), the engine's tasks run on the application's thread when it calls
//! `run_tasks` (in its event loop, or until the map is loaded), its messages on the standard error, the network the
//! application gives (`set_network`: it answers later, so that an application can run it on threads of its own), the
//! images decoded on isard's decoding threads (`isard_system::native::images`, given with the application's wake by
//! `set_images`), the tiles it draws itself (`Tiles`, `Caps`). The renderer draws the map into a window or headless
//! (`isard-wgpu`'s `Engine::windowed`, `Engine::headless`).

use super::{Aborts, DecodedImage, DrawsCaps, DrawsTiles, Fetch, Host, TileRequest};
use isard_layers::relief::SIDE;
use isard_layers::xyz::archive::{self, ArchivedTile};
pub use isard_map::camera::tiles::TileId;
pub use isard_system::native::images::{Image, Images};
use isard_system::{Answer, DecodeSize, Decoded, ImageDecode};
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

impl DecodedImage for Image {
    fn size(&self) -> (u32, u32) {
        self.dimensions()
    }

    fn close(&self) {}

    fn source(&self) -> isard_rhi::memory::ImageSource<'_> {
        isard_rhi::memory::ImageSource::Rgba(self.pixels())
    }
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

        if heights.len() == SIDE * SIDE {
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

/// The network: what a request by URL gets, a whole answer (`isard_system::Answer`: its status, its body, a 429's
/// `Retry-After`)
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

thread_local! {
    /// The application's network (`set_network`)
    static NETWORK: RefCell<Option<Rc<dyn Network>>> = const { RefCell::new(None) };
    /// The images' decoding threads (`set_images`)
    static IMAGES: RefCell<Option<Images>> = const { RefCell::new(None) };
    /// The engine's tasks on this thread (`spawn`), run by `run_tasks`
    static TASKS: RefCell<Vec<LocalFuture<()>>> = const { RefCell::new(Vec::new()) };
}

/// The network the requests by URL go through; none: such tiles are missing
pub fn set_network(network: Option<Rc<dyn Network>>) {
    NETWORK.with(|n| *n.borrow_mut() = network);
}

/// The threads decoding the images, made with the application's wake (`Images::new`): each image decoded wakes its
/// event loop. Without, no image is decoded: the raster tiles are missing, the models' textures left out
pub fn set_images(images: Images) {
    IMAGES.with(|i| *i.borrow_mut() = Some(images));
}

/// The images' decoding threads (`set_images`)
fn images() -> Option<Images> {
    IMAGES.with(|i| i.borrow().clone())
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

/// A file fetched by URL through the application's network, its body; `reload`: past the HTTP cache (a file that
/// failed before), `abort` stopping it (a 3D tile out of view)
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
pub const BUSY_ATTEMPTS: u32 = 4;
const BUSY_PAUSE_MS: f64 = 1000.0;

/// `length` bytes of a file from `start` (an HTTP range request, as point clouds are read, as in a browser): a server
/// that ignores the range is an error unless the whole file is no longer than asked (a small file). `attempts`: asked
/// again after a 429 until then (1: once, as the page's own range requests; `BUSY_ATTEMPTS`: a node's, as the workers')
///
/// # Errors
///
/// Without a network, on a network error or an error status, once aborted, when the server ignores the range
pub async fn fetch_range(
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
pub fn off_thread<T: Send + 'static>(job: impl FnOnce() -> T + Send + 'static) -> LocalFuture<Option<T>> {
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

/// An image of a file (a model's texture: PNG, JPEG…) decoded at its own size, straight alpha; None if it cannot be
/// read
pub async fn decode_file_image(bytes: Vec<u8>) -> Option<Image> {
    let decoded = images()?.decode(bytes, DecodeSize::Own).await.ok()?;

    Some(decoded.image)
}

/// The answer to a GET of a tile's URL through the application's network, its status sorted
/// The application's network as the `Fetch` port, its requests given up with `abort`: what reads a tile of a file
/// (`isard_layers::xyz::archive`) asks the ranges of the file through it
struct NetworkFetch<'a> {
    network: Rc<dyn Network>,
    abort: &'a Abort,
}

impl isard_system::Fetch for NetworkFetch<'_> {
    type Body = Vec<u8>;

    async fn fetch(&self, request: &isard_system::Request) -> Result<Option<Vec<u8>>, isard_system::FetchError> {
        let Answer { status, body, .. } = self
            .network
            .get(&request.url, request.range.clone(), request.reload, self.abort)
            .await
            .ok_or_else(|| isard_system::FetchError::Network("no answer".to_owned()))?;

        Ok(isard_system::ports::fetch::has_body(status)?.then_some(body))
    }
}

/// The bytes of a tile of a file (`pmtiles://<file>/{z}/{x}/{y}`, `mbtiles://…`), read in place through the network;
/// none there is no tile, a file that could not be read an error, retried as a network's
async fn archived(request: &TileRequest<'_>, tile: &ArchivedTile<'_>) -> Result<Vec<u8>, Fetch> {
    let network = NETWORK.with(|n| n.borrow().clone()).ok_or(Fetch::Missing)?;
    let fetch = NetworkFetch {
        network,
        abort: request.abort,
    };
    let priority = if request.urgent {
        isard_system::Priority::High
    } else {
        isard_system::Priority::Low
    };
    let bytes = archive::tile(&fetch, tile, priority)
        .await
        .map_err(|_| Fetch::Transient)?;

    request.responded.set(true);
    bytes.ok_or(Fetch::Missing)
}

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
    type Encoded = Vec<u8>;
    type Abort = Abort;
    type TileLoader = TileLoader;
    type CapLoader = CapLoader;
    type Decoders = ();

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

    async fn fetch_encoded_image(request: &TileRequest<'_>, blank: &[(u32, u64)]) -> Result<Vec<u8>, Fetch> {
        let body = match ArchivedTile::of_url(request.url) {
            Some(tile) => archived(request, &tile).await?,
            None => get(request).await?,
        };

        if super::is_blank(&body, blank) {
            return Err(Fetch::Missing);
        }

        Ok(body)
    }

    async fn decode_image(
        bytes: Vec<u8>,
        size: u32,
        edges: Option<&()>,
        _abort: &Abort,
    ) -> Result<(Image, Option<Vec<u8>>), Fetch> {
        let images = images().ok_or(Fetch::Missing)?;
        let size = if edges.is_some() {
            DecodeSize::SquareWithEdges(size)
        } else {
            DecodeSize::Square(size)
        };
        let Decoded { image, edges } = images.decode(bytes, size).await.map_err(|_| Fetch::Transient)?;

        Ok((image, edges))
    }

    async fn decode_pixels(bytes: Vec<u8>, side: u32, _decoders: &(), _abort: &Abort) -> Result<Vec<u8>, Fetch> {
        let images = images().ok_or(Fetch::Missing)?;

        images.decode_pixels(bytes, side).await.map_err(|_| Fetch::Transient)
    }

    async fn fetch_bytes(request: &TileRequest<'_>) -> Result<Vec<u8>, Fetch> {
        get(request).await
    }
}

/// Runs a future to its end on this thread: the device's requests, which a native backend answers at once
pub fn block_on<F: Future>(future: F) -> F::Output {
    let mut future = std::pin::pin!(future);
    let mut context = Context::from_waker(Waker::noop());

    loop {
        if let Poll::Ready(output) = future.as_mut().poll(&mut context) {
            return output;
        }
        std::thread::yield_now();
    }
}
