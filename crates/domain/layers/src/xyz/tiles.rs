//! A raster source's tiles without a network: its tree streamed by the view (`isard_graphic_engine::streaming` over
//! `isard_map::ground::pyramid::XyzSource`, each loaded tile's content its slot), its pool in the GPU's memory
//! (`renderer::pages::Pool`), the tiles the ground draws it over this frame, how it shows. The relief's altitudes kept
//! on the CPU are the relief's (`isard_map::ground::kept`). The host's requests, arrivals and image copies are the
//! raster layer's (`RasterLayer`), which hands over each tile as it arrives (`install`,
//! `install_heights`). Drawn by the ground (`GroundSource`) and read over the ground (`pages`); as the relief, its
//! altitudes under a point and its tops lift what is drawn.

use glam::{DMat4, DVec2};
use isard_graphic_engine::renderer::ground::{Clock, GroundSource, Look};
use isard_graphic_engine::renderer::pages::slots;
use isard_graphic_engine::renderer::pages::{self, Pool, Sample, SourcePages, Tile};
use isard_graphic_engine::streaming::{
    COVER_LEVELS, Counts, Load, Measure, Motion, Policy, REPLACING_LEVELS, Streaming, View as StreamView,
};
use isard_map::camera::View;
use isard_map::camera::tiles::key_tile;
use isard_map::camera::tiles::{ReliefTops, StreamedTiles, TileId, TileMeasure};
use isard_map::ground::kept::{KeptAltitudes, kept_tile};
use isard_map::ground::pyramid::TILE;
use isard_map::ground::pyramid::{RASTER_PIXELS, XyzSource};
use isard_rhi::memory::{ArrayFormat, Gpu, Image};
use std::collections::HashSet;

/// An elevation tile is refined once it covers more than this on screen (CSS pixels): eight times an image's, three
/// levels coarser, as a 16 × 16 mesh of a tile shows no more of the relief than that
const ALTITUDES_PIXELS: f64 = RASTER_PIXELS * 8.0;
/// Tiles of a flight's destination loaded ahead, per source
pub const DESTINATION_TILES: usize = 48;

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

/// A raster source's tiles: its tree and their slots, its pool, the relief's altitudes on the CPU, the tiles the ground
/// draws it over, its look
pub struct RasterTiles {
    /// How it shows: its opacity, saturation and the canvas's columns it shows in
    pub look: Look,
    kind: Kind,
    source: XyzSource,
    /// The tree, each loaded tile's content its slot in `pool`
    stream: Streaming<u16>,
    pool: Pool,
    /// The relief's altitudes on the CPU (elevation sources)
    heights: Option<KeptAltitudes>,
    /// What is left to draw into its pool's slots: its tiles reprojected, cut, cleared
    slot_jobs: slots::SlotJobs,
    /// The view (its matrix, center and scale: a zoom about the center keeps the matrix of the local frame) and the
    /// relief's tops the last traversal saw: the next one runs only if either changed
    seen: Option<((DMat4, DVec2, f64), ReliefTops)>,
    /// The tiles the ground draws it over this frame (`GroundSource::tiles`)
    tiles: Vec<Tile>,
    /// A tile drawn this frame fades in
    fading: bool,
    /// The requests to make and cancel not taken yet (`take_requests`)
    asked: Vec<(Load, TileId)>,
    cancelled: Vec<u32>,
}

impl RasterTiles {
    /// Its pool made in `gpu`'s memory, nothing loaded
    ///
    /// # Errors
    ///
    /// A pool past the GPU's arrays
    pub fn new(gpu: &dyn Gpu, kind: Kind, look: Look) -> Result<Self, String> {
        let (format, side) = if kind.elevation {
            (ArrayFormat::R32Float, TILE as u32)
        } else {
            (ArrayFormat::Rgba8, kind.side.max(1))
        };
        let pool = Pool::new(gpu, format, side, kind.slots)?;
        let mut stream = Streaming::new(glam::DVec3::ZERO, 1.0, usize::MAX);

        stream.policy = Policy {
            max_contents: pool.slots(),
            cover_levels: COVER_LEVELS,
            replacing_levels: REPLACING_LEVELS,
            throttle: true,
            keep: true,
            skip_flown_levels: true,
            ..Policy::default()
        };

        Ok(Self {
            slot_jobs: slots::SlotJobs::default(),
            look,
            kind,
            source: XyzSource {
                first_level: kind.zooms.0,
                deepest: kind.zooms.1,
                refine_pixels: if kind.elevation {
                    ALTITUDES_PIXELS
                } else {
                    RASTER_PIXELS
                },
            },
            stream,
            pool,
            heights: kind.elevation.then(|| KeptAltitudes::new(kind.zooms.0, kind.zooms.1)),
            seen: None,
            tiles: Vec::new(),
            fading: false,
            asked: Vec::new(),
            cancelled: Vec::new(),
        })
    }

