//! The loading of a map's vector tile layers: their tiles streamed (`isard_graphic_engine::streaming`) over the tree of
//! their source (`super::source`), the tree and its tiles held by the layer drawn (`VectorLayer::streaming`, each tile
//! the content of its node). At each frame, the tiles the view wants, those drawn while others load (the others kept
//! on the GPU), the tiles to download, to cancel and to let go (freed once handed to the tasks, after the frame). After
//! the frame the work is handed to the layer's `Tasks` (`isard_system::ports::tasks`: the page's workers, native
//! threads; `dispatch_tasks`), the layer's style broadcast to them once (`set_layer`) and each task naming its tile and
//! the style's version (`super::task`). A change of the style (`set_property`) is broadcast as a new version, its tiles
//! restyled by tasks of their styles alone or cut again, as `super::layer` says; each tile comes back as its task ends
//! (`take_results` natively, the page's call on the web: `arrived`), uploaded at the next frames' upload step within
//! their budget (`upload_next`), or failed (`failed`) and asked for again after a pause.
//!
//! One `VectorTileLoading` per map, beside its layers (`isard_map::map::layers::Layers`), which every call that reaches
//! a layer is given: whatever draws the map (wgpu's engine, the native application on Metal) holds both and calls the
//! frame's steps in their order (`take_results`, `stream`, `upload_next`, `show_labels`, `dispatch_tasks`), with its
//! clock and its console where a step reports a failure (`isard_map::map::host::LayerHost`). The labels of the tiles
//! are in `labels`.
//!
//! The camera's measure of a tile is `isard_map::camera::tiles::TileMeasure`.

pub mod labels;

use super::drawn::VectorLayer;
use super::drawn::tile::Tile;
use super::layer::{Group, Restyle, VectorTileLayer, VectorTileTasks};
use super::mesh::TileFills;
use super::packed::Packed;
use super::source::{REFINE_PIXELS, VectorTileSource};
use crate::city::extrusion::Roofs;
use crate::maplibre_style::json::Json;
use glam::{DMat4, DVec2};
use isard_data::style::layer::LayerRule;
use isard_graphic_engine::renderer::feature_tables::FeatureTables;
use isard_graphic_engine::renderer::feature_texels_of_floats;
use isard_graphic_engine::renderer::tiles::UploadedTile;
use isard_graphic_engine::scene::shapes::Polygons;
use isard_graphic_engine::streaming::{RETRY_FIRST_MS, Work};
use isard_map::camera::View;
use isard_map::camera::tiles::key_tile;
use isard_map::camera::tiles::{ReliefTops, StreamedTiles, TileMeasure};
use isard_map::map::host::LayerHost;
use isard_map::map::layer::Layer;
use isard_map::map::layers::Layers;
use isard_rhi::memory::Gpu;
use isard_system::Tasks;
use labels::{LABELS_TASKS, LabelImages, VectorTileLabels};
use std::collections::{BTreeMap, VecDeque};

/// A vector tile layer's streaming: its source, how far its tiles reach and what is left to do (its tree is the
/// layer's, `VectorLayer::streaming`)
struct VectorTileStream {
    source: VectorTileSource,
    /// How far toward the horizon its tiles go, in the screen center's distances (the map's quality)
    reach: f64,
    /// The view (its matrix, which is of the local frame around its center, so also its center and the world's size)
    /// and the relief's tops the last traversal saw: the next one runs only if either changed
    seen: Option<((DMat4, DVec2, f64), ReliefTops)>,
    /// The work not taken by the host yet, with the tiles let go: freed when it is taken, after the frame
    work: Work<Tile>,
}

impl VectorTileStream {
    /// The streaming of `source`'s tiles, `reach` center distances deep
    fn new(source: VectorTileSource, reach: f64) -> Self {
        Self {
            source,
            reach,
            seen: None,
            work: Work::default(),
        }
    }

    /// Adds `work` to what is left to do
    fn keep(&mut self, work: Work<Tile>) {
        self.work.load.extend(work.load);
        self.work.cancel.extend(work.cancel);
        self.work.unload.extend(work.unload);
        self.work.released.extend(work.released);
    }

