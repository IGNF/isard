//! Domain · lidar — the point cloud layer: a cloud read from one file or many (a Virtual Point Cloud's, the IGN's
//! `LiDAR HD` tiles of a square kilometre, the application's own) by HTTP range requests, whatever draws it. Its tree is
//! `lidar::source`'s (the cells of a cloud cut in files, its files, their heads, hierarchy pages and nodes); which of
//! its nodes the view wants, draws and loads, the graphic engine's `streaming` (each node's points on the GPU the
//! content of its node), measured by `isard_map::camera::volumes` (the screen's middle first), within the style's point
//! budget and requests a second. What the streaming wants is asked as tasks (`lidar::task`, through the `Tasks` port:
//! the page's decoding workers, natively the application's threads, the same function): a cell's files, a file's head
//! and its hierarchy pages, read here with the file's CRS; a node's points decompressed and placed there through the
//! grid made here (`lidar::frame`), back as vertices, uploaded at the frame's upload step. The nodes are drawn by the
//! graphic engine's `renderer::points` (lit by its `renderer::edl` when the style asks for it), through the GPU's
//! memory port: any backend draws its list.
//!
//! - `heads`: a file's head read (COPC, EPT, Potree), its CRS (`Resolve`), its hierarchy pages
//! - `requests`: the streaming's requests as tasks, what they gave taken in, the nodes' vertices put on the GPU
//! - `draw`: the look and the nodes drawn, as `renderer::points` takes them
//!
//! What the layer asks of the application holding it (its clock, a frame, its console) is its `LayerHost`; the map's GPU
//! memory budget is the holder's: it unloads the nodes not drawn past it (`unloadable_nodes`, `unload_node`).

mod draw;
mod heads;
mod requests;

use super::files::PointCloudFile;
use super::pick::{Anchor, PointCloudPoint};
use super::source::{Content, Files, PointCloudSource};
use super::style::{PointCloudStyle, PointStyle};
use super::task::Vertices;
use glam::{DMat4, DVec2, DVec3};
use heads::Cloud;
use isard_graphic_engine::renderer::draw::{Bindings, Draw, DrawList, Mesh, Resources};
use isard_graphic_engine::renderer::graph::Layering;
use isard_graphic_engine::renderer::graph::Listed;
use isard_graphic_engine::renderer::meshes::UploadedPoints;
use isard_graphic_engine::renderer::meshes::vertices::points::STRIDE;
use isard_graphic_engine::renderer::picking::{Hit, Nodes};
use isard_graphic_engine::renderer::points::PointDraws;
use isard_graphic_engine::spatial::HAS_CONTENT;
use isard_graphic_engine::streaming::{Motion, NextUpdate, Streaming};
use isard_map::camera::volumes::StreamedVolumes;
use isard_map::map::host::LayerHost;
use isard_map::map::layer::FrameScene;
use isard_map::map::layer::Layer;
use isard_map::map::layers::Layers;
use isard_rhi::memory::{Buffer, Gpu};
use isard_system::HostedTasks;
use std::cell::RefCell;
use std::collections::{HashMap, VecDeque};
use std::rc::Rc;

pub use heads::{own_or_built_in, unknown_crs};

/// x, y pairs of a CRS to longitudes and latitudes (degrees), as many; an error when it cannot (the page's function
/// threw)
pub type Inverse = Rc<dyn Fn(&[f64]) -> Result<Vec<f64>, String>>;

/// The CRS of a file from its WKT (none without) and the EPSG code it names (none without): its inverse, and the EPSG
/// code it is when it is one (the geoid's default). The page's asks its own function (its `crs` option, else the one
/// registered or built in by its geodesy module); an application's, `own_or_built_in`
pub type Resolve = Rc<dyn Fn(Option<&str>, Option<u32>) -> Result<(Inverse, Option<u32>), String>>;

/// The application's own files of a cell: asked with the cell's box (west, south, east, north, degrees), given once to
/// the function passed (`Files`, or why not); what stops the asking, if it can be stopped
pub type OwnFiles = Rc<dyn Fn([f64; 4], FilesGiven) -> Option<Box<dyn FnOnce()>>>;

