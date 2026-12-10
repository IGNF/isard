//! A 3D Tiles layer without a GPU: loads a tileset (b3dm / glb meshes, pnts and glTF points, external tilesets, Gaussian
//! splats) and lists its draws for any backend.
//!
//! The tree and its traversal live in `tiles3d::tileset`, the decoding in `isard_layers::city::tiles3d::content` (in the page's decoding
//! workers, or here), the tiles' loading state in `isard_core::loading`; this module fetches, uploads through its
//! backend (`TileBackend`: the GPU's memory natively, the browser's bitmaps on the web), selects and lists. Tiles are
//! fetched and decoded asynchronously, uploaded within a time budget a frame, kept within the map's GPU memory budget
//! (least recently drawn unloaded first), and their requests aborted when they leave the view. Each mesh is drawn with
//! a matrix computed in f64, its vertices in f32 around the tile's center: exact at any zoom, on the plane and on the
//! globe.
//!
//! - `load`: the root tileset and the tiles requested, received and uploaded; `fetch`: the browser's downloads and its
//!   decoding workers; `cache`: the tiles kept on the CPU as decoded; `content`: a tile's content in the GPU's memory
//!
//! A root tileset that cannot be loaded is retried a few times, with a growing pause; meanwhile the layer does not
//! count as loading (the map can go idle), and an error goes to the console.

mod cache;
pub mod content;
#[cfg(target_arch = "wasm32")]
pub mod fetch;
mod load;

use crate::loading::{Loading, LoadingProfile, Memory, Resident as _, State, States, Unloadable};
#[cfg(not(target_arch = "wasm32"))]
pub use content::{MemoryBackend, TileImage, tile_image, upload_mesh};
pub use content::{TileBackend, TileContent, tile_mesh};
#[cfg(target_arch = "wasm32")]
use fetch::{close, close_decoded};
use isard_core::draw::overlay::TilePool;
use isard_core::loading::Readiness;
use isard_geodesy::body as geodesy;
use isard_graphic_engine::renderer::fades::Fades;
use isard_graphic_engine::renderer::tiles3d::{
    BACKFILL_MAX, DrapeLook, FINEST, Look, Ordered, SplatsInto, TileDrape, TileDraws, TilePlace, TilesFrame,
};
use isard_layers::city::tiles3d::content::Mesh;
use isard_map::camera::{self, View};
use isard_scene::overlay::{DRAPE_MARGIN, Drape, DrapeStyle};
use std::cell::RefCell;
use std::collections::{HashSet, VecDeque};
use std::rc::Rc;
use tiles3d::tileset::{self, Tree};
#[cfg(target_arch = "wasm32")]
use wasm_bindgen::{JsCast, JsValue};

/// What a 3D Tiles layer's frame needs: the scene's frame (the GPU's memory, the camera, the view, the drape, the
/// scene's depth), its number, the camera's motion and flight, how tiles load and the budgets of the GPU's memory and
/// of the tiles kept on the CPU
pub struct Tiles3dFrame<'a> {
    /// The scene's frame
    pub scene: &'a isard_scene::Frame<'a>,
    /// The frame's number
    pub number: u64,
    /// The camera moved during the last frames
    pub moving: bool,
    /// The destination of a camera flight, while it flies there: its tiles loaded in advance
    pub flight: Option<&'a View>,
    /// How tiles load and show
    pub loading: LoadingProfile,
    /// What the layers' tiles hold on the GPU, and their budget
    pub memory: Memory,
    /// The budget of the tiles kept on the CPU as decoded (bytes): 0, none kept
    pub tiles_cache: usize,
    /// When the frame's uploads to the GPU stop (ms, `host::now`'s clock; `Map::uploads_until`)
    pub uploads_until: f64,
}

/// The layer's draws: the scene's list of its meshes and points, the tiles with splats
#[derive(Default)]
pub struct Draws {
    /// The tiles of the frame, their uniforms and the list of their meshes and points
    pub scene: TileDraws,
    /// The draws (their place in the frame's tiles) of the tiles with splats, the farthest first
    pub splatted: Vec<usize>,
}

/// A tile's images decoded by the host (one per `Mesh::images`, none where one could not be read)
#[cfg(target_arch = "wasm32")]
pub type Images = Vec<Option<crate::host::Image>>;
/// A tile's images natively (one per `Mesh::images`, none where one could not be read): decoded by the application's
/// decoder, or a KTX2 image's bytes, transcoded for the GPU as they are uploaded
#[cfg(not(target_arch = "wasm32"))]
pub type Images = Vec<Option<Rc<TileImage>>>;

enum Arrival {
    /// Decoded on this thread (no loader)
    Mesh(Rc<Mesh>, Images),
    /// Decoded by a worker: `{ anchor, primitives: [{ vertices, indices, bitmap }] }`
    #[cfg(target_arch = "wasm32")]
    Decoded(JsValue),
    Tileset(Vec<u8>, String),
    /// A worker found a JSON document rather than a mesh (an external tileset behind an extension-less URI): asked
    /// again as a tileset
    #[cfg_attr(not(target_arch = "wasm32"), expect(dead_code, reason = "a worker's answer"))]
    NotMesh,
    Failed,
    /// Outside the allowed origins (`setAllowedOrigins`): never asked again
    #[cfg_attr(
        not(target_arch = "wasm32"),
        expect(dead_code, reason = "the page's allowed origins")
    )]
    Refused,
}

