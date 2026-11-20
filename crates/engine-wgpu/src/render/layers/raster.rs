//! Raster tiles (WMTS / XYZ in Web Mercator, 256 px tiles): `RasterSource` loads and keeps the tiles of one layer,
//! `RasterPass` draws a stack of up to four layers in a single pass, as in the WebGL2 engine.
//!
//! All the tiles of a source live in one texture array (a fixed pool of slots, recycled least recently used first).
//! Images are decoded by the host (the browser's `createImageBitmap`, off the main thread) and copied straight into
//! their slot, a few per frame so a burst of arrivals never stalls a frame. While a tile loads, its nearest loaded
//! ancestor (or its loaded descendants, when zooming out) stands in. Requests for tiles that left the view are aborted.
//!
//! An elevation source (raw altitudes, in an `R32Float` pool) gives the relief: the vertex shader lifts the grid of every
//! tile by the heights read in it, three levels coarser than the imagery, and a skirt under the tile edges hides the
//! cracks between levels.
//!
//! - `isard_core::raster::cache`: which tile is in which slot, failures, what to draw and load (pure, shared)
//! - `isard_core::raster::data`: the URLs of the tiles, their coarse copy on the CPU (pure, shared); `isard_core::relief`:
//!   the altitudes made ready for the pool
//! - `isard_core::raster::mask`: what a layer's mask leaves of a tile (pure, shared)
//! - `fetch`: the downloads
//! - `mask`: the masks applied in the pools
//! - `pass`: the GPU pass, its shader `ground.wgsl`

pub mod caps;
mod fetch;
mod mask;
mod pass;

pub use mask::MaskPass;

pub use isard_core::relief::{terrain_geoid, terrain_levels};
pub(crate) use pass::empty;
pub use pass::{Clock, RasterPass, VERTEX_BUFFERS};

use crate::host::{Abort, Aborts, CapLoader, DecodedImage, Fetch, TileLoader};
use crate::layer::Loading;
use crate::render::draw::memory::Memory;
use fetch::Pixels;
use glam::DVec2;
use isard_core::draw::gpu::Image;
use isard_core::draw::overlay::TilePool;
use isard_core::raster::cache::{Cache, Install, Motion, Plan, Sample};
use isard_core::raster::mask::{Cover, Mask};
use isard_core::raster::{DESCENDANT_LEVELS, TILE, data};
use isard_core::relief;
use isard_core::view::camera::View;
use isard_core::view::tiles::{self, Selected, TileId};
use mask::Job;
use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet, VecDeque};
use std::rc::Rc;

/// Finest level a raster source accepts (tile coordinates stay within `u32`, `1 << z` too)
pub const MAX_Z: u8 = 30;
/// Texture slots per layer (256 KB each): 256 slots = 64 MB of GPU memory
const SLOTS: usize = 256;
/// GPU memory of the pool of a layer with larger tiles (bytes): its slot count follows, from 96 to `SLOTS`
const POOL_BYTES: usize = 96 << 20;
/// Target size of a tile on screen, CSS pixels: tiles are shown between 181 and 362 px
pub(crate) const TILE_PX: f64 = 362.0;
/// Pauses before the retries of a tile after a transient error (milliseconds; the last attempt has none)
const RETRY_PAUSES_MS: [f64; 3] = [400.0, 800.0, 0.0];
/// Pause of a source's new requests after its server asked for fewer (429, 503; ms)
const THROTTLE_PAUSE_MS: f64 = 1000.0;
/// Requests in flight a throttled source keeps at least
const THROTTLED_REQUESTS: usize = 2;
/// Delay after the camera stops before the deferred (off-center) tiles load (ms)
const REST_MS: f64 = 120.0;

/// A source's requests in flight (`throttle`) halved, at least `THROTTLED_REQUESTS`, and paused a while (a frame asked
/// for at its end): its server throttles, or its link is too slow for `in_flight` requests at once
fn slow_down((throttle, cooldowns): (&mut (usize, f64), &mut Vec<f64>), in_flight: usize, now: f64) {
    *throttle = (
        (throttle.0.min(in_flight) / 2).max(THROTTLED_REQUESTS),
        now + THROTTLE_PAUSE_MS,
    );
    cooldowns.push(THROTTLE_PAUSE_MS);
}