/// What the application calls once with a cell's files (`OwnFiles`)
pub type FilesGiven = Box<dyn FnOnce(Result<Vec<PointCloudFile>, String>)>;

/// Where a cloud cut in files takes its files
#[derive(Clone)]
pub enum FilesSource {
    /// A Virtual Point Cloud at a URL (a `data:` URL holds it), read once
    Vpc(String),
    /// The IGN's `LiDAR HD` over France, its index's vector tiles
    LidarHd,
    /// The application's own, asked for each cell of a zoom the view reaches
    Own(OwnFiles),
}

/// The zoom of the cells the application's own files are asked for, unless it says (`addPointCloud`'s `minZoom`):
/// about a square kilometre, `LiDAR HD`'s tiles
pub const CELL_ZOOM: u32 = 14;

/// Requests a second to the Géoplateforme (data.geopf.fr allows 10)
pub const GEOPLATEFORME_RATE: f64 = 8.0;

/// What a point cloud reads: one file, or the files of a cloud cut in tiles
#[derive(Clone)]
pub enum Opened {
    /// A COPC file, an EPT's `ept.json`, a Potree's `metadata.json` or `cloud.js`
    File(String),
    /// Files opened as the view reaches them
    Files(FilesSource),
}

impl Opened {
    /// What a cloud reads from its URL and its files (`addPointCloud`'s `url`, `files`): its files when it has some
    /// (a URL ending in `.vpc` its VPC's), else its file
    ///
    /// # Errors
    ///
    /// A 3D Tiles tileset (any JSON but an EPT's or a Potree's: the 3D Tiles layer draws its points), or neither a URL
    /// nor files
    pub fn of(url: Option<String>, files: Option<FilesSource>) -> Result<Self, String> {
        if let Some(url) = &url {
            let path = url.split(['?', '#']).next().unwrap_or(url).to_ascii_lowercase();
            let extension = std::path::Path::new(&path).extension().and_then(|e| e.to_str());
            let tileset = extension == Some("json") && !super::files::is_ept(&path) && !super::files::is_potree(&path);

            if tileset {
                return Err(format!(
                    "addPointCloud does not read 3D Tiles ({url}): use addTiles3d({{ url, pointSize, maxScreenSpaceError }})"
                ));
            }
            if extension == Some("vpc") {
                return Ok(Self::Files(FilesSource::Vpc(url.clone())));
            }
        }

        match (url, files) {
            (_, Some(files)) => Ok(Self::Files(files)),
            (Some(url), None) => Ok(Self::File(url)),
            (None, None) => Err("a point cloud wants `url` or `files`".into()),
        }
    }

    /// Requests a second at most, unless the application says: the Géoplateforme's for a cloud on data.geopf.fr or cut
    /// in files (`LiDAR HD`'s tiles are there), no limit elsewhere (infinite)
    #[must_use]
    pub fn requests_per_second(&self) -> f64 {
        let on_geoplateforme =
            |url: &str| url.starts_with("https://data.geopf.fr/") || url.starts_with("http://data.geopf.fr/");

        match self {
            Self::File(url) if !on_geoplateforme(url) => f64::INFINITY,
            Self::File(_) | Self::Files(_) => GEOPLATEFORME_RATE,
        }
    }
}

/// What the application says of a cloud's CRS beyond its files (`addPointCloud`'s `geoid`, `verticalScale`,
/// `verticalOffset`): each, when said, over what a file says
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct PointCloudCrs {
    /// Its altitudes are above the geoid (NGF-IGN69), raised by the geoid's height; else as the file's CRS says
    /// (Lambert 93 and the CC zones, a WKT naming IGN69 or NGF: `isard_geodesy::file_crs::geoid_by_default`)
    pub geoid: Option<bool>,
    /// Metres of a unit of z; else the WKT's vertical unit (its projected one when it names no vertical), else 1
    pub vertical_scale: Option<f64>,
    /// Metres added to its altitudes where it stands (after the scale and the geoid); else 0
    pub vertical_offset: Option<f64>,
}

