//! What arrives for a point cloud (the files' heads, hierarchy pages, nodes' vertices from the workers) taken in each
//! frame, and the vertices put on the GPU a few at a time, where their request anchored them

use super::{Arrival, NodePoints, PointCloudLayer};
use crate::layer::Frame;
use isard_engine::loading::{COOLDOWN_MS, State};
use isard_graphic_engine::renderer::meshes::UploadedPoints;
use isard_layers::lidar::style::intensity_range;
use isard_rhi::memory::{BufferUse, Gpu as _};
use lidar::traversal::NodeId;
#[cfg(target_arch = "wasm32")]
use wasm_bindgen::JsCast;

impl PointCloudLayer {
    /// Takes in what arrived (heads, hierarchy pages, nodes' points) for the files still open, then uploads the nodes
    /// queued within the frame's budget (at least one)
    pub(super) fn receive(&mut self, frame: &Frame) {
        let now = crate::host::now();
        let arrivals: Vec<_> = self.inbox.borrow_mut().drain(..).collect();
        let current = |layer: &Self, slot: usize, number: u32| layer.source(slot).is_some_and(|s| s.number == number);

        for arrival in arrivals {
            match arrival {
                Arrival::Head(slot, number, bytes) if current(self, slot, number) => {
                    self.receive_head(slot, bytes, now);
                }
                Arrival::Page(slot, number, node, bytes) if current(self, slot, number) => {
                    self.receive_page(slot, node, bytes, now);
                }
                Arrival::Points((slot, node), id, result) => {
                    let Some(source) = self.source_mut(slot).filter(|s| s.states.is_current(node, id)) else {
                        continue;
                    };

                    match result {
                        Ok(vertices) => self.queue.push_back(((slot, node), vertices)),
                        // Refused (`setAllowedOrigins`): never asked again
                        #[cfg(target_arch = "wasm32")]
                        Err(e) if crate::host::web::is_refused(&e) => {
                            source.states.replace(node, State::Empty);
                        }
                        Err(_) => {
                            source.states.replace(node, State::Failed(now + COOLDOWN_MS));
                        }
                    }
                }
                Arrival::Head(..) | Arrival::Page(..) => {}
            }
        }
        self.upload_queued(frame, now);
    }

    /// Uploads the queued nodes in arrival order for the frame's budget at most (at least one): those no longer
    /// loading are dropped
    fn upload_queued(&mut self, frame: &Frame, now: f64) {
        let mut uploaded = 0;

        while uploaded == 0 || crate::host::now() < frame.uploads_until {
            let Some(((slot, node), vertices)) = self.queue.pop_front() else {
                break;
            };

            uploaded += 1;
            if matches!(
                self.source(slot).and_then(|s| s.states.get(node)),
                Some(State::Loading(_))
            ) {
                self.upload_node(frame, (slot, node), vertices, now);
            }
        }
    }

    /// Puts a node's vertices (a `Uint8Array` from the workers; natively, the decoding threads') on the GPU, where
    /// `request` anchored it; a failure waits for the cooldown (`now`, ms)
    fn upload_node(&mut self, frame: &Frame, (slot, node): NodeId, vertices: super::Vertices, now: f64) {
        #[cfg(target_arch = "wasm32")]
        let vertices = vertices.dyn_into::<js_sys::Uint8Array>().ok().map(|a| a.to_vec());
        #[cfg(not(target_arch = "wasm32"))]
        let vertices = Some(vertices);

        if self.auto_intensity.is_none()
            && let Some(vertices) = &vertices
        {
            self.auto_intensity = intensity_range(vertices);
        }

        let Some(source) = self.source_mut(slot) else {
            return;
        };
        let Some(vertices) = vertices else {
            source.states.replace(node, State::Failed(now + COOLDOWN_MS));

            return;
        };
        let Some(&(anchor, up, base)) = source.anchors.get(&node) else {
            return;
        };
        let count = (vertices.len() / isard_graphic_engine::renderer::meshes::vertices::points::STRIDE) as u32;

        if count == 0 {
            crate::host::warn("Point cloud upload: a node without points");
            source.states.replace(node, State::Failed(now + COOLDOWN_MS));

            return;
        }

        // Instances, which a point picked is copied out of (`pointCloudPoint`)
        let buffer = frame.shared.memory.buffer(BufferUse::Instances, &vertices);

        source.states.replace(
            node,
            State::Ready(NodePoints {
                points: UploadedPoints { buffer, count },
                anchor,
                up,
                base,
                used: frame.number,
            }),
        );
    }
}
