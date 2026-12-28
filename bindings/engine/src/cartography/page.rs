//! The browser as a raster source's host (`Browser`, an `isard_layers::xyz::host::RasterHost`): `fetch` with the page's rules (`setRequestHeaders`, `setAllowedOrigins`:
//! `isard_system::web::rules`), images decoded by `createImageBitmap` off the main thread
//! (`isard_system::web::images`), the page's loaders (functions returning promises). The clock, the timers and the
//! console are `isard_system::web`'s.

use isard_layers::feature_layers::style::ramp_of;
use isard_layers::xyz::archive::ArchivedTile;
use isard_layers::xyz::blank::{is_blank, may_be_blank};
use isard_layers::xyz::file_grid::FileGrid;
use isard_layers::xyz::grid::{Grid, GridSource};
use isard_layers::xyz::host::{Aborts, DecodedImage, DrawsTiles, FetchFailure, GivesGrid, RasterHost, status};
use isard_layers::xyz::nitf::NitfTile;
use isard_map::camera::tiles::TileId;
use isard_map::ground::kept::SIDE;
use isard_system::platform;
use isard_system::retry::AskAgain;
use isard_system::web::failures;
use isard_system::web::images::{Images, bitmap_options};
use isard_system::web::rules::{self, allowed_url, fetch_priority};
use isard_system::{DecodeSize, Decoded, ImageDecode, Priority};
use std::cell::{Cell, RefCell};
use wasm_bindgen::JsCast;
use wasm_bindgen::prelude::*;
use wasm_bindgen_futures::JsFuture;

/// The browser
pub struct Browser;

/// A decoded image of the page: an `ImageBitmap`, living outside the module's memory until it is closed
pub struct PageImage(pub web_sys::ImageBitmap);

impl From<web_sys::ImageBitmap> for PageImage {
    fn from(bitmap: web_sys::ImageBitmap) -> Self {
        Self(bitmap)
    }
}

/// The abort of a page's request: an `AbortController`
#[derive(Clone)]
pub struct PageAbort(web_sys::AbortController);

impl PageAbort {
    /// The signal its request listens to
    fn signal(&self) -> web_sys::AbortSignal {
        self.0.signal()
    }
}

#[wasm_bindgen]
extern "C" {
    /// A page's raster tiles, or a relief's altitudes (256 × 256 floats); null: no tile there
    #[wasm_bindgen(
        typescript_type = "((z: number, x: number, y: number, signal: AbortSignal) => Promise<ImageBitmap | Float32Array | null>)"
    )]
    #[derive(Clone, PartialEq)]
    pub type PageTiles;

    /// A raster's grid as the page gives it (`cartography/raster.ts`, `engineGrid`): its matrices' identifiers
    /// (what replaces `{z}`) and `GRID_NUMBERS` numbers each, its bounds (west, south, east, north), or the levels of
    /// tiles in longitudes and latitudes; its CRS's conversions of a batch of points in place, the page's geodesy
    /// module's. A Cloud-Optimized `GeoTIFF`'s: `open(url)`, a promise of its grid once its head is read
    /// (`cartography/archives.ts`, `cogGrid`), with the box of its image in its CRS (`extent`) in place of bounds and the ramp of
    /// its one sample
    #[wasm_bindgen(
        typescript_type = "{ ids: string[]; numbers: Float64Array; bounds?: Float64Array; equirectangular?: [min: number, max: number]; extent?: Float64Array; corners?: Float64Array; colors?: { values: Float64Array; css: string[] }; forward?(points: Float64Array): void; inverse?(points: Float64Array): void } | { open(url: string): Promise<unknown> }"
    )]
    pub type PageGrid;

    #[wasm_bindgen(method, getter)]
    fn open(this: &PageGrid) -> Option<js_sys::Function>;
    #[wasm_bindgen(method, getter)]
    fn extent(this: &PageGrid) -> Option<Vec<f64>>;
    #[wasm_bindgen(method, getter)]
    fn colors(this: &PageGrid) -> JsValue;

    #[wasm_bindgen(method, getter)]
    fn ids(this: &PageGrid) -> Option<Vec<String>>;
    #[wasm_bindgen(method, getter)]
    fn numbers(this: &PageGrid) -> Option<Vec<f64>>;
    #[wasm_bindgen(method, getter)]
    fn bounds(this: &PageGrid) -> Option<Vec<f64>>;
    #[wasm_bindgen(method, getter)]
    fn equirectangular(this: &PageGrid) -> Option<Vec<u8>>;
    #[wasm_bindgen(method, getter)]
    fn corners(this: &PageGrid) -> Option<Vec<f64>>;
    #[wasm_bindgen(method, getter)]
    fn forward(this: &PageGrid) -> Option<js_sys::Function>;
    #[wasm_bindgen(method, getter)]
    fn inverse(this: &PageGrid) -> Option<js_sys::Function>;
}

