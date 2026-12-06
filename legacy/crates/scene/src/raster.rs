//! A raster source's tiles without a GPU nor a network: its pool (an array of the GPU's memory, a tile a slot,
//! `Gpu::array`), which tile is in which slot and what each frame draws and loads (the core's `Cache` and `Plan`), the
//! tiles its view wants (held from frame to frame), the changes of its pool what reads it is told of, how it shows.
//! The host's requests, arrivals and image copies are the backend's (`isard-wgpu`'s `RasterSource`); an elevation
//! tile's altitudes are written here, through the GPU's memory (`install_heights`). Drawn by the ground (`GroundSource`)
//! and read over the ground (`TilePool`); as the relief, its altitudes under a point and its tops lift what is drawn.

pub mod mask;

use crate::ground::{Clock, GroundSource, Look, TILE_PX};
use glam::DVec2;
use isard_core::draw::overlay::TilePool;
use isard_core::raster::cache::{Cache, Coarse, Install, Motion, Plan, Sample};
use isard_core::raster::{TILE, data};
use isard_core::view::tiles::{self, Selected};
use isard_map::camera::View;
use isard_map::camera::tiles::ReliefTops;
use isard_map::camera::tiles::TileId;
use isard_rhi::memory::{ArrayFormat, Gpu, Image};
use std::collections::{HashMap, HashSet, VecDeque};

/// Elevation tiles are chosen this many times larger on screen than imagery tiles: three levels coarser
const ELEVATION_SCALE: f64 = 8.0;
/// The pool's last changes kept (`changed_since`): past them, a reader looks at the whole pool again
const CHANGES: usize = 256;

/// Source of `RasterTiles::generation`: unique across sources (a relief replaced is another's)
static GENERATION: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

fn next_generation() -> u64 {
    GENERATION.fetch_add(1, std::sync::atomic::Ordering::Relaxed) + 1
}

/// What a source is: its levels, its slots, its tiles' side and whether they are altitudes (the relief)
#[derive(Clone, Copy, Debug)]
pub struct Kind {
    /// Its shallowest and deepest levels
    pub zooms: (u8, u8),
    /// The slots of its pool
    pub slots: usize,
    /// Its tiles' side (texels; altitudes are `TILE`)
    pub side: u32,
    /// Altitudes (`R32Float`) rather than colors
    pub elevation: bool,
}

/// A raster source's tiles: its pool, its cache and plan, the tiles wanted, the changes of its pool, its look
pub struct RasterTiles {
    /// How it shows: its opacity, saturation and the canvas's columns it shows in
    pub look: Look,
    kind: Kind,
    pool: Image,
    /// Its mask's jobs in its pool's slots (`mask`)
    masks: mask::MaskJobs,
    cache: Cache,
    /// This frame's plan: the tiles to draw (stand-ins included), to load
    plan: Plan,
    /// The tiles wanted this frame (and as the next selection holds to them), with the others kept loading
    wanted: Vec<Selected>,
    previous: tiles::Previous,
    wanted_set: HashSet<TileId>,
    /// A tile drawn this frame fades in
    fading: bool,
    /// Changes whenever a tile enters the pool, and the changes kept (the latest last); the latest let go
    generation: u64,
    changes: VecDeque<(u64, TileId)>,
    forgotten: u64,
}

impl RasterTiles {
    /// Its pool made in `gpu`'s memory, nothing loaded
    ///
    /// # Errors
    ///
    /// A pool past the GPU's arrays
    pub fn new(gpu: &dyn Gpu, kind: Kind, look: Look) -> Result<Self, String> {
        let format = if kind.elevation {
            ArrayFormat::R32Float
        } else {
            ArrayFormat::Rgba8
        };
        let side = if kind.elevation { TILE as u32 } else { kind.side.max(1) };
        let pool = gpu.array(format, side, kind.slots as u32)?;
        let generation = next_generation();

        Ok(Self {
            masks: mask::MaskJobs::default(),
            look,
            kind,
            pool,
            cache: Cache::new(kind.zooms.0, kind.zooms.1, kind.slots),
            plan: Plan::default(),
            wanted: Vec::new(),
            previous: tiles::Previous::default(),
            wanted_set: HashSet::new(),
            fading: false,
            generation,
            changes: VecDeque::new(),
            forgotten: generation,
        })
    }