/// What the download of a tile needs, worked out by `Tiles3dLayer::request`
struct TileRequest {
    tile: usize,
    /// The request number (`next_request`)
    id: u32,
    url: String,
    /// A tileset rather than a mesh (by its node, or a JSON document found before)
    is_tileset: bool,
    /// The tile's transform and up axis, for its decoding
    transform: glam::DMat4,
    y_up: bool,
    /// Past the HTTP cache: the tile failed before (the cache may hold the error)
    reload: bool,
    /// The Fetch Priority, `"high"` or `"low"`
    #[cfg_attr(
        not(target_arch = "wasm32"),
        expect(dead_code, reason = "the browser's Fetch Priority")
    )]
    priority: &'static str,
}

/// The virtual tile of the root tileset's arrival
const ROOT: usize = usize::MAX;
/// Tiles at the head of the wants of the view fetched with a high priority (the largest errors in view)
const URGENT_REQUESTS: usize = 4;
/// Tiles whose features' colors are asked for again and uploaded in a frame (`color_features`): a city's colors changed
/// at once spread over a few frames. A tile never colored is colored in the frame it is drawn in, whatever their count:
/// never drawn a frame in the layer's color (a flicker as the tiles refine)
const COLORS_PER_FRAME: usize = 24;
/// While the camera moves, a layer of Gaussian splats is refined to this many times its error: about half as many
/// splats to sort and blend, the detail back once it stops
const MOVING_SPLATS_ERROR: f64 = 2.0;
/// Gaussian splats a layer draws a frame at most: past them its error grows a little each frame (up to
/// `MAX_SPLATS_ERROR` times), coarser tiles drawn, and shrinks back once well under them, the frames kept smooth
const SPLAT_BUDGET: usize = 3_000_000;
const MAX_SPLATS_ERROR: f64 = 16.0;

/// (tile, request number, arrival)
type Inbox = Rc<RefCell<Vec<(usize, u32, Arrival)>>>;

thread_local! {
    /// Request numbers, unique across layers (they share the worker pool)
    static NEXT_REQUEST: std::cell::Cell<u32> = const { std::cell::Cell::new(1) };
}

/// The next request number, never 0 (wrapping): shared by the layers sharing the worker pool
#[must_use]
pub fn next_request() -> u32 {
    NEXT_REQUEST.with(|n| {
        let id = n.get();

        n.set(id.wrapping_add(1).max(1));

        id
    })
}

/// Where the root tileset is
enum Root {
    /// Loading: the attempt number (0: the first)
    Loading(u32),
    Ready(usize),
    /// Given up after `isard_core::loading::ROOT_ATTEMPTS` attempts, or not a tileset
    Failed,
}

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
    /// Memory of the tiles kept on the CPU as decoded, bytes
    pub cached_bytes: usize,
    /// Tiles known in the tree (external tilesets included once loaded)
    pub tiles: usize,
    /// Gaussian splats drawn
    pub splats: usize,
}