/// Numbers the page gives for each matrix of a grid: resolution, its height, origin x and y, tile width and height,
/// matrix width and height (infinite: unbounded), limits (first column, first row, last column, last row; NaN: none)
const GRID_NUMBERS: usize = 12;

/// A grid's CRS in the page: its conversions of a batch of points in place
struct PageCrs {
    forward: js_sys::Function,
    inverse: js_sys::Function,
}

impl PageCrs {
    /// `points` converted by `function` in place; NaN where it throws, said on the console
    fn convert(function: &js_sys::Function, points: &mut [f64]) {
        let array = js_sys::Float64Array::from(&*points);

        match function.call1(&JsValue::NULL, &array) {
            Ok(_) => array.copy_to(points),
            Err(thrown) => {
                points.fill(f64::NAN);
                web_sys::console::error_2(&JsValue::from_str("isard: a raster grid's CRS failed:"), &thrown);
            }
        }
    }
}

impl isard_layers::xyz::reprojection::SourceCrs for PageCrs {
    fn forward_points(&mut self, points: &mut [f64]) {
        Self::convert(&self.forward, points);
    }

    fn inverse_points(&mut self, points: &mut [f64]) {
        Self::convert(&self.inverse, points);
    }
}

/// A raster tile's request in the page
type TileRequest<'a> = isard_layers::xyz::host::TileRequest<'a, PageAbort>;

impl GivesGrid<Browser> for PageGrid {
    fn grid(self) -> Option<GridSource<Browser>> {
        use futures_util::FutureExt;

        let Some(open) = self.open() else {
            return self.known().map(GridSource::Known);
        };

        let said = std::rc::Rc::new(Cell::new(false));

        Some(GridSource::File(std::rc::Rc::new(FileGrid::new(Box::new(
            move |url| {
                let (open, url, said) = (open.clone(), url.to_owned(), said.clone());

                async move { opened(&open, &url, &said).await }.boxed_local()
            },
        )))))
    }
}

/// Why a file of the page could not be read, from the error its module or its worker threw
fn failure(thrown: &JsValue) -> FetchFailure {
    match failures::caught(thrown) {
        // The layer says it, with its own `isard: `
        (AskAgain::Never, why) => {
            FetchFailure::Final(why.split_once("isard: ").map_or(why.as_str(), |(_, why)| why).into())
        }
        (AskAgain::Slower, _) => FetchFailure::Throttled,
        (AskAgain::Later, _) => FetchFailure::Transient,
    }
}

