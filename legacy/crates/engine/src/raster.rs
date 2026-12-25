//! Raster tiles (WMTS / XYZ in Web Mercator, 256 px tiles): `RasterSource` loads the tiles of one layer, the ground
//! draws a stack of up to four layers in a single pass (`isard_graphic_engine::renderer::ground`).
//!
//! Its tiles are a quadtree streamed by the view (`isard_scene::raster::RasterTiles`, on
//! `isard_graphic_engine::streaming`): the tiles wanted, those drawn while others load, the requests to make, cancel
//! and give up, the slots of its pool let go. This module makes the requests through the host, takes the tiles as they
//! arrive and copies them into their slot a few per frame, within the frame's upload time, so a burst of arrivals never
//! stalls a frame. Images are decoded by the host (the browser's `createImageBitmap`, off the main thread).
//!
//! An elevation source (raw altitudes, in an `R32Float` pool) gives the relief: the vertex shader lifts the grid of every
//! tile by the heights read in it, three levels coarser than the imagery, and a skirt under the tile edges hides the
//! cracks between levels.
//!
//! A source in another grid than Web Mercator (`Grid`: a tile matrix set in Lambert-93, a COG, a NITF image) keeps the
//! same tiles: each is planned as it is asked (`isard_layers::xyz::reprojection`), its source tiles are downloaded
//! into a mosaic, and the GPU draws the tile into its slot from it (`isard_scene::raster::mask`).
//!
//! - `isard_layers::xyz`: the quadtree of the tiles (`source`), their URLs (`template`), their download's timeouts,
//!   the plan of a tile of another grid (`reprojection`)
//! - `sources`: the source images of another grid's tiles, kept for the neighbouring tiles
//! - `file_grid`: a grid read from its file with its first tile (a COG)
//! - `isard_layers::relief`: the altitudes made ready for the pool, their copy kept on the CPU
//! - `isard_core::raster::mask`: what a layer's mask leaves of a tile (pure, shared)
//! - `fetch`: one attempt at a tile through the host
//! - `blank`: a server's answers for no data (white images past an orthophoto's coverage), counted as no tile

pub mod blank;
mod fetch;
mod file_grid;
mod sources;

pub use file_grid::FileGrid;

pub use fetch::Pixels;
pub use isard_layers::relief::{terrain_geoid, terrain_levels};

use crate::host::{Abort, Aborts, DecodedImage, Fetch, TileLoader};
use blank::Blank;
use isard_core::raster::TILE;
use isard_core::raster::mask::{Cover, Mask};
use isard_graphic_engine::renderer::draping::{Cut, MaskPages, PageMask};
use isard_graphic_engine::renderer::ground::{Clock, GroundSource, Look};
use isard_graphic_engine::renderer::pages::{Pool, Sample};
use isard_graphic_engine::streaming::budgets::LoadingProfile as Loading;
use isard_layers::relief::altitudes as relief;
use isard_layers::xyz::reprojection::{Matrix, Plan, Reprojection, SourceCrs};
use isard_layers::xyz::{download, template};
use isard_map::camera::View;
use isard_map::camera::tiles::TileId;
use isard_rhi::memory::Gpu;
use isard_scene::raster::mask::Job;
use isard_scene::raster::{Kind, RasterTiles};
use std::cell::{Cell, RefCell};
use std::collections::{HashMap, VecDeque};
use std::rc::Rc;

/// Finest level a raster source accepts (tile coordinates stay within `u32`, `1 << z` too)
pub const MAX_Z: u8 = 30;
/// Texture slots per layer (256 KB each): 256 slots = 64 MB of GPU memory
const SLOTS: usize = 256;
/// GPU memory of the pool of a layer with larger tiles (bytes): its slot count follows, from 96 to `SLOTS`
const POOL_BYTES: usize = 96 << 20;
/// Pauses before the retries of a tile after a transient error (milliseconds; the last attempt has none): those of a
/// tile's download (`isard_layers::xyz::download`), `RETRY_PAUSE` then twice that, `ATTEMPTS` attempts
const RETRY_PAUSES_MS: [f64; download::ATTEMPTS as usize] = [
    download::RETRY_PAUSE.as_millis() as f64,
    2.0 * download::RETRY_PAUSE.as_millis() as f64,
    0.0,
];
/// Age past which a request its server has not answered is given up as hung (ms): aborted and counted a failure
const ANSWER_TIMEOUT_MS: f64 = download::ANSWER_TIMEOUT.as_millis() as f64;
/// Age past which a request answered is given up all the same (ms): a slow link brings a tile's body slowly, not never
const BODY_TIMEOUT_MS: f64 = download::BODY_TIMEOUT.as_millis() as f64;

