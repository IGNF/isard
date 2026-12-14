//! The COPC layer: a point cloud read from one file or many (a Virtual Point Cloud's, the IGN's `LiDAR HD` tiles of a
//! square kilometre, the page's own) by HTTP range requests. Its tree is `isard_layers::lidar::source`'s (the cells of
//! a cloud cut in files, its files, their heads, hierarchy pages and nodes); which of its nodes the view wants, draws
//! and loads, `isard_graphic_engine::streaming`'s (each node's points on the GPU the content of its node), measured by
//! `isard_map::camera::volumes` (the screen's middle first), within the style's point budget and requests a second.
//! This module fetches what the streaming asks: a cell's files, a file's head (header, VLRs) and its hierarchy pages,
//! parsed here by `isard_layers::lidar`; the chunks of the nodes in view go to the decoding workers, which decompress
//! them with the point cloud module and position their points through the grid made here (`lidar::frame`), and come
//! back as vertices, uploaded a few per frame. Natively the same: the requests through the application's network
//! (`host::native::Network`, its ranges), the nodes decoded by the decoding threads standing for the workers
//! (`host::native::off_thread`, the same code), the CRS the application's (`PointCloudCrs`). The CRS is the page's
//! (`resolve`: the WKT of a file to the inverse projection, from proj4 or built in), the altitudes raised by the RAF20
//! geoid where they are above it (IGN69). Nodes are kept within the map's GPU memory budget (least recently drawn
//! unloaded first), their downloads stopped when the streaming no longer wants them.
//!
//! - `files`: the files of a cell or of a Virtual Point Cloud, read
//! - `hierarchy`: the heads and the hierarchy pages, the CRS of a file
//! - `nodes`: the nodes' requests to the decoding workers, their grids
//! - `upload`: what arrived taken in, the nodes' vertices put on the GPU
//! - `draw`: the look and the nodes drawn, as the graphic engine's `renderer::points` takes them (their draw list, their
//!   numbering in the picking pass, Eye-Dome Lighting there), the point picked
//!
//! The style is `lidar::stream`'s

mod bindings;
mod draw;
mod files;
mod hierarchy;
mod nodes;
mod upload;

use crate::layer::{Frame, Layer};
use crate::render::layers::tiles3d::next_request;
use glam::{DMat4, DVec2, DVec3};
use hierarchy::Cloud;
use isard_engine::loading::{Resident, Unloadable};
use isard_graphic_engine::renderer::draw::{Bindings, Draw, DrawList, Mesh, Resources};
use isard_graphic_engine::renderer::meshes::UploadedPoints;
use isard_graphic_engine::renderer::picking::{Hit, Nodes};
use isard_graphic_engine::renderer::points::PointDraws;
use isard_graphic_engine::spatial::HAS_CONTENT;
use isard_graphic_engine::streaming::Streaming;
use isard_layers::lidar::files::PointCloudFile;
use isard_layers::lidar::source::{Content, Files, PointCloudSource};
use isard_map::camera::volumes::StreamedVolumes;
use lidar::stream::Style;
use std::cell::RefCell;
use std::collections::{HashMap, VecDeque};
use std::rc::Rc;
#[cfg(target_arch = "wasm32")]
use wasm_bindgen::prelude::*;

#[cfg(not(target_arch = "wasm32"))]
pub use bindings::{PointCloudInfo, PointCloudStyle};
#[cfg(not(target_arch = "wasm32"))]
pub use draw::PointCloudPoint;
pub use files::{FilesSource, OwnFiles};
pub use hierarchy::PointCloudCrs;
#[cfg(target_arch = "wasm32")]
pub use hierarchy::Resolve;
#[cfg(not(target_arch = "wasm32"))]
pub use hierarchy::{Inverse, Resolve};

/// A node's vertices as they arrive: from the decoding workers (a `Uint8Array`), or the decoding threads natively
#[cfg(target_arch = "wasm32")]
type Vertices = JsValue;
#[cfg(not(target_arch = "wasm32"))]
type Vertices = Vec<u8>;

/// Where a node's points are: the anchor of their positions (ECEF), the vertical there, the altitude of the anchor
/// (CRS z, metres)
type Anchor = (DVec3, DVec3, f64);

/// The points of a node on the GPU, and where they are
pub struct NodePoints {
    points: UploadedPoints,
    anchor: DVec3,
    up: DVec3,
    base: f64,
    used: u64,
}