/// What the last frame of a point cloud did (the page's `PointCloudStats`; `gpu_bytes`: its `gpuMb` in bytes), the
/// streaming's counters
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

/// What a point cloud says of itself once its head is read (its first file's, for a cloud of many: the page's
/// `PointCloudInfo`)
#[derive(Clone, Debug, PartialEq)]
pub struct PointCloudInfo {
    /// Points in the file (the whole EPT)
    pub points: u64,
    /// LAS point format of a COPC file (6 to 8); none for an EPT, its nodes saying theirs
    pub format: Option<u8>,
    /// The WKT of its CRS, if the file has one
    pub wkt: Option<String>,
    /// The center of its cube: longitude, latitude
    pub center: [f64; 2],
    /// Its altitudes, lowest and highest (metres)
    pub altitudes: [f64; 2],
}

/// What a point cloud's frame reads besides the layers' frame (`crate::Frame`)
#[derive(Clone, Copy, Debug)]
pub struct Loading {
    /// The frame's number: the nodes drawn in it are marked so (`unloadable_nodes`)
    pub number: u64,
    /// The camera moved during the last frames
    pub moving: bool,
    /// Requests in flight the map gives a layer of meshes (its loading profile's); a point cloud takes half of them,
    /// two at least
    pub mesh_requests: usize,
    /// The map's GPU memory is past its budget: nothing is asked, the nodes of the view kept
    pub over_budget: bool,
}

impl Loading {
    /// From what the map tells its layers before a frame: its GPU memory at its budget, nothing more is asked
    #[must_use]
    pub const fn of(loading: &isard_map::map::update::FrameLoading<'_>) -> Self {
        Self {
            number: loading.number,
            moving: loading.moving,
            mesh_requests: loading.loading.mesh_requests,
            over_budget: loading.memory.held >= loading.memory.budget,
        }
    }
}

/// The points of a node on the GPU, and where they are
struct DrawnNode {
    points: UploadedPoints,
    anchor: Anchor,
    /// The frame that last drew them
    used: u64,
}

impl DrawnNode {
    /// Bytes of their vertices on the GPU
    fn bytes(&self) -> usize {
        self.points.count as usize * STRIDE
    }
}

/// The application's own files of a cell as they arrive: (node, request number, files)
type Inbox = Rc<RefCell<Vec<(u32, u32, Result<Vec<PointCloudFile>, String>)>>>;

/// A request in flight: its number (only the answer to the current request of a node counts), how it is stopped,
/// where a node's points are anchored
struct Request {
    id: u32,
    stop: Stop,
    anchor: Option<Anchor>,
}

/// How a request is stopped once the streaming no longer wants it
enum Stop {
    /// Its task, by its number
    Task,
    /// The application's own files of a cell: by what its function gave, if anything
    Own(Option<Box<dyn FnOnce()>>),
}

/// A point cloud of one file or many, streamed by node: its tree's source, its streaming, the requests in flight and
/// what arrived, and the nodes' draws
pub struct PointCloudLayer {
    /// The CRS of a file, from the application
    resolve: Resolve,
    /// What the application says of the clouds' altitudes over what the files say
    crs_options: PointCloudCrs,
    /// The nodes of its tree read so far; none before its files are set
    source: Option<PointCloudSource>,
    /// The application's own files, asked for each cell (`Files::Asked`)
    own: Option<OwnFiles>,
    /// Which nodes the view wants, draws and asks for; each one's points on the GPU, held by its node
    streaming: Streaming<DrawnNode>,
    /// Its files once their head is read, by their number in the source
    clouds: Vec<Option<Cloud>>,
    /// The requests in flight, by node
    requests: HashMap<u32, Request>,
    /// Where its tasks run, and their results (the map's point clouds share them)
    tasks: Rc<RefCell<HostedTasks>>,
    inbox: Inbox,
    /// Arrived, waiting for their upload: the node, its vertices and where they are anchored
    queue: VecDeque<(u32, Vertices, Anchor)>,
    /// The points' look, uniforms, picking numbers and EDL: the graphic engine's draws
    draws: PointDraws,
    /// How its points are drawn and loaded (`set_style`)
    style: PointStyle,
    /// Requests a second at most (`set_requests_per_second`): no limit by default
    requests_per_second: f64,
    /// The intensities of the first node, when the style gives no range
    auto_intensity: Option<[f64; 2]>,
    /// The nodes the frame draws, their points on the GPU
    drawn: Vec<u32>,
    /// What the last traversal saw (the view's matrix, its center and scale, the error, the budget): the next one runs
    /// only if one changed
    seen: Option<(DMat4, DVec2, f64, f64, u64)>,
    /// Contents let go, freed at the next frame (the last one may still list them)
    released: Vec<DrawnNode>,
    /// The next update the streaming needs, and the frame asked for it
    next_update: NextUpdate,
    /// Counters of the last frame
    stats: PointCloudStats,
    host: Rc<dyn LayerHost>,
}

