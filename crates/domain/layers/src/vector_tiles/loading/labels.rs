//! The labels of a map's vector tile layers: each layer's tiles' labels as they came, kept while the tile is, shown in
//! the symbol layer the application named; the labels of a tile not drawn at the map's zoom asked alone of a labels
//! task. The steps `VectorTileLoading` runs for them.

use super::{ArrivedLabels, ArrivedTile, LoadedLayer, VectorTileLoading, VectorTileTasks};
use crate::labels::layer::{SymbolLayer, TiledLabels};
use crate::labels::tile::{TileLabels, in_atlases};
use crate::maplibre_style::sprites::Sprites;
use crate::vector_tiles::drawn::VectorLayer;
use crate::vector_tiles::packed::Packed;
use isard_graphic_engine::renderer::glyph_atlas::Atlases;
use isard_graphic_engine::streaming::retry_pause;
use isard_map::camera::tiles::tile_key;
use isard_map::map::layer::Layer;
use isard_map::map::layers::Layers;
use isard_rhi::memory::Gpu;
use std::collections::HashMap;

/// Where a tile's labels find their images: the map's sprites (a style's icons, cut into the icon atlas the first time
/// a label shows one) and its atlases (the glyphs, the icons)
pub struct LabelImages<'a> {
    /// The images of the styles' sprites, by name
    pub sprites: &'a mut Sprites,
    /// The glyph atlas and the icon atlas
    pub atlases: &'a mut Atlases,
}

/// The zoom and the time the tiles' labels are shown at
#[derive(Clone, Copy, Debug)]
pub struct LabelsAt {
    /// The map's zoom: the zoom ranges of the style layers are judged by it, not by the tiles'
    pub zoom: f64,
    /// The host's clock (ms)
    pub now: f64,
}

/// The ids of the labels tasks start here (`VectorTileTasks::ask_labels`), past those of the tiles' nodes
pub(super) const LABELS_TASKS: u32 = 1 << 31;

/// The labels of a vector tile layer (`VectorTileLayer::with_labels`): the symbol layer they show in, and each tile's
/// labels as it came, kept while the tile is (`crate::labels::layer::TiledLabels`). The labels show from tiles
/// no deeper than the map's zoom (`TiledLabels::label_tiles`): those of a tile drawn, or else asked alone of a labels
/// task
#[derive(Default)]
pub struct VectorTileLabels {
    /// The symbol layer that shows them (`VectorTileLoading::set_labels`; None: not said yet)
    symbols: Option<u32>,
    /// The prefix of its style's sprites' images among the map's (`Sprites::add`)
    sprites: String,
    pub(super) tiles: TiledLabels,
    /// The labels tasks in flight: the tile each asks the labels of, by the task's id
    asked: HashMap<u32, u64>,
    /// The id of the next labels task, past `LABELS_TASKS`
    next_task: u32,
    /// The tiles whose labels task failed, until their labels come or are no longer wanted
    failed: HashMap<u64, Failed>,
    /// The tiles drawn when the labels come alone were last let go (`TiledLabels::let_go_alone`)
    drawn: Vec<u64>,
}

/// Labels whose task failed
#[derive(Clone, Copy, Debug)]
struct Failed {
    /// How many times in a row
    times: u32,
    /// When they are asked for again (ms)
    again: f64,
}

impl VectorTileLabels {
    /// Whether the symbol layer that shows them is itself shown, and its group
    pub(super) fn shown<T: Layer>(&self, layers: &Layers<T>) -> bool {
        self.symbols
            .filter(|&id| layers.index_of(id).is_some())
            .and_then(|id| layers.layer_of::<SymbolLayer>(id))
            .is_some_and(|layer| layer.labels.style.visible)
    }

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
        self.failed.retain(|tile, _| label_tiles.contains(tile));

        let missing: Vec<u64> = self
            .tiles
            .missing(label_tiles)
            .filter(|tile| {
                self.failed.get(tile).is_none_or(|failed| failed.again <= now)
                    && !self.asked.values().any(|asked| asked == tile)
            })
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
    pub(super) fn ask_again(&mut self, tasks: &mut VectorTileTasks) {
        for (task, _) in self.asked.drain() {
            tasks.cancel(task);
        }
        self.failed.clear();
        self.tiles.alone_outdated();
    }

