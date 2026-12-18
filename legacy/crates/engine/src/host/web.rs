//! The browser as the engine's host: `performance.now()`, the page's timers and microtasks, its console, `fetch` with
//! the page's rules (`setRequestHeaders`, `setAllowedOrigins`: `isard_system::web::rules`), images decoded by
//! `createImageBitmap` off the main thread (`isard_system::web::images`), the page's loaders (functions returning
//! promises)

use super::{Aborts, DecodedImage, Drawn, DrawsTiles, Fetch, GivesGrid, Host, Mosaic, TileRequest};
use isard_layers::relief::SIDE;
use isard_layers::xyz::archive::ArchivedTile;
use isard_map::camera::tiles::TileId;
use isard_system::web::images::{Images, bitmap_options};
use isard_system::web::rules::{self, allowed_url, fetch_priority};
use isard_system::{DecodeSize, Decoded, ImageDecode, Priority};
use std::cell::RefCell;
use wasm_bindgen::JsCast;
use wasm_bindgen::prelude::*;
use wasm_bindgen_futures::JsFuture;

/// The browser
pub struct Browser;

#[wasm_bindgen]
extern "C" {
    /// A page's raster tiles, or a relief's altitudes (256 × 256 floats); null: no tile there
    #[wasm_bindgen(
        typescript_type = "((z: number, x: number, y: number, signal: AbortSignal) => Promise<ImageBitmap | { image: ImageBitmap; mesh: Float32Array } | Float32Array | null>)"
    )]
    #[derive(Clone, PartialEq)]
    pub type PageTiles;

    /// A raster's grid as the page gives it (`cartography/raster.ts`, `engineGrid`): its matrices' identifiers
    /// (what replaces `{z}`) and `GRID_NUMBERS` numbers each, its bounds (west, south, east, north), or the levels of
    /// tiles in longitudes and latitudes; its CRS's conversions of a batch of points in place, the page's geodesy
    /// module's
    #[wasm_bindgen(
        typescript_type = "{ ids: string[]; numbers: Float64Array; bounds?: Float64Array; equirectangular?: [min: number, max: number]; corners?: Float64Array; forward?(points: Float64Array): void; inverse?(points: Float64Array): void }"
    )]
    pub type PageGrid;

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

impl GivesGrid for PageGrid {
    fn grid(self) -> Option<std::rc::Rc<crate::raster::Grid>> {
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

        Some(std::rc::Rc::new(crate::raster::Grid::new(matrices, bounds, crs)))
    }
}

impl Host for Browser {
    type Image = web_sys::ImageBitmap;
    type Encoded = web_sys::Blob;
    type Abort = web_sys::AbortController;
    type TileLoader = PageTiles;
    type SourceGrid = PageGrid;
    type Decoders = Option<JsValue>;

    fn now() -> f64 {
        PERFORMANCE.with(|p| p.as_ref().map_or_else(js_sys::Date::now, web_sys::Performance::now))
    }

    fn sleep(ms: f64) -> impl Future<Output = ()> + 'static {
        let promise = js_sys::Promise::new(&mut |resolve, _| {
            if let Some(window) = web_sys::window() {
                let _ = window.set_timeout_with_callback_and_timeout_and_arguments_0(&resolve, ms as i32);
            }
        });