/// The grid of the file at `url` as the page's `open` reads it. A failure that may pass is said on the console the
/// first time (`said`): asked again without a word, a module that is not found would fail in silence for ever
async fn opened(
    open: &js_sys::Function,
    url: &str,
    said: &Cell<bool>,
) -> Result<std::rc::Rc<Grid<Browser>>, FetchFailure> {
    let failed = |thrown: JsValue| {
        let failure = failure(&thrown);

        if !matches!(failure, FetchFailure::Final(_)) && !said.replace(true) {
            web_sys::console::warn_2(
                &JsValue::from_str(&format!("isard: {url} could not be read, asked again:")),
                &thrown,
            );
        }

        failure
    };
    let promise = open
        .call1(&JsValue::NULL, &JsValue::from_str(url))
        .and_then(JsCast::dyn_into::<js_sys::Promise>)
        .map_err(failed)?;
    let grid: PageGrid = JsFuture::from(promise).await.map_err(failed)?.unchecked_into();

    grid.known()
        .ok_or_else(|| FetchFailure::Final(format!("{url}: its grid cannot be read").into()))
}

impl PageGrid {
    /// The grid of a description that holds it; none where it cannot be read (said on the console)
    fn known(self) -> Option<std::rc::Rc<Grid<Browser>>> {
        use isard_layers::xyz::reprojection::{Matrix, equirectangular};

        // A grid known by its corners alone (a NITF image's) has no CRS of the page: its unit square placed by them
        let corners = self.corners().and_then(|c| <[f64; 8]>::try_from(c.as_slice()).ok());
        let crs: Box<dyn isard_layers::xyz::reprojection::SourceCrs> = match (corners, self.forward(), self.inverse()) {
            (Some(corners), _, _) => Box::new(isard_layers::xyz::nitf::Corners::from(corners)),
            (None, Some(forward), Some(inverse)) => Box::new(PageCrs { forward, inverse }),
            _ => {
                web_sys::console::error_1(&JsValue::from_str("isard: a raster grid without its CRS's conversions"));
                return None;
            }
        };
        let bounds = self.bounds().and_then(|b| <[f64; 4]>::try_from(b.as_slice()).ok());
        let matrices = if let Some(&[min, max]) = self.equirectangular().as_deref() {
            equirectangular(min, max)
        } else {
            let numbers = self.numbers().unwrap_or_default();

            self.ids()
                .unwrap_or_default()
                .into_iter()
                .zip(numbers.as_chunks::<GRID_NUMBERS>().0)
                .map(|(id, n)| Matrix {
                    id,
                    resolution: n[0],
                    resolution_y: n[1],
                    origin: [n[2], n[3]],
                    tile_width: n[4],
                    tile_height: n[5],
                    matrix_width: n[6],
                    matrix_height: n[7],
                    limits: (!n[8].is_nan()).then(|| [n[8], n[9], n[10], n[11]]),
                })
                .collect()
        };

        // A COG's: the box of its image in its CRS, and the colors of its one sample
        if let Some(extent) = self.extent().and_then(|e| <[f64; 4]>::try_from(e.as_slice()).ok()) {
            let ramp = self.colors();
            let values: Option<Vec<f64>> = crate::js::get(&ramp, "values")
                .dyn_into::<js_sys::Float64Array>()
                .ok()
                .map(|values| values.to_vec());
            let colors = values.map(|values| {
                let css = js_sys::Array::from(&crate::js::get(&ramp, "css"));
                let css: Vec<String> = css.iter().map(|c| c.as_string().unwrap_or_default()).collect();

                let rgba = ramp_of(values.iter().copied().zip(css.iter().map(String::as_str)));

                isard_layers::xyz::cog::Colors::over(&values, rgba)
            });

            return Some(std::rc::Rc::new(Grid::of_cog(matrices, extent, crs, colors)));
        }

        Some(std::rc::Rc::new(Grid::new(matrices, bounds, crs)))
    }
}