/// A 3D Tiles layer: the tile tree (grown by external tilesets), the state of each tile's content, its requests and
/// uploads, and the frame's draws
#[expect(
    clippy::struct_excessive_bools,
    reason = "independent settings of the layer (facades, textures compressed, geoid, focus), not a state machine"
)]
pub struct Tiles3dLayer<B: TileBackend> {
    url: String,
    /// The tile tree (grown by external tilesets)
    pub tree: Tree,
    root: Root,
    states: States<TileContent>,
    inbox: Inbox,
    /// Arrived, waiting for their upload
    queue: VecDeque<(usize, Arrival)>,
    /// Tiles whose content turned out to be a tileset (by its first bytes, the URI not telling)
    json: HashSet<usize>,
    /// Pool of decoding workers (`load(id, url, transform, yUp) → Promise`, `abort(id)`); None: decoding here
    #[cfg(target_arch = "wasm32")]
    loader: Option<JsValue>,
    /// The frame's draws: the scene's list, the tiles with splats
    pub draws: Draws,
    /// What makes its tiles' content in the GPU's memory, and sorts the splats it sorts itself
    pub backend: B,
    /// The walls of its untextured meshes show their windows: glass by day, some lit at night (`setTiles3dFacades`)
    pub facades: bool,
    /// Its tiles' opaque images compressed for the GPU in the workers, BC1 or ETC1 (`setTiles3dCompressTextures`; on by
    /// default)
    pub compress_textures: bool,
    /// A raster layer draped on its meshes (`setDrape`)
    pub drape: Option<DrapeStyle>,
    /// Its tiles fading in and out as they come and go (`loading: 'smooth'`)
    fades: Fades,
    /// The page tables of the drape over the tiles drawn, by tile (`update_drapes`)
    tables: Vec<Option<Drape>>,
    /// Screen-space error (CSS pixels) above which a tile is refined
    pub max_error: f64,
    /// The factor of the error that keeps its splats within `SPLAT_BUDGET` (1 under it)
    splat_error: f64,
    /// A box loaded to its finest tiles, first, in view or not (`setTiles3dFocus`)
    pub focus: Option<tileset::Focus>,
    /// The tiles were selected with `focus` since it was set: `focus_pending` counts its tiles
    pub focus_selected: bool,
    /// 0 to 1
    pub opacity: f32,
    /// A color tinting the textures, and of the untextured meshes (RGB 0-1)
    pub color: Option<[f32; 3]>,
    /// The page's colors of a tile's features (`setTiles3dFeatureColors`): `(properties, count) → Uint8Array`, RGBA
    /// for each feature (alpha 0: the layer's color, 1: hidden); none: the layer's color for all
    pub feature_colors: Option<FeatureColors>,
    /// Raised with each new `feature_colors`: the tiles holding an older version ask for theirs again
    pub colors_version: u32,
    /// Its heights are altitudes (NGF-IGN69): each tile raised by the French geoid onto the relief
    pub geoid: bool,
    /// Size of the points (CSS pixels)
    pub point_size: f64,
    /// Counters of the last frame
    pub stats: Tiles3dStats,
    /// Its tiles kept on the CPU as decoded, uploaded again from there (`cache`)
    cache: cache::Cache,
    /// Buffers of `prepare`, kept from frame to frame
    stale: Vec<Loading>,
    requests: Vec<usize>,
    /// The selection of the last frame and the traversal's buffers, reused (`tileset::select_into`)
    selection: tileset::Selection,
    scratch: tileset::Scratch,
    /// The selection of a camera flight's destination (`Frame::flight`) and its buffers
    destination: (tileset::Selection, tileset::Scratch),
    redraw: Rc<dyn Fn()>,
}

impl<B: TileBackend> Tiles3dLayer<B> {
    /// The first feature of the tiles drawn in the last frame whose properties `matches` takes (`(properties) =>
    /// boolean`), the finest tiles first: its properties and its index in its tile
    #[cfg(target_arch = "wasm32")]
    pub fn find(&self, matches: &js_sys::Function) -> Option<(JsValue, u32)> {
        self.selection
            .draw
            .iter()
            .chain(&self.selection.backfill)
            .find_map(|&tile| {
                let Some(State::Ready(mesh)) = self.states.get(tile) else {
                    return None;
                };
                let list = mesh.properties.as_ref()?.dyn_ref::<js_sys::Array>()?;
                // A function that throws matches nothing
                let index = list.find_index(&mut |properties, _, _| {
                    matches
                        .call1(&JsValue::NULL, &properties)
                        .is_ok_and(|answer| answer.is_truthy())
                });

                u32::try_from(index).ok().map(|i| (list.get(i), i))
            })
    }

    /// The first feature of the tiles drawn in the last frame that `matches` takes (its tile's properties, its row),
    /// the finest tiles first: its tile's properties and its index in its tile
    #[cfg(not(target_arch = "wasm32"))]
    pub fn find(
        &self,
        matches: &dyn Fn(&isard_layers::city::tiles3d::metadata::Properties, usize) -> bool,
    ) -> Option<(Rc<isard_layers::city::tiles3d::metadata::Properties>, u32)> {
        self.selection
            .draw
            .iter()
            .chain(&self.selection.backfill)
            .find_map(|&tile| {
                let Some(State::Ready(mesh)) = self.states.get(tile) else {
                    return None;
                };
                let properties = mesh.properties.as_ref()?;
                let row = (0..properties.features.len()).find(|&row| matches(properties, row))?;

                Some((properties.clone(), u32::try_from(row).ok()?))
            })
    }

    /// The tile and the index in it of a handle of the last picking pass (a feature, or the tile as a whole)
    pub fn picked_feature(&self, index: u32) -> Option<(&TileContent, u32)> {
        self.draws
            .scene
            .picked
            .iter()
            .rev()
            .find(|(base, _)| *base <= index)
            .and_then(|&(base, tile)| match self.states.get(tile) {
                Some(State::Ready(mesh)) if index - base < mesh.tile.mesh.feature_count.max(1) => {
                    Some((mesh, index - base))
                }
                _ => None,
            })
    }

    /// The tiles meeting the focus box still to load in the last frame; None before a frame selected them with this
    /// box, before the root tileset is there (nothing known to load yet) or after it failed
    pub fn focus_pending(&self) -> Option<usize> {
        (self.focus_selected && matches!(self.root, Root::Ready(_))).then_some(self.selection.focus_pending)
    }

