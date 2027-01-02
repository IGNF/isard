//! Raster tiles (WMTS / XYZ in Web Mercator, 256 px tiles): `RasterLayer` loads the tiles of one layer, the ground
//! draws the layers shown together from one composed page a tile (`isard_graphic_engine::renderer::ground_pages`).
//!
//! A tile's road, read here in order:
//!
//! 1. `stream`, each frame: the tiles wanted are chosen by their tree (`super::tiles::RasterTiles`, on
//!    `isard_graphic_engine::streaming`), with the requests to make, cancel and give up; `ask` passes them on.
//! 2. `request` starts a tile's download, a task of its own.
//! 3. `download` makes its attempts, with the pauses between them and the time each is given.
//! 4. `attempt` is one of them: an image fetched and decoded by the host (`super::host::RasterHost`; the browser's
//!    `createImageBitmap`, off the main thread), a tile drawn by the application's loader, the source images of a tile of
//!    another grid, or the altitudes of a relief (`AltitudeSource`, `crate::relief::layer::Relief`).
//! 5. `take_arrivals`, at the next frame: the answer is queued, or its failure told to the tree.
//! 6. `upload_queued` and `upload` copy the tiles into their slot of the pool, a few per frame within the frame's upload
//!    time, so a burst of arrivals never stalls a frame.
//!
//! A source in another grid than Web Mercator (`Grid`: a tile matrix set in Lambert-93, a COG, a NITF image) keeps the
//! same tiles: each is planned as it is asked (`super::reprojection`), its source tiles are downloaded into a mosaic
//! (`super::source_images`), and the GPU draws the tile into its slot from it
//! (`isard_graphic_engine::renderer::pages::slots`).
//!
//! A relief's altitudes go into an `R32Float` pool: the vertex shader lifts the grid of every tile by the heights read in
//! it, three levels coarser than the imagery, and a skirt under the tile edges hides the cracks between levels.
//!
//! Beside the road: the layer's masks (`super::mask`), its polar caps (`super::caps`), a server's answers for no data
//! (`super::blank`). `super::download` is another download: a tile's bytes, for the layers that decode them themselves
//! (vector tiles).

use super::blank::Blank;
use super::download::{ATTEMPTS, RETRY_PAUSE};
use super::file_grid::FileGrid;
use super::grid::Grid;
use super::host::{
    Aborts, AltitudeSource, DecodedImage, DrawsTiles, FetchFailure, ImagesOnly, Pixels, RasterHost, TileRequest,
    timed_out,
};
use super::mask::{Cover, DataMask, Mask};
use super::reprojection::Plan;
use super::tiles::{Kind, RasterTiles};
use crate::tile_template::tile_url;
use futures_util::future::{Either, select};
use isard_graphic_engine::renderer::frame::LayerFrame;
use isard_graphic_engine::renderer::graph::Layering;
use isard_graphic_engine::renderer::ground::{Clock, GroundSource, Look};
use isard_graphic_engine::renderer::ground_pages::{MaskPages, PageMask};
use isard_graphic_engine::renderer::pages::slots::Job;
use isard_graphic_engine::renderer::pages::{Pool, Sample};
use isard_map::camera::View;
use isard_map::camera::tiles::TileId;
use isard_map::ground::kept::KeptAltitudes;
use isard_map::ground::pyramid::TILE;
use isard_map::map::failures::{Failures, LayerFailures};
use isard_map::map::layer::{FrameScene, Layer};
use isard_map::map::update::FrameLoading;
use isard_rhi::memory::Gpu;
use std::cell::{Cell, RefCell};
use std::collections::{HashMap, VecDeque};
use std::pin::pin;
use std::rc::Rc;

/// Finest level a raster source accepts: the ground's, whose tiles these are drawn on
pub const MAX_Z: u8 = isard_map::ground::pyramid::MAX_LEVEL;
/// Texture slots per layer (256 KB each): 256 slots = 64 MB of GPU memory
const SLOTS: usize = isard_graphic_engine::renderer::pages::MAX_SLOTS;
/// GPU memory of the pool of a layer with larger tiles (bytes): its slot count follows, from 96 to `SLOTS`
const POOL_BYTES: usize = 96 << 20;

/// Pauses before the retries of a tile after a transient error (milliseconds; the last attempt has none): those of
/// `super::download`, `RETRY_PAUSE` then twice that, `ATTEMPTS` attempts
const RETRY_PAUSES_MS: [f64; ATTEMPTS as usize] = [
    RETRY_PAUSE.as_millis() as f64,
    2.0 * RETRY_PAUSE.as_millis() as f64,
    0.0,
];

/// What a raster source loads and how it is shown, from the page (`addRaster` and the other raster layers); `A`: where
/// its tiles' altitudes come from, for one of altitudes (the relief)
pub struct RasterOptions<H: RasterHost, A: AltitudeSource<H> = ImagesOnly> {
    /// Template: `{z}`, `{x}`, `{y}` (WMTS, XYZ) or `{bbox}` (WMS `GetMap` in EPSG:3857, `ArcGIS` `exportImage`: west,
    /// south, east, north in Mercator metres of the body)
    pub url: String,
    /// Shallowest zoom of its tiles
    pub min_z: u8,
    /// Deepest zoom of its tiles (at most `MAX_Z`): a deeper view shows these stretched
    pub max_z: u8,
    /// Composited on the ground; false: its tiles load as the ground's would, for the 3D layers it is draped on only
    pub ground: bool,
    /// Altitudes rather than images: the relief, its tiles read by its source (`url` then only names it)
    pub relief: Option<A>,
    /// The body the tiles cover: its size for `{bbox}`
    pub body: isard_geodesy::body::Body,
    /// Side of the textures of the tiles, pixels (256; more for tiles drawn by the page, sharper)
    pub size: i32,
    /// Draws the tiles instead of fetching `url` (`host::DrawsTiles`): the page's `(z, x, y, signal) =>
    /// Promise<ImageBitmap | null>`, or `Promise<Float32Array | null>` of 256 × 256 altitudes for the relief (null: no
    /// tile here; a rejection: an error worth a retry)
    pub loader: Option<H::TileLoader>,
    /// Its tiles in another grid than Web Mercator: each Web Mercator tile planned from the grid's source tiles at
    /// `url` (`grid_tile_url`'s template), fetched and drawn by the GPU; None: Web Mercator tiles
    pub grid: Option<Rc<Grid<H>>>,
    /// Its tiles a Cloud-Optimized `GeoTIFF`'s, `url` the file's: its grid read with its first tile, each Web Mercator
    /// tile then planned and drawn as another grid's
    pub cog: Option<Rc<FileGrid<H>>>,
    /// The server's blank tiles (a 200 for a place without data: white images past an orthophoto's border), each
    /// its byte length and the FNV-1a 64 of its bytes: such an answer counts as no tile, its ancestor standing in. The
    /// Géoplateforme's are known (`blank`)
    pub blank: Rc<[(u32, u64)]>,
}

