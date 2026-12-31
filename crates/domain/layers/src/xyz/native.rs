//! The native host of a raster source (`Native`, the `RasterHost` of isard's own platform code): the network the
//! application gives (`set_network`: an `isard_system::native::local::LocalNetwork`, which answers later), the images decoded on isard's decoding threads
//! (`isard_system::native::images`, given with the application's wake by `set_images`), the tiles it draws itself
//! (`Tiles`), the files read in place through the network (archives, NITF, COG). The tasks, the clock and
//! the console are `isard_system`'s (`native::local`, `native::console`).

use super::archive::{self, ArchivedTile};
use super::blank::is_blank;
use super::cog::{self, TileValues};
use super::file_grid::{FileGrid, tile_values};
use super::grid::{Grid, GridSource};
use super::host::{Aborts, DecodedImage, DrawsTiles, FetchFailure, GivesGrid, RasterHost, TileRequest, status};
use super::nitf::{self, NitfTile};
use futures_util::FutureExt;
use isard_geodesy::file_crs::WktCrs;
use isard_graphic_engine::formats::bmp;
use isard_map::camera::tiles::TileId;
use isard_map::ground::kept::SIDE;
pub use isard_system::native::images::{Image, Images};
pub use isard_system::native::local::Abort;
use isard_system::native::local::{LocalFetch, LocalFuture, LocalNetwork};
use isard_system::platform;
use isard_system::{Answer, DecodeSize, Decoded, FetchError, ImageDecode};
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
        let image = self.0.image(tile, size, abort).await?;

        sized(image, size).await
    }

    async fn heights(&self, tile: TileId, abort: &Abort) -> Result<Vec<f32>, FetchFailure> {
        let heights = self.0.heights(tile, abort).await?;

        if heights.len() == SIDE * SIDE {
            Ok(heights)
        } else {
            Err(FetchFailure::Final(
                format!(
                    "a loader's {} altitudes, where a tile has {}",
                    heights.len(),
                    SIDE * SIDE
                )
                .into(),
            ))
        }
    }
}

/// A grid the application made itself (`Grid::new`)
impl GivesGrid<Native> for GridSource<Native> {
    fn grid(self) -> Option<Self> {
        Some(self)
    }
}

/// An image of a loader at `size` × `size` (a texture's slot takes that size only): another size is resized as a
/// downloaded image is, on the decoding threads, which take its pixels as a BMP picture
async fn sized(image: Image, size: u32) -> Result<Image, FetchFailure> {
    let (width, height) = image.size();

    if (width, height) == (size, size) {
        return Ok(image);
    }

    let picture = bmp::rgba(image.pixels(), width as usize, height as usize);

    Native::decode_sized(picture, (size, size), &Abort::default()).await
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

/// What a tile's file is read through: the application's network, given up with `abort`, at the tile's priority. The
/// requests of the file have timeouts of their own: the tile's answer timeout is theirs
fn file_fetch<'a>(
    request: &TileRequest<'_, Native>,
    abort: &'a Abort,
) -> Result<(LocalFetch<'a>, isard_system::Priority), FetchFailure> {
    let network = NETWORK.with(|n| n.borrow().clone()).ok_or(FetchFailure::Missing)?;
    let fetch = LocalFetch { network, abort };

    request.responded.set(true);
    let priority = if request.urgent {
        isard_system::Priority::High
    } else {
        isard_system::Priority::Low
    };

    Ok((fetch, priority))
}

/// The bytes of a tile of a file (`pmtiles://<file>/{z}/{x}/{y}`, `mbtiles://…`), read in place through the network;
/// none there is no tile
async fn archived(request: &TileRequest<'_, Native>, tile: &ArchivedTile<'_>) -> Result<Vec<u8>, FetchFailure> {
    let (fetch, priority) = file_fetch(request, request.abort)?;
    let bytes = archive::tile(&fetch, tile, priority)
        .await
        .map_err(|error| FetchFailure::of(request.url, &error))?;

    bytes.ok_or(FetchFailure::Missing)
}

