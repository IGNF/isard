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
//! a layer is given: whatever draws the map (the page's engine, the native application) holds both and calls the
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
use isard_graphic_engine::renderer::tiles::UploadedTile;
use isard_graphic_engine::renderer::{FEATURE_TEXELS, feature_texels_of_floats};
use isard_graphic_engine::scene::shapes::Polygons;
use isard_graphic_engine::streaming::{Motion, Work};
use isard_map::camera::View;
use isard_map::camera::tiles::key_tile;
use isard_map::camera::tiles::{ReliefTops, StreamedTiles, TileMeasure};
use isard_map::map::failures::LayerFailures;
use isard_map::map::host::LayerHost;
use isard_map::map::layer::Layer;
use isard_map::map::layers::Layers;
use isard_map::map::masks::masks_a_shown_layer;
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

/// When the tiles are brought to the view
#[derive(Clone, Copy, Debug)]
pub struct StreamAt {
    /// The frame's number
    pub frame: u64,
    /// The camera moved during the last frames
    pub moving: bool,
    /// The host's clock (ms)
    pub now: f64,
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

    /// Brings its tiles to `view`, its layer drawing the tiles chosen; the time of the next update needed though nothing changes
    fn update(&mut self, layer: &mut VectorLayer, (view, tops): (&View, &ReliefTops), at: StreamAt) -> Option<f64> {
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
        let motion = Motion {
            changed,
            moving: at.moving,
        };
        let wake = layer.streaming.update(&self.source, &measure, motion, at.now);

        self.keep(layer.streaming.take_work());
        layer.show_drawn(at.frame);

        wake
    }
}

/// What a task gave for a vector tile layer (the page's workers, the native application's threads), waiting for a
/// frame's upload step, in its budget (`VectorTileLoading::upload_next`)
struct Waiting {
    /// The layer's id
    layer: u32,
    /// The tile's node, or a labels task's id (`Arrival::Labels`)
    node: u32,
    arrival: Arrival,
}

/// What a task gave
enum Arrival {
    /// A tile prepared
    Tile(ArrivedTile),
    /// The styles of the features of a tile drawn, evaluated again
    Styles(ArrivedStyles),
    /// The labels of a tile alone
    Labels(ArrivedLabels),
}

/// A tile prepared
struct ArrivedTile {
    /// The tile, packed (`super::packed`)
    packed: Box<[u64]>,
    /// The source tile it was cut from (level, column, row)
    source_tile: [u32; 3],
    /// Its source tile's MVT bytes, which the picking reads a feature's properties from; None: those another tile of
    /// the same source tile keeps
    source: Option<std::sync::Arc<[u8]>>,
    /// Where its patterns are in the icon atlas, five numbers each (x, y, width, height in texels, pixels per CSS
    /// pixel; zeros for one the atlas lacks); none natively
    places: Vec<f32>,
    /// Its features' styles evaluated again while it waited (a style changed), in place of its packed ones
    restyled: Option<Vec<f32>>,
}

/// The features' styles of a tile drawn, evaluated again
struct ArrivedStyles {
    /// The styles, packed (`super::packed::pack_styles`)
    packed: Box<[u64]>,
    /// Where its patterns are in the icon atlas, as a tile's
    places: Vec<f32>,
}

/// The labels of a tile, come alone
struct ArrivedLabels {
    /// The labels, packed (`super::packed`)
    packed: Box<[u64]>,
    /// The source tile they were read from (level, column, row)
    source_tile: [u32; 3],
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
    /// What the tasks gave, waiting for a frame's upload step, the first come first
    arrived: VecDeque<Waiting>,
    /// Each layer's style and tasks
    tasks: BTreeMap<u32, VectorTileTasks>,
    /// The failures of each layer's tiles
    failures: BTreeMap<u32, LayerFailures>,
    /// The labels of the layers whose style has some
    labels: BTreeMap<u32, VectorTileLabels>,
    /// The tiles' labels the engine before this one kept (after a GPU loss, its `take_tile_labels`), by their labels'
    /// style: taken by the layer set with the same style
    pub moved_labels: Vec<(String, crate::labels::layer::TiledLabels)>,
}

impl VectorTileLoading {
    /// Layer `id`, a vector tile layer just added to the map's layers (a `VectorLayer`, or what wraps it), is loaded
    /// from here: its tasks, without a style nor a host yet, and where its `failures` are told
    pub fn add(&mut self, id: u32, failures: LayerFailures) {
        self.failures.insert(id, failures);
        self.tasks.insert(id, VectorTileTasks::default());
    }