impl<H: RasterHost, A: AltitudeSource<H>> RasterOptions<H, A> {
    /// Slots of the pool of this source
    pub(crate) fn slots(&self) -> usize {
        if self.size <= TILE {
            return SLOTS;
        }

        (POOL_BYTES / (self.size as usize * self.size as usize * 4)).clamp(96, SLOTS)
    }
}

/// The answers arrived: each its node, its request's number, its tile
type Inbox<H> = Rc<RefCell<Vec<(u32, u64, TileId, Result<Pixels<H>, FetchFailure>)>>>;

/// Counters of a raster layer, for diagnostics
#[derive(Default, Clone, Copy)]
pub struct RasterStats {
    /// Tiles the ground draws it over (stand-ins included)
    pub drawn: usize,
    /// Tiles in the pool
    pub loaded: usize,
    /// Requests in flight
    pub in_flight: usize,
    /// Arrived, waiting for their upload
    pub queued: usize,
    /// Drawn with an ancestor's texture (the tile itself is not loaded yet)
    pub stand_ins: usize,
    /// Waiting before a new attempt after errors
    pub cooling: usize,
    /// Not served (404): covered by an ancestor
    pub missing: usize,
}

/// Columns of the canvas a raster layer shows in when it is not cut by a swipe (device pixels)
pub const UNCLIPPED: [f32; 2] = isard_graphic_engine::renderer::ground_pages::NO_COLUMNS;

/// A raster source: its tiles streamed into a texture-array pool (`RasterTiles`), their requests and uploads; drawn
/// by the ground, or read as the relief (`crate::relief::layer::ReliefLayer`, its `A` the relief's source)
pub struct RasterLayer<H: RasterHost, A: AltitudeSource<H> = ImagesOnly> {
    /// What it loads (zoom range clamped by `new`)
    pub options: RasterOptions<H, A>,
    /// Its tiles: its tree and pool, the relief's altitudes on the CPU, its look (`super::tiles`)
    pub(super) tiles: RasterTiles,
    /// Requests in flight, by node: each its number (an answer to a request cancelled since, the node asked again,
    /// is told apart from the new request's) and its abort
    requests: HashMap<u32, (u64, H::Abort)>,
    /// Requests made, the number of the last one
    requests_made: u64,
    inbox: Inbox<H>,
    /// Arrived, waiting for their upload
    queue: VecDeque<(u32, TileId, Pixels<H>)>,
    /// Copied into the pool this frame: their images are closed once the frame is submitted (`release`)
    uploaded: Vec<Pixels<H>>,
    /// Asks its host for a frame: a tile arrived, a deferred request due, tiles still fading in
    redraw: Rc<dyn Fn()>,
    /// When a frame is asked for (ms, `host::now`'s clock), `f64::INFINITY` when none: a request due, a retry
    wake: Rc<Cell<f64>>,
    /// The flight destination kept loaded (its generation, 0: none), and the tiles kept round a viewshed's observers
    destination: u64,
    around: Vec<TileId>,
    /// Where it shows (`set_mask`): within polygons, or outside them
    pub(super) mask: Option<Mask>,
    /// The mask of data it is cut by in the ground's pages (`set_data_mask`), and the tiles the other layer held as
    /// the frame began (`set_mask_pages`)
    pub(super) data_mask: Option<DataMask>,
    pub(super) mask_pages: Option<MaskPages>,
    /// Its polar caps (`super::caps::Caps`), drawn besides its tiles; None for a layer that reaches no pole or whose
    /// engine draws none
    pub caps: Option<super::caps::Caps<H>>,
    /// Its server's blank tiles, the page's and those known of its URL (`Blank::of`)
    blank: Rc<Blank>,
    /// Where its failures are told, with its id on the map (`tell_failures`); none: the console
    failures: LayerFailures,
    /// What its page reads for it (`set_decoders`): the edges of a source padded with white, the tiles of files
    pub(super) decoders: Rc<H::Decoders>,
}

impl<H: RasterHost, A: AltitudeSource<H>> RasterLayer<H, A> {
    /// The GPU memory of its pool (bytes), held from its creation
    #[must_use]
    pub fn pool_bytes(&self) -> usize {
        let side = self.options.size.max(1) as usize;

        // Four bytes a texel: RGBA8 or R32Float
        side * side * self.options.slots() * 4
    }

    /// Makes the pool (an empty texture array of `slots` tiles) and its tree, shown as `look` says; nothing is
    /// requested before the first frame. `redraw` asks its host for a frame whenever it has something new to show
    pub fn new(memory: &dyn Gpu, mut options: RasterOptions<H, A>, look: Look, redraw: Rc<dyn Fn()>) -> Self {
        options.max_z = options.max_z.min(MAX_Z);
        options.min_z = options.min_z.min(options.max_z);

        // The slots' number within the GPU's arrays (`RasterOptions::slots`)
        let kind = Kind {
            zooms: (options.min_z, options.max_z),
            slots: options.slots(),
            side: options.size.max(1) as u32,
            elevation: options.relief.is_some(),
        };
        let tiles = RasterTiles::new(memory, kind, look)
            .unwrap_or_else(|e| unreachable!("a pool within the GPU's arrays: {e}"));

        Self {
            blank: Rc::new(Blank::of(&options.url, &options.blank)),
            failures: LayerFailures::default(),
            decoders: Rc::default(),
            options,
            tiles,
            requests: HashMap::new(),
            requests_made: 0,
            inbox: Rc::default(),
            queue: VecDeque::new(),
            uploaded: Vec::new(),
            redraw,
            wake: Rc::new(Cell::new(f64::INFINITY)),
            destination: 0,
            around: Vec::new(),
            mask: None,
            data_mask: None,
            mask_pages: None,
            caps: None,
        }
    }