    /// Whether labels tasks are in flight
    pub(super) fn asked(&self) -> bool {
        !self.asked.is_empty()
    }

    /// The tile labels task `task` asks the labels of, while it is awaited
    pub(super) fn task_tile(&self, task: u32) -> Option<u64> {
        self.asked.get(&task).copied()
    }

    /// Labels task `task` failed at `now` (ms): its tile's labels are asked again after a pause, longer at each failure
    /// in a row (`retry_pause`)
    pub(super) fn task_failed(&mut self, task: u32, now: f64) {
        if let Some(tile) = self.asked.remove(&task) {
            let before = self.failed.get(&tile).map_or(0, |failed| failed.times);

            self.failed.insert(
                tile,
                Failed {
                    times: before + 1,
                    again: now + retry_pause(before),
                },
            );
        }
    }

    /// When the next labels that failed are to be asked for again, after `now` (ms): a frame is needed then, though
    /// nothing changes
    pub(super) fn retry_at(&self, now: f64) -> Option<f64> {
        self.failed
            .values()
            .map(|failed| failed.again)
            .filter(|&at| at > now)
            .reduce(f64::min)
    }
}

impl VectorTileLoading {
    /// The labels of vector tile layer `id`, if its style has some
    pub(super) fn labels_mut(&mut self, id: u32) -> Option<&mut VectorTileLabels> {
        self.loaded.get_mut(&id)?.labels.as_mut()
    }

    /// The labels of vector tile layer `id` (its style's, `VectorTileLayer::with_labels`) shown in symbol layer
    /// `symbols`: the labels of its tiles drawn, joined each time they change (`show_labels`), their icons the map's
    /// sprite images named after `sprites` (the prefix given to `Sprites::add`). Nothing for a layer never added or
    /// removed
    pub fn set_labels(&mut self, id: u32, symbols: u32, sprites: &str) {
        let Some(loaded) = self.loaded.get_mut(&id) else {
            return;
        };
        let labels = loaded.labels.get_or_insert_default();

        labels.symbols = Some(symbols);
        sprites.clone_into(&mut labels.sprites);
    }

    /// The labels of the style vector tile layer `id` has (`VectorTileLayer::with_labels`), come after it (their sprites
    /// loaded meanwhile): its tiles stay, a labels task of each brings its labels; in place of other labels, its tiles
    /// are cut again. Nothing before its style is set
    pub fn set_label_style<T: Layer>(&mut self, layers: &mut Layers<T>, id: u32, labels: &str) {
        let styled = |loaded: &&mut LoadedLayer| loaded.tasks.max_zoom().is_some();
        let Some(loaded) = self.loaded.get_mut(&id).filter(styled) else {
            return;
        };
        let replaced = loaded.tasks.set_labels(labels.to_owned());

        self.show_labels_of(id, labels);
        if replaced {
            self.cut_again(layers, id);
        }
    }

    /// The tiles' labels of vector tile layer `id` shown by the zoom ranges of the style layers of `labels`
    /// (`VectorTileLayer::with_labels`); those of the same style the engine before kept (after a GPU loss) taken, at
    /// their places in the atlases moved with them
    pub(super) fn show_labels_of(&mut self, id: u32, labels: &str) {
        let Some(loaded) = self.loaded.get_mut(&id) else {
            return;
        };
        let moved = self.moved_labels.iter().position(|(style, _)| style == labels);
        let entry = loaded.labels.get_or_insert_default();

        if let Some(at) = moved {
            (_, entry.tiles) = self.moved_labels.swap_remove(at);
        }
        entry.tiles.set_zooms(labels);
    }

    /// The labels labels task `task` of vector tile layer `id` brought, placed in the atlases of `images` and kept as
    /// labels come alone; dropped when the task is no longer awaited
    pub(super) fn place_labels_alone(
        &mut self,
        id: u32,
        task: u32,
        alone: &ArrivedLabels,
        images: &mut LabelImages<'_>,
    ) {
        let Some(kept) = self.labels_mut(id) else {
            return;
        };
        let Some(key) = kept.asked.remove(&task) else {
            return;
        };

        kept.failed.remove(&key);
        if let Ok(read) = Packed::read(&alone.packed) {
            let labels = placed_labels(&kept.sprites, &read, images);

            kept.tiles.insert_alone(key, source_key(alone.source_tile), labels);
        }
    }