/// A streaming without a tree yet; the nodes kept besides the view's left to the map's GPU memory budget (`unloadable_nodes`)
fn new_streaming() -> Streaming<DrawnNode> {
    Streaming::new(DVec3::ZERO, PointStyle::default().max_error, usize::MAX)
}

impl PointCloudLayer {
    /// The cloud of the file at `url` (none: its files set later, `set_files`), drawn through `gpu`; `resolve` gives a
    /// file's CRS, `crs` what the application says of the altitudes, `tasks` where its contents are loaded (the page's
    /// decoding workers, natively the application's threads)
    ///
    /// # Errors
    ///
    /// The palette and the ramp could not be made on the GPU
    pub fn new(
        gpu: &dyn Gpu,
        url: Option<String>,
        (resolve, crs): (Resolve, PointCloudCrs),
        tasks: Rc<RefCell<HostedTasks>>,
        host: Rc<dyn LayerHost>,
    ) -> Result<Self, String> {
        let style = PointCloudStyle::default();
        let draws = PointDraws::new(gpu, &style.palette(), &style.ramp())?;
        let mut layer = Self {
            resolve,
            crs_options: crs,
            source: None,
            own: None,
            streaming: new_streaming(),
            clouds: Vec::new(),
            requests: HashMap::new(),
            tasks,
            inbox: Rc::default(),
            queue: VecDeque::new(),
            draws,
            style: PointStyle::default(),
            requests_per_second: f64::INFINITY,
            auto_intensity: None,
            drawn: Vec::new(),
            seen: None,
            released: Vec::new(),
            next_update: NextUpdate::default(),
            stats: PointCloudStats::default(),
            host,
        };

        if let Some(url) = url {
            layer.open(Files::One(url), None);
        }

        Ok(layer)
    }

    /// Its files from now on, from `source` (the application's own asked for each cell of `zoom` the view reaches):
    /// the former ones closed (their requests stopped, their nodes off the GPU), the new ones read from nothing as the
    /// view reaches them, each file opened once its footprint counts on screen
    pub fn set_files(&mut self, source: FilesSource, zoom: u32) {
        match source {
            FilesSource::Vpc(url) => self.open(Files::Vpc(url), None),
            FilesSource::LidarHd => self.open(Files::LidarHd, None),
            FilesSource::Own(own) => self.open(Files::Asked { zoom }, Some(own)),
        }
    }

    /// Its files from now on (`own`: the application's, for `Files::Asked`)
    fn open(&mut self, files: Files, own: Option<OwnFiles>) {
        self.close();
        self.source = Some(PointCloudSource::new(files));
        self.own = own;
        self.host.redraw();
    }

    /// Its requests stopped, its nodes let go (freed at the next frame), its files forgotten
    fn close(&mut self) {
        let requests: Vec<Request> = self.requests.drain().map(|(_, request)| request).collect();

        for request in requests {
            self.stop(request);
        }

        let mut former = std::mem::replace(&mut self.streaming, new_streaming());

        former.release_all();
        self.released.extend(former.take_work().released);
        self.queue.clear();
        self.clouds.clear();
        self.drawn.clear();
        self.auto_intensity = None;
        self.seen = None;
    }

    /// The URLs of its files open, the first read first
    #[must_use]
    pub fn files(&self) -> Vec<String> {
        self.source
            .iter()
            .flat_map(PointCloudSource::files_open)
            .map(str::to_owned)
            .collect()
    }

