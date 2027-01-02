//! The 3D Tiles layer: a tileset's tiles (b3dm, glb, pnts, external tilesets, Gaussian splats) streamed, loaded and
//! uploaded, their draws listed for any backend.
//!
//! The tiles read from the tileset (its external tilesets and implicit subtrees too) are `source`'s; which of them the
//! view wants, draws and loads, `isard_graphic_engine::streaming` (each tile's content on the GPU the content of its
//! node), measured by `isard_map::camera::volumes`; their download and decoding, tasks (`task`: the page's decoding
//! workers, natively the application's threads). The layer asks for what the streaming wants, uploads through the GPU's
//! memory port, and lists the draws. The uploads keep to a time budget a frame, the tiles to the map's GPU memory budget
//! (least recently drawn unloaded first), and requests are aborted once they have left the view a while. Each mesh is
//! drawn with a matrix computed in f64, its vertices in f32 around the tile's center: exact at any zoom, on the plane
//! and on the globe.
//!
//! - `load`: the tiles' and tilesets' tasks, their arrivals received and uploaded
//! - `tile`: a tile's content in the GPU's memory
//! - `dated`: its features standing at the map's time only
//! - `draws`: the frame's draws: each tile's place and drape, its splats sorted
//!
//! The root tileset is the content of the streaming's first node: one that cannot be loaded is asked again after a
//! growing pause, with an error in the console each time; meanwhile the layer does not count as loading (the map can
//! go idle).

mod dated;
mod draws;
mod load;
mod tile;

pub use draws::{tile_drape, tile_place};
use isard_graphic_engine::renderer::graph::Layering;
use isard_graphic_engine::renderer::graph::Listed;
use isard_map::map::layer::FrameScene;
use tile::TileContent;
pub use tile::tile_mesh;

use super::content::Mesh;
use super::metadata::Properties;
use super::source::{COVERAGE_LEVELS, Tiles3dSource};
use super::style::Tiles3dStyle;
use crate::city::splats::{self, Placement};
use draws::Draws;
use glam::{DMat4, DVec2};
use isard_geodesy::body::Body;
use isard_graphic_engine::renderer::compute::{DispatchList, Dispatched};
use isard_graphic_engine::renderer::fades::Fades;
use isard_graphic_engine::renderer::images::{DecodeImages, MeshImages};
use isard_graphic_engine::renderer::overlay::{Drape, DrapeStyle};
use isard_graphic_engine::renderer::tiles3d::TileStyle;
use isard_graphic_engine::spatial::HAS_CONTENT;
use isard_graphic_engine::streaming::budgets::{Resident as _, Unloadable};
use isard_graphic_engine::streaming::{Motion, NextUpdate, Policy, SIBLINGS, Streaming};
use isard_map::camera::volumes::{Focus, StreamedVolumes, Volume};
use isard_map::map::host::LayerHost;
use isard_map::map::layer::Layer;
use isard_map::map::update::FrameLoading;
use isard_map::time::feature_time::{FeatureTime, stands_at};
use isard_rhi::memory::Gpu;
use isard_system::HostedTasks;
use std::cell::RefCell;
use std::collections::{HashMap, VecDeque};
use std::rc::Rc;

enum Arrival {
    /// A tile decoded by its task, with its images
    Mesh(Box<Mesh>, MeshImages),
    /// A tileset or an implicit subtree, and its URL
    Tileset(Vec<u8>, String),
    /// Not loaded, which was told as its task ended
    Failed,
}

/// Tiles whose features' colors are asked for again and uploaded in a frame (`color_features`): a city's colors changed
/// at once spread over a few frames. A tile never colored is colored in the frame it is drawn in, whatever their count:
/// never drawn a frame in the layer's color (a flicker as the tiles refine)
const COLORS_PER_FRAME: usize = 24;
/// While the camera moves, a layer of Gaussian splats is refined to this many times its error: about half as many
/// splats to sort and blend, the detail back once it stops
const MOVING_SPLATS_ERROR: f64 = 2.0;
/// Gaussian splats a layer draws a frame at most (the streaming's budget of weight, `Policy::max_weight`): the tiles
/// taken by priority while they fit, coarser ones drawn past it, the frames kept smooth
const SPLAT_BUDGET: usize = 3_000_000;
/// Siblings out of view are asked only while the map's GPU memory is under this share of its budget (in tenths): they
/// are never drawn, so past the budget they would be the first unloaded, then asked again, in a loop
const SIBLINGS_TENTHS: usize = 8;

/// (node, request number, arrival)
type Inbox = Rc<RefCell<Vec<(u32, u32, Arrival)>>>;

/// Counters of a 3D Tiles layer's last frame (the page's `Tiles3dStats`)
#[derive(Default, Clone, Copy, Debug)]
pub struct Tiles3dStats {
    /// Tiles drawn
    pub drawn: usize,
    /// Meshes on the GPU
    pub loaded: usize,
    /// Downloads of tiles in view
    pub in_flight: usize,
    /// Downloads of siblings out of view, in the background
    pub prefetching: usize,
    /// GPU memory of the meshes, bytes
    pub gpu_bytes: usize,
    /// Tiles read (external tilesets and implicit subtrees included once loaded)
    pub tiles: usize,
    /// Gaussian splats drawn
    pub splats: usize,
}

