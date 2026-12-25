//! A vector tile layer's style as the application set it and changed it (`setPaintProperty`, `setLayoutProperty`), and
//! what each change asks of its tiles: their rules alone, their features' styles evaluated again (a task per tile, its
//! geometry kept), or the tiles cut again. Its tasks (`VectorTileTasks`): where its tiles are prepared (the `Tasks`
//! port), the style broadcast to them under a version, the tiles asked, cancelled, let go and restyled. The engine
//! holds one `VectorTileTasks` per layer, hands it each frame's work and does what each change answers.

use super::rules::rules;
use super::source::source_tile;
use super::task::{TaskStyle, VectorTileTask};
use crate::city::RoofMode;
use crate::maplibre_style::json::Json;
use crate::maplibre_style::load::LoadedStyle;
use crate::maplibre_style::sprites::{Sprite, sprites_json};
use isard_data::style::layer::LayerRule;
use isard_graphic_engine::streaming::Work;
use isard_map::camera::tiles::tile_key;
use isard_system::{Output, Priority, Task, Tasks};
use std::collections::HashMap;

/// What a change of a style layer's property asks of the layer's tiles
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Restyle {
    /// Their rules alone (a visibility, dashes), which the engine follows at each frame: the tiles stay as they are
    Rules,
    /// Their features' styles evaluated again, tile by tile, their geometry kept
    Styles,
    /// The tiles cut again: an outline added or taken away is a feature more or less in each
    Recut,
}

/// The properties of a style layer a change is among
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Group {
    /// Its `paint` properties
    Paint,
    /// Its `layout` properties
    Layout,
}

impl Group {
    /// Its key in a style layer's JSON
    fn key(self) -> &'static str {
        match self {
            Self::Paint => "paint",
            Self::Layout => "layout",
        }
    }
}

/// A vector tile layer's style: the style layers it draws, as the application changed them, and what its tiles are
/// cut from and how
#[derive(Debug)]
pub struct VectorTileLayer {
    /// The style layers drawn, in order (the tiles' sublayers)
    layers: Vec<Json>,
    /// Per style layer, whether its lines glow at night; empty: the streets (`rules::is_street`)
    lit: Vec<u8>,
    /// The source's tile URL (`{z}`, `{x}`, `{y}`)
    tiles: String,
    /// The source's deepest level
    max_zoom: u8,
    /// How its buildings' roofs are made
    roofs: RoofMode,
    /// Its tiles' labels, if it has some (`with_labels`)
    labels: Option<String>,
}

impl VectorTileLayer {
    /// The style of a layer drawing `layers` (a style's `layers` array as JSON text, each drawn as vectors), whose
    /// lines glow at night as `lit` says (`rules::rules`), its tiles cut from `tiles` (the source's tile URL and
    /// deepest level), their buildings' roofs made as `roofs` says
    ///
    /// # Errors
    ///
    /// The text is not a JSON array of style layers drawn as vectors, or `lit` neither empty nor a number per layer
    pub fn new(layers: &str, lit: &[u8], (tiles, max_zoom): (&str, u8), roofs: RoofMode) -> Result<Self, String> {
        let json = Json::parse(layers).map_err(|e| format!("the style layers are not JSON (byte {})", e.at))?;
        let Json::Array(layers) = json else {
            return Err("the style layers are not an array".to_owned());
        };
        let layer = Self {
            layers,
            lit: lit.to_vec(),
            tiles: tiles.to_owned(),
            max_zoom,
            roofs,
            labels: None,
        };

        layer.rules()?;

        Ok(layer)
    }

    /// The style of a layer drawing the style layers of `loaded` that `keep` keeps (as the SDK's `vectors({ layers })`),
    /// its streets glowing at night, its tiles cut from the style's vector source, their roofs made as `roofs` says
    ///
    /// # Errors
    ///
    /// A style layer kept is not drawn as vectors
    pub fn of_style(loaded: &LoadedStyle, keep: impl Fn(&Json) -> bool, roofs: RoofMode) -> Result<Self, String> {
        let layers: Vec<String> = loaded
            .style
            .get("layers")
            .and_then(Json::as_array)
            .into_iter()
            .flatten()
            .filter(|layer| keep(layer))
            .map(Json::to_string)
            .collect();

        Self::new(
            &format!("[{}]", layers.join(",")),
            &[],
            (&loaded.tiles, loaded.max_zoom),
            roofs,
        )
    }