    /// What it is
    #[must_use]
    pub fn kind(&self) -> Kind {
        self.kind
    }

    /// Its pool's images
    #[must_use]
    pub fn pool(&self) -> &Image {
        self.pool.image()
    }

    /// Its pages, as a layer over the ground reads them (the relief under it, a raster draped on it)
    #[must_use]
    pub fn pages(&self) -> SourcePages<'_> {
        SourcePages {
            pool: &self.pool,
            max_z: self.kind.zooms.1,
            strength: [self.look.opacity, self.look.saturation],
        }
    }

    /// What is left to draw into its pool's slots, queued as its tiles are copied in (`slots::SlotJobs::push`)
    pub fn slot_jobs_mut(&mut self) -> &mut slots::SlotJobs {
        &mut self.slot_jobs
    }

    /// The frame's lists drawn into its pool's slots, and what they name
    #[must_use]
    pub fn slot_drawing(&self) -> slots::SlotDrawing<'_> {
        slots::SlotDrawing {
            jobs: &self.slot_jobs,
            pool: self.pool.image(),
        }
    }

    /// Requests in flight at most (the map's loading profile)
    pub fn set_max_requests(&mut self, requests: usize) {
        self.stream.max_requests = requests;
    }

    /// Brings its tree to `view` at `now` (ms), lifted to the relief under its tiles (`tops`), while the camera moves
    /// or not (`moving`: a tile is asked once wanted a while); the time of the next update needed though nothing
    /// changes. Then `take_requests` gives what to ask and cancel
    pub fn update(&mut self, view: &View, tops: &ReliefTops, (moving, now): (bool, f64)) -> Option<f64> {
        let key = (view.view_proj, view.center, view.world_size);
        let changed = self
            .seen
            .as_ref()
            .is_none_or(|(seen_key, seen)| *seen_key != key || !seen.is_same(tops));

        if changed {
            self.seen = Some((key, tops.clone()));
        }

        let measure = self.measure(view, tops);
        let wake = self
            .stream
            .update(&self.source, &measure, Motion { changed, moving }, now);

        self.absorb(None);
        self.choose_tiles();
        self.fading = false;

        wake
    }

    /// Keeps loaded besides the view the first `DESTINATION_TILES` tiles of a flight's destination (`view` and the
    /// relief's `tops`), or none; called once per destination
    pub fn keep_destination(&mut self, destination: Option<(&View, &ReliefTops)>) {
        let measure = destination.map(|(view, tops)| self.measure(view, tops));

        self.stream.keep(&self.source, measure.as_ref(), DESTINATION_TILES);
    }

    /// Whether the camera flies to the destination kept (`keep_destination`): the levels it flies through are not
    /// asked, only the coarse covers and the destination (the smooth profile's `skip_levels_in_flight`)
    pub fn fly(&mut self, flying: bool) {
        self.stream.fly(flying);
    }

    /// Keeps loaded besides the view these tiles (the relief round a viewshed's observers); called when they change
    pub fn keep_tiles(&mut self, tiles: &[TileId]) {
        let wanted = Tiles(tiles.iter().copied().collect());

        self.stream
            .keep(&self.source, (!tiles.is_empty()).then_some(&wanted), usize::MAX);
    }

    /// How `view` sees its tiles
    fn measure<'a>(&self, view: &'a View, tops: &'a ReliefTops) -> StreamedTiles<'a> {
        StreamedTiles {
            measure: TileMeasure::new(view, tops, f64::INFINITY),
            key_tile,
            refine_pixels: self.source.refine_pixels,
            first_level: self.source.first_level,
        }
    }

    /// The tiles to ask (each its node, its tile, whether urgent, the most wanted first) and the requests to cancel
    /// (by node), since the last time
    pub fn take_requests(&mut self) -> (Vec<(Load, TileId)>, Vec<u32>) {
        (std::mem::take(&mut self.asked), std::mem::take(&mut self.cancelled))
    }

    /// Takes the streaming's work: the slots of the tiles let go freed at once (the frame no longer draws them: they
    /// left the tree), but `refreshed`, a slot whose tile was copied again in place; the requests kept for
    /// `take_requests`
    fn absorb(&mut self, refreshed: Option<u16>) {
        let work = self.stream.take_work();

        for slot in work.released {
            if Some(slot) == refreshed {
                continue;
            }
            if let (Some(page), Some(heights)) = (self.pool.page(slot), self.heights.as_mut()) {
                let (z, x, y) = page.tile;

                heights.remove(TileId::new(z, x, y));
            }
            self.pool.free(slot);
        }
        self.asked
            .extend(work.load.into_iter().map(|load| (load, tile_of(load.key))));
        self.cancelled.extend(work.cancel);
    }

    /// Whether a request for `node` is in flight: its tile, once arrived, is kept (`install`)
    #[must_use]
    pub fn awaits(&self, node: u32) -> bool {
        self.stream.awaits(node)
    }

    /// Puts the tile of `node`, arrived at `now` (ms), into a free slot of its pool, its altitudes' coarse copy kept
    /// for the CPU: the slot to copy it into; None when no request waits for it any more (cancelled meanwhile), or
    /// when the pool has no free slot (the request failed, asked again after a pause). It fades in from `now`; the
    /// new image of a tile already held (a source changed) goes into its slot, shown at once
    pub fn install(&mut self, node: u32, heights: Option<&[f32]>, now: f64) -> Option<u16> {
        if !self.stream.awaits(node) {
            return None;
        }

        let tile = tile_of(self.stream.tree().key(node));
        // Room is kept for every request (`Policy::max_contents`), a refresh taking its old image's place
        let refreshed = self.stream.content(node).copied();
        let slot = if let Some(slot) = refreshed {
            self.pool.refreshed(slot);
            slot
        } else if let Some(slot) = self.pool.take((tile.z, tile.x, tile.y), now) {
            slot
        } else {
            self.stream.failed(node, now);
            return None;
        };
        let bytes = self.kind.side as usize * self.kind.side as usize * 4;

        if self.stream.loaded(node, slot, bytes).is_err() {
            if refreshed.is_none() {
                self.pool.free(slot);
            }

            return None;
        }
        if let (Some(cache), Some(heights)) = (self.heights.as_mut(), heights) {
            cache.install(tile, kept_tile(heights));
        }
        self.absorb(refreshed);

        Some(slot)
    }

    /// An elevation tile's altitudes (`TILE`², rows from the north, its no-data filled by the relief's trade:
    /// `isard_layers::relief::altitudes::fill_no_data`) into its pool through `gpu`, their coarse copy kept for the
    /// CPU; whether it went in
    pub fn install_heights(&mut self, gpu: &dyn Gpu, node: u32, heights: &[f32], now: f64) -> bool {
        let Some(slot) = self.install(node, Some(heights), now) else {
            return false;
        };

        gpu.write_array(self.pool.image(), u32::from(slot), bytemuck::cast_slice(heights));

        true
    }

    /// The nearest ancestor of `tile` with its altitudes loaded, and their coarse copy
    /// (`KeptAltitudes::ancestor_heights`)
    #[must_use]
    pub fn ancestor_heights(&self, tile: TileId) -> Option<(TileId, &[f32])> {
        self.heights.as_ref()?.ancestor_heights(tile)
    }

    /// The tile of `node` is not served (404): its nearest ancestor that can load stands in for good
    pub fn missing(&mut self, node: u32) {
        self.stream.missing(node);
        self.absorb(None);
    }

    /// The tile of `node` failed at `now` (ms): asked again after a pause
    pub fn failed(&mut self, node: u32, now: f64) {
        self.stream.failed(node, now);
    }

    /// The server of `node`'s tile asked for fewer requests at `now` (ms) (`Streaming::throttled`)
    pub fn throttled(&mut self, node: u32, now: f64) {
        self.stream.throttled(node, now);
    }

    /// Whether the answers come since the last update call for another one (`Streaming::needs_update`)
    #[must_use]
    pub fn needs_update(&self) -> bool {
        self.stream.needs_update()
    }

    /// Draws at once the tiles copied in since the last update (`Streaming::show_loaded`)
    pub fn show_loaded(&mut self) {
        self.stream.show_loaded();
        self.choose_tiles();
    }

    /// The source changed (another time, another URL): its tiles drawn until each one's new image replaces it, the
    /// requests in flight cancelled and asked again
    pub fn invalidate(&mut self) {
        self.stream.invalidate();
        self.absorb(None);
    }

    /// Forgets every tile: the requests cancelled, the pool read again from nothing
    pub fn forget(&mut self) {
        self.stream.release_all();
        self.absorb(None);
        self.pool.forget();
        self.tiles.clear();
    }

    /// Whether a tile drawn this frame fades in (a frame more asked for)
    #[must_use]
    pub fn fading(&self) -> bool {
        self.fading
    }

    /// Changes whenever its pool's content changes (a tile entered it, maybe in the slot of an evicted one)
    #[must_use]
    pub fn generation(&self) -> u64 {
        self.pool.generation()
    }

    /// The tiles the last traversal wanted, by priority (the nearest to the eye first)
    pub fn wanted(&self) -> impl Iterator<Item = TileId> + '_ {
        self.stream.wanted().iter().map(|&node| self.tile(node))
    }

    /// The counts of its tree at `now` (ms), for diagnostics
    #[must_use]
    pub fn counts(&self, now: f64) -> Counts {
        self.stream.counts(now)
    }

    /// The tiles the ground draws over, and of those how many are drawn with a stand-in (not loaded)
    #[must_use]
    pub fn stand_ins(&self) -> usize {
        self.tiles
            .iter()
            .filter(|&&(z, x, y)| self.lookup(TileId::new(z, x, y)).0.is_none())
            .count()
    }

    /// The relief's altitudes kept on the CPU (elevation sources)
    #[must_use]
    pub fn kept_altitudes(&self) -> Option<&KeptAltitudes> {
        self.heights.as_ref()
    }

    /// The tile of `node`
    fn tile(&self, node: u32) -> TileId {
        tile_of(self.stream.tree().key(node))
    }

    /// The tiles the ground draws over: each wanted tile, or where it still loads, the tiles drawn inside it
    /// (`Streaming::tiling`). A tile with neither is drawn too, its nearest ancestor loaded standing in (`sample`), or
    /// nothing: the other layers of a stack may cover it. The tiles do not overlap
    fn choose_tiles(&mut self) {
        let tree = self.stream.tree();

        self.tiles.clear();
        self.tiles
            .extend(self.stream.tiling().map(|node| key_tile(tree.key(node))));
    }

    /// The slots of `tile`'s own content and of its nearest ancestor loaded, walking its tree from the root
    fn lookup(&self, tile: TileId) -> (Option<u16>, Option<u16>) {
        let tree = self.stream.tree();
        let Some(mut node) = tree.roots().next() else {
            return (None, None);
        };
        let mut stand_in = None;

        for level in 0..tile.z {
            let children = tree.children(node);

            if children.is_empty() {
                return (None, tree.content(node).copied().or(stand_in));
            }
            stand_in = tree.content(node).copied().or(stand_in);

            let shift = tile.z - level - 1;
            let (column, row) = ((tile.x >> shift) & 1, (tile.y >> shift) & 1);

            node = children.start + column + 2 * row;
        }

        (tree.content(node).copied(), stand_in)
    }
}

