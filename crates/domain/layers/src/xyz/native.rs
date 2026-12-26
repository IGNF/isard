//! The native host of a raster source (`Native`, the `RasterHost` of isard's own platform code): the network the application gives (`set_network`: an
//! `isard_system::native::local::LocalNetwork`, which answers later), the images decoded on isard's decoding threads
//! (`isard_system::native::images`, given with the application's wake by `set_images`), the tiles it draws itself
//! (`Tiles`), the files read in place through the network (archives, NITF, COG). The tasks, the clock and
//! the console are `isard_system`'s (`native::local`, `native::console`).

use super::archive::{self, ArchivedTile};
use super::blank::is_blank;
use super::cog;
use super::file_grid::FileGrid;
use super::grid::{Grid, GridSource};
use super::host::{Aborts, DecodedImage, DrawsTiles, FetchFailure, GivesGrid, RasterHost, TileRequest, status};
use super::nitf::{self, NitfTile};
use futures_util::FutureExt;
use isard_map::camera::tiles::TileId;
use isard_map::ground::kept::SIDE;
pub use isard_system::native::images::{Image, Images};
pub use isard_system::native::local::Abort;
use isard_system::native::local::{Local, LocalFetch, LocalFuture, LocalNetwork};
use isard_system::platform;
use isard_system::{Answer, Clock, DecodeSize, Decoded, ImageDecode};
use std::cell::RefCell;
use std::rc::Rc;

/// The native host
pub struct Native;

impl DecodedImage for Image {
    fn size(&self) -> (u32, u32) {
        self.dimensions()
    }

    fn close(&self) {}

    fn source(&self) -> isard_rhi::memory::ImageSource<'_> {
        isard_rhi::memory::ImageSource::Rgba(self.pixels())
    }
}

impl Aborts for Abort {
    fn start() -> Option<Self> {
        Some(Self::default())
    }

    fn abort(&self) {
        Self::abort(self);
    }

    fn aborted(&self) -> bool {
        Self::aborted(self)
    }
}

/// The raster tiles an application draws itself (`addRaster`'s `loader`): an image of `size` × `size`, or a relief's
/// 256 × 256 altitudes; `FetchFailure::Missing` for no tile here
pub trait Tiles {
    /// A tile's image
    fn image(&self, tile: TileId, size: u32, abort: &Abort) -> LocalFuture<Result<Image, FetchFailure>>;

    /// A tile's altitudes, rows from the north
    fn heights(&self, tile: TileId, abort: &Abort) -> LocalFuture<Result<Vec<f32>, FetchFailure>>;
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
    async fn image(&self, tile: TileId, size: u32, abort: &Abort) -> Result<Image, FetchFailure> {
        sized(self.0.image(tile, size, abort).await?, size)
    }

    async fn heights(&self, tile: TileId, abort: &Abort) -> Result<Vec<f32>, FetchFailure> {
        let heights = self.0.heights(tile, abort).await?;

        if heights.len() == SIDE * SIDE {
            Ok(heights)
        } else {
            Err(FetchFailure::Transient)
        }
    }
}

/// A grid the application made itself (`Grid::new`)
impl GivesGrid<Native> for GridSource<Native> {
    fn grid(self) -> Option<Self> {
        Some(self)
    }
}

/// An image of `size` × `size`: one of another size is an error (a texture's slot takes that size only)
fn sized(image: Image, size: u32) -> Result<Image, FetchFailure> {
    if image.size() == (size, size) {
        Ok(image)
    } else {
        Err(FetchFailure::Transient)
    }
}

thread_local! {
    /// The application's network (`set_network`)
    static NETWORK: RefCell<Option<Rc<dyn LocalNetwork>>> = const { RefCell::new(None) };
    /// The images' decoding threads (`set_images`)
    static IMAGES: RefCell<Option<Images>> = const { RefCell::new(None) };
}

/// The network the requests by URL go through; none: such tiles are missing
pub fn set_network(network: Option<Rc<dyn LocalNetwork>>) {
    NETWORK.with(|n| *n.borrow_mut() = network);
}

