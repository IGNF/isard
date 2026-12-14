//! The nodes' requests: their chunks sent to the decoding workers with the grid that positions their points (made
//! here from the page's CRS), the nearest first, held to the server's rate by a token bucket; aborted when they leave
//! the selection. Natively the same: each fetched through the application's network as a worker fetches it, then
//! decoded by a decoding thread (`host::native::off_thread`) as a worker decodes it (`lidar::decode`)

use super::source::{Cloud, Format, fail};
use super::{Arrival, PointCloudLayer};
#[cfg(target_arch = "wasm32")]
use crate::js::get as js_get;
use crate::layer::Frame;
use crate::render::layers::tiles3d::next_request;
use isard_engine::loading::{COOLDOWN_MS, Loading, State};
use lidar::copc::Content;
use lidar::stream::node_grid;
use lidar::traversal::NodeId;
#[cfg(target_arch = "wasm32")]
use wasm_bindgen::JsCast;
#[cfg(target_arch = "wasm32")]
use wasm_bindgen::prelude::*;
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_futures::JsFuture;

/// Requests of a frame fetched with a high priority
const URGENT_REQUESTS: usize = 4;

impl PointCloudLayer {
    /// Stops a node's request in the decoding workers; a pool that cannot stop it said
    #[cfg(target_arch = "wasm32")]
    pub(super) fn abort(&self, loading: &Loading) {
        if let Some(loader) = &self.loader
            && let Ok(abort) = js_get(loader, "abort").dyn_into::<js_sys::Function>()
            && let Err(e) = abort.call1(loader, &loading.id.into())
        {
            crate::host::warn(&format!("isard: a point cloud node's request not stopped: {e:?}"));
        }
    }

    /// Stops a node's request: its download, its decoding not started
    #[cfg(not(target_arch = "wasm32"))]
    #[expect(clippy::unused_self, reason = "the same call as the browser's")]
    pub(super) fn abort(&self, loading: &Loading) {
        use crate::host::Aborts as _;

        if let Some(abort) = &loading.controller {
            abort.abort();
        }
    }

    /// Asks the workers for a node's points: its chunk, how to decompress it, and the grid that positions them
    #[cfg(target_arch = "wasm32")]
    fn request(&mut self, (slot, node): NodeId, urgent: bool) -> Result<(), String> {
        let Some(loader) = &self.loader else {
            return Ok(());
        };
        let Some(source) = self.sources.get_mut(slot).and_then(Option::as_mut) else {
            return Ok(());
        };
        let Some(cloud) = &source.cloud else {
            return Ok(());
        };
        let Content::Points { offset, size, count } = cloud.hierarchy.nodes[node].content else {
            return Ok(());
        };
        let (grid, anchor, up, base) = node_grid(&cloud.hierarchy, node, &cloud.crs.units, |xy| cloud.crs.inverse(xy))?;
        let id = next_request();
        let priority = JsValue::from_str(if urgent { "high" } else { "low" });
        let grid = js_sys::Float64Array::from(&grid.numbers()[..]).into();
        let (url, load) = node_load(cloud, &source.url, node, (offset, size, count));
        let (method, values) = load_call(&url, &load, id, grid, priority);
        let load: js_sys::Function = js_get(loader, method)
            .dyn_into()
            .map_err(|_| "the decoding workers do not decode point clouds")?;
        let args = js_sys::Array::new();

        for value in values {
            args.push(&value);
        }

        let promise: js_sys::Promise = load
            .apply(loader, &args)
            .map_err(|e| format!("{e:?}"))?
            .dyn_into()
            .map_err(|_| "loadPoints gave no promise")?;

        source.anchors.insert(node, (anchor, up, base));
        source
            .states
            .replace(node, State::Loading(Loading { id, controller: None }));

        let (inbox, redraw) = (self.inbox.clone(), self.redraw.clone());

        wasm_bindgen_futures::spawn_local(async move {
            let result = JsFuture::from(promise).await.map_err(|e| format!("{e:?}"));

            inbox.borrow_mut().push(Arrival::Points((slot, node), id, result));
            redraw();
        });

        Ok(())
    }