    /// Starts fetching the root tileset `url`; `loader` decodes in workers if any, `redraw` is called when something
    /// arrives
    pub fn new(
        backend: B,
        url: String,
        max_error: f64,
        #[cfg(target_arch = "wasm32")] loader: Option<JsValue>,
        redraw: &Rc<dyn Fn()>,
    ) -> Self {
        let layer = Self {
            url,
            tree: Tree::default(),
            root: Root::Loading(0),
            states: States::default(),
            inbox: Rc::default(),
            queue: VecDeque::new(),
            json: HashSet::new(),
            #[cfg(target_arch = "wasm32")]
            loader,
            draws: Draws::default(),
            backend,
            facades: false,
            compress_textures: true,
            drape: None,
            fades: Fades::default(),
            tables: Vec::new(),
            max_error,
            splat_error: 1.0,
            focus: None,
            focus_selected: false,
            opacity: 1.0,
            color: None,
            feature_colors: None,
            colors_version: 0,
            geoid: false,
            point_size: 2.0,
            stats: Tiles3dStats::default(),
            cache: cache::Cache::default(),
            stale: Vec::new(),
            requests: Vec::new(),
            selection: tileset::Selection::default(),
            scratch: tileset::Scratch::default(),
            destination: Default::default(),
            redraw: redraw.clone(),
        };

        layer.fetch_root(0.0);

        layer
    }

    /// The drape's page table of each tile drawn (and of its stand-ins) over its bounding sphere's square, updated as
    /// the raster's tiles come (`Drape::update`); the tables of the tiles no longer drawn dropped, all of them without
    /// a drape. A table a tile: one over the layer's view would take a coarser level past its cells, the finest tiles
    /// of an ortho left out
    fn update_drapes(&mut self, gpu: &dyn isard_rhi::memory::Gpu, source: Option<&dyn TilePool>) {
        let drawn: HashSet<usize> = source
            .map(|_| {
                self.selection
                    .draw
                    .iter()
                    .chain(&self.selection.backfill)
                    .copied()
                    .chain(self.fades.leaving())
                    .collect()
            })
            .unwrap_or_default();

        for (tile, slot) in self.tables.iter_mut().enumerate() {
            if !drawn.contains(&tile) {
                *slot = None;
            }
        }

        let Some(source) = source else {
            return;
        };

        for &tile in &drawn {
            let node = &self.tree.nodes[tile];
            let center = isard_geodesy::crs::mercator(node.geodetic.x, node.geodetic.y);
            // The sphere's radius in Mercator units at its latitude
            let radius = node.radius
                / (std::f64::consts::TAU * geodesy::Body::EARTH.radius * node.geodetic.y.to_radians().cos().max(1e-6))
                + DRAPE_MARGIN;

            if self.tables.len() <= tile {
                self.tables.resize_with(tile + 1, || None);
            }
            self.tables[tile].get_or_insert_with(Drape::default).update(
                gpu,
                (center - radius, center + radius),
                source,
            );
        }
    }

    /// The colors of the features of `tiles` that hold none of the current version (`feature_colors`): asked of the
    /// page's function with the tile's properties (one call a tile), uploaded as the tile's table. The tiles never
    /// colored all; the others at most `recolored` (`COLORS_PER_FRAME` a frame, counted down: a city's colors changed
    /// at once, the old ones kept meanwhile): whether some are left for the next frames
    fn color_features(&mut self, gpu: &dyn isard_rhi::memory::Gpu, tiles: &[usize], recolored: &mut usize) -> bool {
        let Some(colors) = &self.feature_colors else {
            return false;
        };
        let mut left = false;

        for &tile in tiles {
            let Some(State::Ready(mesh)) = self.states.get_mut(tile) else {
                continue;
            };

            if mesh.colors_asked == self.colors_version {
                continue;
            }
            if mesh.colors_asked > 0 {
                if *recolored == 0 {
                    left = true;
                    continue;
                }
                *recolored -= 1;
            }
            mesh.colors_asked = self.colors_version;

            // A function that fails or answers something else leaves the tile in the layer's color
            let Some(rgba) = ask_colors(colors, mesh) else {
                continue;
            };

            mesh.tile.color_features(gpu, &rgba, self.colors_version);
        }

        left
    }

    /// Selects the tiles of the view from `root` (`tileset::select_into`, into the selection of the last frame), and
    /// aborts the downloads of tiles that left the view; `coarse`: to `MOVING_SPLATS_ERROR` times the error. During a
    /// camera flight (`flight`: its destination), the view's tiles only where nothing covers them, then the
    /// destination's: the levels flown through skipped, the destination there on arrival
    fn select_tiles(&mut self, view: &camera::View, root: usize, coarse: bool, flight: Option<&camera::View>) {
        let now = crate::host::now();
        let states = &self.states;
        let ready = |i| Readiness::of(states.get(i), now);
        let refinement = tileset::Refinement {
            max_error: self.max_error * self.splat_error * if coarse { MOVING_SPLATS_ERROR } else { 1.0 },
            focus: self.focus,
            flight: flight.is_some(),
        };

        tileset::select_into(
            &self.tree,
            root,
            view,
            refinement,
            &ready,
            &mut self.selection,
            &mut self.scratch,
        );
        if let Some(destination) = flight {
            let (selected, scratch) = &mut self.destination;
            let refinement = tileset::Refinement {
                flight: false,
                ..refinement
            };

            tileset::select_into(&self.tree, root, destination, refinement, &ready, selected, scratch);

            // After the view's, as many as the requests allow; kept loading as the view's
            let asked: HashSet<usize> = self.selection.request.iter().copied().collect();

            self.selection
                .request
                .extend(selected.request.iter().filter(|i| !asked.contains(i)));
            self.selection.visible.extend(&selected.visible);
        }

        self.focus_selected = true;

        let mut stale = std::mem::take(&mut self.stale);

        self.states.take_stale(&self.selection.visible, now, &mut stale);
        for loading in stale.drain(..) {
            self.abort(&loading);
        }
        self.stale = stale;
    }

