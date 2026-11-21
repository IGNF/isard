//! The COPC layer: a point cloud read from one file or many (the IGN's tiles of a square kilometre, opened as the
//! camera moves) by HTTP range requests. Each file's head (header, VLRs) first, then the pages of its hierarchy as the
//! traversal reaches them, both fetched here and parsed by `lidar::copc`; the chunks of the nodes in view go to
//! the decoding workers, which decompress them with the point cloud module and position their points through the grid
//! made here (`lidar::frame`), and come back as vertices, uploaded a few per frame. Natively the same: the requests
//! through the application's network (`host::native::Network`, its ranges), the nodes decoded by the decoding threads
//! standing for the workers (`host::native::off_thread`, `lidar::decode`, the same code), the CRS the application's
//! (`PointCloudCrs`). The files are traversed as one
//! (`lidar::traversal`): one queue by priority, one point budget, one rate of requests. The CRS is the page's
//! (`resolve`: the WKT of a file to the inverse projection, from proj4 or built in), the altitudes raised by the RAF20
//! geoid where they are above it (IGN69). Nodes are kept within the map's GPU memory budget (least recently drawn
//! unloaded first), their downloads aborted when they leave the selection; requests are held to a rate when the server
//! limits it (the Géoplateforme: 10 a second).
//!
//! - `source`: a file of the cloud, its slot among the files
//! - `hierarchy`: the heads and the hierarchy pages, the CRS of a file and the nodes placed by it
//! - `nodes`: the nodes' requests to the decoding workers, their grids, the rate of the requests
//! - `upload`: what arrived taken in, the nodes' vertices put on the GPU
//! - `selection`: the nodes selected for the view and drawn, the counters of a frame
//! - `draw`: the look and the draws, Eye-Dome Lighting (the picking pass goes with the engine's passes)
//!
//! The style, the requests' rate and the nodes' grids are `lidar::stream`'s, shared with the engine on wgpu

mod bindings;
mod draw;
mod follow;
mod hierarchy;
mod nodes;
mod selection;
mod source;
mod upload;

use super::Pipelines;
use crate::layer::{Encode, Frame, Layer, PassTimes};
use crate::render::layers::points::GpuPoints;
use crate::render::shared::loading::{Resident, State, Unloadable};
use glam::DVec3;
use isard_core::draw::{Bindings, Draw, DrawList, Mesh, Pass, Resources};
use isard_scene::lidar::points::{EDL, PointDraws};
use lidar::stream::{Bucket, Style};
use lidar::traversal::{Held, NodeId, Selection};
use source::Source;
use std::cell::RefCell;
use std::collections::VecDeque;
use std::rc::Rc;
#[cfg(target_arch = "wasm32")]
use wasm_bindgen::prelude::*;

#[cfg(not(target_arch = "wasm32"))]
pub use bindings::{PointCloudInfo, PointCloudStyle};
#[cfg(not(target_arch = "wasm32"))]
pub use draw::PointCloudPoint;
pub use follow::FilesSource;
#[cfg(not(target_arch = "wasm32"))]
pub use follow::OwnFiles;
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

/// Bits of a node's index in the key the map unloads it by (`Layer::unload`), its file's slot above them
const NODE_BITS: u32 = 20;

/// Files of a cloud at most: their slots and a node's index fit in a `usize` of 32 bits (WebAssembly)
pub const MAX_FILES: usize = 1 << (32 - NODE_BITS - 1);

/// The key of a node for the map's budget (`Layer::unloadable`)
const fn unload_key((slot, node): NodeId) -> usize {
    (slot << NODE_BITS) | node
}

/// The points of a node on the GPU, and where they are: the anchor of their positions, the vertical there, the
/// altitude of the anchor (CRS z, metres)
pub struct NodePoints {
    points: GpuPoints,
    anchor: DVec3,
    up: DVec3,
    base: f64,
    used: u64,
}

impl Resident for NodePoints {
    fn bytes(&self) -> usize {
        self.points.count as usize * lidar::points::STRIDE
    }

    fn used(&self) -> u64 {
        self.used
    }

    fn touch(&mut self, frame: u64) {
        self.used = frame;
    }
}

/// What arrives for a file, told by its slot and its number (a file removed since, its slot taken by another, is not
/// this one)
enum Arrival {
    Head(usize, u32, Result<Vec<u8>, String>),
    Page(usize, u32, usize, Result<Vec<u8>, String>),
    /// A node's vertices by its request number
    Points(NodeId, u32, Result<Vertices, String>),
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
    /// Nodes requested, not arrived yet
    pub in_flight: usize,
    /// Bytes of the nodes on the GPU
    pub gpu_bytes: usize,
    /// Nodes of the hierarchies known so far (their pages loaded)
    pub known: usize,
    /// Files open: their head read
    pub files: usize,
}

