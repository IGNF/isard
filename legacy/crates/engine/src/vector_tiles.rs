//! The tiles of a map's vector tile layers, streamed (`isard_graphic_engine::streaming`) over the tree of their source
//! (`isard_layers::vector_tiles::source`), the tree and its tiles held by the scene's layer (`VectorLayer::streaming`,
//! each tile the content of its node): at each frame, the tiles the view wants, those drawn while others load (the
//! others kept on the GPU), the tiles to download, to cancel and to let go (freed once handed to the tasks, after the
//! frame). After the frame the engine hands that work to the layer's `Tasks` (`isard_system::ports::tasks`: the page's
//! workers, native threads; `dispatch_vector_tile_tasks`), the layer's style broadcast to them once
//! (`set_vector_tile_layer`) and each task naming its tile and the style's version (`vector_tiles::task`). A change of
//! the style (`set_vector_property`) is broadcast as a new version, its tiles restyled by tasks of their styles alone
//! or cut again, as `isard_layers::vector_tiles::layer` says; each tile
//! comes back as its task ends (`take_vector_tile_results` natively, the page's call on the web:
//! `vector_tile_arrived`), uploaded at the next frames' upload step within their budget (`upload_next_vector_tile`), or failed
//! (`vector_tile_failed`) and asked for again after a pause.
//!
//! The layer's state (its style, its tasks: `isard_layers::vector_tiles::layer::VectorTileTasks`) is the domain's; what
//! is left here (the per-layer maps, the streams, the frame steps' loops, what the hosts ask: `VectorTileMap`) goes to
//! `isard-map` with slice 8 (`docs/contribute/target.md`).
//!
//! The camera's measure of a tile is `isard_map::camera::tiles::TileMeasure`.

use crate::api::{ArrivedTile, Installed};
use crate::map::LayerSlots;
use crate::map::Map;
use glam::{DMat4, DVec2};
use isard_graphic_engine::streaming::{RETRY_FIRST_MS, Work};
use isard_layers::labels::layer::{SymbolLayer, TiledLabels};
use isard_layers::labels::tile::in_atlases;
use isard_layers::maplibre_style::json::Json;
use isard_layers::maplibre_style::sprites::Sprite;
use isard_layers::vector_tiles::layer::{Group, Restyle, VectorTileLayer, VectorTileTasks};
use isard_layers::vector_tiles::mvt;
use isard_layers::vector_tiles::packed::Packed;
use isard_layers::vector_tiles::pick::PickedFeature;
use isard_layers::vector_tiles::source::{REFINE_PIXELS, VectorTileSource};
use isard_layers::xyz::host::RasterHost;
use isard_map::camera::View;
use isard_map::camera::tiles::{ReliefTops, StreamedTiles, TileMeasure};
use isard_map::camera::tiles::{key_tile, tile_key};
use isard_map::map::layer::Layer;
use isard_rhi::memory::Gpu;
use isard_scene::cartography::vectors::VectorLayer;
use isard_scene::cartography::vectors::tile::Tile;
use isard_system::Tasks;
use std::collections::HashMap;

