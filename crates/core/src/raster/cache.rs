//! The bookkeeping of a raster source: which tile is in which slot of its pool, in least recently used order, which
//! tiles failed, and each frame what to draw (stand-ins included) and what to load. Pure logic, the time given by the
//! caller: tested natively.

use super::data::block_ranges;
use super::{COOLDOWN_MAX_MS, COOLDOWN_MS, COVER_LEVELS, CPU_HEIGHTS, DESCENDANT_LEVELS, RANGE_CELLS};
use crate::view::tiles::{Selected, TileId};
use std::collections::{BTreeSet, HashMap, HashSet, VecDeque};

/// Missing tiles (404) remembered at most: past it, the oldest are forgotten (asked again if wanted again). Browsing
/// the world over a regional source would otherwise remember every tile outside its region
const MAX_MISSING: usize = 1 << 16;
/// Tiles in cooldown remembered before those whose cooldown is over are let go
const MAX_COOLING: usize = 4096;

/// The copy of an elevation tile kept on the CPU, rows from the north
pub struct Coarse {
    /// Altitudes subsampled to `CPU_HEIGHTS`² (the mean of each block)
    pub heights: Box<[f32]>,
    /// Lowest and highest altitude of each block of a `RANGE_CELLS`² grid
    pub ranges: Box<[[f32; 2]]>,
}

impl From<Box<[f32]>> for Coarse {
    /// The subsampled altitudes alone, the ranges of their own blocks (the tests' tiles)
    fn from(heights: Box<[f32]>) -> Self {
        let ranges = block_ranges(&heights, CPU_HEIGHTS);

        Self { heights, ranges }
    }
}

/// A tile held in the pool
struct Loaded {
    slot: u16,
    /// Elevation tiles: their copy on the CPU
    heights: Option<Coarse>,
    /// Last frame it was drawn
    used: u64,
    /// Upload time (ms), for the fade-in
    at: f64,
}

/// What a source gives to one tile of the pass: texture slots and uv rects of the tile and of its stand-in
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Sample {
    /// The tile's own slot and uv rect (or the ancestor standing in for it), None: nothing loaded over it
    pub front: Option<(u16, [f32; 4])>,
    /// The stand-in it fades in over, while `fade < 1`
    pub back: Option<(u16, [f32; 4])>,
    /// Fade-in of `front` over `back`, 0 to 1 (1: done)
    pub fade: f32,
}

impl Sample {
    /// Nothing to show: no slot, no fade
    pub const NONE: Self = Self {
        front: None,
        back: None,
        fade: 1.0,
    };

    /// Appends the 11 floats of a layer of an instance: uv of the tile, uv of the stand-in, both slots (-1: none) and
    /// the fade
    pub fn write(&self, data: &mut Vec<f32>) {
        let uv = |s: Option<(u16, [f32; 4])>| s.map_or([0.0; 4], |(_, uv)| uv);
        let slot = |s: Option<(u16, [f32; 4])>| s.map_or(-1.0, |(slot, _)| f32::from(slot));

        data.extend_from_slice(&uv(self.front));
        data.extend_from_slice(&uv(self.back));
        data.extend_from_slice(&[slot(self.front), slot(self.back), self.fade]);
    }
}

/// Uv rect of `tile` inside `source` (the tile itself or one of its ancestors)
#[must_use]
pub fn crop(tile: TileId, source: TileId) -> [f32; 4] {
    let scale = f64::from(1u32 << (tile.z - source.z).min(31));
    let u0 = (f64::from(tile.x) / scale - f64::from(source.x)) as f32;
    let v0 = (f64::from(tile.y) / scale - f64::from(source.y)) as f32;
    let step = (1.0 / scale) as f32;

    [u0, v0, u0 + step, v0 + step]
}

/// The tile itself if at level `z` or coarser, else its ancestor at level `z`
pub(crate) fn at_most(tile: TileId, z: u8) -> TileId {
    let mut ancestor = tile;

    while ancestor.z > z {
        ancestor = ancestor.parent().unwrap_or(ancestor);
    }

    ancestor
}