/// What a 3D Tiles layer is made from: the page's `addTiles3d` and `addSplats`, the native
/// application's `--tiles3d`
pub struct Tiles3dOptions {
    /// Its tileset's URL; with `splats`, a file of Gaussian splats' URL
    pub url: String,
    /// Its heights are altitudes (NGF-IGN69): each tile raised by the French geoid onto the relief
    pub geoid: bool,
    /// Its tiles' opaque images compressed for the GPU in the workers, BC1 or ETC1
    pub compress_textures: bool,
    /// `url` is a file of Gaussian splats placed so (`map.addSplats`), not a tileset
    pub splats: Option<Placement>,
}

/// What the application holding a 3D Tiles layer gives it
pub struct Tiles3dHost {
    /// Where its contents are downloaded and decoded (the application's threads, the page's decoding workers), shared
    /// by the map's layers
    pub tasks: Rc<RefCell<HostedTasks>>,
    /// Decodes its tiles' images; none where they come with the tiles, prepared by the page's workers
    /// (`Tiles3dLayer::images_prepared`)
    pub decode_images: Option<DecodeImages>,
    /// Its clock, its console, a frame asked for
    pub host: Rc<dyn LayerHost>,
}

/// The application's colors of a tile's features: from its features' properties (none without) and their count, RGBA
/// for each feature (alpha 0: the layer's color, 1: hidden); None: the layer's color for all
pub type FeatureColors = Rc<dyn Fn(Option<&Properties>, u32) -> Option<Vec<u8>>>;

/// A 3D Tiles layer: the tiles read from its tileset, their streaming (which the view wants, each one's content), its
/// requests and uploads, and the frame's draws
#[expect(
    clippy::struct_excessive_bools,
    reason = "independent settings of the layer (facades, textures compressed, geoid, focus), not a state machine"
)]
pub struct Tiles3dLayer {
    url: String,
    /// The tiles read from its tileset, its external tilesets and implicit subtrees
    source: Tiles3dSource,
    /// Which tiles the view wants, draws and asks for; each one's content on the GPU, held by its node
    streaming: Streaming<TileContent>,
    /// The tasks in flight (`isard_system::next_task_id`), by node
    requests: HashMap<u32, u32>,
    inbox: Inbox,
    /// Arrived, waiting for their upload, by node and by the key of the tile it stood for
    queue: VecDeque<(u32, u64, Box<Mesh>, MeshImages)>,
    /// Its tasks' host, its images' decoder, its clock and its console
    app: Tiles3dHost,
    /// The images the page's decoding workers prepared for its tasks, by task, until the tile itself is taken
    prepared: HashMap<u32, MeshImages>,
    /// The frame's draws: the scene's list, the tiles with splats
    draws: Draws,
    /// Drawn or not (`setTiles3dShown`); hidden, its tiles are kept and loaded all the same: the vector basemap over it
    /// asks which buildings it covers
    pub shown: bool,
    /// The walls of its untextured meshes show their windows: glass by day, some lit at night (`setTiles3dFacades`)
    pub facades: bool,
    /// Its tiles' opaque images compressed for the GPU in the workers, BC1 or ETC1 (`addTiles3d`'s
    /// `compressTextures`; on by default)
    compress_textures: bool,
    /// A raster layer draped on its meshes (`setDrape`)
    drape: Option<DrapeStyle>,
    /// Its tiles fading in and out as they come and go (`loading: 'smooth'`)
    fades: Fades,
    /// The page tables of the drape over the tiles drawn, by tile (`update_drapes`)
    tables: Vec<Option<Drape>>,
    /// Screen-space error (CSS pixels) above which a tile is refined
    max_error: f64,
    /// A box loaded to its finest tiles, first, in view or not (`setTiles3dFocus`)
    focus: Option<Focus>,
    /// The tiles were selected with `focus` since it was set: `focus_pending` counts its tiles
    focus_selected: bool,
    /// The boxes whose coverage was asked and is not known yet (`coverage`): west, south, east, north (degrees). The
    /// tilesets meeting them are read whatever the view, each box dropped once they are
    coverage_asked: Vec<[f64; 4]>,
    /// What its tiles are drawn by (`Tiles3dStyle::drawn`)
    style: TileStyle,
    /// The application's colors of its tiles' features (`setTiles3dFeatureColors`); none: the layer's color for all
    feature_colors: Option<FeatureColors>,
    /// The properties of the dates its features stand between, those not standing at `now` hidden; none: all shown
    feature_time: Option<FeatureTime>,
    /// The map's time (ms since 1970)
    now: f64,
    /// Raised with each new `feature_colors` or `feature_time`: the tiles holding an older version ask for theirs again
    colors_version: u32,
    /// The last tile colored again, after which the next frame goes on (`color_features`)
    last_recolored: Option<usize>,
    /// Its heights are altitudes (NGF-IGN69): each tile raised by the French geoid onto the relief
    geoid: bool,
    /// Counters of the last frame
    pub stats: Tiles3dStats,
    /// The tiles of the last frame: those drawn (wanted and loaded), and those standing in for tiles still loading,
    /// the deepest first (by node)
    draw: Vec<usize>,
    backfill: Vec<usize>,
    /// What the last traversal saw (the view's matrix, its center and scale, the error, the focus): the next one runs
    /// only if one changed. The matrix is of the view's local frame, around its center: a pan moves the center alone
    seen: Option<(DMat4, DVec2, f64, f64, Option<Focus>)>,
    /// The last frame flew to a destination (`FrameLoading::flight`), its tiles kept loading
    flying: bool,
    /// Contents let go, freed at the next frame (the last one may still list them)
    released: Vec<TileContent>,
    /// The next update the streaming needs, and the frame asked for it
    next_update: NextUpdate,
}

