//! A vector tile layer's style as the application set it and changed it (`setPaintProperty`, `setLayoutProperty`,
//! `setFilter`), and what each change asks of its tiles: their rules alone, their features' styles evaluated again (a
//! task per tile, its geometry kept), or the tiles cut again. Its tasks (`VectorTileTasks`): where its tiles are prepared (the `Tasks`
//! port), the style broadcast to them under a version, the tiles asked, cancelled, let go and restyled. The engine
//! holds one `VectorTileTasks` per layer, hands it each frame's work and does what each change answers.

use super::rules::rules;
use super::source::source_tile;
use super::task::{TaskStyle, VectorTileTask};
use crate::city::RoofMode;
use crate::labels::glyphs::GLYPHS_URL;
use crate::maplibre_style::Drawn;
use crate::maplibre_style::expression::Compiler;
use crate::maplibre_style::filter::Filter;
use crate::maplibre_style::json::Json;
use crate::maplibre_style::load::LoadedStyle;
use crate::maplibre_style::rule::rule;
use crate::maplibre_style::sprites::{Sprite, sprites_json};
use isard_data::style::layer::LayerRule;
use isard_graphic_engine::streaming::Work;
use isard_map::camera::tiles::tile_key;
use isard_system::{Output, Priority, Task, Tasks};
use std::collections::HashMap;