/// A relief's source (`isard_layers::relief::source`) and the page's loaders it reads some sources with (a COG)
#[derive(Clone)]
pub struct Relief {
    /// Its options, as given (their exaggeration aside)
    pub options: isard_layers::relief::presets::TerrainOptions,
    /// Where its altitudes come from
    pub source: Rc<isard_layers::relief::source::ReliefSource>,
    /// The page's loaders, by the index its options give them
    pub loaders: Rc<[TileLoader]>,
    /// The grids of its COGs, each read with its first tile, by the index its options give them
    pub cogs: Rc<[Rc<FileGrid>]>,
    /// The credits of its models
    pub credits: Vec<String>,
}

/// A source in another grid than Web Mercator (`isard_layers::xyz::reprojection`): its grid and its CRS, each Web
/// Mercator tile planned as it is asked for
pub struct Grid {
    /// Its levels and bounds, ready to plan tiles
    pub reprojection: Reprojection,
    /// Its CRS, converting the points of each plan
    crs: RefCell<Box<dyn SourceCrs>>,
    /// The source images its tiles were drawn from lately, for the next ones
    sources: sources::SourceImages,
    /// The values of a COG's source tiles a relief's tiles were sampled from lately
    values: sources::Kept<isard_layers::xyz::cog::TileValues>,
}

/// A raster's grid: known as the raster is added, or its file's, read with its first tile (a COG's)
pub enum GridSource {
    /// A grid given whole
    Known(Rc<Grid>),
    /// The grid of the raster's file
    File(Rc<FileGrid>),
}

impl Grid {
    /// The grid of `matrices` over `bounds` (longitudes and latitudes) in `crs`
    #[must_use]
    pub fn new(matrices: Vec<Matrix>, bounds: Option<[f64; 4]>, mut crs: Box<dyn SourceCrs>) -> Self {
        Self {
            reprojection: Reprojection::new(matrices, bounds, crs.as_mut()),
            crs: RefCell::new(crs),
            sources: sources::SourceImages::default(),
            values: sources::Kept::default(),
        }
    }

    /// The grid of a COG: its levels as `matrices` over the box of its image in `crs` (`extent`: minimum x, minimum
    /// y, maximum x, maximum y), one sample colored by `colors`
    #[must_use]
    pub fn of_cog(
        matrices: Vec<Matrix>,
        extent: [f64; 4],
        mut crs: Box<dyn SourceCrs>,
        colors: Option<isard_layers::xyz::cog::Colors>,
    ) -> Self {
        let bounds = isard_layers::xyz::cog::lon_lat_bounds(extent, crs.as_mut());
        let mut grid = Self::new(matrices, bounds, crs);

        grid.sources.colors = colors.map(Rc::new);
        grid
    }

    /// The map zooms its levels span (`Reprojection::zooms`)
    pub fn zooms(&self) -> (u8, u8) {
        self.reprojection.zooms(self.crs.borrow_mut().as_mut())
    }

    /// Whether the source reaches past Web Mercator's tiles towards a pole: its polar caps are drawn
    #[must_use]
    pub fn reaches_caps(&self) -> bool {
        self.reprojection.reaches_cap(true) || self.reprojection.reaches_cap(false)
    }

