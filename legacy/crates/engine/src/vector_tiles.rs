//! The tiles of a map's vector tile layers, streamed (`isard_graphic_engine::streaming`) over the tree of their source
//! (`isard_layers::vector_tiles::source`): at each frame, the tiles the view wants, those drawn while others load (the
//! scene's layer draws those and keeps the others on the GPU, `parked`), the tiles to download, to cancel and to let
//! go. After the frame the engine hands that work to the layer's `Tasks` (`isard_system::ports::tasks`: the page's
//! workers, native threads; `dispatch_vector_tile_tasks`), the layer's style broadcast to them once
//! (`set_vector_tile_layer`) and each task naming its tile and the style's version (`vector_tiles::task`). A change of
//! the style (`set_vector_property`) is broadcast as a new version, its tiles restyled by tasks of their styles alone
//! or cut again, as `isard_layers::vector_tiles::layer` says; each tile
//! comes back as its task ends (`take_vector_tile_results` natively, the page's call on the web:
//! `vector_tile_arrived`), uploaded by the next frames within their budget (`install_vector_tiles`), or failed
//! (`vector_tile_failed`) and asked for again after a pause.
//!
//! This wiring (`VectorTileTasks`, `dispatch_vector_tile_tasks`, `take_vector_tile_results`, the `restyle_*` functions,
//! `install_vector_tiles`) moves to the renderer's frame steps and to `streaming` with step 7 of slice 5 part 4, and to
//! `isard-map` with slice 8 (`docs/contribute/target.md`).
//!
//! The camera's measure of a tile is still the former selection's (`isard_core::view::tiles::TileMeasure`), until the
//! camera is ported (`isard-map::camera`).

use crate::api::{ArrivedTile, Installed};
use crate::layer::LayerState;
use crate::map::Map;
use glam::DMat4;
use isard_core::view::camera::{ReliefTops, View};
use isard_core::view::tiles::{GLOBE_MIN_Z, TileId, TileMeasure};
use isard_graphic_engine::spatial::{HAS_CONTENT, SpatialTree};
use isard_graphic_engine::streaming::{self, Measure, Streaming, Work};
use isard_layers::maplibre_style::json::Json;
use isard_layers::vector_tiles::layer::{Group, Restyle, VectorTileLayer};
use isard_layers::vector_tiles::packed::Packed;
use isard_layers::vector_tiles::source::{REFINE_PIXELS, VectorTileSource, key_tile, tile_key};
use isard_layers::vector_tiles::task::VectorTileTask;
use isard_rhi::memory::Gpu;
use isard_scene::cartography::vectors::VectorLayer;
use isard_system::{Priority, Task, Tasks};
use std::collections::HashMap;

/// Memory of the vector tiles kept on the GPU out of view per layer (bytes): a pan back or a zoom out and in again
/// shows them without a download. The former limit was 256 tiles (`PARKED_TILES`); the mesh of a Liberty tile of
/// Paris (`tests/fixtures/vector-tile-geometry.json`) is 13.6 MB at level 14, 3.9 MB at 15, 0.9 MB at 16, 0.1 MB at
/// 17 and under 0.13 MB at 18: 256 MB keeps some 256 tiles of a city's levels 16 to 18, where `vector-3d` draws
pub const KEPT_BYTES: usize = 256 << 20;

/// How a view sees the tiles of a vector source: the former selection's measure, a tile refined once it covers more
/// than `REFINE_PIXELS` (its geometric error past one CSS pixel), the globe's first levels always split
pub struct TileView<'a>(pub TileMeasure<'a>);

impl streaming::View for TileView<'_> {
    fn measure<C>(&self, tree: &SpatialTree<C>, node: u32) -> Option<Measure> {
        let (z, x, y) = key_tile(tree.key(node));
        let seen = self.0.measure(TileId::new(z, x, y))?;
        let error = if self.0.on_globe() && z < GLOBE_MIN_Z {
            f64::INFINITY
        } else {
            seen.size / REFINE_PIXELS
        };

        Some(Measure {
            error,
            priority: seen.priority,
        })
    }
}