/// What a change of a style layer's property asks of the layer's tiles
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Restyle {
    /// Their rules alone (a visibility, dashes, a color or an opacity the same for all the features), which the engine
    /// follows at each frame: the tiles stay as they are
    Rules,
    /// Their features' styles evaluated again, tile by tile, their geometry kept: a color that depends on the feature or
    /// follows the zoom, a width (written per feature whether it depends on it or not). A shared color changed, then given
    /// by the features: until its styles come, a tile shows the one it was styled with last, as MapLibre's
    /// (`ConstantBinder`: the value at the tile's creation)
    Styles,
    /// The tiles cut again: an outline added or taken away, or another filter, is features more or less in each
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

    /// The style of a layer drawing the style layers of `loaded` that `keep` keeps (`drawn_layers`), its streets
    /// glowing at night, its tiles cut from the style's vector source, their roofs made as `roofs` says
    #[must_use]
    pub fn of_style(loaded: &LoadedStyle, keep: impl Fn(usize, &Json) -> bool, roofs: RoofMode) -> Self {
        let layers = drawn_layers(loaded, keep, &[])
            .into_iter()
            .map(|(_, layer)| layer.clone())
            .collect();

        Self {
            layers,
            lit: Vec::new(),
            tiles: loaded.tiles.clone(),
            max_zoom: loaded.max_zoom,
            roofs,
            labels: None,
        }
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

    /// The labels, as `with_labels` takes them, of `loaded`'s `symbol` layers that `keep` keeps (given each layer's
    /// place in the style), from its glyphs (`GLYPHS_URL` without) and, if one of them shows an icon (`shows_icons`),
    /// its `sprites` as the host loaded them (`maplibre_style::sprites::load_sprites`), a label in a building on its
    /// roof when `roofs`
    #[must_use]
    pub fn labels_of_style(
        loaded: &LoadedStyle,
        keep: impl Fn(usize, &Json) -> bool,
        sprites: &[Sprite],
        roofs: bool,
    ) -> String {
        let layers: Vec<String> = loaded
            .layers()
            .iter()
            .enumerate()
            .filter(|(place, layer)| match layer.get("type").and_then(Json::as_str) {
                Some("symbol") => keep(*place, layer),
                Some("fill-extrusion") => true,
                _ => false,
            })
            .map(|(_, layer)| layer.to_string())
            .collect();
        let sprites = if shows_icons(loaded) { sprites } else { &[] };
        let glyphs = match loaded.style.get("glyphs") {
            None | Some(Json::Null) => Json::String(GLYPHS_URL.to_owned()),
            Some(url) => url.clone(),
        };

        format!(
            r#"{{"glyphs":{glyphs},"roofs":{roofs},"layers":[{}],"sprites":{}}}"#,
            layers.join(","),
            sprites_json(sprites)
        )
    }

    /// Its tiles' labels as `with_labels` was given them, None without
    #[must_use]
    pub fn labels(&self) -> Option<&str> {
        self.labels.as_deref()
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
            Some(labels) => TaskStyle::with_labels(&json, labels),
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
        let layer = self.style_layer_mut(id)?;
        let properties = layer.get(group.key()).cloned().unwrap_or(Json::Object(Vec::new()));
        let former = properties.get(name).unwrap_or(&Json::Null);

        if *former == value {
            return Ok(Restyle::Rules);
        }

        // An opacity the same for all the features of the layer is in its rule, else in its features' styles
        let reads_feature = [former, &value].map(|json| Compiler::default().property(json, true).reads_feature());
        let own_opacity = layer
            .get("type")
            .and_then(Json::as_str)
            .is_some_and(|kind| name.strip_prefix(kind) == Some("-opacity"));
        // An outline of its own is lines cut from the fill: they appear or go, or only change color
        let outlined = [properties.get(name).is_some(), value != Json::Null];
        let properties = if value == Json::Null {
            without(&properties, name)
        } else {
            with(&properties, name, value)
        };

        let restyled = with(layer, group.key(), properties);
        // A color the same for all the features, before and after, is in its rule too
        let own_color = [&*layer, &restyled].map(|layer| rule(layer, false).is_some_and(|rule| rule.color.is_some()));

        *layer = restyled;

        Ok(match (group, name) {
            (Group::Layout, "visibility" | "line-cap" | "line-join" | "line-miter-limit")
            | (Group::Paint, "line-dasharray") => Restyle::Rules,
            (Group::Paint, name) if name.ends_with("-translate") || name.ends_with("-translate-anchor") => {
                Restyle::Rules
            }
            (Group::Paint, _) if own_opacity && reads_feature == [false, false] => Restyle::Rules,
            (Group::Paint, name)
                if name.ends_with("-color") && !name.contains("stroke") && own_color == [true, true] =>
            {
                Restyle::Rules
            }
            (Group::Paint, "fill-outline-color") if outlined == [true, true] => Restyle::Styles,
            (Group::Paint, "fill-outline-color" | "fill-antialias") => Restyle::Recut,
            _ => Restyle::Styles,
        })
    }

    /// The filter of style layer `id` set to `filter` (MapLibre's `setFilter`; `null`: every feature of its source
    /// layer); what that asks of the tiles, nothing more than their rules when it is the filter it had
    ///
    /// # Errors
    ///
    /// The layer draws no style layer `id`, or `filter` is not one (an operator MapLibre does not know, a part that is
    /// no condition): the filter it had stays
    pub fn set_filter(&mut self, id: &str, filter: Json) -> Result<Restyle, String> {
        let layer = self.style_layer_mut(id)?;

        if *layer.get("filter").unwrap_or(&Json::Null) == filter {
            return Ok(Restyle::Rules);
        }

        let mut compiler = Compiler::default();
        let as_read = Filter::compile(Some(&filter), &mut compiler);

        if let Some(operator) = compiler.mistaken_operator() {
            return Err(format!("the filter given to \"{id}\" has no operator \"{operator}\""));
        }
        if as_read.has_no_condition() {
            return Err(format!("the filter given to \"{id}\" has a part that is no condition"));
        }

        *layer = if filter == Json::Null {
            without(layer, "filter")
        } else {
            with(layer, "filter", filter)
        };

        Ok(Restyle::Recut)
    }

    /// Style layer `id`, to change it
    fn style_layer_mut(&mut self, id: &str) -> Result<&mut Json, String> {
        self.layers
            .iter_mut()
            .find(|layer| layer.get("id").and_then(Json::as_str) == Some(id))
            .ok_or_else(|| format!("no style layer \"{id}\" drawn"))
    }
}

/// The style layers a vector layer draws, each with its place in the style's `layers` followed by `extra`: those of
/// `loaded` that `keep` keeps (given their place), then the application's own (`extra`, the SDK's `extraLayers`). Those
/// not drawn as vectors (symbols, rasters) are left out
pub fn drawn_layers<'a>(
    loaded: &'a LoadedStyle,
    keep: impl Fn(usize, &Json) -> bool,
    extra: &'a [Json],
) -> Vec<(usize, &'a Json)> {
    let of_style = loaded.layers();
    let kept = of_style.iter().enumerate().filter(|(place, layer)| keep(*place, layer));
    let added = extra.iter().enumerate().map(|(i, layer)| (of_style.len() + i, layer));

    kept.chain(added)
        .filter(|(_, layer)| layer.get("type").and_then(Json::as_str).and_then(Drawn::of).is_some())
        .collect()
}