/// The picture of a tile of a NITF file's image (`nitf://<file>/<image>/{z}/{x}/{y}`), made from the file read whole
/// through the network (`super::nitf`), not given up with the tile that asked first; past the image is no tile
async fn nitf_tile(request: &TileRequest<'_, Native>, tile: &NitfTile<'_>) -> Result<Vec<u8>, FetchFailure> {
    let of_the_file = Abort::default();
    let (fetch, priority) = file_fetch(request, &of_the_file)?;
    let picture = nitf::tile(&fetch, tile, priority)
        .await
        .map_err(|error| FetchFailure::of(request.url, &error))?;

    picture.ok_or(FetchFailure::Missing)
}

/// The grid of the Cloud-Optimized `GeoTIFF` of a raster or of a relief, read from its file with its first tile
/// (`super::cog`): in `crs`, else in the CRS of the EPSG code its keys give; one sample colored by `ramp`
/// (values and their colors, red, green, blue and alpha from 0 to 1), else grey between the least and greatest values
/// of its coarsest level. For an application's own use: `isard-native` has no option for it
#[must_use]
pub fn cog_grid(crs: Option<isard_geodesy::crs::Crs>, ramp: Option<Vec<(f64, [f64; 4])>>) -> GridSource<Native> {
    GridSource::File(Rc::new(FileGrid::new(Box::new(move |url| {
        let (url, crs, ramp) = (url.to_owned(), crs, ramp.clone());

        async move { open_cog(&url, crs, ramp).await }.boxed_local()
    }))))
}

/// The grid of the elevations of a `GeoPackage`, for a relief, read from its file with its first tile
/// (`super::archive::geopackage::elevations`): in `crs`, else in the CRS of the EPSG code the file gives. For an
/// application's own use, as `cog_grid`
#[must_use]
pub fn geopackage_grid(crs: Option<isard_geodesy::crs::Crs>) -> GridSource<Native> {
    GridSource::File(Rc::new(FileGrid::new(Box::new(move |url| {
        let url = url.to_owned();

        async move { open_geopackage(&url, crs).await }.boxed_local()
    }))))
}

/// The failure of the file at `url` whose CRS is not one isard knows, none given for it
fn crs_not_known(url: &str) -> FetchFailure {
    let why = "its CRS is not one isard knows: give it".to_owned();

    FetchFailure::of(url, &FetchError::Unreadable(why))
}

async fn open_geopackage(url: &str, crs: Option<isard_geodesy::crs::Crs>) -> Result<Rc<Grid<Native>>, FetchFailure> {
    let abort = <Abort as Aborts>::start().ok_or(FetchFailure::Transient)?;
    let fetch = LocalFetch {
        network: NETWORK.with(|n| n.borrow().clone()).ok_or(FetchFailure::Missing)?,
        abort: &abort,
    };
    let elevations = super::archive::geopackage_elevations(&fetch, url, isard_system::Priority::High)
        .await
        .map_err(|error| FetchFailure::of(url, &error))?;
    let srs = &elevations.tiles.srs;
    let epsg = srs.organization.eq_ignore_ascii_case("EPSG").then_some(srs.code);
    let crs = crs
        .or_else(|| epsg.and_then(|code| isard_geodesy::crs::Crs::from_epsg(code.try_into().ok()?)))
        .or_else(|| match isard_geodesy::file_crs::read_prj(&srs.definition).crs? {
            WktCrs::Epsg(code) => isard_geodesy::crs::Crs::from_epsg(code),
            WktCrs::Projection(parameters) => Some(isard_geodesy::crs::Crs::Projected(parameters.projection())),
        })
        .ok_or_else(|| crs_not_known(url))?;

    Ok(Rc::new(Grid::of_file(
        elevations.tiles.matrices.iter().map(Into::into).collect(),
        elevations.extent,
        Box::new(crs),
        None,
    )))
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
        .map_err(|error| FetchFailure::of(url, &error))?;
    let crs = crs
        .or_else(|| file.epsg.and_then(isard_geodesy::crs::Crs::from_epsg))
        .ok_or_else(|| crs_not_known(url))?;
    let stops = match ramp {
        Some(ramp) => Some(ramp),
        None if file.takes_colors() => cog::value_range(&fetch, url)
            .await
            .map_err(|error| FetchFailure::of(url, &error))?
            .map(|(least, greatest)| vec![(least, [0.0, 0.0, 0.0, 1.0]), (greatest, [1.0; 4])]),
        None => None,
    };
    let colors = stops.filter(|stops| !stops.is_empty()).map(|stops| {
        let values: Vec<f64> = stops.iter().map(|stop| stop.0).collect();

        cog::Colors::over(&values, isard_data::style::ramp_texels(&stops, 256))
    });

    Ok(Rc::new(Grid::of_file(
        file.matrices(),
        file.extent(),
        Box::new(crs),
        colors,
    )))
}