        async move {
            let _ = JsFuture::from(promise).await;
        }
    }

    fn spawn(task: impl Future<Output = ()> + 'static) {
        wasm_bindgen_futures::spawn_local(task);
    }

    fn warn(message: &str) {
        web_sys::console::warn_1(&JsValue::from_str(message));
    }

    fn error(message: &str) {
        web_sys::console::error_1(&JsValue::from_str(message));
    }

    async fn fetch_encoded_image(request: &TileRequest<'_>, blank: &[(u32, u64)]) -> Result<web_sys::Blob, Fetch> {
        // A tile of a file the page reads (`setArchiveReader`): a PMTiles or MBTiles archive, a GeoPackage's tile table,
        // a NITF file's image
        let read_by_the_page = ["gpkg://", "nitf://"]
            .iter()
            .any(|scheme| request.url.starts_with(scheme));
        let blob = if ArchivedTile::of_url(request.url).is_some() || read_by_the_page {
            archived(request).await?
        } else {
            body(&fetched(request).await?).await.map_err(|_| Fetch::Transient)?
        };

        if super::may_be_blank(blob.size() as usize, blank) {
            let buffer = JsFuture::from(blob.array_buffer())
                .await
                .map_err(|_| Fetch::Transient)?;

            if super::is_blank(&js_sys::Uint8Array::new(&buffer).to_vec(), blank) {
                return Err(Fetch::Missing);
            }
        }

        Ok(blob)
    }

    async fn decode_image(
        blob: web_sys::Blob,
        size: u32,
        edges: Option<&Option<JsValue>>,
        abort: &web_sys::AbortController,
    ) -> Result<(web_sys::ImageBitmap, Option<Vec<u8>>), Fetch> {
        // The decoding workers only when the edges are read: their signal asked for then only
        let workers = edges.and_then(Option::as_ref);
        let images = Images::new(workers, workers.map(|_| abort.signal()));
        let size = if workers.is_some() {
            DecodeSize::SquareWithEdges(size)
        } else {
            DecodeSize::Square(size)
        };
        let Decoded { image, edges } = images.decode(blob, size).await.map_err(|_| Fetch::Transient)?;

        Ok((image, edges))
    }

    async fn decode_sized(
        blob: web_sys::Blob,
        (width, height): (u32, u32),
        _abort: &web_sys::AbortController,
    ) -> Result<web_sys::ImageBitmap, Fetch> {
        let Decoded { image, .. } = Images::new(None, None)
            .decode(blob, DecodeSize::Sized(width, height))
            .await
            .map_err(|_| Fetch::Transient)?;

        Ok(image)
    }

    async fn decode_pixels(
        blob: web_sys::Blob,
        side: u32,
        decoders: &Option<JsValue>,
        abort: &web_sys::AbortController,
    ) -> Result<Vec<u8>, Fetch> {
        let images = Images::new(decoders.as_ref(), decoders.as_ref().map(|_| abort.signal()));

        images.decode_pixels(blob, side).await.map_err(|_| Fetch::Transient)
    }

    async fn fetch_bytes(request: &TileRequest<'_>) -> Result<Vec<u8>, Fetch> {
        let response = fetched(request).await?;
        let buffer = JsFuture::from(response.array_buffer().map_err(|_| Fetch::Transient)?)
            .await
            .map_err(|_| Fetch::Transient)?;

        Ok(js_sys::Uint8Array::new(&buffer).to_vec())
    }
}

thread_local! {
    /// The page's high-resolution clock, looked up once
    static PERFORMANCE: Option<web_sys::Performance> = web_sys::window().and_then(|w| w.performance());
    /// What reads a tile of a file on the page (`set_archive_reader`)
    static ARCHIVE_READER: RefCell<Option<js_sys::Function>> = const { RefCell::new(None) };
}

/// `reader(url, priority, signal)`: the bytes of the tile of a file at `url` (`pmtiles://<file>/{z}/{x}/{y}`,
/// `mbtiles://…`), a promise of a `Uint8Array`, undefined where the file has none. The page's archives module, loaded
/// apart with the first file (`cartography/archives.ts`), so that the engine's own module never holds the readers;
/// natively the engine reads the files itself (`isard_layers::xyz::archive`)
pub fn set_archive_reader(reader: Option<js_sys::Function>) {
    ARCHIVE_READER.with(|r| *r.borrow_mut() = reader);
}

/// The bytes of a tile of a file, read by the page (`set_archive_reader`); none there, or no reader, is no tile. A file
/// that could not be read is an error, retried as a network's
async fn archived(request: &TileRequest<'_>) -> Result<web_sys::Blob, Fetch> {
    let reader = ARCHIVE_READER.with(|r| r.borrow().clone()).ok_or(Fetch::Missing)?;
    let priority = JsValue::from_str(if request.urgent { "high" } else { "low" });
    let read = reader
        .call3(
            &JsValue::NULL,
            &JsValue::from_str(request.url),
            &priority,
            &request.abort.signal(),
        )
        .and_then(JsCast::dyn_into::<js_sys::Promise>)
        .map_err(|_| Fetch::Transient)?;
    let bytes = JsFuture::from(read).await.map_err(|_| Fetch::Transient)?;

    request.responded.set(true);
    if bytes.is_undefined() {
        return Err(Fetch::Missing);
    }

    web_sys::Blob::new_with_u8_array_sequence(&js_sys::Array::of1(&bytes)).map_err(|_| Fetch::Transient)
}

impl DecodedImage for web_sys::ImageBitmap {
    fn size(&self) -> (u32, u32) {
        (self.width(), self.height())
    }

    fn close(&self) {
        web_sys::ImageBitmap::close(self);
    }

    fn source(&self) -> isard_rhi::memory::ImageSource<'_> {
        isard_rhi::memory::ImageSource::Bitmap(self)
    }
}

impl Aborts for web_sys::AbortController {
    fn start() -> Option<Self> {
        web_sys::AbortController::new().ok()
    }

    fn abort(&self) {
        web_sys::AbortController::abort(self);
    }