    /// Brings its tiles to `view` at `now` (ms) in `frame`, while the camera `moving` or not, its layer drawing
    /// the tiles chosen; the time of the next update needed though nothing changes
    fn update(
        &mut self,
        layer: &mut VectorLayer,
        (view, tops): (&View, &ReliefTops),
        (frame, moving, now): (u64, bool, f64),
    ) -> Option<f64> {
        let key = (view.view_proj, view.center, view.world_size);
        let changed = self
            .seen
            .as_ref()
            .is_none_or(|(seen_key, seen)| *seen_key != key || !seen.is_same(tops));

        if changed {
            self.seen = Some((key, tops.clone()));
        }

        let measure = StreamedTiles {
            measure: TileMeasure::new(view, tops, self.reach),
            key_tile,
            refine_pixels: REFINE_PIXELS,
            first_level: 0,
        };
        let wake = layer.streaming.update(&self.source, &measure, (changed, moving), now);

        self.keep(layer.streaming.take_work());
        layer.show_drawn(frame);

        wake
    }
}

/// A vector tile come from its task (the page's workers, the native application's threads), waiting for its upload
/// at a frame's upload step, in its budget (`VectorTileLoading::upload_next`)
#[derive(Debug)]
struct ArrivedTile {
    /// The tile prepared and packed (`super::packed`)
    packed: Box<[u64]>,
    /// The source tile it was cut from (level, column, row) and its MVT bytes (None: those another tile of the same
    /// source tile keeps), which the picking reads a feature's properties from
    source: ([u32; 3], Option<std::sync::Arc<[u8]>>),
    /// Where its patterns are in the icon atlas, five numbers each (x, y, width, height in texels, pixels per CSS
    /// pixel; zeros for one the atlas lacks); none natively
    places: Vec<f32>,
    /// Its features' styles evaluated again while it waited (a style changed), in place of its packed ones
    restyled: Option<Vec<f32>>,
}

/// What became of a tile handed to `VectorTileLoading::upload`
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Installed {
    /// On the GPU, drawn from now on
    Yes,
    /// Dropped: no longer wanted (cancelled meanwhile)
    Dropped,
    /// To ask for again: cut without its source tile's bytes, which the layer let go meanwhile
    Again,
}

/// The loading of a map's vector tile layers, each under its id among the map's layers: its stream (once its source is
/// said), its tasks, its labels if its style has some, and the tiles come from the tasks, waiting for their upload
#[derive(Default)]
pub struct VectorTileLoading {
    /// The streaming of each layer's tiles
    streams: BTreeMap<u32, VectorTileStream>,
    /// The tiles come from their tasks, waiting for their upload at a frame's upload step, the first come first: the
    /// layer's id, the tile's node (or a labels task's id), the tile
    arrived: VecDeque<(u32, u32, ArrivedTile)>,
    /// Each layer's style and tasks
    tasks: BTreeMap<u32, VectorTileTasks>,
    /// The labels of the layers whose style has some
    labels: BTreeMap<u32, VectorTileLabels>,
    /// The tiles' labels the engine before this one kept (after a GPU loss, its `take_tile_labels`), by their labels'
    /// style: taken by the layer set with the same style
    pub moved_labels: Vec<(String, crate::labels::layer::TiledLabels)>,
}

impl VectorTileLoading {
    /// Layer `id`, a vector tile layer just added to the map's layers (a `VectorLayer`, or what wraps it), is loaded
    /// from here: its tasks, without a style nor a host yet
    pub fn add(&mut self, id: u32) {
        self.tasks.insert(id, VectorTileTasks::default());
    }

    /// Streams the tiles of vector tile layer `id` from `source`, `reach` center distances deep toward the horizon;
    /// called again, its source or reach changed (a quality), its tiles kept
    pub fn set_source<T: Layer>(&mut self, layers: &mut Layers<T>, id: u32, source: VectorTileSource, reach: f64) {
        let stream = self
            .streams
            .entry(id)
            .or_insert_with(|| VectorTileStream::new(source, reach));

        // Another source: another tree, whose nodes would take the former tiles for theirs
        if stream.source != source {
            if let Some(layer) = layers.scene_layer_mut::<VectorLayer>(id) {
                stream.keep(layer.new_tree());
            }

            let work = std::mem::take(&mut stream.work);

            *stream = VectorTileStream::new(source, reach);
            stream.work = Work {
                load: Vec::new(),
                ..work
            };
        }
        stream.reach = reach;
        stream.seen = None;
        if let Some(layer) = layers.scene_layer_mut::<VectorLayer>(id) {
            layer.sourced = true;
        }
    }