    /// Requests the tiles to load, as many as the frame allows within the map's GPU budget, then the siblings to
    /// prefetch
    fn request_tiles(&mut self, max_requests: usize, memory: Memory) {
        let mut requests = std::mem::take(&mut self.requests);

        self.states.plan_requests(
            &self.selection.request,
            &self.selection.prefetch,
            max_requests,
            memory,
            &mut requests,
        );
        // Urgent: the tiles at the head of the view's wants (largest error first: the most visible gaps), those in
        // flight counted; not the prefetched siblings. Not the first ones asked in the frame: a layer asking a few at a
        // time would ask them all urgently, and the batch of a layer asking many at once (its first frame) would wait
        // behind them for good on a server they share (HTTP/1.1: six connections, the low priorities after the high)
        let head: [Option<usize>; URGENT_REQUESTS] = std::array::from_fn(|k| self.selection.request.get(k).copied());

        for &i in &requests {
            self.request(i, head.contains(&Some(i)));
        }
        self.requests = requests;
    }

    /// The counters of this frame (`stats`); the downloads in flight and those of them prefetching
    fn update_stats(&mut self) -> (usize, usize) {
        let selection = &self.selection;
        let prefetching = selection
            .prefetch
            .iter()
            .filter(|&&i| self.states.is_loading(i))
            .count();
        let (in_flight, loaded, gpu_bytes) = self.states.counts();

        self.stats = Tiles3dStats {
            drawn: selection.draw.len() + selection.backfill.len(),
            loaded,
            in_flight: in_flight.saturating_sub(prefetching),
            prefetching,
            gpu_bytes,
            cached_bytes: self.cache.bytes(),
            tiles: self.tree.nodes.len(),
            splats: self.splats_drawn(),
        };

        (in_flight, prefetching)
    }

    /// The error's factor kept within the splats' budget, from the splats of this frame: coarser past it, finer again
    /// well under it; whether it changed (a frame asked while it moves)
    fn keep_splats_to_budget(&mut self) -> bool {
        let splats = self.stats.splats;
        let before = self.splat_error;

        if splats > SPLAT_BUDGET {
            self.splat_error = (self.splat_error * 1.15).min(MAX_SPLATS_ERROR);
        } else if splats < SPLAT_BUDGET * 6 / 10 {
            self.splat_error = (self.splat_error / 1.05).max(1.0);
        }

        (self.splat_error - before).abs() > f64::EPSILON
    }

    /// Receives and uploads, selects, loads, prepares the draws; true while tiles are loading
    pub fn prepare(&mut self, frame: &Tiles3dFrame, gpu: &B::Gpu<'_>) -> bool {
        self.receive(frame, gpu);

        let root = match self.root {
            Root::Ready(root) => root,
            // The first attempt counts as loading; while retrying, or given up, the layer does not hold the map back
            Root::Loading(attempt) => return attempt == 0,
            Root::Failed => return false,
        };

        // Splats drawn in the last frame: a layer of them
        let coarse = frame.moving && self.stats.splats > 0;

        self.select_tiles(frame.scene.view, root, coarse, frame.flight);
        self.request_tiles(frame.loading.mesh_requests, frame.memory);

        // Every tile of the view is kept, those loaded and waiting for their siblings too (a parent stands in until all
        // its children are ready): unloaded past the budget (`Engine::keep_to_budget`), they would be asked again, and
        // so on
        let selection = std::mem::take(&mut self.selection);

        self.states.touch(&selection.visible, frame.number);
        self.states.touch(&selection.draw, frame.number);
        self.states.touch(&selection.backfill, frame.number);

        // The tiles that came fade in, those that went stay a while fading out (kept loaded meanwhile)
        let states = &self.states;
        let can_leave = |tile| matches!(states.get(tile), Some(State::Ready(mesh)) if !mesh.has_splats());
        let fading = self.fades.update(
            selection.draw.iter().chain(&selection.backfill).copied(),
            can_leave,
            crate::host::now(),
            frame.loading.fade_ms,
        );
        let leaving: Vec<usize> = self.fades.leaving().collect();

        self.states.touch(&leaving, frame.number);

        // The tiles drawn and those drawn under them while their children load, each colored before it is drawn
        let mut recolored = COLORS_PER_FRAME;
        let drawn_left = self.color_features(frame.scene.gpu, &selection.draw, &mut recolored);
        let colors_left = self.color_features(frame.scene.gpu, &selection.backfill, &mut recolored) || drawn_left;

        self.selection = selection;

        let drape = frame.scene.drape.zip(self.drape);

        self.update_drapes(frame.scene.gpu, drape.map(|(source, _)| source));
        self.prepare_draws(frame, drape);

        let (in_flight, prefetching) = self.update_stats();
        let adjusting = self.keep_splats_to_budget();

        // Coarse while moving: a frame once the camera stops, to the full detail
        if !self.queue.is_empty() || colors_left || coarse || adjusting || fading {
            (self.redraw)();
        }

        in_flight > prefetching || !self.queue.is_empty()
    }

