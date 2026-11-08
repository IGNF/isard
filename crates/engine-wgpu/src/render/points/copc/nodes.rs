//! The nodes' requests: their chunks sent to the decoding workers with the grid that positions their points (made
//! here from the page's CRS), the nearest first, held to the server's rate by a token bucket; aborted when they leave
//! the selection

use super::source::{Format, fail};
use super::{Arrival, PointCloudLayer};
use crate::js;
use crate::layer::Frame;
use crate::render::tiles3d::fetch::{abort_in_worker, js_get};
use crate::render::tiles3d::next_request;
use crate::render::tiles3d::state::{COOLDOWN_MS, Loading, State};
use pointcloud::copc::Content;
use pointcloud::stream::node_grid;
use pointcloud::traversal::NodeId;
use wasm_bindgen::JsCast;
use wasm_bindgen::prelude::*;
use wasm_bindgen_futures::JsFuture;

/// Requests of a frame fetched with a high priority
const URGENT_REQUESTS: usize = 4;

impl PointCloudLayer {
    /// Stops a node's request in the decoding workers
    pub(super) fn abort(&self, loading: &Loading) {
        if let Some(loader) = &self.loader {
            abort_in_worker(loader, loading.id);
        }
    }

    /// Asks the workers for a node's points: its chunk, how to decompress it, and the grid that positions them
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
        // A COPC chunk by its range and LAZ VLR; an EPT node's whole file
        let (method, values) = match &cloud.format {
            Format::Copc { laz } => (
                "loadPoints",
                vec![
                    JsValue::from(id),
                    JsValue::from_str(&source.url),
                    JsValue::from(offset as f64),
                    JsValue::from(size),
                    js_sys::Uint8Array::from(&laz[..]).into(),
                    js_sys::Float64Array::from(&cloud.layout.numbers()[..]).into(),
                    grid,
                    JsValue::from(count),
                    priority,
                ],
            ),
            Format::Potree { base, layout } => (
                "loadPotree",
                vec![
                    JsValue::from(id),
                    JsValue::from_str(&format!("{base}octree.bin")),
                    JsValue::from(offset as f64),
                    JsValue::from(size),
                    js_sys::Float64Array::from(&layout.numbers()[..]).into(),
                    grid,
                    JsValue::from(count),
                    priority,
                ],
            ),
            Format::Ept { .. } => (
                "loadPointsFile",
                vec![
                    JsValue::from(id),
                    JsValue::from_str(&cloud.ept_url("ept-data", node, "laz").unwrap_or_default()),
                    grid,
                    priority,
                ],
            ),
        };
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

        wasm_bindgen_futures::spawn_local(async move {
            js::sleep(ms).await;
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