    /// How it shows: its opacity, saturation, the canvas's columns it shows in (`UNCLIPPED`, or one side of a swipe)
    pub fn look_mut(&mut self) -> &mut Look {
        &mut self.tiles.look
    }

    /// Changes whenever the pool content changes (a tile entered it, maybe in the slot of an evicted one)
    pub fn generation(&self) -> u64 {
        self.tiles.generation()
    }

    /// Tiles the last frame's view wanted, by priority (the nearest to the eye first)
    pub fn wanted(&self) -> impl Iterator<Item = TileId> + '_ {
        self.tiles.wanted()
    }

    /// Its failures are told to `failures`, under its id on the map (0: the relief)
    pub fn tell_failures(&mut self, id: u32, failures: Failures) {
        self.failures = LayerFailures::new(failures, id);
    }

    /// What reads its images' edges off the page's main thread: the page's decoding workers in a browser
    /// (`host::RasterHost::Decoders`)
    pub fn set_decoders(&mut self, decoders: H::Decoders) {
        self.decoders = Rc::new(decoders);
    }

    /// Tiles to load and keep off the view too (the relief round a viewshed's observers)
    pub fn set_around(&mut self, tiles: Vec<TileId>) {
        if tiles != self.around {
            self.tiles.keep_tiles(&tiles);
            self.around = tiles;
        }
    }

    /// Chooses the tiles the ground draws: the tree brought to the view, its requests made and cancelled
    fn stream(&mut self, view: &View, loading: &FrameLoading<'_>) {
        let now = loading.now;
        let profile = loading.loading;

        self.tiles.set_max_requests(profile.raster_requests);
        self.keep_destination(loading);
        // In a flight to the destination kept, in the smooth profile, the levels flown through are skipped
        self.tiles
            .fly(profile.skip_levels_in_flight && loading.moving && loading.flight.is_some() && self.around.is_empty());

        // While the camera moves, a tile is asked once wanted a while (foveated loading) in the smooth profile
        let moving = loading.moving && profile.defer_off_center;
        let wake = self.tiles.update(view, loading.relief_tops, (moving, now));

        self.ask(now);
        if let Some(at) = wake {
            self.wake_at(at, now);
        }
    }

    /// The destination of a camera flight kept loaded ahead (its tiles chosen once per destination), unless tiles
    /// round a viewshed's observers are kept
    fn keep_destination(&mut self, loading: &FrameLoading<'_>) {
        if !self.around.is_empty() {
            return;
        }
        let generation = loading.flight.map_or(0, |(generation, _)| generation);

        if generation != self.destination {
            self.destination = generation;
            self.tiles
                .keep_destination(loading.flight.map(|(_, view)| (view, loading.relief_tops)));
        }
    }

    /// Asks for a frame at `at` (ms, `host::now`'s clock), unless one is asked for sooner already
    fn wake_at(&self, at: f64, now: f64) {
        if at >= self.wake.get() {
            return;
        }

        let (wake, redraw) = (self.wake.clone(), self.redraw.clone());

        wake.set(at);
        H::spawn(async move {
            H::sleep((at - now).max(0.0)).await;
            if wake.get().to_bits() == at.to_bits() {
                wake.set(f64::INFINITY);
            }
            redraw();
        });
    }

    /// Makes the requests the tree asks at `now` (ms) and aborts those it cancels
    fn ask(&mut self, now: f64) {
        let (asked, cancelled) = self.tiles.take_requests();

        for node in cancelled {
            if let Some((_, abort)) = self.requests.remove(&node) {
                abort.abort();
            }
        }
        for (load, tile) in asked {
            // Left out by the mask: cleared in its slot, never fetched
            if self.mask.as_ref().is_some_and(|m| m.cover(tile) == Cover::Cleared) {
                self.queue.push_back((load.node, tile, Pixels::Empty));
                continue;
            }
            self.request(load.node, tile, (load.urgent, now));
        }
    }

    /// Starts at `now` (ms) the download of the tile of `node`; `urgent`: with a high fetch priority (else low)
    /// (`download`, below). Its answer waits in the inbox for the next frame (`take_arrivals`)
    fn request(&mut self, node: u32, tile: TileId, (urgent, now): (bool, f64)) {
        let inbox = self.inbox.clone();
        let Some(abort) = H::Abort::start() else {
            // No request can start: a failure, asked again after a pause
            self.tiles.failed(node, now);
            return;
        };

        self.requests_made += 1;

        let number = self.requests_made;
        let size = self.options.size as u32;
        let asked = TileDownload::<H, A> {
            tile,
            url: tile_url(&self.options.url, (tile.z, tile.x, tile.y), &self.options.body),
            loader: self.options.loader.clone(),
            // A tile of another grid: planned now, its source tiles fetched with it
            grid: match (&self.options.grid, &self.options.cog) {
                (Some(grid), _) => grid
                    .plan(&self.options.url, tile, size)
                    .map_or(GridTile::Outside, |plan| GridTile::Planned(plan, Rc::clone(grid))),
                (None, Some(file)) => GridTile::File(Rc::clone(file), self.options.url.clone()),
                (None, None) => GridTile::Mercator,
            },
            relief: self.options.relief.clone(),
            size,
            blank: Rc::clone(&self.blank),
            decoders: Rc::clone(&self.decoders),
            abort: abort.clone(),
            urgent,
        };
        let redraw = self.redraw.clone();

        self.requests.insert(node, (number, abort));
        H::spawn(async move {
            if let Some(pixels) = download(&asked).await {
                inbox.borrow_mut().push((node, number, tile, pixels));
                redraw();
            }
        });
    }
}