impl Resident for NodePoints {
    fn bytes(&self) -> usize {
        self.points.count as usize * isard_graphic_engine::renderer::meshes::vertices::points::STRIDE
    }

    fn used(&self) -> u64 {
        self.used
    }

    fn touch(&mut self, frame: u64) {
        self.used = frame;
    }
}

/// What arrives for a node's request
enum Arrival {
    /// The files of a cell (`LiDAR HD`'s index tile, the page's own) or of the Virtual Point Cloud
    Files(Result<Vec<PointCloudFile>, String>),
    /// A file's head: a COPC file's first bytes, an EPT's or a Potree's metadata
    Head(Result<Vec<u8>, String>),
    /// A hierarchy page
    Page(Result<Vec<u8>, String>),
    /// A node's vertices, and where they are anchored
    Points(Result<Vertices, String>, Anchor),
}

/// (node, request number, arrival)
type Inbox = Rc<RefCell<Vec<(u32, u32, Arrival)>>>;

/// A request in flight: its number (only the answer to the current request of a node counts), how it is stopped
struct Request {
    id: u32,
    stop: Stop,
}

/// How a request is stopped once the streaming no longer wants it
enum Stop {
    /// It is not: a cell's files, a head or a page, small and soon there
    Never,
    /// A node's points in the decoding workers, by the request's number
    #[cfg(target_arch = "wasm32")]
    Worker,
    /// The page's files of a cell, by their signal
    #[cfg(target_arch = "wasm32")]
    Signal(web_sys::AbortController),
    /// Natively, its download
    #[cfg(not(target_arch = "wasm32"))]
    Abort(crate::host::Abort),
}

/// What the last frame of a point cloud did, for the page's statistics (`gpu_bytes`: the page's `gpuMb` in bytes)
#[derive(Default, Clone, Copy, Debug)]
pub struct PointCloudStats {
    /// Points drawn
    pub points: u64,
    /// Nodes drawn
    pub nodes: usize,
    /// Nodes on the GPU
    pub loaded: usize,
    /// Requests in flight
    pub in_flight: usize,
    /// Bytes of the nodes on the GPU
    pub gpu_bytes: usize,
    /// Nodes of the hierarchies known so far (their pages loaded)
    pub known: usize,
    /// Files open: their head read
    pub files: usize,
}

/// A point cloud of one file or many, streamed by node: its tree's source, its streaming, the requests in flight and
/// what arrived, and the program that draws them
pub struct PointCloudLayer {
    /// The page's (the application's) own CRS, when a file's is not built in
    resolve: Resolve,
    /// What the page (the application) says of the clouds' altitudes over what the files say
    crs_options: PointCloudCrs,
    /// The nodes of its tree read so far; none before its files are set
    source: Option<PointCloudSource>,
    /// The page's (the application's) own files, asked for each cell (`Files::Asked`)
    own: Option<OwnFiles>,
    /// Which nodes the view wants, draws and asks for; each one's points on the GPU, held by its node
    streaming: Streaming<NodePoints>,
    /// Its files once their head is read, by their number in the source
    clouds: Vec<Option<Cloud>>,
    /// The requests in flight, by node
    requests: HashMap<u32, Request>,
    inbox: Inbox,
    /// Arrived, waiting for their upload: the node, its vertices and where they are anchored
    queue: VecDeque<(u32, Vertices, Anchor)>,
    /// The decoding workers (natively, the decoding threads)
    #[cfg(target_arch = "wasm32")]
    loader: Option<JsValue>,
    /// The points' look, uniforms, picking numbers and EDL: the graphic engine's draws
    draws: PointDraws,
    /// Current style, set by `setPointCloudStyle`
    pub style: Style,
    /// The intensities of the first node, when the page gives no range
    auto_intensity: Option<[f64; 2]>,
    /// The nodes the frame draws, their points on the GPU
    drawn: Vec<u32>,
    /// What the last traversal saw (the view's matrix, its center and scale, the error, the budget): the next one runs
    /// only if one changed
    seen: Option<(DMat4, DVec2, f64, f64, u64)>,
    /// Contents let go, freed at the next frame (the last one may still list them)
    released: Vec<NodePoints>,
    /// When a frame is due though nothing moves (a request waiting for its turn or for the rate, a retry), ms
    wake: Option<f64>,
    /// Statistics of the last frame
    pub stats: PointCloudStats,
    redraw: Rc<dyn Fn()>,
}

