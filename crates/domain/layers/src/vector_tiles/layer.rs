//! A vector tile layer's style as the application set it and changed it (`setPaintProperty`, `setLayoutProperty`,
//! `setFilter`), and what each change asks of its tiles: their rules alone, their features' styles evaluated again (a
//! task per tile, its geometry kept), or the tiles cut again. `super::loading` holds it and does what each change asks.
//!
//! The tiles are cut away from the frame's thread, so the style is written here as JSON (`VectorTileLayer::task_style`),
//! broadcast once to every worker or thread, and read there, compiled, as the `TaskStyle` every task shares
//! (`super::task`).

use super::regrid::Regrid;
use super::rules::rules;
use crate::city::RoofMode;
use crate::labels::candidates::LabelStyle;
use crate::labels::glyphs::GLYPHS_URL;
use crate::labels::tile::GlyphRanges;
use crate::maplibre_style::expression::Compiler;
use crate::maplibre_style::filter::Filter;
use crate::maplibre_style::json::Json;
use crate::maplibre_style::load::LoadedStyle;
use crate::maplibre_style::rule::rule;
use crate::maplibre_style::sprites::{Sprite, sprites_json};
use crate::maplibre_style::{self, Drawn, Style};
use isard_data::style::layer::LayerRule;
use std::sync::OnceLock;
use std::sync::atomic::AtomicBool;

