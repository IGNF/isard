//! A 3D Tiles layer without a GPU: loads a tileset (b3dm / glb meshes, pnts and glTF points, external tilesets, Gaussian
//! splats) and lists its draws for any backend.
//!
//! The tiles read from the tileset (its external tilesets and implicit subtrees too) are `isard_layers`'
//! `city::tiles3d::source`; which of them the view wants, draws and loads, `isard_graphic_engine::streaming` (each
//! tile's content on the GPU the content of its node), measured by `isard_map::camera::volumes`; the decoding is
//! `isard_layers::city::tiles3d::content` (in the page's decoding workers, or here). This module fetches what the
//! streaming asks, uploads through its backend (`TileBackend`: the GPU's memory natively, the browser's bitmaps on the
//! web), and lists the draws. Tiles are fetched and decoded asynchronously, uploaded within a time budget a frame, kept
//! within the map's GPU memory budget (least recently drawn unloaded first), and their requests aborted once they have
//! left the view a while. Each mesh is drawn with a matrix computed in f64, its vertices in f32 around the tile's
//! center: exact at any zoom, on the plane and on the globe.
//!
//! - `load`: the tiles' and tilesets' tasks, their arrivals received and uploaded; `content`: a tile's content in the
//!   GPU's memory
//!
//! The root tileset is the content of the streaming's first node: one that cannot be loaded is asked again after a
//! growing pause, with an error in the console each time; meanwhile the layer does not count as loading (the map can
//! go idle).

pub mod content;
mod load;

use crate::loading::{LoadingProfile, Memory, Resident as _, Unloadable};
#[cfg(not(target_arch = "wasm32"))]
pub use content::{MemoryBackend, TileImage, tile_image, upload_mesh};
pub use content::{TileBackend, TileContent, tile_content, tile_mesh};
use glam::{DMat4, DVec2};
use isard_geodesy::body as geodesy;
use isard_graphic_engine::renderer::fades::Fades;
use isard_graphic_engine::renderer::overlay::{DRAPE_MARGIN, Drape, DrapeStyle};
use isard_graphic_engine::renderer::pages::SourcePages;
use isard_graphic_engine::renderer::tiles3d::{
    BACKFILL_MAX, DrapeLook, FINEST, Look, Ordered, SplatsInto, TileDrape, TileDraws, TilePlace, TilesFrame,
};
use isard_graphic_engine::spatial::HAS_CONTENT;
use isard_graphic_engine::streaming::{Policy, SIBLINGS, Streaming};
use isard_layers::city::splats::{self, Placement};
use isard_layers::city::tiles3d::content::Mesh;
use isard_layers::city::tiles3d::source::{COVERAGE_LEVELS, Tiles3dSource};
use isard_layers::city::tiles3d::task::ContentTasks;
use isard_map::camera::View;
use isard_map::camera::volumes::{Focus, StreamedVolumes, Volume};
#[cfg(target_arch = "wasm32")]
pub use load::close;
use std::cell::RefCell;
use std::collections::{HashMap, HashSet, VecDeque};
use std::rc::Rc;
#[cfg(target_arch = "wasm32")]
use wasm_bindgen::{JsCast, JsValue};

/// What a 3D Tiles layer's frame needs: the scene's frame (the GPU's memory, the camera, the view, the drape, the
/// scene's depth), its number, the camera's motion and flight, how tiles load and the budget of the GPU's memory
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

/// A tile's images as the page's decoding workers prepared them (one per `Mesh::images`, none where one could not be
/// read): an `ImageBitmap`, or a texture compressed or transcoded (`CompressedTexture`)
#[cfg(target_arch = "wasm32")]
pub type Images = Vec<Option<JsValue>>;
/// A tile's images natively (one per `Mesh::images`, none where one could not be read): decoded by the application's
/// decoder, or a KTX2 image's bytes, transcoded for the GPU as they are uploaded
#[cfg(not(target_arch = "wasm32"))]
pub type Images = Vec<Option<Rc<TileImage>>>;