impl GroundSource for RasterTiles {
    fn pool(&self) -> &Pool {
        &self.pool
    }

    fn max_z(&self) -> u8 {
        self.kind.zooms.1
    }

    fn tiles(&self) -> &[Tile] {
        &self.tiles
    }

    fn look(&self) -> Look {
        self.look
    }

    /// What it draws on the area of `tile`: its own slot (or that of the deepest level it has, enlarged), fading in
    /// over its nearest ancestor loaded, or that ancestor alone (`pages::Sample::of`); a frame asked for while it fades
    fn sample(&mut self, tile: Tile, clock: Clock) -> Sample {
        let target = TileId::new(tile.0, tile.1, tile.2).at_most(self.kind.zooms.1);

        if target.z < self.kind.zooms.0 {
            return Sample::NONE;
        }

        let sample = Sample::of(&self.pool, tile, self.lookup(target), (clock.now, clock.fade_ms));

        self.fading |= sample.fading();

        sample
    }

    /// Where the altitudes of `tile` are in the pool: offset (2) and scale (1) of the tile in the deepest loaded
    /// elevation tile covering it, and its slot (-1: none yet, flat)
    fn heights(&mut self, tile: Tile, _frame: u64) -> [f32; 4] {
        let target = TileId::new(tile.0, tile.1, tile.2).at_most(self.kind.zooms.1);
        let (own, stand_in) = self.lookup(target);
        let Some((slot, page)) = own.or(stand_in).and_then(|slot| Some((slot, self.pool.page(slot)?))) else {
            return [0.0, 0.0, 1.0, -1.0];
        };
        let [u0, v0, u1, _] = pages::crop(tile, page.tile);

        [u0, v0, u1 - u0, f32::from(slot)]
    }
}