impl RasterHost for Browser {
    type Image = PageImage;
    type Encoded = web_sys::Blob;
    type Abort = PageAbort;
    type TileLoader = PageTiles;
    type SourceGrid = PageGrid;
    type Decoders = Option<JsValue>;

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
        request: &TileRequest<'_>,
        blank: &[(u32, u64)],
    ) -> Result<web_sys::Blob, FetchFailure> {
        // A tile of a file the page reads (`setArchiveReader`): a PMTiles or MBTiles archive, a GeoPackage's tile table,
        // a NITF file's image
        let blob = if ArchivedTile::of_url(request.url).is_some() || NitfTile::of_url(request.url).is_some() {
            let bytes = archived(request, &JsValue::UNDEFINED).await?;

            web_sys::Blob::new_with_u8_array_sequence(&js_sys::Array::of1(&bytes))
                .map_err(|_| FetchFailure::Transient)?
        } else {
            body(&fetched(request).await?)
                .await
                .map_err(|_| FetchFailure::Transient)?
        };

        if may_be_blank(blob.size() as usize, blank) {
            let buffer = JsFuture::from(blob.array_buffer())
                .await
                .map_err(|_| FetchFailure::Transient)?;

            if is_blank(&js_sys::Uint8Array::new(&buffer).to_vec(), blank) {
                return Err(FetchFailure::Missing);
            }
        }

        Ok(blob)
    }

    async fn decode_image(
        blob: web_sys::Blob,
        size: u32,
        edges: Option<&Option<JsValue>>,
        abort: &PageAbort,
    ) -> Result<(PageImage, Option<Vec<u8>>), FetchFailure> {
        // The decoding workers only when the edges are read: their signal asked for then only
        let workers = edges.and_then(Option::as_ref);
        let images = Images::new(workers, workers.map(|_| abort.signal()));
        let size = if workers.is_some() {
            DecodeSize::SquareWithEdges(size)
        } else {
            DecodeSize::Square(size)
        };
        let Decoded { image, edges } = images.decode(blob, size).await.map_err(|_| FetchFailure::Transient)?;

        Ok((PageImage(image), edges))
    }

    async fn decode_sized(
        blob: web_sys::Blob,
        (width, height): (u32, u32),
        _abort: &PageAbort,
    ) -> Result<PageImage, FetchFailure> {
        let Decoded { image, .. } = Images::new(None, None)
            .decode(blob, DecodeSize::Sized(width, height))
            .await
            .map_err(|_| FetchFailure::Transient)?;

        Ok(PageImage(image))
    }

    async fn decode_pixels(
        blob: web_sys::Blob,
        side: u32,
        decoders: &Option<JsValue>,
        abort: &PageAbort,
    ) -> Result<Vec<u8>, FetchFailure> {
        let images = Images::new(decoders.as_ref(), decoders.as_ref().map(|_| abort.signal()));

        images
            .decode_pixels(blob, side)
            .await
            .map_err(|_| FetchFailure::Transient)
    }

    async fn fetch_bytes(request: &TileRequest<'_>) -> Result<Vec<u8>, FetchFailure> {
        let response = fetched(request).await?;
        let buffer = JsFuture::from(response.array_buffer().map_err(|_| FetchFailure::Transient)?)
            .await
            .map_err(|_| FetchFailure::Transient)?;

        Ok(js_sys::Uint8Array::new(&buffer).to_vec())
    }

    async fn cog_image(
        request: &TileRequest<'_>,
        colors: Option<&isard_layers::xyz::cog::Colors>,
    ) -> Result<PageImage, FetchFailure> {
        let field = |object: &js_sys::Object, name: &str, value: JsValue| {
            js_sys::Reflect::set(object, &JsValue::from_str(name), &value).map_err(|_| FetchFailure::Transient)
        };
        let what = js_sys::Object::new();

        if let Some(colors) = colors {
            field(&what, "rgba", js_sys::Uint8Array::from(&colors.rgba[..]).into())?;
            field(&what, "min", colors.min.into())?;
            field(&what, "max", colors.max.into())?;
        }

        archived(request, &what)
            .await?
            .dyn_into()
            .map(PageImage)
            .map_err(|_| FetchFailure::Transient)
    }

    async fn cog_values(request: &TileRequest<'_>) -> Result<(Vec<f32>, (u32, u32)), FetchFailure> {
        let tile = archived(request, &JsValue::from_str("values")).await?;
        let field =
            |name: &str| js_sys::Reflect::get(&tile, &JsValue::from_str(name)).map_err(|_| FetchFailure::Transient);
        let values: js_sys::Float32Array = field("values")?.dyn_into().map_err(|_| FetchFailure::Transient)?;
        let side = |name: &str| field(name).map(|v| v.as_f64().unwrap_or(0.0) as u32);

        Ok((values.to_vec(), (side("width")?, side("height")?)))
    }
}