    /// Where the tiles of vector tile layer `id` are prepared from now on (the page's workers, native threads), the
    /// style set before broadcast to them
    pub fn set_tasks(&mut self, id: u32, host: Box<dyn Tasks>) {
        if let Some(tasks) = self.tasks.get_mut(&id) {
            tasks.set_host(host);
        }
    }

    /// The style of vector tile layer `id` (`super::layer`): the rules its style layers are drawn by, broadcast to its
    /// tasks, the tiles asked from now on cut under it; a style replacing another, its tiles are cut again
    ///
    /// # Errors
    ///
    /// A style layer is not drawn as vectors
    pub fn set_layer<T: Layer>(
        &mut self,
        layers: &mut Layers<T>,
        id: u32,
        layer: VectorTileLayer,
    ) -> Result<(), String> {
        if let Some(labels) = layer.labels() {
            self.show_labels_of(id, labels);
        } else {
            // Its labels taken away (their symbol layer removed, the layer kept): no labels asked of its tasks any more
            self.labels.remove(&id);
        }

        let Some(tasks) = self.tasks.get_mut(&id) else {
            return Ok(());
        };

        let (rules, replaced) = tasks.set_layer(layer)?;

        set_rules(layers, id, rules);
        if replaced {
            self.forget_tiles(layers, id, true);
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
    pub fn set_property<T: Layer>(
        &mut self,
        layers: &mut Layers<T>,
        id: u32,
        property: (Group, &str, &str),
        value: Json,
    ) -> Result<(), String> {
        let Some(tasks) = self.tasks.get_mut(&id) else {
            return Ok(());
        };
        let Some((restyle, rules)) = tasks.set_property(property, value)? else {
            return Ok(());
        };

        set_rules(layers, id, rules);
        match restyle {
            Restyle::Rules => {}
            Restyle::Styles => {
                self.forget_tiles(layers, id, false);

                // Those drawn and those waiting for their upload (those in flight are restyled as they come)
                let drawn = layers
                    .scene_layer::<VectorLayer>(id)
                    .map(|layer| layer.drawn().to_vec())
                    .unwrap_or_default();
                let waiting = self
                    .arrived
                    .iter()
                    .filter(|&&(l, n, _)| l == id && n < LABELS_TASKS)
                    .map(|&(_, n, _)| n);
                let nodes = drawn.into_iter().chain(waiting).collect();

                if let Some(tasks) = self.tasks.get_mut(&id) {
                    tasks.restyle(nodes);
                }
            }
            Restyle::Recut => self.forget_tiles(layers, id, true),
        }

        Ok(())
    }

    /// Whether vector tiles are on their way: asked of their tasks (labels alone too), or come and not uploaded yet
    #[must_use]
    pub fn loading<T: Layer>(&self, layers: &Layers<T>) -> bool {
        !self.arrived.is_empty()
            || self.labels.values().any(VectorTileLabels::asked)
            || self.streams.keys().any(|&id| {
                layers
                    .scene_layer::<VectorLayer>(id)
                    .is_some_and(|layer| layer.streaming.in_flight() > 0)
            })
    }

    /// The frame's last step for the vector tiles: hands the work of the last frames to each vector tile layer's
    /// tasks (`VectorTileTasks::dispatch`); the tasks of the layers removed go with them
    pub fn dispatch_tasks<T: Layer>(&mut self, layers: &Layers<T>) {
        self.tasks
            .retain(|&id, _| layers.scene_layer::<VectorLayer>(id).is_some());
        self.labels
            .retain(|&id, _| layers.scene_layer::<VectorLayer>(id).is_some());
        for (&id, tasks) in &mut self.tasks {
            let (Some(stream), Some(layer)) = (self.streams.get_mut(&id), layers.scene_layer::<VectorLayer>(id)) else {
                continue;
            };
            let tree = layer.streaming.tree();

            // The labels of the tiles let go go with them
            if let Some(labels) = self.labels.get_mut(&id) {
                for &node in &stream.work.unload {
                    labels.tiles.remove(tree.key(node));
                }
            }
            tasks.dispatch(
                &mut stream.work,
                stream.source.deepest,
                |node| tree.key(node),
                |source| layer.source_tile(source).is_some(),
            );
        }
    }

    /// The frame's first step for the vector tiles: the tiles their tasks finished since the last frame (natively: on
    /// the web the page hands each over itself, `arrived`), waiting for their upload; those that failed said in the
    /// `host`'s console and asked for again after a pause from `now` (ms)
    pub fn take_results<T: Layer>(&mut self, layers: &mut Layers<T>, now: f64, host: &dyn LayerHost) {
        let finished: Vec<(u32, u32, isard_system::Output)> = self
            .tasks
            .iter_mut()
            .flat_map(|(&id, tasks)| tasks.finished().into_iter().map(move |(node, out)| (id, node, out)))
            .collect();

        for (id, node, output) in finished {
            let arrived = output.and_then(|packed| self.arrived(layers, id, node, packed, Vec::new()));

            if let Err(error) = arrived {
                host.warn(&format!("isard: a vector tile not prepared: {error}"));
                self.failed(layers, id, node, now);
            }
        }
    }

    /// Brings every vector tile layer's tiles to `view` (the frame's) under the relief's `tops`, in frame `frame` at
    /// `now` (ms), the camera `moving` or not; the time of the next frame needed though nothing changes (a request
    /// waiting for its turn, a retry), None if none
    pub fn stream<T: Layer>(
        &mut self,
        layers: &mut Layers<T>,
        (view, tops): (&View, &ReliefTops),
        (frame, moving, now): (u64, bool, f64),
    ) -> Option<f64> {
        let mut wake: Option<f64> = None;

        // Those of the layers removed go with them
        self.streams.retain(|&id, stream| {
            let Some(layer) = layers.scene_layer_mut::<VectorLayer>(id) else {
                return false;
            };

            if let Some(due) = stream.update(layer, (view, tops), (frame, moving, now)) {
                wake = Some(wake.map_or(due, |w| w.min(due)));
            }

            true
        });

        wake
    }

    /// The tile `node` of vector tile layer `id` failed to come at `now` (ms): asked again after a pause
    pub fn failed<T: Layer>(&mut self, layers: &mut Layers<T>, id: u32, node: u32, now: f64) {
        if node >= LABELS_TASKS {
            if let Some(labels) = self.labels.get_mut(&id) {
                labels.task_failed(node, now + RETRY_FIRST_MS);
            }

            return;
        }
        if let Some(layer) = layers.scene_layer_mut::<VectorLayer>(id) {
            layer.streaming.failed(node, now);
        }
    }

    /// Tile `node` of vector tile layer `id` as its task prepared it (`super::task::run`, packed with its source
    /// tile's bytes if asked), its patterns' places in the icon atlas (five numbers each; none natively): uploaded by a
    /// coming frame within its budget (`upload_next`), in place of one of the same node still waiting; false,
    /// dropped, when the layer no longer waits for it (cancelled meanwhile)
    ///
    /// # Errors
    ///
    /// The buffer is not a packed tile
    pub fn arrived<T: Layer>(
        &mut self,
        layers: &Layers<T>,
        id: u32,
        node: u32,
        packed: Box<[u64]>,
        places: Vec<f32>,
    ) -> Result<bool, String> {
        let read = Packed::read(&packed)?;

        // A tile's labels alone (`VectorTileLabels::ask`), placed at the upload step; dropped once no longer asked
        if node >= LABELS_TASKS {
            let asked = self.labels.get(&id).and_then(|labels| labels.task_tile(node));
            let (Some(tile), Some(tasks)) = (asked, self.tasks.get(&id)) else {
                return Ok(false);
            };

            self.wait_for_upload(
                id,
                node,
                ArrivedTile {
                    packed,
                    source: (tasks.source_tile(tile), None),
                    places,
                    restyled: None,
                },
            );

            return Ok(true);
        }

        // Its styles alone: the tile waiting for its upload takes them, or the one drawn at the next upload
        if read.restyled {
            if !self.restyle_arrived(id, node, read.styles, &places) {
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
        if !awaits(layers, id, node) {
            return Ok(false);
        }

        let source = read.source.map(std::sync::Arc::from);
        let key = layers
            .scene_layer::<VectorLayer>(id)
            .map(|layer| layer.streaming.tree().key(node));
        let source_tile = match (self.tasks.get_mut(&id), key) {
            (Some(tasks), Some(key)) => {
                // Cut under a style changed since it was asked: restyled once there
                tasks.arrived(node);
                tasks.source_tile(key)
            }
            _ => [0; 3],
        };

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
        self.arrived.retain(|&(l, n, _)| (l, n) != (id, node));
        self.arrived.push_back((id, node, tile));
    }

    /// New styles for the features of tile `node` of vector tile layer `id` if it waits for its upload (a style
    /// changed while it came), its patterns' places with them; whether it waits
    fn restyle_arrived(&mut self, id: u32, node: u32, styles: &[f32], places: &[f32]) -> bool {
        let waiting = self.arrived.iter_mut().find(|&&mut (l, n, _)| (l, n) == (id, node));
        let Some((_, _, tile)) = waiting else {
            return false;
        };

        tile.restyled = Some(styles.to_vec());
        tile.places = places.to_vec();

        true
    }

    /// The frame's upload step for the vector tiles (`isard_graphic_engine::renderer::frame::upload`), in frame
    /// `frame`: uploads the first tile come from its task, drawn by this frame (which streamed its tiles before their
    /// upload), its labels placed in the atlases of `images`; a tile cut without the source bytes it needs is asked for
    /// again, one malformed or past the GPU's limits said in the `host`'s console and asked for again (by the host's
    /// clock). Whether others still wait
    pub fn upload_next<T: Layer>(
        &mut self,
        gpu: &dyn Gpu,
        layers: &mut Layers<T>,
        frame: u64,
        images: &mut LabelImages<'_>,
        host: &dyn LayerHost,
    ) -> bool {
        let Some((id, node, tile)) = self.arrived.pop_front() else {
            return false;
        };

        if node >= LABELS_TASKS {
            self.labels_alone_arrived(id, node, &tile, images);

            return self.waiting();
        }

        let labels = self.arrived_labels(layers, (id, node), &tile, images);

        match upload(gpu, layers, (id, node), tile) {
            Ok(Installed::Yes) => {
                if let Some(layer) = layers.scene_layer_mut::<VectorLayer>(id) {
                    layer.streaming.show_loaded();
                    layer.show_drawn(frame);
                }
                if let (Some((key, labels)), Some(kept)) = (labels, self.labels.get_mut(&id)) {
                    match labels {
                        Some((source, labels)) => kept.tiles.insert(key, source, labels),
                        None => kept.tiles.cut_without_labels(key),
                    }
                }
            }
            Ok(Installed::Dropped) => {}
            Ok(Installed::Again) => self.failed(layers, id, node, host.now()),
            Err(error) => {
                host.warn(&format!("isard: a vector tile not drawn: {error}"));
                self.failed(layers, id, node, host.now());
            }
        }

        self.waiting()
    }

    /// Whether vector tiles come from their tasks still wait for their upload (a frame asked for them)
    #[must_use]
    pub fn waiting(&self) -> bool {
        !self.arrived.is_empty()
    }

    /// The tiles of vector tile layer `id` are out of date: all of them (`all`: cut again; those drawn stay until
    /// their new cut is there), or those kept out of view only (restyled: they would come back with the old style)
    fn forget_tiles<T: Layer>(&mut self, layers: &mut Layers<T>, id: u32, all: bool) {
        if let (Some(stream), Some(layer)) = (self.streams.get_mut(&id), layers.scene_layer_mut::<VectorLayer>(id)) {
            if all {
                layer.streaming.invalidate();
                if let (Some(labels), Some(tasks)) = (self.labels.get_mut(&id), self.tasks.get_mut(&id)) {
                    labels.ask_again(tasks);
                }
            } else {
                layer.streaming.unload_kept();
            }
            stream.keep(layer.streaming.take_work());
        }
    }
}

/// The rules of the style layers of vector tile layer `id`, in drawing order (`super::rules`)
fn set_rules<T: Layer>(layers: &mut Layers<T>, id: u32, rules: Vec<LayerRule>) {
    if let Some(layer) = layers.scene_layer_mut::<VectorLayer>(id) {
        layer.set_rules(rules);
    }
}

/// Whether tile `node` of vector tile layer `id` is awaited: its content is then uploaded (`upload`), else dropped
/// (cancelled meanwhile)
fn awaits<T: Layer>(layers: &Layers<T>, id: u32, node: u32) -> bool {
    layers
        .scene_layer::<VectorLayer>(id)
        .is_some_and(|layer| layer.streaming.awaits(node))
}

/// The texels of the features of tile `key` of `layer`, as `isard_graphic_engine::renderer` packs their styles;
/// ignored if they are not the tile's features
fn set_texels(gpu: &dyn Gpu, layer: &mut VectorLayer, key: u32, texels: &[[f32; 4]]) {
    for features in layer.features(Some(key)) {
        FeatureTables::set_texels(features, gpu, texels);
    }
}

/// Uploads `tile`, tile `key` of vector tile layer `id` (`isard_graphic_engine::renderer::tiles`), and makes it
/// its node's content with its features' styles, its polygons and what the picking reads of it; nothing uploaded
/// when the layer no longer waits for it (cancelled meanwhile) or neither the tile nor another of its source tile
/// brings the source's bytes (let go meanwhile: to ask for again)
///
/// # Errors
///
/// The tile is malformed, or a buffer past the GPU's limits
fn upload<T: Layer>(
    gpu: &dyn Gpu,
    layers: &mut Layers<T>,
    (id, key): (u32, u32),
    tile: ArrivedTile,
) -> Result<Installed, String> {
    let packed = Packed::read(&tile.packed)?;

    // Its styles alone (a restyle task's): the tile drawn takes them, if it is still there
    if packed.restyled {
        let Some(texels) = feature_texels_of_floats(packed.styles, tile.places.as_chunks::<5>().0) else {
            return Err("a vector tile's styles are malformed".to_owned());
        };

        if let Some(layer) = layers.scene_layer_mut::<VectorLayer>(id) {
            set_texels(gpu, layer, key, &texels);
        }

        return Ok(Installed::Yes);
    }

    let Some(layer) = layers
        .scene_layer_mut::<VectorLayer>(id)
        .filter(|layer| layer.streaming.awaits(key))
    else {
        return Ok(Installed::Dropped);
    };
    let layer_names = packed.layer_names()?;
    let styles = tile.restyled.as_deref().unwrap_or(packed.styles);
    let Some(texels) = feature_texels_of_floats(styles, tile.places.as_chunks::<5>().0) else {
        return Err("a vector tile's styles are malformed".to_owned());
    };
    let (source_tile, source) = tile.source;
    let Some(source) = source.or_else(|| layer.source_tile(source_tile)) else {
        return Ok(Installed::Again);
    };
    let ready = packed.ready()?;
    let points = isard_graphic_engine::scene::points(packed.fill_points);
    let fills = TileFills {
        polygons: Polygons {
            points: &points,
            ring_start: packed.ring_start,
            polygon_start: packed.polygon_start,
        },
        feature: packed.fill_feature,
        start: packed.fill_start,
        raised: &[],
        // Its blocks already made
        tile: None,
        roofs: Roofs::default(),
    };
    let uploaded = UploadedTile::upload(gpu, &ready)?;
    let mut content = Tile::new(gpu, uploaded, (&fills, packed.sublayer), ready.extent())?;

    content.features_read = Some(super::pick::TileFeatures {
        source_tile,
        source,
        layer_names,
        features: packed.features.to_vec(),
    });

    let bytes = content.bytes();

    // Its node's content from now on; dropped if no longer wanted
    if layer.streaming.loaded(key, content, bytes).is_err() {
        return Ok(Installed::Dropped);
    }
    set_texels(gpu, layer, key, &texels);

    Ok(Installed::Yes)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::vector_tiles::drawn::KEPT_BYTES;
    use isard_graphic_engine::streaming::Streaming;
    use isard_map::camera::Camera;
    use isard_map::camera::tiles::TileId;
    use serde_json::Value as Json;
    use std::collections::HashMap;

    /// The camera of a recorded view (as the recorded fixture states it)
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
                &StreamedTiles {
                    measure: TileMeasure::new(&frame, &tops, reach),
                    key_tile,
                    refine_pixels: REFINE_PIXELS,
                    first_level: 0,
                },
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