enum Arrival {
    /// A tile decoded by its task, with its images
    Mesh(Rc<Mesh>, Images),
    /// A tileset or an implicit subtree, and its URL
    Tileset(Vec<u8>, String),
    Failed,
    /// Outside the allowed origins (`setAllowedOrigins`): never asked again
    Refused,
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

/// What a 3D Tiles layer is made from (`Map::add_tiles3d`): the page's `addTiles3d` and `addSplats`, the native
/// application's `--tiles3d`
pub struct Tiles3dOptions {
    /// Its tileset's URL; with `splats`, a file of Gaussian splats' URL
    pub url: String,
    /// Screen-space error (CSS pixels) above which a tile is refined
    pub max_error: f64,
    /// Its heights are altitudes (NGF-IGN69): each tile raised by the French geoid onto the relief
    pub geoid: bool,
    /// Its tiles' opaque images compressed for the GPU in the workers, BC1 or ETC1
    pub compress_textures: bool,
    /// `url` is a file of Gaussian splats placed so (`map.addSplats`), not a tileset
    pub splats: Option<Placement>,
}

impl<L: crate::layer::LayerState + ?Sized, C> crate::map::Map<L, C> {
    /// Adds a 3D Tiles layer made from `options` over the map's other layers, its tiles' content made by `backend` and
    /// loaded by the map's 3D Tiles tasks from its first frame (`redraw` called when something arrives); returns its id.
    /// Every backend adds its layers so: wgpu's (`addTiles3d`), Metal's
    pub fn add_tiles3d<B: TileBackend>(&mut self, backend: B, options: Tiles3dOptions, redraw: &Rc<dyn Fn()>) -> u32
    where
        Box<L>: From<Tiles3dLayer<B>>,
    {
        let mut layer = Tiles3dLayer::new(
            backend,
            options.url,
            options.max_error,
            self.tiles3d_tasks.clone(),
            redraw,
        );

        if let Some(placement) = &options.splats {
            layer.place_splats(placement);
        }
        layer.geoid = options.geoid;
        layer.compress_textures = options.compress_textures;

        self.layers.add(crate::map::Slot::Layer(Box::from(layer)))
    }
}

/// A 3D Tiles layer: the tiles read from its tileset, their streaming (which the view wants, each one's content), its
/// requests and uploads, and the frame's draws
#[expect(
    clippy::struct_excessive_bools,
    reason = "independent settings of the layer (facades, textures compressed, geoid, focus), not a state machine"
)]
pub struct Tiles3dLayer<B: TileBackend> {
    url: String,
    /// The tiles read from its tileset, its external tilesets and implicit subtrees
    source: Tiles3dSource,
    /// Which tiles the view wants, draws and asks for; each one's content on the GPU, held by its node
    streaming: Streaming<TileContent>,
    /// The tasks in flight (`next_request`), by node
    requests: HashMap<u32, u32>,
    inbox: Inbox,
    /// Arrived, waiting for their upload, by node
    queue: VecDeque<(u32, Arrival)>,
    /// Where its contents are downloaded and decoded (the application's threads, the page's decoding workers), shared
    /// by the map's layers
    tasks: Rc<RefCell<ContentTasks>>,
    /// The images the page's decoding workers prepared for its tasks, by task, until their words are taken
    #[cfg(target_arch = "wasm32")]
    prepared: HashMap<u32, js_sys::Array>,
    /// The frame's draws: the scene's list, the tiles with splats
    pub draws: Draws,
    /// What makes its tiles' content in the GPU's memory, and sorts the splats it sorts itself
    pub backend: B,
    /// The walls of its untextured meshes show their windows: glass by day, some lit at night (`setTiles3dFacades`)
    pub facades: bool,
    /// Its tiles' opaque images compressed for the GPU in the workers, BC1 or ETC1 (`addTiles3d`'s
    /// `compressTextures`; on by default)
    pub compress_textures: bool,
    /// A raster layer draped on its meshes (`setDrape`)
    pub drape: Option<DrapeStyle>,
    /// Its tiles fading in and out as they come and go (`loading: 'smooth'`)
    fades: Fades,
    /// The page tables of the drape over the tiles drawn, by tile (`update_drapes`)
    tables: Vec<Option<Drape>>,
    /// Screen-space error (CSS pixels) above which a tile is refined
    pub max_error: f64,
    /// A box loaded to its finest tiles, first, in view or not (`setTiles3dFocus`)
    pub focus: Option<Focus>,
    /// The tiles were selected with `focus` since it was set: `focus_pending` counts its tiles
    pub focus_selected: bool,
    /// The boxes whose coverage was asked and is not known yet (`coverage`): west, south, east, north (degrees). The
    /// tilesets meeting them are read whatever the view, each box dropped once they are
    coverage_asked: Vec<[f64; 4]>,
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
    /// The tiles of the last frame: those drawn (wanted and loaded), and those standing in for tiles still loading,
    /// the deepest first (by node)
    draw: Vec<usize>,
    backfill: Vec<usize>,
    /// What the last traversal saw (the view's matrix, its center and scale, the error, the focus): the next one runs
    /// only if one changed. The matrix is of the view's local frame, around its center: a pan moves the center alone
    seen: Option<(DMat4, DVec2, f64, f64, Option<Focus>)>,
    /// The last frame flew to a destination (`Frame::flight`), its tiles kept loading
    flying: bool,
    /// Contents let go, freed at the next frame (the last one may still list them)
    released: Vec<TileContent>,
    /// When a frame is due though nothing moves (a request waiting for its turn, a retry), ms
    wake: Option<f64>,
    redraw: Rc<dyn Fn()>,
}