thread_local! {
    /// What reads a tile of a file on the page (`set_archive_reader`)
    static ARCHIVE_READER: RefCell<Option<js_sys::Function>> = const { RefCell::new(None) };
}

/// `reader(url, priority, signal, cog)`: the tile of a file at `url`, a promise: the bytes of a tile of an archive
/// (`pmtiles://<file>/{z}/{x}/{y}`, `mbtiles://…`, `gpkg://…`) as a `Uint8Array`; a COG's tile (`cog://…`) as an
/// `ImageBitmap` of its pixels (`cog`: the colors of its one sample, `{ rgba, min, max }` or `{}`) or as its values
/// (`cog`: `'values'`; `{ values: Float32Array, width, height }`); undefined where the file has none. The page's
/// archives module, loaded apart with the first file (`cartography/archives.ts`), so that the engine's own module never
/// holds the readers, a COG's tiles decoded in the page's workers; natively the engine reads the files itself
/// (`isard_layers::xyz::archive`, `xyz::cog`)
pub fn set_archive_reader(reader: Option<js_sys::Function>) {
    ARCHIVE_READER.with(|r| *r.borrow_mut() = reader);
}

/// A tile of a file, read by the page (`set_archive_reader`); none there, or no reader, is no tile. The
/// requests of the file have timeouts of their own (`isard_layers::xyz::archive`): the tile's answer timeout is theirs
async fn archived(request: &TileRequest<'_>, cog: &JsValue) -> Result<JsValue, FetchFailure> {
    let reader = ARCHIVE_READER
        .with(|r| r.borrow().clone())
        .ok_or(FetchFailure::Missing)?;

    request.responded.set(true);

    let priority = JsValue::from_str(if request.urgent { "high" } else { "low" });
    let read = reader
        .call4(
            &JsValue::NULL,
            &JsValue::from_str(request.url),
            &priority,
            &request.abort.signal(),
            cog,
        )
        .and_then(JsCast::dyn_into::<js_sys::Promise>)
        .map_err(|_| FetchFailure::Transient)?;
    let tile = JsFuture::from(read).await.map_err(|thrown| failure(&thrown))?;

    if tile.is_undefined() {
        return Err(FetchFailure::Missing);
    }

    Ok(tile)
}

impl DecodedImage for PageImage {
    fn size(&self) -> (u32, u32) {
        (self.0.width(), self.0.height())
    }

    fn close(&self) {
        self.0.close();
    }

    fn source(&self) -> isard_rhi::memory::ImageSource<'_> {
        isard_rhi::memory::ImageSource::Bitmap(&self.0)
    }
}

impl Aborts for PageAbort {
    fn start() -> Option<Self> {
        web_sys::AbortController::new().ok().map(Self)
    }

    fn abort(&self) {
        self.0.abort();
    }

    fn aborted(&self) -> bool {
        self.0.signal().aborted()
    }
}

/// A page's raster tiles: `(z, x, y, signal) => Promise<ImageBitmap | Float32Array | null>`
impl DrawsTiles<PageImage, PageAbort> for PageTiles {
    async fn image(&self, tile: TileId, size: u32, abort: &PageAbort) -> Result<PageImage, FetchFailure> {
        let value = answer(self.call(tile, abort)).await?;

        sized(value.dyn_into().map_err(|_| FetchFailure::Transient)?, size)
            .await
            .map(PageImage)
    }