/// A vector tile layer's streaming: its source, how far its tiles reach and what is left to do (its tree is the
/// scene layer's, `VectorLayer::streaming`)
pub struct VectorTileStream {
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
    #[must_use]
    pub fn new(source: VectorTileSource, reach: f64) -> Self {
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

    /// Brings its tiles to `view` at `now` (ms) in `frame`, while the camera `moving` or not, its scene layer drawing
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

/// The ids of the labels tasks start here (`VectorTileTasks::ask_labels`), past those of the tiles' nodes
const LABELS_TASKS: u32 = 1 << 31;

/// The labels of a vector tile layer (`VectorTileLayer::with_labels`): the symbol layer they show in, and each tile's
/// labels as it came, kept while the tile is (`isard_layers::labels::layer::TiledLabels`). The labels show from tiles
/// no deeper than the map's zoom (`TiledLabels::label_tiles`): those of a tile drawn, or else asked alone of a labels
/// task
#[derive(Default)]
pub struct VectorTileLabels {
    /// The symbol layer that shows them (`set_vector_tile_labels`; None: not said yet)
    symbols: Option<u32>,
    /// The prefix of its style's sprites' images among the map's (`VectorTileMap::add_sprite`)
    sprites: String,
    tiles: TiledLabels,
    /// The labels tasks in flight: the tile each asks the labels of, by the task's id
    asked: HashMap<u32, u64>,
    /// The id of the next labels task, past `LABELS_TASKS`
    next_task: u32,
    /// The tiles whose labels task failed, asked again from that time (ms)
    failed: HashMap<u64, f64>,
    /// The tiles drawn when the labels come alone were last let go (`TiledLabels::let_go_alone`)
    drawn: Vec<u64>,
}

impl VectorTileLabels {
    /// The labels of `label_tiles` (`TiledLabels::label_tiles` of the tiles `drawn`) not here asked of `tasks` (cut
    /// down to level `deepest`) at `now` (ms), the labels tasks no longer wanted cancelled, the labels come alone let go
    /// once no tile drawn lies in them
    fn ask(&mut self, (label_tiles, drawn): (&[u64], &[u64]), tasks: &mut VectorTileTasks, deepest: u8, now: f64) {
        if self.drawn != drawn {
            self.tiles.let_go_alone(drawn);
            self.drawn = drawn.to_vec();
        }
        self.asked.retain(|&task, tile| {
            let wanted = label_tiles.contains(tile);

            if !wanted {
                tasks.cancel(task);
            }

            wanted
        });
        self.failed.retain(|_, &mut at| at > now);

        let missing: Vec<u64> = self
            .tiles
            .missing(label_tiles)
            .filter(|tile| !self.failed.contains_key(tile) && !self.asked.values().any(|asked| asked == tile))
            .collect();

        for tile in missing {
            let task = LABELS_TASKS | self.next_task;

            if !tasks.ask_labels(task, tile, deepest) {
                return;
            }
            self.asked.insert(task, tile);
            self.next_task = (self.next_task + 1) % LABELS_TASKS;
        }
    }

    /// The labels tasks in flight cancelled and those of the labels come alone asked again (the tiles are cut again
    /// under a new style: those labels stay until their new ones come, as the tiles drawn do)
    fn ask_again(&mut self, tasks: &mut VectorTileTasks) {
        for (task, _) in self.asked.drain() {
            tasks.cancel(task);
        }
        self.failed.clear();
        self.tiles.alone_outdated();
    }
}

/// What a host asks of a map's vector tile layers, whatever draws the map (wgpu's engine, the native application on
/// Metal): implemented once, for `Map`. The layer's state lives in `isard_layers::vector_tiles::layer` (its style,
/// its tasks), its tiles in the scene's layer; the frame's steps call the rest (`take_vector_tile_results`,
/// `stream_vector_tiles`, `upload_next_vector_tile`, `dispatch_vector_tile_tasks`)
pub trait VectorTileMap {
    /// What the map holds its layers as (`Map`'s `L`)
    type Layer: ?Sized;

    /// Adds `layer`, an empty vector tile layer as the host draws it (the scene's `VectorLayer`, or wgpu's wrapping it
    /// with its lines' sorting); its id
    fn add_vector_tiles(&mut self, layer: Box<Self::Layer>) -> u32;

    /// Streams the tiles of vector tile layer `id` from `source`, `reach` center distances deep toward the horizon;
    /// called again, its source or reach changed (a quality), its tiles kept
    fn set_vector_tile_loading(&mut self, id: u32, source: VectorTileSource, reach: f64);

    /// Where the tiles of vector tile layer `id` are prepared from now on (the page's workers, native threads), the
    /// style set before broadcast to them
    fn set_vector_tile_tasks(&mut self, id: u32, host: Box<dyn Tasks>);

    /// A sprite of a vector basemap's style, as the host fetched its index and decoded its sheet: its images join the
    /// map's under `prefix` then their names in the style, each cut into the icon atlas the first time a label or a
    /// pattern shows it (`isard_layers::maplibre_style::sprites`)
    fn add_sprite(&mut self, prefix: &str, sprite: Sprite);

    /// The labels of vector tile layer `id` (its style's, `VectorTileLayer::with_labels`) shown in symbol layer
    /// `symbols`: the labels of its tiles drawn, joined each time they change (`show_vector_tile_labels`), their icons
    /// the map's sprite images named after `sprites` (the prefix given to `add_sprite`)
    fn set_vector_tile_labels(&mut self, id: u32, symbols: u32, sprites: &str);

    /// The style of vector tile layer `id` (`isard_layers::vector_tiles::layer`): the rules its style layers are drawn
    /// by, broadcast to its tasks, the tiles asked from now on cut under it; a style replacing another, its tiles are
    /// cut again
    ///
    /// # Errors
    ///
    /// A style layer is not drawn as vectors
    fn set_vector_tile_layer(&mut self, id: u32, layer: VectorTileLayer) -> Result<(), String>;

    /// The labels of the style vector tile layer `id` has (`VectorTileLayer::with_labels`), come after it (their sprites
    /// loaded meanwhile): its tiles stay, a labels task of each brings its labels; in place of other labels, its tiles
    /// are cut again. Nothing before its style is set
    fn set_vector_tile_label_style(&mut self, id: u32, labels: String);

    /// Property `name` of `group` of style layer `layer` of vector tile layer `id` set to `value` (`null`: its
    /// default), as MapLibre's `setPaintProperty` and `setLayoutProperty`: its rules changed, then, as the change asks
    /// (`Restyle`), its tiles' styles evaluated again (those kept out of view let go: they would come back with the
    /// former style) or its tiles cut again. Nothing before its style is set
    ///
    /// # Errors
    ///
    /// The layer draws no style layer `layer`
    fn set_vector_property(&mut self, id: u32, property: (Group, &str, &str), value: Json) -> Result<(), String>;

    /// Whether vector tiles are on their way: asked of their tasks (labels alone too), or come and not uploaded yet
    fn vector_tiles_loading(&self) -> bool;

    /// Feature `index` of tile `node` of vector tile layer `id` (a picking's answer): its sublayer, source layer and
    /// properties, read from the tile's source; None for a tile let go
    ///
    /// # Errors
    ///
    /// The source tile is malformed
    fn vector_feature(&mut self, id: u32, feature: (u32, u32)) -> Result<Option<(usize, PickedFeature)>, mvt::Error>;
}

impl<L: Layer + ?Sized, H: RasterHost, C: 'static> VectorTileMap for Map<L, H, C> {
    type Layer = L;

    fn add_vector_tiles(&mut self, layer: Box<L>) -> u32 {
        let id = self.map.layers.add(layer);

        self.vector_tasks.insert(id, VectorTileTasks::default());

        id
    }

    fn set_vector_tile_loading(&mut self, id: u32, source: VectorTileSource, reach: f64) {
        let stream = self
            .vector_tiles
            .entry(id)
            .or_insert_with(|| VectorTileStream::new(source, reach));

        // Another source: another tree, whose nodes would take the former tiles for theirs
        if stream.source != source {
            if let Some(layer) = self.map.layers.scene_layer_mut::<VectorLayer>(id) {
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
    }

    fn set_vector_tile_tasks(&mut self, id: u32, host: Box<dyn Tasks>) {
        if let Some(tasks) = self.vector_tasks.get_mut(&id) {
            tasks.set_host(host);
        }
    }

    fn add_sprite(&mut self, prefix: &str, sprite: Sprite) {
        self.sprites.add(prefix, &sprite.id, &sprite.index, sprite.sheet);
    }

    fn set_vector_tile_labels(&mut self, id: u32, symbols: u32, sprites: &str) {
        let labels = self.vector_labels.entry(id).or_default();

        labels.symbols = Some(symbols);
        sprites.clone_into(&mut labels.sprites);
    }

    fn set_vector_tile_layer(&mut self, id: u32, layer: VectorTileLayer) -> Result<(), String> {
        if let Some(labels) = layer.labels() {
            self.show_labels_of(id, labels);
        } else {
            // Its labels taken away (their symbol layer removed, the layer kept): no labels asked of its tasks any more
            self.vector_labels.remove(&id);
        }

        let Some(tasks) = self.vector_tasks.get_mut(&id) else {
            return Ok(());
        };

        let (rules, replaced) = tasks.set_layer(layer)?;

        self.set_vector_style_layers(id, rules);
        if replaced {
            self.forget_vector_tiles(id, true);
        }

        Ok(())
    }

    fn set_vector_tile_label_style(&mut self, id: u32, labels: String) {
        let Some(tasks) = self
            .vector_tasks
            .get_mut(&id)
            .filter(|tasks| tasks.max_zoom().is_some())
        else {
            return;
        };
        let replaced = tasks.set_labels(labels.clone());

        self.show_labels_of(id, &labels);
        if replaced {
            self.forget_vector_tiles(id, true);
        }
    }

    fn set_vector_property(&mut self, id: u32, property: (Group, &str, &str), value: Json) -> Result<(), String> {
        let Some(tasks) = self.vector_tasks.get_mut(&id) else {
            return Ok(());
        };
        let Some((restyle, rules)) = tasks.set_property(property, value)? else {
            return Ok(());
        };

        self.set_vector_style_layers(id, rules);
        match restyle {
            Restyle::Rules => {}
            Restyle::Styles => {
                self.forget_vector_tiles(id, false);

                // Those drawn and those waiting for their upload (those in flight are restyled as they come)
                let drawn = self
                    .layers
                    .scene_layer::<VectorLayer>(id)
                    .map(|layer| layer.drawn().to_vec())
                    .unwrap_or_default();
                let waiting = self
                    .arrived_vector_tiles
                    .iter()
                    .filter(|&&(l, n, _)| l == id && n < LABELS_TASKS)
                    .map(|&(_, n, _)| n);
                let nodes = drawn.into_iter().chain(waiting).collect();

                if let Some(tasks) = self.vector_tasks.get_mut(&id) {
                    tasks.restyle(nodes);
                }
            }
            Restyle::Recut => self.forget_vector_tiles(id, true),
        }

        Ok(())
    }

    fn vector_tiles_loading(&self) -> bool {
        !self.arrived_vector_tiles.is_empty()
            || self.vector_labels.values().any(|labels| !labels.asked.is_empty())
            || self.vector_tiles.keys().any(|&id| {
                self.map
                    .layers
                    .scene_layer::<VectorLayer>(id)
                    .is_some_and(|layer| layer.streaming.in_flight() > 0)
            })
    }

    fn vector_feature(
        &mut self,
        id: u32,
        (node, index): (u32, u32),
    ) -> Result<Option<(usize, PickedFeature)>, mvt::Error> {
        match self.map.layers.scene_layer_mut::<VectorLayer>(id) {
            Some(layer) => layer.feature(node, index),
            None => Ok(None),
        }
    }
}

impl<L: Layer + ?Sized, H: RasterHost, C: 'static> Map<L, H, C> {
    /// The tiles' labels of vector tile layer `id` shown by the zoom ranges of the style layers of `labels`
    /// (`VectorTileLayer::with_labels`); those of the same style the engine before kept (after a GPU loss) taken, at
    /// their places in the atlases moved with them
    fn show_labels_of(&mut self, id: u32, labels: &str) {
        let moved = self.moved_labels.iter().position(|(style, _)| style == labels);
        let entry = self.vector_labels.entry(id).or_default();

        if let Some(at) = moved {
            entry.tiles = self.moved_labels.swap_remove(at).1;
        }
        entry.tiles.set_zooms(labels);
    }

    /// The frame's last step for the vector tiles: hands the work of the last frames to each vector tile layer's
    /// tasks (`VectorTileTasks::dispatch`); the tasks of the layers removed go with them
    pub fn dispatch_vector_tile_tasks(&mut self) {
        self.vector_tasks
            .retain(|&id, _| self.map.layers.scene_layer::<VectorLayer>(id).is_some());
        self.vector_labels
            .retain(|&id, _| self.map.layers.scene_layer::<VectorLayer>(id).is_some());
        for (&id, tasks) in &mut self.vector_tasks {
            let (Some(stream), Some(layer)) = (
                self.vector_tiles.get_mut(&id),
                self.map.layers.scene_layer::<VectorLayer>(id),
            ) else {
                continue;
            };
            let tree = layer.streaming.tree();

            // The labels of the tiles let go go with them
            if let Some(labels) = self.vector_labels.get_mut(&id) {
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
    /// the web the page hands each over itself, `vector_tile_arrived`), waiting for their upload; those that failed
    /// asked for again after a pause
    pub fn take_vector_tile_results(&mut self, now: f64) {
        let finished: Vec<(u32, u32, isard_system::Output)> = self
            .vector_tasks
            .iter_mut()
            .flat_map(|(&id, tasks)| tasks.finished().into_iter().map(move |(node, out)| (id, node, out)))
            .collect();

        for (id, node, output) in finished {
            let arrived = output.and_then(|packed| self.vector_tile_arrived(id, node, packed, Vec::new()));

            if let Err(error) = arrived {
                isard_system::platform::warn(&format!("isard: a vector tile not prepared: {error}"));
                self.vector_tile_failed(id, node, now);
            }
        }
    }

    /// Brings every vector tile layer's tiles to `view` (the frame's) at `now` (ms), the camera `moving` or not; the
    /// time of the next frame needed though nothing changes (a request waiting for its turn, a retry), None if none
    pub fn stream_vector_tiles(&mut self, view: &View, moving: bool, now: f64) -> Option<f64> {
        let mut wake: Option<f64> = None;
        let tops = self.map.nav.relief_tops.clone();
        let frame = self.frame;
        let mut streams = std::mem::take(&mut self.vector_tiles);

        // Those of the layers removed go with them
        streams.retain(|&id, stream| {
            let Some(layer) = self.map.layers.scene_layer_mut::<VectorLayer>(id) else {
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
        if node >= LABELS_TASKS {
            if let Some(labels) = self.vector_labels.get_mut(&id)
                && let Some(tile) = labels.asked.remove(&node)
            {
                labels.failed.insert(tile, now + RETRY_FIRST_MS);
            }

            return;
        }
        if let Some(layer) = self.map.layers.scene_layer_mut::<VectorLayer>(id) {
            layer.streaming.failed(node, now);
        }
    }

    /// Whether tile `node` of vector tile layer `id` is awaited: its content is then uploaded
    /// (`upload_next_vector_tile`), else dropped (cancelled meanwhile)
    #[must_use]
    pub fn awaits_vector_tile(&self, id: u32, node: u32) -> bool {
        self.map
            .layers
            .scene_layer::<VectorLayer>(id)
            .is_some_and(|layer| layer.streaming.awaits(node))
    }

    /// Tile `node` of vector tile layer `id` as its task prepared it (`vector_tiles::task::run`, packed with its source
    /// tile's bytes if asked), its patterns' places in the icon atlas (five numbers each; none natively): uploaded by a
    /// coming frame within its budget (`upload_next_vector_tile`), in place of one of the same node still waiting; false,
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

        // A tile's labels alone (`VectorTileLabels::ask`), placed at the upload step; dropped once no longer asked
        if node >= LABELS_TASKS {
            let asked = self.vector_labels.get(&id).and_then(|labels| labels.asked.get(&node));
            let (Some(&tile), Some(tasks)) = (asked, self.vector_tasks.get(&id)) else {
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
        let key = self
            .layers
            .scene_layer::<VectorLayer>(id)
            .map(|layer| layer.streaming.tree().key(node));
        let source_tile = match (self.vector_tasks.get_mut(&id), key) {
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

    /// The frame's upload step for the vector tiles (`isard_graphic_engine::renderer::frame::upload`): uploads the
    /// first tile come from its task, drawn by this frame (which streamed its tiles before their upload); a tile cut
    /// without the source bytes it needs is asked for again, one malformed or past the GPU's limits reported and
    /// asked for again. Whether others still wait
    pub fn upload_next_vector_tile(&mut self, gpu: &dyn Gpu) -> bool {
        let Some((id, node, tile)) = self.arrived_vector_tiles.pop_front() else {
            return false;
        };

        if node >= LABELS_TASKS {
            let asked = self
                .vector_labels
                .get_mut(&id)
                .and_then(|labels| labels.asked.remove(&node));

            if let Some((key, (source, labels))) = asked.zip(self.placed_labels(id, &tile))
                && let Some(kept) = self.vector_labels.get_mut(&id)
            {
                kept.tiles.insert_alone(key, source, labels);
            }

            return self.vector_tiles_waiting();
        }

        let labels = self.arrived_labels(id, node, &tile);

        match self.upload_vector_tile(gpu, (id, node), tile) {
            Ok(Installed::Yes) => {
                if let Some(layer) = self.map.layers.scene_layer_mut::<VectorLayer>(id) {
                    layer.streaming.show_loaded();
                    layer.show_drawn(self.map.frame);
                }
                if let (Some((key, labels)), Some(kept)) = (labels, self.vector_labels.get_mut(&id)) {
                    match labels {
                        Some((source, labels)) => kept.tiles.insert(key, source, labels),
                        None => kept.tiles.cut_without_labels(key),
                    }
                }
            }
            Ok(Installed::Dropped) => {}
            Ok(Installed::Again) => self.vector_tile_failed(id, node, isard_system::platform::now()),
            Err(error) => {
                isard_system::platform::warn(&format!("isard: a vector tile not drawn: {error}"));
                self.vector_tile_failed(id, node, isard_system::platform::now());
            }
        }

        self.vector_tiles_waiting()
    }

    /// The labels of `tile`, tile `node` of vector tile layer `id`, if the layer has some, their glyphs and icons placed
    /// in the atlases: the tile's key, then its source tile's and its labels, None come without them
    /// (`Packed::labels_later`: a labels task of the tile brings them). None for a tile restyled (its labels kept)
    fn arrived_labels(
        &mut self,
        id: u32,
        node: u32,
        tile: &ArrivedTile,
    ) -> Option<(u64, Option<(u64, isard_layers::labels::tile::TileLabels)>)> {
        self.vector_labels.get(&id)?;

        let key = self
            .map
            .layers
            .scene_layer::<VectorLayer>(id)?
            .streaming
            .tree()
            .key(node);

        if Packed::read(&tile.packed).ok()?.labels_later {
            return Some((key, None));
        }

        Some((key, Some(self.placed_labels(id, tile)?)))
    }

    /// The labels `tile` carries, their glyphs and icons placed in the atlases, with the key of its source tile; None for
    /// a tile restyled
    fn placed_labels(&mut self, id: u32, tile: &ArrivedTile) -> Option<(u64, isard_layers::labels::tile::TileLabels)> {
        let read = Packed::read(&tile.packed).ok().filter(|read| !read.restyled)?;
        let [sz, sx, sy] = tile.source.0;
        let mut labels = read.labels();
        // Its icons cut from their sprites' sheets into the icon atlas, those not there yet
        let prefix = self.vector_labels.get(&id).map_or("", |kept| kept.sprites.as_str());
        let icon_places = self
            .sprites
            .icon_places(prefix, &labels.icons, &mut self.map.atlases.icons);

        in_atlases(
            &mut labels.quads,
            (&labels.fonts, &labels.glyphs, &labels.bitmaps),
            (&labels.label_icons, &icon_places),
            &mut self.map.atlases.glyphs,
        );
        // Placed: their glyphs' bitmaps are the atlas's now
        labels.bitmaps = Vec::new();

        Some((tile_key(u8::try_from(sz).unwrap_or(u8::MAX), sx, sy), labels))
    }

    /// The frame's step for the vector tiles' labels, before its draw: each vector tile layer with labels gives its
    /// symbol layer the labels of its tiles drawn, each drawn deeper than the map's zoom giving way to its tile at that
    /// level (`TiledLabels::label_tiles`, whose labels not here are asked alone, `VectorTileLabels::ask`), joined
    /// (`TiledLabels::joined`) when they or the style layers the map's zoom shows changed
    ///
    /// # Errors
    ///
    /// The labels need a table past the GPU's largest texture (the symbol layer keeps its labels)
    pub fn show_vector_tile_labels(&mut self, gpu: &dyn Gpu) -> Result<(), String> {
        let mut joined = Vec::new();
        // The style layers' zoom ranges are judged by the map's zoom, not by their tiles'
        let zoom = self.map.nav.camera.zoom;
        let now = isard_system::platform::now();

        for (&id, labels) in &mut self.vector_labels {
            let (Some(symbols), Some(layer), Some(stream), Some(tasks)) = (
                labels.symbols,
                self.map.layers.scene_layer::<VectorLayer>(id),
                self.vector_tiles.get(&id),
                self.vector_tasks.get_mut(&id),
            ) else {
                continue;
            };
            let tree = layer.streaming.tree();
            let drawn: Vec<u64> = layer.drawn().iter().map(|&node| tree.key(node)).collect();
            // The map's zoom floored, within the source's levels
            #[expect(
                clippy::cast_possible_truncation,
                clippy::cast_sign_loss,
                reason = "clamped to a level"
            )]
            let level = zoom.floor().clamp(0.0, f64::from(stream.source.deepest)) as u8;
            let source_level = tasks.max_zoom().unwrap_or(u8::MAX);
            let label_tiles = TiledLabels::label_tiles(&drawn, level.max(stream.source.first_level), source_level);

            labels.ask((&label_tiles, &drawn), tasks, stream.source.deepest, now);
            if let Some(list) = labels.tiles.joined(&label_tiles, zoom) {
                joined.push((symbols, list));
            }
        }
        for (symbols, list) in joined {
            if let Some(layer) = self.map.layers.scene_layer_mut::<SymbolLayer>(symbols) {
                layer.set_labels(
                    gpu,
                    (&list.anchors, &list.boxes, &list.styles),
                    &list.quads,
                    &list.paths,
                )?;
            }
        }

        Ok(())
    }

    /// The tiles' labels of every vector tile layer, by the labels' style, taken for the engine made in this one's
    /// place with the atlases their quads point into (after a GPU loss): `moved_labels` there
    pub fn take_tile_labels(&mut self) -> Vec<(String, TiledLabels)> {
        let tasks = &self.vector_tasks;

        std::mem::take(&mut self.vector_labels)
            .into_iter()
            .filter_map(|(id, labels)| Some((tasks.get(&id)?.labels()?.to_owned(), labels.tiles)))
            .collect()
    }

    /// Whether vector tiles come from their tasks still wait for their upload (a frame asked for them)
    #[must_use]
    pub fn vector_tiles_waiting(&self) -> bool {
        !self.arrived_vector_tiles.is_empty()
    }

    /// The tiles of vector tile layer `id` are out of date: all of them (`all`: cut again; those drawn stay until
    /// their new cut is there), or those kept out of view only (restyled: they would come back with the old style)
    fn forget_vector_tiles(&mut self, id: u32, all: bool) {
        if let (Some(stream), Some(layer)) = (
            self.vector_tiles.get_mut(&id),
            self.map.layers.scene_layer_mut::<VectorLayer>(id),
        ) {
            if all {
                layer.streaming.invalidate();
                if let (Some(labels), Some(tasks)) = (self.vector_labels.get_mut(&id), self.vector_tasks.get_mut(&id)) {
                    labels.ask_again(tasks);
                }
            } else {
                layer.streaming.unload_kept();
            }
            stream.keep(layer.streaming.take_work());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use isard_graphic_engine::streaming::Streaming;
    use isard_map::camera::Camera;
    use isard_map::camera::tiles::TileId;
    use isard_scene::cartography::vectors::KEPT_BYTES;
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