    /// The labels of `tile`, tile `node` of vector tile layer `id`, if the layer has some, their glyphs and icons placed
    /// in the atlases of `images`
    pub(super) fn place_tile_labels<T: Layer>(
        &self,
        layers: &Layers<T>,
        (id, node): (u32, u32),
        tile: &ArrivedTile,
        images: &mut LabelImages<'_>,
    ) -> Option<PlacedLabels> {
        let kept = self.loaded.get(&id)?.labels.as_ref()?;
        let key = layers.layer_of::<VectorLayer>(id)?.streaming.tree().key(node);

        let read = Packed::read(&tile.packed).ok()?;
        let labels = (!read.labels_later).then(|| placed_labels(&kept.sprites, &read, images));

        Some(PlacedLabels {
            tile: key,
            source_tile: source_key(tile.source_tile),
            labels,
        })
    }

    /// The frame's step for the vector tiles' labels, before its draw: each vector tile layer with labels gives its
    /// symbol layer the labels of its tiles drawn, each drawn deeper than the map's zoom giving way to its tile at that
    /// level (`TiledLabels::label_tiles`, whose labels not here are asked alone, `VectorTileLabels::ask`), joined
    /// (`TiledLabels::joined`) when they or the style layers the map's zoom shows changed (the style layers' zoom
    /// ranges are judged by the map's zoom, not by their tiles'). Hidden labels ask for nothing and stay as they are
    ///
    /// # Errors
    ///
    /// The labels of a layer need a table past the GPU's largest texture (its symbol layer keeps those it had, the
    /// other layers take theirs); the first of them is told
    pub fn show_labels<T: Layer>(&mut self, gpu: &dyn Gpu, layers: &mut Layers<T>, at: LabelsAt) -> Result<(), String> {
        let mut joined = Vec::new();

        for (&id, loaded) in &mut self.loaded {
            let LoadedLayer {
                stream, tasks, labels, ..
            } = loaded;
            let (Some(labels), Some(stream), Some(layer)) = (labels, stream, layers.layer_of::<VectorLayer>(id)) else {
                continue;
            };
            let Some(symbols) = labels.symbols.filter(|_| labels.shown(layers)) else {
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
            let level = at.zoom.floor().clamp(0.0, f64::from(stream.source.deepest)) as u8;
            let source_level = tasks.max_zoom().unwrap_or(u8::MAX);
            let label_tiles = TiledLabels::label_tiles(&drawn, level, source_level);

            labels.ask((&label_tiles, &drawn), tasks, stream.source.deepest, at.now);
            if let Some(list) = labels.tiles.joined(&label_tiles, at.zoom) {
                joined.push((symbols, list));
            }
        }

        let mut shown = Ok(());

        for (symbols, list) in joined {
            if let Some(layer) = layers.layer_of_mut::<SymbolLayer>(symbols) {
                shown = shown.and(layer.set_labels(
                    gpu,
                    (&list.anchors, &list.boxes, &list.styles),
                    &list.quads,
                    &list.paths,
                ));
            }
        }

        shown
    }

    /// The tiles' labels of every vector tile layer, by the labels' style, taken for the engine made in this one's
    /// place with the atlases their quads point into (after a GPU loss): `moved_labels` there
    pub fn take_tile_labels(&mut self) -> Vec<(String, TiledLabels)> {
        self.loaded
            .values_mut()
            .filter_map(|loaded| {
                let labels = loaded.labels.take()?;

                Some((loaded.tasks.labels()?.to_owned(), labels.tiles))
            })
            .collect()
    }
}

/// A tile's labels placed in the atlases, kept once the tile is on the GPU (`keep_in`)
pub(super) struct PlacedLabels {
    /// The tile's key
    tile: u64,
    /// The key of the source tile it was cut from
    source_tile: u64,
    /// None: the tile came without them, a labels task of it brings them (`Packed::labels_later`)
    labels: Option<TileLabels>,
}

impl PlacedLabels {
    /// Keeps them among a layer's `tiles`
    pub(super) fn keep_in(self, tiles: &mut TiledLabels) {
        match self.labels {
            Some(labels) => tiles.insert(self.tile, self.source_tile, labels),
            None => tiles.cut_without_labels(self.tile),
        }
    }
}

/// The key of a source tile (level, column, row)
fn source_key([z, x, y]: [u32; 3]) -> u64 {
    tile_key(u8::try_from(z).unwrap_or(u8::MAX), x, y)
}

/// The labels the packed tile `read` carries, their glyphs and icons placed in the atlases of `images` (its icons the
/// sprite images named after `prefix`)
fn placed_labels(prefix: &str, read: &Packed<'_>, images: &mut LabelImages<'_>) -> TileLabels {
    let mut labels = read.labels();
    // Its icons cut from their sprites' sheets into the icon atlas, those not there yet
    let icon_places = images
        .sprites
        .icon_places(prefix, &labels.icons, &mut images.atlases.icons);

    in_atlases(
        &mut labels.quads,
        (&labels.fonts, &labels.glyphs, &labels.bitmaps),
        (&labels.label_icons, &icon_places),
        &mut images.atlases.glyphs,
    );
    // Placed: their glyphs' bitmaps are the atlas's now
    labels.bitmaps = Vec::new();

    labels
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::vector_tiles::source::VectorTileSource;
    use isard_map::map::failures::LayerFailures;
    use isard_rhi::memory::Numbers;

    /// The labels of tile `tile` asked for, then their task failed at `now` (ms)
    fn fail(labels: &mut VectorTileLabels, tile: u64, now: f64) {
        labels.asked.insert(LABELS_TASKS, tile);
        labels.task_failed(LABELS_TASKS, now);
    }

    #[test]
    fn labels_that_failed_say_when_a_frame_is_to_ask_for_them_again() {
        let mut labels = VectorTileLabels::default();

        assert_eq!(labels.retry_at(0.0), None);

        fail(&mut labels, 7, 500.0);
        fail(&mut labels, 8, 200.0);

        // The first due, then the other
        assert_eq!(labels.retry_at(1000.0), Some(1200.0));
        assert_eq!(labels.retry_at(1200.0), Some(1500.0));
        // Both asked for by the frames drawn then
        assert_eq!(labels.retry_at(1500.0), None);
    }

    #[test]
    fn labels_that_keep_failing_are_asked_for_less_and_less_often() {
        let mut labels = VectorTileLabels::default();

        fail(&mut labels, 7, 0.0);
        assert_eq!(labels.retry_at(0.0), Some(1000.0));
        fail(&mut labels, 7, 1000.0);
        assert_eq!(labels.retry_at(1000.0), Some(3000.0));
        fail(&mut labels, 7, 3000.0);
        assert_eq!(labels.retry_at(3000.0), Some(7000.0));
    }

    #[test]
    fn hidden_labels_are_left_as_they_are_until_shown_again() {
        let gpu = Numbers::default();
        let mut layers = Layers::<Box<dyn Layer>>::default();
        let vector = layers.add(Box::new(VectorLayer::new(&gpu)));
        let symbols = layers.add(Box::new(SymbolLayer::new(&gpu).unwrap()));
        let mut loading = VectorTileLoading::default();

        loading.add(vector, LayerFailures::default());
        loading.set_source(&mut layers, vector, VectorTileSource::new(14), 1.0);
        loading.set_labels(vector, symbols, "");
        // Asked for a tile that is no longer drawn
        loading.labels_mut(vector).unwrap().asked.insert(LABELS_TASKS, 7);

        let mut asked_after_a_frame = |layers: &mut Layers<Box<dyn Layer>>| {
            loading
                .show_labels(&gpu, layers, LabelsAt { zoom: 3.0, now: 0.0 })
                .unwrap();

            loading.loading(layers)
        };

        layers.set_group_visible(symbols, false);
        assert!(asked_after_a_frame(&mut layers));

        layers.set_group_visible(symbols, true);
        assert!(!asked_after_a_frame(&mut layers));
    }
}