    /// The mosaic of a polar cap's image (the north or the south pole, `size` pixels a side) from the source at
    /// `template`, drawn by the GPU as a tile of the grid is (`Reprojection::plan_cap`)
    ///
    /// # Errors
    ///
    /// `Fetch::Missing` where the source has nothing there, else as a tile's sources fail
    pub async fn cap(
        &self,
        template: &str,
        north: bool,
        size: u32,
        abort: &crate::host::Abort,
    ) -> Result<crate::host::Mosaic<crate::host::Image>, Fetch> {
        let plan = self
            .reprojection
            .plan_cap(template, north, f64::from(size), self.crs.borrow_mut().as_mut())
            .ok_or(Fetch::Missing)?;
        let responded = Cell::new(false);
        let request = crate::host::TileRequest {
            url: template,
            abort,
            responded: &responded,
            reload: false,
            urgent: false,
        };

        fetch::mosaic(&plan, &self.sources, &Rc::from([]), &request).await
    }

    /// The plan of Web Mercator tile `tile` of `size` pixels from the source at `template`; none where it has nothing
    fn plan(&self, template: &str, tile: TileId, size: u32) -> Option<Plan> {
        self.reprojection.plan_tile(
            template,
            (tile.z, tile.x, tile.y),
            f64::from(size),
            self.crs.borrow_mut().as_mut(),
        )
    }
}

/// What a raster source loads and how it is shown, from the page (`addRaster`, `addRelief`…)
pub struct RasterOptions {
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
    pub relief: Option<Relief>,
    /// The body the tiles cover: its size for `{bbox}`, its relief for the no-data of the altitudes
    pub body: isard_geodesy::body::Body,
    /// Altitudes raised by the French geoid height, to heights above the ellipsoid (those of 3D Tiles)
    pub geoid: bool,
    /// Side of the textures of the tiles, pixels (256; more for tiles drawn by the page, sharper)
    pub size: i32,
    /// Draws the tiles instead of fetching `url` (`host::DrawsTiles`): the page's `(z, x, y, signal) =>
    /// Promise<ImageBitmap | null>`, or `Promise<Float32Array | null>` of 256 × 256 altitudes for the relief (null: no
    /// tile here; a rejection: an error worth a retry)
    pub loader: Option<TileLoader>,
    /// Its tiles in another grid than Web Mercator: each Web Mercator tile planned from the grid's source tiles at
    /// `url` (`grid_tile_url`'s template), fetched and drawn by the GPU; None: Web Mercator tiles
    pub grid: Option<Rc<Grid>>,
    /// Its tiles a Cloud-Optimized `GeoTIFF`'s, `url` the file's: its grid read with its first tile, each Web Mercator
    /// tile then planned and drawn as another grid's
    pub cog: Option<Rc<FileGrid>>,
    /// The server's blank tiles (a 200 for a place without data: white images past an orthophoto's border), each
    /// its byte length and the FNV-1a 64 of its bytes: such an answer counts as no tile, its ancestor standing in. The
    /// Géoplateforme's are known (`blank`)
    pub blank: Rc<[(u32, u64)]>,
}

impl RasterOptions {
    /// Slots of the pool of this source
    fn slots(&self) -> usize {
        if self.size <= TILE {
            return SLOTS;
        }

        (POOL_BYTES / (self.size as usize * self.size as usize * 4)).clamp(96, SLOTS)
    }
}

/// What a raster layer needs to load a frame's tiles
pub struct DrawContext<'a> {
    /// The frame's view
    pub view: &'a View,
    /// The frame number, for the least recently used order
    pub frame: u64,
    /// Asks for a frame (tiles arrived, a deferred one due)
    pub redraw: &'a Rc<dyn Fn()>,
    /// The camera moved during the last frames
    pub moving: bool,
    /// Destination of a camera flight (generation, view), to load in advance
    pub preload: Option<(u64, &'a View)>,
    /// The page's loading settings
    pub loading: Loading,
    /// The time (ms)
    pub now: f64,
    /// When the frame's uploads to the GPU stop (ms, `host::now`'s clock; `Map::uploads_until`)
    pub uploads_until: f64,
    /// The highest ground of the relief per tile
    pub relief_tops: isard_map::camera::tiles::ReliefTops,
}