/// A streaming without a tree yet; the nodes kept besides the view's left to the map's GPU memory budget
/// (`LayerState::unloadable`), as the 3D Tiles'
fn new_streaming() -> Streaming<NodePoints> {
    Streaming::new(DVec3::ZERO, Style::default().max_error, usize::MAX)
}

impl PointCloudLayer {
    /// The cloud of the file at `url` (none: its files set later, `set_files`); `resolve` gives the page's CRS for a
    /// file's WKT, `loader` the decoding workers if any (natively, the decoding threads), `redraw` is called when
    /// something arrives
    pub fn new(
        (_, _, shared): (&wgpu::Device, &wgpu::Queue, &crate::render::Shared),
        url: Option<String>,
        (resolve, crs_options): (Resolve, PointCloudCrs),
        #[cfg(target_arch = "wasm32")] loader: Option<JsValue>,
        redraw: &Rc<dyn Fn()>,
    ) -> Self {
        let mut layer = Self {
            resolve,
            crs_options,
            source: None,
            own: None,
            streaming: new_streaming(),
            clouds: Vec::new(),
            requests: HashMap::new(),
            inbox: Rc::default(),
            queue: VecDeque::new(),
            #[cfg(target_arch = "wasm32")]
            loader,
            draws: PointDraws::new(
                &shared.memory,
                &isard_layers::lidar::style::palette(&[]),
                &isard_layers::lidar::style::ramp_texels(&isard_layers::lidar::style::ELEVATION_RAMP),
            )
            .expect("a palette of 256 texels"),
            style: Style::default(),
            auto_intensity: None,
            drawn: Vec::new(),
            seen: None,
            released: Vec::new(),
            wake: None,
            stats: PointCloudStats::default(),
            redraw: redraw.clone(),
        };

        if let Some(url) = url {
            layer.set_files(Files::One(url), None);
        }

        layer
    }

    /// Its files from now on (`own`: the page's or the application's, for `Files::Asked`): the former ones closed (their
    /// requests stopped, their nodes off the GPU), the new ones read from nothing as the view reaches them
    pub fn set_files(&mut self, files: Files, own: Option<OwnFiles>) {
        #[cfg(target_arch = "wasm32")]
        if self.loader.is_none() {
            hierarchy::fail(
                "",
                "point clouds are decoded by the decoding workers: `workers: false` leaves them out",
            );

            return;
        }

        self.close();
        self.source = Some(PointCloudSource::new(files));
        self.own = own;
        (self.redraw)();
    }

    /// Its requests stopped, its nodes let go (freed at the next frame), its files forgotten
    fn close(&mut self) {
        let requests: Vec<Request> = self.requests.drain().map(|(_, request)| request).collect();

        for request in &requests {
            self.stop(request);
        }

        let mut former = std::mem::replace(&mut self.streaming, new_streaming());

        former.release_all();
        self.released.extend(former.take_work().released);
        self.queue.clear();
        self.clouds.clear();
        self.drawn.clear();
        self.seen = None;
    }

    /// The URLs of its files open, the first read first
    pub fn files(&self) -> Vec<String> {
        self.source
            .iter()
            .flat_map(PointCloudSource::files_open)
            .map(str::to_owned)
            .collect()
    }

    /// The file a node of the tree is in, once its head is read
    fn cloud_of(&self, node: u32) -> Option<&Cloud> {
        let key = self.streaming.tree().key(node);
        let (Content::Points { file, .. } | Content::Page { file, .. }) = self.source.as_ref()?.content(key)? else {
            return None;
        };

        self.clouds.get(file)?.as_ref()
    }

