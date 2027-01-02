//! What loading a raster's tiles asks of the application holding the map (`RasterHost`): the tiles a request brings
//! (`fetch_encoded_image`, decoded by `isard_system`'s `ImageDecode` port through `decode_image` and
//! `decode_pixels`; `fetch_bytes`), the tiles an application draws itself (`DrawsTiles`), a raster's grid as it gives
//! it (`GivesGrid`), the images copied into textures (`DecodedImage`), its clock, its tasks on the frame's thread and
//! its console. A request's timeouts are here too (`timed_out`, `with_timeouts`), and what a tile holds once it arrived
//! (`Pixels`): an image, a mosaic, or the altitudes of a relief, asked of it through `AltitudeSource` (the relief depends
//! on the rasters, never the other way).
//!
//! Each host implements `RasterHost` once: the browser in the page's engine, the native one in `super::native`. A
//! raster is generic over it, so that calls go straight to the host: nothing dynamic on a frame's paths nor for a
//! tile.

use super::grid::GridSource;
use futures_util::future::{Either, select};
use isard_map::camera::tiles::TileId;
use isard_system::FetchError;
use isard_system::retry::{AskAgain, ask_again};
use std::cell::Cell;
use std::pin::pin;
use std::rc::Rc;

/// Age past which a request its server has not answered is given up as hung (ms): aborted and counted a failure
pub const ANSWER_TIMEOUT_MS: f64 = super::download::ANSWER_TIMEOUT.as_millis() as f64;
/// Age past which a request answered is given up all the same (ms): a slow link brings a tile's body slowly, not never
pub const BODY_TIMEOUT_MS: f64 = super::download::BODY_TIMEOUT.as_millis() as f64;

/// Why a tile could not be had
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FetchFailure {
    /// No tile at this place (404, 204): final
    Missing,
    /// Network error, server error, decoding error: worth a retry
    Transient,
    /// As `Transient`, why being known: a file the page could not read (its module not found). A sentence the layer
    /// says
    Unread(Rc<str>),
    /// The server asks for fewer requests (429, 503): retried later, the source slowing down
    Throttled,
    /// The server wants other credentials (401, 403): retried later, as the page may renew them
    /// (`setRequestHeaders`). What was refused, a sentence the layer says once
    Refused(Rc<str>),
    /// The same request would fail alike (a file that cannot be read): not asked again before the source changes. What
    /// failed and why, a sentence the layer says once
    Final(Rc<str>),
}

impl FetchFailure {
    /// The failure of the request of `url`, by the one retry rule (`isard_system::retry::ask_again`)
    #[must_use]
    pub fn of(url: &str, error: &FetchError) -> Self {
        match (error, ask_again(error)) {
            // The page's rules (`setAllowedOrigins`) have said it
            (FetchError::Refused, _) => Self::Missing,
            (_, AskAgain::Never) => Self::Final(format!("{url}: {error}").into()),
            (_, AskAgain::Refused) => Self::Refused(format!("{url}: {error}").into()),
            (_, AskAgain::Slower) => Self::Throttled,
            (_, AskAgain::Later) => Self::Transient,
        }
    }
}

/// A raster tile's request
pub struct TileRequest<'a, H: RasterHost> {
    /// The tile's URL
    pub url: &'a str,
    /// Its abort
    pub abort: &'a H::Abort,
    /// Set once its server answered (its body may still be on the way): a request answered is given more time
    pub responded: &'a Cell<bool>,
    /// Past the HTTP cache: a tile that failed before (the cache may hold the error)
    pub reload: bool,
    /// Asked first (a tile at the screen's center)
    pub urgent: bool,
    /// What reads it for its map, where its host does not itself
    pub decoders: &'a H::Decoders,
}