/// The answer to a GET of a tile's URL through the application's network, its status sorted. It comes whole: when its
/// server started to answer is not known, so that only its whole time counts (`BODY_TIMEOUT_MS`), a server that hangs
/// being the application's network to give up
async fn get(request: &TileRequest<'_, Native>) -> Result<Vec<u8>, FetchFailure> {
    let Some(network) = NETWORK.with(|n| n.borrow().clone()) else {
        return Err(FetchFailure::Missing);
    };

    request.responded.set(true);

    let Answer { status, body, .. } = network
        .get(request.url, None, request.reload, request.abort)
        .await
        .ok_or(FetchFailure::Transient)?;

    self::status(request.url, status)?;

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
        request: &TileRequest<'_, Native>,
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

    async fn cog_image(request: &TileRequest<'_, Native>, colors: Option<&cog::Colors>) -> Result<Image, FetchFailure> {
        let tile = cog::CogTile::of_url(request.url).ok_or(FetchFailure::Missing)?;
        let (fetch, priority) = file_fetch(request, request.abort)?;
        let image = cog::image(&fetch, &tile, colors, priority)
            .await
            .map_err(|error| FetchFailure::of(request.url, &error))?;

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

    async fn file_values(request: &TileRequest<'_, Native>) -> Result<TileValues, FetchFailure> {
        let (fetch, priority) = file_fetch(request, request.abort)?;
        let values = tile_values(&fetch, request.url, priority)
            .await
            .map_err(|error| FetchFailure::of(request.url, &error))?;

        values.ok_or(FetchFailure::Missing)
    }

    async fn decode_pixels(bytes: Vec<u8>, side: u32, _decoders: &(), _abort: &Abort) -> Result<Vec<u8>, FetchFailure> {
        let images = decoding_threads().ok_or(FetchFailure::Missing)?;

        images
            .decode_pixels(bytes, side)
            .await
            .map_err(|_| FetchFailure::Transient)
    }

    async fn fetch_bytes(request: &TileRequest<'_, Native>) -> Result<Vec<u8>, FetchFailure> {
        get(request).await
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use isard_system::native::block_on;
    use std::cell::Cell;
    use std::ops::Range;
    use std::pin::pin;
    use std::task::{Context, Poll, Waker};

    /// Answers every request with a status and a body once `answers`, keeping the requests' aborts
    #[derive(Default)]
    struct Server {
        answers: Rc<Cell<bool>>,
        status: Cell<u16>,
        asked: RefCell<Vec<Abort>>,
    }

    impl LocalNetwork for Server {
        fn get(&self, _: &str, _: Option<Range<u64>>, _: bool, abort: &Abort) -> LocalFuture<Option<Answer>> {
            let (answers, status) = (self.answers.clone(), self.status.get());

            self.asked.borrow_mut().push(abort.clone());

            Box::pin(std::future::poll_fn(move |_| {
                if answers.get() {
                    Poll::Ready(Some(Answer::new(status, b"not a NITF file".to_vec())))
                } else {
                    Poll::Pending
                }
            }))
        }
    }

    fn server(status: u16) -> Rc<Server> {
        let server = Rc::new(Server::default());

        server.status.set(status);
        set_network(Some(server.clone()));

        server
    }

    fn request<'a>(url: &'a str, abort: &'a Abort, responded: &'a Cell<bool>) -> TileRequest<'a, Native> {
        TileRequest {
            url,
            abort,
            responded,
            reload: false,
            urgent: false,
            decoders: &(),
        }
    }

    #[test]
    fn a_nitf_file_slow_to_come_is_downloaded_once_for_its_tiles_and_not_cut_with_the_first() {
        let server = server(200);
        let aborts = [Abort::default(), Abort::default()];
        let responded = [Cell::new(false), Cell::new(false)];
        let requests = [
            request("nitf://https://slow.test/a.ntf/0/0/0/0", &aborts[0], &responded[0]),
            request("nitf://https://slow.test/a.ntf/0/0/1/0", &aborts[1], &responded[1]),
        ];
        let [mut first, mut second] = requests
            .each_ref()
            .map(|r| Box::pin(Native::fetch_encoded_image(r, &[])));
        let mut context = Context::from_waker(Waker::noop());

        assert!(first.as_mut().poll(&mut context).is_pending());
        assert!(second.as_mut().poll(&mut context).is_pending());
        // The tiles' answer timeout does not cut the file
        assert!(responded.iter().all(Cell::get));

        aborts[0].abort();
        assert_eq!(server.asked.borrow().len(), 1);
        assert!(!server.asked.borrow()[0].aborted());

        // The task of a tile cancelled runs on (`xyz::layer`): the file is that of the other
        server.answers.set(true);
        for tile in [first, second] {
            assert!(matches!(block_on(tile), Err(FetchFailure::Final(why)) if why.contains("a.ntf")));
        }
        assert_eq!(server.asked.borrow().len(), 1);
    }

    #[test]
    fn a_nitf_file_that_cannot_be_read_is_not_downloaded_again_but_one_not_there_is() {
        for (status, requests) in [(200, 1), (404, 2), (403, 2)] {
            let server = server(status);
            let url = format!("nitf://https://unread.test/{status}.ntf/0/0/0/0");

            server.answers.set(true);
            for _ in 0..2 {
                let (abort, responded) = (Abort::default(), Cell::new(false));
                let request = request(&url, &abort, &responded);
                let tile = block_on(pin!(Native::fetch_encoded_image(&request, &[])));

                assert_eq!(matches!(tile, Err(FetchFailure::Final(_))), status != 403, "{tile:?}");
                assert_eq!(matches!(tile, Err(FetchFailure::Refused(_))), status == 403, "{tile:?}");
            }
            assert_eq!(server.asked.borrow().len(), requests, "{status}");
        }
    }

    #[test]
    fn an_image_of_a_loader_of_another_size_is_resized() {
        let image = Image::new(2, 1, [255, 0, 0, 255].repeat(2)).expect("2 pixels");

        set_images(Images::new(1, &(std::sync::Arc::new(|| {}) as _)).expect("a decoding thread"));

        let mut resized = pin!(sized(image, 4));
        let mut context = Context::from_waker(Waker::noop());
        let resized = loop {
            if let Poll::Ready(resized) = resized.as_mut().poll(&mut context) {
                break resized.expect("an image");
            }
            std::thread::yield_now();
        };

        assert_eq!(resized.size(), (4, 4));
        assert_eq!(resized.pixels()[..4], [255, 0, 0, 255]);
    }
}