/// A raster's tile to download: all its task needs, the layer free to go on meanwhile
struct TileDownload<H: RasterHost, A: AltitudeSource<H>> {
    /// The tile
    tile: TileId,
    /// Its URL (`crate::tile_template::tile_url`), unless the application's loader draws it
    url: String,
    /// The application's loader, drawing it in place of a download
    loader: Option<H::TileLoader>,
    /// A tile of another grid: its plan, or nothing there (`RasterOptions::grid`)
    grid: GridTile<H>,
    /// Altitudes rather than an image: where they come from
    relief: Option<A>,
    /// Side of an image (pixels)
    size: u32,
    /// The source's blank tiles
    blank: Rc<Blank>,
    /// What reads an image's edges off the page's main thread, for a source padded with white (`Blank::reads_edges`)
    decoders: Rc<H::Decoders>,
    /// Its request's abort
    abort: H::Abort,
    /// Asked first: a tile of the screen's center
    urgent: bool,
}

/// A tile in its source's grid (`RasterOptions::grid`)
enum GridTile<H: RasterHost> {
    /// A Web Mercator tile of the source itself
    Mercator,
    /// A tile of another grid, drawn from the source tiles of its plan, through its grid's images
    Planned(Plan, Rc<Grid<H>>),
    /// A tile of a file whose grid is read with its first tile (a COG at this URL)
    File(Rc<FileGrid<H>>, String),
    /// A tile of another grid where the source has nothing
    Outside,
}

/// Downloads a tile: a transient failure (network, server) is tried again after a pause, the other failures are the
/// layer's to ask again, or not. An attempt past its time (`timed_out`) is given up as a failure at once, whatever it
/// still waits for. None when the tile's request was aborted meanwhile: nobody waits for it
async fn download<H: RasterHost, A: AltitudeSource<H>>(
    asked: &TileDownload<H, A>,
) -> Option<Result<Pixels<H>, FetchFailure>> {
    for (retries, pause) in RETRY_PAUSES_MS.iter().enumerate() {
        // Its own times for each attempt. A page's loader answers at once: only its whole time counts
        let responded = Cell::new(asked.loader.is_some());
        let fetching = pin!(attempt(asked, &responded, retries > 0));
        let late = pin!(timed_out::<H>(&responded));
        let Either::Left((fetched, _)) = select(fetching, late).await else {
            // Past its time: the tree asks for it again
            let cancelled = asked.abort.aborted();

            asked.abort.abort();

            return (!cancelled).then_some(Err(FetchFailure::Transient));
        };

        if asked.abort.aborted() {
            if let Ok(pixels) = fetched {
                pixels.close();
            }

            return None;
        }

        match fetched {
            Err(FetchFailure::Transient | FetchFailure::Unread(_)) if retries + 1 < RETRY_PAUSES_MS.len() => {
                H::sleep(*pause).await;
                if asked.abort.aborted() {
                    return None;
                }
            }
            answer => return Some(answer),
        }
    }

    unreachable!("the last attempt's answer is returned")
}

/// One attempt at a tile. `responded` is set once its server answered; `reload`: past the HTTP cache, for a retry (the
/// cache may hold the error)
///
/// # Errors
///
/// No tile there (`FetchFailure::Missing`), a failure worth a retry, a server asking for fewer requests, or a failure
/// for good
async fn attempt<H: RasterHost, A: AltitudeSource<H>>(
    asked: &TileDownload<H, A>,
    responded: &Cell<bool>,
    reload: bool,
) -> Result<Pixels<H>, FetchFailure> {
    let (size, blank) = (asked.size, &asked.blank);
    let request = TileRequest {
        url: &asked.url,
        abort: &asked.abort,
        responded,
        reload,
        urgent: asked.urgent,
        decoders: &*asked.decoders,
    };

    if let Some(relief) = &asked.relief {
        return relief
            .altitudes(asked.tile, &request)
            .await?
            .map(Pixels::Heights)
            .ok_or(FetchFailure::Missing);
    }

    match &asked.grid {
        GridTile::Mercator => {}
        GridTile::Planned(plan, grid) => {
            return grid
                .sources
                .mosaic(plan, &blank.tiles, &request)
                .await
                .map(Pixels::Mosaic);
        }
        GridTile::File(file, url) => {
            // The timeouts are those of the file's requests, as a mosaic's
            responded.set(true);

            let grid = file.grid(url).await?;
            let template = super::cog::template(url);
            let plan = grid.plan(&template, asked.tile, size).ok_or(FetchFailure::Missing)?;

            return grid
                .sources
                .mosaic(&plan, &blank.tiles, &request)
                .await
                .map(Pixels::Mosaic);
        }
        GridTile::Outside => return Err(FetchFailure::Missing),
    }

    if let Some(loader) = &asked.loader {
        return loader.image(asked.tile, size, &asked.abort).await.map(Pixels::Image);
    }

    let z = asked.tile.z;
    let encoded = H::fetch_encoded_image(&request, &blank.tiles).await?;
    let edges = blank.reads_edges(z).then_some(&*asked.decoders);
    let (image, edges) = H::decode_image(encoded, size, edges, &asked.abort).await?;

    // Partly blank (an orthophoto's border crosses it): its ancestor stands in for all of it
    if edges.is_some_and(|edges| blank.padded(z, &edges, size as usize)) {
        image.close();
        return Err(FetchFailure::Missing);
    }

    Ok(Pixels::Image(image))
}