    /// The layer with its tiles' labels: `labels`, a JSON object of the style's `symbol` and `fill-extrusion` layers
    /// (`layers`, numbered as in the style), its `glyphs` URL, its sprites' ids and indexes (`sprites`) and whether a label in a
    /// building stands on its roof (`roofs`), as the tasks read it (`TaskStyle::read`). Each tile's task then gives its
    /// labels with its geometry, the tile decoded once for both, as `MapLibre` builds all the style layers of a source's
    /// tile in one pass
    #[must_use]
    pub fn with_labels(self, labels: String) -> Self {
        Self {
            labels: Some(labels),
            ..self
        }
    }

    /// The layer with the labels of `loaded`'s `symbol` layers that `keep` keeps, from its glyphs and its `sprites` as
    /// the host loaded them (`maplibre_style::sprites::load_sprites`), a label in a building on its roof when `roofs`
    #[must_use]
    pub fn with_style_labels(
        self,
        loaded: &LoadedStyle,
        keep: impl Fn(&Json) -> bool,
        sprites: &[Sprite],
        roofs: bool,
    ) -> Self {
        let layers: Vec<String> = loaded
            .style
            .get("layers")
            .and_then(Json::as_array)
            .into_iter()
            .flatten()
            .filter(|layer| match layer.get("type").and_then(Json::as_str) {
                Some("symbol") => keep(layer),
                Some("fill-extrusion") => true,
                _ => false,
            })
            .map(Json::to_string)
            .collect();
        let glyphs = loaded.style.get("glyphs").cloned().unwrap_or(Json::Null);

        self.with_labels(format!(
            r#"{{"glyphs":{glyphs},"roofs":{roofs},"layers":[{}],"sprites":{}}}"#,
            layers.join(","),
            sprites_json(sprites)
        ))
    }

    /// Whether it is `former` with labels, `former` having none: the same tiles drawn the same way, their labels more
    #[must_use]
    pub fn gives_labels_to(&self, former: &Self) -> bool {
        former.labels.is_none()
            && self.labels.is_some()
            && self.layers == former.layers
            && self.lit == former.lit
            && self.tiles == former.tiles
            && self.max_zoom == former.max_zoom
            && self.roofs == former.roofs
    }

    /// Its tiles' labels as `with_labels` was given them, None without
    #[must_use]
    pub fn labels(&self) -> Option<&str> {
        self.labels.as_deref()
    }

    /// The first level whose tiles hold something it draws: the least `minzoom` of its style layers (0 if one has none)
    #[must_use]
    pub fn first_level(&self) -> u8 {
        self.layers
            .iter()
            .map(|layer| {
                layer
                    .get("minzoom")
                    .and_then(Json::as_f64)
                    .map_or(0, |zoom| zoom.floor().clamp(0.0, 24.0) as u8)
            })
            .min()
            .unwrap_or(0)
    }

    /// The source's deepest level: a tile past it is cut from its tile there
    #[must_use]
    pub fn max_zoom(&self) -> u8 {
        self.max_zoom
    }

    /// The rules its style layers are drawn by, in order
    ///
    /// # Errors
    ///
    /// A style layer is not drawn as vectors (checked by `new`: never afterwards)
    pub fn rules(&self) -> Result<Vec<LayerRule>, String> {
        rules(&self.layers, &self.lit)
    }