    /// Brings the streaming to the frame's view (`isard_graphic_engine::streaming`): the nodes it wants, those drawn,
    /// the requests to make and to stop, the contents let go (freed at the next frame)
    fn stream(&mut self, frame: &Frame) {
        let Some(source) = &self.source else {
            return;
        };
        let now = crate::host::now();
        let memory = frame.memory;
        let style = &self.style;
        let streaming = &mut self.streaming;

        streaming.max_error = style.max_error;
        streaming.policy.max_weight = usize::try_from(style.budget).unwrap_or(usize::MAX);
        streaming.policy.requests_per_second = if style.rate > 0.0 { style.rate } else { f64::INFINITY };
        // A 429 or 503 halves the requests in flight for a while, as the rasters' (`retry`)
        streaming.policy.throttle = true;
        // Nothing asked past the map's budget: the nodes of the view are kept (`touch`), as the 3D Tiles'
        streaming.max_requests = if memory.held >= memory.budget {
            0
        } else {
            (frame.loading.mesh_requests / 2).max(2)
        };

        let view = frame.view;
        let seen = (
            view.view_proj,
            view.center,
            view.world_size,
            style.max_error,
            style.budget,
        );
        let changed = self.seen != Some(seen);
        let volumes = StreamedVolumes::new(view, None, |key| source.volume(key)).foveal();

        self.wake = streaming.update(source, &volumes, (changed, frame.moving), now);
        self.seen = Some(seen);

        let work = self.streaming.take_work();

        for node in work.cancel {
            if let Some(request) = self.requests.remove(&node) {
                self.stop(&request);
            }
        }
        self.released.extend(work.released);
        for load in work.load {
            self.request(load.node, load.key, load.urgent);
        }
    }

    /// Marks drawn in `frame` the contents the frame wants: unloaded past the budget (`Engine::keep_to_budget`), they
    /// would be asked again, and so on
    fn touch(&mut self, frame: u64) {
        let streaming = &mut self.streaming;
        let wanted: Vec<u32> = [streaming.wanted(), streaming.drawn()].concat();

        for node in wanted {
            if let Some(points) = streaming.content_mut(node) {
                points.touch(frame);
            }
        }
    }

    /// A frame asked for at `wake` (ms), when the streaming needs one though nothing moves (a request waiting for its
    /// turn or for the rate, a retry after a failure)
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

    /// Whether nodes the view wants wait for their request (wanted for too short a while as the camera moves, or held
    /// back by the rate): still loading. Not past the budget (nothing is asked then), nor after a failure (asked again
    /// after a pause, the layer does not hold the map back meanwhile)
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

    /// The counters of this frame (`stats`)
    fn update_stats(&mut self) {
        let streaming = &self.streaming;

        self.stats = PointCloudStats {
            points: self
                .drawn
                .iter()
                .filter_map(|&node| streaming.content(node))
                .map(|points| u64::from(points.points.count))
                .sum(),
            nodes: self.drawn.len(),
            loaded: streaming.contents().count(),
            in_flight: streaming.in_flight(),
            gpu_bytes: streaming.held_bytes(),
            known: self.source.as_ref().map_or(0, PointCloudSource::known),
            files: self.source.as_ref().map_or(0, |source| source.files_open().count()),
        };
    }

    /// A frame of the cloud: what arrived taken in, the streaming brought to the view (requests made and stopped), the
    /// nodes drawn marked (the map keeps its GPU memory within its budget) and their draws written. Whether more frames
    /// are needed (loading)
    fn prepare_cloud(&mut self, frame: &Frame) -> bool {
        // The last frame's draws are done with them
        self.released.clear();
        self.receive(frame);

        let wake = self.wake;

        self.stream(frame);
        // While the camera moves, the next frames come anyway
        if !frame.moving && self.wake.is_some() && self.wake != wake {
            self.wake_up();
        }

        let streaming = &self.streaming;

        self.drawn.clear();
        self.drawn
            .extend(streaming.drawn().iter().copied().filter(|&node| streaming.holds(node)));
        self.touch(frame.number);
        self.prepare_nodes(frame);
        self.update_stats();
        if !self.queue.is_empty() {
            (self.redraw)();
        }

        self.streaming.in_flight() > 0
            || !self.queue.is_empty()
            || ((frame.moving || self.wake.is_some()) && self.waiting())
    }
}

impl isard_map::map::layers::Layer for PointCloudLayer {
    fn pickable(&self) -> bool {
        true
    }
}

impl isard_engine::layer::LayerState for PointCloudLayer {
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
                .filter(|(_, points)| points.used() < frame)
                .map(|(node, points)| (points.used(), points.bytes(), (layer, node as usize))),
        );
    }

    /// Lets go of a node's points (by its node): freed at the next frame
    fn unload(&mut self, node: usize) {
        if let Ok(node) = u32::try_from(node) {
            self.streaming.unload(node);
        }
    }

    fn pick_nodes(&self) -> Option<Nodes> {
        Some(self.draws.pick_nodes().clone())
    }
}

