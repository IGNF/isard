//! 3D Tiles layer: loads a tileset (b3dm / glb meshes, pnts and glTF points, external tilesets) and draws its
//! textured meshes and its points (`render::points`).
//!
//! The tree and its traversal live in `tiles3d::tileset`, the decoding in `tiles3d::decode`; this module fetches,
//! uploads and draws. Tiles are fetched and decoded asynchronously (images by the browser, off the main thread), uploaded a few per
//! frame, kept within a GPU memory budget (least recently drawn unloaded first), and their requests aborted when they
//! leave the view. Each mesh is drawn with a matrix computed in f64 (`View::ecef_matrix`), its vertices in f32 around
//! the tile's center: exact at any zoom, on the plane and on the globe.
//!
//! - `state`: the loading state of each tile and the requests of a frame (pure)
//! - `load`: the root tileset and the tiles requested, received and uploaded; `gpu`: the uploads; `fetch`: the
//!   downloads
//! - `draw`: the meshes, their points and their picking pass; `shaders`: their programs
//!
//! A root tileset that cannot be loaded is retried a few times, with a growing pause; meanwhile the layer does not
//! count as loading (the map can go idle), and an error goes to the console.

mod bindings;
mod draw;
pub(crate) mod fetch;
pub(crate) mod gpu;
mod load;
mod shaders;
/// The loading state of the tiles (`tiles3d::state`), their downloads on this thread cancelled by an abort controller
pub(crate) mod state {
    pub use tiles3d::state::{COOLDOWN_MS, Resident, root_retry_delay};

    pub type State<M> = tiles3d::state::State<M, web_sys::AbortController>;
    pub type States<M> = tiles3d::state::States<M, web_sys::AbortController>;
    pub type Loading = tiles3d::state::Loading<web_sys::AbortController>;
}

use crate::layer::{Frame, Layer, Loading as Profile};
use crate::render::drape::{self, ColorUniforms, Drape};
use crate::render::gl;
use crate::render::points::PointProgram;
use crate::render::raster::RasterSource;
use fetch::{close, get_array, js_get};
use geo::body::geodesy;
use geo::view::camera::{self, View};
use geo::view::tiles::frustum_planes;
use glow::HasContext;
use gpu::{GpuMesh, delete_mesh};
use shaders::{
    DEPTH_FRAGMENT, DepthUniforms, FACE, FRAGMENT, LIGHTS_FRAGMENT, LightUniforms, MeshUniforms, PICK_FRAGMENT,
    PICK_VERTEX, PickUniforms, VERTEX,
};
use state::{Loading, State, States};
use std::cell::RefCell;
use std::collections::{HashSet, VecDeque};
use std::rc::Rc;
use tiles3d::decode::Mesh;
use tiles3d::tileset::{self, Tree};
use wasm_bindgen::JsCast;
use wasm_bindgen::prelude::*;

enum Arrival {
    /// Decoded on this thread (no loader)
    Mesh(Mesh, Vec<Option<web_sys::ImageBitmap>>),
    /// Decoded by a worker: `{ anchor, primitives: [{ vertices, indices, bitmap }] }`
    Decoded(JsValue),
    Tileset(Vec<u8>, String),
    /// A worker found a JSON document rather than a mesh (an external tileset behind an extension-less URI): asked
    /// again as a tileset
    NotMesh,
    Failed,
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
    priority: &'static str,
}

/// The virtual tile of the root tileset's arrival
const ROOT: usize = usize::MAX;
/// Requests of a frame fetched with a high priority (the first ones: the largest errors in view)
const URGENT_REQUESTS: usize = 4;
/// Tiles whose features' colors are asked for and uploaded in a frame (`color_features`): a city's colors changed at
/// once spread over a few frames
const COLORS_PER_FRAME: usize = 24;

/// (tile, request number, arrival)
type Inbox = Rc<RefCell<Vec<(usize, u32, Arrival)>>>;

thread_local! {
    /// Request numbers, unique across layers (they share the worker pool)
    static NEXT_REQUEST: std::cell::Cell<u32> = const { std::cell::Cell::new(1) };
}

/// The next request number, never 0 (wrapping): shared by the 3D Tiles, model and point cloud layers, which share the
/// worker pool
pub(crate) fn next_request() -> u32 {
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
    /// Given up after `state::ROOT_ATTEMPTS` attempts, or not a tileset
    Failed,
}