/// A vector tile layer's streaming: its source, how far its tiles reach, the tree and what is left to do
pub struct VectorTileStream {
    source: VectorTileSource,
    /// How far toward the horizon its tiles go, in the screen center's distances (the map's quality)
    reach: f64,
    /// The tree, its contents still the scene layer's tiles (`VectorLayer::tiles`, `parked`) until step 7.1 of slice
    /// 5 part 4 moves them into it
    streaming: Streaming<()>,
    /// The view and the relief's tops the last traversal saw: the next one runs only if either changed
    seen: Option<(DMat4, ReliefTops)>,
    /// The work not taken by the host yet
    work: Work<()>,
    /// The tiles the scene's layer kept out of view after the last update: fewer at the next one, the map's memory
    /// budget let some go
    parked: usize,
}

impl VectorTileStream {
    /// The streaming of `source`'s tiles, `reach` center distances deep
    #[must_use]
    pub fn new(source: VectorTileSource, reach: f64) -> Self {
        Self {
            source,
            reach,
            streaming: Streaming::new(glam::DVec3::ZERO, 1.0, KEPT_BYTES),
            seen: None,
            work: Work::default(),
            parked: 0,
        }
    }

    /// The streaming itself: its tree, the tiles wanted and drawn
    #[must_use]
    pub fn streaming(&self) -> &Streaming<()> {
        &self.streaming
    }

    /// Brings its tiles to `view` at `now` (ms) in `frame`, while the camera `moving` or not, its scene layer drawing
    /// the tiles chosen; the time of the next update needed though nothing changes
    fn update(
        &mut self,
        layer: &mut VectorLayer,
        (view, tops): (&View, &ReliefTops),
        (frame, moving, now): (u64, bool, f64),
    ) -> Option<f64> {
        // The tiles the map's memory budget unloaded from the GPU by itself: the host lets go of them too
        if layer.parked.len() < self.parked {
            for node in self.held_but_gone(layer) {
                self.streaming.unload(node);
            }
        }

        let changed = self
            .seen
            .as_ref()
            .is_none_or(|(matrix, seen)| *matrix != view.view_proj || !seen.is_same(tops));

        if changed {
            self.seen = Some((view.view_proj, tops.clone()));
        }

        let measure = TileView(TileMeasure::new(view, tops, self.reach));
        let wake = self.streaming.update(&self.source, &measure, (changed, moving), now);
        let work = self.streaming.take_work();

        for &node in &work.unload {
            layer.remove(node, false, 0);
        }
        self.show_drawn(layer, frame);
        self.parked = layer.parked.len();
        self.work.load.extend(work.load);
        self.work.cancel.extend(work.cancel);
        self.work.unload.extend(work.unload);

        wake
    }

    /// The tiles the scene's layer draws are those the streaming draws, the others kept on the GPU (`parked`)
    fn show_drawn(&self, layer: &mut VectorLayer, frame: u64) {
        let mut drawn = self.streaming.drawn().to_vec();

        drawn.sort_unstable();

        let hidden: Vec<u32> = layer
            .tiles
            .iter()
            .map(|(key, _, _)| key)
            .filter(|key| drawn.binary_search(key).is_err())
            .collect();

        for key in hidden {
            layer.remove(key, true, frame);
        }
        for node in drawn {
            layer.restore(node);
        }
    }

    /// The tiles held for the streaming that the scene's layer no longer has (the map's memory budget unloaded them)
    fn held_but_gone(&self, layer: &VectorLayer) -> Vec<u32> {
        (0..self.streaming.tree().len() as u32)
            .filter(|&node| {
                self.streaming.holds(node)
                    && self.streaming.tree().has(node, HAS_CONTENT)
                    && !layer.tiles.contains(node)
                    && !layer.parked.contains_key(&node)
            })
            .collect()
    }
}

