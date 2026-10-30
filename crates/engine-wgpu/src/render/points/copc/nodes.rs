//! The nodes' requests: their chunks sent to the decoding workers with the grid that positions their points (made
//! here from the page's CRS), the nearest first, held to the server's rate by a token bucket; aborted when they leave
//! the selection

use super::{Arrival, PointCloudLayer};
use crate::js;
use crate::layer::Frame;
use crate::render::tiles3d::fetch::js_get;
use crate::render::tiles3d::next_request;
use crate::render::tiles3d::state::{COOLDOWN_MS, Loading, State};
use pointcloud::copc::Content;
use pointcloud::stream::node_grid;
use wasm_bindgen::JsCast;
use wasm_bindgen::prelude::*;
use wasm_bindgen_futures::JsFuture;

/// Requests of a frame fetched with a high priority
const URGENT_REQUESTS: usize = 4;

impl PointCloudLayer {
    pub(super) fn abort(&self, loading: &Loading) {
        if let Some(loader) = &self.loader
            && let Ok(abort) = js_get(loader, "abort").dyn_into::<js_sys::Function>()
        {
            let _ = abort.call1(loader, &JsValue::from(loading.id));
        }
    }

    /// Asks the workers for a node's points: its chunk, how to decompress it, and the grid that positions them
    fn request(&mut self, node: usize, urgent: bool) -> Result<(), String> {
        let (Some(cloud), Some(loader)) = (&self.cloud, &self.loader) else {
            return Ok(());
        };
        let Content::Points { offset, size, count } = cloud.hierarchy.nodes[node].content else {
            return Ok(());
        };
        let (grid, anchor, up, base) = node_grid(&cloud.hierarchy, node, &cloud.crs.units, |xy| cloud.crs.inverse(xy))?;
        let load: js_sys::Function = js_get(loader, "loadPoints")
            .dyn_into()
            .map_err(|_| "the decoding workers do not decode point clouds")?;
        let id = next_request();
        let args = js_sys::Array::new();

        for value in [
            JsValue::from(id),
            JsValue::from_str(&self.url),
            JsValue::from(offset as f64),
            JsValue::from(size),
            js_sys::Uint8Array::from(&cloud.copc.laz[..]).into(),
            js_sys::Float64Array::from(&cloud.layout.numbers()[..]).into(),
            js_sys::Float64Array::from(&grid.numbers()[..]).into(),
            JsValue::from(count),
            JsValue::from_str(if urgent { "high" } else { "low" }),
        ] {
            args.push(&value);
        }

        let promise: js_sys::Promise = load
            .apply(loader, &args)
            .map_err(|e| format!("{e:?}"))?
            .dyn_into()
            .map_err(|_| "loadPoints gave no promise")?;

        self.anchors.insert(node, (anchor, up, base));
        self.states
            .replace(node, State::Loading(Loading { id, controller: None }));

        let (inbox, redraw) = (self.inbox.clone(), self.redraw.clone());

        wasm_bindgen_futures::spawn_local(async move {
            let result = JsFuture::from(promise).await.map_err(|e| format!("{e:?}"));

            inbox.borrow_mut().push(Arrival::Points(node, id, result));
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

    /// Requests the nodes selected, the nearest first and as many as the frame allows within the GPU `budget`
    /// (bytes); whether some were held back by the rate
    pub(super) fn request_nodes(&mut self, frame: &Frame, rate: f64, budget: usize, now: f64) -> bool {
        let mut requests = Vec::new();
        let max_requests = (frame.loading.mesh_requests / 2).max(2);

        self.states
            .plan_requests(&self.selection.request, &[], max_requests, budget, &mut requests);
        for (rank, &node) in requests.iter().enumerate() {
            if !self.bucket.take(rate, now) {
                return true;
            }

            if let Err(e) = self.request(node, rank < URGENT_REQUESTS) {
                self.fail(&e);
                self.states.replace(node, State::Failed(now + COOLDOWN_MS));
            }
        }

        false
    }
}