/// Counters of a 3D Tiles layer's last frame (the page's `Tiles3dStats`)
#[derive(Default, Clone, Copy)]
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
    /// Tiles known in the tree (external tilesets included once loaded)
    pub tiles: usize,
}

/// A raster layer draped on a 3D Tiles layer's meshes
#[derive(Clone, Copy)]
pub struct DrapeStyle {
    /// The raster layer's id
    pub raster: u32,
    /// On all the faces, not only those looking up (the roofs)
    pub all_faces: bool,
    /// 0 to 1, times the raster layer's
    pub opacity: f32,
}

/// A 3D Tiles layer: the tile tree (grown by external tilesets), the state of each tile's content, its requests and
/// uploads, and the programs that draw and pick the meshes
pub struct Tiles3dLayer {
    url: String,
    tree: Tree,
    root: Root,
    states: States<GpuMesh>,
    inbox: Inbox,
    /// Arrived, waiting for their upload
    queue: VecDeque<(usize, Arrival)>,
    /// Tiles whose content turned out to be a tileset (by its first bytes, the URI not telling)
    json: HashSet<usize>,
    /// Pool of decoding workers (`load(id, url, transform, yUp) → Promise`, `abort(id)`); None: decoding here
    loader: Option<JsValue>,
    program: glow::Program,
    uniforms: MeshUniforms,
    /// The drape's in the meshes' program (`drape::COLOR`)
    color_uniforms: ColorUniforms,
    /// The picking pass and its uniforms
    pick_program: glow::Program,
    pick_uniforms: PickUniforms,
    /// The lit windows at night and their uniforms
    lights_program: glow::Program,
    light_uniforms: LightUniforms,
    /// The depth passes' program and its uniform (`shaders::DEPTH_FRAGMENT`)
    depth_program: glow::Program,
    depth_uniforms: DepthUniforms,
    /// The walls of its untextured meshes show their windows: glass by day, some lit at night (`setTiles3dFacades`)
    pub facades: bool,
    /// A raster layer draped on its meshes (`setTiles3dDrape`)
    pub drape: Option<DrapeStyle>,
    /// The page tables of the drape over the tiles drawn, by tile (`update_drapes`)
    tables: Vec<Option<Drape>>,
    /// The tiles of the last picking pass: the first handle of each and its tile
    picked: RefCell<Vec<(u32, usize)>>,
    /// Screen-space error (CSS pixels) above which a tile is refined
    pub max_error: f64,
    /// 0 to 1
    pub opacity: f32,
    /// A color tinting the textures, and of the untextured meshes (RGB 0-1)
    pub color: Option<[f32; 3]>,
    /// The page's colors of a tile's features (`setTiles3dFeatureColors`): `(properties, count) → Uint8Array`, RGBA
    /// for each feature (alpha 0: the layer's color); none: the layer's color for all
    pub feature_colors: Option<js_sys::Function>,
    /// Raised with each new `feature_colors`: the tiles holding an older version ask for theirs again
    pub colors_version: u32,
    /// Its heights are altitudes (NGF-IGN69): each tile raised by the RAF20 geoid onto the relief
    pub geoid: bool,
    /// Size of the points (CSS pixels)
    pub point_size: f64,
    /// The program of the points, made with the first tile holding some
    points: Option<PointProgram>,
    /// GPU memory budget for the meshes (bytes)
    pub budget: usize,
    /// Counters of the last frame
    pub stats: Tiles3dStats,
    /// Buffers of `draw_tiles`, kept from frame to frame
    stale: Vec<Loading>,
    requests: Vec<usize>,
    /// The selection of the last frame and the traversal's buffers, reused (`tileset::select_into`)
    selection: tileset::Selection,
    scratch: tileset::Scratch,
    redraw: Rc<dyn Fn()>,
}