/// A COPC point cloud of one file or many, streamed by node: the files' heads and hierarchy pages, their nodes'
/// states, the requests throttled by a token bucket, and the program that draws them
pub struct PointCloudLayer {
    /// The page's (the application's) own CRS, when a file's is not built in
    resolve: Resolve,
    /// What the page (the application) says of the clouds' altitudes over what the files say
    crs_options: PointCloudCrs,
    /// The files by slot (None: a slot free)
    sources: Vec<Option<Source>>,
    /// The slots of the files, the first opened first
    order: Vec<usize>,
    /// The number of the next file
    next_number: u32,
    inbox: Rc<RefCell<Vec<Arrival>>>,
    /// Arrived, waiting for their upload
    queue: VecDeque<(NodeId, Vertices)>,
    /// The decoding workers (natively, the decoding threads)
    #[cfg(target_arch = "wasm32")]
    loader: Option<JsValue>,
    /// The points' look, uniforms and EDL: the scene's draws
    draws: PointDraws,
    /// Current style, set by `setPointCloudStyle`
    pub style: Style,
    /// The intensities of the first node, when the page gives no range
    auto_intensity: Option<[f64; 2]>,
    bucket: Bucket,
    /// A frame is asked for once the bucket has a token again (requests held back)
    waking: Rc<std::cell::Cell<bool>>,
    selection: Selection,
    /// The nodes drawn lately, drawn a while still once out of the selection (`HOLD_MS`)
    held: Held,
    /// Statistics of the last frame
    pub stats: PointCloudStats,
    redraw: Rc<dyn Fn()>,
    /// The nodes of the last frame, in the order drawn, and the handle of their first point in the picking pass
    picked: Vec<(NodeId, u32)>,
    /// Its files following the camera, a cloud cut in files (`follow_files`)
    follow: Option<follow::Follow>,
}

impl PointCloudLayer {
    /// The files of `urls`, the first opened first; `resolve` gives the page's CRS for a file's WKT, `loader` the
    /// decoding workers if any (natively, the decoding threads), `redraw` is called when something arrives
    pub fn new(
        (device, _, shared): (&wgpu::Device, &wgpu::Queue, &crate::render::Shared),
        urls: Vec<String>,
        (resolve, crs_options): (Resolve, PointCloudCrs),
        #[cfg(target_arch = "wasm32")] loader: Option<JsValue>,
        redraw: &Rc<dyn Fn()>,
    ) -> Self {
        // The engine's pipelines of the point clouds, made with the first (kept by the materials)
        Pipelines::of(device, shared);

        let mut layer = Self {
            resolve,
            crs_options,
            sources: Vec::new(),
            order: Vec::new(),
            next_number: 0,
            inbox: Rc::default(),
            queue: VecDeque::new(),
            #[cfg(target_arch = "wasm32")]
            loader,
            draws: PointDraws::new(&shared.memory).expect("a palette of 256 texels"),
            style: Style::default(),
            auto_intensity: None,
            bucket: Bucket::default(),
            waking: Rc::default(),
            selection: Selection::default(),
            held: Held::default(),
            stats: PointCloudStats::default(),
            redraw: redraw.clone(),
            picked: Vec::new(),
            follow: None,
        };

        #[cfg(target_arch = "wasm32")]
        if layer.loader.is_none() {
            source::fail(
                &urls.join(", "),
                "point clouds are decoded by the decoding workers: `workers: false` leaves them out",
            );

            return layer;
        }
        layer.set_files(urls);

        layer
    }

    /// The files of the cloud now, the first opened first: those kept stay as they are, the others are closed (their
    /// downloads aborted, their nodes off the GPU), the new ones opened as the rate allows
    pub fn set_files(&mut self, urls: Vec<String>) {
        #[cfg(target_arch = "wasm32")]
        if self.loader.is_none() {
            return;
        }

        let urls: Vec<String> = urls.into_iter().take(MAX_FILES).collect();
        let kept: std::collections::HashSet<&str> = urls.iter().map(String::as_str).collect();
        let closed: Vec<Source> = self
            .sources
            .iter_mut()
            .enumerate()
            .filter(|(_, open)| open.as_ref().is_some_and(|source| !kept.contains(source.url.as_str())))
            .filter_map(|(slot, open)| {
                self.held.forget(slot);
                open.take()
            })
            .collect();

        for source in closed {
            self.close(source);
        }

        self.order = urls
            .into_iter()
            .map(|url| {
                self.sources
                    .iter()
                    .position(|open| open.as_ref().is_some_and(|source| source.url == url))
                    .unwrap_or_else(|| self.open(url))
            })
            .collect();
        (self.redraw)();
    }