impl Tiles3dLayer {
    /// The layer `options` describes, loaded from its first frame through the application (`app`). A file of Gaussian
    /// splats is a tileset of one tile holding it, made in memory (`city::splats`)
    #[must_use]
    pub fn new(options: Tiles3dOptions, app: Tiles3dHost) -> Self {
        let Tiles3dOptions {
            url,
            geoid,
            compress_textures,
            splats,
        } = options;
        let max_error = Tiles3dStyle::default().max_screen_space_error;
        let source = match &splats {
            Some(placement) => Tiles3dSource::in_memory(&url, splats::tileset(&url, placement).into_bytes()),
            None => Tiles3dSource::new(&url),
        }
        .raised_by_geoid(geoid);
        let mut streaming = Streaming::new(glam::DVec3::ZERO, max_error, usize::MAX);

        // No hysteresis, as Cesium and 3DTilesRendererJS: the error doubles while splats move
        // (`MOVING_SPLATS_ERROR`), and tiles held split past it would draw a quarter more of them
        streaming.hysteresis = 1.0;
        // Each tile refined on the way asked too (its content stands in while its children load), the siblings out of
        // view loaded ahead, a flight's destination kept, its levels flown through skipped
        streaming.policy = Policy {
            ask_refined: true,
            siblings: SIBLINGS,
            keep: true,
            skip_flown_levels: true,
            ..Policy::default()
        };

        Self {
            source,
            url,
            streaming,
            requests: HashMap::new(),
            inbox: Rc::default(),
            queue: VecDeque::new(),
            app,
            prepared: HashMap::new(),
            draws: Draws::default(),
            facades: false,
            compress_textures,
            drape: None,
            fades: Fades::default(),
            tables: Vec::new(),
            max_error,
            focus: None,
            focus_selected: false,
            coverage_asked: Vec::new(),
            style: TileStyle::default(),
            shown: true,
            feature_colors: None,
            feature_time: None,
            now: 0.0,
            colors_version: 0,
            last_recolored: None,
            geoid,
            stats: Tiles3dStats::default(),
            draw: Vec::new(),
            backfill: Vec::new(),
            seen: None,
            flying: false,
            released: Vec::new(),
            next_update: NextUpdate::default(),
        }
    }

    /// The first feature of the tiles drawn in the last frame that `matches` takes (its tile's properties, its row),
    /// the finest tiles first: its tile's properties and its index in its tile
    pub fn find(&self, matches: &dyn Fn(&Properties, usize) -> bool) -> Option<(Rc<Properties>, u32)> {
        self.draw.iter().chain(&self.backfill).find_map(|&tile| {
            let mesh = self.content(tile)?;
            let properties = mesh.properties.as_ref()?;
            let row = (0..properties.features.len()).find(|&row| matches(properties, row))?;

            Some((properties.clone(), u32::try_from(row).ok()?))
        })
    }

    /// The feature of a handle of the last picking pass (one of a tile's, or the tile as a whole): its tile's properties
    /// (none when it has none) and its index in its tile
    #[must_use]
    pub fn picked_feature(&self, index: u32) -> Option<(Option<Rc<Properties>>, u32)> {
        self.draws
            .scene
            .picked
            .iter()
            .rev()
            .find(|(base, _)| *base <= index)
            .and_then(|&(base, tile)| {
                let mesh = self.content(tile)?;

                (index - base < mesh.tile.mesh.feature_count.max(1)).then(|| (mesh.properties.clone(), index - base))
            })
    }

    /// The tiles the last frame wanted in the focus box whose content is still to load (a tile's or a tileset's), 0
    /// without a box; None before a frame selected them with this box, or before the root tileset is read (nothing
    /// known to load yet)
    #[must_use]
    pub fn focus_pending(&self) -> Option<usize> {
        if self.focus.is_none() {
            return Some(0);
        }
        if !self.focus_selected || self.source.root_tile().is_none() {
            return None;
        }

        let tree = self.streaming.tree();
        let pending = self
            .streaming
            .wanted()
            .iter()
            .filter(|&&node| tree.has(node, HAS_CONTENT) && !self.streaming.holds(node))
            .filter(|&&node| {
                self.focus
                    .is_some_and(|focus| focus.meets(self.source.volume(tree.key(node)), &Body::EARTH))
            })
            .count();

        Some(pending)
    }

    /// Where its tiles stand inside `area` (west, south, east, north, degrees), one box after the other
    /// (`Tiles3dSource::coverage`). None while a tileset on the way is still to read: `area` is then asked of the
    /// streaming, read at the next frames whether in view or not
    pub fn coverage(&mut self, area: [f64; 4]) -> Option<Vec<f64>> {
        let coverage = self.source.coverage(&self.streaming, area);

        if coverage.is_none() && !self.coverage_asked.contains(&area) {
            self.coverage_asked.push(area);
        }

        coverage
    }

    /// The bounding volume of its root tile, once the root tileset is read
    #[must_use]
    pub fn root_volume(&self) -> Option<&Volume> {
        self.source.root_tile().map(|key| self.source.volume(key))
    }

    /// The box of its root tile, about its bounding sphere: west, south, east, north (degrees), bottom and top (metres
    /// above the ellipsoid); None before its root tileset
    #[must_use]
    pub fn bounds(&self) -> Option<[f64; 6]> {
        self.root_volume().map(|root| root.degrees_box(&Body::EARTH))
    }