/// Age under which a request no longer needed is let finish rather than aborted (ms)
const STALE_GRACE_MS: f64 = 300.0;
/// Age past which a request its server has not answered is given up as hung (ms): aborted and counted a failure, its
/// tile asked again once cooled down, rather than waiting on a connection that never answers while it holds one of the
/// requests allowed
const ANSWER_TIMEOUT_MS: f64 = 10_000.0;
/// Age past which a request answered is given up all the same (ms): a slow link (a mobile network) brings a tile's
/// body slowly, not never; given up before it, the tile would be asked again and again (and a page's loader likewise)
const BODY_TIMEOUT_MS: f64 = 120_000.0;
/// A frame asked for when a cooldown ends or a request may have hung comes this much later (ms): never before it
const WAKE_MARGIN_MS: f64 = 500.0;
/// Tiles of a flight destination loaded in advance, per layer
const PRELOAD_TILES: usize = 48;
/// The pool's last changes kept (`RasterSource::changed_since`): past them, a reader looks at the whole pool again
const CHANGES: usize = 256;
/// Layers composited in one pass (vertex attributes: 3 per layer + 4, the 16 of WebGL2)
pub const STACK: usize = 4;
/// Floats per instance: plane rect (4), Mercator rect (4), then per layer: uv of the tile (4), uv of its stand-in
/// (4), slots of both and fade (3), and the heights: offset (2), scale (1) and slot (1) in the elevation pool
const INSTANCE: usize = 8 + STACK * 11 + 4;
/// Elevation tiles are chosen this many times larger on screen than imagery tiles: three levels coarser
const ELEVATION_SCALE: f64 = 8.0;

/// Whether a tile is a descendant of a wanted tile close enough to stand in for it (`DESCENDANT_LEVELS`)
fn stands_in_for(tile: TileId, wanted: &HashSet<TileId>) -> bool {
    let mut ancestor = tile.parent();

    for _ in 0..DESCENDANT_LEVELS {
        let Some(tile) = ancestor else {
            return false;
        };

        if wanted.contains(&tile) {
            return true;
        }
        ancestor = tile.parent();
    }

    false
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
    /// 0 to 1
    pub opacity: f32,
    /// 0 (grey) to 1 (as served)
    pub saturation: f32,
    /// Composited on the ground; false: its tiles load as the ground's would, for the 3D layers it is draped on only
    pub ground: bool,
    /// Raw altitudes (`image/x-bil;bits=32`) rather than images: the relief
    pub elevation: bool,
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
    /// The server's blank tiles (a 200 for a place without data: white images past an orthophoto's border), each
    /// its byte length and the FNV-1a 64 of its bytes: such an answer counts as no tile, its ancestor standing in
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
    /// The highest ground of the relief per tile (`tiles::select_lifted`)
    pub relief_tops: isard_core::view::camera::ReliefTops,
}

type Inbox = Rc<RefCell<Vec<(TileId, Result<Pixels, Fetch>)>>>;

/// Counters of the last frame, for diagnostics
#[cfg_attr(
    not(target_arch = "wasm32"),
    expect(dead_code, reason = "read by `stats`, in WebAssembly only")
)]
#[derive(Default, Clone, Copy)]
pub struct RasterStats {
    /// Tiles of the plan (stand-ins included)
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
pub const UNCLIPPED: [f32; 2] = [-1e9, 1e9];

/// A raster source: its tiles in a texture-array pool (`Cache`), their requests and uploads; drawn by the raster
/// pass, or read as the relief
pub struct RasterSource {
    /// What it loads and how it shows (zoom range clamped by `new`)
    pub options: RasterOptions,
    /// The columns of the canvas it shows in (device pixels, from the left): `UNCLIPPED`, or one side of a swipe
    pub clip: [f32; 2],
    pool: wgpu::Texture,
    /// The pool as the pass binds it
    view: wgpu::TextureView,
    /// The pool as the layers over the ground bind it (`TilePool`)
    handle: Image,
    cache: Cache,
    /// Requests in flight: their abort handle, start time (ms) and whether their server answered
    in_flight: HashMap<TileId, (Abort, f64, Rc<Cell<bool>>)>,
    inbox: Inbox,
    /// Arrived, waiting for their upload, and the same tiles as a set
    queue: VecDeque<(TileId, Pixels)>,
    queued: HashSet<TileId>,
    /// Copied into the pool this frame: their images are closed once the frame is submitted (`release`)
    uploaded: Vec<Pixels>,
    /// This frame's plan: tiles to draw when this source is the base of a pass (stand-ins included), tiles to load
    plan: Plan,
    /// Buffers of `prepare`, kept from frame to frame: the tiles wanted (and as the next selection holds to them),
    /// those kept loading (and their ancestors)
    wanted: Vec<Selected>,
    previous: tiles::Previous,
    wanted_set: HashSet<TileId>,
    keep: HashSet<TileId>,
    fading: bool,
    /// A redraw is scheduled for the deferred tiles
    wake: Rc<Cell<bool>>,
    /// Cooldowns begun since the last frame (ms): a frame is asked for at their end, a still map drawing none
    cooldowns: Vec<f64>,
    /// The requests in flight its server takes, and until when it takes none (ms): halved and paused at each request
    /// it throttles (429, 503) and at requests given up as hung (a slow link), one more at each tile it serves, up to
    /// the map's limit (additive increase, multiplicative decrease: the source finds the pace the server and the link
    /// allow instead of retrying into their limit)
    throttle: (usize, f64),
    /// Flight destination: generation and its tiles
    preload: (u64, Vec<TileId>),
    /// Tiles loaded and kept off the view too, as the preload's: the relief round a viewshed's observers
    /// (`set_around`)
    around: Vec<TileId>,
    /// Changes whenever a tile enters the pool (unique across sources): what reads the pool knows when to look again
    generation: u64,
    /// The tiles that entered the pool or left it, with the generation each change made, the latest last
    changes: VecDeque<(u64, TileId)>,
    /// The latest generation of the changes let go from `changes`, at first the source's own: a generation before is
    /// another source's (a relief replaced), whose changes are not known
    forgotten: u64,
    /// Counters of the last frame
    pub stats: RasterStats,
    /// Where it shows (`set_mask`): within polygons, or outside them
    mask: Option<Mask>,
    /// The slots to clear or cut by the mask since the last frame, once their images are copied in (`apply_mask`)
    masking: Vec<Job>,
    /// Its polar caps, where its grid reaches past Web Mercator's tiles (`set_caps`)
    caps: Option<caps::Caps>,
}

/// Source of `RasterSource::generation`
static GENERATION: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

fn next_generation() -> u64 {
    GENERATION.fetch_add(1, std::sync::atomic::Ordering::Relaxed) + 1
}

impl RasterSource {
    /// The GPU memory of its pool (bytes), held from its creation
    #[must_use]
    pub fn pool_bytes(&self) -> usize {
        let size = self.pool.size();

        // Four bytes a texel: RGBA8 or R32Float
        size.width as usize * size.height as usize * size.depth_or_array_layers as usize * 4
    }