    fn aborted(&self) -> bool {
        self.signal().aborted()
    }
}

/// A page's raster tiles: `(z, x, y, signal) => Promise<ImageBitmap | Mosaic | Float32Array | null>` (a `Mosaic`:
/// `{ image, mesh }`, a tile of another grid)
impl DrawsTiles<web_sys::ImageBitmap, web_sys::AbortController> for PageTiles {
    async fn image(
        &self,
        tile: TileId,
        size: u32,
        abort: &web_sys::AbortController,
    ) -> Result<Drawn<web_sys::ImageBitmap>, Fetch> {
        let value = answer(self.call(tile, abort)).await?;

        match value.dyn_into::<web_sys::ImageBitmap>() {
            Ok(bitmap) => sized(bitmap, size).await.map(Drawn::Image),
            Err(value) => mosaic(&value).map(Drawn::Mosaic),
        }
    }

    async fn heights(&self, tile: TileId, abort: &web_sys::AbortController) -> Result<Vec<f32>, Fetch> {
        let value = answer(self.call(tile, abort)).await?;
        let grid: js_sys::Float32Array = value.dyn_into().map_err(|_| Fetch::Transient)?;

        if grid.length() as usize != SIDE * SIDE {
            return Err(Fetch::Transient);
        }

        Ok(grid.to_vec())
    }
}

/// A page's mosaic of another grid's images, `{ image: ImageBitmap, mesh: Float32Array }`
fn mosaic(value: &JsValue) -> Result<Mosaic<web_sys::ImageBitmap>, Fetch> {
    let field = |name: &str| js_sys::Reflect::get(value, &JsValue::from_str(name)).map_err(|_| Fetch::Transient);
    let image = field("image")?.dyn_into().map_err(|_| Fetch::Transient)?;
    let mesh: js_sys::Float32Array = field("mesh")?.dyn_into().map_err(|_| Fetch::Transient)?;

    Ok(Mosaic::whole(image, mesh.to_vec()))
}

impl PageTiles {
    /// The page's loader called for a tile
    fn call(&self, tile: TileId, abort: &web_sys::AbortController) -> Result<JsValue, JsValue> {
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
async fn answer(called: Result<JsValue, JsValue>) -> Result<JsValue, Fetch> {
    let promise = called.map_err(|_| Fetch::Transient)?;
    let value = JsFuture::from(js_sys::Promise::resolve(&promise))
        .await
        .map_err(|_| Fetch::Transient)?;

    if value.is_null() || value.is_undefined() {
        return Err(Fetch::Missing);
    }

    Ok(value)
}

/// An image of a page's loader at `size` × `size`: another size is resized (uploaded as it is, it would fail and
/// leave the slot's old pixels)
async fn sized(bitmap: web_sys::ImageBitmap, size: u32) -> Result<web_sys::ImageBitmap, Fetch> {
    if bitmap.width() == size && bitmap.height() == size {
        return Ok(bitmap);
    }

    let resized = resize(&bitmap, size).await;

    bitmap.close();

    resized.map_err(|_| Fetch::Transient)
}

/// An image at the pool's size, decoded again off the main thread
async fn resize(bitmap: &web_sys::ImageBitmap, size: u32) -> Result<web_sys::ImageBitmap, JsValue> {
    let window = web_sys::window().ok_or("no window")?;
    let options = bitmap_options(Some((size, size)));
    let promise = window.create_image_bitmap_with_image_bitmap_and_image_bitmap_options(bitmap, &options)?;

    JsFuture::from(promise).await?.dyn_into()
}

/// The response of a tile's request, its status sorted (`super::status`); `responded` set once its server answered
async fn fetched(request: &TileRequest<'_>) -> Result<web_sys::Response, Fetch> {
    // Refused (`setAllowedOrigins`): never asked again
    if !allowed_url(request.url) {
        return Err(Fetch::Missing);
    }

    let response = fetch_response(request).await.map_err(|_| Fetch::Transient)?;

    request.responded.set(true);
    super::status(response.status())?;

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

/// The error of a request refused (`setAllowedOrigins`): final, never asked again
pub const REFUSED: &str = "isard: outside the allowed origins";

/// Whether a failure is a refusal: the engine's (`REFUSED`), or a worker's (the page's `refusedError`, as its text)
#[must_use]
pub fn is_refused(error: &str) -> bool {
    error.contains("outside the allowed origins")
}

/// A Fetch Priority by the name the page's loaders and the 3D Tiles' loading give it (`"high"`, `"low"`)
#[must_use]
pub fn priority(name: &str) -> Priority {
    match name {
        "high" => Priority::High,
        "low" => Priority::Low,
        _ => Priority::Auto,
    }
}