    async fn heights(&self, tile: TileId, abort: &PageAbort) -> Result<Vec<f32>, FetchFailure> {
        let value = answer(self.call(tile, abort)).await?;
        let grid: js_sys::Float32Array = value.dyn_into().map_err(|_| FetchFailure::Transient)?;

        if grid.length() as usize != SIDE * SIDE {
            let given = grid.length();

            return Err(FetchFailure::Final(
                format!("a loader's {given} altitudes, where a tile has {}", SIDE * SIDE).into(),
            ));
        }

        Ok(grid.to_vec())
    }
}

impl PageTiles {
    /// The page's loader called for a tile
    fn call(&self, tile: TileId, abort: &PageAbort) -> Result<JsValue, JsValue> {
        let loader: &js_sys::Function = self.unchecked_ref();

        loader.call4(
            &JsValue::NULL,
            &tile.z.into(),
            &tile.x.into(),
            &tile.y.into(),
            abort.signal().as_ref(),
        )
    }
}

/// What a page's loader gives (`called`: a promise or a value): missing when null or undefined
async fn answer(called: Result<JsValue, JsValue>) -> Result<JsValue, FetchFailure> {
    let promise = called.map_err(|_| FetchFailure::Transient)?;
    let value = JsFuture::from(js_sys::Promise::resolve(&promise))
        .await
        .map_err(|_| FetchFailure::Transient)?;

    if value.is_null() || value.is_undefined() {
        return Err(FetchFailure::Missing);
    }

    Ok(value)
}

/// An image of a page's loader at `size` × `size`: another size is resized (uploaded as it is, it would fail and
/// leave the slot's old pixels)
async fn sized(bitmap: web_sys::ImageBitmap, size: u32) -> Result<web_sys::ImageBitmap, FetchFailure> {
    if bitmap.width() == size && bitmap.height() == size {
        return Ok(bitmap);
    }

    let resized = resize(&bitmap, size).await;

    bitmap.close();

    resized.map_err(|_| FetchFailure::Transient)
}

/// An image at the pool's size, decoded again off the main thread
async fn resize(bitmap: &web_sys::ImageBitmap, size: u32) -> Result<web_sys::ImageBitmap, JsValue> {
    let window = web_sys::window().ok_or("no window")?;
    let options = bitmap_options(Some((size, size)));
    let promise = window.create_image_bitmap_with_image_bitmap_and_image_bitmap_options(bitmap, &options)?;

    JsFuture::from(promise).await?.dyn_into()
}

/// The response of a tile's request, its status sorted (`isard_layers::xyz::host::status`); `responded` set once its server answered
async fn fetched(request: &TileRequest<'_>) -> Result<web_sys::Response, FetchFailure> {
    // Refused (`setAllowedOrigins`): never asked again
    if !allowed_url(request.url) {
        return Err(FetchFailure::Missing);
    }

    let response = fetch_response(request).await.map_err(|_| FetchFailure::Transient)?;

    request.responded.set(true);
    status(request.url, response.status())?;

    Ok(response)
}

async fn fetch_response(request: &TileRequest<'_>) -> Result<web_sys::Response, JsValue> {
    let window = web_sys::window().ok_or("no window")?;
    let init = web_sys::RequestInit::new();

    init.set_signal(Some(&request.abort.signal()));
    // The tiles at the screen center first; always explicit (see `fetch_priority`)
    fetch_priority(&init, if request.urgent { Priority::High } else { Priority::Low });
    if let Some(headers) = rules::headers(request.url)? {
        init.set_headers(&headers);
    }
    // The Géoplateforme sends its error answers with a 21-day cache lifetime: a retry served from the cache would
    // read the same error for weeks; reloading also replaces the cached error
    if request.reload {
        init.set_cache(web_sys::RequestCache::Reload);
    }

    JsFuture::from(window.fetch_with_str_and_init(request.url, &init))
        .await?
        .dyn_into()
}

/// The body of a response
async fn body(response: &web_sys::Response) -> Result<web_sys::Blob, JsValue> {
    JsFuture::from(response.blob()?).await?.dyn_into()
}