    /// Makes the pool (an empty texture array of `slots` tiles) and the cache; nothing is requested before the first frame
    pub fn new(memory: &Memory, mut options: RasterOptions) -> Self {
        let device = memory.device();
        options.max_z = options.max_z.min(MAX_Z);
        options.min_z = options.min_z.min(options.max_z);

        let slots = options.slots();
        // Altitudes are read with textureLoad (R32Float cannot be filtered everywhere); images copied from the
        // decoded bitmaps (a render attachment, as the copy asks)
        let (format, usage, size) = if options.elevation {
            (wgpu::TextureFormat::R32Float, wgpu::TextureUsages::empty(), TILE)
        } else {
            (
                wgpu::TextureFormat::Rgba8Unorm,
                wgpu::TextureUsages::RENDER_ATTACHMENT,
                options.size.max(1),
            )
        };
        let pool = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("raster pool"),
            size: wgpu::Extent3d {
                width: size as u32,
                height: size as u32,
                depth_or_array_layers: crate::render::array_layers(slots as u32),
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format,
            usage: usage | wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        let view = pool.create_view(&wgpu::TextureViewDescriptor {
            dimension: Some(wgpu::TextureViewDimension::D2Array),
            ..Default::default()
        });
        let generation = next_generation();
        let handle = memory.image(view.clone());

        Self {
            clip: UNCLIPPED,
            cache: Cache::new(options.min_z, options.max_z, slots),
            options,
            pool,
            view,
            handle,
            in_flight: HashMap::new(),
            inbox: Rc::default(),
            queue: VecDeque::new(),
            queued: HashSet::new(),
            uploaded: Vec::new(),
            plan: Plan::default(),
            wanted: Vec::new(),
            previous: tiles::Previous::default(),
            wanted_set: HashSet::new(),
            keep: HashSet::new(),
            fading: false,
            wake: Rc::default(),
            cooldowns: Vec::new(),
            throttle: (usize::MAX, 0.0),
            preload: (0, Vec::new()),
            around: Vec::new(),
            generation,
            changes: VecDeque::new(),
            forgotten: generation,
            stats: RasterStats::default(),
            mask: None,
            masking: Vec::new(),
            caps: None,
        }
    }

    /// The loader of its polar caps (`caps::Caps`), none: the globe's color past Web Mercator's tiles
    pub fn set_caps(&mut self, device: &wgpu::Device, loader: Option<CapLoader>) {
        match (&mut self.caps, loader) {
            (Some(caps), Some(loader)) => caps.set_loader(loader),
            (caps, loader) => *caps = loader.map(|loader| caps::Caps::new(device, loader)),
        }
    }

    /// Its polar caps to draw: on the ground, shown
    pub fn caps(&self) -> Option<&caps::Caps> {
        let shows = self.options.ground && self.options.opacity > 0.0;

        self.caps.as_ref().filter(|caps| shows && caps.ready.contains(&true))
    }

    /// Takes the tiles that arrived, uploads a few of them (those of `wanted_set` first)
    fn receive(&mut self, queue: &wgpu::Queue, frame: u64, now: f64, budget_ms: f64) {
        self.take_arrivals(now);
        self.drop_unneeded();
        self.upload_queued(queue, frame, now, budget_ms);
    }

    /// Queues the tiles that arrived; failures go to the cache (missing for good, or cooling down from `now`, ms)
    fn take_arrivals(&mut self, now: f64) {
        for (tile, pixels) in self.inbox.borrow_mut().drain(..) {
            self.in_flight.remove(&tile);

            match pixels {
                Ok(pixels) => {
                    self.cache.succeeded(tile);
                    self.throttle.0 = self.throttle.0.saturating_add(1);

                    if self.queued.insert(tile) {
                        self.queue.push_back((tile, pixels));
                    } else {
                        pixels.close();
                    }
                }
                Err(Fetch::Missing) => {
                    // A stale tile not served any more: gone from the pool, what reads it told
                    if self.cache.missing(tile) {
                        self.generation = next_generation();
                        self.changes.push_back((self.generation, tile));
                    }
                }
                Err(Fetch::Transient) => self.cooldowns.push(self.cache.failed(tile, now)),
                Err(Fetch::Throttled) => {
                    slow_down((&mut self.throttle, &mut self.cooldowns), self.in_flight.len() + 1, now);
                    self.cooldowns.push(self.cache.failed(tile, now));
                }
            }
        }
    }

    /// Drops the queued tiles no longer needed (neither wanted nor kept by `abort_stale`, nor a descendant standing in
    /// for a wanted tile while zooming out): a decoded image may hold 4 MB outside the heap. The tiles of the current
    /// view go first, the others (stand-ins, tiles that left the view) after
    fn drop_unneeded(&mut self) {
        let (wanted, keep, queued) = (&self.wanted_set, &self.keep, &mut self.queued);

        self.queue.retain(|(tile, pixels)| {
            let needed = keep.contains(tile) || stands_in_for(*tile, wanted);

            if !needed {
                queued.remove(tile);
                pixels.close();
            }

            needed
        });
        self.queue
            .make_contiguous()
            .sort_by_key(|(tile, _)| !wanted.contains(tile));
    }

    /// Uploads queued tiles within the frame's time budget (at least one), the rest waits for the next frames
    fn upload_queued(&mut self, queue: &wgpu::Queue, frame: u64, now: f64, budget_ms: f64) {
        let start = crate::host::now();
        let mut uploaded = 0;

        while uploaded == 0 || crate::host::now() - start < budget_ms {
            let Some((tile, mut pixels)) = self.queue.pop_front() else {
                break;
            };

            // Where the relief's coverage stops, its coarser tile goes on
            if let Pixels::Heights(heights) = &mut pixels {
                relief::fill_no_data(heights, tile, self.cache.ancestor_heights(tile));
            }

            uploaded += 1;
            self.upload(queue, tile, &pixels, frame, now);
            // Read when the queue submits the frame: closed after (`release`)
            self.uploaded.push(pixels);
        }
    }

    /// Puts a tile into a slot of the pool (its altitudes subsampled for the CPU too); a duplicate, or a pool whose
    /// every slot this frame holds, lets it go
    fn upload(&mut self, queue: &wgpu::Queue, tile: TileId, pixels: &Pixels, frame: u64, now: f64) {
        let heights = match pixels {
            Pixels::Heights(heights) => Some(data::coarse(heights)),
            Pixels::Image(_) | Pixels::Empty => None,
        };

        self.queued.remove(&tile);

        let slot = match self.cache.install(tile, heights, frame, now) {
            Install::Slot(slot, evicted) => {
                self.generation = next_generation();
                while self.changes.len() + 2 > CHANGES {
                    self.forgotten = self.changes.pop_front().map_or(self.forgotten, |(g, _)| g);
                }
                self.changes
                    .extend(evicted.into_iter().chain([tile]).map(|t| (self.generation, t)));

                slot
            }
            // Already there, or every slot held by this frame: the tile is let go (the plan asks for it again once
            // the pool has room; kept waiting, it would ask for a frame after another)
            Install::Duplicate | Install::Full => return,
        };
        let origin = wgpu::Origin3d {
            x: 0,
            y: 0,
            z: u32::from(slot),
        };

        match pixels {
            Pixels::Image(image) => {
                let size = self.options.size as u32;

                image.copy_into(
                    queue,
                    wgpu::TexelCopyTextureInfo {
                        texture: &self.pool,
                        mip_level: 0,
                        origin,
                        aspect: wgpu::TextureAspect::All,
                    },
                    wgpu::Extent3d {
                        width: size,
                        height: size,
                        depth_or_array_layers: 1,
                    },
                );
                // Left out whole too: an image fetched before the mask changed
                match self.mask.as_ref().map(|m| (m.cover(tile), m.outside)) {
                    Some((Cover::Cut { vertices, counts }, outside)) => self.masking.push(Job::Cut {
                        slot,
                        vertices,
                        counts,
                        outside,
                    }),
                    Some((Cover::Cleared, _)) => self.masking.push(Job::Clear(slot)),
                    Some((Cover::Kept, _)) | None => {}
                }
            }
            Pixels::Empty => self.masking.push(Job::Clear(slot)),
            Pixels::Heights(heights) => queue.write_texture(
                wgpu::TexelCopyTextureInfo {
                    texture: &self.pool,
                    mip_level: 0,
                    origin,
                    aspect: wgpu::TextureAspect::All,
                },
                bytemuck::cast_slice(heights),
                wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(TILE as u32 * 4),
                    rows_per_image: None,
                },
                wgpu::Extent3d {
                    width: TILE as u32,
                    height: TILE as u32,
                    depth_or_array_layers: 1,
                },
            ),
        }
    }