    /// The colors of its features asked of the page (`feature_colors`)
    const fn colored(&self) -> bool {
        self.feature_colors.is_some()
    }

    /// Its tiles' content by their index in the tree, as the scene's draws read it
    #[must_use]
    pub fn content(&self, tile: usize) -> Option<&TileContent> {
        match self.states.get(tile) {
            Some(State::Ready(mesh)) => Some(mesh),
            _ => None,
        }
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

    /// The tiles of the frame to draw (the selected ones, then their stand-ins), their uniforms written and their
    /// draws listed by the scene, their splats sorted; `drape`: the raster draped on the layer
    fn prepare_draws(&mut self, frame: &Tiles3dFrame, drape: Option<(&dyn TilePool, DrapeStyle)>) {
        let mut draws = std::mem::take(&mut self.draws);
        let level = |i: usize| {
            let depth = (self.tree.nodes[i].depth + 1).min(u32::from(BACKFILL_MAX));

            (i, u8::try_from(depth).unwrap_or(BACKFILL_MAX))
        };
        let view = frame.scene.view;
        // The stand-ins, then the tiles fading out, drawn as stand-ins too: only where the tiles replacing them (drawn
        // before) are not drawn yet
        let levels = self.selection.backfill.iter().map(|&i| level(i));
        let order = self
            .selection
            .draw
            .iter()
            .map(|&i| (i, FINEST))
            .chain(levels)
            .chain(self.fades.leaving().map(level))
            .filter_map(|(tile, reference)| {
                let Some(State::Ready(mesh)) = self.states.get(tile) else {
                    return None;
                };

                let table = drape.and_then(|_| self.tables.get(tile)?.as_ref());
                let anchor = mesh.tile.mesh.anchor;

                Some(Ordered {
                    tile,
                    reference,
                    content: &mesh.tile,
                    fade: self.fades.weight(tile),
                    place: tile_place(view, anchor),
                    drape: table.and_then(|table| tile_drape(table, anchor)),
                    page: table.and_then(Drape::texture).map(isard_rhi::memory::Table::object),
                })
            });
        let look = Look {
            color: self.color,
            opacity: self.opacity,
            facades: self.facades,
            point_size: self.point_size,
            colored: self.colored(),
            drape: drape.map(|(source, style)| DrapeLook {
                strength: style.strength(source, self.opacity),
                all_faces: style.all_faces,
                pool: source.pool().object(),
            }),
        };
        let scene = frame.scene;
        let tiles_frame = TilesFrame {
            size: (scene.camera.width, scene.camera.height),
            pixel_ratio: scene.pixel_ratio,
            night: scene.night,
        };

        draws.scene.prepare((scene.gpu, &tiles_frame), order, &look);
        self.sort_splats(frame, &mut draws);

        // The scene's splats sorted and projected by the kernels, drawn off the frame's pass, single-sampled, hidden by
        // the scene's depth, then laid over the frame (`SplatsInto::Alone`); in the frame without the scene's depth
        let tiles: Vec<usize> = draws.scene.drawn().map(|(tile, _)| tile).collect();
        let states = &self.states;
        let camera = frame.scene.camera;
        let size = (
            (camera.width * frame.scene.pixel_ratio).round() as u32,
            (camera.height * frame.scene.pixel_ratio).round() as u32,
        );
        let into = frame
            .scene
            .images
            .scene_depth
            .map_or(SplatsInto::Frame, |depth| SplatsInto::Alone { size, depth });

        draws.scene.list_splats(frame.scene.gpu, (&draws.splatted, into), |k| {
            match states.get(*tiles.get(k)?) {
                Some(State::Ready(mesh)) => Some(&mesh.tile),
                _ => None,
            }
        });
        self.draws = draws;
    }

    /// The tiles with splats, the farthest first; those the view turned from sorted again on the GPU (as many as there
    /// are)
    fn sort_splats(&mut self, frame: &Tiles3dFrame, draws: &mut Draws) {
        let tiles: Vec<usize> = draws.scene.drawn().map(|(tile, _)| tile).collect();
        // The tiles with splats, the farthest first, each with the view's direction in its frame (the scene's order)
        let view = frame.scene.view;
        let by_depth =
            isard_graphic_engine::renderer::splats::splat_order(tiles.iter().enumerate().filter_map(|(k, &tile)| {
                match self.states.get(tile) {
                    Some(State::Ready(mesh)) if mesh.has_splats() => {
                        Some((k, view.view_proj * view.ecef_matrix(mesh.tile.mesh.anchor)))
                    }
                    _ => None,
                }
            }));

        for &(k, direction) in &by_depth {
            let Some(State::Ready(mesh)) = tiles.get(k).and_then(|&tile| self.states.get_mut(tile)) else {
                continue;
            };

            mesh.prepare_splats(frame.scene.gpu, direction);
        }

        draws.splatted.clear();
        draws.splatted.extend(by_depth.into_iter().map(|(k, _)| k));
    }
}

impl<B: TileBackend + 'static> isard_map::map::layers::Layer for Tiles3dLayer<B> {
    fn drape(&self) -> Option<u32> {
        self.drape.map(|d| d.raster)
    }