/// What a raster source asks of its host
pub trait RasterHost: Sized + 'static {
    /// A decoded image, straight alpha
    type Image: DecodedImage;
    /// An encoded image (a raster tile's answer), where the host holds it: the browser's `Blob`, bytes natively
    type Encoded;
    /// The abort of a request
    type Abort: Aborts;
    /// Draws an application's raster tiles (`addRaster`'s `loader`)
    type TileLoader: DrawsTiles<Self::Image, Self::Abort>;
    /// A raster's grid as the application gives it (`addRaster`'s `grid`): the page's description in a browser, its
    /// CRS the page's geodesy module; the engine's own natively
    type SourceGrid: GivesGrid<Self>;
    /// What a map's page reads for its rasters: a decoded image's edges off its main thread (`setTileLoader`'s
    /// workers, none without them), the tiles of files (`setArchiveReader`). Nothing natively: the host reads both
    type Decoders: Clone + Default + 'static;

    /// A raster tile's encoded image, its server's answer. An answer of one of the source's `blank` tiles (byte
    /// length, FNV-1a 64: `is_blank`) is no tile
    fn fetch_encoded_image(
        request: &TileRequest<'_, Self>,
        blank: &[(u32, u64)],
    ) -> impl Future<Output = Result<Self::Encoded, FetchFailure>>;

    /// An encoded image decoded off the frame's thread at `size` × `size` (another size resized), through the
    /// `ImageDecode` port of `isard_system`; `edges`: its four edges' pixels read too, through these decoders
    /// (`isard_system::edges`), None where they cannot (a browser without decoding workers). A decoding error is
    /// worth a retry
    fn decode_image(
        encoded: Self::Encoded,
        size: u32,
        edges: Option<&Self::Decoders>,
        abort: &Self::Abort,
    ) -> impl Future<Output = Result<(Self::Image, Option<Vec<u8>>), FetchFailure>>;

    /// An encoded image decoded off the frame's thread at `width` × `height` (another size resized): a source tile of
    /// another grid, laid into the mosaic its Web Mercator tile is drawn from (`Mosaic`) at the size its plan gives it.
    /// A decoding error is worth a retry
    fn decode_sized(
        encoded: Self::Encoded,
        size: (u32, u32),
        abort: &Self::Abort,
    ) -> impl Future<Output = Result<Self::Image, FetchFailure>>;

    /// An encoded image decoded into `side` × `side` RGBA8 pixels in the module's memory, read as data (a relief's
    /// altitudes in their colors, `ImageDecode::decode_pixels`): by the page's decoding workers when there are some
    fn decode_pixels(
        encoded: Self::Encoded,
        side: u32,
        decoders: &Self::Decoders,
        abort: &Self::Abort,
    ) -> impl Future<Output = Result<Vec<u8>, FetchFailure>>;

    /// A body in the module's memory: a relief's raw grid of altitudes, a DTED cell
    fn fetch_bytes(request: &TileRequest<'_, Self>) -> impl Future<Output = Result<Vec<u8>, FetchFailure>>;

    /// The tile of a Cloud-Optimized `GeoTIFF` at the request's URL (`cog://<file>/<level>/<column>/<row>`) as an
    /// image of its pixels within the file's image, one sample colored by `colors` (else grey): read and decoded by
    /// `isard_layers::xyz::cog`, in the page's workers in a browser
    fn cog_image(
        request: &TileRequest<'_, Self>,
        colors: Option<&super::cog::Colors>,
    ) -> impl Future<Output = Result<Self::Image, FetchFailure>>;

    /// The values of the tile of a file at the request's URL (`file_grid::tile_values`: a COG's first sample, a
    /// `GeoPackage`'s elevations; NaN where there is no data) and their width and height
    fn file_values(
        request: &TileRequest<'_, Self>,
    ) -> impl Future<Output = Result<super::cog::TileValues, FetchFailure>>;

    /// Milliseconds on a monotonic, sub-millisecond clock: for time budgets within a frame, the tiles' ages, the fades
    fn now() -> f64;

    /// Resolves after `ms` milliseconds (at once for a time that is not one)
    fn sleep(ms: f64) -> impl Future<Output = ()>;

    /// Runs a task to its end, on the frame's thread
    fn spawn(task: impl Future<Output = ()> + 'static);

    /// Says a warning in the application's console
    fn warn(message: &str);

    /// Says an error in the application's console (a file that cannot be read)
    fn error(message: &str);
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

/// A decoded source image of a mosaic, shared by the mosaics of neighbouring tiles and by the cache of its grid
/// (`super::grid::Grid`): closed when the last of them lets it go
pub struct SourceImage<I: DecodedImage>(pub I);

impl<I: DecodedImage> Drop for SourceImage<I> {
    fn drop(&mut self) {
        self.0.close();
    }
}

/// A source image of a mosaic and its top-left corner in it (pixels)
pub type PlacedImage<I> = (Rc<SourceImage<I>>, (u32, u32));

/// The source images of a tile of another grid, for the GPU to draw the tile from (`isard_graphic_engine::renderer::pages::slots::Job`): their
/// mosaic, and for each point of the tile's mesh (`isard_layers::xyz::reprojection::Plan::mesh`) its place in it. Its
/// images are closed as it is dropped, once their copies are submitted, unless another mosaic or the cache still
/// holds them
pub struct Mosaic<I: DecodedImage> {
    /// The source images, straight alpha, each with its top-left corner in the mosaic (pixels)
    pub sources: Vec<PlacedImage<I>>,
    /// The mosaic's width and height (pixels)
    pub size: (u32, u32),
    /// Two numbers a point of the mesh (pixels of the mosaic), NaN where the source has none
    pub mesh: Vec<f32>,
}

impl<I: DecodedImage> Mosaic<I> {
    /// The mosaic as the GPU reads it: a picture of its size, each source copied at its place
    ///
    /// # Errors
    ///
    /// A picture past the GPU's largest, or an image the GPU's memory does not copy
    pub fn picture(&self, memory: &dyn isard_rhi::memory::Gpu) -> Result<isard_rhi::memory::Image, String> {
        let picture = memory.picture(self.size, false)?;

        for (image, origin) in &self.sources {
            memory.copy_image_at(image.0.source(), image.0.size(), &picture, *origin)?;
        }

        Ok(picture)
    }
}

/// Draws an application's raster tiles: an image of `size` × `size` (another size resized), altitudes as a fetched
/// grid's; `FetchFailure::Missing` for no tile here
pub trait DrawsTiles<I: DecodedImage, A>: Clone + PartialEq + 'static {
    /// A tile's image
    fn image(&self, tile: TileId, size: u32, abort: &A) -> impl Future<Output = Result<I, FetchFailure>>;

    /// A tile's 256 × 256 altitudes, rows from the north
    fn heights(&self, tile: TileId, abort: &A) -> impl Future<Output = Result<Vec<f32>, FetchFailure>>;
}

/// Where a raster whose tiles are altitudes takes them from, in place of images (the relief,
/// `crate::relief::layer::Relief`)
pub trait AltitudeSource<H: RasterHost>: Clone + 'static {
    /// The altitudes of `tile` made ready for its pool (256 × 256, rows from the north, NaN where there is none),
    /// downloaded as `request` asks (its URL aside: the source has its own); None where there is no tile
    ///
    /// # Errors
    ///
    /// A failure worth a retry, a server asking for fewer requests, or a failure for good
    fn altitudes(
        &self,
        tile: TileId,
        request: &TileRequest<'_, H>,
    ) -> impl Future<Output = Result<Option<Vec<f32>>, FetchFailure>>;

    /// Fills the altitudes a tile has none for, as it enters the pool; `ancestor`: its nearest ancestor loaded and the
    /// coarse copy of its altitudes
    fn fill(&self, heights: &mut [f32], tile: TileId, ancestor: Option<(TileId, &[f32])>);

    /// Whether its altitudes, above the sea, are raised by the geoid's height (`isard_map::ground::Relief`)
    fn raised_by_geoid(&self) -> bool;
}