impl<H: RasterHost, A: AltitudeSource<H>> RasterLayer<H, A> {
    /// Takes the tiles that arrived: queued for their upload, or their failure told to the tree; the answers to requests
    /// cancelled since let go (the node may be asked again: its new request stands)
    fn take_arrivals(&mut self, now: f64) {
        let arrived = std::mem::take(&mut *self.inbox.borrow_mut());

        for (node, number, tile, pixels) in arrived {
            if self.requests.get(&node).is_none_or(|&(current, _)| current != number) {
                if let Ok(pixels) = pixels {
                    pixels.close();
                }
                continue;
            }
            self.requests.remove(&node);
            match pixels {
                Ok(pixels) => {
                    self.failures.arrived();
                    self.queue.push_back((node, tile, pixels));
                }
                Err(FetchFailure::Missing) => self.tiles.missing(node),
                Err(FetchFailure::Transient) => {
                    self.say_failure(&format!(
                        "{}: a tile could not be loaded (no answer, or its server's error); asked again",
                        self.options.url
                    ));
                    self.tiles.failed(node, now);
                }
                Err(FetchFailure::Unread(why)) => {
                    self.say_failure(&format!("{why}; asked again"));
                    self.tiles.failed(node, now);
                }
                Err(FetchFailure::Throttled) => {
                    self.say_failure(&format!(
                        "{}: a tile could not be loaded (its server is down or asks for fewer requests); asked again",
                        self.options.url
                    ));
                    self.tiles.throttled(node, now);
                }
                Err(FetchFailure::Refused(why)) => {
                    self.say_failure(&why);
                    self.tiles.failed(node, now);
                }
                Err(FetchFailure::Final(why)) => {
                    self.say_failure(&why);
                    self.tiles.missing(node);
                }
            }
        }
    }

    /// Tells a failure, unless it is one too many of the same (`LayerFailures`); on the console when nobody listens
    pub(super) fn say_failure(&self, why: &str) {
        let message = format!("isard: {why}");

        if self.failures.tell(H::now(), &message, &self.options.url) {
            H::warn(&message);
        }
    }

    /// The blank tiles of its server (`super::blank`)
    pub(super) fn blank_tiles(&self) -> Rc<[(u32, u64)]> {
        self.blank.tiles.clone()
    }

    /// Uploads queued tiles until `until` (`host::now`'s clock, the frame's budget; at least one), the rest waits for
    /// the next frames; those no request waits for any more (cancelled meanwhile) are let go. The tiles copied in are
    /// drawn in this frame
    fn upload_queued(&mut self, memory: &dyn Gpu, now: f64, until: f64) {
        let tiles = &self.tiles;

        self.queue.retain(|(node, _, pixels)| {
            let awaited = tiles.awaits(*node);

            if !awaited {
                pixels.close();
            }

            awaited
        });

        let mut uploaded = 0;

        while uploaded == 0 || H::now() < until {
            let Some((node, tile, mut pixels)) = self.queue.pop_front() else {
                break;
            };

            uploaded += 1;
            self.upload(memory, (node, tile), &mut pixels, now);
            // Read when the queue submits the frame: closed after (`release`)
            self.uploaded.push(pixels);
        }
        if uploaded > 0 {
            self.tiles.show_loaded();
        }
    }

    /// Puts a tile into a free slot of the pool (its altitudes, through the scene's tiles: written by the GPU's memory,
    /// their coarse copy kept for the CPU), its mask applied
    fn upload(&mut self, memory: &dyn Gpu, (node, tile): (u32, TileId), pixels: &mut Pixels<H>, now: f64) {
        if let Pixels::Heights(heights) = pixels {
            // Where the relief's coverage stops, its coarser tile goes on
            if let Some(relief) = &self.options.relief {
                relief.fill(heights, tile, self.tiles.ancestor_heights(tile));
            }
            self.tiles.install_heights(memory, node, heights, now);

            return;
        }

        let Some(slot) = self.tiles.install(node, None, now) else {
            return;
        };

        match pixels {
            Pixels::Image(image) => {
                if let Err(error) = memory.copy_image(image.source(), self.tiles.pool(), u32::from(slot)) {
                    // Every tile of every raster would fail alike: said once, the slot cleared rather than left blank
                    static REPORTED: std::sync::Once = std::sync::Once::new();

                    REPORTED.call_once(|| H::warn(&format!("isard: a raster tile not copied ({error})")));
                    self.tiles.slot_jobs_mut().push(Job::Clear(slot));
                    return;
                }
                self.push_mask(tile, slot);
            }
            Pixels::Mosaic(mosaic) => {
                match mosaic.picture(memory) {
                    Ok(picture) => self.tiles.slot_jobs_mut().push(Job::Reproject {
                        slot,
                        mosaic: picture,
                        mesh: std::mem::take(&mut mosaic.mesh),
                    }),
                    Err(error) => {
                        static REPORTED: std::sync::Once = std::sync::Once::new();

                        REPORTED.call_once(|| H::warn(&format!("isard: a reprojected tile not drawn ({error})")));
                        self.tiles.slot_jobs_mut().push(Job::Clear(slot));
                        return;
                    }
                }
                self.push_mask(tile, slot);
            }
            Pixels::Empty => self.tiles.slot_jobs_mut().push(Job::Clear(slot)),
            Pixels::Heights(_) => unreachable!("an elevation tile installed above"),
        }
    }

    /// Loads its tiles from another URL template (another time of a series), or its loader again: the tiles of the pool
    /// drawn until each one's new image replaces it, the requests of the old source given up. What was told of a
    /// server that is down is not told again: the other times of the series come from it too
    pub fn set_source(&mut self, url: String) {
        self.blank = Rc::new(Blank::of(&url, &self.options.blank));
        self.options.url = url;
        self.abort_requests();
        self.tiles.invalidate();
    }

    /// The slots to draw into since the last frame (reprojected, cut or cleared after their copies): the scene's lists
    /// of the frame (`isard_graphic_engine::renderer::pages::slots`), drawn into the pool before anything
    /// reads it (`crate::layered_map::frame::page_nodes`)
    pub fn prepare_slots(&mut self, gpu: &dyn isard_rhi::memory::Gpu) {
        let side = self.options.size as u32;

        self.tiles.slot_jobs_mut().prepare(gpu, side);
    }