    /// Requests held back by the rate: a frame once the next token is there
    pub(super) fn wake(&self, rate: f64) {
        if self.waking.replace(true) {
            return;
        }

        let (waking, redraw) = (self.waking.clone(), self.redraw.clone());
        let ms = (1000.0 / rate.max(0.1)).ceil() as i32;

        crate::host::spawn(async move {
            crate::host::sleep(f64::from(ms)).await;
            waking.set(false);
            redraw();
        });
    }

    /// Requests the nodes selected, whatever their file, the nearest first and as many as the frame allows while
    /// the map's GPU memory is under its budget (past it, the nodes of the view are kept, as `States::plan_requests`
    /// does); whether some were held back by the rate
    pub(super) fn request_nodes(&mut self, frame: &Frame, rate: f64, now: f64) -> bool {
        if frame.memory.held >= frame.memory.budget {
            return false;
        }

        let max_requests = (frame.loading.mesh_requests / 2).max(2);
        let mut in_flight: usize = self.open_sources().map(|(_, s)| s.states.counts().0).sum();
        let requests: Vec<NodeId> = self
            .selection
            .request
            .iter()
            .copied()
            .filter(|&(slot, node)| self.source(slot).is_some_and(|s| s.states.requestable(node)))
            .take_while(|_| {
                in_flight += 1;

                in_flight <= max_requests
            })
            .collect();

        for (rank, &id) in requests.iter().enumerate() {
            if !self.bucket.take(rate, now) {
                return true;
            }

            if let Err(e) = self.request(id, rank < URGENT_REQUESTS)
                && let Some(source) = self.source_mut(id.0)
            {
                fail(&source.url, &e);
                source.states.replace(id.1, State::Failed(now + COOLDOWN_MS));
            }
        }

        false
    }
}

/// What a node's points are fetched from and how they are decoded, on every platform: the decoding workers' call in
/// a browser (`load_call`), the decoding threads' natively (`load_here`)
enum NodeLoad {
    /// A COPC chunk by its range, decompressed as the LAZ VLR says (`loadPoints`)
    Copc {
        range: (u64, u64),
        laz: Vec<u8>,
        layout: isard_layers::lidar::points::Layout,
        count: u32,
    },
    /// A Potree node by its range of `octree.bin` (2.0), or its whole file (1.x, a length of 0: `loadPotree`)
    Potree {
        range: (u64, u64),
        layout: isard_layers::lidar::potree::Layout,
        count: u32,
    },
    /// An EPT or Potree 1.x node's whole LAS or LAZ file (`loadPointsFile`)
    File,
}

#[cfg(not(target_arch = "wasm32"))]
impl PointCloudLayer {
    /// A node's points fetched through the application's network, then decoded by a decoding thread, as the workers
    /// do in a browser: its chunk, how to decompress it, and the grid that positions them
    fn request(&mut self, (slot, node): NodeId, _urgent: bool) -> Result<(), String> {
        let Some(abort) = <crate::host::Abort as crate::host::Aborts>::start() else {
            return Ok(());
        };
        let Some(source) = self.sources.get_mut(slot).and_then(Option::as_mut) else {
            return Ok(());
        };
        let Some(cloud) = &source.cloud else {
            return Ok(());
        };
        let Content::Points { offset, size, count } = cloud.hierarchy.nodes[node].content else {
            return Ok(());
        };
        let (grid, anchor, up, base) = node_grid(&cloud.hierarchy, node, &cloud.crs.units, |xy| cloud.crs.inverse(xy))?;
        let id = next_request();
        let (url, load) = node_load(cloud, &source.url, node, (offset, size, count));

        source.anchors.insert(node, (anchor, up, base));
        source.states.replace(
            node,
            State::Loading(Loading {
                id,
                controller: Some(abort.clone()),
            }),
        );

        let (inbox, redraw) = (self.inbox.clone(), self.redraw.clone());

        crate::host::spawn(async move {
            let result = load_here(&url, load, grid, &abort).await;

            inbox.borrow_mut().push(Arrival::Points((slot, node), id, result));
            redraw();
        });

        Ok(())
    }
}