/// The altitudes of a raster of images: none, and no value of this type
#[derive(Clone, Copy)]
pub enum ImagesOnly {}

impl<H: RasterHost> AltitudeSource<H> for ImagesOnly {
    #[expect(clippy::unused_async_trait_impl, reason = "no value to call it on")]
    async fn altitudes(&self, _: TileId, _: &TileRequest<'_, H>) -> Result<Option<Vec<f32>>, FetchFailure> {
        match *self {}
    }

    fn fill(&self, _: &mut [f32], _: TileId, _: Option<(TileId, &[f32])>) {
        match *self {}
    }

    fn raised_by_geoid(&self) -> bool {
        match *self {}
    }
}

/// The content of an arrived tile
pub enum Pixels<H: RasterHost> {
    /// A decoded image, not premultiplied
    Image(H::Image),
    /// The mosaic of another grid's images a tile is drawn from
    Mosaic(Mosaic<H::Image>),
    /// 256 × 256 altitudes, rows from the north
    Heights(Vec<f32>),
    /// Nothing: a tile the layer's mask leaves out, never fetched
    Empty,
}

impl<H: RasterHost> Pixels<H> {
    /// Frees the decoded image (outside the wasm heap in a browser)
    pub fn close(&self) {
        match self {
            Self::Image(image) => DecodedImage::close(image),
            // Its images closed as it is dropped, unless its grid keeps them (`SourceImage`)
            Self::Mosaic(_) | Self::Heights(_) | Self::Empty => {}
        }
    }
}