    /// How its tiles are refined and drawn from now on, and which of its features stand
    ///
    /// # Errors
    ///
    /// Its color is not a CSS color: the layer's style stays as it was
    pub fn set_style(&mut self, style: Tiles3dStyle) -> Result<(), String> {
        self.style = style.drawn()?;
        self.max_error = style.max_screen_space_error;
        self.set_feature_time(style.time);

        Ok(())
    }

    /// Each feature's color from now on (none: the layer's): every tile asks for its colors again
    pub fn set_feature_colors(&mut self, colors: Option<FeatureColors>) {
        self.feature_colors = colors;
        self.renew_colors();
    }

    /// Its features shown at the map's time only from now on, by the dates of their properties (none, or without
    /// either date: all shown)
    pub fn set_feature_time(&mut self, time: Option<FeatureTime>) {
        let time = time.filter(|time| time.properties().iter().any(Option::is_some));

        if self.feature_time != time {
            self.feature_time = time;
            for (_, content) in self.streaming.contents_mut() {
                content.feature_spans = None;
            }
            self.renew_colors();
        }
    }

    /// The map's time changed (ms since 1970). Whether a tile drawn has other features standing then: the next frame
    /// colors it again
    pub fn set_time(&mut self, now: f64) -> bool {
        self.now = now;

        self.feature_time.is_some()
            && self
                .draw
                .iter()
                .chain(&self.backfill)
                .filter_map(|&tile| self.content(tile))
                .any(|mesh| !stands_at(mesh.colored_for, now))
    }

    /// Every tile asks for its features' colors again
    fn renew_colors(&mut self) {
        self.colors_version = self.colors_version.wrapping_add(1).max(1);
    }

    /// A box loaded to its finest tiles, first, in view or not: west, south, east, north (degrees), bottom and top
    /// (metres above the ellipsoid); None for none
    pub fn set_focus(&mut self, focus: Option<[f64; 6]>) {
        self.focus = focus.map(|[west, south, east, north, bottom, top]| Focus {
            west,
            south,
            east,
            north,
            bottom,
            top,
        });
        self.focus_selected = false;
    }

    /// The colors of the features of the tiles drawn that hold none of the current version, or whose features standing
    /// have changed with the map's time: asked of the application's function with the tile's properties
    /// (`feature_colors`, one call a tile), the features not standing hidden (`feature_time`), uploaded as the tile's
    /// table. The tiles never colored all; the others at most `COLORS_PER_FRAME` a frame, each frame going on after the
    /// last one's (a city's colors changed at once, the old ones kept meanwhile): whether some are left for the next
    /// frames
    fn color_features(&mut self, gpu: &dyn Gpu) -> bool {
        if self.feature_colors.is_none() && self.feature_time.is_none() {
            return false;
        }

        let tiles = self.draw.iter().chain(&self.backfill);
        let first = tiles
            .clone()
            .position(|&tile| self.last_recolored == Some(tile))
            .map_or(0, |last| last + 1);
        let count = self.draw.len() + self.backfill.len();
        let (mut recolored, mut left) = (0, false);

        for &tile in tiles.cycle().skip(first).take(count) {
            let Some(mesh) = self.streaming.content_mut(tile as u32) else {
                continue;
            };

            if mesh.colors_asked == self.colors_version && stands_at(mesh.colored_for, self.now) {
                continue;
            }
            if mesh.colors_asked > 0 {
                if recolored == COLORS_PER_FRAME {
                    left = true;
                    continue;
                }
                recolored += 1;
                self.last_recolored = Some(tile);
            }
            mesh.colors_asked = self.colors_version;
            mesh.colored_for = [f64::NEG_INFINITY, f64::INFINITY];

            let (properties, count) = (mesh.properties.as_deref(), mesh.tile.mesh.feature_count);
            let bytes = count as usize * 4;
            // A function that fails or answers something else leaves the tile in the layer's color
            let answer = self
                .feature_colors
                .as_ref()
                .and_then(|colors| colors(properties, count))
                .filter(|rgba| rgba.len() >= bytes);

            if answer.is_none() && self.feature_time.is_none() {
                mesh.tile.clear_feature_colors();
                continue;
            }

            let mut rgba = answer.unwrap_or_else(|| vec![0; bytes]);

            if let (Some(time), Some(properties)) = (&self.feature_time, properties) {
                let spans = mesh
                    .feature_spans
                    .get_or_insert_with(|| dated::feature_spans(properties, time));

                mesh.colored_for = dated::hide_absent(&mut rgba, spans, self.now);
            }
            mesh.tile.color_features(gpu, &rgba, self.colors_version);
        }

        left
    }