/// The URL a node's points are fetched from and how they are decoded: a COPC chunk by its range and LAZ VLR, a Potree
/// 2.0 node by its range, a Potree 1.x binary node's whole file positioned from its corner; an EPT or Potree 1.x node's
/// whole LAS or LAZ file
fn node_load(cloud: &Cloud, url: &str, node: usize, (offset, size, count): (u64, u32, u32)) -> (String, NodeLoad) {
    let range = (offset, u64::from(size));

    match &cloud.format {
        Format::Copc { laz } => (
            url.to_owned(),
            NodeLoad::Copc {
                range,
                laz: laz.clone(),
                layout: cloud.layout,
                count,
            },
        ),
        Format::Potree { base, layout } => (
            format!("{base}octree.bin"),
            NodeLoad::Potree {
                range,
                layout: layout.clone(),
                count,
            },
        ),
        Format::Potree1 {
            nodes: isard_layers::lidar::potree1::Nodes::Binary(layout),
            ..
        } => (
            cloud.node_url(node, false).unwrap_or_default(),
            NodeLoad::Potree {
                range: (0, 0),
                layout: isard_layers::lidar::potree1::node_layout(
                    layout,
                    &cloud.hierarchy.info,
                    &cloud.hierarchy.nodes[node].key,
                ),
                count,
            },
        ),
        Format::Ept { .. } | Format::Potree1 { .. } => {
            (cloud.node_url(node, false).unwrap_or_default(), NodeLoad::File)
        }
    }
}

/// A node's vertices: its bytes fetched (a range asked again after a 429, as the workers do), then decoded by a
/// decoding thread
#[cfg(not(target_arch = "wasm32"))]
async fn load_here(
    url: &str,
    load: NodeLoad,
    grid: isard_layers::lidar::frame::PositionGrid,
    abort: &crate::host::Abort,
) -> Result<Vec<u8>, String> {
    use crate::host::native::{BUSY_ATTEMPTS, fetch_bytes, fetch_range, off_thread};

    let ranged = |(start, length): (u64, u64)| fetch_range(url, start, length, (abort, BUSY_ATTEMPTS));
    let decoded = match load {
        NodeLoad::Copc {
            range,
            laz,
            layout,
            count,
        } => {
            let chunk = ranged(range).await?;

            off_thread(move || isard_layers::lidar::points::copc_vertices(&chunk, &laz, &layout, &grid, count)).await
        }
        NodeLoad::Potree { range, layout, count } => {
            let bytes = if range.1 > 0 {
                ranged(range).await?
            } else {
                fetch_bytes(url, false, abort).await?
            };

            off_thread(move || isard_layers::lidar::points::potree_vertices(&bytes, &layout, &grid, count)).await
        }
        NodeLoad::File => {
            let file = fetch_bytes(url, false, abort).await?;

            off_thread(move || isard_layers::lidar::points::laz_file_vertices(&file, &grid)).await
        }
    };

    decoded.ok_or_else(|| "no decoding thread".to_owned())?
}

/// The decoding workers' method for a node's points (`node_load`) and its arguments
#[cfg(target_arch = "wasm32")]
fn load_call(url: &str, load: &NodeLoad, id: u32, grid: JsValue, priority: JsValue) -> (&'static str, Vec<JsValue>) {
    let start = |id: u32, (offset, size): (u64, u64)| {
        vec![
            JsValue::from(id),
            JsValue::from_str(url),
            JsValue::from(offset as f64),
            JsValue::from(size as f64),
        ]
    };

    match load {
        NodeLoad::Copc {
            range,
            laz,
            layout,
            count,
        } => {
            let mut values = start(id, *range);

            values.extend([
                js_sys::Uint8Array::from(&laz[..]).into(),
                js_sys::Float64Array::from(&layout.numbers()[..]).into(),
                grid,
                JsValue::from(*count),
                priority,
            ]);

            ("loadPoints", values)
        }
        NodeLoad::Potree { range, layout, count } => {
            let mut values = start(id, *range);

            values.extend([
                js_sys::Float64Array::from(&layout.numbers()[..]).into(),
                grid,
                JsValue::from(*count),
                priority,
            ]);

            ("loadPotree", values)
        }
        NodeLoad::File => (
            "loadPointsFile",
            vec![JsValue::from(id), JsValue::from_str(url), grid, priority],
        ),
    }
}