/// The tile of a key of its tree
fn tile_of(key: u64) -> TileId {
    let (z, x, y) = key_tile(key);

    TileId::new(z, x, y)
}

/// A view wanting these tiles: each tile measured 0, its ancestors past any threshold, the rest out of view
struct Tiles(HashSet<TileId>);

impl StreamView for Tiles {
    fn measure<C>(&self, tree: &isard_graphic_engine::spatial::SpatialTree<C>, node: u32) -> Option<Measure> {
        let tile = tile_of(tree.key(node));

        if self.0.contains(&tile) {
            return Some(Measure {
                error: 0.0,
                priority: 0.0,
            });
        }

        self.0
            .iter()
            .any(|t| t.z > tile.z && t.at_most(tile.z) == tile)
            .then_some(Measure {
                error: f64::INFINITY,
                priority: 0.0,
            })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use isard_map::camera::Camera;
    use isard_rhi::memory::Numbers;

    #[test]
    fn a_tile_arriving_at_a_full_pool_fails_rather_than_waiting_for_ever() {
        let kind = Kind {
            zooms: (0, 19),
            slots: 8,
            side: 256,
            elevation: false,
        };
        let look = Look {
            opacity: 1.0,
            saturation: 1.0,
            clip: [-1e9, 1e9],
        };
        let mut tiles = RasterTiles::new(&Numbers::default(), kind, look).expect("a pool");
        let mut camera = Camera::new(2.35, 48.85, 12.0);

        (camera.width, camera.height) = (1280.0, 800.0);
        tiles.update(&camera.view(), &ReliefTops::default(), (false, 0.0));

        let (asked, _) = tiles.take_requests();
        let (load, _) = asked[0];

        // Its slots taken by something else meanwhile
        while tiles.pool.take((30, 0, 0), 0.0).is_some() {}

        assert_eq!(tiles.install(load.node, None, 10.0), None);
        assert!(!tiles.awaits(load.node));
        assert_eq!(tiles.counts(11.0).backing_off, 1);
    }

    /// A plateau at 2,000 m whose coarse tiles each hold a valley at sea level, in one block of their altitudes
    fn plateau(tile: TileId) -> Vec<f32> {
        let side = TILE as usize;
        let mut heights = vec![2000.0; side * side];

        if tile.z < 12 {
            for row in 0..32 {
                heights[row * side..row * side + 32].fill(0.0);
            }
        }

        heights
    }

    #[test]
    fn a_full_pool_of_relief_asks_for_nothing_more_once_the_camera_is_still() {
        let kind = Kind {
            zooms: (0, 14),
            slots: 24,
            side: TILE as u32,
            elevation: true,
        };
        let look = Look {
            opacity: 1.0,
            saturation: 1.0,
            clip: [-1e9, 1e9],
        };
        let mut tiles = RasterTiles::new(&Numbers::default(), kind, look).expect("a pool");
        let mut camera = Camera::new(6.0, 45.0, 13.0);
        let mut now = 0.0;
        // The answers to come, 300 ms after their request
        let mut answers: Vec<(f64, Load, TileId)> = Vec::new();
        let mut known = (u64::MAX, ReliefTops::default());

        tiles.set_max_requests(6);
        (camera.width, camera.height, camera.pitch, camera.elevation) = (1280.0, 800.0, 60.0, 2000.0);

        // Forty seconds along the plateau, which fill the pool, then forty still: the requests of each second
        let asked: Vec<usize> = (0..80)
            .map(|second| {
                if second < 40 {
                    camera.center.x += 3e-4;
                }
                (0..20)
                    .map(|_| {
                        now += 50.0;

                        // Made again as the pool changes, as the map does
                        if known.0 != tiles.generation() {
                            let kept = tiles.kept_altitudes().expect("a relief");

                            known = (
                                tiles.generation(),
                                ReliefTops::new(kept.tops(1.0)).with_lows(kept.lows(1.0)),
                            );
                        }
                        tiles.update(&camera.view(), &known.1, (second < 40, now));

                        let (asked, _) = tiles.take_requests();

                        answers.extend(asked.iter().map(|&(load, tile)| (now + 300.0, load, tile)));
                        answers.retain(|&(at, load, tile)| {
                            if at <= now {
                                tiles.install(load.node, Some(&plateau(tile)), now);
                            }

                            at > now
                        });
                        tiles.show_loaded();
                        asked.len()
                    })
                    .sum()
            })
            .collect();

        assert!(asked[..40].iter().sum::<usize>() > 2 * 24, "{asked:?}");
        assert_eq!(asked[60..].iter().sum::<usize>(), 0, "{asked:?}");
    }
}