    /// Streams the tiles of vector tile layer `id` from `source`, `reach` center distances deep toward the horizon;
    /// called again, its reach changed (a quality), its tiles kept. Its source never changes: its deepest level is that
    /// of the layer's style, given once
    pub fn set_source<T: Layer>(&mut self, layers: &mut Layers<T>, id: u32, source: VectorTileSource, reach: f64) {
        let stream = self
            .streams
            .entry(id)
            .or_insert_with(|| VectorTileStream::new(source, reach));

        debug_assert_eq!(stream.source, source, "a vector tile layer keeps its source");
        stream.reach = reach;
        stream.seen = None;
        if let Some(layer) = layers.layer_of_mut::<VectorLayer>(id) {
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
            self.cut_again(layers, id);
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
        if let Some((restyle, rules)) = tasks.set_property(property, value)? {
            self.follow_change(layers, id, restyle, rules);
        }

        Ok(())
    }

    /// The filter of style layer `layer` of vector tile layer `id` set to `filter` (`null`: every feature), as
    /// MapLibre's `setFilter`: its tiles cut again, unless it is the filter it had. Nothing before its style is set
    ///
    /// # Errors
    ///
    /// The layer draws no style layer `layer`
    pub fn set_filter<T: Layer>(
        &mut self,
        layers: &mut Layers<T>,
        id: u32,
        layer: &str,
        filter: Json,
    ) -> Result<(), String> {
        let Some(tasks) = self.tasks.get_mut(&id) else {
            return Ok(());
        };

        if let Some((restyle, rules)) = tasks.set_filter(layer, filter)? {
            self.follow_change(layers, id, restyle, rules);
        }

        Ok(())
    }

    /// What a change of the style of vector tile layer `id` asks of it: its new `rules`, then its tiles as `restyle`
    /// says
    fn follow_change<T: Layer>(&mut self, layers: &mut Layers<T>, id: u32, restyle: Restyle, rules: Vec<LayerRule>) {
        set_rules(layers, id, rules);
        match restyle {
            Restyle::Rules => {}
            Restyle::Styles => {
                self.unload_out_of_view(layers, id);

                // Those drawn and those waiting for their upload (those in flight are restyled as they come, those out of
                // date come back cut under the new style: their features are no longer the style's)
                let drawn: Vec<u32> = layers
                    .layer_of::<VectorLayer>(id)
                    .map(|layer| {
                        let up_to_date = |node: &u32| !layer.streaming.is_out_of_date(*node);

                        layer.drawn().iter().copied().filter(up_to_date).collect()
                    })
                    .unwrap_or_default();
                let waiting = self
                    .arrived
                    .iter()
                    .filter(|waiting| waiting.layer == id && !matches!(waiting.arrival, Arrival::Labels(_)))
                    .map(|waiting| waiting.node);
                let nodes = drawn.into_iter().chain(waiting).collect();

                if let Some(tasks) = self.tasks.get_mut(&id) {
                    tasks.restyle(nodes);
                }
            }
            Restyle::Recut => self.cut_again(layers, id),
        }
    }

    /// Whether vector tiles are on their way: asked of their tasks (labels alone too), or come and not uploaded yet
    #[must_use]
    pub fn loading<T: Layer>(&self, layers: &Layers<T>) -> bool {
        !self.arrived.is_empty()
            || self.labels.values().any(VectorTileLabels::asked)
            || self.streams.keys().any(|&id| {
                layers
                    .layer_of::<VectorLayer>(id)
                    .is_some_and(|layer| layer.streaming.in_flight() > 0)
            })
    }

    /// The frame's last step for the vector tiles: hands the work of the last frames to each vector tile layer's
    /// tasks (`VectorTileTasks::dispatch`); the tasks of the layers removed go with them
    pub fn dispatch_tasks<T: Layer>(&mut self, layers: &Layers<T>) {
        self.tasks.retain(|&id, _| layers.layer_of::<VectorLayer>(id).is_some());
        self.failures
            .retain(|&id, _| layers.layer_of::<VectorLayer>(id).is_some());
        self.labels
            .retain(|&id, _| layers.layer_of::<VectorLayer>(id).is_some());
        for (&id, tasks) in &mut self.tasks {
            let (Some(stream), Some(layer)) = (self.streams.get_mut(&id), layers.layer_of::<VectorLayer>(id)) else {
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
                |source| layer.kept_source(source).is_some(),
            );
        }
    }

    /// The frame's first step for the vector tiles: the tiles their tasks finished since the last frame (natively: on
    /// the web the page hands each over itself, `arrived`), waiting for their upload; those that failed told
    /// (`LayerFailures`, by the `host`'s console when nobody listens) and asked for again after a pause from `now` (ms)
    pub fn take_results<T: Layer>(&mut self, layers: &mut Layers<T>, now: f64, host: &dyn LayerHost) {
        let finished: Vec<(u32, u32, isard_system::Output)> = self
            .tasks
            .iter_mut()
            .flat_map(|(&id, tasks)| tasks.finished().into_iter().map(move |(node, out)| (id, node, out)))
            .collect();

        for (id, node, output) in finished {
            let arrived = output.and_then(|packed| self.arrived(layers, id, node, packed, Vec::new()));

            if let Err(error) = arrived {
                self.tell_failure(id, now, &format!("isard: a vector tile not prepared: {error}"), host);
                self.ask_again(layers, id, node, now);
            }
        }
    }

    /// Brings every vector tile layer's tiles to `view` (the frame's) under the relief's `tops`; the time of the next
    /// frame needed though nothing changes (a request waiting for its turn, a tile or its labels alone to ask for
    /// again), None if none
    pub fn stream<T: Layer>(
        &mut self,
        layers: &mut Layers<T>,
        (view, tops): (&View, &ReliefTops),
        at: StreamAt,
    ) -> Option<f64> {
        let mut wake: Option<f64> = None;

        // Those of the layers removed go with them
        self.streams.retain(|&id, stream| {
            if !asks(layers, &self.labels, id) {
                return layers.contains(id);
            }

            let Some(layer) = layers.layer_of_mut::<VectorLayer>(id) else {
                return false;
            };

            let labels = self.labels.get(&id).and_then(|labels| labels.retry_at(at.now));

            for due in [stream.update(layer, (view, tops), at), labels].into_iter().flatten() {
                wake = Some(wake.map_or(due, |w| w.min(due)));
            }

            true
        });

        wake
    }

    /// The task of tile `node` of vector tile layer `id` failed at `now` (ms): the tile asked again after a pause, cut
    /// anew if it was one drawn that could not be restyled. Whether the caller, who has the error, is to tell it
    #[must_use]
    pub fn failed<T: Layer>(&mut self, layers: &mut Layers<T>, id: u32, node: u32, now: f64) -> bool {
        self.ask_again(layers, id, node, now);

        self.failures.get(&id).is_some_and(|failures| failures.is_to_tell(now))
    }

    /// Tells a failure of vector tile layer `id` at `now` (ms), by the `host`'s console when nobody listens
    fn tell_failure(&self, id: u32, now: f64, message: &str, host: &dyn LayerHost) {
        // Its source is its style's, which the page or the application knows: no URL to give
        if self
            .failures
            .get(&id)
            .is_some_and(|failures| failures.tell(now, message, ""))
        {
            host.warn(message);
        }
    }

    /// Tile `node` of vector tile layer `id` asked for again after a pause from `now` (ms)
    fn ask_again<T: Layer>(&mut self, layers: &mut Layers<T>, id: u32, node: u32, now: f64) {
        if node >= LABELS_TASKS {
            if let Some(labels) = self.labels.get_mut(&id) {
                labels.task_failed(node, now);
            }

            return;
        }
        if let Some(layer) = layers.layer_of_mut::<VectorLayer>(id) {
            if layer.streaming.awaits(node) {
                layer.streaming.failed(node, now);
            } else {
                layer.streaming.update_failed(node, now);
            }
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

        if let Some(failures) = self.failures.get(&id) {
            failures.arrived();
        }
        if node >= LABELS_TASKS {
            return Ok(self.labels_arrived(id, node, packed));
        }
        if read.restyled {
            // The tile waiting for its upload takes them, or the one drawn at the next upload
            if !self.restyle_waiting(id, node, read.styles, &places) {
                self.wait_for_upload(id, node, Arrival::Styles(ArrivedStyles { packed, places }));
            }

            return Ok(true);
        }

        let source = read.source.map(std::sync::Arc::from);

        Ok(self.tile_arrived(layers, (id, node), packed, source, places))
    }

    /// The labels of a tile alone (`VectorTileLabels::ask`), brought by labels task `task` of vector tile layer `id`,
    /// wait for the upload step, where they are placed; false, dropped, once they are no longer asked
    fn labels_arrived(&mut self, id: u32, task: u32, packed: Box<[u64]>) -> bool {
        let asked = self.labels.get(&id).and_then(|labels| labels.task_tile(task));
        let (Some(tile), Some(tasks)) = (asked, self.tasks.get(&id)) else {
            return false;
        };
        let source_tile = tasks.source_tile(tile);

        self.wait_for_upload(id, task, Arrival::Labels(ArrivedLabels { packed, source_tile }));

        true
    }

    /// Tile `node` of vector tile layer `id`, prepared, waits for its upload with its `source` tile's bytes if it
    /// brings them; false, dropped, when the layer no longer waits for it
    fn tile_arrived<T: Layer>(
        &mut self,
        layers: &Layers<T>,
        (id, node): (u32, u32),
        packed: Box<[u64]>,
        source: Option<std::sync::Arc<[u8]>>,
        places: Vec<f32>,
    ) -> bool {
        let awaited = layers
            .layer_of::<VectorLayer>(id)
            .filter(|layer| layer.streaming.awaits(node));
        let (Some(layer), Some(tasks)) = (awaited, self.tasks.get_mut(&id)) else {
            return false;
        };

        // Cut under a style changed since it was asked: restyled once there
        tasks.arrived(node);

        let source_tile = tasks.source_tile(layer.streaming.tree().key(node));

        self.wait_for_upload(
            id,
            node,
            Arrival::Tile(ArrivedTile {
                packed,
                source_tile,
                source,
                places,
                restyled: None,
            }),
        );

        true
    }

    /// `arrival`, for `node` of vector tile layer `id`, waits for its upload, in place of one of the same node waiting
    fn wait_for_upload(&mut self, id: u32, node: u32, arrival: Arrival) {
        self.arrived
            .retain(|waiting| (waiting.layer, waiting.node) != (id, node));
        self.arrived.push_back(Waiting {
            layer: id,
            node,
            arrival,
        });
    }

    /// New styles for the features of tile `node` of vector tile layer `id` if it waits for its upload (a style
    /// changed while it came), its patterns' places with them; whether it waits
    fn restyle_waiting(&mut self, id: u32, node: u32, styles: &[f32], places: &[f32]) -> bool {
        let waiting = self.arrived.iter_mut().find_map(|waiting| match &mut waiting.arrival {
            Arrival::Tile(tile) if (waiting.layer, waiting.node) == (id, node) => Some(tile),
            _ => None,
        });
        let Some(tile) = waiting else {
            return false;
        };

        tile.restyled = Some(styles.to_vec());
        tile.places = places.to_vec();

        true
    }

    /// The frame's upload step for the vector tiles (`isard_graphic_engine::renderer::frame::upload`), in frame
    /// `frame`: uploads the first tile come from its task, drawn by this frame (which streamed its tiles before their
    /// upload), its labels placed in the atlases of `images`; a tile cut without the source bytes it needs is asked for
    /// again, one malformed or past the GPU's limits told as `take_results` does and asked for again (by the host's
    /// clock). Whether others still wait
    pub fn upload_next<T: Layer>(
        &mut self,
        gpu: &dyn Gpu,
        layers: &mut Layers<T>,
        frame: u64,
        images: &mut LabelImages<'_>,
        host: &dyn LayerHost,
    ) -> bool {
        let Some(Waiting {
            layer: id,
            node,
            arrival,
        }) = self.arrived.pop_front()
        else {
            return false;
        };

        let mut labels = None;
        let installed = match arrival {
            Arrival::Labels(alone) => {
                self.place_labels_alone(id, node, &alone, images);

                return self.waiting();
            }
            Arrival::Styles(styles) => restyle_drawn(gpu, layers, (id, node), &styles),
            Arrival::Tile(tile) => {
                labels = self.place_tile_labels(layers, (id, node), &tile, images);

                upload(gpu, layers, (id, node), tile)
            }
        };

        match installed {
            Ok(Installed::Yes) => {
                if let Some(layer) = layers.layer_of_mut::<VectorLayer>(id) {
                    layer.streaming.show_loaded();
                    layer.show_drawn(frame);
                }
                if let (Some(labels), Some(kept)) = (labels, self.labels.get_mut(&id)) {
                    labels.keep_in(&mut kept.tiles);
                }
            }
            Ok(Installed::Dropped) => {}
            Ok(Installed::Again) => self.ask_again(layers, id, node, host.now()),
            Err(error) => {
                let now = host.now();

                self.tell_failure(id, now, &format!("isard: a vector tile not drawn: {error}"), host);
                self.ask_again(layers, id, node, now);
            }
        }

        self.waiting()
    }

    /// Whether vector tiles come from their tasks still wait for their upload (a frame asked for them)
    #[must_use]
    pub fn waiting(&self) -> bool {
        !self.arrived.is_empty()
    }

    /// Whether tiles are left to ask, their layers' last answers taken in after `stream` (`Streaming::needs_update`): a
    /// frame asked for them
    #[must_use]
    pub fn needs_update<T: Layer>(&self, layers: &Layers<T>) -> bool {
        self.streams.keys().any(|&id| {
            asks(layers, &self.labels, id)
                && layers
                    .layer_of::<VectorLayer>(id)
                    .is_some_and(|layer| layer.streaming.needs_update())
        })
    }

    /// Every tile of vector tile layer `id` is out of date: cut again, those drawn staying until their new cut is there
    fn cut_again<T: Layer>(&mut self, layers: &mut Layers<T>, id: u32) {
        // Those waiting for their upload were cut under the former style; uploaded, they would pass for the new cut
        self.arrived
            .retain(|waiting| waiting.layer != id || matches!(waiting.arrival, Arrival::Labels(_)));

        let (Some(stream), Some(layer)) = (self.streams.get_mut(&id), layers.layer_of_mut::<VectorLayer>(id)) else {
            return;
        };

        layer.streaming.invalidate();
        if let (Some(labels), Some(tasks)) = (self.labels.get_mut(&id), self.tasks.get_mut(&id)) {
            labels.ask_again(tasks);
        }
        stream.keep(layer.streaming.take_work());
    }

    /// The tiles of vector tile layer `id` kept out of view are let go: they would come back with the old style
    fn unload_out_of_view<T: Layer>(&mut self, layers: &mut Layers<T>, id: u32) {
        let (Some(stream), Some(layer)) = (self.streams.get_mut(&id), layers.layer_of_mut::<VectorLayer>(id)) else {
            return;
        };

        layer.streaming.unload_kept();
        stream.keep(layer.streaming.take_work());
    }
}

/// The rules of the style layers of vector tile layer `id`, in drawing order (`super::rules`)
fn set_rules<T: Layer>(layers: &mut Layers<T>, id: u32, rules: Vec<LayerRule>) {
    if let Some(layer) = layers.layer_of_mut::<VectorLayer>(id) {
        layer.set_rules(rules);
    }
}

/// The texels of the features of tile `key` of `layer`, as `isard_graphic_engine::renderer` packs their styles;
/// ignored if they are not the tile's features
fn set_texels(gpu: &dyn Gpu, layer: &mut VectorLayer, key: u32, texels: &[[f32; 4]]) {
    for features in layer.features(Some(key)) {
        FeatureTables::set_texels(features, gpu, texels);
    }
    if let Some(tile) = layer.streaming.content_mut(key) {
        // A feature's sixth texel starts with its zooms (`FEATURE_TEXELS`)
        tile.zoom_ranges = texels
            .as_chunks::<FEATURE_TEXELS>()
            .0
            .iter()
            .map(|feature| [feature[5][0], feature[5][1]])
            .collect();
    }
}

/// The features of tile `key` of vector tile layer `id` drawn with the styles a restyling task gave, if it is still
/// there
///
/// # Errors
///
/// The styles are malformed
fn restyle_drawn<T: Layer>(
    gpu: &dyn Gpu,
    layers: &mut Layers<T>,
    (id, key): (u32, u32),
    styles: &ArrivedStyles,
) -> Result<Installed, String> {
    let texels = style_texels(Packed::read(&styles.packed)?.styles, &styles.places)?;

    if let Some(layer) = layers.layer_of_mut::<VectorLayer>(id) {
        set_texels(gpu, layer, key, &texels);
    }

    Ok(Installed::Yes)
}

/// The texels of features' `styles`, their patterns at `places` in the icon atlas (five numbers each)
///
/// # Errors
///
/// The styles are malformed
fn style_texels(styles: &[f32], places: &[f32]) -> Result<Vec<[f32; 4]>, String> {
    feature_texels_of_floats(styles, places.as_chunks::<5>().0)
        .ok_or_else(|| "a vector tile's styles are malformed".to_owned())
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

    let Some(layer) = layers
        .layer_of_mut::<VectorLayer>(id)
        .filter(|layer| layer.streaming.awaits(key))
    else {
        return Ok(Installed::Dropped);
    };
    let layer_names = packed.layer_names()?;
    let styles = tile.restyled.as_deref().unwrap_or(packed.styles);
    let texels = style_texels(styles, &tile.places)?;
    let source_tile = tile.source_tile;
    let Some(source) = tile.source.or_else(|| layer.kept_source(source_tile)) else {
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

/// Whether vector tile layer `id` asks for tiles: it is shown (itself and its group), it masks a shown raster layer, or a
/// shown symbol layer has its labels. Hidden, it keeps the tiles it has
fn asks<T: Layer>(layers: &Layers<T>, labels: &BTreeMap<u32, VectorTileLabels>, id: u32) -> bool {
    layers.index_of(id).is_some() && layers.layer_of::<VectorLayer>(id).is_some_and(|layer| layer.shown)
        || masks_a_shown_layer(layers, id)
        || labels.get(&id).is_some_and(|labels| labels.shown(layers))
}

#[cfg(test)]
mod tests {
    use super::*;
    use isard_rhi::memory::Numbers;

    fn waiting(layer: u32, node: u32, arrival: Arrival) -> Waiting {
        Waiting { layer, node, arrival }
    }

    fn tile() -> Arrival {
        Arrival::Tile(ArrivedTile {
            packed: Box::default(),
            source_tile: [0; 3],
            source: None,
            places: Vec::new(),
            restyled: None,
        })
    }

    #[test]
    fn tiles_cut_under_a_former_style_are_not_uploaded_once_it_changed() {
        let gpu = Numbers::default();
        let mut layers = Layers::<VectorLayer>::default();
        let changed = layers.add(VectorLayer::new(&gpu));
        let other = layers.add(VectorLayer::new(&gpu));
        let mut loading = VectorTileLoading::default();

        loading.add(changed, LayerFailures::default());
        loading.add(other, LayerFailures::default());
        loading
            .arrived
            .extend([waiting(changed, 3, tile()), waiting(other, 3, tile())]);
        loading.cut_again(&mut layers, changed);

        let left: Vec<u32> = loading.arrived.iter().map(|waiting| waiting.layer).collect();

        assert_eq!(left, [other]);
    }

    #[test]
    fn a_hidden_layer_asks_for_its_tiles_while_a_symbol_layer_shows_its_labels() {
        let gpu = Numbers::default();
        let mut layers = Layers::<Box<dyn Layer>>::default();
        let mut vector = VectorLayer::new(&gpu);

        vector.shown = false;

        let id = layers.add(Box::new(vector));
        let symbols = layers.add(Box::new(crate::labels::layer::SymbolLayer::new(&gpu).unwrap()));
        let mut loading = VectorTileLoading::default();

        assert!(!asks(&layers, &loading.labels, id), "no labels");

        loading.show_labels_of(id, "[]");
        loading.set_labels(id, symbols, "");
        assert!(asks(&layers, &loading.labels, id));

        if let Some(symbols) = layers.layer_of_mut::<crate::labels::layer::SymbolLayer>(symbols) {
            symbols.labels.style.visible = false;
        }
        assert!(!asks(&layers, &loading.labels, id), "its labels hidden too");
    }

    #[test]
    fn a_layer_hidden_with_its_group_asks_for_nothing_nor_do_its_labels() {
        let gpu = Numbers::default();
        let mut layers = Layers::<Box<dyn Layer>>::default();
        let id = layers.add(Box::new(VectorLayer::new(&gpu)));
        let symbols = layers.add(Box::new(crate::labels::layer::SymbolLayer::new(&gpu).unwrap()));
        let mut loading = VectorTileLoading::default();

        loading.set_labels(id, symbols, "");
        layers.set_group_visible(id, false);
        assert!(asks(&layers, &loading.labels, id), "its labels are shown");

        layers.set_group_visible(symbols, false);
        assert!(!asks(&layers, &loading.labels, id));

        layers.set_group_visible(id, true);
        assert!(asks(&layers, &loading.labels, id));
    }

    #[test]
    fn a_tile_s_failure_is_told_once_until_a_tile_arrived_and_a_minute_passed() {
        let gpu = Numbers::default();
        let mut layers = Layers::<VectorLayer>::default();
        let id = layers.add(VectorLayer::new(&gpu));
        let mut loading = VectorTileLoading::default();

        loading.add(id, LayerFailures::default());
        assert!(loading.failed(&mut layers, id, 1, 0.0));
        assert!(!loading.failed(&mut layers, id, 2, 60_000.0));
    }
}