impl Tiles3dLayer {
    /// Starts fetching the root tileset `url`; `loader` decodes in workers if any, `redraw` is called when something
    /// arrives
    pub fn new(
        gl: &glow::Context,
        url: String,
        max_error: f64,
        loader: Option<JsValue>,
        redraw: &Rc<dyn Fn()>,
    ) -> Result<Self, String> {
        let made = [
            (&[VERTEX][..], &[FACE, drape::COLOR, FRAGMENT][..]),
            (&[PICK_VERTEX], &[PICK_FRAGMENT]),
            (&[VERTEX], &[FACE, LIGHTS_FRAGMENT]),
            (&[VERTEX], &[DEPTH_FRAGMENT]),
        ]
        .iter()
        .map(|(vertex, fragment)| gl::program(gl, &gl::vertex_shader(vertex), &gl::fragment_shader(fragment)))
        .collect::<Vec<_>>();
        let [Ok(program), Ok(pick_program), Ok(lights_program), Ok(depth_program)] = made[..] else {
            let error = made.iter().find_map(|m| m.as_ref().err().cloned()).unwrap_or_default();

            // SAFETY: the programs just made, not used
            unsafe { made.iter().flatten().for_each(|&p| gl.delete_program(p)) };

            return Err(error);
        };
        let uniforms = MeshUniforms::locate(gl, program);
        let color_uniforms = ColorUniforms::new(gl, program);
        let pick_uniforms = PickUniforms::locate(gl, pick_program);
        let light_uniforms = LightUniforms::locate(gl, lights_program);
        let depth_uniforms = DepthUniforms::locate(gl, depth_program);
        let layer = Self {
            url,
            tree: Tree::default(),
            root: Root::Loading(0),
            states: States::default(),
            inbox: Rc::default(),
            queue: VecDeque::new(),
            json: HashSet::new(),
            loader,
            program,
            uniforms,
            color_uniforms,
            pick_program,
            pick_uniforms,
            lights_program,
            light_uniforms,
            depth_program,
            depth_uniforms,
            facades: false,
            drape: None,
            tables: Vec::new(),
            picked: RefCell::default(),
            max_error,
            opacity: 1.0,
            color: None,
            feature_colors: None,
            colors_version: 0,
            geoid: false,
            point_size: 2.0,
            points: None,
            budget: 512 << 20,
            stats: Tiles3dStats::default(),
            stale: Vec::new(),
            requests: Vec::new(),
            selection: tileset::Selection::default(),
            scratch: tileset::Scratch::default(),
            redraw: redraw.clone(),
        };

        layer.fetch_root(0.0);

        Ok(layer)
    }

    /// Selects, loads and draws; returns true while tiles are loading
    fn draw_tiles(
        &mut self,
        gl: &glow::Context,
        raw: &web_sys::WebGl2RenderingContext,
        view: &View,
        (frame, pixel_ratio): (u64, f64),
        loading: Profile,
        drape: Option<&RasterSource>,
    ) -> bool {
        self.receive(gl, raw, frame, loading.upload_budget_ms);

        let root = match self.root {
            Root::Ready(root) => root,
            // The first attempt counts as loading; while retrying, or given up, the layer does not hold the map back
            Root::Loading(attempt) => return attempt == 0,
            Root::Failed => return false,
        };
        let selection = self.select_tiles(view, root);

        self.request_tiles(&selection, loading);
        // Every tile of the view is kept, those loaded and waiting for their siblings too (a parent stands in until all
        // its children are ready): unloaded past the budget, they would be asked again, and so on
        self.states.touch(&selection.visible, frame);
        self.states.touch(&selection.draw, frame);
        self.states.touch(&selection.backfill, frame);
        self.evict(gl, frame);

        let colors_left = self.color_features(gl, &selection.draw) || self.color_features(gl, &selection.backfill);

        let drape = drape.zip(self.drape);

        self.update_drapes(gl, drape.map(|(source, _)| source), &selection);
        self.draw_meshes(gl, view, &selection.draw, &selection.backfill, drape);
        self.draw_points(gl, view, pixel_ratio, &selection.draw, &selection.backfill);

        let (in_flight, prefetching) = self.update_stats(&selection);

        self.selection = selection;
        if !self.queue.is_empty() || colors_left {
            (self.redraw)();
        }

        in_flight > prefetching || !self.queue.is_empty()
    }