    /// Brings the streaming to the frame's view (`isard_graphic_engine::streaming`): the tiles it wants, those drawn
    /// while others load, the requests to make and to cancel, the contents let go (freed at the next frame);
    /// `coarse`: refined to `MOVING_SPLATS_ERROR` times the error. During a camera flight (`FrameLoading::flight`: its
    /// destination), the destination's tiles kept loading after the view's, the levels flown through skipped
    fn stream(&mut self, frame: &crate::Frame<'_>, loading: &FrameLoading<'_>, coarse: bool) {
        let now = self.app.host.now();
        let memory = loading.memory;
        let max_error = self.max_error * if coarse { MOVING_SPLATS_ERROR } else { 1.0 };
        let (source, streaming, focus) = (&self.source, &mut self.streaming, self.focus);

        streaming.max_error = max_error;
        // Nothing asked past the budget: the tiles of the view are kept (`touch`), so a view wanting more than the
        // budget stays with what it has, its parents standing in, instead of unloading and loading again without end
        streaming.max_requests = if memory.held >= memory.budget {
            0
        } else {
            loading.loading.mesh_requests
        };
        streaming.siblings_room = memory.held < memory.budget / 10 * SIBLINGS_TENTHS;

        // While the camera flies, the destination's tiles are kept loading, chosen again at each frame: the tree grows
        // toward it as its tilesets are read. Once arrived, only the view's own tiles
        let flight = loading
            .flight
            .filter(|_| loading.moving)
            .map(|(_, destination)| destination);

        match flight {
            Some(flight) => streaming.keep(source, Some(&source.seen_from(flight, focus)), usize::MAX),
            None if self.flying => streaming.keep(source, None::<&StreamedVolumes<'_, fn(u64) -> &'static Volume>>, 0),
            None => {}
        }
        self.flying = flight.is_some();
        streaming.fly(self.flying);

        let view = frame.view;
        let seen = (view.view_proj, view.center, view.world_size, max_error, focus);
        let changed = self.seen != Some(seen);

        self.seen = Some(seen);

        // The tilesets under the coverages asked, read after the view's tiles
        let asked = &self.coverage_asked;

        streaming.explore(source, |key| source.meets_any(key, asked), COVERAGE_LEVELS);

        let motion = Motion {
            changed,
            moving: loading.moving,
        };
        let due = streaming.update(source, &source.seen_from(view, focus), motion, now);

        // A frame when the streaming needs one though nothing moves (a request waiting for its turn, a retry after a
        // failure)
        if let Some(at) = self.next_update.set(due, loading.moving) {
            self.app.host.redraw_at(at);
        }
        self.focus_selected = true;
        self.coverage_asked
            .retain(|&area| source.coverage(streaming, area).is_none());

        let work = streaming.take_work();

        for node in work.cancel {
            if let Some(id) = self.requests.remove(&node) {
                self.abort(id);
            }
        }
        self.released.extend(work.released);
        for key in work.forgotten {
            self.source.forget(key);
        }
        for load in work.load {
            self.request(load.node, load.key, load.urgent);
        }
    }

    /// The tiles the frame draws: the wanted ones loaded, then those standing in for tiles still loading, the deepest
    /// first (each drawn only where the finer ones before it are not); none while the layer is hidden
    fn choose_draws(&mut self) {
        let streaming = &self.streaming;
        let tree = streaming.tree();

        self.draw.clear();
        self.backfill.clear();
        if !self.shown {
            return;
        }
        for &node in streaming.drawn().iter().filter(|&&node| streaming.holds(node)) {
            if streaming.is_wanted(node) {
                self.draw.push(node as usize);
            } else {
                self.backfill.push(node as usize);
            }
        }
        self.backfill
            .sort_by_key(|&node| std::cmp::Reverse(self.source.depth(tree.key(node as u32))));
    }

    /// Marks drawn in `frame` the contents the frame wants: every tile of the view, those loaded and waiting for their
    /// children too, and those drawn or fading out. Unloaded past the budget (`isard_map::map::update::keep_to_budget`),
    /// they would be asked again, and so on
    fn touch(&mut self, frame: u64) {
        let streaming = &mut self.streaming;
        let wanted: Vec<u32> = [
            streaming.wanted(),
            streaming.refined(),
            streaming.drawn(),
            streaming.kept(),
        ]
        .concat();
        let leaving = self.fades.leaving().filter_map(|tile| u32::try_from(tile).ok());

        for node in wanted.into_iter().chain(leaving) {
            if let Some(content) = streaming.content_mut(node) {
                content.touch(frame);
            }
        }
    }

    /// The counters of this frame (`stats`); the downloads in flight and those of them prefetching
    fn update_stats(&mut self) -> (usize, usize) {
        let streaming = &self.streaming;
        let prefetching = streaming
            .siblings()
            .iter()
            .filter(|&&node| streaming.awaits(node))
            .count();
        let in_flight = streaming.in_flight();

        self.stats = Tiles3dStats {
            drawn: self.draw.len() + self.backfill.len(),
            loaded: streaming.contents().count(),
            in_flight: in_flight.saturating_sub(prefetching),
            prefetching,
            gpu_bytes: streaming.held_bytes(),
            tiles: self.source.len() - 1,
            splats: self.splats_drawn(),
        };

        (in_flight, prefetching)
    }

    /// Streams, prepares the draws; true while tiles are loading. The tiles are selected here, those of the frame's
    /// upload step on the GPU: a request takes the place of a tile just uploaded in the same frame, and the last tile
    /// uploaded asks for no other frame to be selected in (Cesium's order: `Cesium3DTileset.prePassesUpdate` processes
    /// the tiles come, its `update` then selects)
    fn prepare(&mut self, frame: &crate::Frame<'_>, loading: &FrameLoading<'_>) -> bool {
        // Splats drawn in the last frame: a layer of them
        let coarse = loading.moving && self.stats.splats > 0;

        self.stream(frame, loading, coarse);
        self.choose_draws();

        // The tiles that came fade in, those that went stay a while fading out (kept loaded meanwhile)
        let streaming = &self.streaming;
        let can_leave = |tile: usize| {
            u32::try_from(tile)
                .ok()
                .and_then(|node| streaming.content(node))
                .is_some_and(|mesh| !mesh.has_splats())
        };
        let fading = self.fades.update(
            self.draw.iter().chain(&self.backfill).copied(),
            can_leave,
            self.app.host.now(),
            loading.loading.fade_ms,
        );

        self.touch(loading.number);

        // The tiles drawn and those drawn under them while their children load, each colored before it is drawn
        let colors_left = self.color_features(frame.gpu);
        let drape = frame.drape.zip(self.drape);

        self.update_drapes(frame.gpu, drape.map(|(source, _)| source));
        self.prepare_draws(frame, drape);

        let (in_flight, prefetching) = self.update_stats();

        // Coarse while moving: a frame once the camera stops, to the full detail
        if !self.queue.is_empty() || colors_left || coarse || fading {
            self.app.host.redraw();
        }

        in_flight > prefetching
            || !self.queue.is_empty()
            || (loading.moving && (self.next_update.is_needed() || self.waiting()))
    }

