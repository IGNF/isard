//! The COPC layer: a point cloud read from one file by HTTP range requests. Its head (header, VLRs) first, then the
//! pages of its hierarchy as the traversal reaches them, both fetched here and parsed by `pointcloud::copc`; the
//! chunks of the nodes in view go to the decoding workers, which decompress them with the point cloud module and
//! position their points through the grid made here (`pointcloud::frame`), and come back as vertices, uploaded a few
//! per frame. The CRS is the page's (`resolve`: the WKT of the file to the inverse projection, from proj4 or built in),
//! the altitudes raised by the RAF20 geoid where they are above it (IGN69). Nodes are kept within the map's GPU
//! memory budget (least recently drawn unloaded first), their downloads aborted when they leave the selection; requests are
//! held to a rate when the server limits it (the Géoplateforme: 10 a second).
//!
//! - `hierarchy`: the head and the hierarchy pages, the CRS of the file and the nodes placed by it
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
mod upload;

use super::PointDraws;
use crate::js;
use crate::layer::{Encode, Frame, FramePass, Layer};
use crate::render::tiles3d::gpu::GpuPoints;
use crate::render::tiles3d::state::{Resident, State, States, Unloadable};
use glam::DVec3;
use hierarchy::{Crs, HEAD_BYTES};
use pointcloud::copc::{Copc, Hierarchy};
use pointcloud::points::Layout;
use pointcloud::stream::{Bucket, Style};
use pointcloud::traversal::Selection;
use std::cell::RefCell;
use std::collections::{HashMap, VecDeque};
use std::rc::Rc;
use wasm_bindgen::prelude::*;

/// A point cloud once its head is read
struct Cloud {
    copc: Copc,
    hierarchy: Hierarchy,
    crs: Crs,
    layout: Layout,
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

enum Arrival {
    Head(Result<Vec<u8>, String>),
    Page(usize, Result<Vec<u8>, String>),
    /// A node's vertices (a `Uint8Array`) by its request number
    Points(usize, u32, Result<JsValue, String>),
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
    /// Nodes of the hierarchy known so far (its pages loaded)
    pub known: usize,
}

/// A COPC point cloud streamed by node: the header and hierarchy pages, the nodes' states, the requests throttled
/// by a token bucket, and the program that draws them
pub struct PointCloudLayer {
    url: String,
    /// The page's CRS for a WKT: `(wkt: string | undefined) => { inverse, geoid, verticalScale }`
    resolve: js_sys::Function,
    /// Attempts at the head so far, None once given up
    head: Option<u32>,
    cloud: Option<Cloud>,
    states: States<NodePoints>,
    /// Where each node requested is: its anchor, vertical and altitude, for its upload
    anchors: HashMap<usize, (DVec3, DVec3, f64)>,
    /// Pages loading, and pages that failed (asked again after this time, ms)
    pages: HashMap<usize, Option<f64>>,
    inbox: Rc<RefCell<Vec<Arrival>>>,
    /// Arrived, waiting for their upload
    queue: VecDeque<(usize, JsValue)>,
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
    /// Statistics of the last frame
    pub stats: PointCloudStats,
    redraw: Rc<dyn Fn()>,
    /// The nodes of the last frame, in the order drawn, and the handle of their first point in the picking pass
    picked: Vec<(usize, u32)>,
}

impl PointCloudLayer {
    /// Starts with the head of `url` (its header and root page); `resolve` gives the page's CRS for the file's WKT,
    /// `loader` the decoding workers if any, `redraw` is called when something arrives
    pub fn new(
        (device, queue, shared): (&wgpu::Device, &wgpu::Queue, &crate::render::Shared),
        url: String,
        resolve: js_sys::Function,
        loader: Option<JsValue>,
        redraw: &Rc<dyn Fn()>,
    ) -> Self {
        let mut layer = Self {
            url,
            resolve,
            head: Some(0),
            cloud: None,
            states: States::default(),
            anchors: HashMap::new(),
            pages: HashMap::new(),
            inbox: Rc::default(),
            queue: VecDeque::new(),
            loader,
            draws: PointDraws::new(device, queue, shared),
            style: Style::default(),
            auto_intensity: None,
            bucket: Bucket::default(),
            waking: Rc::default(),
            selection: Selection::default(),
            stats: PointCloudStats::default(),
            redraw: redraw.clone(),
            picked: Vec::new(),
        };

        if layer.loader.is_none() {
            layer.fail("point clouds are decoded by the decoding workers: `workers: false` leaves them out");
            layer.head = None;

            return layer;
        }
        layer.fetch_head(HEAD_BYTES, 0.0);

        layer
    }

