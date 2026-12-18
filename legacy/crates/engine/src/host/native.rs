//! The native host: a monotonic clock (`Instant`), the engine's tasks run on the application's thread when it calls
//! `run_tasks` (in its event loop, or until the map is loaded), its messages on the standard error, the network the
//! application gives (`set_network`: it answers later, so that an application can run it on threads of its own), the
//! images decoded on isard's decoding threads (`isard_system::native::images`, given with the application's wake by
//! `set_images`), the tiles it draws itself (`Tiles`, `Caps`). The renderer draws the map into a window or headless
//! (`isard-wgpu`'s `Engine::windowed`, `Engine::headless`).

use super::{Aborts, DecodedImage, DrawsTiles, Fetch, GivesGrid, Host, TileRequest};
use isard_layers::relief::SIDE;
use isard_layers::xyz::archive::{self, ArchivedTile};
use isard_layers::xyz::nitf::{self, NitfTile};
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

/// An application's raster tiles: the same when it is the same loader
#[derive(Clone)]
pub struct TileLoader(pub Rc<dyn Tiles>);

impl PartialEq for TileLoader {
    fn eq(&self, other: &Self) -> bool {
        Rc::ptr_eq(&self.0, &other.0)
    }
}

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

/// A grid the application made itself (`crate::raster::Grid::new`)
impl GivesGrid for crate::raster::GridSource {
    fn grid(self) -> Option<crate::raster::GridSource> {
        Some(self)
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

/// An image of a file (a model's texture: PNG, JPEG…) decoded at its own size, straight alpha; None if it cannot be
/// read
pub async fn decode_file_image(bytes: Vec<u8>) -> Option<Image> {
    let decoded = images()?.decode(bytes, DecodeSize::Own).await.ok()?;

    Some(decoded.image)
}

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

/// What a tile's file is read through: the application's network given up with the tile's abort, at the tile's
/// priority
fn file_fetch<'a>(request: &'a TileRequest<'_>) -> Result<(NetworkFetch<'a>, isard_system::Priority), Fetch> {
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

    Ok((fetch, priority))
}

/// The bytes of a tile of a file (`pmtiles://<file>/{z}/{x}/{y}`, `mbtiles://…`), read in place through the network;
/// none there is no tile, a file that could not be read an error, retried as a network's
async fn archived(request: &TileRequest<'_>, tile: &ArchivedTile<'_>) -> Result<Vec<u8>, Fetch> {
    let (fetch, priority) = file_fetch(request)?;
    let bytes = archive::tile(&fetch, tile, priority)
        .await
        .map_err(|_| Fetch::Transient)?;

    request.responded.set(true);
    bytes.ok_or(Fetch::Missing)
}

/// The picture of a tile of a NITF file's image (`nitf://<file>/<image>/{z}/{x}/{y}`), made from the file read whole
/// through the network (`isard_layers::xyz::nitf`); past the image is no tile, a file that could not be read an
/// error, retried as a network's
async fn nitf_tile(request: &TileRequest<'_>, tile: &NitfTile<'_>) -> Result<Vec<u8>, Fetch> {
    let (fetch, priority) = file_fetch(request)?;
    let picture = nitf::tile(&fetch, tile, priority).await.map_err(|_| Fetch::Transient)?;

    request.responded.set(true);
    picture.ok_or(Fetch::Missing)
}

/// A file that could not be read: said, and worth a retry
fn unreadable(url: &str, error: &str) -> Fetch {
    <Native as Host>::warn(&format!("isard: {url}: {error}"));
    Fetch::Transient
}

/// The grid of the Cloud-Optimized `GeoTIFF` of a raster or of a relief, read from its file with its first tile
/// (`isard_layers::xyz::cog`): in `crs`, else in the CRS of the EPSG code its keys give; one sample colored by `ramp`
/// (values and their colors, red, green, blue and alpha from 0 to 1), else grey between the least and greatest values
/// of its coarsest level
#[must_use]
pub fn cog_grid(crs: Option<isard_geodesy::crs::Crs>, ramp: Option<Vec<(f64, [f64; 4])>>) -> crate::raster::GridSource {
    use futures_util::FutureExt;

    crate::raster::GridSource::File(Rc::new(crate::raster::FileGrid::new(Box::new(move |url| {
        let (url, crs, ramp) = (url.to_owned(), crs, ramp.clone());

        async move { open_cog(&url, crs, ramp).await }.boxed_local()
    }))))
}

async fn open_cog(
    url: &str,
    crs: Option<isard_geodesy::crs::Crs>,
    ramp: Option<Vec<(f64, [f64; 4])>>,
) -> Result<Rc<crate::raster::Grid>, Fetch> {
    use isard_layers::xyz::cog;

    let abort = <Abort as Aborts>::start().ok_or(Fetch::Transient)?;
    let fetch = NetworkFetch {
        network: NETWORK.with(|n| n.borrow().clone()).ok_or(Fetch::Missing)?,
        abort: &abort,
    };
    let file = cog::open(&fetch, url, isard_system::Priority::High)
        .await
        .map_err(|error| unreadable(url, &error))?;
    let crs = crs
        .or_else(|| file.epsg.and_then(isard_geodesy::crs::Crs::from_epsg))
        .ok_or_else(|| unreadable(url, "its CRS is not built in: give it"))?;
    let stops = match ramp {
        Some(ramp) => Some(ramp),
        None if file.takes_colors() => cog::value_range(&fetch, url)
            .await
            .map_err(|error| unreadable(url, &error))?
            .map(|(least, greatest)| vec![(least, [0.0, 0.0, 0.0, 1.0]), (greatest, [1.0; 4])]),
        None => None,
    };
    let colors = stops.filter(|stops| !stops.is_empty()).map(|stops| cog::Colors {
        rgba: isard_data::style::ramp_texels(&stops, 256),
        min: stops.iter().map(|stop| stop.0).fold(f64::INFINITY, f64::min),
        max: stops.iter().map(|stop| stop.0).fold(f64::NEG_INFINITY, f64::max),
    });

    Ok(Rc::new(crate::raster::Grid::of_cog(
        file.matrices(),
        file.extent(),
        Box::new(crs),
        colors,
    )))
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
    type Encoded = Vec<u8>;
    type Abort = Abort;
    type TileLoader = TileLoader;
    type SourceGrid = crate::raster::GridSource;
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
        let body = if let Some(tile) = ArchivedTile::of_url(request.url) {
            archived(request, &tile).await?
        } else if let Some(tile) = NitfTile::of_url(request.url) {
            nitf_tile(request, &tile).await?
        } else {
            get(request).await?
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

    async fn decode_sized(bytes: Vec<u8>, (width, height): (u32, u32), _abort: &Abort) -> Result<Image, Fetch> {
        let images = images().ok_or(Fetch::Missing)?;
        let Decoded { image, .. } = images
            .decode(bytes, DecodeSize::Sized(width, height))
            .await
            .map_err(|_| Fetch::Transient)?;

        Ok(image)
    }

    async fn cog_image(
        request: &TileRequest<'_>,
        colors: Option<&isard_layers::xyz::cog::Colors>,
    ) -> Result<Image, Fetch> {
        use isard_layers::xyz::cog;

        let tile = cog::CogTile::of_url(request.url).ok_or(Fetch::Missing)?;
        let (fetch, priority) = file_fetch(request)?;
        let image = cog::image(&fetch, &tile, colors, priority)
            .await
            .map_err(|error| unreadable(request.url, &error))?;

        request.responded.set(true);
        match image.ok_or(Fetch::Missing)? {
            cog::Image::Pixels(rgba, (width, height)) => Image::new(width, height, rgba).ok_or(Fetch::Transient),
            cog::Image::Encoded { bytes, tile, within } => {
                let decoded = Self::decode_sized(bytes, tile, request.abort).await?;

                if within == tile {
                    return Ok(decoded);
                }

                // A tile at the image's edge: its pixels within the image, the top-left ones
                let row = within.0 as usize * 4;
                let pixels = decoded
                    .pixels()
                    .chunks_exact(tile.0 as usize * 4)
                    .take(within.1 as usize)
                    .flat_map(|line| &line[..row])
                    .copied()
                    .collect();

                Image::new(within.0, within.1, pixels).ok_or(Fetch::Transient)
            }
        }
    }

    async fn cog_values(request: &TileRequest<'_>) -> Result<(Vec<f32>, (u32, u32)), Fetch> {
        use isard_layers::xyz::cog;

        let tile = cog::CogTile::of_url(request.url).ok_or(Fetch::Missing)?;
        let (fetch, priority) = file_fetch(request)?;
        let values = cog::values(&fetch, &tile, priority)
            .await
            .map_err(|error| unreadable(request.url, &error))?;

        request.responded.set(true);
        values.ok_or(Fetch::Missing)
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
