//! A vector tile layer's style as the application set it and changed it (`setPaintProperty`, `setLayoutProperty`), and
//! what each change asks of its tiles: their rules alone, their features' styles evaluated again (a task per tile, its
//! geometry kept), or the tiles cut again. The engine holds one per layer and does what each change answers.

use super::rules::rules;
use super::task::TaskStyle;
use crate::city::RoofMode;
use crate::maplibre_style::json::Json;
use crate::maplibre_style::load::LoadedStyle;
use isard_data::style::layer::LayerRule;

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
    /// Its fills and lines draped by a raster layer in their place: the tiles cut without their features
    draped: bool,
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
            draped: false,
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

    /// The style its tiles are cut under, as broadcast to their tasks (`TaskStyle::to_json`): draped, its fills' and
    /// lines' features left out (their style layers kept, numbered as before)
    #[must_use]
    pub fn task_style(&self) -> String {
        let cut: Vec<Json> = self
            .layers
            .iter()
            .map(|layer| {
                let kind = layer.get("type").and_then(Json::as_str);

                if self.draped && matches!(kind, Some("fill" | "line")) {
                    with(layer, "filter", Json::Bool(false))
                } else {
                    layer.clone()
                }
            })
            .collect();

        TaskStyle::to_json(&Json::Array(cut).to_string(), &self.tiles, self.max_zoom, self.roofs)
    }

    /// Its fills and lines draped by a raster layer in their place, or drawn as geometry; whether that changed (the
    /// tiles are then cut again, with their fills and lines or without)
    pub fn set_draped(&mut self, draped: bool) -> bool {
        let changed = self.draped != draped;

        self.draped = draped;

        changed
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
    fn draped_its_fills_and_lines_are_cut_without_their_features() {
        let mut layer = layer();

        assert!(!layer.set_draped(false));
        assert!(layer.set_draped(true));
        assert!(!layer.set_draped(true));

        let style = TaskStyle::read(layer.task_style().as_bytes()).expect("a style");

        assert_eq!(style.style.layers.len(), 2);
        assert!(layer.task_style().contains(r#""filter":false"#));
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
}