    /// What it is
    #[must_use]
    pub fn kind(&self) -> Kind {
        self.kind
    }

    /// Its pool
    #[must_use]
    pub fn pool(&self) -> &Image {
        &self.pool
    }

    /// Its mask's jobs, queued as its tiles are copied in (`mask::MaskJobs::push`)
    pub fn masks_mut(&mut self) -> &mut mask::MaskJobs {
        &mut self.masks
    }

    /// Its mask's lists of the frame and what they name, as the backend draws them into its pool
    #[must_use]
    pub fn masking(&self) -> mask::Masking<'_> {
        mask::Masking {
            jobs: &self.masks,
            pool: &self.pool,
        }
    }

    /// The core's bookkeeping of its slots: its failures, its stale tiles (the backend's requests)
    #[must_use]
    pub fn cache(&self) -> &Cache {
        &self.cache
    }

    /// The same, to tell it what the requests found
    pub fn cache_mut(&mut self) -> &mut Cache {
        &mut self.cache
    }

    /// This frame's plan (`plan`)
    #[must_use]
    pub fn plan(&self) -> &Plan {
        &self.plan
    }

    /// The same, the backend taking the tiles to request
    pub fn plan_mut(&mut self) -> &mut Plan {
        &mut self.plan
    }

    /// Target size of a tile on screen: elevation tiles larger (coarser levels)
    fn tile_px(&self) -> f64 {
        if self.kind.elevation {
            TILE_PX * ELEVATION_SCALE
        } else {
            TILE_PX
        }
    }

    /// Its tiles in `view`, lifted to the relief under them (`tops`), held to `previous`
    #[must_use]
    pub fn select(&self, view: &View, tops: &ReliefTops, previous: &tiles::Previous) -> Vec<Selected> {
        tiles::select_lifted(view, self.kind.zooms, self.tile_px(), f64::INFINITY, (tops, previous))
    }

    /// The tiles `view` wants (held to the last frame's), with `kept`'s loaded too (a flight's destination, the relief
    /// round a viewshed's observers)
    pub fn want(&mut self, view: &View, tops: &ReliefTops, kept: &[TileId]) {
        self.wanted = self.select(view, tops, &self.previous);
        self.previous.hold(self.wanted.iter().map(|s| s.tile));
        self.wanted_set.clear();
        self.wanted_set.extend(self.wanted.iter().map(|s| s.tile));
        self.wanted_set.extend(kept.iter().copied());
        self.fading = false;
    }

    /// The tiles wanted this frame, by priority (the nearest to the eye first)
    pub fn wanted(&self) -> impl Iterator<Item = TileId> + '_ {
        self.wanted.iter().map(|s| s.tile)
    }

    /// Those, with the others kept loading
    #[must_use]
    pub fn wanted_set(&self) -> &HashSet<TileId> {
        &self.wanted_set
    }

    /// This frame's plan (`Cache::plan`): what it draws and loads, `kept` loaded too, before the uploads (the tiles it
    /// relies on held)
    pub fn plan_frame(&mut self, kept: &[TileId], (frame, now): (u64, f64), motion: Motion) {
        self.cache.plan(&mut self.plan, &self.wanted, kept, frame, now, motion);
    }

    /// Puts `tile` into a slot of its pool (its altitudes' coarse copy kept for the CPU), the change told; its slot,
    /// none for a duplicate or a pool whose every slot this frame holds (the plan asks for it again)
    pub fn install(&mut self, tile: TileId, heights: Option<Coarse>, frame: u64, now: f64) -> Option<u16> {
        match self.cache.install(tile, heights, frame, now) {
            Install::Slot(slot, evicted) => {
                self.generation = next_generation();
                while self.changes.len() + 2 > CHANGES {
                    self.forgotten = self.changes.pop_front().map_or(self.forgotten, |(g, _)| g);
                }
                self.changes
                    .extend(evicted.into_iter().chain([tile]).map(|t| (self.generation, t)));

                Some(slot)
            }
            Install::Duplicate | Install::Full => None,
        }
    }

    /// An elevation tile's altitudes (`TILE`², rows from the north, its no-data filled by the relief's trade:
    /// `isard_core::relief::fill_no_data`) into its pool through `gpu`, their coarse copy kept for the CPU; whether it
    /// went in
    pub fn install_heights(&mut self, gpu: &dyn Gpu, tile: TileId, heights: &[f32], (frame, now): (u64, f64)) -> bool {
        let Some(slot) = self.install(tile, Some(data::coarse(heights)), frame, now) else {
            return false;
        };

        gpu.write_array(&self.pool, u32::from(slot), bytemuck::cast_slice(heights));

        true
    }

    /// A tile not served any more: gone from its pool, what reads it told
    pub fn missing(&mut self, tile: TileId) {
        if self.cache.missing(tile) {
            self.generation = next_generation();
            self.changes.push_back((self.generation, tile));
        }
    }

    /// Forgets every tile: the pool read again from nothing
    pub fn forget(&mut self) {
        self.cache = Cache::new(self.kind.zooms.0, self.kind.zooms.1, self.kind.slots);
        self.generation = next_generation();
        self.forgotten = self.generation;
        self.changes.clear();
    }

    /// Whether a tile drawn this frame fades in (a frame more asked for)
    #[must_use]
    pub fn fading(&self) -> bool {
        self.fading
    }

    /// Changes whenever its pool's content changes (a tile entered it, maybe in the slot of an evicted one)
    #[must_use]
    pub fn generation(&self) -> u64 {
        self.generation
    }

    /// The tiles that entered the pool or left it since `generation`; None when not all are known any more (a reader
    /// then looks at the whole pool again)
    #[must_use]
    pub fn changed_since(&self, generation: u64) -> Option<impl Iterator<Item = TileId> + '_> {
        let first = self.changes.partition_point(|&(g, _)| g <= generation);

        (self.forgotten <= generation).then(|| self.changes.range(first..).map(|&(_, tile)| tile))
    }

    /// The highest altitude of each elevation tile loaded and of their ancestors, times `scale` (`Cache::tops`): what
    /// lifts the tiles' selection over the relief
    #[must_use]
    pub fn tops(&self, scale: f32) -> HashMap<TileId, f32> {
        self.cache.tops(scale)
    }

    /// Altitude (metres) at a Mercator point, from the finest elevation tile loaded there; None if none is
    #[must_use]
    pub fn altitude(&self, m: DVec2) -> Option<f64> {
        self.cache.altitude(m)
    }
}

impl GroundSource for RasterTiles {
    fn tiles(&self) -> &[TileId] {
        &self.plan.tiles
    }

    fn look(&self) -> Look {
        self.look
    }

    /// What it draws on the area of `tile` (see `Cache::sample`), a frame asked for while it fades in
    fn sample(&mut self, tile: TileId, clock: Clock) -> Sample {
        let (sample, fading) = self.cache.sample(tile, clock.frame, clock.now, clock.fade_ms);

        self.fading |= fading;

        sample
    }

    fn heights(&mut self, tile: TileId, frame: u64) -> [f32; 4] {
        self.cache.heights(tile, frame)
    }
}

impl TilePool for RasterTiles {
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
        self.kind.zooms.1
    }

    fn strength(&self) -> [f32; 2] {
        [self.look.opacity, self.look.saturation]
    }

    fn pool(&self) -> &Image {
        &self.pool
    }

    fn height_range(&self, min: DVec2, max: DVec2) -> (f32, f32) {
        self.cache.height_range(min, max)
    }

    fn altitude(&self, m: DVec2) -> Option<f64> {
        Self::altitude(self, m)
    }
}