    /// The drape's page table of each tile drawn (and of its stand-ins) over its bounding sphere's square, updated as
    /// the raster's tiles come (`Drape::update`); the tables of the tiles no longer drawn deleted, all of them without a
    /// drape. A table a tile: one over the layer's view would take a coarser level past its 512 cells, the finest
    /// tiles of an ortho left out
    fn update_drapes(&mut self, gl: &glow::Context, source: Option<&RasterSource>, selection: &tileset::Selection) {
        let drawn: HashSet<usize> = source
            .map(|_| selection.draw.iter().chain(&selection.backfill).copied().collect())
            .unwrap_or_default();

        for (tile, slot) in self.tables.iter_mut().enumerate() {
            if !drawn.contains(&tile)
                && let Some(table) = slot.take()
            {
                table.delete(gl);
            }
        }

        let Some(source) = source else {
            return;
        };

        for &tile in &drawn {
            let node = &self.tree.nodes[tile];
            let center = camera::mercator(node.geodetic.x, node.geodetic.y);
            // The sphere's radius in Mercator units at its latitude
            let r = node.radius
                / (std::f64::consts::TAU * geodesy::Body::EARTH.radius * node.geodetic.y.to_radians().cos().max(1e-6))
                + drape::DRAPE_MARGIN;

            if self.tables.len() <= tile {
                self.tables.resize_with(tile + 1, || None);
            }
            self.tables[tile]
                .get_or_insert_with(Drape::new)
                .update(gl, center - r, center + r, source);
        }
    }

    /// The colors of the features of `tiles` that hold none of the current version (`feature_colors`): asked of the
    /// page's function with the tile's properties (one call a tile), uploaded as the tile's table. At most
    /// `COLORS_PER_FRAME` tiles a frame (a city's colors changed at once): whether some are left for the next frames
    fn color_features(&mut self, gl: &glow::Context, tiles: &[usize]) -> bool {
        let Some(colors) = &self.feature_colors else {
            return false;
        };
        let mut done = 0;

        for &tile in tiles {
            let Some(State::Ready(mesh)) = self.states.get_mut(tile) else {
                continue;
            };

            if mesh.colors_version == self.colors_version {
                continue;
            }
            if done == COLORS_PER_FRAME {
                return true;
            }
            done += 1;
            mesh.colors_version = self.colors_version;

            let count = mesh.feature_count as usize;
            let properties = mesh.properties.clone().unwrap_or(JsValue::UNDEFINED);
            // A function that throws or answers something else leaves the tile in the layer's color
            let Some(rgba) = colors
                .call2(&JsValue::NULL, &properties, &JsValue::from(mesh.feature_count))
                .ok()
                .and_then(|answer| answer.dyn_into::<js_sys::Uint8Array>().ok())
                .map(|bytes| bytes.to_vec())
                .filter(|rgba| count > 0 && rgba.len() >= count * 4)
            else {
                continue;
            };
            let table = match mesh.colors {
                Some(table) => table,
                None => match gl::table_texture(gl, glow::RGBA8, count) {
                    Ok(table) => *mesh.colors.insert(table),
                    Err(_) => continue,
                },
            };

            gl::upload_into(gl, table, glow::RGBA8, &rgba, count);
        }

        false
    }

    /// Selects the tiles of `view` from `root` (`tileset::select_into`, into the selection of the last frame, taken
    /// out of the layer until `draw_tiles` puts it back), and aborts the downloads of tiles that left the view
    fn select_tiles(&mut self, view: &View, root: usize) -> tileset::Selection {
        let now = js_sys::Date::now();
        let states = &self.states;
        let mut selection = std::mem::take(&mut self.selection);
        let ready = |i| states.readiness(i, now);

        tileset::select_into(
            &self.tree,
            root,
            view,
            self.max_error,
            &ready,
            &mut selection,
            &mut self.scratch,
        );

        let mut stale = std::mem::take(&mut self.stale);

        self.states.take_stale(&selection.visible, &mut stale);
        for loading in stale.drain(..) {
            self.abort(&loading);
        }
        self.stale = stale;

        selection
    }

    /// Requests the tiles to load, as many as the frame allows within the GPU budget, then the siblings to prefetch
    fn request_tiles(&mut self, selection: &tileset::Selection, loading: Profile) {
        let mut requests = std::mem::take(&mut self.requests);

        self.states.plan_requests(
            &selection.request,
            &selection.prefetch,
            loading.mesh_requests,
            self.budget,
            &mut requests,
        );
        // The first visible tiles of the frame (largest error first: the most visible gaps) are urgent; the others
        // and the prefetched siblings are not
        for (rank, &i) in requests.iter().enumerate() {
            let urgent = rank < URGENT_REQUESTS && !selection.prefetch.contains(&i);

            self.request(i, urgent);
        }
        self.requests = requests;
    }