/// Result of a slot request (`Cache::install`)
#[derive(Debug, PartialEq, Eq)]
pub enum Install {
    /// The tile goes into this slot, the tile it held before let go if any
    Slot(u16, Option<TileId>),
    /// Already in the pool (a duplicate arrival): installing it again would leak a slot
    Duplicate,
    /// Every slot is held by this frame (drawn, or standing in)
    Full,
}

/// How a frame loads: the camera's state and the loading profile
#[derive(Clone, Copy, Debug, Default)]
pub struct Motion {
    /// During a camera flight, the levels flown through are skipped
    pub flying: bool,
    /// Covered tiles off the screen center wait (the camera moves, foveated loading)
    pub defer_off_center: bool,
}

/// A frame's plan, its buffers kept from frame to frame
#[derive(Default)]
pub struct Plan {
    /// Tiles to draw (stand-ins included), when this source is the base of a pass
    pub tiles: Vec<TileId>,
    /// Tiles to request, in order
    pub missing: Vec<TileId>,
    /// Whether each tile of `missing` is urgent (fetched with a high priority): in view near the screen center, or a
    /// coarse tile covering a hole; the others (off-center, stand-ins of failed tiles, flight destination) are not
    pub urgent: Vec<bool>,
    /// Coarse tiles to request first (nothing covers their area yet)
    cover: Vec<TileId>,
    /// Some tiles wait for the camera to rest
    pub deferred: bool,
}

impl Plan {
    /// A tile to request, urgent or not
    fn want(&mut self, tile: TileId, urgent: bool) {
        self.missing.push(tile);
        self.urgent.push(urgent);
    }
}

/// The tiles of one raster source in the slots of its texture pool: which tile is where, the least recently used
/// first out, and the tiles that failed or are not served
pub struct Cache {
    /// Shallowest zoom of the source's tiles
    pub min_z: u8,
    /// Deepest zoom of the source's tiles: a deeper view shows these stretched
    pub max_z: u8,
    /// Slots of the pool
    capacity: usize,
    slots: HashMap<TileId, Loaded>,
    free: Vec<u16>,
    /// The tiles of the pool by the last frame they were drawn: least recently used first
    lru: BTreeSet<(u64, TileId)>,
    /// Tiles that kept failing: time (ms) they may be asked again, failures so far
    failed: HashMap<TileId, (f64, u32)>,
    /// Tiles not served (404), never asked again while remembered: the order they came in (`MAX_MISSING`)
    missing: HashMap<TileId, u64>,
    missing_order: VecDeque<(u64, TileId)>,
    missing_count: u64,
    /// Tiles of the pool from before the source changed (`make_stale`): drawn until their new image replaces them in
    /// their slot, asked for again meanwhile
    stale: HashSet<TileId>,
}

impl Cache {
    /// An empty cache of `slots` slots (at most `u16::MAX`), for tiles of zoom `min_z` to `max_z`
    #[must_use]
    pub fn new(min_z: u8, max_z: u8, slots: usize) -> Self {
        let slots = slots.min(usize::from(u16::MAX)) as u16;

        Self {
            min_z,
            max_z,
            capacity: usize::from(slots),
            slots: HashMap::new(),
            free: (0..slots).rev().collect(),
            lru: BTreeSet::new(),
            failed: HashMap::new(),
            missing: HashMap::new(),
            missing_order: VecDeque::new(),
            missing_count: 0,
            stale: HashSet::new(),
        }
    }

    /// Whether the tile is in the pool
    #[must_use]
    pub fn contains(&self, tile: TileId) -> bool {
        self.slots.contains_key(&tile)
    }

    /// Whether the tile is in the pool and of the source as it is (not stale)
    #[must_use]
    pub fn is_fresh(&self, tile: TileId) -> bool {
        self.contains(tile) && !self.stale.contains(&tile)
    }