    /// The style its tiles are cut under, as broadcast to their tasks (`TaskStyle::to_json`)
    #[must_use]
    pub fn task_style(&self) -> String {
        let layers = Json::Array(self.layers.clone()).to_string();
        let json = TaskStyle::to_json(&layers, &self.tiles, self.max_zoom, self.roofs);

        match &self.labels {
            Some(labels) => format!(r#"{},"labels":{labels}}}"#, json.strip_suffix('}').unwrap_or(&json)),
            None => json,
        }
    }

    /// Property `name` of `group` of style layer `id` set to `value` (MapLibre's `setPaintProperty`,
    /// `setLayoutProperty`; `null`: back to its default); what that asks of the tiles
    ///
    /// # Errors
    ///
    /// The layer draws no style layer `id`
    pub fn set_property(&mut self, group: Group, id: &str, name: &str, value: Json) -> Result<Restyle, String> {
        let layer = self
            .layers
            .iter_mut()
            .find(|layer| layer.get("id").and_then(Json::as_str) == Some(id))
            .ok_or_else(|| format!("no style layer \"{id}\" drawn"))?;
        let properties = layer.get(group.key()).cloned().unwrap_or(Json::Object(Vec::new()));
        let properties = if value == Json::Null {
            without(&properties, name)
        } else {
            with(&properties, name, value)
        };

        *layer = with(layer, group.key(), properties);

        Ok(match (group, name) {
            (Group::Layout, "visibility") | (Group::Paint, "line-dasharray") => Restyle::Rules,
            (Group::Paint, "fill-outline-color" | "fill-antialias") => Restyle::Recut,
            _ => Restyle::Styles,
        })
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
    /// Its tiles' labels (`VectorTileLayer::with_labels`), once its style is known
    #[must_use]
    pub fn labels(&self) -> Option<&str> {
        self.layer.as_ref().and_then(VectorTileLayer::labels)
    }

    /// The source's deepest level, once its style is known
    #[must_use]
    pub fn max_zoom(&self) -> Option<u8> {
        self.layer.as_ref().map(VectorTileLayer::max_zoom)
    }

    /// The tile that tile `key` is cut from (level, column, row): past the source's deepest level, its tile there
    #[must_use]
    pub fn source_tile(&self, key: u64) -> [u32; 3] {
        source_tile(key, self.max_zoom().unwrap_or(u8::MAX))
    }

    /// Its tiles prepared by `host` from now on (the page's workers, native threads), the style set before broadcast
    /// to it
    pub fn set_host(&mut self, mut host: Box<dyn Tasks>) {
        if self.style.0 > 0 {
            host.broadcast(self.style.0, &self.style.1);
        }
        self.host = Some(host);
    }

    /// Its style, broadcast to its tasks, the tiles asked from now on cut under it: the rules its style layers are
    /// drawn by, and whether its tiles are cut again (it replaced another). A style that only gives labels to the one
    /// before (`VectorTileLayer::gives_labels_to`: the labels' style came after the first tiles were asked) cuts
    /// nothing again: the tiles drawn and those in flight stay, a labels task of each brings its labels
    ///
    /// # Errors
    ///
    /// A style layer is not drawn as vectors
    pub fn set_layer(&mut self, layer: VectorTileLayer) -> Result<(Vec<LayerRule>, bool), String> {
        let rules = layer.rules()?;
        let former = self.layer.replace(layer);
        let labels_given = match (&former, &self.layer) {
            (Some(former), Some(layer)) => layer.gives_labels_to(former),
            _ => false,
        };

        self.broadcast();
        if labels_given {
            // Drawn the same under the new version: those in flight are not restyled once there
            let version = self.style.0;

            self.asked_under.values_mut().for_each(|asked| *asked = version);
        }

        Ok((rules, former.is_some() && !labels_given))
    }

    /// Property `name` of `group` of style layer `layer` set to `value` (`VectorTileLayer::set_property`), the style
    /// broadcast again unless the change asks of its tiles their rules alone: what it asks of them and the new rules;
    /// None before its style is set
    ///
    /// # Errors
    ///
    /// The layer draws no style layer `layer`
    pub fn set_property(
        &mut self,
        (group, layer, name): (Group, &str, &str),
        value: Json,
    ) -> Result<Option<(Restyle, Vec<LayerRule>)>, String> {
        let Some(style) = &mut self.layer else {
            return Ok(None);
        };
        let restyle = style.set_property(group, layer, name, value)?;
        let rules = style.rules()?;

        if restyle != Restyle::Rules {
            self.broadcast();
        }

        Ok(Some((restyle, rules)))
    }

    /// The tiles `nodes` (drawn, or waiting for their upload) restyled at the next dispatch: their features' styles
    /// evaluated again, their geometry kept (those in flight are restyled as they come, `arrived`)
    pub fn restyle(&mut self, nodes: Vec<u32>) {
        self.restyle = nodes;
    }

    /// Hands `work` (the last frames' work of the layer's streaming) to its tasks: tiles to prepare (the most wanted
    /// first, each with its source tile's bytes unless the layer `holds_source` already), tasks cancelled, tiles let
    /// go (freed here, after the frame that drew them last), then the tiles to restyle (`key`: a node's key in the
    /// source's tree). Its tiles are cut down to level `deepest`. Before its style and its host are known the work stays where it is
    pub fn dispatch<C>(
        &mut self,
        work: &mut Work<C>,
        deepest: u8,
        key: impl Fn(u32) -> u64,
        holds_source: impl Fn([u32; 3]) -> bool,
    ) {
        let (version, max_zoom) = (self.style.0, self.max_zoom().unwrap_or(0));
        let Some(host) = self.host.as_mut().filter(|_| version > 0) else {
            return;
        };
        let work = std::mem::take(work);
        let task_of = |key: u64| VectorTileTask {
            version,
            key,
            deepest,
            prism: false,
            with_source: false,
            restyle: false,
            labels_alone: false,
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
            self.asked_under.remove(&node);
        }
        for node in work.unload {
            host.forget(node);
            self.asked_under.remove(&node);
            self.restyle.retain(|&n| n != node);
        }
        for load in work.load {
            let task = task_of(load.key);
            let held = holds_source(task.source_tile(max_zoom));

            self.asked_under.insert(load.node, version);
            start(
                host,
                load.node,
                VectorTileTask {
                    with_source: !held,
                    ..task
                },
                load.urgent,
            );
        }
        // A tile's restyle replaces a restyle of it still in flight (a task of the same id)
        for node in std::mem::take(&mut self.restyle) {
            let task = VectorTileTask {
                restyle: true,
                labels_alone: false,
                ..task_of(key(node))
            };

            start(host, node, task, false);
        }
    }

    /// Asks task `id` (not a node's: `LABELS_TASKS` up) for the labels alone of tile `key`, a tile not drawn whose labels
    /// show (`TiledLabels::label_tiles`); false before its style and its host are known (asked again later)
    pub fn ask_labels(&mut self, id: u32, key: u64, deepest: u8) -> bool {
        let (version, max_zoom) = (self.style.0, self.max_zoom().unwrap_or(0));
        let Some(host) = self.host.as_mut().filter(|_| version > 0) else {
            return false;
        };
        let task = VectorTileTask {
            version,
            key,
            deepest,
            prism: false,
            with_source: false,
            restyle: false,
            labels_alone: true,
        };
        let [z, x, y] = task.source_tile(max_zoom);

        host.start(Task {
            id,
            input: task.to_bytes(),
            affinity: Some(tile_key(u8::try_from(z).unwrap_or(u8::MAX), x, y)),
            priority: Priority::Auto,
        });

        true
    }

    /// Task `id` (`ask_labels`) no longer wanted
    pub fn cancel(&mut self, id: u32) {
        if let Some(host) = &mut self.host {
            host.cancel(id);
        }
    }

    /// The tasks finished since the last frame (natively: on the web the page hands each over itself), by node
    pub fn finished(&mut self) -> Vec<(u32, Output)> {
        self.host.as_mut().map(|host| host.finished()).unwrap_or_default()
    }

    /// Tile `node` came back cut: restyled at the next dispatch if it was asked under a style changed since
    pub fn arrived(&mut self, node: u32) {
        let outdated = self.asked_under.remove(&node).is_some_and(|asked| asked < self.style.0);

        if outdated {
            self.restyle.push(node);
        }
    }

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

/// `object` with `key` set to `value` (in its place, or added last); not an object: an object of that key alone
fn with(object: &Json, key: &str, value: Json) -> Json {
    let mut entries = match object {
        Json::Object(entries) => entries.clone(),
        _ => Vec::new(),
    };

    match entries.iter_mut().find(|(k, _)| k == key) {
        Some((_, v)) => *v = value,
        None => entries.push((key.to_owned(), value)),
    }

    Json::Object(entries)
}

/// `object` without `key`
fn without(object: &Json, key: &str) -> Json {
    match object {
        Json::Object(entries) => Json::Object(entries.iter().filter(|(k, _)| k != key).cloned().collect()),
        other => other.clone(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const LAYERS: &str = r#"[{"id":"water","type":"fill","paint":{"fill-color":"blue"}},{"id":"road","type":"line"}]"#;

    fn layer() -> VectorTileLayer {
        VectorTileLayer::new(LAYERS, &[], ("t/{z}/{x}/{y}", 14), RoofMode::Data).expect("a layer")
    }

    #[test]
    fn a_change_asks_its_rules_its_styles_or_a_new_cut() {
        let mut layer = layer();
        let red = Json::String("red".to_owned());
        let none = Json::String("none".to_owned());

        assert_eq!(
            layer.set_property(Group::Paint, "water", "fill-color", red.clone()),
            Ok(Restyle::Styles)
        );
        assert_eq!(
            layer.set_property(Group::Layout, "road", "visibility", none),
            Ok(Restyle::Rules)
        );
        assert_eq!(
            layer.set_property(Group::Paint, "road", "line-dasharray", Json::Null),
            Ok(Restyle::Rules)
        );
        assert_eq!(
            layer.set_property(Group::Paint, "water", "fill-outline-color", red.clone()),
            Ok(Restyle::Recut)
        );
        assert!(layer.set_property(Group::Paint, "nowhere", "fill-color", red).is_err());
        assert!(!layer.rules().expect("rules")[1].visible);
        assert!(
            layer
                .task_style()
                .contains(r#""paint":{"fill-color":"red","fill-outline-color":"red"}"#)
        );
    }

    #[test]
    fn null_takes_a_property_back_to_its_default() {
        let mut layer = layer();

        layer
            .set_property(Group::Paint, "water", "fill-color", Json::Null)
            .expect("set");

        assert!(
            layer
                .task_style()
                .contains(r#"{"id":"water","type":"fill","paint":{}}"#)
        );
    }

    #[test]
    fn a_layer_is_checked_when_made() {
        let source = ("t", 14);

        assert!(VectorTileLayer::new("{}", &[], source, RoofMode::Data).is_err());
        assert!(VectorTileLayer::new(r#"[{"id":"s","type":"symbol"}]"#, &[], source, RoofMode::Data).is_err());
        assert!(VectorTileLayer::new(LAYERS, &[1], source, RoofMode::Data).is_err());
    }

    #[test]
    fn a_style_s_layers_kept_draw_from_their_least_minzoom() {
        let style = r#"{"layers":[{"id":"water","type":"fill"},{"id":"roofs","type":"fill-extrusion","minzoom":14},
            {"id":"walls","type":"fill-extrusion","minzoom":13.5}]}"#;
        let loaded = LoadedStyle {
            style: Json::parse(style).expect("JSON"),
            source: "openmaptiles".to_owned(),
            tiles: "t/{z}/{x}/{y}".to_owned(),
            max_zoom: 14,
            rasters: Vec::new(),
        };
        let raised = |layer: &Json| layer.get("type").and_then(Json::as_str) == Some("fill-extrusion");
        let buildings = VectorTileLayer::of_style(&loaded, raised, RoofMode::Data).expect("a layer");

        assert_eq!(buildings.layers.len(), 2);
        assert_eq!(buildings.first_level(), 13);
        assert_eq!(
            VectorTileLayer::of_style(&loaded, |_| true, RoofMode::Data)
                .unwrap()
                .first_level(),
            0
        );
    }

    /// The tasks a fake host was given: (node, its input read back)
    #[derive(Clone, Default)]
    struct Started(std::rc::Rc<std::cell::RefCell<Vec<(u32, VectorTileTask)>>>);

    impl Tasks for Started {
        fn broadcast(&mut self, _: u32, _: &[u8]) {}

        fn start(&mut self, task: Task) {
            let input = VectorTileTask::from_bytes(&task.input).expect("an input");

            self.0.borrow_mut().push((task.id, input));
        }

        fn cancel(&mut self, _: u32) {}

        fn forget(&mut self, _: u32) {}

        fn finished(&mut self) -> Vec<(u32, Output)> {
            Vec::new()
        }
    }

    #[test]
    fn labels_given_to_a_style_cut_nothing_again() {
        let started = Started::default();
        let mut tasks = VectorTileTasks::default();
        let key = isard_map::camera::tiles::tile_key(3, 1, 1);
        let mut work = Work::<()> {
            load: vec![isard_graphic_engine::streaming::Load {
                node: 7,
                key,
                urgent: false,
            }],
            ..Work::default()
        };
        let labels = |roofs: bool| format!(r#"{{"glyphs":"","roofs":{roofs},"layers":[]}}"#);

        tasks.set_host(Box::new(started.clone()));
        assert_eq!(tasks.set_layer(layer()).map(|(_, recut)| recut), Ok(false));
        tasks.dispatch(&mut work, 18, |_| key, |_| true);

        // The labels' style comes while tile 7 is in flight: kept, and not restyled once there
        let labelled = tasks.set_layer(layer().with_labels(labels(false)));

        assert_eq!(labelled.map(|(_, recut)| recut), Ok(false));
        tasks.arrived(7);
        tasks.dispatch(&mut work, 18, |_| key, |_| true);
        assert_eq!(started.0.borrow().len(), 1);

        // Other labels, labels taken away, another style: cut again
        let other = tasks.set_layer(layer().with_labels(labels(true)));

        assert_eq!(other.map(|(_, recut)| recut), Ok(true));
        assert_eq!(tasks.set_layer(layer()).map(|(_, recut)| recut), Ok(true));

        let roads = VectorTileLayer::new(
            r#"[{"id":"road","type":"line"}]"#,
            &[],
            ("t/{z}/{x}/{y}", 14),
            RoofMode::Data,
        )
        .expect("a layer")
        .with_labels(labels(false));

        assert_eq!(tasks.set_layer(roads).map(|(_, recut)| recut), Ok(true));
    }

    #[test]
    fn a_tile_cut_under_an_older_style_is_restyled_at_the_next_dispatch() {
        let started = Started::default();
        let mut tasks = VectorTileTasks::default();
        let key = isard_map::camera::tiles::tile_key(16, 33_200, 22_550);
        let load = |node| isard_graphic_engine::streaming::Load {
            node,
            key,
            urgent: false,
        };
        let mut work = Work::<()> {
            load: vec![load(7)],
            ..Work::default()
        };
        let dispatch = |tasks: &mut VectorTileTasks, work: &mut Work<()>| {
            tasks.dispatch(work, 18, |_| key, |source| source == [14, 33_200 >> 2, 22_550 >> 2]);
        };

        // Neither host nor style yet: the work waits
        tasks.set_host(Box::new(started.clone()));
        dispatch(&mut tasks, &mut work);
        assert_eq!(work.load.len(), 1);

        tasks.set_layer(layer()).expect("its rules");
        dispatch(&mut tasks, &mut work);
        assert_eq!(work.load.len(), 0);

        // The style changes while tile 7 is in flight: it comes back cut under the first, then is restyled
        let red = Json::String("red".to_owned());

        tasks
            .set_property((Group::Paint, "water", "fill-color"), red)
            .expect("a property");
        tasks.arrived(7);
        dispatch(&mut tasks, &mut work);

        let started = started.0.borrow();
        let [(first, asked), (again, restyled)] = started.as_slice() else {
            panic!("two tasks, not {}", started.len());
        };

        assert_eq!(
            (*first, asked.version, asked.with_source, asked.restyle),
            (7, 1, false, false)
        );
        assert_eq!((*again, restyled.version, restyled.restyle), (7, 2, true));
    }
}