    /// Its files from `source` following the camera (asked each time it stops), none open under `min_zoom`,
    /// `max_files` at most, the nearest its center: those it has now kept until the next answer
    pub fn follow_files(&mut self, source: follow::FilesSource, (min_zoom, max_files): (f64, usize)) {
        self.follow = Some(follow::Follow::new(
            source,
            (min_zoom, max_files.min(MAX_FILES)),
            #[cfg(target_arch = "wasm32")]
            self.loader.clone(),
        ));
        (self.redraw)();
    }

    /// The URLs of its files open, the first opened first
    pub fn files(&self) -> Vec<String> {
        self.order
            .iter()
            .filter_map(|&slot| self.source(slot).map(|source| source.url.clone()))
            .collect()
    }

    /// Its files following the camera: those that arrived opened; the files over the view asked once the camera
    /// stopped on another view. Whether frames are needed until then (the camera still moving)
    fn follow_camera(&mut self, frame: &Frame) -> bool {
        let Some(follow) = &mut self.follow else {
            return false;
        };
        let arrived = follow.take();

        if !frame.moving {
            let camera = frame.camera;
            let center = isard_core::view::camera::lon_lat(camera.center);

            follow.ask((camera.view_bounds(), [center.x, center.y], camera.zoom), &self.redraw);
        }
        if let Some(urls) = arrived {
            self.set_files(urls);
        }

        frame.moving
    }

    /// A file in a free slot (or a new one); its slot
    fn open(&mut self, url: String) -> usize {
        let source = Source::new(url, self.next_number);

        self.next_number = self.next_number.wrapping_add(1);
        if let Some(slot) = self.sources.iter().position(Option::is_none) {
            self.sources[slot] = Some(source);

            slot
        } else {
            self.sources.push(Some(source));

            self.sources.len() - 1
        }
    }

    /// A file closed: its downloads aborted (its nodes leave the GPU with it)
    fn close(&self, mut source: Source) {
        for state in source.states.drain() {
            if let State::Loading(loading) = state {
                self.abort(&loading);
            }
        }
    }

    /// The file in a slot, if any
    fn source(&self, slot: usize) -> Option<&Source> {
        self.sources.get(slot).and_then(Option::as_ref)
    }

    fn source_mut(&mut self, slot: usize) -> Option<&mut Source> {
        self.sources.get_mut(slot).and_then(Option::as_mut)
    }

    /// The first file open, in the order given
    fn first_cloud(&self) -> Option<&source::Cloud> {
        self.order.iter().find_map(|&slot| self.source(slot)?.cloud.as_ref())
    }

    /// The files open, by slot
    fn open_sources(&self) -> impl Iterator<Item = (usize, &Source)> {
        self.sources
            .iter()
            .enumerate()
            .filter_map(|(slot, s)| s.as_ref().map(|s| (slot, s)))
    }

    /// A frame of the cloud: what arrived taken in, the nodes selected, heads, pages then nodes requested (within the
    /// rate), the nodes drawn marked (the map keeps its GPU memory within its budget). Whether more frames are needed
    /// (loading, held back)
    fn prepare_cloud(&mut self, frame: &Frame) -> bool {
        let following = self.follow_camera(frame);

        self.receive(frame);

        let now = crate::host::now();
        let holding = self.select_nodes(frame.view, now);

        // Heads first, a few at once: the files nearest first come one after the other; then the pages, which the
        // nodes under them wait for
        let rate = self.style.rate;
        let heads_held = self.request_heads(rate);
        let pages_held = self.request_pages(rate, now);
        let nodes_held = self.request_nodes(frame, rate, now);
        let held = heads_held || pages_held || nodes_held;

        self.touch_drawn(frame);
        self.prepare_nodes(frame);

        let in_flight = self.update_stats();

        if !self.queue.is_empty() {
            (self.redraw)();
        }
        if held {
            self.wake(rate);
        }

        following
            || holding
            || held
            || in_flight > 0
            || !self.queue.is_empty()
            || self.open_sources().any(|(_, s)| s.reading())
    }
}

impl isard_engine::layer::LayerState for PointCloudLayer {
    fn repeats(&self) -> bool {
        false
    }

    fn held(&self) -> usize {
        self.open_sources().map(|(_, s)| s.states.counts().2).sum()
    }