    /// The source changed (another time, another URL): the tiles of the pool kept and drawn, each asked for again
    /// and replaced in its slot as its new image arrives; the failures forgotten
    pub fn make_stale(&mut self) {
        self.stale = self.slots.keys().copied().collect();
        self.failed.clear();
        self.missing.clear();
        self.missing_order.clear();
    }

    /// Tiles in the pool
    #[must_use]
    pub fn len(&self) -> usize {
        self.slots.len()
    }

    /// No tile in the pool
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Tiles in the pool and their slots
    pub fn loaded(&self) -> impl Iterator<Item = (TileId, u16)> + '_ {
        self.slots.iter().map(|(&tile, loaded)| (tile, loaded.slot))
    }

    /// Marks a tile of the pool drawn in `frame`; its slot
    fn touch(&mut self, tile: TileId, frame: u64) -> Option<&Loaded> {
        let loaded = self.slots.get_mut(&tile)?;

        if loaded.used != frame {
            self.lru.remove(&(loaded.used, tile));
            loaded.used = frame;
            self.lru.insert((frame, tile));
        }

        Some(loaded)
    }

    /// A slot for an arrived tile: a free one, else the least recently used one not drawn in `frame`. `heights`: the
    /// coarse copy of an elevation tile; `now`: the upload time (ms)
    pub fn install(&mut self, tile: TileId, heights: Option<Coarse>, frame: u64, now: f64) -> Install {
        if let Some(loaded) = self.slots.get_mut(&tile) {
            // A stale tile's new image, in its own slot (fading in over what stands in for it)
            if self.stale.remove(&tile) {
                loaded.heights = heights;
                loaded.at = now;

                return Install::Slot(loaded.slot, None);
            }

            return Install::Duplicate;
        }

        let Some((slot, evicted)) = self
            .free
            .pop()
            .map(|slot| (slot, None))
            .or_else(|| self.evict(frame).map(|(slot, tile)| (slot, Some(tile))))
        else {
            return Install::Full;
        };

        self.slots.insert(
            tile,
            Loaded {
                slot,
                heights,
                used: frame,
                at: now,
            },
        );
        self.lru.insert((frame, tile));

        Install::Slot(slot, evicted)
    }

    /// Frees the least recently used slot not drawn in the current frame; with the tile it held
    fn evict(&mut self, frame: u64) -> Option<(u16, TileId)> {
        let &(used, tile) = self.lru.first()?;

        if used >= frame {
            return None;
        }
        self.lru.remove(&(used, tile));
        self.stale.remove(&tile);

        self.slots.remove(&tile).map(|loaded| (loaded.slot, tile))
    }

    /// The tile arrived: its failures are forgotten
    pub fn succeeded(&mut self, tile: TileId) {
        self.failed.remove(&tile);
        self.missing.remove(&tile);
    }

    /// No tile there (404): never asked again, while among the last `MAX_MISSING` missing tiles. A stale tile is
    /// dropped from the pool (its old image is not this source's): true then
    pub fn missing(&mut self, tile: TileId) -> bool {
        let dropped = self.stale.remove(&tile) && self.drop_tile(tile);

        self.failed.remove(&tile);
        self.missing_count += 1;
        self.missing.insert(tile, self.missing_count);
        self.missing_order.push_back((self.missing_count, tile));

        while self.missing.len() > MAX_MISSING || self.missing_order.len() > 2 * MAX_MISSING {
            let Some((order, old)) = self.missing_order.pop_front() else {
                break;
            };

            // An entry of a tile marked missing again later (or that arrived since) is stale
            if self.missing.get(&old) == Some(&order) {
                self.missing.remove(&old);
            }
        }

        dropped
    }

    /// Takes a tile out of the pool, its slot freed; whether it was there
    fn drop_tile(&mut self, tile: TileId) -> bool {
        let Some(loaded) = self.slots.remove(&tile) else {
            return false;
        };

        self.lru.remove(&(loaded.used, tile));
        self.free.push(loaded.slot);

        true
    }

    /// A transient error after the retries: asked again after a delay doubled at each new failure; returns that delay
    /// (ms)
    pub fn failed(&mut self, tile: TileId, now: f64) -> f64 {
        if self.failed.len() >= MAX_COOLING {
            // The tiles whose cooldown is over go first: they may be asked again anyway
            self.failed.retain(|_, (until, _)| *until > now);
        }

        let strikes = self.failed.get(&tile).map_or(0, |&(_, strikes)| strikes) + 1;
        let delay = (COOLDOWN_MS * f64::from(1u32 << (strikes - 1).min(8))).min(COOLDOWN_MAX_MS);

        self.failed.insert(tile, (now + delay, strikes));

        delay
    }

    /// Whether the tile failed before (its next request bypasses the HTTP cache)
    #[must_use]
    pub fn failed_before(&self, tile: TileId) -> bool {
        self.failed.contains_key(&tile) || self.missing.contains_key(&tile)
    }

    /// Whether the tile is not to be requested now: not served, or failed and still in its cooldown (`now`, ms)
    #[must_use]
    pub fn is_failed(&self, tile: TileId, now: f64) -> bool {
        self.missing.contains_key(&tile) || self.failed.get(&tile).is_some_and(|&(until, _)| now < until)
    }

    /// Tiles waiting before a new attempt, and tiles not served: the missing ones counted as they come, only the few
    /// in cooldown walked
    #[must_use]
    pub fn failure_counts(&self, now: f64) -> (usize, usize) {
        let cooling = self.failed.values().filter(|(until, _)| *until > now).count();

        (cooling, self.missing.len())
    }

    /// The nearest ancestor of a tile in the pool
    fn loaded_ancestor(&self, tile: TileId) -> Option<TileId> {
        let mut ancestor = tile.parent();

        while let Some(a) = ancestor {
            if self.slots.contains_key(&a) {
                return Some(a);
            }
            ancestor = a.parent();
        }

        None
    }

    /// The nearest ancestor of a tile with its altitudes loaded, and their coarse copy: what goes on where the tile's
    /// coverage stops (`data::fill_no_data`)
    #[must_use]
    pub fn ancestor_heights(&self, tile: TileId) -> Option<(TileId, &[f32])> {
        let mut ancestor = tile.parent();

        while let Some(a) = ancestor {
            if let Some(coarse) = self.slots.get(&a).and_then(|loaded| loaded.heights.as_ref()) {
                return Some((a, &coarse.heights));
            }
            ancestor = a.parent();
        }

        None
    }

    /// Lists the loaded descendants of a tile, down to `levels` levels
    fn push_descendants(&self, tile: TileId, levels: u8, out: &mut Vec<TileId>) {
        if levels == 0 {
            return;
        }

        for child in tile.children() {
            if self.slots.contains_key(&child) {
                out.push(child);
            } else {
                self.push_descendants(child, levels - 1, out);
            }
        }
    }

    /// Marks a tile of the pool as held by `frame` (drawn, or standing in): it is not evicted by this frame's
    /// uploads. Whether the tile is in the pool and was not held yet
    fn hold(&mut self, tile: TileId, frame: u64) -> bool {
        let held = self.slots.get(&tile).is_some_and(|loaded| loaded.used != frame);

        self.touch(tile, frame);

        held
    }

    /// Chooses what to draw and what to load for the tiles `wanted` (by priority) and a flight destination
    /// (`preload`), into `plan`. The tiles the frame relies on (those drawn, their stand-ins) are held in the pool
    /// before the frame's uploads, and only as many tiles are asked for as the pool has room left: a view wanting
    /// more tiles than the pool holds (a tilted view to the horizon over large tiles) keeps its nearest ones and
    /// draws the farthest with their stand-ins for good, instead of evicting and reloading them without end
    pub fn plan(
        &mut self,
        plan: &mut Plan,
        wanted: &[Selected],
        preload: &[TileId],
        frame: u64,
        now: f64,
        motion: Motion,
    ) {
        plan.tiles.clear();
        plan.missing.clear();
        plan.urgent.clear();
        plan.cover.clear();
        plan.deferred = false;

        // Slots held by this frame
        let mut held = 0;

        for selected in wanted {
            let tile = selected.tile;

            if self.hold(tile, frame) {
                held += 1;
                plan.tiles.push(tile);
                // Drawn as it was until its new image replaces it
                if self.stale.contains(&tile) && !self.is_failed(tile, now) {
                    plan.want(tile, selected.central);
                }
                continue;
            }

            let (stand_ins, covered) = self.plan_stand_in(plan, tile, frame, now);

            held += stand_ins;
            self.plan_request(plan, selected, covered, now, motion);
        }
        held += self.plan_preload(plan, preload, frame, now);

        // Coverage first (urgent: holes), then the tiles by priority, then the flight destination; past the room
        // left in the pool, the last ones wait (the farthest tiles, then the destination)
        plan.urgent.splice(0..0, plan.cover.iter().map(|_| true));
        plan.missing.splice(0..0, plan.cover.drain(..));

        let room = self.capacity.saturating_sub(held);

        plan.missing.truncate(room);
        plan.urgent.truncate(room);
    }

    /// What stands in for a wanted tile not loaded: its nearest loaded ancestor (cropped to this tile by `sample`), or
    /// its loaded descendants (zooming out), held in the pool; with neither, a coarse tile to cover the area quickly.
    /// The slots it newly holds, and whether an ancestor covers it
    fn plan_stand_in(&mut self, plan: &mut Plan, tile: TileId, frame: u64, now: f64) -> (usize, bool) {
        let mut held = 0;

        if let Some(ancestor) = self.loaded_ancestor(tile) {
            held += usize::from(self.hold(ancestor, frame));
            plan.tiles.push(tile);

            return (held, true);
        }

        let before = plan.tiles.len();

        self.push_descendants(tile, DESCENDANT_LEVELS, &mut plan.tiles);
        for k in before..plan.tiles.len() {
            held += usize::from(self.hold(plan.tiles[k], frame));
        }
        if plan.tiles.len() == before {
            // Nothing yet: drawn anyway, the other layers of the pass may cover it
            plan.tiles.push(tile);
        }

        // Nothing loaded above: a coarse tile first, to cover the area quickly
        let coarse = at_most(tile, tile.z.saturating_sub(COVER_LEVELS).max(self.min_z));

        if coarse != tile && !self.is_failed(coarse, now) && !plan.cover.contains(&coarse) {
            plan.cover.push(coarse);
        }

        (held, false)
    }

    /// Whether and how a wanted tile not loaded is asked for: skipped during a flight, deferred off the screen center
    /// while the camera moves (when `covered`), its nearest loadable ancestor in its place when it failed
    fn plan_request(&self, plan: &mut Plan, selected: &Selected, covered: bool, now: f64, motion: Motion) {
        let tile = selected.tile;

        // During a flight, the levels flown through are skipped (Cesium's skip LOD): only the coarse coverage
        // and the destination load
        if motion.flying {
            if covered {
                plan.deferred = true;
            } else if tile.z <= self.min_z.saturating_add(COVER_LEVELS) && !self.is_failed(tile, now) {
                // Too coarse to have a coarser cover: the tile itself
                plan.want(tile, true);
            }

            return;
        }
        // While the camera moves, covered tiles off the screen center wait (foveated loading, as in Cesium):
        // the downloads go where the eye is
        if motion.defer_off_center && covered && !selected.central {
            plan.deferred = true;

            return;
        }

        if self.is_failed(tile, now) {
            // No tile here (or it kept failing): its nearest ancestor that can load stands in
            let mut ancestor = tile.parent();

            while let Some(a) = ancestor {
                if a.z < self.min_z || self.slots.contains_key(&a) {
                    break;
                }
                if !self.is_failed(a, now) {
                    plan.want(a, false);
                    break;
                }
                ancestor = a.parent();
            }
        } else {
            plan.want(tile, selected.central);
        }
    }

    /// Destination of a camera flight: loaded after the current view, kept in the pool. The slots it newly holds
    fn plan_preload(&mut self, plan: &mut Plan, preload: &[TileId], frame: u64, now: f64) -> usize {
        let mut held = 0;

        for &tile in preload {
            if self.hold(tile, frame) {
                held += 1;
            } else if !self.slots.contains_key(&tile) && !self.is_failed(tile, now) {
                plan.want(tile, false);
            }
        }

        held
    }

    /// What this source draws on the area of `tile`: its texture (or the deepest level it has, enlarged), with the
    /// stand-in to mix while it fades in; or its nearest loaded ancestor alone. Also whether it is fading in
    pub fn sample(&mut self, tile: TileId, frame: u64, now: f64, fade_ms: f64) -> (Sample, bool) {
        let target = at_most(tile, self.max_z);

        if target.z < self.min_z {
            return (Sample::NONE, false);
        }

        let front = self.touch(target, frame).map(|loaded| {
            let fade = if fade_ms > 0.0 {
                ((now - loaded.at) / fade_ms).clamp(0.0, 1.0)
            } else {
                1.0
            };

            (loaded.slot, fade as f32)
        });

        if let Some((slot, fade)) = front
            && fade >= 1.0
        {
            let sample = Sample {
                front: Some((slot, crop(tile, target))),
                back: None,
                fade,
            };

            return (sample, false);
        }

        let back = self.loaded_ancestor(target).and_then(|ancestor| {
            let slot = self.touch(ancestor, frame)?.slot;

            Some((slot, crop(tile, ancestor)))
        });

        if let Some((slot, fade)) = front {
            let sample = Sample {
                front: Some((slot, crop(tile, target))),
                back,
                fade,
            };

            (sample, true)
        } else {
            let sample = Sample {
                front: back,
                back: None,
                fade: 1.0,
            };

            (sample, false)
        }
    }

    /// Where the altitudes of `tile` are in the pool: offset (2) and scale (1) of the tile in the deepest loaded
    /// elevation tile covering it, and its slot (-1: none yet, flat)
    pub fn heights(&mut self, tile: TileId, frame: u64) -> [f32; 4] {
        // No elevation tile over it: flat
        const NONE: [f32; 4] = [0.0, 0.0, 1.0, -1.0];

        let target = at_most(tile, self.max_z);
        let source = if self.slots.contains_key(&target) {
            Some(target)
        } else {
            self.loaded_ancestor(target)
        };
        let Some(source) = source else {
            return NONE;
        };
        let Some(slot) = self.touch(source, frame).map(|loaded| loaded.slot) else {
            return NONE;
        };
        let [u0, v0, u1, _] = crop(tile, source);

        [u0, v0, u1 - u0, f32::from(slot)]
    }

    /// Lowest and highest altitudes (metres) the ground may take over the Mercator extent `min`..`max`: those of the
    /// blocks of every elevation tile loaded over it (the ground may be drawn from any level), and of the blocks next
    /// to it (the ground is interpolated across them). 0 among them unless a loaded tile holds the whole extent and
    /// its next level's tile: the ground is flat where no tile is loaded, and drawn at most one level coarser
    #[must_use]
    pub fn height_range(&self, min: glam::DVec2, max: glam::DVec2) -> (f32, f32) {
        let cells = RANGE_CELLS as f64;
        let size = (max - min).max_element();
        let mut covered = false;
        let [lo, hi] = self
            .slots
            .iter()
            .filter_map(|(tile, loaded)| Some((tile, loaded.heights.as_ref()?)))
            .fold([f32::INFINITY, f32::NEG_INFINITY], |range, (tile, coarse)| {
                let n = f64::from(1u32 << tile.z);
                let corner = glam::DVec2::new(f64::from(tile.x), f64::from(tile.y));
                // The extent in the tile's units (0 to 1 across it)
                let (start, end) = (min * n - corner, max * n - corner);

                // The extent in the tile's blocks, one more on each side
                let (first, last) = ((start * cells).floor() - 1.0, (end * cells).floor() + 1.0);

                if last.x < 0.0 || last.y < 0.0 || first.x >= cells || first.y >= cells {
                    return range;
                }
                covered |= start.min_element() >= 0.0 && end.max_element() <= 1.0 && 2.0 * size <= 1.0 / n;

                let (first, last) = (first.max(glam::DVec2::ZERO), last.min(glam::DVec2::splat(cells - 1.0)));

                (first.y as usize..=last.y as usize)
                    .flat_map(|y| (first.x as usize..=last.x as usize).map(move |x| y * RANGE_CELLS + x))
                    .filter_map(|k| coarse.ranges.get(k))
                    .fold(range, |[lo, hi], &[l, h]| [lo.min(l), hi.max(h)])
            });

        match (lo.is_finite() && hi.is_finite(), covered) {
            (false, _) => (0.0, 0.0),
            (true, true) => (lo, hi),
            (true, false) => (lo.min(0.0), hi.max(0.0)),
        }
    }

    /// The highest altitude (metres, times `scale`) of each elevation tile loaded, and of each of their ancestors the
    /// highest of those inside it (`ReliefTops`)
    #[must_use]
    pub fn tops(&self, scale: f32) -> HashMap<TileId, f32> {
        let mut tops: HashMap<TileId, f32> = HashMap::new();

        for (&tile, loaded) in &self.slots {
            let Some(coarse) = loaded.heights.as_ref() else {
                continue;
            };
            let high = coarse.ranges.iter().map(|&[_, h]| h).fold(f32::NEG_INFINITY, f32::max) * scale;

            if high.is_finite() {
                for t in std::iter::successors(Some(tile), |t| t.parent()) {
                    let top = tops.entry(t).or_insert(high);

                    *top = top.max(high);
                }
            }
        }

        tops
    }

    /// Altitude (metres) at a Mercator point, from the finest elevation tile loaded there; None if none is
    #[must_use]
    pub fn altitude(&self, m: glam::DVec2) -> Option<f64> {
        if !m.is_finite() {
            return None;
        }

        // Across the antimeridian x wraps around the world (a point of another copy of the world), y stops at the
        // poles
        let m = glam::DVec2::new(m.x.rem_euclid(1.0), m.y).clamp(glam::DVec2::ZERO, glam::DVec2::splat(1.0 - 1e-9));

        for z in (self.min_z..=self.max_z).rev() {
            let n = f64::from(1u32 << z);
            let tile = TileId::new(z, (m.x * n) as u32, (m.y * n) as u32);
            let Some(heights) = self
                .slots
                .get(&tile)
                .and_then(|loaded| loaded.heights.as_ref())
                .map(|coarse| &*coarse.heights)
            else {
                continue;
            };
            return Some(super::data::bilinear(heights, tile, m));
        }

        None
    }
}

/// Plans `frames` frames of a source of 256 slots over the tiles `wanted` and a flight destination, as the engine does:
/// the plan, the first eight tiles asked arriving, every tile drawn sampled. For the benchmarks (`cargo bench -p
/// isard`); returns the tiles drawn in all
#[must_use]
pub fn simulate_plans(wanted: &[Selected], preload: &[TileId], frames: u64) -> usize {
    let mut cache = Cache::new(0, 19, 256);
    let mut plan = Plan::default();
    let mut drawn = 0;

    for frame in 1..=frames {
        let now = frame as f64 * 16.0;

        cache.plan(&mut plan, wanted, preload, frame, now, Motion::default());
        for &tile in plan.missing.iter().take(8) {
            cache.install(tile, None, frame, now);
        }
        for &tile in &plan.tiles {
            let _ = cache.sample(tile, frame, now, 200.0);
        }
        drawn += plan.tiles.len();
    }

    drawn
}

#[cfg(test)]
mod tests;