    /// What its first file open says of itself, none before a head is read
    #[must_use]
    pub fn info(&self) -> Option<PointCloudInfo> {
        let cloud = self.clouds.iter().flatten().next()?;
        let vertical = cloud.crs.units.vertical;
        let [low, high] = cloud.altitudes;

        Some(PointCloudInfo {
            points: cloud.points,
            format: cloud.point_format,
            wkt: cloud.wkt.clone(),
            center: cloud.center,
            altitudes: [low * vertical, high * vertical],
        })
    }

    /// Counters of the last frame
    #[must_use]
    pub const fn stats(&self) -> PointCloudStats {
        self.stats
    }

    /// How its points are drawn and loaded from now on: their look, its classes' colors and its ramp of the altitudes
    /// sent to the GPU's tables (the nodes' points stay as they are)
    pub fn set_style(&mut self, gpu: &dyn Gpu, style: &PointCloudStyle) {
        self.style = style.points();
        self.draws.set_palette(gpu, &style.palette());
        self.draws.set_ramp(gpu, &style.ramp());
        self.host.redraw();
    }

    /// Requests a second at most from now on (a server limiting them: `Opened::requests_per_second`); infinite
    /// for no limit, as what is not a rate (0, a negative number)
    pub fn set_requests_per_second(&mut self, per_second: f64) {
        self.requests_per_second = if per_second > 0.0 { per_second } else { f64::INFINITY };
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
    fn stream(&mut self, frame: &crate::Frame<'_>, loading: &Loading) {
        let Some(source) = &self.source else {
            return;
        };
        let style = &self.style;
        let streaming = &mut self.streaming;

        streaming.max_error = style.max_error;
        streaming.policy.max_weight = usize::try_from(style.budget).unwrap_or(usize::MAX);
        streaming.policy.requests_per_second = self.requests_per_second;
        // A 429 or 503 halves the requests in flight for a while, as the rasters'
        streaming.policy.throttle = true;
        // Nothing asked past the map's budget: the nodes of the view are kept (`touch`), as the 3D Tiles'
        streaming.max_requests = if loading.over_budget {
            0
        } else {
            (loading.mesh_requests / 2).max(2)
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

        let motion = Motion {
            changed,
            moving: loading.moving,
        };
        let due = streaming.update(source, &volumes, motion, self.host.now());

        // A frame when the streaming needs one though nothing moves (a request waiting for its turn, a retry after a
        // failure)
        if let Some(at) = self.next_update.set(due, loading.moving) {
            self.host.redraw_at(at);
        }
        self.seen = Some(seen);

        let work = self.streaming.take_work();

        for node in work.cancel {
            if let Some(request) = self.requests.remove(&node) {
                self.stop(request);
            }
        }
        self.released.extend(work.released);
        for load in work.load {
            self.request(load.node, load.key, load.urgent);
        }
    }

    /// Marks drawn in `frame` the contents the frame wants: unloaded past the map's budget, they would be asked again,
    /// and so on
    fn touch(&mut self, frame: u64) {
        let streaming = &mut self.streaming;
        let wanted: Vec<u32> = [streaming.wanted(), streaming.drawn()].concat();

        for node in wanted {
            if let Some(points) = streaming.content_mut(node) {
                points.used = frame;
            }
        }
    }

    /// Whether nodes the view wants wait for their request (wanted for too short a while as the camera moves, or held
    /// back by the rate): still loading. Neither what is not there (a 404), nor what the budget has no room for (it is
    /// not asked), nor what failed (asked again after a pause, the layer does not hold the map back meanwhile)
    fn waiting(&self) -> bool {
        let streaming = &self.streaming;
        let tree = streaming.tree();

        streaming.max_requests > 0
            && streaming.wanted().iter().any(|&node| {
                tree.has(node, HAS_CONTENT)
                    && streaming.may_come(node)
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

    /// A frame of the cloud (what arrived taken in and uploaded before, at the frame's first and upload steps): the
    /// streaming brought to the view (requests made and stopped), the nodes drawn marked (the map keeps its GPU memory
    /// within its budget) and their draws written. Whether more frames are needed (loading)
    pub fn prepare(&mut self, frame: &crate::Frame<'_>, loading: &Loading) -> bool {
        // The last frame's draws are done with them
        self.released.clear();

        self.stream(frame, loading);

        let streaming = &self.streaming;

        self.drawn.clear();
        self.drawn
            .extend(streaming.drawn().iter().copied().filter(|&node| streaming.holds(node)));
        self.touch(loading.number);
        self.prepare_nodes(frame);
        self.update_stats();
        if !self.queue.is_empty() {
            self.host.redraw();
        }

        self.streaming.in_flight() > 0
            || !self.queue.is_empty()
            || (loading.moving && self.next_update.is_needed())
            || ((loading.moving || self.next_update.is_needed()) && self.waiting())
    }

    /// Its list of the frame (`prepare`'s)
    #[must_use]
    pub const fn list(&self) -> &DrawList {
        self.draws.list()
    }

    /// GPU memory of its nodes (bytes): what the map's budget counts
    #[must_use]
    pub fn gpu_bytes(&self) -> usize {
        self.streaming.held_bytes()
    }

    /// Its nodes not drawn in `frame`: the frame that last drew each, its bytes and its node, which the map may unload
    /// past its budget (`unload_node`)
    pub fn unloadable_nodes(&self, frame: u64) -> impl Iterator<Item = (u64, usize, u32)> {
        self.streaming
            .contents()
            .filter(move |(_, points)| points.used < frame)
            .map(|(node, points)| (points.used, points.bytes(), node))
    }

    /// Lets go of a node's points: freed at the next frame
    pub fn unload_node(&mut self, node: u32) {
        self.streaming.unload(node);
    }

    /// How the last frame numbered its points in the picking pass, node after node
    #[must_use]
    pub const fn pick_numbering(&self) -> &Nodes {
        self.draws.pick_nodes()
    }

    /// Where the vertex of a point picked is on the GPU, while its node is: its node's vertices, its offset and its
    /// length (bytes), to read it back
    #[must_use]
    pub fn picked_vertex(&self, hit: &Hit) -> Option<(&Buffer, u64, u64)> {
        let node_points = self.streaming.content(hit.node?)?;

        if hit.index >= node_points.points.count {
            return None;
        }

        let stride = STRIDE as u64;

        Some((&node_points.points.buffer, u64::from(hit.index) * stride, stride))
    }

    /// The point picked from its vertex's `bytes` read back (`picked_vertex`), while its node is on the GPU
    #[must_use]
    pub fn point(&self, hit: &Hit, vertex: &[u8]) -> Option<PointCloudPoint> {
        let node = hit.node?;
        let node_points = self.streaming.content(node)?;
        let cloud = self.cloud_of(node)?;

        super::pick::point(vertex, &node_points.anchor, &cloud.crs.units, cloud.colors)
    }
}

impl isard_map::map::layer::Layer for PointCloudLayer {
    // What its tasks gave taken in, its nodes uploaded within the frame's upload time (one at least), then its frame
    fn update(&mut self, frame: &crate::Frame<'_>, loading: &isard_map::map::update::FrameLoading<'_>) -> bool {
        self.receive();
        while self.upload_next(frame.gpu, loading.number) && self.host.now() < loading.uploads_until {}

        Self::prepare(self, frame, &Loading::of(loading))
    }

    /// Its list of the frame (`update`'s), its handles its own
    fn lists<'a>(&'a self, scene: &mut FrameScene<'a>, layering: Layering) {
        scene.layers.push(Listed {
            list: Self::list(self),
            resources: self,
            layering,
        });
    }

    // Its lit points laid over the frame once
    fn repeats_on_world_copies(&self) -> bool {
        false
    }

    fn gpu_bytes(&self) -> usize {
        Self::gpu_bytes(self)
    }

    fn unloadable(
        &self,
        frame: u64,
        layer: usize,
        out: &mut Vec<isard_graphic_engine::streaming::budgets::Unloadable<(usize, usize)>>,
    ) {
        out.extend(
            self.unloadable_nodes(frame)
                .map(|(used, bytes, node)| (used, bytes, (layer, node as usize))),
        );
    }

    // Lets go of a node's points (by its node): freed at the next frame
    fn unload(&mut self, node: usize) {
        if let Ok(node) = u32::try_from(node) {
            self.unload_node(node);
        }
    }

    fn pick_nodes(&self) -> Option<isard_graphic_engine::renderer::picking::Nodes> {
        Some(self.pick_numbering().clone())
    }

    fn as_any_mut(&mut self) -> Option<&mut dyn std::any::Any> {
        Some(self)
    }

    fn as_any(&self) -> Option<&dyn std::any::Any> {
        Some(self)
    }

    fn pickable(&self) -> bool {
        true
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

    fn offscreen(&self, _: &DrawList) -> Option<isard_graphic_engine::renderer::graph::Target<'_>> {
        self.draws.target()
    }
}

impl Drop for PointCloudLayer {
    /// Stops the downloads
    fn drop(&mut self) {
        let requests: Vec<Request> = self.requests.drain().map(|(_, request)| request).collect();

        for request in requests {
            self.stop(request);
        }
    }
}

/// What the tasks of the point clouds among `layers` gave, taken in by each (the frame's first step)
pub fn receive_all<T: Layer>(layers: &mut Layers<T>) {
    for cloud in point_clouds_mut(layers) {
        cloud.receive();
    }
}

/// Uploads the first node come from its task of the point clouds among `layers` through `gpu`, in frame `frame` (the
/// frame's upload step); whether others still wait
pub fn upload_next_node<T: Layer>(layers: &mut Layers<T>, gpu: &dyn Gpu, frame: u64) -> bool {
    let mut clouds = point_clouds_mut(layers).filter(|cloud| cloud.uploads_waiting());
    let Some(first) = clouds.next() else {
        return false;
    };

    first.upload_next(gpu, frame) || clouds.next().is_some()
}

/// The point cloud layers among `layers`, in their order
fn point_clouds_mut<T: Layer>(layers: &mut Layers<T>) -> impl Iterator<Item = &mut PointCloudLayer> {
    layers
        .iter_mut()
        .filter_map(|(_, layer)| layer.as_any_mut()?.downcast_mut::<PointCloudLayer>())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_cloud_reads_its_file_its_vpc_or_its_files_never_a_tileset() {
        let opened = |url: Option<&str>, files| Opened::of(url.map(str::to_owned), files);

        assert!(matches!(
            opened(Some("https://h.org/a.copc.laz"), None),
            Ok(Opened::File(_))
        ));
        assert!(matches!(
            opened(Some("https://h.org/e/ept.json"), None),
            Ok(Opened::File(_))
        ));
        assert!(matches!(
            opened(Some("lion/metadata.json?v=2"), None),
            Ok(Opened::File(_))
        ));
        assert!(matches!(
            opened(Some("paris.vpc"), Some(FilesSource::LidarHd)),
            Ok(Opened::Files(FilesSource::Vpc(url))) if url == "paris.vpc"
        ));
        assert!(matches!(
            opened(None, Some(FilesSource::LidarHd)),
            Ok(Opened::Files(FilesSource::LidarHd))
        ));
        assert!(opened(Some("https://h.org/tileset.json"), None).is_err_and(|e| e.contains("addTiles3d")));
        assert!(opened(None, None).is_err_and(|e| e.contains("`url` or `files`")));
    }

    #[test]
    fn the_geoplateforme_s_clouds_and_those_cut_in_files_at_its_rate() {
        let rate = |url: Option<&str>, files| Opened::of(url.map(str::to_owned), files).unwrap().requests_per_second();

        assert_eq!(
            rate(Some("https://data.geopf.fr/chunk/a.copc.laz"), None),
            GEOPLATEFORME_RATE
        );
        assert_eq!(rate(None, Some(FilesSource::LidarHd)), GEOPLATEFORME_RATE);
        assert_eq!(rate(Some("survey.vpc"), None), GEOPLATEFORME_RATE);
        assert!(rate(Some("https://h.org/a.copc.laz"), None).is_infinite());
    }
}