/// What a change of a style layer's property asks of the layer's tiles
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Restyle {
    /// Their rules alone (a visibility, dashes, a color or an opacity the same for all the features), which the engine
    /// follows at each frame: the tiles stay as they are
    Rules,
    /// Their features' styles evaluated again, tile by tile, their geometry kept: a color that depends on the feature or
    /// follows the zoom, a width (written per feature whether it depends on it or not). A shared color changed, then no
    /// longer shared (given by the features, a pattern or an outline set, which cuts the tiles): until they come
    /// back, a tile shows the one it was styled with last, as MapLibre's (`ConstantBinder`: the value at the tile's
    /// creation)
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

    /// Its tiles' labels (`with_labels`) replaced by `labels`; whether it had some
    pub fn replace_labels(&mut self, labels: String) -> bool {
        self.labels.replace(labels).is_some()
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
        let shared_color =
            [&*layer, &restyled].map(|layer| rule(layer, false).is_some_and(|rule| rule.color.is_some()));

        *layer = restyled;

        Ok(match (group, name) {
            (Group::Layout, "visibility" | "line-cap" | "line-join" | "line-miter-limit")
            | (Group::Paint, "line-dasharray") => Restyle::Rules,
            (Group::Paint, name) if name.ends_with("-translate") || name.ends_with("-translate-anchor") => {
                Restyle::Rules
            }
            (Group::Paint, _) if own_opacity && reads_feature == [false, false] => Restyle::Rules,
            (Group::Paint, name)
                if name.ends_with("-color") && !name.contains("stroke") && shared_color == [true, true] =>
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

/// What every task of a vector tile layer reads: its style's layers drawn (compiled), its source's tile URL and deepest
/// level, how its buildings' roofs are made
#[derive(Debug)]
pub struct TaskStyle {
    /// The layers drawn, numbered as the tiles' sublayers
    pub style: Style,
    /// The source's tile URL (`{z}`, `{x}`, `{y}`)
    pub tiles: String,
    /// The source's deepest level: a tile past it is cut from its tile there
    pub max_zoom: u8,
    /// How the buildings' roofs are made
    pub roofs: RoofMode,
    /// Its labels, when the layer shows them: each task labels its tile
    pub labels: Option<TaskLabels>,
    /// Its source where its tiles are in another grid (`regrid`), read from `tiles` by the first task that downloads
    /// its source tile itself (`download_and_run`: the native threads) and kept for the next ones; the page's workers
    /// keep theirs in the regrid module
    pub(super) regrid: OnceLock<Result<Option<Regrid>, String>>,
}

/// What the tasks of a layer showing labels read: its labels' style layers, the glyph ranges of their fonts (read as
/// the tiles need them, kept for every tile of the worker), whether a label in a building stands on its roof
#[derive(Debug)]
pub struct TaskLabels {
    /// Its `symbol` and `fill-extrusion` layers, compiled
    pub style: LabelStyle,
    /// Its fonts' glyph ranges
    pub glyphs: GlyphRanges,
    /// Points in a building labelled on its roof (the labels hidden behind the buildings)
    pub roofs: bool,
    /// Whether a labels task has labelled its tile, its fonts' glyphs read: the tiles drawn come with their labels from
    /// then on. Before, they go without: labelling them would hold them for labels thrown away, their glyphs missing
    pub(super) labelled: AtomicBool,
}

impl TaskStyle {
    /// The JSON the layer broadcasts: `{"tiles", "maxzoom", "roofs": "data" | "generated" | "flat", "layers"}`
    #[must_use]
    pub fn to_json(layers: &str, tiles: &str, max_zoom: u8, roofs: RoofMode) -> String {
        let roofs = match roofs {
            RoofMode::Data => "data",
            RoofMode::Generated => "generated",
            RoofMode::Flat => "flat",
        };
        let tiles = Json::String(tiles.to_owned());

        format!(r#"{{"tiles":{tiles},"maxzoom":{max_zoom},"roofs":"{roofs}","layers":{layers}}}"#)
    }

    /// The JSON `to_json` made, with `labels`: a JSON object of the style's `symbol` and `fill-extrusion` layers
    /// (`layers`, numbered as in the style), its `glyphs` URL, whether a label in a building stands on its roof
    /// (`roofs`) and its `sprites` (`VectorTileLayer::labels_of_style` writes it)
    #[must_use]
    pub fn with_labels(json: &str, labels: &str) -> String {
        let style = json.strip_suffix('}').unwrap_or(json);

        format!(r#"{style},"labels":{labels}}}"#)
    }

    /// Read from the bytes broadcast (`to_json`)
    ///
    /// # Errors
    ///
    /// Not JSON, its layers not a style's, or a field missing
    pub fn read(bytes: &[u8]) -> Result<Self, String> {
        let text = std::str::from_utf8(bytes).map_err(|_| "a vector tile style is not UTF-8".to_owned())?;
        let json = Json::parse(text).map_err(|e| format!("a vector tile style: {e:?}"))?;
        let field = |key: &str| {
            json.get(key)
                .ok_or_else(|| format!("a vector tile style without \"{key}\""))
        };
        let wrong = |key: &str| format!("a vector tile style whose \"{key}\" is not one");
        let roofs = match field("roofs")?.as_str() {
            Some("data") => RoofMode::Data,
            Some("generated") => RoofMode::Generated,
            Some("flat") => RoofMode::Flat,
            _ => return Err(wrong("roofs")),
        };

        Ok(Self {
            style: Style::from_json(&json).map_err(|e: maplibre_style::Error| e.to_string())?,
            tiles: field("tiles")?.as_str().ok_or_else(|| wrong("tiles"))?.to_owned(),
            max_zoom: field("maxzoom")?.as_f64().ok_or_else(|| wrong("maxzoom"))? as u8,
            roofs,
            labels: json.get("labels").map(|labels| TaskLabels {
                style: LabelStyle::from_json(labels).with_sprites(labels.get("sprites").unwrap_or(&Json::Null)),
                glyphs: GlyphRanges::new(labels.get("glyphs").and_then(Json::as_str).unwrap_or_default()),
                roofs: matches!(labels.get("roofs"), Some(Json::Bool(true))),
                labelled: AtomicBool::new(false),
            }),
            regrid: OnceLock::new(),
        })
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

    #[test]
    fn a_task_s_style_reads_back_from_its_json() {
        let json = TaskStyle::to_json(
            r#"[{"id":"bg","type":"background"}]"#,
            "https://tiles/{z}/{x}/{y}.pbf",
            14,
            RoofMode::Flat,
        );
        let style = TaskStyle::read(json.as_bytes()).expect("a style");

        assert_eq!(
            (style.max_zoom, style.roofs, style.style.layers.len()),
            (14, RoofMode::Flat, 1)
        );
        assert_eq!(style.tiles, "https://tiles/{z}/{x}/{y}.pbf");
        assert!(TaskStyle::read(b"{}").is_err());
    }
}
