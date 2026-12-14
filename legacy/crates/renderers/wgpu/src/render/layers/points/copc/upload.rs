//! What arrives for a point cloud (the files of a cell or of the VPC, the files' heads, hierarchy pages, nodes'
//! vertices from the workers) taken in each frame and given to the tree, and the vertices put on the GPU a few at a
//! time, where their request anchored them

use super::{Anchor, Arrival, NodePoints, PointCloudLayer, Vertices};
use crate::layer::Frame;
use isard_engine::loading::Resident as _;
use isard_graphic_engine::renderer::meshes::UploadedPoints;
use isard_layers::lidar::style::intensity_range;
use isard_rhi::memory::{BufferUse, Gpu as _};
#[cfg(target_arch = "wasm32")]
use wasm_bindgen::JsCast;

impl PointCloudLayer {
    /// Takes in what arrived for the current requests (the files of a cell read into its children, heads, pages, nodes'
    /// points queued), then uploads the nodes queued within the frame's budget (at least one)
    pub(super) fn receive(&mut self, frame: &Frame) {
        let now = crate::host::now();
        let arrivals: Vec<_> = self.inbox.borrow_mut().drain(..).collect();

        for (node, id, arrival) in arrivals {
            // Only the answer to the current request of a node counts (not one that was stopped, then asked again)
            if self.requests.get(&node).is_none_or(|request| request.id != id) {
                continue;
            }
            self.requests.remove(&node);

            let key = self.streaming.tree().key(node);

            match arrival {
                Arrival::Files(files) => self.receive_files((node, key), files, now),
                Arrival::Head(bytes) => self.receive_head((node, key), bytes, now),
                Arrival::Page(bytes) => self.receive_page((node, key), bytes, now),
                Arrival::Points(Ok(vertices), anchor) => self.queue.push_back((node, vertices, anchor)),
                Arrival::Points(Err(e), _) => self.answer_failed(node, &e, now),
            }
        }
        self.upload_queued(frame, now);
    }

    /// The files of a cell, or of the VPC, arrived for node `node` (`key` in the tree): read into its children (a
    /// footprint each)
    fn receive_files(
        &mut self,
        (node, key): (u32, u64),
        files: Result<Vec<isard_layers::lidar::files::PointCloudFile>, String>,
        now: f64,
    ) {
        let Some(source) = &mut self.source else {
            return;
        };

        match files {
            Ok(files) => {
                let children = source.read_files(key, files);

                self.streaming.children_loaded(node, &*source, &children);
            }
            Err(e) => {
                crate::host::warn(&format!("isard: a point cloud's files: {e}"));
                self.answer_failed(node, &e, now);
            }
        }
    }

    /// A request of node `node` failed: refused (`setAllowedOrigins`), never asked again; else asked again after a pause
    fn answer_failed(&mut self, node: u32, error: &str, now: f64) {
        #[cfg(target_arch = "wasm32")]
        if crate::host::web::is_refused(error) {
            self.streaming.missing(node);

            return;
        }

        self.retry(node, error, now);
    }

    /// A request of node `node` failed on the network: asked again after a pause, the requests slowed down when the
    /// server asked for fewer (429, 503)
    pub(super) fn retry(&mut self, node: u32, error: &str, now: f64) {
        if crate::host::is_throttled(error) {
            self.streaming.throttled(node, now);
        } else {
            self.streaming.failed(node, now);
        }
    }

    /// Uploads the queued nodes in arrival order for the frame's budget at most (at least one): those no longer waited
    /// for (stopped meanwhile) are dropped
    fn upload_queued(&mut self, frame: &Frame, now: f64) {
        let mut uploaded = 0;

        while uploaded == 0 || crate::host::now() < frame.uploads_until {
            let Some((node, vertices, anchor)) = self.queue.pop_front() else {
                break;
            };

            uploaded += 1;
            if self.streaming.awaits(node) {
                self.upload_node(frame, node, (vertices, anchor), now);
            }
        }
    }

    /// Puts a node's vertices (a `Uint8Array` from the workers; natively, the decoding threads') on the GPU, where its
    /// request anchored it: the content of its node. Vertices that cannot be read are asked again after a pause
    fn upload_node(&mut self, frame: &Frame, node: u32, (vertices, (anchor, up, base)): (Vertices, Anchor), now: f64) {
        #[cfg(target_arch = "wasm32")]
        let vertices = vertices.dyn_into::<js_sys::Uint8Array>().ok().map(|a| a.to_vec());
        #[cfg(not(target_arch = "wasm32"))]
        let vertices = Some(vertices);

        if self.auto_intensity.is_none()
            && let Some(vertices) = &vertices
        {
            self.auto_intensity = intensity_range(vertices);
        }

        let Some(vertices) = vertices else {
            self.streaming.failed(node, now);

            return;
        };
        let count = (vertices.len() / isard_graphic_engine::renderer::meshes::vertices::points::STRIDE) as u32;

        if count == 0 {
            crate::host::warn("Point cloud upload: a node without points");
            self.streaming.failed(node, now);

            return;
        }

        // Instances, which a point picked is copied out of (`pointCloudPoint`)
        let buffer = frame.shared.memory.buffer(BufferUse::Instances, &vertices);
        let points = NodePoints {
            points: UploadedPoints { buffer, count },
            anchor,
            up,
            base,
            used: frame.number,
        };
        let bytes = points.bytes();

        // No longer waited for: freed with the frame's
        if let Err(points) = self.streaming.loaded(node, points, bytes) {
            self.released.push(points);
        }
    }
}