    /// Whether tiles the view wants wait for their request as the camera moves (wanted for too short a while,
    /// `streaming::REQUEST_AFTER_MS`): still loading. At a still view every tile due is asked at once, the others in
    /// flight. Not past the budget (nothing is asked then), nor after a failure (asked again after a pause, the layer
    /// does not hold the map back meanwhile, except while the camera moves: the frame that finds it still asks for it)
    fn waiting(&self) -> bool {
        let streaming = &self.streaming;
        let tree = streaming.tree();

        streaming.max_requests > 0
            && streaming.wanted().iter().any(|&node| {
                tree.has(node, HAS_CONTENT)
                    && !streaming.holds(node)
                    && !streaming.awaits(node)
                    && !streaming.failed_before(node)
            })
    }

    /// Its tiles' content by their node, as the scene's draws read it
    fn content(&self, tile: usize) -> Option<&TileContent> {
        self.streaming.content(u32::try_from(tile).ok()?)
    }

    /// The splats of the frame's tiles
    fn splats_drawn(&self) -> usize {
        let tiles: Vec<usize> = self.draws.scene.drawn().map(|(tile, _)| tile).collect();

        self.draws
            .splatted
            .iter()
            .filter_map(|&k| self.content(*tiles.get(k)?))
            .map(TileContent::splats)
            .sum()
    }
}

impl Layer for Tiles3dLayer {
    fn as_any(&self) -> Option<&dyn std::any::Any> {
        Some(self)
    }

    fn as_any_mut(&mut self) -> Option<&mut dyn std::any::Any> {
        Some(self)
    }

    fn take_results(&mut self, _now: f64) {
        // The last frame's draws are done with them
        self.released.clear();
        self.receive();
    }

    fn upload(&mut self, gpu: &dyn Gpu, loading: &FrameLoading<'_>) {
        self.upload_queued(gpu, loading);
    }

    fn update(&mut self, frame: &crate::Frame<'_>, loading: &FrameLoading<'_>) -> bool {
        self.prepare(frame, loading)
    }

    /// Its list of the frame (`update`'s), its handles its own
    fn lists<'a>(&'a self, scene: &mut FrameScene<'a>, layering: Layering) {
        scene.layers.push(Listed {
            list: self.draws.scene.list(),
            resources: self,
            layering,
        });
    }

    /// Its splats' sort and projection
    fn dispatches(&self) -> Option<(&DispatchList, &dyn Dispatched)> {
        Some((self.draws.scene.dispatches(), self))
    }

    fn drape(&self) -> Option<u32> {
        self.drape.map(|d| d.raster)
    }

    fn set_drape(&mut self, drape: Option<DrapeStyle>) {
        self.drape = drape;
    }

    fn pickable(&self) -> bool {
        !self.draws.scene.picked.is_empty()
    }

    fn repeats_on_world_copies(&self) -> bool {
        false
    }

    fn gpu_bytes(&self) -> usize {
        self.streaming.held_bytes()
    }

    fn unloadable(&self, frame: u64, layer: usize, out: &mut Vec<Unloadable<(usize, usize)>>) {
        out.extend(
            self.streaming
                .contents()
                .filter(|(_, mesh)| mesh.used() < frame)
                .map(|(node, mesh)| (mesh.used(), mesh.bytes(), (layer, node as usize))),
        );
    }

    /// Lets go of a tile's content (by its node), kept on the CPU as decoded if it is: freed at the next frame
    fn unload(&mut self, tile: usize) {
        let Ok(node) = u32::try_from(tile) else {
            return;
        };

        self.streaming.unload(node);
    }

    fn solid(&self, _zoom: f64) -> bool {
        self.shown
    }

    /// Its splats are hidden by the scene's depth (`SplatsInto::Alone`)
    fn wants_scene_depth(&self) -> bool {
        self.shown && self.streaming.contents().any(|(_, content)| content.has_splats())
    }

    fn carries_ground(&self) -> bool {
        true
    }
}