    /// The texture array of the pool, as the pass binds it
    pub fn pool(&self) -> &wgpu::TextureView {
        &self.view
    }

    /// Changes whenever the pool content changes (a tile entered it, maybe in the slot of an evicted one)
    pub fn generation(&self) -> u64 {
        self.generation
    }

    /// The tiles that entered the pool or left it since `generation`; None when not all are known any more (a reader
    /// then looks at the whole pool again)
    pub fn changed_since(&self, generation: u64) -> Option<impl Iterator<Item = TileId> + '_> {
        let first = self.changes.partition_point(|&(g, _)| g <= generation);

        (self.forgotten <= generation).then(|| self.changes.range(first..).map(|&(_, tile)| tile))
    }

    /// Tiles the last frame's view wanted, by priority (the nearest to the eye first)
    pub fn wanted(&self) -> impl Iterator<Item = TileId> + '_ {
        self.wanted.iter().map(|s| s.tile)
    }

    /// Its tiles in `view`, lifted to the relief under them, held to `previous`
    fn select(
        &self,
        view: &View,
        tops: &isard_core::view::camera::ReliefTops,
        previous: &tiles::Previous,
    ) -> Vec<Selected> {
        let zooms = (self.options.min_z, self.options.max_z);

        tiles::select_lifted(view, zooms, self.tile_px(), f64::INFINITY, (tops, previous))
    }

    /// Tiles of the flight destination, computed once per destination
    fn update_preload(&mut self, ctx: &DrawContext) {
        match ctx.preload {
            Some((generation, view)) if generation != self.preload.0 => {
                let tiles = self.select(view, &ctx.relief_tops, &tiles::Previous::default());

                self.preload = (
                    generation,
                    tiles.into_iter().take(PRELOAD_TILES).map(|s| s.tile).collect(),
                );
            }
            Some(_) => {}
            None => {
                self.preload.0 = 0;
                self.preload.1.clear();
            }
        }
    }

    /// Tiles to load and keep off the view too (the relief round a viewshed's observers), after the flight's
    pub fn set_around(&mut self, tiles: Vec<TileId>) {
        self.around = tiles;
    }

    /// Target size of a tile on screen: elevation tiles larger (coarser levels)
    fn tile_px(&self) -> f64 {
        if self.options.elevation {
            TILE_PX * ELEVATION_SCALE
        } else {
            TILE_PX
        }
    }

    /// Starts the download of a tile; `urgent`: with a high fetch priority (else low)
    fn request(&mut self, tile: TileId, urgent: bool, redraw: &Rc<dyn Fn()>, now: f64) {
        let Some(abort) = Abort::start() else {
            return;
        };
        let url = data::tile_url(&self.options.url, tile, &self.options.body);
        let elevation = self
            .options
            .elevation
            .then(|| (self.options.geoid, relief::no_data(&self.options.body)));
        let size = self.options.size as u32;
        let loader = self.options.loader.clone();
        let blank = Rc::clone(&self.options.blank);
        // A tile that failed before is fetched past the HTTP cache (it may hold the error)
        let retried = self.cache.failed_before(tile);

        // A page's loader answers at once: only its whole time counts
        let responded = Rc::new(Cell::new(loader.is_some()));

        self.in_flight.insert(tile, (abort.clone(), now, responded.clone()));

        let inbox = self.inbox.clone();
        let redraw = redraw.clone();
        // Frames once the request may have hung, for `abort_stale` to give it up: a still map draws no other
        let answered = Rc::new(Cell::new(false));

        redraw_in(ANSWER_TIMEOUT_MS, &redraw, Some(answered.clone()));
        redraw_in(BODY_TIMEOUT_MS, &redraw, Some(answered.clone()));
        crate::host::spawn(async move {
            // Transient errors (network, rate limit, server) are retried; "no tile here" is final
            let mut pixels = Err(Fetch::Transient);

            for (attempt, pause) in RETRY_PAUSES_MS.iter().enumerate() {
                let fetched = fetch::attempt(&fetch::Attempt {
                    tile,
                    url: &url,
                    loader: loader.as_ref(),
                    elevation,
                    image: (size, &blank),
                    abort: &abort,
                    responded: &responded,
                    reload: retried || attempt > 0,
                    urgent,
                })
                .await;

                match fetched {
                    Ok(fetched) => {
                        pixels = Ok(fetched);
                        break;
                    }
                    Err(Fetch::Missing) => {
                        pixels = Err(Fetch::Missing);
                        break;
                    }
                    // Throttled: not asked again now, the source slowing down first
                    Err(Fetch::Throttled) => {
                        pixels = Err(Fetch::Throttled);
                        break;
                    }
                    Err(Fetch::Transient) if attempt + 1 < RETRY_PAUSES_MS.len() && !abort.aborted() => {
                        crate::host::sleep(*pause).await;
                    }
                    Err(Fetch::Transient) => {}
                }

                if abort.aborted() {
                    break;
                }
            }

            answered.set(true);
            // An aborted tile was already forgotten (or its source dropped); it is not a failure
            if !abort.aborted() {
                inbox.borrow_mut().push((tile, pixels));
                redraw();
            } else if let Ok(pixels) = pixels {
                pixels.close();
            }
        });
    }

    /// Aborts the requests of tiles no longer needed: neither wanted nor an ancestor of a wanted tile (ancestors
    /// stand in while zooming in). A request younger than `STALE_GRACE_MS` is let finish: while the camera moves, the
    /// tiles of a frame are often gone by the next one, and aborting them at once fired hundreds of requests a second
    /// that never completed (a burden for the server, and Firefox queued the next ones behind them). A request older
    /// than `ANSWER_TIMEOUT_MS` unanswered, or `BODY_TIMEOUT_MS` answered, is aborted even for a wanted tile, and that
    /// tile counted a failure
    fn abort_stale(&mut self, now: f64) {
        self.keep.clear();
        for &tile in &self.wanted_set {
            let mut ancestor = Some(tile);

            while let Some(tile) = ancestor {
                if !self.keep.insert(tile) {
                    break;
                }
                ancestor = tile.parent();
            }
        }

        let keep = &self.keep;
        let in_flight = self.in_flight.len();
        let mut hung = Vec::new();

        self.in_flight.retain(|tile, (controller, started, responded)| {
            let age = now - *started;
            let limit = if responded.get() {
                BODY_TIMEOUT_MS
            } else {
                ANSWER_TIMEOUT_MS
            };
            let kept = (keep.contains(tile) || age < STALE_GRACE_MS) && age < limit;

            if !kept {
                controller.abort();
            }
            if age >= limit {
                hung.push(*tile);
            }

            kept
        });
        // Requests that outlast the timeout share a link too slow for as many at once (a slow mobile network): fewer
        // asked, each served sooner, rather than all given up and asked again forever
        if !hung.is_empty() {
            slow_down((&mut self.throttle, &mut self.cooldowns), in_flight, now);
        }
        // Cooling down, then asked again past the HTTP cache
        for tile in hung {
            self.cooldowns.push(self.cache.failed(tile, now));
        }
    }

    /// Loads what the view needs and lists the tiles to draw (`plan.tiles`); returns true while tiles are loading
    /// or waiting for their upload
    pub fn prepare(&mut self, queue: &wgpu::Queue, ctx: &DrawContext) -> bool {
        let (view, frame, redraw, now) = (ctx.view, ctx.frame, ctx.redraw, ctx.now);

        if let Some(caps) = &mut self.caps {
            caps.prepare(
                queue,
                view.globe.factor,
                [self.options.opacity, self.options.saturation],
                redraw,
            );
        }

        self.wanted = self.select(view, &ctx.relief_tops, &self.previous);
        self.previous.hold(self.wanted.iter().map(|s| s.tile));
        self.update_preload(ctx);
        self.wanted_set.clear();
        self.wanted_set.extend(self.wanted.iter().map(|s| s.tile));
        self.wanted_set.extend(self.preload.1.iter().copied());
        self.wanted_set.extend(self.around.iter().copied());
        // The tiles kept first (`keep`), which the arrivals not needed any more are checked against
        self.abort_stale(now);
        self.fading = false;

        let motion = Motion {
            flying: ctx.loading.skip_levels_in_flight && ctx.moving && ctx.preload.is_some(),
            defer_off_center: ctx.loading.defer_off_center && ctx.moving,
        };

        // The plan before the uploads: the tiles it relies on are held, the uploads take the other slots
        self.cache.plan(
            &mut self.plan,
            &self.wanted,
            &[&self.preload.1[..], &self.around].concat(),
            frame,
            now,
            motion,
        );
        self.receive(queue, frame, now, ctx.loading.upload_budget_ms);
        // The deferred tiles load once the camera rests
        if self.plan.deferred && !self.wake.get() {
            self.wake.set(true);

            let (wake, redraw) = (self.wake.clone(), redraw.clone());

            crate::host::spawn(async move {
                crate::host::sleep(REST_MS).await;
                wake.set(false);
                redraw();
            });
        }

        // Coverage first, then the tiles by priority, then the flight destination
        let (missing, urgent) = (
            std::mem::take(&mut self.plan.missing),
            std::mem::take(&mut self.plan.urgent),
        );

        // Within what the server takes (`throttle`), none while it is paused
        if now >= self.throttle.1 {
            let limit = ctx.loading.raster_requests.min(self.throttle.0);

            self.request_all(&missing, &urgent, redraw, limit, now);
        }
        (self.plan.missing, self.plan.urgent) = (missing, urgent);
        // The tiles that failed asked again once cooled down, the camera still or not
        for ms in self.cooldowns.drain(..) {
            redraw_in(ms, redraw, None);
        }

        let (cooling, missing) = self.cache.failure_counts(now);

        self.stats = RasterStats {
            drawn: self.plan.tiles.len(),
            loaded: self.cache.len(),
            in_flight: self.in_flight.len(),
            queued: self.queue.len(),
            stand_ins: self.plan.tiles.iter().filter(|&&t| !self.cache.contains(t)).count(),
            cooling,
            missing,
        };

        !self.in_flight.is_empty() || !self.queue.is_empty()
    }

    /// Shows the layer within the mask's polygons only, or outside them (None: everywhere); its tiles loaded again
    pub fn set_mask(&mut self, mask: Option<Mask>) {
        self.mask = mask;
        self.forget_tiles();
    }

    /// Loads its tiles from another URL template or loader (another time of a series): the tiles of the pool drawn
    /// until each one's new image replaces it, the requests of the old source given up
    pub fn set_source(&mut self, url: String, loader: Option<TileLoader>) {
        self.options.url = url;
        self.options.loader = loader;
        self.abort_requests();
        // The images that arrived from the old source, not uploaded
        self.close_inbox();
        self.cache.make_stale();
    }

    /// Clears or cuts the slots the mask changed since the last frame, after their copies (`pass` made with the
    /// first)
    pub fn apply_mask(&mut self, pass: &mut Option<MaskPass>, gpu: (&wgpu::Device, &wgpu::Queue)) {
        if self.masking.is_empty() {
            return;
        }

        let jobs = std::mem::take(&mut self.masking);

        pass.get_or_insert_with(|| MaskPass::new(gpu.0))
            .apply(gpu, &self.pool, self.options.size as u32, &jobs);
    }

    /// Forgets every tile, those loading and those waiting for their upload: the pool is read again from nothing
    fn forget_tiles(&mut self) {
        self.abort_requests();
        self.masking.clear();
        self.cache = Cache::new(self.options.min_z, self.options.max_z, self.options.slots());
        // What reads the pool looks at it again whole
        self.generation = next_generation();
        self.forgotten = self.generation;
        self.changes.clear();
    }

    /// Aborts the requests in flight and drops the tiles waiting for their upload, their images freed
    fn abort_requests(&mut self) {
        for (controller, ..) in self.in_flight.drain().map(|(_, request)| request) {
            controller.abort();
        }
        for (_, pixels) in self.queue.drain(..) {
            pixels.close();
        }
        self.queued.clear();
    }

    /// Frees the images arrived and not yet taken (`take_arrivals`)
    fn close_inbox(&self) {
        for (_, pixels) in self.inbox.borrow_mut().drain(..) {
            if let Ok(pixels) = pixels {
                pixels.close();
            }
        }
    }

    /// Frees the images copied into the pool this frame, once the frame is submitted (the copies read them then)
    pub fn release(&mut self) {
        for pixels in self.uploaded.drain(..) {
            pixels.close();
        }
        if let Some(caps) = &mut self.caps {
            caps.release();
        }
    }

    /// After the pass: asks for the next frame while uploads wait or tiles fade in
    pub fn finish(&self, redraw: &Rc<dyn Fn()>) {
        if !self.queue.is_empty() || self.fading {
            redraw();
        }
    }

    /// What this source draws on the area of `tile` (see `Cache::sample`)
    fn sample(&mut self, tile: TileId, frame: u64, now: f64, fade_ms: f64) -> Sample {
        let (sample, fading) = self.cache.sample(tile, frame, now, fade_ms);

        self.fading |= fading;

        sample
    }

    /// Where the altitudes of `tile` are in the pool (see `Cache::heights`)
    pub fn heights(&mut self, tile: TileId, frame: u64) -> [f32; 4] {
        self.cache.heights(tile, frame)
    }

    /// The lowest and highest altitudes (metres) the loaded elevation tiles give over a Mercator extent
    pub fn height_range(&self, min: glam::DVec2, max: glam::DVec2) -> (f32, f32) {
        self.cache.height_range(min, max)
    }

    /// The highest altitude of each elevation tile loaded and of their ancestors, times `scale` (`Cache::tops`)
    pub fn tops(&self, scale: f32) -> std::collections::HashMap<isard_core::view::tiles::TileId, f32> {
        self.cache.tops(scale)
    }

    /// Altitude (metres) at a Mercator point, from the finest elevation tile loaded there; None if none is
    pub fn altitude(&self, m: glam::DVec2) -> Option<f64> {
        self.cache.altitude(m)
    }

    /// Starts the requests, in order, within the in-flight limit; `urgent`: which ones get a high fetch priority
    fn request_all(&mut self, tiles: &[TileId], urgent: &[bool], redraw: &Rc<dyn Fn()>, max_requests: usize, now: f64) {
        for (index, &tile) in tiles.iter().enumerate() {
            if self.in_flight.len() >= max_requests {
                break;
            }

            // Neither loading, nor arrived and waiting for its upload, nor uploaded since the plan
            if self.in_flight.contains_key(&tile) || self.queued.contains(&tile) || self.cache.is_fresh(tile) {
                continue;
            }
            // Left out by the mask: cleared in its slot by the next frame, never fetched
            if self.mask.as_ref().is_some_and(|m| m.cover(tile) == Cover::Cleared) {
                self.queued.insert(tile);
                self.queue.push_back((tile, Pixels::Empty));
                redraw();
                continue;
            }
            self.request(tile, urgent.get(index).copied().unwrap_or(false), redraw, now);
        }
    }
}