    fn pickable(&self) -> bool {
        !self.draws.scene.picked.is_empty()
    }
}

impl<B: TileBackend + 'static> crate::layer::LayerState for Tiles3dLayer<B> {
    fn repeats(&self) -> bool {
        false
    }

    fn held(&self) -> usize {
        self.states.counts().2
    }

    fn unloadable(&self, frame: u64, layer: usize, out: &mut Vec<Unloadable<(usize, usize)>>) {
        self.states.unloadable(frame, |i| (layer, i), out);
    }

    fn unload(&mut self, tile: usize) {
        if let Some(State::Ready(mesh)) = self.states.get(tile) {
            self.cache.touch(tile, mesh.used());
        }
        self.states.replace(tile, State::Unloaded);
    }

    fn cached(&self) -> usize {
        self.cache.bytes()
    }

    fn cache_candidates(&self, layer: usize, out: &mut Vec<Unloadable<(usize, usize)>>) {
        let drawn = |tile| match self.states.get(tile) {
            Some(State::Ready(mesh)) => Some(mesh.used()),
            _ => None,
        };

        self.cache.candidates(layer, drawn, out);
    }

    fn uncache(&mut self, tile: usize) {
        self.cache.remove(tile);
    }

    fn solid(&self) -> bool {
        true
    }

    fn carries_ground(&self) -> bool {
        true
    }
}

/// Where a tile about `anchor` (ECEF) is drawn from in `view`: its matrices worked out in f64, its anchor's up and
/// height over the ellipsoid
#[must_use]
pub fn tile_place(view: &View, anchor: glam::DVec3) -> TilePlace {
    let local = view.ecef_matrix(anchor);
    let geodetic = geodesy::from_ecef(anchor);
    let [_, _, up] = geodesy::enu(geodetic.x, geodetic.y);

    TilePlace {
        to_clip: view.view_proj * local,
        local,
        up,
        height: geodetic.z,
    }
}

/// The drape of a tile about `anchor` from its page table, once built
fn tile_drape(table: &Drape, anchor: glam::DVec3) -> Option<TileDrape> {
    let (first, level) = table.table()?;

    Some(TileDrape {
        first,
        level,
        rows: isard_graphic_engine::renderer::pages::drape_rows(
            |p| {
                let g = isard_geodesy::body::from_ecef(p);

                table.cells(isard_geodesy::crs::mercator(g.x, g.y))
            },
            anchor,
        ),
    })
}

/// The page's colors of a tile's features: `(properties, count) → Uint8Array`, RGBA for each feature (alpha 0: the
/// layer's color, 1: hidden)
#[cfg(target_arch = "wasm32")]
pub type FeatureColors = js_sys::Function;
/// The application's colors of a tile's features natively: from its features' properties (none without) and their
/// count, RGBA for each feature (alpha 0: the layer's color, 1: hidden); None: the layer's color for all
#[cfg(not(target_arch = "wasm32"))]
pub type FeatureColors = Rc<dyn Fn(Option<&isard_layers::city::tiles3d::metadata::Properties>, u32) -> Option<Vec<u8>>>;

/// The colors of a tile's features, asked of the page's function
#[cfg(target_arch = "wasm32")]
fn ask_colors(colors: &FeatureColors, mesh: &TileContent) -> Option<Vec<u8>> {
    let properties = mesh.properties.clone().unwrap_or(JsValue::UNDEFINED);

    colors
        .call2(
            &JsValue::NULL,
            &properties,
            &JsValue::from(mesh.tile.mesh.feature_count),
        )
        .ok()
        .and_then(|answer| answer.dyn_into::<js_sys::Uint8Array>().ok())
        .map(|bytes| bytes.to_vec())
}

/// The colors of a tile's features, asked of the application's function
#[cfg(not(target_arch = "wasm32"))]
fn ask_colors(colors: &FeatureColors, mesh: &TileContent) -> Option<Vec<u8>> {
    colors(mesh.properties.as_deref(), mesh.tile.mesh.feature_count)
}

