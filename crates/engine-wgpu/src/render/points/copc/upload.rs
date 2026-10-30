//! What arrives for a point cloud (the head, hierarchy pages, nodes' vertices from the workers) taken in each frame,
//! and the vertices put on the GPU a few at a time, where their request anchored them

use super::{Arrival, NodePoints, PointCloudLayer};
use crate::js;
use crate::layer::Frame;
use crate::render::tiles3d::gpu::GpuPoints;
use crate::render::tiles3d::state::{COOLDOWN_MS, State};
use pointcloud::stream::intensity_range;
use wasm_bindgen::JsCast;
use wasm_bindgen::prelude::*;
use wgpu::util::DeviceExt;

impl PointCloudLayer {
    /// Takes in what arrived (the head, hierarchy pages, nodes' points), then uploads the nodes queued within the
    /// frame's budget (at least one)
    pub(super) fn receive(&mut self, frame: &Frame) {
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
        self.upload_queued(frame, now);
    }

    /// Uploads the queued nodes in arrival order for the frame's budget at most (at least one): those no longer
    /// loading are dropped
    fn upload_queued(&mut self, frame: &Frame, now: f64) {
        let start = js::now();
        let mut uploaded = 0;

        while uploaded == 0 || js::now() - start < frame.loading.upload_budget_ms {
            let Some((node, vertices)) = self.queue.pop_front() else {
                break;
            };

            uploaded += 1;
            if matches!(self.states.get(node), Some(State::Loading(_))) {
                self.upload_node(frame, node, vertices, now);
            }
        }
    }

    /// Puts a node's vertices (a `Uint8Array` from the workers) on the GPU, where `request` anchored it; a failure
    /// waits for the cooldown (`now`, ms)
    fn upload_node(&mut self, frame: &Frame, node: usize, vertices: JsValue, now: f64) {
        let Ok(array) = vertices.dyn_into::<js_sys::Uint8Array>() else {
            self.states.replace(node, State::Failed(now + COOLDOWN_MS));

            return;
        };
        let vertices = array.to_vec();

        if self.auto_intensity.is_none() {
            self.auto_intensity = intensity_range(&vertices);
        }

        let Some(&(anchor, up, base)) = self.anchors.get(&node) else {
            return;
        };
        let count = (vertices.len() / pointcloud::points::STRIDE) as u32;

        if count == 0 {
            js::warn("Point cloud upload: a node without points");
            self.states.replace(node, State::Failed(now + COOLDOWN_MS));

            return;
        }

        let buffer = frame.device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("point cloud"),
            contents: &vertices,
            // A point picked is copied out (`pointCloudPoint`)
            usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_SRC,
        });

        self.states.replace(
            node,
            State::Ready(NodePoints {
                points: GpuPoints { buffer, count },
                anchor,
                up,
                base,
                used: frame.number,
            }),
        );
    }
}