/// The paint properties of the patterns a vector layer draws, whose images come from the style's sprites
const PATTERNS: [&str; 4] = [
    "fill-pattern",
    "background-pattern",
    "line-pattern",
    "fill-extrusion-pattern",
];

/// Whether style layer `layer` is drawn with a pattern: its tiles then need the style's sprites
#[must_use]
pub fn has_pattern(layer: &Json) -> bool {
    layer
        .get("paint")
        .is_some_and(|paint| PATTERNS.iter().any(|name| paint.get(name).is_some()))
}

/// Whether a symbol layer of `loaded` shows an icon: its labels then need the style's sprites
#[must_use]
pub fn shows_icons(loaded: &LoadedStyle) -> bool {
    loaded.layers().iter().any(|layer| {
        layer.get("type").and_then(Json::as_str) == Some("symbol")
            && layer
                .get("layout")
                .is_some_and(|layout| layout.get("icon-image").is_some())
    })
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
    /// drawn by, and whether it replaced another (its tiles are then cut again)
    ///
    /// # Errors
    ///
    /// A style layer is not drawn as vectors
    pub fn set_layer(&mut self, layer: VectorTileLayer) -> Result<(Vec<LayerRule>, bool), String> {
        let rules = layer.rules()?;
        let replaced = self.layer.replace(layer).is_some();

        self.broadcast();

        Ok((rules, replaced))
    }

    /// The labels of its style (`VectorTileLayer::with_labels`), broadcast to its tasks: whether they replaced others
    /// (its tiles are then cut again). Its first labels, come after its tiles were asked (their sprites loaded
    /// meanwhile), cut nothing again: the tiles drawn and those in flight stay, a labels task of each brings its
    /// labels. Nothing before its style is set
    pub fn set_labels(&mut self, labels: String) -> bool {
        let Some(layer) = &mut self.layer else {
            return false;
        };
        let replaced = layer.labels.replace(labels).is_some();
        let former = self.style.0;

        self.broadcast();
        if !replaced {
            // Drawn the same under both versions: those in flight under the former one are not restyled once there
            for asked in self.asked_under.values_mut().filter(|asked| **asked == former) {
                *asked = self.style.0;
            }
        }

        replaced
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
        self.change_style(|style| style.set_property(group, layer, name, value))
    }

    /// The filter of style layer `layer` set to `filter` (`VectorTileLayer::set_filter`), as `set_property`
    ///
    /// # Errors
    ///
    /// The layer draws no style layer `layer`
    pub fn set_filter(&mut self, layer: &str, filter: Json) -> Result<Option<(Restyle, Vec<LayerRule>)>, String> {
        self.change_style(|style| style.set_filter(layer, filter))
    }

    /// Its style changed by `change`, broadcast again unless that asks of its tiles their rules alone: what it asks of
    /// them and the new rules; None before its style is set
    fn change_style(
        &mut self,
        change: impl FnOnce(&mut VectorTileLayer) -> Result<Restyle, String>,
    ) -> Result<Option<(Restyle, Vec<LayerRule>)>, String> {
        let Some(style) = &mut self.layer else {
            return Ok(None);
        };
        let restyle = change(style)?;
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

    /// Starts `task` as `id` on `host`: a tile always on the worker of its source tile, which keeps that tile's bytes
    fn start(host: &mut Box<dyn Tasks>, id: u32, task: VectorTileTask, max_zoom: u8, priority: Priority) {
        let [z, x, y] = task.source_tile(max_zoom);

        host.start(Task {
            id,
            input: task.to_bytes(),
            affinity: Some(tile_key(u8::try_from(z).unwrap_or(u8::MAX), x, y)),
            priority,
        });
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
            with_source: false,
            restyle: false,
            labels_alone: false,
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

            let task = VectorTileTask {
                with_source: !held,
                ..task
            };
            let priority = if load.urgent { Priority::High } else { Priority::Auto };

            Self::start(host, load.node, task, max_zoom, priority);
        }
        // A tile's restyle replaces a restyle of it still in flight (a task of the same id). It would replace a cut too:
        // a tile awaited is restyled once its cut came, if it was asked under an older style (`arrived`)
        for node in std::mem::take(&mut self.restyle) {
            if self.asked_under.contains_key(&node) {
                continue;
            }

            let task = VectorTileTask {
                restyle: true,
                labels_alone: false,
                ..task_of(key(node))
            };

            Self::start(host, node, task, max_zoom, Priority::Auto);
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
            with_source: false,
            restyle: false,
            labels_alone: true,
        };

        Self::start(host, id, task, max_zoom, Priority::Auto);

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
    let mut changed = match object {
        Json::Object(_) => object.clone(),
        _ => Json::Object(Vec::new()),
    };

    changed.set(key, value);

    changed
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
    fn a_change_of_the_rule_alone_leaves_the_tiles_as_they_are() {
        let mut layer = layer();
        let mut set =
            |name: &str, value: &str| layer.set_property(Group::Paint, "road", name, Json::parse(value).expect("JSON"));

        assert_eq!(set("line-translate", "[4, 0]"), Ok(Restyle::Rules));
        assert_eq!(set("line-opacity", "0.5"), Ok(Restyle::Rules));
        assert_eq!(set("line-opacity", r#"["get", "opacity"]"#), Ok(Restyle::Styles));
        assert_eq!(set("line-opacity", "0.5"), Ok(Restyle::Styles));
        assert_eq!(set("line-color", r##""#123456""##), Ok(Restyle::Rules));
        assert_eq!(set("line-color", r#"["get", "color"]"#), Ok(Restyle::Styles));
        assert_eq!(set("line-color", r##""#123456""##), Ok(Restyle::Styles));
        // The value it has
        assert_eq!(set("line-color", r##""#123456""##), Ok(Restyle::Rules));
    }

    #[test]
    fn a_change_asks_its_rules_its_styles_or_a_new_cut() {
        let mut layer = layer();
        let red = Json::String("red".to_owned());
        let none = Json::String("none".to_owned());

        assert_eq!(
            layer.set_property(Group::Paint, "water", "fill-color", red.clone()),
            Ok(Restyle::Rules)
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
        assert_eq!(
            layer.set_property(
                Group::Paint,
                "water",
                "fill-outline-color",
                Json::String("green".to_owned())
            ),
            Ok(Restyle::Styles)
        );
        assert_eq!(
            layer.set_property(Group::Layout, "road", "line-cap", Json::String("round".to_owned())),
            Ok(Restyle::Rules)
        );
        assert!(layer.set_property(Group::Paint, "nowhere", "fill-color", red).is_err());
        assert!(!layer.rules().expect("rules")[1].visible);
        assert!(
            layer
                .task_style()
                .contains(r#""paint":{"fill-color":"red","fill-outline-color":"green"}"#)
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
    fn a_filter_set_cuts_the_tiles_again_and_null_draws_every_feature() {
        let mut layer = layer();
        let flat = Json::parse(r#"["==",["get","type"],"flat"]"#).expect("JSON");

        assert_eq!(layer.set_filter("water", flat.clone()), Ok(Restyle::Recut));
        assert!(layer.task_style().contains(r#""filter":["==",["get","type"],"flat"]"#));
        // The filter it has: nothing to cut
        assert_eq!(layer.set_filter("water", flat), Ok(Restyle::Rules));

        assert_eq!(layer.set_filter("water", Json::Null), Ok(Restyle::Recut));
        assert!(!layer.task_style().contains("filter"));
        assert_eq!(layer.set_filter("water", Json::Null), Ok(Restyle::Rules));
        assert!(layer.set_filter("nowhere", Json::Null).is_err());
    }

    #[test]
    fn a_filter_isard_cannot_read_is_refused_and_the_one_set_stays() {
        let mut layer = layer();
        let flat = Json::parse(r#"["==",["get","type"],"flat"]"#).expect("JSON");
        let mistyped = Json::parse(r#"["all",["=",["get","type"],"flat"]]"#).expect("JSON");

        layer.set_filter("water", flat).expect("a filter");
        assert!(layer.set_filter("water", mistyped).is_err());

        let nested = Json::parse(r#"["!",["=",["get","type"],"flat"]]"#).expect("JSON");

        assert!(layer.set_filter("water", nested).is_err());
        assert!(layer.task_style().contains(r#""filter":["==",["get","type"],"flat"]"#));
    }

    #[test]
    fn a_filter_of_maplibre_is_taken_whole() {
        for filter in [
            r#"["any",["within",{}],["==",["get","class"],"park"]]"#,
            r#"["!=","class","park"]"#,
            r#"["in","$type","Point","LineString"]"#,
            r#"["none",["has","name"],false]"#,
            r#"["match",["get","class"],["a","b"],true,false]"#,
            r#"["in",["get","class"],["literal",["a","b"]]]"#,
            r#"["<",["get","x"],["*",3,["ln2"]]]"#,
            r#"["has","name",["properties"]]"#,
            "true",
        ] {
            let json = Json::parse(filter).expect("JSON");

            assert_eq!(layer().set_filter("water", json), Ok(Restyle::Recut), "{filter}");
        }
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
            unread: Vec::new(),
        };
        let raised = |_: usize, layer: &Json| layer.get("type").and_then(Json::as_str) == Some("fill-extrusion");
        let buildings = VectorTileLayer::of_style(&loaded, raised, RoofMode::Data);

        let least: Vec<f64> = buildings
            .rules()
            .expect("rules")
            .iter()
            .map(|rule| rule.min_zoom)
            .collect();

        assert_eq!(least, [14.0, 13.5]);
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

    /// A color each feature gives: a change to it restyles the tiles
    fn of_the_feature() -> Json {
        Json::parse(r#"["get", "color"]"#).expect("an expression")
    }

    #[test]
    fn a_style_s_first_labels_cut_and_restyle_nothing_again() {
        let started = Started::default();
        let mut tasks = VectorTileTasks::default();
        let key = isard_map::camera::tiles::tile_key(3, 1, 1);
        let load = |node: u32| Work::<()> {
            load: vec![isard_graphic_engine::streaming::Load {
                node,
                key,
                urgent: false,
            }],
            ..Work::default()
        };

        // Before its style: nothing to label
        assert!(!tasks.set_labels("{}".to_owned()));

        tasks.set_host(Box::new(started.clone()));
        tasks.set_layer(layer()).expect("a style");
        tasks.dispatch(&mut load(6), 18, |_| key, |_| true);
        tasks
            .set_property((Group::Paint, "water", "fill-color"), of_the_feature())
            .expect("set");
        tasks.dispatch(&mut load(7), 18, |_| key, |_| true);

        // Its labels come while both are in flight: neither cut again, tile 7 not restyled once there, tile 6 still is
        // (its paint changed since it was asked)
        assert!(!tasks.set_labels(r#"{"layers":[]}"#.to_owned()));
        assert_eq!(tasks.labels(), Some(r#"{"layers":[]}"#));
        tasks.arrived(7);
        assert_eq!(tasks.restyle, [0_u32; 0]);
        tasks.arrived(6);
        assert_eq!(tasks.restyle, [6]);

        // Other labels: cut again
        assert!(tasks.set_labels(r#"{"layers":[],"roofs":true}"#.to_owned()));
    }

    #[test]
    fn a_tile_being_cut_is_not_restyled_in_place_of_its_cut() {
        let started = Started::default();
        let mut tasks = VectorTileTasks::default();
        let key = isard_map::camera::tiles::tile_key(3, 1, 1);
        let mut load = Work::<()> {
            load: vec![isard_graphic_engine::streaming::Load {
                node: 7,
                key,
                urgent: false,
            }],
            ..Work::default()
        };
        let ids = || -> Vec<(u32, bool)> { started.0.borrow().iter().map(|(id, t)| (*id, t.restyle)).collect() };

        tasks.set_host(Box::new(started.clone()));
        tasks.set_layer(layer()).expect("a style");
        // Tile 7, drawn, is cut again and recolored in the same frame, then recolored while its cut is in flight
        tasks.restyle(vec![7]);
        tasks.dispatch(&mut load, 18, |_| key, |_| true);
        assert_eq!(ids(), [(7, false)]);

        tasks
            .set_property((Group::Paint, "water", "fill-color"), of_the_feature())
            .expect("set");
        tasks.restyle(vec![7]);
        tasks.dispatch(&mut Work::<()>::default(), 18, |_| key, |_| true);
        assert_eq!(ids(), [(7, false)]);

        // Its cut there, under the former color: restyled
        tasks.arrived(7);
        tasks.dispatch(&mut Work::<()>::default(), 18, |_| key, |_| true);
        assert_eq!(ids(), [(7, false), (7, true)]);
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
        tasks
            .set_property((Group::Paint, "water", "fill-color"), of_the_feature())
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
