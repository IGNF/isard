//! What arrives for a point cloud (the head, hierarchy pages, nodes' vertices from the workers) taken in each frame,
//! and the vertices put on the GPU a few at a time, where their request anchored them

use super::{Arrival, NodePoints, PointCloudLayer};
use crate::js;
use crate::render::points::GpuPoints;
use crate::render::tiles3d::state::{COOLDOWN_MS, State};
use pointcloud::stream::intensity_range;
use wasm_bindgen::JsCast;
use wasm_bindgen::prelude::*;

impl PointCloudLayer {
    /// Takes in what arrived (the head, hierarchy pages, nodes' points), then uploads the nodes queued within
    /// `budget_ms` (at least one)
    pub(super) fn receive(
        &mut self,
        gl: &glow::Context,
        raw: &web_sys::WebGl2RenderingContext,
        frame: u64,
        budget_ms: f64,
    ) {
        let now = js_sys::Date::now();
        let arrivals: Vec<_> = self.inbox.borrow_mut().drain(..).collect();

        for arrival in arrivals {
            match arrival {
                Arrival::Head(bytes) => self.receive_head(bytes),
                Arrival::Page(node, bytes) => self.receive_page(node, bytes, now),
                Arrival::Points(node, id, result) if self.states.is_current(node, id) => match result {
                    Ok(vertices) => self.queue.push_back((node, vertices)),
                    Err(_) => {
                        self.states.replace(node, State::Failed(now + COOLDOWN_MS));
                    }
                },
                Arrival::Points(..) => {}
            }
        }
        self.upload_queued(gl, raw, frame, budget_ms, now);
    }

    /// Uploads the queued nodes in arrival order for `budget_ms` at most (at least one): those no longer loading are
    /// dropped
    fn upload_queued(
        &mut self,
        gl: &glow::Context,
        raw: &web_sys::WebGl2RenderingContext,
        frame: u64,
        budget_ms: f64,
        now: f64,
    ) {
        let start = js::now();
        let mut uploaded = 0;

        while uploaded == 0 || js::now() - start < budget_ms {
            let Some((node, vertices)) = self.queue.pop_front() else {
                break;
            };

            uploaded += 1;
            if matches!(self.states.get(node), Some(State::Loading(_))) {
                self.upload_node(gl, raw, node, vertices, frame, now);
            }
        }
    }

    /// Puts a node's vertices (a `Uint8Array` from the workers) on the GPU, where `request` anchored it; a failure
    /// waits for the cooldown (`now`, ms)
    fn upload_node(
        &mut self,
        gl: &glow::Context,
        raw: &web_sys::WebGl2RenderingContext,
        node: usize,
        vertices: JsValue,
        frame: u64,
        now: f64,
    ) {
        let Ok(array) = vertices.dyn_into::<js_sys::Uint8Array>() else {
            self.states.replace(node, State::Failed(now + COOLDOWN_MS));

            return;
        };

        if self.auto_intensity.is_none() {
            self.auto_intensity = intensity_range(&array.to_vec());
        }

        let Some(&(anchor, up, base)) = self.anchors.get(&node) else {
            return;
        };

        match GpuPoints::upload_js(gl, raw, &array) {
            Ok(points) => {
                self.states.replace(
                    node,
                    State::Ready(NodePoints {
                        points,
                        anchor,
                        up,
                        base,
                        used: frame,
                    }),
                );
            }
            Err(e) => {
                js::warn(&format!("Point cloud upload: {e:?}"));
                self.states.replace(node, State::Failed(now + COOLDOWN_MS));
            }
        }
    }
}