    /// The frame's lists drawn into its pool's slots, and what they name
    pub fn slot_drawing(&self) -> isard_graphic_engine::renderer::pages::slots::SlotDrawing<'_> {
        self.tiles.slot_drawing()
    }

    /// Aborts the requests in flight, frees the images arrived and those waiting for their upload
    pub(super) fn abort_requests(&mut self) {
        for (_, abort) in self.requests.values() {
            abort.abort();
        }
        self.requests.clear();
        for (_, _, _, pixels) in self.inbox.borrow_mut().drain(..) {
            if let Ok(pixels) = pixels {
                pixels.close();
            }
        }
        for (_, _, pixels) in self.queue.drain(..) {
            pixels.close();
        }
    }

    /// The frame is submitted: the images copied into its pool and its caps' this frame are let go (kept outside the wasm
    /// heap until then)
    pub fn frame_drawn(&mut self) {
        self.release();
        if let Some(caps) = &mut self.caps {
            caps.release();
        }
    }

    /// Frees the images copied into the pool this frame, once the frame is submitted (the copies read them then)
    fn release(&mut self) {
        for pixels in self.uploaded.drain(..) {
            pixels.close();
        }
    }

    /// After the pass: asks for the next frame while uploads wait or tiles fade in
    pub fn finish(&self) {
        if !self.queue.is_empty() || self.tiles.fading() {
            (self.redraw)();
        }
    }

    /// Its counters now, for diagnostics
    #[must_use]
    pub fn stats(&self) -> RasterStats {
        let counts = self.tiles.counts(H::now());

        RasterStats {
            drawn: self.tiles.tiles().len(),
            loaded: counts.held,
            in_flight: counts.in_flight,
            queued: self.queue.len(),
            stand_ins: self.tiles.stand_ins(),
            cooling: counts.backing_off,
            missing: counts.absent,
        }
    }

    /// Its pages, as a layer over the ground reads them (the relief under it, a raster draped on it)
    #[must_use]
    pub fn pages(&self) -> isard_graphic_engine::renderer::pages::SourcePages<'_> {
        self.tiles.pages()
    }

    /// The relief's altitudes kept on the CPU (an elevation source)
    #[must_use]
    pub fn kept_altitudes(&self) -> Option<&isard_map::ground::kept::KeptAltitudes> {
        self.tiles.kept_altitudes()
    }
}

/// A raster as a layer of the map, told apart from the others by what it is (`scene`: the ground composes the raster
/// layers, the map draws the others one by one). Its tiles count for nothing in the map's budget of tiles
/// (`gpu_bytes`): its pool is made whole once, and taken off that budget apart (`pool_bytes`)
impl<H: RasterHost, A: AltitudeSource<H>> Layer for RasterLayer<H, A> {
    fn take_results(&mut self, now: f64) {
        self.take_arrivals(now);
    }

    fn stream(&mut self, view: &View, loading: &FrameLoading<'_>) {
        Self::stream(self, view, loading);
    }

    fn upload(&mut self, gpu: &dyn Gpu, loading: &FrameLoading<'_>) {
        self.upload_queued(gpu, loading.now, loading.uploads_until);
    }

    /// Nothing to list; true while tiles are loading or waiting for their upload
    fn update(&mut self, _frame: &LayerFrame<'_, View, KeptAltitudes>, _loading: &FrameLoading<'_>) -> bool {
        // Tiles left to ask, others uploaded after the tree's update
        let left = self.tiles.needs_update();

        if left {
            (self.redraw)();
        }

        left || !self.requests.is_empty() || !self.queue.is_empty()
    }

    /// None: the map's ground draws its tiles
    fn lists<'a>(&'a self, _scene: &mut FrameScene<'a>, _layering: Layering) {}

    fn ground_source(&self) -> Option<&dyn isard_map::ground::Raster> {
        Some(self)
    }

    fn ground_source_mut(&mut self) -> Option<&mut dyn isard_map::ground::Raster> {
        Some(self)
    }

    fn as_any_mut(&mut self) -> Option<&mut dyn std::any::Any> {
        Some(self)
    }

    fn as_any(&self) -> Option<&dyn std::any::Any> {
        Some(self)
    }
}

impl<H: RasterHost, A: AltitudeSource<H>> Drop for RasterLayer<H, A> {
    /// Stops the downloads and frees the decoded images waiting outside the wasm heap
    fn drop(&mut self) {
        self.release();
        self.abort_requests();
    }
}

impl<H: RasterHost, A: AltitudeSource<H>> GroundSource for RasterLayer<H, A> {
    fn pool(&self) -> &isard_graphic_engine::renderer::pages::Pool {
        GroundSource::pool(&self.tiles)
    }

    fn max_z(&self) -> u8 {
        GroundSource::max_z(&self.tiles)
    }

    fn tiles(&self) -> &[isard_graphic_engine::renderer::pages::Tile] {
        self.tiles.tiles()
    }

    fn look(&self) -> Look {
        self.tiles.look
    }

    fn sample(&mut self, tile: isard_graphic_engine::renderer::pages::Tile, clock: Clock) -> Sample {
        self.tiles.sample(tile, clock)
    }

    fn heights(&mut self, tile: isard_graphic_engine::renderer::pages::Tile, frame: u64) -> [f32; 4] {
        self.tiles.heights(tile, frame)
    }

    fn masked(&self) -> bool {
        self.data_mask.is_some()
    }

    fn mask(&self, tile: isard_graphic_engine::renderer::pages::Tile) -> Option<PageMask> {
        self.mask_pages.as_ref()?.over(tile)
    }
}

/// What the frame reads of a raster layer (`crate::layered_map::frame`, `isard_map::map::ground_draws`)
impl<H: RasterHost, A: AltitudeSource<H>> isard_map::ground::Raster for RasterLayer<H, A> {
    fn on_ground(&self) -> bool {
        self.options.ground
    }