/// Where a vector tile layer's tiles are prepared, the style they are prepared under, and the tiles to prepare again
#[derive(Default)]
pub struct VectorTileTasks {
    /// The page's workers or native threads (None: not given yet)
    host: Option<Box<dyn Tasks>>,
    /// Its style as the application set it and changed it (None: not known yet, no task started)
    layer: Option<VectorTileLayer>,
    /// The version of the style broadcast last (0: none yet) and its bytes, broadcast again to a host that replaces
    /// this one
    style: (u32, Box<[u8]>),
    /// The version of the style each tile in flight was asked under: one cut under an older one is restyled once there
    asked_under: HashMap<u32, u32>,
    /// The tiles whose features' styles are evaluated again at the next dispatch, their geometry kept
    restyle: Vec<u32>,
}

impl VectorTileTasks {
    /// The style as it is now broadcast to the host under a new version, the tiles asked from now on naming it
    fn broadcast(&mut self) {
        let Some(layer) = &self.layer else {
            return;
        };
        let bytes: Box<[u8]> = layer.task_style().into_bytes().into();
        let version = self.style.0 + 1;

        if let Some(host) = &mut self.host {
            host.broadcast(version, &bytes);
        }
        self.style = (version, bytes);
    }
}

impl<L: LayerState + ?Sized, C> Map<L, C> {
    /// Where the tiles of vector tile layer `id` are prepared from now on (the page's workers, native threads), the
    /// style set before broadcast to them
    pub fn set_vector_tile_tasks(&mut self, id: u32, mut host: Box<dyn Tasks>) {
        let tasks = self.vector_tasks.entry(id).or_default();

        if tasks.style.0 > 0 {
            host.broadcast(tasks.style.0, &tasks.style.1);
        }
        tasks.host = Some(host);
    }

    /// The style of vector tile layer `id` (`isard_layers::vector_tiles::layer`): the rules its style layers are drawn
    /// by, broadcast to its tasks, the tiles asked from now on cut under it; a style replacing another, its tiles are
    /// cut again
    ///
    /// # Errors
    ///
    /// A style layer is not drawn as vectors
    pub fn set_vector_tile_layer(&mut self, id: u32, mut layer: VectorTileLayer) -> Result<(), String> {
        let draped = self
            .layers
            .scene_layer_mut::<VectorLayer>(id)
            .is_some_and(|scene| scene.flat_draped);

        layer.set_draped(draped);
        self.set_vector_style_layers(id, layer.rules()?);

        let tasks = self.vector_tasks.entry(id).or_default();
        let replaced = tasks.layer.replace(layer).is_some();

        tasks.broadcast();
        if replaced {
            self.forget_vector_tiles(id, true);
        }

        Ok(())
    }

    /// Property `name` of `group` of style layer `layer` of vector tile layer `id` set to `value` (`null`: its
    /// default), as MapLibre's `setPaintProperty` and `setLayoutProperty`: its rules changed, then, as the change asks
    /// (`Restyle`), its tiles' styles evaluated again (those kept out of view let go: they would come back with the
    /// former style) or its tiles cut again. Nothing before its style is set
    ///
    /// # Errors
    ///
    /// The layer draws no style layer `layer`
    pub fn set_vector_property(
        &mut self,
        id: u32,
        (group, layer, name): (Group, &str, &str),
        value: Json,
    ) -> Result<(), String> {
        let Some(tasks) = self.vector_tasks.get_mut(&id) else {
            return Ok(());
        };
        let Some(style) = &mut tasks.layer else {
            return Ok(());
        };
        let restyle = style.set_property(group, layer, name, value)?;
        let rules = style.rules()?;

        if restyle != Restyle::Rules {
            tasks.broadcast();
        }
        self.set_vector_style_layers(id, rules);
        match restyle {
            Restyle::Rules => {}
            Restyle::Styles => {
                self.forget_vector_tiles(id, false);
                self.restyle_vector_tiles(id);
            }
            Restyle::Recut => self.forget_vector_tiles(id, true),
        }

        Ok(())
    }

    /// Whether vector tile layer `id`'s fills and lines are draped by a raster layer in their place over the relief:
    /// its tiles cut again, without their fills' and lines' features or with them, when that changes
    pub fn set_vector_layer_draped(&mut self, id: u32, draped: bool) {
        let Some(tasks) = self.vector_tasks.get_mut(&id) else {
            return;
        };

        if tasks.layer.as_mut().is_some_and(|layer| layer.set_draped(draped)) {
            tasks.broadcast();
            self.forget_vector_tiles(id, true);
        }
    }