    fn fail(&self, error: &str) {
        js::error(&format!("Point cloud {}: {error}", self.url));
    }

    /// A frame of the cloud: what arrived taken in, the nodes selected, pages then nodes requested (within the rate),
    /// the nodes drawn marked (the map keeps its GPU memory within its budget). Whether more frames are needed (loading, held back)
    fn prepare_cloud(&mut self, frame: &Frame) -> bool {
        self.receive(frame);

        let waiting = self.head.is_some() && self.cloud.is_none();

        if self.cloud.is_none() {
            return waiting && self.head == Some(0);
        }

        let now = js_sys::Date::now();

        self.select_nodes(frame.view, now);

        // Pages first: the nodes under them wait for them
        let rate = self.style.rate;
        let pages_held = self.request_pages(rate, now);
        let nodes_held = self.request_nodes(frame, rate, now);
        let held = pages_held || nodes_held;

        self.touch_drawn(frame);
        self.prepare_nodes(frame);

        let in_flight = self.update_stats();

        if !self.queue.is_empty() {
            (self.redraw)();
        }
        if held {
            self.wake(rate);
        }

        held || in_flight > 0 || !self.queue.is_empty() || self.pages.values().any(Option::is_none)
    }
}

impl Layer for PointCloudLayer {
    fn prepare(&mut self, frame: &Frame) -> bool {
        self.prepare_cloud(frame)
    }

    fn offscreen(&self, encoder: &mut wgpu::CommandEncoder, encode: &Encode) {
        self.draws.offscreen(encoder, encode, self.drawn());
    }

    fn encode(&self, pass: &mut FramePass<'_>, encode: &Encode) {
        self.draws.encode(pass.render(), encode, self.drawn());
    }

    fn held(&self) -> usize {
        self.states.counts().2
    }

    fn unloadable(&self, frame: u64, layer: usize, out: &mut Vec<Unloadable<(usize, usize)>>) {
        self.states.unloadable(frame, |i| (layer, i), out);
    }

    fn unload(&mut self, node: usize) {
        self.states.replace(node, State::Unloaded);
    }

    fn pickable(&self) -> bool {
        true
    }

    fn encode_pick(&self, pass: &mut wgpu::RenderPass<'_>, encode: &Encode) {
        self.draws.encode_pick(pass, encode, self.drawn());
    }

    fn pick_bytes(&self, index: u32) -> Option<(wgpu::Buffer, u64, u64)> {
        let (node, i) = self.picked_point(index)?;
        let Some(State::Ready(n)) = self.states.get(node) else {
            return None;
        };
        let stride = pointcloud::points::STRIDE as u64;

        Some((n.points.buffer.clone(), u64::from(i) * stride, stride))
    }

    fn describe_pick(&self, index: u32, bytes: &[u8]) -> Option<JsValue> {
        self.point(index, bytes)
    }
}

impl Drop for PointCloudLayer {
    /// Stops the downloads
    fn drop(&mut self) {
        for i in 0..self.states.len() {
            if let Some(State::Loading(loading)) = self.states.get(i) {
                self.abort(loading);
            }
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
  /** Nodes known in the hierarchy (its pages loaded so far) */
  known: number;
}

/** What a point cloud says of itself once its head is read */
export interface PointCloudInfo {
  /** Points in the file */
  points: number;
  /** LAS point format (6 to 8: 7 and 8 with colors) */
  format: number;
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
}
";