impl Layer for PointCloudLayer {
    fn prepare(&mut self, frame: &Frame) -> bool {
        self.prepare_cloud(frame)
    }

    fn draws(&self) -> Option<(&DrawList, &dyn isard_graphic_engine::renderer::draw::Resources)> {
        Some((self.draws.list(), self))
    }

    fn scene_draws(&self) -> Option<(&DrawList, &dyn isard_graphic_engine::renderer::draw::Resources)> {
        Some((self.draws.list(), self))
    }

    fn pick_bytes(&self, hit: &Hit, shared: &crate::render::Shared) -> Option<(wgpu::Buffer, u64, u64)> {
        let node_points = self.picked_node(hit)?;

        if hit.index >= node_points.points.count {
            return None;
        }

        let stride = isard_graphic_engine::renderer::meshes::vertices::points::STRIDE as u64;
        let buffer = shared.memory.objects().buffer(&node_points.points.buffer).clone();

        Some((buffer, u64::from(hit.index) * stride, stride))
    }

    fn describe_pick(&self, hit: &Hit, bytes: &[u8]) -> Option<crate::layer::PickDetail> {
        let point = self.point(hit, bytes)?;

        #[cfg(target_arch = "wasm32")]
        return Some(point.to_js());
        #[cfg(not(target_arch = "wasm32"))]
        return Some(crate::layer::PickDetail::Point(point));
    }
}

/// Its draws: the `k`-th node drawn's points and group (`isard_graphic_engine::renderer::points`)
impl Resources for PointCloudLayer {
    fn mesh(&self, draw: &Draw) -> Option<Mesh<'_>> {
        self.draws.mesh(draw, |node| {
            self.streaming.content(node).map(|points| &points.points.buffer)
        })
    }

    fn bindings(&self, draw: &Draw) -> Option<Bindings<'_>> {
        self.draws.bindings(draw)
    }

    fn offscreen(
        &self,
        _: &isard_graphic_engine::renderer::draw::DrawList,
    ) -> Option<isard_graphic_engine::renderer::graph::Target<'_>> {
        self.draws.target()
    }
}

impl Drop for PointCloudLayer {
    /// Stops the downloads
    fn drop(&mut self) {
        for request in self.requests.values() {
            self.stop(request);
        }
    }
}

#[cfg(target_arch = "wasm32")]
#[wasm_bindgen(typescript_custom_section)]
const TYPES: &str = r"
/** Counters of a point cloud layer */
export interface PointCloudStats {
  /** Points drawn in the last frame */
  points: number;
  /** Nodes drawn in the last frame */
  nodes: number;
  /** Nodes held on the GPU */
  loaded: number;
  /** Downloads under way */
  inFlight: number;
  /** GPU memory of the points, MB */
  gpuMb: number;
  /** Nodes known in the hierarchies (their pages loaded so far) */
  known: number;
  /** Files open (their head read) */
  files: number;
}

/** What a point cloud says of itself once its head is read (its first file's, for a cloud of many) */
export interface PointCloudInfo {
  /** Points in the file (the whole EPT) */
  points: number;
  /** LAS point format of a COPC file (6 to 8: 7 and 8 with colors); none for an EPT, its nodes saying theirs */
  format?: number;
  /** The WKT of its CRS, if the file has one */
  wkt?: string;
  /** The center of its cube: longitude, latitude */
  center: [lon: number, lat: number];
  /** Its altitudes, lowest and highest (metres) */
  altitudes: [min: number, max: number];
}

/** A point picked in a point cloud */
export interface PointCloudPoint {
  lonLat: [lon: number, lat: number];
  /** Metres above the ellipsoid */
  height: number;
  /** Its z in the file's vertical datum (metres) */
  altitude: number;
  classification: number;
  intensity: number;
  returnNumber: number;
  numberOfReturns: number;
  /** 8-bit color, files with colors only */
  rgb?: [r: number, g: number, b: number];
}

/** The page's own CRS for a point cloud's file (`addPointCloud`'s `resolve`): its `crs`, or one registered */
export interface PointCloudOwnCrs {
  /** x, y pairs of the CRS to longitudes, latitudes (degrees) */
  inverse(xy: Float64Array): Float64Array;
  /** The EPSG code it is, if one (the geoid's default: Lambert-93, the CC zones) */
  code?: number;
}
";