    /// The features' styles of the tiles of vector tile layer `id` evaluated again at the next dispatch, their
    /// geometry kept: those drawn and those waiting for their upload (those in flight are restyled as they come)
    fn restyle_vector_tiles(&mut self, id: u32) {
        let drawn = self
            .layers
            .scene_layer_mut::<VectorLayer>(id)
            .map(|layer| layer.tiles.iter().map(|(key, _, _)| key).collect::<Vec<_>>())
            .unwrap_or_default();
        let waiting = self
            .arrived_vector_tiles
            .iter()
            .filter(|(l, ..)| *l == id)
            .map(|&(_, n, _)| n);
        let nodes: Vec<u32> = drawn.into_iter().chain(waiting).collect();

        if let Some(tasks) = self.vector_tasks.get_mut(&id) {
            tasks.restyle = nodes;
        }
    }

    /// Hands the work of the last frames to each vector tile layer's tasks: tiles to prepare (the most wanted first,
    /// each with its source tile's bytes if the layer keeps none of that tile yet), tasks cancelled, tiles let go. A
    /// layer whose style is not known yet keeps its work until it is; the tasks of the layers removed go with them
    pub fn dispatch_vector_tile_tasks(&mut self) {
        let prism = self.terrain.is_some();

        self.vector_tasks.retain(|id, _| self.vector_tiles.contains_key(id));
        for (&id, tasks) in &mut self.vector_tasks {
            let Some(stream) = self.vector_tiles.get_mut(&id) else {
                continue;
            };
            let (version, max_zoom) = (tasks.style.0, tasks.layer.as_ref().map_or(0, VectorTileLayer::max_zoom));
            let Some(host) = tasks.host.as_mut().filter(|_| version > 0) else {
                continue;
            };
            let work = std::mem::take(&mut stream.work);
            let layer = self.layers.scene_layer_mut::<VectorLayer>(id);
            let task_of = |node: u32| VectorTileTask {
                version,
                key: stream.streaming.tree().key(node),
                deepest: stream.source.deepest,
                prism,
                with_source: false,
                restyle: false,
            };
            let start = |host: &mut Box<dyn Tasks>, node: u32, task: VectorTileTask, urgent: bool| {
                let [z, x, y] = task.source_tile(max_zoom);

                host.start(Task {
                    id: node,
                    input: task.to_bytes(),
                    affinity: Some(tile_key(u8::try_from(z).unwrap_or(u8::MAX), x, y)),
                    priority: if urgent { Priority::High } else { Priority::Auto },
                });
            };

            for node in work.cancel {
                host.cancel(node);
                tasks.asked_under.remove(&node);
            }
            for node in work.unload {
                host.forget(node);
                tasks.asked_under.remove(&node);
                tasks.restyle.retain(|&n| n != node);
            }
            for load in work.load {
                let task = task_of(load.node);
                let kept = layer
                    .as_ref()
                    .is_some_and(|l| l.source_tile(task.source_tile(max_zoom)).is_some());

                tasks.asked_under.insert(load.node, version);
                start(
                    host,
                    load.node,
                    VectorTileTask {
                        with_source: !kept,
                        ..task
                    },
                    load.urgent,
                );
            }
            // A tile's restyle replaces a restyle of it still in flight (a task of the same id)
            for node in std::mem::take(&mut tasks.restyle) {
                start(
                    host,
                    node,
                    VectorTileTask {
                        restyle: true,
                        ..task_of(node)
                    },
                    false,
                );
            }
        }
    }