/// A flag a request's tasks share
type Flag = Rc<Cell<bool>>;
/// The answers arrived: each its node, its request's number, its tile
type Inbox = Rc<RefCell<Vec<(u32, u64, TileId, Result<Pixels, Fetch>)>>>;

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
pub const UNCLIPPED: [f32; 2] = isard_graphic_engine::renderer::draping::NO_COLUMNS;

/// A mask of data a raster layer is cut by: another raster layer's tiles, or a vector tile layer's polygons
/// (`crate::vector_masks`), read where the layer is drawn
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DataMask {
    /// The other layer
    pub by: u32,
    /// Where its tiles keep the layer: by their alpha or their altitudes, within or outside
    pub cut: Cut,
}

/// A raster source: its tiles streamed into a texture-array pool (`RasterTiles`), their requests and uploads; drawn
/// by the ground, or read as the relief
pub struct RasterSource<C = ()> {
    /// What it loads (zoom range clamped by `new`)
    pub options: RasterOptions,
    /// Its tiles: its tree and pool, the relief's altitudes on the CPU, its look (`isard_scene::raster`)
    tiles: RasterTiles,
    /// Requests in flight, by node: each its number (an answer to a request cancelled since, the node asked again,
    /// is told apart from the new request's) and its abort
    requests: HashMap<u32, (u64, Abort)>,
    /// Requests made, the number of the last one
    requests_made: u64,
    inbox: Inbox,
    /// Arrived, waiting for their upload
    queue: VecDeque<(u32, TileId, Pixels)>,
    /// Copied into the pool this frame: their images are closed once the frame is submitted (`release`)
    uploaded: Vec<Pixels>,
    /// When a frame is asked for (ms, `host::now`'s clock), `f64::INFINITY` when none: a request due, a retry
    wake: Rc<Cell<f64>>,
    /// The flight destination kept loaded (its generation, 0: none), and the tiles kept round a viewshed's observers
    destination: u64,
    around: Vec<TileId>,
    /// Where it shows (`set_mask`): within polygons, or outside them
    mask: Option<Mask>,
    /// The mask of data it is cut by in the ground's pages (`set_data_mask`), and the tiles the other layer held as
    /// the frame began (`set_mask_pages`)
    data_mask: Option<DataMask>,
    mask_pages: Option<MaskPages>,
    /// What the backend draws with it besides its tiles (wgpu: its polar caps, `isard-wgpu`'s `raster::caps`)
    pub caps: Option<C>,
    /// Its server's blank tiles, the page's and those known of its URL (`Blank::of`)
    blank: Rc<Blank>,
    /// What reads its images' edges off the page's main thread (`set_decoders`), for a source padded with white
    decoders: Rc<crate::host::Decoders>,
}

impl<C> RasterSource<C> {
    /// The GPU memory of its pool (bytes), held from its creation
    #[must_use]
    pub fn pool_bytes(&self) -> usize {
        let side = self.options.size.max(1) as usize;

        // Four bytes a texel: RGBA8 or R32Float
        side * side * self.options.slots() * 4
    }

