//! The COPC layer: a point cloud read from one file or many (the IGN's tiles of a square kilometre, opened as the
//! camera moves) by HTTP range requests. Each file's head (header, VLRs) first, then the pages of its hierarchy as the
//! traversal reaches them, both fetched here and parsed by `pointcloud::copc`; the chunks of the nodes in view go to
//! the decoding workers, which decompress them with the point cloud module and position their points through the grid
//! made here (`pointcloud::frame`), and come back as vertices, uploaded a few per frame. The files are traversed as one
//! (`pointcloud::traversal`): one queue by priority, one point budget, one rate of requests. The CRS is the page's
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
//! The style, the requests' rate and the nodes' grids are `pointcloud::stream`'s, shared with the engine on wgpu

mod bindings;
mod draw;
mod hierarchy;
mod nodes;
mod selection;
mod source;
mod upload;

use super::PointDraws;
use crate::layer::{Encode, Frame, FramePass, Layer, PassTimes};
use crate::render::layers::tiles3d::gpu::GpuPoints;
use crate::render::layers::tiles3d::state::{Resident, State, Unloadable};
use glam::DVec3;
use pointcloud::stream::{Bucket, Style};
use pointcloud::traversal::{Held, NodeId, Selection};
use source::Source;
use std::cell::RefCell;
use std::collections::VecDeque;
use std::rc::Rc;
use wasm_bindgen::prelude::*;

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
        self.points.count as usize * pointcloud::points::STRIDE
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
    /// A node's vertices (a `Uint8Array`) by its request number
    Points(NodeId, u32, Result<JsValue, String>),
}

/// What the last frame of a point cloud did, for the page's statistics
#[derive(Default, Clone, Copy)]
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
    /// The page's CRS for a WKT: `(wkt: string | undefined) => { inverse, geoid, verticalScale, verticalOffset }`
    resolve: js_sys::Function,
    /// The files by slot (None: a slot free)
    sources: Vec<Option<Source>>,
    /// The slots of the files, the first opened first
    order: Vec<usize>,
    /// The number of the next file
    next_number: u32,
    inbox: Rc<RefCell<Vec<Arrival>>>,
    /// Arrived, waiting for their upload
    queue: VecDeque<(NodeId, JsValue)>,
    loader: Option<JsValue>,
    /// The points' look, uniforms and EDL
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
}

impl PointCloudLayer {
    /// The files of `urls`, the first opened first; `resolve` gives the page's CRS for a file's WKT, `loader` the
    /// decoding workers if any, `redraw` is called when something arrives
    pub fn new(
        (device, queue, shared): (&wgpu::Device, &wgpu::Queue, &crate::render::Shared),
        urls: Vec<String>,
        resolve: js_sys::Function,
        loader: Option<JsValue>,
        redraw: &Rc<dyn Fn()>,
    ) -> Self {
        let mut layer = Self {
            resolve,
            sources: Vec::new(),
            order: Vec::new(),
            next_number: 0,
            inbox: Rc::default(),
            queue: VecDeque::new(),
            loader,
            draws: PointDraws::new(device, queue, shared),
            style: Style::default(),
            auto_intensity: None,
            bucket: Bucket::default(),
            waking: Rc::default(),
            selection: Selection::default(),
            held: Held::default(),
            stats: PointCloudStats::default(),
            redraw: redraw.clone(),
            picked: Vec::new(),
        };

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
        self.receive(frame);

        let now = js_sys::Date::now();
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

        holding || held || in_flight > 0 || !self.queue.is_empty() || self.open_sources().any(|(_, s)| s.reading())
    }
}

impl Layer for PointCloudLayer {
    fn prepare(&mut self, frame: &Frame) -> bool {
        self.prepare_cloud(frame)
    }

    fn repeats(&self) -> bool {
        false
    }

    fn offscreen(&self, encoder: &mut wgpu::CommandEncoder, encode: &Encode, times: &mut PassTimes<'_, '_>) {
        self.draws.offscreen(encoder, encode, times, self.drawn());
    }

    fn encode(&self, pass: &mut FramePass<'_>, encode: &Encode) {
        self.draws.encode(pass.render(), encode, self.drawn());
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

    fn encode_pick(&self, pass: &mut wgpu::RenderPass<'_>, encode: &Encode) {
        self.draws.encode_pick(pass, encode, self.drawn());
    }

    fn pick_bytes(&self, index: u32) -> Option<(wgpu::Buffer, u64, u64)> {
        let ((slot, node), rank) = self.picked_point(index)?;
        let Some(State::Ready(node_points)) = self.source(slot)?.states.get(node) else {
            return None;
        };
        let stride = pointcloud::points::STRIDE as u64;

        Some((node_points.points.buffer.clone(), u64::from(rank) * stride, stride))
    }

    fn describe_pick(&self, index: u32, bytes: &[u8]) -> Option<JsValue> {
        self.point(index, bytes)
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

/** The CRS of a point cloud, as the page resolves it from the file's WKT (`addPointCloud`) */
export interface PointCloudCrs {
  /** x, y pairs of the CRS to longitudes, latitudes (degrees) */
  inverse(xy: Float64Array): Float64Array;
  /** The altitudes are above the geoid (IGN69): raised by the RAF20 geoid height */
  geoid: boolean;
  /** Metres of a unit of z */
  verticalScale: number;
  /** Metres added to every altitude once in metres, the geoid's height too (`verticalOffset`) */
  verticalOffset?: number;
}
";