    /// The tiles the vector tile layers' tasks finished since the last frame (natively: on the web the page hands
    /// each over itself, `vector_tile_arrived`), waiting for their upload; those that failed asked for again after a
    /// pause
    pub fn take_vector_tile_results(&mut self, now: f64) {
        let finished: Vec<(u32, u32, isard_system::Output)> = self
            .vector_tasks
            .iter_mut()
            .flat_map(|(&id, tasks)| {
                tasks
                    .host
                    .as_mut()
                    .map(|host| host.finished())
                    .unwrap_or_default()
                    .into_iter()
                    .map(move |(node, out)| (id, node, out))
            })
            .collect();

        for (id, node, output) in finished {
            let arrived = output.and_then(|packed| self.vector_tile_arrived(id, node, packed, Vec::new()));

            if let Err(error) = arrived {
                crate::host::warn(&format!("isard: a vector tile not prepared: {error}"));
                self.vector_tile_failed(id, node, now);
            }
        }
    }

    /// Whether vector tiles are on their way: asked of their tasks, or come and not uploaded yet
    #[must_use]
    pub fn vector_tiles_loading(&self) -> bool {
        !self.arrived_vector_tiles.is_empty() || self.vector_tiles.values().any(|s| s.streaming.in_flight() > 0)
    }

    /// Streams the tiles of vector tile layer `id` from `source`, `reach` center distances deep toward the horizon;
    /// called again, its source or reach changed (a quality), its tiles kept
    pub fn set_vector_tile_loading(&mut self, id: u32, source: VectorTileSource, reach: f64) {
        let stream = self
            .vector_tiles
            .entry(id)
            .or_insert_with(|| VectorTileStream::new(source, reach));

        // Another source: another tree, whose nodes would take the former tiles for theirs
        if stream.source != source {
            stream.streaming.release_all();

            let work = stream.streaming.take_work();
            let unloads = [std::mem::take(&mut stream.work.unload), work.unload.clone()].concat();
            let cancels = [std::mem::take(&mut stream.work.cancel), work.cancel].concat();

            if let Some(layer) = self.layers.scene_layer_mut::<VectorLayer>(id) {
                for &node in &unloads {
                    layer.remove(node, false, 0);
                }
            }
            *stream = VectorTileStream::new(source, reach);
            stream.work.cancel = cancels;
            stream.work.unload = unloads;
        }
        stream.reach = reach;
        stream.seen = None;
    }

    /// Brings every vector tile layer's tiles to `view` (the frame's) at `now` (ms), the camera `moving` or not; the
    /// time of the next frame needed though nothing changes (a request waiting for its turn, a retry), None if none
    pub fn stream_vector_tiles(&mut self, view: &View, moving: bool, now: f64) -> Option<f64> {
        let mut wake: Option<f64> = None;
        let tops = self.nav.relief_tops.clone();
        let frame = self.frame;
        let mut streams = std::mem::take(&mut self.vector_tiles);

        // Those of the layers removed go with them
        streams.retain(|&id, stream| {
            let Some(layer) = self.layers.scene_layer_mut::<VectorLayer>(id) else {
                return false;
            };

            if let Some(due) = stream.update(layer, (view, &tops), (frame, moving, now)) {
                wake = Some(wake.map_or(due, |w| w.min(due)));
            }

            true
        });
        self.vector_tiles = streams;

        wake
    }

    /// The tile `node` of vector tile layer `id` failed to come at `now` (ms): asked again after a pause
    pub fn vector_tile_failed(&mut self, id: u32, node: u32, now: f64) {
        if let Some(stream) = self.vector_tiles.get_mut(&id) {
            stream.streaming.failed(node, now);
        }
    }

    /// Whether tile `node` of vector tile layer `id` is awaited: its content is then installed (`install_vector_tiles`),
    /// else dropped (cancelled meanwhile). A layer without streaming takes every tile
    #[must_use]
    pub fn awaits_vector_tile(&self, id: u32, node: u32) -> bool {
        self.vector_tiles
            .get(&id)
            .is_none_or(|stream| stream.streaming.awaits(node))
    }