    /// The counters of this frame (`stats`); the downloads in flight and those of them prefetching
    fn update_stats(&mut self, selection: &tileset::Selection) -> (usize, usize) {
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
            tiles: self.tree.nodes.len(),
        };

        (in_flight, prefetching)
    }

    /// Frees the least recently drawn meshes beyond the budget
    fn evict(&mut self, gl: &glow::Context, frame: u64) {
        for i in self.states.over_budget(self.budget, frame) {
            if let Some(State::Ready(mesh)) = self.states.replace(i, State::Unloaded) {
                delete_mesh(gl, &mesh);
            }
        }
    }
}

impl Layer for Tiles3dLayer {
    fn carries_ground(&self) -> bool {
        true
    }

    fn draw(&mut self, frame: &Frame) -> bool {
        self.draw_tiles(
            frame.gl,
            frame.raw,
            frame.view,
            (frame.number, frame.pixel_ratio),
            frame.loading,
            frame.drape,
        )
    }

    fn drape(&self) -> Option<u32> {
        self.drape.map(|d| d.raster)
    }

    fn pickable(&self) -> bool {
        true
    }

    fn draw_pick(&self, frame: &Frame, layer: u8) {
        self.draw_pick_meshes(frame, layer);
    }

    fn draw_lights(&self, frame: &Frame, night: f32) {
        if self.facades && night > 0.0 {
            self.draw_lit_windows(frame, night);
        }
    }

    fn draw_depth(&self, frame: &Frame) {
        // As the frame draws them: the finest tiles, and their stand-ins where they are missing (the depth targets
        // have a stencil to sort them out); of those, the ones in this view (the sun's map covers the ground around
        // the view's center only), their depth alone
        let planes = frustum_planes(frame.view);
        let seen = |i: &&usize| {
            let node = &self.tree.nodes[**i];
            let center = frame.view.ecef(node.center);
            let radius = node.radius * frame.view.pixels_per_metre(geodesy::from_ecef(node.center).y);

            !planes.iter().any(|p| p.truncate().dot(center) + p.w < -radius)
        };
        let draw: Vec<usize> = self.selection.draw.iter().filter(seen).copied().collect();
        let backfill: Vec<usize> = self.selection.backfill.iter().filter(seen).copied().collect();

        self.draw_depth_meshes(frame.gl, frame.view, &draw, &backfill);
    }

    fn delete(&mut self, gl: &glow::Context) {
        for table in self.tables.drain(..).flatten() {
            table.delete(gl);
        }
        for state in self.states.drain() {
            match state {
                State::Loading(loading) => self.abort(&loading),
                State::Ready(mesh) => delete_mesh(gl, &mesh),
                _ => {}
            }
        }
        for (_, arrival) in self.queue.drain(..) {
            discard(arrival);
        }
        if let Some(points) = &self.points {
            points.delete(gl);
        }

        // SAFETY: the programs are owned by this layer, not used afterwards
        unsafe {
            gl.delete_program(self.program);
            gl.delete_program(self.pick_program);
            gl.delete_program(self.lights_program);
            gl.delete_program(self.depth_program);
        }
    }
}

/// Frees what an arrival holds outside the wasm heap (decoded images)
fn discard(arrival: Arrival) {
    match arrival {
        Arrival::Mesh(_, images) => close(images),
        Arrival::Decoded(tile) => {
            for p in get_array(&tile, "primitives").iter() {
                if let Ok(bitmap) = js_get(&p, "bitmap").dyn_into::<web_sys::ImageBitmap>() {
                    bitmap.close();
                }
            }
        }
        Arrival::Tileset(..) | Arrival::NotMesh | Arrival::Failed => {}
    }
}

impl Drop for Tiles3dLayer {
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

#[wasm_bindgen(typescript_custom_section)]
const TYPES: &str = r"
/** Counters of a 3D Tiles layer */
export interface Tiles3dStats {
  /** Tiles drawn in the last frame */
  drawn: number;
  /** Meshes held on the GPU */
  loaded: number;
  /** Downloads of tiles in view */
  inFlight: number;
  /** Downloads of tiles just out of view (siblings of refined tiles), in the background */
  prefetching: number;
  /** GPU memory of the meshes, MB */
  gpuMb: number;
  /** Tiles known in the tree (external tilesets included once loaded) */
  tiles: number;
}
";