    fn pages(&self) -> isard_graphic_engine::renderer::pages::SourcePages<'_> {
        self.tiles.pages()
    }

    fn pool_bytes(&self) -> usize {
        Self::pool_bytes(self)
    }

    fn set_around(&mut self, tiles: Vec<TileId>) {
        Self::set_around(self, tiles);
    }

    fn set_columns(&mut self, columns: [f32; 2]) {
        self.tiles.look.clip = columns;
    }

    fn data_mask(&self) -> Option<(u32, isard_graphic_engine::renderer::ground_pages::Cut)> {
        self.data_mask.map(|mask| (mask.by, mask.cut))
    }

    fn mask_changed(&self, pool: &Pool) -> bool {
        Self::mask_changed(self, pool)
    }

    fn set_mask_pages(&mut self, pages: Option<MaskPages>) {
        self.mask_pages = pages;
    }

    fn finish(&self) {
        Self::finish(self);
    }
}

/// The map's relief is a raster layer whose tiles are altitudes
impl<H: RasterHost, A: AltitudeSource<H>> isard_map::ground::Relief for RasterLayer<H, A> {
    fn raised_by_geoid(&self) -> bool {
        self.options
            .relief
            .as_ref()
            .is_some_and(AltitudeSource::raised_by_geoid)
    }

    fn kept_altitudes(&self) -> Option<&isard_map::ground::kept::KeptAltitudes> {
        self.tiles.kept_altitudes()
    }

    fn generation(&self) -> u64 {
        self.tiles.generation()
    }
}

/// The raster layer `layer` is, when it is one, by its type (`RasterLayer` gives itself as `Layer::as_any`): what an
/// engine sets of it (its options, its caps). The map's loop finds it by `Layer::ground_source`
#[must_use]
pub fn as_raster<L: Layer + ?Sized, H: RasterHost>(layer: &L) -> Option<&RasterLayer<H>> {
    layer.as_any()?.downcast_ref()
}

/// The raster layer `layer` is, when it is one, to change
pub fn as_raster_mut<L: Layer + ?Sized, H: RasterHost>(layer: &mut L) -> Option<&mut RasterLayer<H>> {
    layer.as_any_mut()?.downcast_mut()
}

/// The raster layer of this id among `layers`, to change
pub fn raster_mut<L: Layer + ?Sized, H: RasterHost>(
    layers: &mut isard_map::map::layers::Layers<Box<L>>,
    id: u32,
) -> Option<&mut RasterLayer<H>> {
    as_raster_mut(&mut **layers.by_id_mut(id)?)
}

#[cfg(all(test, feature = "native"))]
pub(super) mod tests {
    use super::*;
    use crate::xyz::host::ANSWER_TIMEOUT_MS;
    use crate::xyz::scripted::{self, Answer, Scripted};
    use isard_map::camera::Camera;
    use isard_map::camera::tiles::ReliefTops;
    use isard_rhi::memory::Numbers;

    /// A raster layer on the ground, none of its tiles loaded
    pub(in crate::xyz) fn source() -> RasterLayer<crate::xyz::native::Native> {
        layer()
    }

    fn layer<H: RasterHost>() -> RasterLayer<H> {
        let options = RasterOptions {
            url: "https://tiles.test/{z}/{x}/{y}.png".into(),
            min_z: 0,
            max_z: 19,
            ground: true,
            relief: None,
            body: isard_geodesy::body::Body::EARTH,
            size: 256,
            loader: None,
            grid: None,
            cog: None,
            blank: Rc::from([]),
        };
        let look = Look {
            opacity: 1.0,
            saturation: 1.0,
            clip: UNCLIPPED,
        };

        RasterLayer::new(&Numbers::default(), options, look, Rc::new(|| {}))
    }

    #[test]
    fn a_layer_without_a_mask_of_polygons_keeps_its_tiles_when_told_it_has_none() {
        let mut source = source();
        let loaded = GroundSource::pool(&source).generation();

        source.set_mask(None);
        assert_eq!(GroundSource::pool(&source).generation(), loaded);

        source.set_mask(Some(Mask::new(&[0.0, 0.0, 1.0, 0.0, 1.0, 1.0], &[3], &[1], false)));
        assert_ne!(GroundSource::pool(&source).generation(), loaded, "its tiles cut again");
    }

    #[test]
    fn the_answer_to_a_request_cancelled_does_not_fail_the_new_one() {
        let mut source = source();
        let mut camera = Camera::new(2.35, 48.85, 12.0);

        (camera.width, camera.height) = (1280.0, 800.0);
        source
            .tiles
            .update(&camera.view(), &ReliefTops::default(), (false, 0.0));

        let (asked, _) = source.tiles.take_requests();
        let (load, tile) = asked[0];
        let abort = crate::xyz::native::Abort::start().expect("an abort");

        // Asked a second time after a cancel: the first request's late failure let go, the second's told
        source.requests.insert(load.node, (2, abort));
        source
            .inbox
            .borrow_mut()
            .push((load.node, 1, tile, Err(FetchFailure::Transient)));
        source.take_arrivals(10.0);
        assert!(source.tiles.awaits(load.node));
        source
            .inbox
            .borrow_mut()
            .push((load.node, 2, tile, Err(FetchFailure::Transient)));
        source.take_arrivals(20.0);
        assert!(!source.tiles.awaits(load.node));
    }

    /// The requests a layer makes over a minute of frames, all answered `status`: the tiles asked for, and what is said
    fn a_minute_of(status: u16) -> (Vec<String>, Vec<String>) {
        let mut layer = layer::<Scripted>();
        let mut camera = Camera::new(2.35, 48.85, 12.0);

        (camera.width, camera.height) = (1280.0, 800.0);
        let before = (scripted::asked().len(), scripted::said().len());

        scripted::answer_all(Answer::Status(status));
        for _ in 0..60 {
            let now = Scripted::now();

            layer.tiles.update(&camera.view(), &ReliefTops::default(), (false, now));
            layer.ask(now);
            scripted::pass(1000.0);
            layer.take_arrivals(Scripted::now());
        }

        (
            scripted::asked().split_off(before.0),
            scripted::said().split_off(before.1),
        )
    }