    /// Tile `node` of vector tile layer `id` as its task prepared it (`vector_tiles::task::run`, packed with its source
    /// tile's bytes if asked), its patterns' places in the icon atlas (five numbers each; none natively): uploaded by a
    /// coming frame within its budget (`install_vector_tiles`), in place of one of the same node still waiting; false,
    /// dropped, when the layer no longer waits for it (cancelled meanwhile)
    ///
    /// # Errors
    ///
    /// The buffer is not a packed tile
    pub fn vector_tile_arrived(
        &mut self,
        id: u32,
        node: u32,
        packed: Box<[u64]>,
        places: Vec<f32>,
    ) -> Result<bool, String> {
        let read = Packed::read(&packed)?;

        // Its styles alone: the tile waiting for its upload takes them, or the one drawn at the next upload
        if read.restyled {
            if !self.restyle_arrived_vector_tile(id, node, read.styles, &places) {
                self.wait_for_upload(
                    id,
                    node,
                    ArrivedTile {
                        packed,
                        source: ([0; 3], None),
                        places,
                        restyled: None,
                    },
                );
            }

            return Ok(true);
        }
        if !self.awaits_vector_tile(id, node) {
            return Ok(false);
        }

        let source = read.source.map(std::sync::Arc::from);
        let tasks = self.vector_tasks.get_mut(&id);
        let max_zoom = tasks
            .as_ref()
            .and_then(|t| t.layer.as_ref())
            .map_or(u8::MAX, VectorTileLayer::max_zoom);

        // Cut under a style changed since it was asked: restyled once there
        if let Some(tasks) = tasks
            && tasks
                .asked_under
                .remove(&node)
                .is_some_and(|asked| asked < tasks.style.0)
        {
            tasks.restyle.push(node);
        }

        let source_tile = self.vector_tiles.get(&id).map_or([0; 3], |stream| {
            let (z, x, y) = key_tile(stream.streaming.tree().key(node));
            let d = z.saturating_sub(max_zoom);

            [u32::from(z - d), x >> d, y >> d]
        });

        self.wait_for_upload(
            id,
            node,
            ArrivedTile {
                packed,
                source: (source_tile, source),
                places,
                restyled: None,
            },
        );

        Ok(true)
    }

    /// `tile`, tile `node` of vector tile layer `id`, waits for its upload, in place of one of the same node waiting
    fn wait_for_upload(&mut self, id: u32, node: u32, tile: ArrivedTile) {
        self.arrived_vector_tiles.retain(|&(l, n, _)| (l, n) != (id, node));
        self.arrived_vector_tiles.push_back((id, node, tile));
    }

    /// New styles for the features of tile `node` of vector tile layer `id` if it waits for its upload (a style
    /// changed while it came), its patterns' places with them; whether it waits
    fn restyle_arrived_vector_tile(&mut self, id: u32, node: u32, styles: &[f32], places: &[f32]) -> bool {
        let waiting = self
            .arrived_vector_tiles
            .iter_mut()
            .find(|&&mut (l, n, _)| (l, n) == (id, node));
        let Some((_, _, tile)) = waiting else {
            return false;
        };

        tile.restyled = Some(styles.to_vec());
        tile.places = places.to_vec();

        true
    }

    /// Uploads the tiles come from their tasks until `until` (ms, `host::now`'s clock: the frame's upload budget,
    /// `Map::uploads_until`), one at least so that the tiles never stop coming, the others on the next frames; a tile
    /// cut without the source bytes it needs is asked for again, one malformed or past the GPU's limits reported and
    /// asked for again. Whether tiles still wait
    pub fn install_vector_tiles(&mut self, gpu: &dyn Gpu, until: f64) -> bool {
        let mut first = true;

        while first || crate::host::now() < until {
            let Some((id, node, tile)) = self.arrived_vector_tiles.pop_front() else {
                break;
            };

            first = false;
            match self.install_vector_tile(gpu, (id, node), tile) {
                Ok(Installed::Yes | Installed::Dropped) => {}
                Ok(Installed::Again) => self.vector_tile_failed(id, node, crate::host::now()),
                Err(error) => {
                    crate::host::warn(&format!("isard: a vector tile not drawn: {error}"));
                    self.vector_tile_failed(id, node, crate::host::now());
                }
            }
        }

        !self.arrived_vector_tiles.is_empty()
    }