impl<B: TileBackend> Tiles3dLayer<B> {
    /// The first feature of the tiles drawn in the last frame whose properties `matches` takes (`(properties) =>
    /// boolean`), the finest tiles first: its properties and its index in its tile
    #[cfg(target_arch = "wasm32")]
    pub fn find(&self, matches: &js_sys::Function) -> Option<(JsValue, u32)> {
        self.draw.iter().chain(&self.backfill).find_map(|&tile| {
            let list = features_js(self.content(tile)?.properties.as_deref()?);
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
        self.draw.iter().chain(&self.backfill).find_map(|&tile| {
            let mesh = self.content(tile)?;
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
            .and_then(|&(base, tile)| {
                let mesh = self.content(tile)?;

                (index - base < mesh.tile.mesh.feature_count.max(1)).then_some((mesh, index - base))
            })
    }

    /// The tiles the last frame wanted in the focus box whose content is still to load (a tile's or a tileset's), 0
    /// without a box; None before a frame selected them with this box, or before the root tileset is read (nothing
    /// known to load yet)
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
                    .is_some_and(|focus| focus.meets(self.source.volume(tree.key(node))))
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
    /// above the ellipsoid, the geoid's height added for a layer of altitudes); None before its root tileset
    #[must_use]
    pub fn bounds(&self) -> Option<[f64; 6]> {
        let root = self.root_volume()?;
        let [west, south, east, north, bottom, top] = root.degrees_box();
        let geoid = self.geoid_height(root.center.x, root.center.y);

        Some([west, south, east, north, bottom + geoid, top + geoid])
    }

    /// How its tiles are refined and drawn: the screen-space error (CSS pixels) above which a tile is refined, its
    /// opacity, the size of its points (CSS pixels, 2 if not given, 64 at most) and a color (RGB 0-1) tinting its
    /// textures and coloring its untextured meshes
    pub fn set_style(&mut self, max_error: f64, opacity: f32, point_size: Option<f64>, color: Option<[f32; 3]>) {
        self.max_error = max_error;
        self.opacity = opacity;
        self.color = color.map(|rgb| rgb.map(|c| c.clamp(0.0, 1.0)));
        self.point_size = point_size
            .filter(|s| s.is_finite() && *s > 0.0)
            .unwrap_or(2.0)
            .min(64.0);
    }

    /// Each feature's color from now on (none: the layer's): every tile asks for its colors again
    pub fn set_feature_colors(&mut self, colors: Option<FeatureColors>) {
        self.feature_colors = colors;
        self.colors_version = self.colors_version.wrapping_add(1).max(1);
    }

    /// A box loaded to its finest tiles, first, in view or not: west, south, east, north (degrees), bottom and top
    /// (metres above the ellipsoid); None for none. A layer of altitudes has its tiles stand at them: the box lowered
    /// by the geoid
    pub fn set_focus(&mut self, focus: Option<[f64; 6]>) {
        self.focus = focus.map(|[west, south, east, north, bottom, top]| {
            let geoid = self.geoid_height(f64::midpoint(west, east), f64::midpoint(south, north));

            Focus {
                west,
                south,
                east,
                north,
                bottom: bottom - geoid,
                top: top - geoid,
            }
        });
        self.focus_selected = false;
    }

    /// The geoid's height at a longitude and latitude for a layer of altitudes (metres), 0 for the others
    fn geoid_height(&self, lon: f64, lat: f64) -> f64 {
        if self.geoid {
            isard_geodesy::geoid::height(lon, lat)
        } else {
            0.0
        }
    }

    /// The layer of the tileset at `url`, loaded from its first frame through `tasks`; `redraw` is called when
    /// something arrives
    fn new(backend: B, url: String, max_error: f64, tasks: Rc<RefCell<ContentTasks>>, redraw: &Rc<dyn Fn()>) -> Self {
        let mut streaming = Streaming::new(glam::DVec3::ZERO, max_error, usize::MAX);

        // No hysteresis, as the former traversal, Cesium and 3DTilesRendererJS: the error doubles while splats move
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
            source: Tiles3dSource::new(&url),
            url,
            streaming,
            requests: HashMap::new(),
            inbox: Rc::default(),
            queue: VecDeque::new(),
            tasks,
            #[cfg(target_arch = "wasm32")]
            prepared: HashMap::new(),
            draws: Draws::default(),
            backend,
            facades: false,
            compress_textures: true,
            drape: None,
            fades: Fades::default(),
            tables: Vec::new(),
            max_error,
            focus: None,
            focus_selected: false,
            coverage_asked: Vec::new(),
            opacity: 1.0,
            color: None,
            feature_colors: None,
            colors_version: 0,
            geoid: false,
            point_size: 2.0,
            stats: Tiles3dStats::default(),
            draw: Vec::new(),
            backfill: Vec::new(),
            seen: None,
            flying: false,
            released: Vec::new(),
            wake: None,
            redraw: redraw.clone(),
        }
    }

    /// Its URL read as a file of Gaussian splats placed by `placement` (`map.addSplats`), not as a tileset: its tileset
    /// is then one tile holding that file, made in memory (`city::splats`). Called before its first frame
    fn place_splats(&mut self, placement: &Placement) {
        let tileset = splats::tileset(&self.url, placement);

        self.source = Tiles3dSource::in_memory(&self.url, tileset.into_bytes());
    }

    /// The drape's page table of each tile drawn (and of its stand-ins) over its bounding sphere's square, updated as
    /// the raster's tiles come (`Drape::update`); the tables of the tiles no longer drawn dropped, all of them without
    /// a drape. A table a tile: one over the layer's view would take a coarser level past its cells, the finest tiles
    /// of an ortho left out
    fn update_drapes(&mut self, gpu: &dyn isard_rhi::memory::Gpu, source: Option<SourcePages>) {
        let drawn: HashSet<usize> = source
            .map(|_| {
                self.draw
                    .iter()
                    .chain(&self.backfill)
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
            let volume = self.source.volume(self.streaming.tree().key(tile as u32));
            let center = isard_geodesy::crs::mercator(volume.center.x, volume.center.y);
            // The sphere's radius in Mercator units at its latitude
            let radius = volume.radius
                / (std::f64::consts::TAU * geodesy::Body::EARTH.radius * volume.center.y.to_radians().cos().max(1e-6))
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
            let Some(mesh) = self.streaming.content_mut(tile as u32) else {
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

    /// Brings the streaming to the frame's view (`isard_graphic_engine::streaming`): the tiles it wants, those drawn
    /// while others load, the requests to make and to cancel, the contents let go (freed at the next frame);
    /// `coarse`: refined to `MOVING_SPLATS_ERROR` times the error. During a camera flight (`Frame::flight`: its
    /// destination), the destination's tiles kept loading after the view's, the levels flown through skipped
    fn stream(&mut self, frame: &Tiles3dFrame, coarse: bool) {
        let now = crate::host::now();
        let memory = frame.memory;
        let max_error = self.max_error * if coarse { MOVING_SPLATS_ERROR } else { 1.0 };
        let (source, streaming, focus) = (&self.source, &mut self.streaming, self.focus);
        let volume = |key| source.volume(key);

        streaming.max_error = max_error;
        // Nothing asked past the budget: the tiles of the view are kept (`touch`), so a view wanting more than the
        // budget stays with what it has, its parents standing in, instead of unloading and loading again without end
        streaming.max_requests = if memory.held >= memory.budget {
            0
        } else {
            frame.loading.mesh_requests
        };
        streaming.siblings_room = memory.held < memory.budget / 10 * SIBLINGS_TENTHS;

        // Kept again at each frame of the flight: the tree grows toward the destination as its tilesets are read (as
        // the former traversal selected the destination at each frame)
        match frame.flight {
            Some(flight) => streaming.keep(source, Some(&StreamedVolumes::new(flight, focus, volume)), usize::MAX),
            None if self.flying => streaming.keep(source, None::<&StreamedVolumes<'_, fn(u64) -> &'static Volume>>, 0),
            None => {}
        }
        self.flying = frame.flight.is_some();
        streaming.fly(self.flying);

        let view = frame.scene.view;
        let seen = (view.view_proj, view.center, view.world_size, max_error, focus);
        let changed = self.seen != Some(seen);
        let view = StreamedVolumes::new(view, focus, volume);

        self.seen = Some(seen);

        // The tilesets under the coverages asked, read after the view's tiles
        let asked = &self.coverage_asked;

        streaming.explore(source, |key| source.meets_any(key, asked), COVERAGE_LEVELS);
        self.wake = streaming.update(source, &view, (changed, frame.moving), now);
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
        for load in work.load {
            self.request(load.node, load.key, load.urgent);
        }
    }

    /// The tiles the frame draws: the wanted ones loaded, then those standing in for tiles still loading, the deepest
    /// first (each drawn only where the finer ones before it are not)
    fn choose_draws(&mut self) {
        let streaming = &self.streaming;
        let tree = streaming.tree();

        self.draw.clear();
        self.backfill.clear();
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
    /// children too, and those drawn or fading out. Unloaded past the budget (`Engine::keep_to_budget`), they would be
    /// asked again, and so on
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

    /// A frame asked for at `wake` (ms), when the streaming needs one though nothing moves (a request waiting for its
    /// turn, a retry after a failure)
    fn wake_up(&self) {
        let Some(wake) = self.wake else {
            return;
        };
        let redraw = self.redraw.clone();
        let delay = wake - crate::host::now();

        crate::host::spawn(async move {
            if delay > 0.0 {
                crate::host::sleep(delay).await;
            }
            redraw();
        });
    }

    /// Receives and uploads, streams, loads, prepares the draws; true while tiles are loading
    pub fn prepare(&mut self, frame: &Tiles3dFrame, gpu: &B::Gpu<'_>) -> bool {
        // The last frame's draws are done with them
        self.released.clear();
        self.receive(frame, gpu);

        // Splats drawn in the last frame: a layer of them
        let coarse = frame.moving && self.stats.splats > 0;
        let wake = self.wake;

        self.stream(frame, coarse);
        self.choose_draws();
        // While the camera moves, the next frames come anyway
        if !frame.moving && self.wake.is_some() && self.wake != wake {
            self.wake_up();
        }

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
            crate::host::now(),
            frame.loading.fade_ms,
        );

        self.touch(frame.number);

        // The tiles drawn and those drawn under them while their children load, each colored before it is drawn
        let (draw, backfill) = (std::mem::take(&mut self.draw), std::mem::take(&mut self.backfill));
        let mut recolored = COLORS_PER_FRAME;
        let drawn_left = self.color_features(frame.scene.gpu, &draw, &mut recolored);
        let colors_left = self.color_features(frame.scene.gpu, &backfill, &mut recolored) || drawn_left;

        (self.draw, self.backfill) = (draw, backfill);

        let drape = frame.scene.drape.zip(self.drape);

        self.update_drapes(frame.scene.gpu, drape.map(|(source, _)| source));
        self.prepare_draws(frame, drape);

        let (in_flight, prefetching) = self.update_stats();

        // Coarse while moving: a frame once the camera stops, to the full detail
        if !self.queue.is_empty() || colors_left || coarse || fading {
            (self.redraw)();
        }

        in_flight > prefetching || !self.queue.is_empty() || (frame.moving && self.waiting())
    }

    /// Whether tiles the view wants wait for their request as the camera moves (wanted for too short a while,
    /// `streaming::REQUEST_AFTER_MS`): still loading. At a still view every tile due is asked at once, the others in
    /// flight. Not past the budget (nothing is asked then), nor after a failure (asked again after a pause, the layer
    /// does not hold the map back meanwhile)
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

    /// The colors of its features asked of the page (`feature_colors`)
    const fn colored(&self) -> bool {
        self.feature_colors.is_some()
    }

    /// Its tiles' content by their node, as the scene's draws read it
    #[must_use]
    pub fn content(&self, tile: usize) -> Option<&TileContent> {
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

    /// The tiles of the frame to draw (the selected ones, then their stand-ins), their uniforms written and their
    /// draws listed by the scene, their splats sorted; `drape`: the raster draped on the layer
    fn prepare_draws(&mut self, frame: &Tiles3dFrame, drape: Option<(SourcePages, DrapeStyle)>) {
        let mut draws = std::mem::take(&mut self.draws);
        let level = |i: usize| {
            let depth = self.source.depth(self.streaming.tree().key(i as u32));
            let depth = (depth + 1).min(u32::from(BACKFILL_MAX));

            (i, u8::try_from(depth).unwrap_or(BACKFILL_MAX))
        };
        let view = frame.scene.view;
        // The stand-ins, then the tiles fading out, drawn as stand-ins too: only where the tiles replacing them (drawn
        // before) are not drawn yet
        let levels = self.backfill.iter().map(|&i| level(i));
        let order = self
            .draw
            .iter()
            .map(|&i| (i, FINEST))
            .chain(levels)
            .chain(self.fades.leaving().map(level))
            .filter_map(|(tile, reference)| {
                let mesh = self.content(tile)?;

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
                pool: source.pool.image().object(),
            }),
        };
        let scene = frame.scene;
        let tiles_frame = TilesFrame {
            size: scene.camera.size,
            pixel_ratio: scene.pixel_ratio,
            night: scene.night,
        };

        draws.scene.prepare((scene.gpu, &tiles_frame), order, &look);
        self.sort_splats(frame, &mut draws);

        // The scene's splats sorted and projected by the kernels, drawn off the frame's pass, single-sampled, hidden by
        // the scene's depth, then laid over the frame (`SplatsInto::Alone`); in the frame without the scene's depth
        let tiles: Vec<usize> = draws.scene.drawn().map(|(tile, _)| tile).collect();
        let camera = frame.scene.camera;
        let size = (
            (camera.size.0 * frame.scene.pixel_ratio).round() as u32,
            (camera.size.1 * frame.scene.pixel_ratio).round() as u32,
        );
        let into = frame
            .scene
            .images
            .scene_depth
            .map_or(SplatsInto::Frame, |depth| SplatsInto::Alone { size, depth });

        draws.scene.list_splats(frame.scene.gpu, (&draws.splatted, into), |k| {
            self.content(*tiles.get(k)?).map(|mesh| &mesh.tile)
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
                let mesh = self.content(tile)?;

                mesh.has_splats()
                    .then(|| (k, view.view_proj * view.ecef_matrix(mesh.tile.mesh.anchor)))
            }));

        for &(k, direction) in &by_depth {
            let Some(mesh) = tiles.get(k).and_then(|&tile| self.streaming.content_mut(tile as u32)) else {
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
    let properties = mesh
        .properties
        .as_deref()
        .map_or(JsValue::UNDEFINED, |p| features_js(p).into());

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

/// Frees what an arrival holds outside the wasm heap (the bitmaps a worker prepared)
#[cfg(target_arch = "wasm32")]
fn discard(arrival: Arrival) {
    if let Arrival::Mesh(_, images) = arrival {
        close(&images.into_iter().flatten().collect());
    }
}

/// The properties of a tile's features as JavaScript: an array of one object per feature (`feature_js`)
#[cfg(target_arch = "wasm32")]
#[must_use]
pub fn features_js(properties: &isard_layers::city::tiles3d::metadata::Properties) -> js_sys::Array {
    (0..properties.features.len())
        .map(|row| feature_js(properties, row))
        .collect()
}

/// The properties of a tile's feature `row` as a JavaScript object, by their names (undefined past its features)
#[cfg(target_arch = "wasm32")]
#[must_use]
pub fn feature_js(properties: &isard_layers::city::tiles3d::metadata::Properties, row: usize) -> JsValue {
    use isard_data::features::PropertyValue;

    let Some(feature) = properties.features.get(row) else {
        return JsValue::UNDEFINED;
    };
    let object = js_sys::Object::new();

    for (name, value) in properties.names.iter().zip(feature) {
        let value = match value {
            PropertyValue::Null => JsValue::NULL,
            PropertyValue::Bool(b) => JsValue::from_bool(*b),
            PropertyValue::Number(n) => JsValue::from_f64(*n),
            PropertyValue::Text(s) => JsValue::from_str(s),
        };
        // Setting a property on a fresh plain object cannot fail
        let _ = js_sys::Reflect::set(&object, &JsValue::from_str(name), &value);
    }

    object.into()
}

/// Frees what an arrival holds: natively, all of it dropped with it
#[cfg(not(target_arch = "wasm32"))]
fn discard(_arrival: Arrival) {}

impl<B: TileBackend> Drop for Tiles3dLayer<B> {
    /// Stops the downloads and frees the decoded images still waiting
    fn drop(&mut self) {
        for id in self.requests.values().copied().collect::<Vec<_>>() {
            self.abort(id);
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

/// A 3D Tiles layer as a host drawing through the GPU's memory alone holds it (`Map::add_tiles3d`)
#[cfg(not(target_arch = "wasm32"))]
impl From<Tiles3dLayer<MemoryBackend>> for Box<dyn crate::layer::SceneLayer> {
    fn from(layer: Tiles3dLayer<MemoryBackend>) -> Self {
        Box::new(layer)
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