/// Frees what an arrival holds outside the wasm heap (decoded images)
#[cfg(target_arch = "wasm32")]
fn discard(arrival: Arrival) {
    match arrival {
        Arrival::Mesh(_, images) => close(images),
        Arrival::Decoded(tile) => close_decoded(&tile),
        Arrival::Tileset(..) | Arrival::NotMesh | Arrival::Failed | Arrival::Refused => {}
    }
}

/// Frees what an arrival holds: natively, all of it dropped with it
#[cfg(not(target_arch = "wasm32"))]
fn discard(_arrival: Arrival) {}

impl<B: TileBackend> Drop for Tiles3dLayer<B> {
    /// Stops the downloads and frees the decoded images still waiting
    fn drop(&mut self) {
        for i in 0..self.states.len() {
            if let Some(State::Loading(loading)) = self.states.get(i) {
                self.abort(loading);
            }
        }
        for (_, arrival) in self.queue.drain(..) {
            discard(arrival);
        }
        for (_, _, arrival) in self.inbox.borrow_mut().drain(..) {
            discard(arrival);
        }
    }
}

impl Tiles3dFrame<'_> {
    /// A 3D Tiles layer's frame from the scene's and what loading layers read (`FrameLoading`)
    #[must_use]
    pub fn of<'a>(scene: &'a isard_scene::Frame<'a>, loading: &crate::layer::FrameLoading<'a>) -> Tiles3dFrame<'a> {
        Tiles3dFrame {
            scene,
            number: loading.number,
            moving: loading.moving,
            flight: loading.flight,
            loading: loading.loading,
            memory: loading.memory,
            tiles_cache: loading.tiles_cache,
            uploads_until: loading.uploads_until,
        }
    }
}

/// Its draws as the scene lists them, its tiles' content by their index in the tree
impl<B: TileBackend> isard_graphic_engine::renderer::draw::Resources for Tiles3dLayer<B> {
    fn mesh(
        &self,
        draw: &isard_graphic_engine::renderer::draw::Draw,
    ) -> Option<isard_graphic_engine::renderer::draw::Mesh<'_>> {
        self.draws
            .scene
            .mesh(draw, |tile| self.content(tile).map(|content| &content.tile))
    }

    fn bindings(
        &self,
        draw: &isard_graphic_engine::renderer::draw::Draw,
    ) -> Option<isard_graphic_engine::renderer::draw::Bindings<'_>> {
        self.draws
            .scene
            .bindings(draw, |tile| self.content(tile).map(|content| &content.tile))
    }

    fn offscreen(
        &self,
        _: &isard_graphic_engine::renderer::draw::DrawList,
    ) -> Option<isard_graphic_engine::renderer::graph::Target<'_>> {
        self.draws.scene.target()
    }
}

/// The groups of the scene's dispatches: its splats' sort and projection
impl<B: TileBackend> isard_graphic_engine::renderer::compute::Dispatched for Tiles3dLayer<B> {
    fn groups(
        &self,
        dispatch: &isard_graphic_engine::renderer::compute::Dispatch,
    ) -> Option<[isard_rhi::memory::Group<'_>; isard_graphic_engine::renderer::compute::KERNEL_GROUPS]> {
        let scene = &self.draws.scene;

        scene.dispatch_groups(dispatch, &self.content(scene.dispatch_tile(dispatch)?)?.tile)
    }
}

/// A 3D Tiles layer of a host drawing through the GPU's memory alone (natively: Metal), prepared as the scene's
/// layers are, its budgets from the map (`prepare_loading`)
#[cfg(not(target_arch = "wasm32"))]
impl crate::layer::SceneLayer for Tiles3dLayer<MemoryBackend> {
    /// Without the map's budgets: loaded as they come, kept without limit
    fn prepare(&mut self, frame: &isard_scene::Frame<'_>) -> bool {
        let loading = crate::layer::FrameLoading {
            number: 0,
            moving: false,
            flight: None,
            loading: LoadingProfile::IMMEDIATE,
            memory: Memory {
                held: 0,
                budget: usize::MAX,
            },
            tiles_cache: 0,
            uploads_until: crate::host::now() + LoadingProfile::IMMEDIATE.upload_budget_ms,
        };

        self.prepare_loading(frame, &loading)
    }

    fn prepare_loading(&mut self, frame: &isard_scene::Frame<'_>, loading: &crate::layer::FrameLoading<'_>) -> bool {
        let tiles = Tiles3dFrame::of(frame, loading);

        Tiles3dLayer::prepare(self, &tiles, frame.gpu)
    }

    fn list(
        &self,
    ) -> (
        &isard_graphic_engine::renderer::draw::DrawList,
        &dyn isard_graphic_engine::renderer::draw::Resources,
    ) {
        (self.draws.scene.list(), self)
    }

    fn dispatches(
        &self,
    ) -> Option<(
        &isard_graphic_engine::renderer::compute::DispatchList,
        &dyn isard_graphic_engine::renderer::compute::Dispatched,
    )> {
        Some((self.draws.scene.dispatches(), self))
    }
}
