//! The nodes of a frame: those selected for the view among the files open (`pointcloud::traversal`), the requests of
//! the others aborted, those drawn marked (the map unloads the least recently drawn past its budget), the counters of
//! the frame

use super::{PointCloudLayer, PointCloudStats};
use crate::layer::Frame;
use crate::render::layers::tiles3d::state::State;
use isard_core::view::camera::View;
use pointcloud::copc::Hierarchy;
use pointcloud::traversal::{NodeId, Readiness, select};

/// How long a node drawn stays drawn once out of the selection (ms): a node at the edge of the budget or of the view
/// that leaves it for a frame or two as the camera moves does not blink
const HOLD_MS: f64 = 500.0;

/// The nodes of each file among `ids`, by slot
fn by_slot(ids: impl Iterator<Item = NodeId>, slots: usize) -> Vec<Vec<usize>> {
    let mut out = vec![Vec::new(); slots];

    for (slot, node) in ids {
        out[slot].push(node);
    }

    out
}

impl PointCloudLayer {
    /// Selects the nodes to draw and to load for `view` among the files open (`pointcloud::traversal::select`), and
    /// aborts the requests of the nodes no longer in view; the nodes drawn lately drawn still (`HOLD_MS`). Whether some
    /// are drawn so (a frame to come takes them away)
    pub(super) fn select_nodes(&mut self, view: &View, now: f64) -> bool {
        let sources = &self.sources;
        let trees: Vec<(usize, &Hierarchy)> = sources
            .iter()
            .enumerate()
            .filter_map(|(slot, s)| s.as_ref()?.cloud.as_ref().map(|c| (slot, &c.hierarchy)))
            .collect();
        let ready = |(slot, node): NodeId| match sources[slot].as_ref().and_then(|s| s.states.get(node)) {
            Some(State::Ready(_)) => Readiness::Ready,
            Some(State::Failed(until)) if now < *until => Readiness::Unavailable,
            _ => Readiness::Pending,
        };
        let mut selection = std::mem::take(&mut self.selection);

        select(
            &trees,
            view,
            self.style.max_error,
            self.style.budget,
            &ready,
            &mut selection,
        );

        let holding = self.held.apply(&mut selection.draw, now, HOLD_MS, &ready);

        let visible = by_slot(selection.visible.iter().copied(), self.sources.len());
        let mut stale = Vec::new();

        for (slot, source) in self.sources.iter_mut().enumerate() {
            if let Some(source) = source {
                source.states.take_stale(&visible[slot], now, &mut stale);
            }
        }
        for loading in &stale {
            self.abort(loading);
        }
        self.selection = selection;

        holding
    }

    /// Marks the nodes drawn this frame: the last the map unloads past its budget (`Engine::keep_to_budget`)
    pub(super) fn touch_drawn(&mut self, frame: &Frame) {
        let drawn = by_slot(self.selection.draw.iter().map(|&(id, _)| id), self.sources.len());

        for (slot, source) in self.sources.iter_mut().enumerate() {
            if let Some(source) = source {
                source.states.touch(&drawn[slot], frame.number);
            }
        }
    }

    /// The counters of this frame (`stats`); the requests in flight
    pub(super) fn update_stats(&mut self) -> usize {
        let (in_flight, loaded, gpu_bytes) = self
            .open_sources()
            .map(|(_, s)| s.states.counts())
            .fold((0, 0, 0), |(a, b, c), (x, y, z)| (a + x, b + y, c + z));

        self.stats = PointCloudStats {
            points: self
                .selection
                .draw
                .iter()
                .filter_map(|&((slot, node), _)| match self.source(slot)?.states.get(node) {
                    Some(State::Ready(n)) => Some(u64::from(n.points.count)),
                    _ => None,
                })
                .sum(),
            nodes: self.selection.draw.len(),
            loaded,
            in_flight,
            gpu_bytes,
            known: self
                .open_sources()
                .filter_map(|(_, s)| s.cloud.as_ref())
                .map(|c| c.hierarchy.nodes.len())
                .sum(),
            files: self.open_sources().filter(|(_, s)| s.cloud.is_some()).count(),
        };

        in_flight
    }
}