    fn unloadable(&self, frame: u64, layer: usize, out: &mut Vec<Unloadable<(usize, usize)>>) {
        for (slot, source) in self.open_sources() {
            source.states.unloadable(frame, |i| (layer, unload_key((slot, i))), out);
        }
    }

    fn unload(&mut self, key: usize) {
        let node = key & ((1 << NODE_BITS) - 1);

        if let Some(source) = self.source_mut(key >> NODE_BITS) {
            source.states.replace(node, State::Unloaded);
        }
    }

    fn pickable(&self) -> bool {
        true
    }
}

impl Layer for PointCloudLayer {
    fn prepare(&mut self, frame: &Frame) -> bool {
        self.prepare_cloud(frame)
    }

    /// With EDL, its points lit into its targets (`Pass::Offscreen`), before the frame's pass, cleared
    fn offscreen(&self, encoder: &mut wgpu::CommandEncoder, encode: &Encode, times: &mut PassTimes<'_, '_>) {
        let list = self.draws.list();
        let Some(target) = self.draws.target().filter(|_| list.draws_in(Pass::Offscreen)) else {
            return;
        };
        let objects = encode.shared.memory.objects();
        let views: Option<Vec<wgpu::TextureView>> =
            target.colors.iter().map(|&image| objects.attachment(image)).collect();
        let (Some(colors), Some(depth)) = (views, objects.attachment(target.depth)) else {
            return;
        };

        drop(objects);

        let attachments: Vec<Option<wgpu::RenderPassColorAttachment>> = colors
            .iter()
            .map(|view| {
                Some(wgpu::RenderPassColorAttachment {
                    view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                        store: wgpu::StoreOp::Store,
                    },
                })
            })
            .collect();
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("edl"),
            color_attachments: &attachments,
            depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                view: &depth,
                depth_ops: Some(wgpu::Operations {
                    load: wgpu::LoadOp::Clear(1.0),
                    store: wgpu::StoreOp::Store,
                }),
                stencil_ops: None,
            }),
            timestamp_writes: times.render(),
            ..Default::default()
        });

        crate::render::draw::encode(&mut pass, (list, self), Pass::Offscreen, encode);
    }

    fn draws(&self) -> Option<(&DrawList, &dyn crate::render::draw::Resources)> {
        Some((self.draws.list(), self))
    }

    fn pick_bytes(&self, index: u32, shared: &crate::render::Shared) -> Option<(wgpu::Buffer, u64, u64)> {
        let ((slot, node), rank) = self.picked_point(index)?;
        let Some(State::Ready(node_points)) = self.source(slot)?.states.get(node) else {
            return None;
        };
        let stride = lidar::points::STRIDE as u64;
        let buffer = shared.memory.objects().buffer(&node_points.points.buffer).clone();

        Some((buffer, u64::from(rank) * stride, stride))
    }

    fn describe_pick(&self, index: u32, bytes: &[u8]) -> Option<crate::layer::PickDetail> {
        let point = self.point(index, bytes)?;

        #[cfg(target_arch = "wasm32")]
        return Some(point.to_js());
        #[cfg(not(target_arch = "wasm32"))]
        return Some(crate::layer::PickDetail::Point(point));
    }
}

/// Its draws: the `k`-th node drawn's points and group (`isard_scene::lidar::points`)
impl Resources for PointCloudLayer {
    fn mesh(&self, draw: &Draw) -> Option<Mesh<'_>> {
        // The EDL over the screen: no vertices
        if draw.bindings == EDL {
            return Some(Mesh {
                vertices: None,
                indices: None,
                instances: None,
                more: None,
                short: false,
            });
        }

        let &((slot, node), _) = self.picked.get(draw.bindings.0 as usize)?;
        let Some(State::Ready(node)) = self.source(slot)?.states.get(node) else {
            return None;
        };

        Some(Mesh {
            vertices: Some(&node.points.buffer),
            indices: None,
            instances: None,
            more: None,
            short: false,
        })
    }

    fn bindings(&self, draw: &Draw) -> Option<Bindings<'_>> {
        if draw.bindings == EDL {
            return Some(Bindings::Edl {
                edl: self.draws.edl_group()?,
            });
        }

        Some(Bindings::Points {
            points: self.draws.group(draw.bindings.0 as usize)?,
        })
    }

    fn offscreen(&self) -> Option<isard_core::draw::graph::Target<'_>> {
        self.draws.target()
    }
}

impl Drop for PointCloudLayer {
    /// Stops the downloads
    fn drop(&mut self) {
        let sources: Vec<Source> = self.sources.iter_mut().filter_map(Option::take).collect();

        for source in sources {
            self.close(source);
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