/// The threads decoding the images, made with the application's wake (`Images::new`): each image decoded wakes its
/// event loop. Without, no image is decoded: the raster tiles are missing, the models' textures left out
pub fn set_images(images: Images) {
    IMAGES.with(|i| *i.borrow_mut() = Some(images));
}

/// The images' decoding threads (`set_images`)
#[must_use]
pub fn decoding_threads() -> Option<Images> {
    IMAGES.with(|i| i.borrow().clone())
}

/// What a tile's file is read through: the application's network given up with the tile's abort, at the tile's
/// priority
fn file_fetch<'a>(
    request: &'a TileRequest<'_, Abort>,
) -> Result<(LocalFetch<'a>, isard_system::Priority), FetchFailure> {
    let network = NETWORK.with(|n| n.borrow().clone()).ok_or(FetchFailure::Missing)?;
    let fetch = LocalFetch {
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
async fn archived(request: &TileRequest<'_, Abort>, tile: &ArchivedTile<'_>) -> Result<Vec<u8>, FetchFailure> {
    let (fetch, priority) = file_fetch(request)?;
    let bytes = archive::tile(&fetch, tile, priority)
        .await
        .map_err(|_| FetchFailure::Transient)?;

    request.responded.set(true);
    bytes.ok_or(FetchFailure::Missing)
}

/// The picture of a tile of a NITF file's image (`nitf://<file>/<image>/{z}/{x}/{y}`), made from the file read whole
/// through the network (`super::nitf`); past the image is no tile, a file that could not be read an
/// error, retried as a network's
async fn nitf_tile(request: &TileRequest<'_, Abort>, tile: &NitfTile<'_>) -> Result<Vec<u8>, FetchFailure> {
    let (fetch, priority) = file_fetch(request)?;
    let picture = nitf::tile(&fetch, tile, priority)
        .await
        .map_err(|_| FetchFailure::Transient)?;

    request.responded.set(true);
    picture.ok_or(FetchFailure::Missing)
}

/// A file that could not be read: said, and worth a retry
fn unreadable(url: &str, error: &str) -> FetchFailure {
    isard_system::native::console::warn(&format!("isard: {url}: {error}"));
    FetchFailure::Transient
}

/// The grid of the Cloud-Optimized `GeoTIFF` of a raster or of a relief, read from its file with its first tile
/// (`super::cog`): in `crs`, else in the CRS of the EPSG code its keys give; one sample colored by `ramp`
/// (values and their colors, red, green, blue and alpha from 0 to 1), else grey between the least and greatest values
/// of its coarsest level
#[must_use]
pub fn cog_grid(crs: Option<isard_geodesy::crs::Crs>, ramp: Option<Vec<(f64, [f64; 4])>>) -> GridSource<Native> {
    GridSource::File(Rc::new(FileGrid::new(Box::new(move |url| {
        let (url, crs, ramp) = (url.to_owned(), crs, ramp.clone());

        async move { open_cog(&url, crs, ramp).await }.boxed_local()
    }))))
}

async fn open_cog(
    url: &str,
    crs: Option<isard_geodesy::crs::Crs>,
    ramp: Option<Vec<(f64, [f64; 4])>>,
) -> Result<Rc<Grid<Native>>, FetchFailure> {
    let abort = <Abort as Aborts>::start().ok_or(FetchFailure::Transient)?;
    let fetch = LocalFetch {
        network: NETWORK.with(|n| n.borrow().clone()).ok_or(FetchFailure::Missing)?,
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

    Ok(Rc::new(Grid::of_cog(
        file.matrices(),
        file.extent(),
        Box::new(crs),
        colors,
    )))
}

/// The answer to a GET of a tile's URL through the application's network, its status sorted
async fn get(request: &TileRequest<'_, Abort>) -> Result<Vec<u8>, FetchFailure> {
    let Some(network) = NETWORK.with(|n| n.borrow().clone()) else {
        return Err(FetchFailure::Missing);
    };
    let Answer { status, body, .. } = network
        .get(request.url, None, request.reload, request.abort)
        .await
        .ok_or(FetchFailure::Transient)?;

    request.responded.set(true);
    self::status(status)?;

    Ok(body)
}

impl RasterHost for Native {
    type Image = Image;
    type Encoded = Vec<u8>;
    type Abort = Abort;
    type TileLoader = TileLoader;
    type SourceGrid = GridSource<Self>;
    type Decoders = ();

    fn now() -> f64 {
        platform::now()
    }

    async fn sleep(ms: f64) {
        platform::sleep(ms).await;
    }

    fn spawn(task: impl Future<Output = ()> + 'static) {
        platform::spawn(task);
    }

    fn warn(message: &str) {
        platform::warn(message);
    }

    fn error(message: &str) {
        platform::error(message);
    }

    async fn fetch_encoded_image(
        request: &TileRequest<'_, Abort>,
        blank: &[(u32, u64)],
    ) -> Result<Vec<u8>, FetchFailure> {
        let body = if let Some(tile) = ArchivedTile::of_url(request.url) {
            archived(request, &tile).await?
        } else if let Some(tile) = NitfTile::of_url(request.url) {
            nitf_tile(request, &tile).await?
        } else {
            get(request).await?
        };

        if is_blank(&body, blank) {
            return Err(FetchFailure::Missing);
        }

        Ok(body)
    }

    async fn decode_image(
        bytes: Vec<u8>,
        size: u32,
        edges: Option<&()>,
        _abort: &Abort,
    ) -> Result<(Image, Option<Vec<u8>>), FetchFailure> {
        let images = decoding_threads().ok_or(FetchFailure::Missing)?;
        let size = if edges.is_some() {
            DecodeSize::SquareWithEdges(size)
        } else {
            DecodeSize::Square(size)
        };
        let Decoded { image, edges } = images.decode(bytes, size).await.map_err(|_| FetchFailure::Transient)?;

        Ok((image, edges))
    }

    async fn decode_sized(bytes: Vec<u8>, (width, height): (u32, u32), _abort: &Abort) -> Result<Image, FetchFailure> {
        let images = decoding_threads().ok_or(FetchFailure::Missing)?;
        let Decoded { image, .. } = images
            .decode(bytes, DecodeSize::Sized(width, height))
            .await
            .map_err(|_| FetchFailure::Transient)?;

        Ok(image)
    }

    async fn cog_image(request: &TileRequest<'_, Abort>, colors: Option<&cog::Colors>) -> Result<Image, FetchFailure> {
        let tile = cog::CogTile::of_url(request.url).ok_or(FetchFailure::Missing)?;
        let (fetch, priority) = file_fetch(request)?;
        let image = cog::image(&fetch, &tile, colors, priority)
            .await
            .map_err(|error| unreadable(request.url, &error))?;

        request.responded.set(true);
        match image.ok_or(FetchFailure::Missing)? {
            cog::Image::Pixels(rgba, (width, height)) => Image::new(width, height, rgba).ok_or(FetchFailure::Transient),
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

                Image::new(within.0, within.1, pixels).ok_or(FetchFailure::Transient)
            }
        }
    }

    async fn cog_values(request: &TileRequest<'_, Abort>) -> Result<(Vec<f32>, (u32, u32)), FetchFailure> {
        let tile = cog::CogTile::of_url(request.url).ok_or(FetchFailure::Missing)?;
        let (fetch, priority) = file_fetch(request)?;
        let values = cog::values(&fetch, &tile, priority)
            .await
            .map_err(|error| unreadable(request.url, &error))?;

        request.responded.set(true);
        values.ok_or(FetchFailure::Missing)
    }

    async fn decode_pixels(bytes: Vec<u8>, side: u32, _decoders: &(), _abort: &Abort) -> Result<Vec<u8>, FetchFailure> {
        let images = decoding_threads().ok_or(FetchFailure::Missing)?;

        images
            .decode_pixels(bytes, side)
            .await
            .map_err(|_| FetchFailure::Transient)
    }

    async fn fetch_bytes(request: &TileRequest<'_, Abort>) -> Result<Vec<u8>, FetchFailure> {
        get(request).await
    }
}