    /// Makes the pool (an empty texture array of `slots` tiles) and its tree, shown as `look` says; nothing is
    /// requested before the first frame
    pub fn new(memory: &dyn Gpu, mut options: RasterOptions, look: Look) -> Self {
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
            decoders: Rc::default(),
            options,
            tiles,
            requests: HashMap::new(),
            requests_made: 0,
            inbox: Rc::default(),
            queue: VecDeque::new(),
            uploaded: Vec::new(),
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

    /// What reads its images' edges off the page's main thread: the page's decoding workers in a browser
    /// (`host::Host::Decoders`)
    pub fn set_decoders(&mut self, decoders: crate::host::Decoders) {
        self.decoders = Rc::new(decoders);
    }

    /// Tiles to load and keep off the view too (the relief round a viewshed's observers)
    pub fn set_around(&mut self, tiles: Vec<TileId>) {
        if tiles != self.around {
            self.tiles.keep_tiles(&tiles);
            self.around = tiles;
        }
    }

    /// The destination of a camera flight kept loaded ahead (its tiles chosen once per destination), unless tiles
    /// round a viewshed's observers are kept
    fn keep_destination(&mut self, ctx: &DrawContext) {
        if !self.around.is_empty() {
            return;
        }
        let generation = ctx.preload.map_or(0, |(generation, _)| generation);

        if generation != self.destination {
            self.destination = generation;
            self.tiles
                .keep_destination(ctx.preload.map(|(_, view)| (view, &ctx.relief_tops)));
        }
    }

    /// Loads what the view needs and chooses the tiles the ground draws: the tree brought to the view, its requests
    /// made and cancelled, the tiles arrived copied into the pool within the frame's upload time. True while tiles are
    /// loading or waiting for their upload
    pub fn prepare(&mut self, memory: &dyn Gpu, ctx: &DrawContext) -> bool {
        let now = ctx.now;

        self.tiles.set_max_requests(ctx.loading.raster_requests);
        self.keep_destination(ctx);
        // In a flight to the destination kept, in the smooth profile, the levels flown through are skipped
        self.tiles
            .fly(ctx.loading.skip_levels_in_flight && ctx.moving && ctx.preload.is_some() && self.around.is_empty());

        // While the camera moves, a tile is asked once wanted a while (foveated loading) in the smooth profile
        let moving = ctx.moving && ctx.loading.defer_off_center;
        let wake = self.tiles.update(ctx.view, &ctx.relief_tops, (moving, now));

        self.take_arrivals(now);
        self.ask(ctx.redraw, now);
        self.upload_queued(memory, now, ctx.uploads_until);
        if let Some(at) = wake {
            self.wake_at(at, now, ctx.redraw);
        }

        !self.requests.is_empty() || !self.queue.is_empty()
    }

    /// Makes the requests the tree asks at `now` (ms) and aborts those it cancels
    fn ask(&mut self, redraw: &Rc<dyn Fn()>, now: f64) {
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
            self.request(load.node, tile, (load.urgent, now), redraw);
        }
    }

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
                Ok(pixels) => self.queue.push_back((node, tile, pixels)),
                Err(Fetch::Missing) => self.tiles.missing(node),
                Err(Fetch::Transient) => self.tiles.failed(node, now),
                Err(Fetch::Throttled) => self.tiles.throttled(node, now),
            }
        }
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

        while uploaded == 0 || crate::host::now() < until {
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
    fn upload(&mut self, memory: &dyn Gpu, (node, tile): (u32, TileId), pixels: &mut Pixels, now: f64) {
        if let Pixels::Heights(heights) = pixels {
            // Where the relief's coverage stops, its coarser tile goes on
            relief::fill_no_data(heights, tile, self.tiles.ancestor_heights(tile));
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

                    REPORTED.call_once(|| crate::host::warn(&format!("isard: a raster tile not copied ({error})")));
                    self.tiles.masks_mut().push(Job::Clear(slot));
                    return;
                }
                self.push_mask(tile, slot);
            }
            Pixels::Mosaic(mosaic) => {
                match mosaic.picture(memory) {
                    Ok(picture) => self.tiles.masks_mut().push(Job::Reproject {
                        slot,
                        mosaic: picture,
                        mesh: std::mem::take(&mut mosaic.mesh),
                    }),
                    Err(error) => {
                        static REPORTED: std::sync::Once = std::sync::Once::new();

                        REPORTED
                            .call_once(|| crate::host::warn(&format!("isard: a reprojected tile not drawn ({error})")));
                        self.tiles.masks_mut().push(Job::Clear(slot));
                        return;
                    }
                }
                self.push_mask(tile, slot);
            }
            Pixels::Empty => self.tiles.masks_mut().push(Job::Clear(slot)),
            Pixels::Heights(_) => unreachable!("an elevation tile installed above"),
        }
    }

    /// The layer's mask applied to the tile just put into `slot`; left out whole too: an image fetched before the mask
    /// changed
    fn push_mask(&mut self, tile: TileId, slot: u16) {
        match self.mask.as_ref().map(|m| (m.cover(tile), m.outside)) {
            Some((Cover::Cut { vertices, counts }, outside)) => self.tiles.masks_mut().push(Job::Cut {
                slot,
                vertices,
                counts,
                outside,
            }),
            Some((Cover::Cleared, _)) => self.tiles.masks_mut().push(Job::Clear(slot)),
            Some((Cover::Kept, _)) | None => {}
        }
    }

    /// Starts at `now` (ms) the download of the tile of `node`; `urgent`: with a high fetch priority (else low). A
    /// request its server does not answer within `ANSWER_TIMEOUT_MS`, or not wholly within `BODY_TIMEOUT_MS`, is given
    /// up as a failure
    fn request(&mut self, node: u32, tile: TileId, (urgent, now): (bool, f64), redraw: &Rc<dyn Fn()>) {
        let inbox = self.inbox.clone();
        let Some(abort) = Abort::start() else {
            // No request can start: a failure, asked again after a pause
            self.tiles.failed(node, now);
            return;
        };

        self.requests_made += 1;

        let number = self.requests_made;
        let url = template::tile_url(&self.options.url, (tile.z, tile.x, tile.y), &self.options.body);
        let elevation = self.options.relief.clone();
        let (geoid, no_data) = (self.options.geoid, relief::no_data(&self.options.body));
        let size = self.options.size as u32;
        let loader = self.options.loader.clone();
        // A tile of another grid: planned now, its source tiles fetched with it
        let plan = self.options.grid.as_ref().map(|grid| {
            grid.plan(&self.options.url, tile, size)
                .map(|plan| (plan, Rc::clone(grid)))
        });
        let cog = self.options.cog.clone().map(|cog| (cog, self.options.url.clone()));
        let blank = Rc::clone(&self.blank);
        let decoders = Rc::clone(&self.decoders);
        // A page's loader answers at once: only its whole time counts
        let responded = Rc::new(Cell::new(loader.is_some()));
        let (done, timed_out) = (Rc::new(Cell::new(false)), Rc::new(Cell::new(false)));
        let redraw = redraw.clone();

        self.requests.insert(node, (number, abort.clone()));
        give_up_after(ANSWER_TIMEOUT_MS, &abort, (Some(&responded), &done, &timed_out));
        give_up_after(BODY_TIMEOUT_MS, &abort, (None, &done, &timed_out));
        crate::host::spawn(async move {
            // Transient errors (network, server) are retried; "no tile here" and "fewer requests" are final
            let mut pixels = Err(Fetch::Transient);

            for (attempt, pause) in RETRY_PAUSES_MS.iter().enumerate() {
                let fetched = fetch::attempt(&fetch::Attempt {
                    tile,
                    url: &url,
                    loader: loader.as_ref(),
                    grid: match &plan {
                        None if let Some((cog, file)) = &cog => fetch::GridTile::File(cog, file),
                        None => fetch::GridTile::Mercator,
                        Some(Some((plan, grid))) => fetch::GridTile::Planned(plan, &grid.sources),
                        Some(None) => fetch::GridTile::Outside,
                    },
                    relief: elevation.as_ref().map(|relief| (relief, geoid, no_data)),
                    image: (size, &blank),
                    decoders: &decoders,
                    abort: &abort,
                    responded: &responded,
                    reload: attempt > 0,
                    urgent,
                })
                .await;

                match fetched {
                    Err(Fetch::Transient) if attempt + 1 < RETRY_PAUSES_MS.len() && !abort.aborted() => {
                        crate::host::sleep(*pause).await;
                    }
                    answer => {
                        pixels = answer;
                        break;
                    }
                }
                if abort.aborted() {
                    break;
                }
            }

            done.set(true);
            if timed_out.get() {
                if let Ok(pixels) = &pixels {
                    pixels.close();
                }
                inbox.borrow_mut().push((node, number, tile, Err(Fetch::Transient)));
                redraw();
            } else if !abort.aborted() {
                inbox.borrow_mut().push((node, number, tile, pixels));
                redraw();
            } else if let Ok(pixels) = pixels {
                // Cancelled: the tree no longer waits for it
                pixels.close();
            }
        });
    }

    /// Asks for a frame at `at` (ms, `host::now`'s clock), unless one is asked for sooner already
    fn wake_at(&self, at: f64, now: f64, redraw: &Rc<dyn Fn()>) {
        if at >= self.wake.get() {
            return;
        }

        let (wake, redraw) = (self.wake.clone(), redraw.clone());

        wake.set(at);
        crate::host::spawn(async move {
            crate::host::sleep((at - now).max(0.0)).await;
            if wake.get().to_bits() == at.to_bits() {
                wake.set(f64::INFINITY);
            }
            redraw();
        });
    }

    /// Shows the layer within the mask's polygons only, or outside them (None: everywhere); its tiles loaded again,
    /// unless it had no such mask and has none still
    pub fn set_mask(&mut self, mask: Option<Mask>) {
        if self.mask.is_none() && mask.is_none() {
            return;
        }
        self.mask = mask;
        self.abort_requests();
        self.tiles.masks_mut().clear();
        // What reads the pool looks at it again whole
        self.tiles.forget();
    }

    /// Shows the layer where another layer's tiles keep it (`DataMask`; None: everywhere): cut as it is drawn
    /// into the ground's pages (`isard_graphic_engine::renderer::draping`), its own tiles left as they are
    pub fn set_data_mask(&mut self, mask: Option<DataMask>) {
        self.data_mask = mask;
        self.mask_pages = None;
    }

    /// The mask of data it is cut by
    #[must_use]
    pub fn data_mask(&self) -> Option<DataMask> {
        self.data_mask
    }

    /// Gives it the tiles its mask's layer holds as a frame begins (none: the layer is gone, nothing of this one is
    /// drawn)
    pub fn set_mask_pages(&mut self, pages: Option<MaskPages>) {
        self.mask_pages = pages;
    }

    /// Whether the tiles its mask's layer holds in `pool` changed since it was given them (`set_mask_pages`): its pages
    /// are out of date
    #[must_use]
    pub fn mask_changed(&self, pool: &Pool) -> bool {
        self.mask_pages
            .as_ref()
            .is_none_or(|pages| pages.generation() != pool.generation())
    }

    /// Loads its tiles from another URL template (another time of a series), or its loader again: the tiles of the pool drawn
    /// until each one's new image replaces it, the requests of the old source given up
    pub fn set_source(&mut self, url: String) {
        self.blank = Rc::new(Blank::of(&url, &self.options.blank));
        self.options.url = url;
        self.abort_requests();
        self.tiles.invalidate();
    }

    /// The slots the mask changed since the last frame, cleared or cut after their copies: the scene's lists of the
    /// frame (`isard_scene::raster::mask`), drawn into the pool before anything reads it (`Engine::encode_masks`)
    pub fn prepare_mask(&mut self, gpu: &dyn isard_rhi::memory::Gpu) {
        let side = self.options.size as u32;

        self.tiles.masks_mut().prepare(gpu, side);
    }

    /// Its mask's lists of the frame and what they name
    pub fn masking(&self) -> isard_scene::raster::mask::Masking<'_> {
        self.tiles.masking()
    }

    /// Aborts the requests in flight, frees the images arrived and those waiting for their upload
    fn abort_requests(&mut self) {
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

    /// Frees the images copied into the pool this frame, once the frame is submitted (the copies read them then)
    pub fn release(&mut self) {
        for pixels in self.uploaded.drain(..) {
            pixels.close();
        }
    }

    /// After the pass: asks for the next frame while uploads wait or tiles fade in
    pub fn finish(&self, redraw: &Rc<dyn Fn()>) {
        if !self.queue.is_empty() || self.tiles.fading() {
            redraw();
        }
    }

    /// Its counters now, for diagnostics
    #[must_use]
    pub fn stats(&self) -> RasterStats {
        let counts = self.tiles.counts(crate::host::now());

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
    pub fn kept_altitudes(&self) -> Option<&isard_layers::relief::kept::KeptAltitudes> {
        self.tiles.kept_altitudes()
    }
}

impl<C> RasterSource<C> {
    /// The relief of `options` (their exaggeration aside: the map's) on `body`, some of its sources read by the
    /// page's `loaders`. The one making of a relief, for the page's engine and the native application
    /// (`map::Map::set_terrain`)
    ///
    /// # Errors
    ///
    /// A relief that cannot be (`presets::resolve`)
    pub fn relief(
        memory: &dyn Gpu,
        options: isard_layers::relief::presets::TerrainOptions,
        body: isard_geodesy::body::Body,
        loaders: Rc<[TileLoader]>,
        cogs: Rc<[Rc<FileGrid>]>,
    ) -> Result<Self, String> {
        let resolved = isard_layers::relief::presets::resolve(&options, &body).map_err(|e| format!("isard: {e}"))?;
        let (min_z, max_z) = terrain_levels(&body, Some(resolved.max_z));
        let source = Self::new(
            memory,
            RasterOptions {
                // Its tiles come from its sources (`Relief::source`), not from a template
                url: String::new(),
                min_z,
                max_z,
                ground: true,
                relief: Some(Relief {
                    options,
                    source: Rc::new(resolved.source),
                    loaders,
                    cogs,
                    credits: resolved.credits,
                }),
                body,
                geoid: terrain_geoid(Some(resolved.geoid), &body),
                size: isard_layers::relief::SIDE as i32,
                loader: None,
                grid: None,
                cog: None,
                blank: Rc::from([]),
            },
            Look {
                opacity: 1.0,
                saturation: 1.0,
                clip: UNCLIPPED,
            },
        );

        Ok(source)
    }

    /// The credits of its models, a relief's
    #[must_use]
    pub fn credits(&self) -> &[String] {
        self.options.relief.as_ref().map_or(&[], |relief| &relief.credits)
    }

    /// Whether it is the relief of these options on `body`, read with these loaders (its COGs are named by its
    /// options): only its exaggeration may change
    #[must_use]
    pub fn is_relief(
        &self,
        options: &isard_layers::relief::presets::TerrainOptions,
        body: &isard_geodesy::body::Body,
        loaders: &[TileLoader],
    ) -> bool {
        self.options.body == *body
            && self
                .options
                .relief
                .as_ref()
                .is_some_and(|relief| relief.options == *options && *relief.loaders == *loaders)
    }
}

impl<C> Drop for RasterSource<C> {
    /// Stops the downloads and frees the decoded images waiting outside the wasm heap
    fn drop(&mut self) {
        self.release();
        self.abort_requests();
    }
}

/// Gives up a request after `ms` (aborted, `timed_out` set) unless it is `done` by then, or, for the answer's timeout,
/// its server `responded`
fn give_up_after(ms: f64, abort: &Abort, (responded, done, timed_out): (Option<&Flag>, &Flag, &Flag)) {
    let (abort, responded, done, timed_out) = (abort.clone(), responded.cloned(), done.clone(), timed_out.clone());

    crate::host::spawn(async move {
        crate::host::sleep(ms).await;
        if !done.get() && !responded.is_some_and(|r| r.get()) {
            timed_out.set(true);
            abort.abort();
        }
    });
}

impl<C> GroundSource for RasterSource<C> {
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

#[cfg(test)]
mod tests {
    use super::*;
    use isard_map::camera::Camera;
    use isard_map::camera::tiles::ReliefTops;
    use isard_rhi::memory::Numbers;

    /// A raster layer on the ground, none of its tiles loaded
    fn source() -> RasterSource<()> {
        let options = RasterOptions {
            url: "https://tiles.test/{z}/{x}/{y}.png".into(),
            min_z: 0,
            max_z: 19,
            ground: true,
            relief: None,
            body: isard_geodesy::body::Body::EARTH,
            geoid: false,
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

        RasterSource::new(&Numbers::default(), options, look)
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
        let abort = Abort::start().expect("an abort");

        // Asked a second time after a cancel: the first request's late failure let go, the second's told
        source.requests.insert(load.node, (2, abort));
        source
            .inbox
            .borrow_mut()
            .push((load.node, 1, tile, Err(Fetch::Transient)));
        source.take_arrivals(10.0);
        assert!(source.tiles.awaits(load.node));
        source
            .inbox
            .borrow_mut()
            .push((load.node, 2, tile, Err(Fetch::Transient)));
        source.take_arrivals(20.0);
        assert!(!source.tiles.awaits(load.node));
    }
}