impl Drop for RasterSource {
    /// Stops the downloads and frees the decoded images waiting outside the wasm heap
    fn drop(&mut self) {
        for (controller, ..) in self.in_flight.values() {
            controller.abort();
        }
        self.release();
        for (_, pixels) in self.queue.drain(..) {
            pixels.close();
        }
        self.close_inbox();
    }
}

/// Asks for a frame in `ms` (and `WAKE_MARGIN_MS`), unless `done` is set by then: a still map draws none of its own
fn redraw_in(ms: f64, redraw: &Rc<dyn Fn()>, done: Option<Rc<Cell<bool>>>) {
    let redraw = redraw.clone();

    crate::host::spawn(async move {
        crate::host::sleep(ms + WAKE_MARGIN_MS).await;
        if !done.is_some_and(|d| d.get()) {
            redraw();
        }
    });
}

impl TilePool for RasterSource {
    fn generation(&self) -> u64 {
        self.generation
    }

    fn changed_outside(&self, generation: u64, (min, max): (DVec2, DVec2)) -> Option<bool> {
        self.changed_since(generation).map(|mut tiles| {
            tiles.all(|tile| {
                let (tile_min, tile_max) = tile.bounds();

                tile_min.x > max.x || tile_min.y > max.y || tile_max.x < min.x || tile_max.y < min.y
            })
        })
    }

    fn loaded(&self) -> Box<dyn Iterator<Item = (TileId, u16)> + '_> {
        Box::new(self.cache.loaded())
    }

    fn max_z(&self) -> u8 {
        self.options.max_z
    }

    fn strength(&self) -> [f32; 2] {
        [self.options.opacity, self.options.saturation]
    }

    fn pool(&self) -> &Image {
        &self.handle
    }

    fn height_range(&self, min: glam::DVec2, max: glam::DVec2) -> (f32, f32) {
        RasterSource::height_range(self, min, max)
    }
}