/// Gives a raster's grid to plan its tiles from (`super::grid::Grid`)
pub trait GivesGrid<H: RasterHost> {
    /// The grid, or what reads it from the raster's file; none where the application's description cannot be read
    /// (said on the console)
    fn grid(self) -> Option<GridSource<H>>;
}

/// Resolves once a request is past its time: its server has not answered (`responded`) by `ANSWER_TIMEOUT_MS`, or its
/// body has not all come by `BODY_TIMEOUT_MS`
pub async fn timed_out<H: RasterHost>(responded: &Cell<bool>) {
    H::sleep(ANSWER_TIMEOUT_MS).await;

    if responded.get() {
        H::sleep(BODY_TIMEOUT_MS - ANSWER_TIMEOUT_MS).await;
    }
}

/// What `load` gives for a request of `url` of its own (not a tile's: several wait for it), given up past a tile's
/// timeouts even if `load` ignores its abort (a page's loader); `reload` and `urgent`: the request's
///
/// # Errors
///
/// What `load` fails with, or `FetchFailure::Transient` past the timeouts or when no request can start
pub async fn with_timeouts<H: RasterHost, T>(
    url: &str,
    decoders: &H::Decoders,
    (reload, urgent): (bool, bool),
    load: impl AsyncFnOnce(&TileRequest<'_, H>) -> Result<T, FetchFailure>,
) -> Result<T, FetchFailure> {
    let abort = H::Abort::start().ok_or(FetchFailure::Transient)?;
    let responded = Cell::new(false);
    let request = TileRequest {
        url,
        abort: &abort,
        responded: &responded,
        reload,
        urgent,
        decoders,
    };
    let loading = pin!(load(&request));
    let late = pin!(timed_out::<H>(&responded));
    let loaded = select(loading, late).await;

    match loaded {
        Either::Left((loaded, _)) => loaded,
        Either::Right(_) => {
            abort.abort();

            Err(FetchFailure::Transient)
        }
    }
}

/// The status of the answer to the request of `url` sorted as the `Fetch` port sorts it
/// (`isard_system::ports::fetch::has_body`): missing (204, 404, 410: no tile there), else as `FetchFailure::of`
///
/// # Errors
///
/// The status is not a success
pub fn status(url: &str, code: u16) -> Result<(), FetchFailure> {
    match isard_system::ports::fetch::has_body(code) {
        Ok(true) => Ok(()),
        Ok(false) => Err(FetchFailure::Missing),
        Err(error) => Err(FetchFailure::of(url, &error)),
    }
}