impl Drop for Tiles3dLayer {
    /// Stops the downloads
    fn drop(&mut self) {
        for id in self.requests.values().copied().collect::<Vec<_>>() {
            self.abort(id);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::load::tests::Console;
    use super::*;
    use crate::city::tiles3d::task::Loaded;
    use isard_data::features::PropertyValue;
    use isard_map::camera::{Camera, View};
    use isard_map::map::update::update_alone;
    use isard_map::time::dates::millis;
    use isard_rhi::memory::Numbers;
    use isard_system::{Output, Task, Tasks};
    use std::cell::Cell;

    const LAYER_COLOR: [u8; 4] = [0; 4];
    const HIDDEN: [u8; 4] = [0, 0, 0, 1];
    const RED: [u8; 4] = [255, 0, 0, 255];

    /// The start of a year (ms since 1970)
    fn year(year: i64) -> f64 {
        millis(year, 1, 1, 0.0)
    }

    #[test]
    fn a_style_refused_leaves_the_one_before_whole() {
        let options = Tiles3dOptions {
            url: "https://t/tileset.json".into(),
            geoid: false,
            compress_textures: false,
            splats: None,
        };
        let host = Tiles3dHost {
            tasks: Rc::new(RefCell::new(HostedTasks::default())),
            decode_images: None,
            host: Rc::new(Console::default()),
        };
        let mut layer = Tiles3dLayer::new(options, host);
        let built = |start: &str| {
            Some(FeatureTime {
                start: Some(start.to_owned()),
                end: None,
            })
        };
        let style = Tiles3dStyle {
            max_screen_space_error: 8.0,
            opacity: 0.5,
            time: built("built"),
            ..Tiles3dStyle::default()
        };

        layer.set_style(style.clone()).unwrap();
        layer
            .set_style(Tiles3dStyle {
                max_screen_space_error: 4.0,
                opacity: 1.0,
                color: Some("redd".to_owned()),
                time: built("raised"),
                ..Tiles3dStyle::default()
            })
            .unwrap_err();

        assert_eq!(layer.max_error.to_bits(), 8f64.to_bits());
        assert_eq!(layer.style, style.drawn().unwrap());
        assert_eq!(layer.feature_time, built("built"));
    }

    /// Tiles of two buildings, built in 1900 and in 1950: the first task asked for the tileset, of `count` of them side
    /// by side over Paris, the others for a tile each
    struct Buildings {
        count: usize,
        asked: usize,
        finished: Vec<(u32, Output)>,
    }

    impl Buildings {
        fn tileset(&self) -> Vec<u8> {
            let region = |west: f64, east: f64| {
                let [west, south, east, north] = [west, 48.85, east, 48.86].map(f64::to_radians);

                format!(r#"{{"region":[{west},{south},{east},{north},0,100]}}"#)
            };
            let tiles: Vec<String> = (0..self.count)
                .map(|i| {
                    let west = 2.35 + 0.0001 * i as f64;

                    format!(
                        r#"{{"boundingVolume":{},"geometricError":0,"content":{{"uri":"{i}.b3dm"}}}}"#,
                        region(west, west + 0.0001)
                    )
                })
                .collect();

            format!(
                r#"{{"asset":{{"version":"1.0"}},"geometricError":1e6,"root":{{"boundingVolume":{},"geometricError":1e6,"refine":"ADD","children":[{}]}}}}"#,
                region(2.35, 2.36),
                tiles.join(",")
            )
            .into_bytes()
        }

        fn tile() -> Mesh {
            let built = |year: f64| vec![PropertyValue::Number(year)];

            Mesh {
                anchor: isard_geodesy::body::to_ecef(2.35, 48.85, 0.0),
                primitives: Vec::new(),
                images: Vec::new(),
                points: Vec::new(),
                splats: Vec::new(),
                properties: Some(Properties {
                    names: vec!["built".to_owned()],
                    features: vec![built(1900.0), built(1950.0)],
                }),
                rig: None,
            }
        }
    }

    impl Tasks for Buildings {
        fn broadcast(&mut self, _: u32, _: &[u8]) {}
        fn start(&mut self, task: Task) {
            let loaded = if self.asked == 0 {
                Loaded::Children(self.tileset())
            } else {
                Loaded::Tile(Box::new(Self::tile()))
            };

            self.asked += 1;
            self.finished.push((task.id, Ok(loaded.to_words())));
        }
        fn cancel(&mut self, _: u32) {}
        fn forget(&mut self, _: u32) {}
        fn finished(&mut self) -> Vec<(u32, Output)> {
            std::mem::take(&mut self.finished)
        }
    }

    /// The view of a page over `lon`, `lat`
    fn view_over(lon: f64, lat: f64) -> View {
        let mut camera = Camera::new(lon, lat, 14.0);

        (camera.width, camera.height) = (1200.0, 800.0);

        camera.view()
    }

    /// A layer of `Buildings` drawn frame after frame in a memory without a GPU
    struct City {
        layer: Tiles3dLayer,
        console: Rc<Console>,
        gpu: Numbers,
        view: View,
    }

    impl City {
        /// `count` tiles loaded and drawn, shown by the date in `built` at the start of year `at`
        fn dated(count: usize, at: i64) -> Self {
            let mut tasks = HostedTasks::default();
            let console = Rc::new(Console::default());

            tasks.set_host(Box::new(Buildings {
                count,
                asked: 0,
                finished: Vec::new(),
            }));

            let mut city = Self {
                layer: Tiles3dLayer::new(
                    Tiles3dOptions {
                        url: "https://t/tileset.json".into(),
                        geoid: false,
                        compress_textures: false,
                        splats: None,
                    },
                    Tiles3dHost {
                        tasks: Rc::new(RefCell::new(tasks)),
                        decode_images: None,
                        host: console.clone(),
                    },
                ),
                console,
                gpu: Numbers::default(),
                view: view_over(2.355, 48.855),
            };

            city.layer.set_time(year(at));
            city.layer.set_feature_time(Some(FeatureTime {
                start: Some("built".to_owned()),
                end: None,
            }));
            for _ in 0..1_000 {
                if city.layer.draw.len() == count {
                    break;
                }
                city.frame();
            }
            assert_eq!(city.layer.draw.len(), count, "the tiles drawn");

            city
        }

        fn frame(&mut self) {
            let now = self.console.now.get() + 1_000.0;

            self.console.now.set(now);
            update_alone(&mut self.layer, &crate::Frame::of_view(&self.gpu, &self.view, now));
        }

        /// The map's time at the start of year `at`, then a frame; whether the layer asked for one
        fn go_to(&mut self, at: i64) -> bool {
            let changed = self.layer.set_time(year(at));

            self.frame();

            changed
        }

        /// The colors of the two buildings of each tile drawn
        fn colors(&self) -> Vec<[[u8; 4]; 2]> {
            self.layer
                .draw
                .iter()
                .map(|&tile| {
                    let content = self.layer.content(tile).expect("a tile drawn is loaded");
                    let written = content
                        .tile
                        .colors
                        .as_ref()
                        .and_then(|(table, _)| self.gpu.table_bytes(table));

                    written.map_or([LAYER_COLOR; 2], |rgba| {
                        [0, 4].map(|at| [0, 1, 2, 3].map(|byte| rgba[at + byte]))
                    })
                })
                .collect()
        }
    }

    #[test]
    fn buildings_come_as_the_time_goes_on_and_go_as_it_goes_back() {
        let mut city = City::dated(1, 1920);

        assert_eq!(city.colors(), [[LAYER_COLOR, HIDDEN]]);
        assert!(!city.go_to(1930), "the same buildings stand");
        assert!(city.go_to(1960));
        assert_eq!(city.colors(), [[LAYER_COLOR; 2]]);
        assert!(city.go_to(1890));
        assert_eq!(city.colors(), [[HIDDEN; 2]]);
        assert!(city.go_to(1920));
        assert_eq!(city.colors(), [[LAYER_COLOR, HIDDEN]]);
    }

    #[test]
    fn a_layer_hidden_draws_no_tile_and_all_of_them_once_shown_again() {
        let mut city = City::dated(2, 1960);

        city.layer.shown = false;
        city.frame();
        assert_eq!(city.layer.stats.drawn, 0);
        assert!(!city.layer.solid(16.0), "nothing of it in the scene's depth");
        city.layer.shown = true;
        city.frame();
        assert_eq!(city.layer.stats.drawn, 2);
        assert!(city.layer.solid(16.0));
        assert!(!city.layer.wants_scene_depth(), "no splats to hide behind the scene");
    }

    #[test]
    fn a_tile_back_in_the_view_stands_at_the_time_changed_meanwhile() {
        let mut city = City::dated(1, 1920);
        let paris = std::mem::replace(&mut city.view, view_over(-70.0, -30.0));

        city.frame();
        assert!(city.colors().is_empty(), "out of the view");
        assert!(!city.go_to(1960), "no tile drawn to color again");
        city.view = paris;
        city.frame();
        assert_eq!(city.colors(), [[LAYER_COLOR; 2]]);
    }

    #[test]
    fn buildings_standing_keep_the_color_of_the_application() {
        let mut city = City::dated(1, 1920);
        let asked = Rc::new(Cell::new(0));
        let calls = asked.clone();

        city.layer.set_feature_colors(Some(Rc::new(move |_, count| {
            calls.set(calls.get() + 1);

            Some(RED.repeat(count as usize))
        })));
        city.frame();
        assert_eq!(city.colors(), [[RED, HIDDEN]]);
        city.go_to(1930);
        assert_eq!(asked.get(), 1, "asked again only where other buildings stand");
        city.go_to(1960);
        assert_eq!(city.colors(), [[RED; 2]]);
        city.layer.set_feature_time(None);
        city.go_to(1890);
        assert_eq!(city.colors(), [[RED; 2]], "shown whatever the time");
    }

    #[test]
    fn without_dates_any_more_the_buildings_hidden_are_shown_though_the_application_gives_no_color() {
        let mut city = City::dated(1, 1890);

        // A `featureColor` that throws
        city.layer.set_feature_colors(Some(Rc::new(|_, _| None)));
        city.frame();
        assert_eq!(city.colors(), [[HIDDEN; 2]]);
        city.layer.set_feature_time(None);
        city.frame();
        assert_eq!(city.colors(), [[LAYER_COLOR; 2]]);
    }

    #[test]
    fn colors_of_too_few_features_leave_the_buildings_in_the_layer_s_color_those_not_standing_hidden() {
        let mut city = City::dated(1, 1960);

        city.layer.set_feature_colors(Some(Rc::new(|_, _| Some(RED.to_vec()))));
        city.go_to(1920);
        assert_eq!(city.colors(), [[LAYER_COLOR, HIDDEN]]);
    }

    #[test]
    fn another_property_of_the_dates_reads_them_again() {
        let mut city = City::dated(1, 1920);

        city.layer.set_feature_time(Some(FeatureTime {
            start: None,
            end: Some("built".to_owned()),
        }));
        city.frame();
        assert_eq!(city.colors(), [[HIDDEN, LAYER_COLOR]]);
    }

    #[test]
    fn every_tile_is_colored_again_though_each_frame_crosses_a_date() {
        let tiles = 2 * COLORS_PER_FRAME + 10;
        let mut city = City::dated(tiles, 1920);
        let mut waiting: Vec<bool> = vec![true; tiles];

        // Each frame at a time where other buildings stand than at the last one
        for at in [1890, 1960, 1890] {
            city.go_to(at);
            for (waits, &tile) in waiting.iter_mut().zip(&city.layer.draw) {
                // Its colors still those of 1920
                *waits &= stands_at(city.layer.content(tile).unwrap().colored_for, year(1920));
            }
        }
        assert!(!waiting.contains(&true), "some tiles never colored again");
    }
}