    /// Tile `node` of vector tile layer `id` installed, holding `bytes` on the GPU
    pub(crate) fn vector_tile_loaded(&mut self, id: u32, node: u32, bytes: usize) {
        if let Some(stream) = self.vector_tiles.get_mut(&id) {
            // Refused (no longer wanted): the scene layer's tile stays until the streaming lets it go
            let _ = stream.streaming.loaded(node, (), bytes);
        }
    }

    /// The tiles of vector tile layer `id` are out of date: all of them (`all`: cut again; those drawn stay until
    /// their new cut is there), or those kept out of view only (restyled: they would come back with the old style)
    fn forget_vector_tiles(&mut self, id: u32, all: bool) {
        if let Some(stream) = self.vector_tiles.get_mut(&id) {
            if all {
                stream.streaming.invalidate();
            } else {
                stream.streaming.unload_kept();
            }

            let work = stream.streaming.take_work();

            if let Some(layer) = self.layers.scene_layer_mut::<VectorLayer>(id) {
                for &node in &work.unload {
                    layer.remove(node, false, 0);
                }
            }
            stream.work.cancel.extend(work.cancel);
            stream.work.unload.extend(work.unload);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use isard_core::view::camera::Camera;
    use serde_json::Value as Json;
    use std::collections::HashMap;

    /// The camera of a recorded view (as `legacy/crates/core/tests/vector_tiles_in_view.rs` makes it)
    fn camera(view: &Json) -> Camera {
        let c = &view["camera"];
        let number = |key: &str| c[key].as_f64().unwrap_or(0.0);
        let mut camera = Camera::new(number("lon"), number("lat"), number("zoom"));

        camera.width = 1280.0;
        camera.height = 800.0;
        camera.pitch = number("pitch");
        camera.bearing = number("bearing");
        camera.globe = c["globe"].as_bool().unwrap_or(false);
        camera.elevation = number("elevation");

        camera
    }

    fn tops(view: &Json) -> ReliefTops {
        let tops: HashMap<TileId, f32> = view["tops"]
            .as_array()
            .into_iter()
            .flatten()
            .map(|t| {
                let n = |i: usize| t[i].as_f64().unwrap_or(0.0);

                (TileId::new(n(0) as u8, n(1) as u32, n(2) as u32), n(3) as f32)
            })
            .collect();

        ReliefTops::new(tops)
    }

    /// T6: the streaming traversal wants the tiles the former selection wanted for the recorded views
    /// (`tests/fixtures/vector-tiles-in-view.json`), in the same order; a view `held` follows the one before in the
    /// same tree (its hysteresis), the others start a tree of their own
    #[test]
    fn the_traversal_wants_the_tiles_the_former_selection_wanted() {
        let path = format!(
            "{}/../../../tests/fixtures/vector-tiles-in-view.json",
            env!("CARGO_MANIFEST_DIR")
        );
        let fixture: Json = serde_json::from_str(&std::fs::read_to_string(path).expect("the fixture")).expect("JSON");
        let source = VectorTileSource {
            first_level: 0,
            deepest: 18,
        };
        let mut streaming = Streaming::<()>::new(glam::DVec3::ZERO, 1.0, KEPT_BYTES);

        for view in fixture["views"].as_array().expect("views") {
            if view["held"].as_bool() != Some(true) {
                streaming = Streaming::<()>::new(glam::DVec3::ZERO, 1.0, KEPT_BYTES);
            }

            let tops = tops(view);
            let reach = view["reach"].as_f64().unwrap_or(f64::INFINITY);
            let frame = camera(view).view();

            streaming.update(
                &source,
                &TileView(TileMeasure::new(&frame, &tops, reach)),
                (true, false),
                0.0,
            );

            let wanted: Vec<[u32; 3]> = streaming
                .wanted()
                .iter()
                .map(|&node| {
                    let (z, x, y) = key_tile(streaming.tree().key(node));

                    [u32::from(z), x, y]
                })
                .collect();
            let recorded: Vec<[u32; 3]> = serde_json::from_value(view["tiles"].clone()).expect("tiles");

            assert_eq!(wanted, recorded, "{}", view["name"]);
        }
    }
}