    #[test]
    fn a_tile_that_hangs_after_a_failure_is_given_up_at_the_answer_timeout() {
        let mut layer = layer::<Scripted>();
        let mut camera = Camera::new(2.35, 48.85, 12.0);

        (camera.width, camera.height) = (1280.0, 800.0);
        scripted::answer_all(Answer::Status(500));
        layer
            .tiles
            .update(&camera.view(), &ReliefTops::default(), (false, Scripted::now()));
        layer.ask(Scripted::now());
        scripted::pass(0.0);
        scripted::answer_all(Answer::Hangs);
        // The pause before the second attempt, then its time
        scripted::pass(RETRY_PAUSES_MS[0]);
        scripted::pass(ANSWER_TIMEOUT_MS - 1.0);
        assert!(layer.inbox.borrow().is_empty());
        scripted::pass(1.0);
        assert!(!layer.inbox.borrow().is_empty());
        assert!(
            layer
                .inbox
                .borrow()
                .iter()
                .all(|(.., pixels)| matches!(pixels, Err(FetchFailure::Transient)))
        );
    }

    #[test]
    fn a_tile_let_go_is_not_tried_again_and_gives_nothing() {
        // Let go in the pause after a failure, then while its server does not answer
        for first in [Answer::Status(500), Answer::Hangs] {
            let mut layer = layer::<Scripted>();
            let mut camera = Camera::new(2.35, 48.85, 12.0);

            (camera.width, camera.height) = (1280.0, 800.0);
            scripted::answer_all(first);
            layer
                .tiles
                .update(&camera.view(), &ReliefTops::default(), (false, Scripted::now()));
            layer.ask(Scripted::now());
            scripted::pass(0.0);

            let asked = scripted::asked().len();

            layer.abort_requests();
            scripted::pass(RETRY_PAUSES_MS[0]);
            scripted::pass(ANSWER_TIMEOUT_MS);
            assert_eq!(scripted::asked().len(), asked);
            assert!(layer.inbox.borrow().is_empty());
        }
    }

    #[test]
    fn a_tile_refused_is_asked_for_again_the_refusal_said_once() {
        for (status, again) in [(400, false), (401, true), (403, true)] {
            let (mut asked, said) = a_minute_of(status);
            let requests = asked.len();

            assert!(requests > 1, "{requests}");
            asked.sort_unstable();
            asked.dedup();
            // After 1, 2, 4, 8, 16 then 30 s: a handful of times in a minute, no more
            assert_eq!(
                requests > asked.len(),
                again,
                "{status}: {requests} requests of {} tiles",
                asked.len()
            );
            assert!(
                requests <= 7 * asked.len(),
                "{status}: {requests} requests of {} tiles",
                asked.len()
            );
            assert_eq!(said.len(), 1, "{said:?}");
            assert!(said[0].contains(&status.to_string()), "{said:?}");
        }
    }

    #[test]
    fn a_server_down_is_asked_again_and_told_once() {
        let (mut asked, said) = a_minute_of(500);
        let requests = asked.len();

        asked.sort_unstable();
        asked.dedup();
        assert!(
            requests > asked.len() * 3,
            "{requests} requests of {} tiles",
            asked.len()
        );
        assert_eq!(said.len(), 1, "{said:?}");
    }

    #[test]
    fn a_server_that_asks_for_fewer_requests_is_told_once() {
        for status in [429, 503] {
            let (_, said) = a_minute_of(status);

            assert_eq!(said.len(), 1, "{status}: {said:?}");
        }
    }

    #[test]
    fn a_server_down_is_told_once_over_the_times_of_a_series() {
        let mut layer = layer::<Scripted>();
        let before = scripted::said().len();

        for hour in 0..5 {
            layer.set_source(format!("https://t/{hour}/{{z}}/{{x}}/{{y}}.png"));
            layer.say_failure("HTTP 500");
        }
        assert_eq!(scripted::said().len() - before, 1);
    }

    /// Hands `layer` the answer to a request for a tile the view wants
    fn answered(layer: &mut RasterLayer<Scripted>, pixels: Result<Pixels<Scripted>, FetchFailure>) {
        let mut camera = Camera::new(2.35, 48.85, 12.0);

        (camera.width, camera.height) = (1280.0, 800.0);
        layer
            .tiles
            .update(&camera.view(), &ReliefTops::default(), (false, Scripted::now()));

        let (asked, _) = layer.tiles.take_requests();
        let (load, tile) = asked[0];
        let abort = crate::xyz::native::Abort::start().expect("an abort");

        layer.requests.insert(load.node, (1, abort));
        layer.inbox.borrow_mut().push((load.node, 1, tile, pixels));
        layer.take_arrivals(Scripted::now());
    }

    #[test]
    fn a_tile_that_arrives_lets_the_next_failure_be_told_though_it_never_failed_itself() {
        let mut layer = layer::<Scripted>();
        let before = scripted::said().len();

        layer.say_failure("a corrupt tile");
        answered(&mut layer, Ok(Pixels::Empty));
        scripted::pass(60_000.0);
        layer.say_failure("a corrupt tile");
        assert_eq!(scripted::said().len() - before, 2);
    }

    #[test]
    fn a_file_the_page_could_not_read_is_told_with_its_reason() {
        let mut layer = layer::<Scripted>();
        let why = "nitf://https://h/a.ntf: no isard_nitf_bg.wasm to read it";
        let before = scripted::said().len();

        answered(&mut layer, Err(FetchFailure::Unread(why.into())));
        assert_eq!(
            scripted::said().split_off(before),
            [format!("isard: {why}; asked again")]
        );
    }

    #[test]
    fn a_failure_is_told_to_who_listens_with_the_layer_and_its_url_the_console_left_alone() {
        let failures = Failures::default();
        let told = Rc::new(RefCell::new(Vec::new()));
        let kept = told.clone();
        let mut layer = layer::<Scripted>();
        let said = scripted::said().len();

        failures.listen(Rc::new(move |failure| {
            kept.borrow_mut().push((failure.layer, failure.url.to_owned()));
        }));
        layer.tell_failures(7, failures);
        layer.say_failure("HTTP 500");
        layer.say_failure("HTTP 500");

        assert_eq!(*told.borrow(), [(7, layer.options.url.clone())]);
        assert_eq!(scripted::said().len(), said);
    }
}
