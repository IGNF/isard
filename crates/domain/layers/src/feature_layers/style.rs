//! A feature layer's style, evaluated feature by feature: each value of the style (a color, a size) is a `Binding` — a
//! constant, zoom stops, a MapLibre expression of the feature's properties (`maplibre_style`, the one evaluator tested
//! against MapLibre), or what the application's function gave for each feature — evaluated once per feature when the
//! data or the style change, once for all when it is the same for all. The result is written in the feature tables
//! (`isard_graphic_engine::renderer::feature_tables`): restyling, recoloring by values or filtering never touches the
//! geometry.
//!
//! The style comes from the page as JSON (`StyledFeatures::set_style`), with the feature's properties when an
//! expression, the filter or the dates read them (`StyledFeatures::set_properties`). The features drawn (the mask)
//! are those the filter keeps and that stand at the map's time (`StyledFeatures::set_time`).
//! `tests/fixtures/feature-styles.json` holds what each kind of value gives.

use crate::feature_layers::identities::Identities;
use crate::maplibre_style::color::{css_color, parse_css_color};
use crate::maplibre_style::expression::{Compiler, Context, Expression, Name, NoProperties, Properties};
use crate::maplibre_style::filter::Filter;
use crate::maplibre_style::json::Json;
use crate::maplibre_style::value::Value;
use crate::mvt::GeometryType;
use isard_data::style::layer::LayerStyle;
use isard_data::style::{Rgba, ramp_texels};
use isard_graphic_engine::renderer::feature_tables::{COLOR, FLOATS, RAMP_TEXELS, SECOND_COLOR, SIZE, SIZE2};
use isard_graphic_engine::scene::stops::Stops;
use isard_map::time::dates;
use isard_map::time::feature_time::{FeatureTime, span, stands_at};
use std::collections::{BTreeMap, BTreeSet};

/// A ramp's texels (`RAMP_TEXELS`, RGBA bytes over its range of values) from its values, in any order, and the CSS
/// color at each: black for what is not a color
pub fn ramp_of<'a>(stops: impl Iterator<Item = (f64, &'a str)>) -> Vec<u8> {
    let stops: Vec<(f64, [f64; 4])> = stops
        .map(|(value, css)| {
            (
                value,
                parse_css_color(css).map_or([0.0, 0.0, 0.0, 1.0], |color| color.0),
            )
        })
        .collect();

    ramp_texels(&stops, RAMP_TEXELS)
}

/// Whether an expression holds `["zoom"]`
fn asks_for_zoom(json: &Json) -> bool {
    let Json::Array(items) = json else {
        return false;
    };

    matches!(items.as_slice(), [Json::String(operator)] if operator == "zoom") || items.iter().any(asks_for_zoom)
}

/// How a value of the style is given
#[derive(Debug)]
pub enum Binding<T> {
    /// The same for every feature: a CSS color, a number, zoom stops
    Constant(T),
    /// A MapLibre expression of the feature's properties (`["get", "color"]`), evaluated once per feature, and the
    /// style's default, for a feature it has no value for (a property it does not have)
    Expression(Expression, T),
    /// What the application's function gave for each feature, in their order, and the style's
    /// default, where it gave nothing
    PerFeature(Vec<T>, T),
}

/// A value of the style read from its JSON and from an expression's result: a color or a size
pub trait StyleValue: Copy {
    /// From the JSON of a constant (`"#f00"`, `6`, `[[10, 1], [14, 4]]`); None for a color that is not one
    fn of_json(json: &Json) -> Option<Self>;
    /// From what an expression gave
    fn of_value(value: &Value) -> Self;
}

/// Black: a color that is not one
const BLACK: Rgba = [0.0, 0.0, 0.0, 1.0];

/// A CSS color as the feature tables hold it; black for a text that is not one
fn css(color: &str) -> Rgba {
    parse_css_color(color).map_or(BLACK, |c| c.0.map(|v| v as f32))
}

impl StyleValue for Rgba {
    fn of_json(json: &Json) -> Option<Self> {
        parse_css_color(json.as_str()?).map(|c| c.0.map(|v| v as f32))
    }

    fn of_value(value: &Value) -> Self {
        value.color().map_or(BLACK, |c| c.0.map(|v| v as f32))
    }
}

/// A size's JSON: a number or zoom stops; 0 for anything else
fn stops_of(json: &Json) -> Stops {
    match json {
        Json::Array(stops) => Stops::of(
            &stops
                .iter()
                .filter_map(|s| match s.as_array()?.as_slice() {
                    [zoom, value] => Some([zoom.as_f64()?, value.as_f64()?]),
                    _ => None,
                })
                .collect::<Vec<_>>(),
        ),
        _ => Stops::constant(json.as_f64().unwrap_or(0.0)),
    }
}

impl StyleValue for Stops {
    fn of_json(json: &Json) -> Option<Self> {
        Some(stops_of(json))
    }

    fn of_value(value: &Value) -> Self {
        match value {
            Value::Number(n) => Self::constant(*n),
            _ => Self::constant(0.0),
        }
    }
}

/// A value with none as its default: another of the style then stands for it
impl<T: StyleValue> StyleValue for Option<T> {
    fn of_json(json: &Json) -> Option<Self> {
        T::of_json(json).map(Some)
    }

    fn of_value(value: &Value) -> Self {
        Some(T::of_value(value))
    }
}

/// Whether some JSON is a MapLibre expression: a list whose first item is the operator's name
fn is_expression(json: &Json) -> bool {
    json.as_array()
        .and_then(|list| list.first())
        .is_some_and(|first| first.as_str().is_some())
}

/// What the application's function gave for each feature (`{ "values": […] }`)
fn per_feature(json: &Json) -> Option<&Vec<Json>> {
    json.get("values")?.as_array()
}

/// A style being read: its expressions compiled, and what its features were given that is not a color
struct Reading<'a> {
    style: &'a Json,
    compiler: Compiler,
    /// By the name of the style's value, the first text given for a feature that is not a color
    not_colors: BTreeMap<String, String>,
}

/// A value given for a color, as the page wrote it
fn written(json: &Json) -> String {
    json.as_str().map_or_else(|| format!("{json:?}"), str::to_owned)
}

impl<T: StyleValue> Binding<T> {
    /// The value `key` of the style; `default` where the style has none, or where its expression or the application's
    /// function has no value or gives what is not a color. An error for a constant that is not a color: the page's
    /// mistake, not its data's
    fn of(reading: &mut Reading<'_>, key: &str, default: T) -> Result<Self, String> {
        let style = reading.style;
        let json = match style.get(key) {
            None | Some(Json::Null) => return Ok(Self::Constant(default)),
            Some(json) if is_expression(json) => {
                return Ok(Self::Expression(reading.compiler.value(json), default));
            }
            Some(json) => json,
        };
        let Some(values) = per_feature(json) else {
            return T::of_json(json).map(Self::Constant).ok_or_else(|| {
                // The one sentence of a color that is not one
                css_color(key, &written(json)).err().unwrap_or_default()
            });
        };
        let not_colors = &mut reading.not_colors;
        let value_of = |value: &Json| match value {
            Json::Null => default,
            value => T::of_json(value).unwrap_or_else(|| {
                not_colors.entry(key.to_owned()).or_insert_with(|| written(value));
                default
            }),
        };

        Ok(Self::PerFeature(values.iter().map(value_of).collect(), default))
    }

    /// Whether every feature has the same value
    fn is_constant(&self) -> bool {
        matches!(self, Self::Constant(_))
    }

    /// The value of feature `index`, its properties read by an expression
    fn at(&self, index: usize, context: &Context) -> T {
        match self {
            Self::Constant(value) => *value,
            Self::Expression(expression, default) => match expression.evaluate(context) {
                Value::Null => *default,
                value => T::of_value(&value),
            },
            Self::PerFeature(values, default) => values.get(index).copied().unwrap_or(*default),
        }
    }
}

/// What a layer draws, with the values of its style that vary by feature
#[derive(Debug)]
pub enum Look {
    /// Lines: their color, their width (CSS pixels)
    Line {
        /// A line's color
        color: Binding<Rgba>,
        /// A line's width, CSS pixels
        width: Binding<Stops>,
    },
    /// Circles: their color, radius, stroke's color and width (CSS pixels)
    Circle {
        /// A circle's color
        color: Binding<Rgba>,
        /// Its radius, CSS pixels
        radius: Binding<Stops>,
        /// Its stroke's color
        stroke_color: Binding<Rgba>,
        /// Its stroke's width, CSS pixels
        stroke_width: Binding<Stops>,
    },
    /// Filled polygons: their color
    Fill {
        /// A polygon's color
        color: Binding<Rgba>,
    },
    /// Volumes raised from polygons, circles or lines (an airspace): their color, their outline's color (their color
    /// without one) and width (CSS pixels)
    Volume {
        /// A volume's color
        color: Binding<Rgba>,
        /// Its outline's color; its color without one
        outline_color: Binding<Option<Rgba>>,
        /// Its outline's width, CSS pixels
        outline_width: Binding<Stops>,
    },
    /// Buildings raised from their polygons: their color, the height of their top and of their base (metres)
    Extrusion {
        /// A building's color
        color: Binding<Rgba>,
        /// Metres over the ground of its top
        height: Binding<Stops>,
        /// Metres over the ground of its base
        base: Binding<Stops>,
    },
}

/// No second color: the table's zeros
const NONE: Rgba = [0.0; 4];

impl Look {
    /// The values of the style of a layer of `kind` (`lines`, `circles`, `fills`, `volumes`, `extrusions`), their
    /// defaults those the public API declares (`LineStyle`… in the `api.rs` files, which are not compiled: the test
    /// `feature_layers_style` compares the two)
    fn of(kind: &str, reading: &mut Reading<'_>) -> Result<Self, String> {
        Ok(match kind {
            "lines" => Self::Line {
                color: Binding::of(reading, "color", BLACK)?,
                width: Binding::of(reading, "width", Stops::constant(1.0))?,
            },
            "circles" => Self::Circle {
                color: Binding::of(reading, "color", BLACK)?,
                radius: Binding::of(reading, "radius", Stops::constant(5.0))?,
                stroke_color: Binding::of(reading, "strokeColor", [1.0; 4])?,
                stroke_width: Binding::of(reading, "strokeWidth", Stops::constant(0.0))?,
            },
            "fills" => Self::Fill {
                color: Binding::of(reading, "color", BLACK)?,
            },
            "volumes" => Self::Volume {
                color: Binding::of(reading, "color", css("#1c7ed6"))?,
                outline_color: Binding::of(reading, "outlineColor", None)?,
                outline_width: Binding::of(reading, "outlineWidth", Stops::constant(1.5))?,
            },
            "extrusions" => Self::Extrusion {
                color: Binding::of(reading, "color", css("#e4e1dc"))?,
                // Not the public default of 6 metres: a building of unknown height is not drawn, rather than given one
                height: Binding::of(reading, "height", Stops::constant(0.0))?,
                base: Binding::of(reading, "base", Stops::constant(0.0))?,
            },
            _ => return Err(format!("no feature layer of kind {kind}")),
        })
    }

    /// The geometry its features are read as by an expression (`["geometry-type"]`) where theirs is not given
    /// (`Identities`)
    fn geometry_type(&self) -> GeometryType {
        match self {
            Self::Line { .. } => GeometryType::Line,
            Self::Circle { .. } => GeometryType::Point,
            Self::Fill { .. } | Self::Volume { .. } | Self::Extrusion { .. } => GeometryType::Polygon,
        }
    }

    /// Whether every feature has the same style
    fn is_constant(&self) -> bool {
        match self {
            Self::Line { color, width } => color.is_constant() && width.is_constant(),
            Self::Circle {
                color,
                radius,
                stroke_color,
                stroke_width,
            } => {
                color.is_constant() && radius.is_constant() && stroke_color.is_constant() && stroke_width.is_constant()
            }
            Self::Fill { color } => color.is_constant(),
            Self::Volume {
                color,
                outline_color,
                outline_width,
            } => color.is_constant() && outline_color.is_constant() && outline_width.is_constant(),
            Self::Extrusion { color, height, base } => {
                color.is_constant() && height.is_constant() && base.is_constant()
            }
        }
    }

    /// The floats of feature `index`'s table (`FLOATS`): its color, its second color, its two sizes
    fn write(&self, index: usize, context: &Context, out: &mut [f32]) {
        let (color, second, size, size2) = match self {
            Self::Line { color, width } => (
                color.at(index, context),
                BLACK,
                width.at(index, context),
                Stops::default(),
            ),
            Self::Circle {
                color,
                radius,
                stroke_color,
                stroke_width,
            } => (
                color.at(index, context),
                stroke_color.at(index, context),
                radius.at(index, context),
                stroke_width.at(index, context),
            ),
            Self::Fill { color } => (color.at(index, context), BLACK, Stops::default(), Stops::default()),
            Self::Volume {
                color,
                outline_color,
                outline_width,
            } => {
                let color = color.at(index, context);

                (
                    color,
                    outline_color.at(index, context).unwrap_or(color),
                    outline_width.at(index, context),
                    Stops::default(),
                )
            }
            Self::Extrusion { color, height, base } => (
                color.at(index, context),
                NONE,
                height.at(index, context),
                base.at(index, context),
            ),
        };

        out[COLOR..COLOR + 4].copy_from_slice(&color);
        out[SECOND_COLOR..SECOND_COLOR + 4].copy_from_slice(&second);
        out[SIZE..SIZE + 8].copy_from_slice(&size.floats());
        out[SIZE2..SIZE2 + 8].copy_from_slice(&size2.floats());
    }
}

/// Which features are drawn, by the filter
#[derive(Debug)]
enum Keep {
    /// All
    All,
    /// Those a MapLibre filter expression keeps
    Expression(Filter),
    /// Those the application's predicate kept, in their order
    PerFeature(Vec<bool>),
}

impl Keep {
    /// From a style's `filter`: a MapLibre expression, the application's answers one by one, or none
    fn of(filter: Option<&Json>, compiler: &mut Compiler) -> Self {
        match filter {
            None | Some(Json::Null) => Self::All,
            Some(json) => match per_feature(json) {
                Some(values) => Self::PerFeature(values.iter().map(|v| matches!(v, Json::Bool(true))).collect()),
                None => Self::Expression(Filter::compile(Some(json), compiler)),
            },
        }
    }
}

/// Colors of the values `setValues` gives: 256 RGBA texels over a range of values
#[derive(Clone, Debug, PartialEq)]
pub struct Ramp {
    /// The texels, RGBA bytes
    pub rgba: Vec<u8>,
    /// The value of the first texel
    pub min: f32,
    /// The value of the last texel
    pub max: f32,
}

impl Ramp {
    /// From its stops (`[[value, color], …]`, in any order, linear between them); None without any
    ///
    /// # Errors
    ///
    /// One of its colors is not a CSS color
    fn of(json: &Json) -> Result<Option<Self>, String> {
        let stops: Vec<(f64, &str)> = json
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|stop| match stop.as_array()?.as_slice() {
                [value, color] => Some((value.as_f64()?, color.as_str().unwrap_or_default())),
                _ => None,
            })
            .collect();

        for (_, color) in &stops {
            css_color("ramp", color)?;
        }

        let values = stops.iter().map(|stop| stop.0);
        let (Some(min), Some(max)) = (values.clone().reduce(f64::min), values.reduce(f64::max)) else {
            return Ok(None);
        };

        Ok(Some(Self {
            rgba: ramp_of(stops.iter().copied()),
            min: min as f32,
            max: max as f32,
        }))
    }
}

/// A feature layer's style as the page gives it, its expressions compiled
#[derive(Debug)]
pub struct FeatureStyle {
    look: Look,
    keep: Keep,
    time: Option<FeatureTime>,
    /// The ramp of the values, if any
    pub ramp: Option<Ramp>,
    /// The layer-wide style: opacity, zooms, visibility
    pub layer: LayerStyle,
    /// The operators of its expressions isard does not know (they give no value)
    unsupported: BTreeSet<String>,
    /// By the name of its value, the first text given for a feature that is not a color
    not_colors: BTreeMap<String, String>,
}

impl FeatureStyle {
    /// What to say in the console: the operators isard does not know, the colors of features that are not one (once for
    /// each value of the style), those `said` already left out
    #[must_use]
    pub fn unsupported_warnings(&self, said: &mut BTreeSet<String>) -> Vec<String> {
        let mut warnings = warnings_of(&self.unsupported, said);

        warnings.extend(
            self.not_colors
                .iter()
                .filter(|(key, _)| said.insert((*key).clone()))
                .map(|(key, css)| {
                    format!("isard: {key}: \"{css}\", given for a feature, is not a CSS color: its default drawn")
                }),
        );

        warnings
    }

    /// From the JSON of a layer's style (`kind`: `lines`, `circles`, `fills`, `extrusions`, `volumes`): the public
    /// API's names (`color`, `width`, `strokeColor`…, `opacity`, `minZoom`, `maxZoom`, `visible`, `filter`, `time`,
    /// `ramp`), each value a constant, zoom stops, an expression or `{ "values": […] }` (what the application's
    /// function gave)
    ///
    /// # Errors
    /// If the text is not JSON, the kind is not a feature layer's, or a color (a constant, the ramp's) is not one
    pub fn parse(kind: &str, text: &str) -> Result<Self, String> {
        let style = json_of(text)?;
        let mut reading = Reading {
            style: &style,
            compiler: Compiler::default(),
            not_colors: BTreeMap::new(),
        };
        let look = Look::of(kind, &mut reading)?;
        let Reading {
            mut compiler,
            not_colors,
            ..
        } = reading;
        let keep = Keep::of(style.get("filter"), &mut compiler);
        let time = style.get("time").filter(|t| t.is_object()).map(|t| FeatureTime {
            start: t.get("start").and_then(Json::as_str).map(str::to_owned),
            end: t.get("end").and_then(Json::as_str).map(str::to_owned),
        });
        let layer = layer_style(&style);

        note_zoom(&style, &mut compiler);

        Ok(Self {
            look,
            keep,
            time,
            ramp: style.get("ramp").map(Ramp::of).transpose()?.flatten(),
            layer,
            unsupported: compiler.unsupported,
            not_colors,
        })
    }

    /// Whether it reads the features' properties: an expression, a filter expression, dates
    #[must_use]
    pub fn reads_properties(&self) -> bool {
        matches!(self.keep, Keep::Expression(_)) || self.time.is_some() || !self.look_reads_nothing()
    }

    /// Whether its values read no property (constants and the application's values only)
    fn look_reads_nothing(&self) -> bool {
        fn plain<T>(b: &Binding<T>) -> bool {
            !matches!(b, Binding::Expression(..))
        }

        match &self.look {
            Look::Line { color, width } => plain(color) && plain(width),
            Look::Circle {
                color,
                radius,
                stroke_color,
                stroke_width,
            } => plain(color) && plain(radius) && plain(stroke_color) && plain(stroke_width),
            Look::Fill { color } => plain(color),
            Look::Volume {
                color,
                outline_color,
                outline_width,
            } => plain(color) && plain(outline_color) && plain(outline_width),
            Look::Extrusion { color, height, base } => plain(color) && plain(height) && plain(base),
        }
    }
}

/// A change of a feature layer's style that leaves its features' look as it is: its layer-wide style, and its filter if
/// that changed
#[derive(Debug)]
pub struct LayerRestyle {
    /// The layer-wide style: opacity, zooms, visibility
    pub layer: LayerStyle,
    /// The new filter, compiled; None: the one it had
    keep: Option<Keep>,
    unsupported: BTreeSet<String>,
}

impl LayerRestyle {
    /// From the JSON of the changed style: `opacity`, `minZoom`, `maxZoom`, `visible`, and `filter` if it changed (null:
    /// none any more), written as `FeatureStyle::parse` reads them
    ///
    /// # Errors
    /// If the text is not JSON
    pub fn parse(text: &str) -> Result<Self, String> {
        let style = json_of(text)?;
        let mut compiler = Compiler::default();
        let keep = style
            .get("filter")
            .is_some()
            .then(|| Keep::of(style.get("filter"), &mut compiler));

        note_zoom(&style, &mut compiler);

        Ok(Self {
            layer: layer_style(&style),
            keep,
            unsupported: compiler.unsupported,
        })
    }

    /// As `FeatureStyle::unsupported_warnings`
    #[must_use]
    pub fn unsupported_warnings(&self, said: &mut BTreeSet<String>) -> Vec<String> {
        warnings_of(&self.unsupported, said)
    }
}

/// A style's JSON, read
fn json_of(text: &str) -> Result<Json, String> {
    Json::parse(text).map_err(|e| format!("a feature style that is not JSON (at byte {})", e.at))
}

/// The layer-wide values of a style, those not given at their defaults
fn layer_style(style: &Json) -> LayerStyle {
    let opacity = stops_of(style.get("opacity").unwrap_or(&Json::Number(1.0)));

    LayerStyle {
        opacity: [opacity.zooms, opacity.values],
        min_zoom: style.get("minZoom").and_then(Json::as_f64).unwrap_or(0.0),
        max_zoom: style.get("maxZoom").and_then(Json::as_f64).unwrap_or(24.0),
        visible: !matches!(style.get("visible"), Some(Json::Bool(false))),
    }
}

/// Notes an expression reading the zoom among the operators isard does not know: the features are evaluated once, at
/// zoom 0
fn note_zoom(style: &Json, compiler: &mut Compiler) {
    if let Json::Object(entries) = style
        && entries.iter().any(|(_, value)| asks_for_zoom(value))
    {
        compiler.unsupported.insert("zoom".to_owned());
    }
}

/// What to say in the console of the operators `unsupported`, those `said` already left out
fn warnings_of(unsupported: &BTreeSet<String>, said: &mut BTreeSet<String>) -> Vec<String> {
    unsupported
        .iter()
        .filter(|operator| said.insert((*operator).clone()))
        .map(|operator| format!("isard: the style expression \"{operator}\" is not supported"))
        .collect()
}

/// A feature's properties as an expression reads them: one object of the JSON list the page gave
impl Properties for Json {
    fn get(&self, name: &Name) -> Option<Value<'_>> {
        self.get_text(&name.text)
    }

    fn get_text(&self, name: &str) -> Option<Value<'_>> {
        Json::get(self, name).map(value_of)
    }
}

/// A JSON value as an expression reads it (an object as no value)
pub(super) fn value_of(json: &Json) -> Value<'_> {
    match json {
        Json::Null | Json::Object(_) => Value::Null,
        Json::Bool(b) => Value::Bool(*b),
        Json::Number(n) => Value::Number(*n),
        Json::String(s) => Value::str(s),
        Json::Array(list) => Value::Array(list.iter().map(value_of).collect()),
    }
}

/// The features of a layer (or of a batch of buildings) as their style sees them: their properties, their style, the
/// map's time, and what it last gave
#[derive(Debug, Default)]
pub struct StyledFeatures {
    count: usize,
    properties: Vec<Json>,
    identities: Identities,
    style: Option<FeatureStyle>,
    /// When each feature stands, read from its properties for the style's `time`: from, until (ms)
    spans: Vec<[f64; 2]>,
    now: f64,
    mask: Vec<u8>,
}

impl StyledFeatures {
    /// `count` features, without properties or style yet
    #[must_use]
    pub fn new(count: usize) -> Self {
        Self {
            count,
            ..Self::default()
        }
    }

    /// The features' properties, a JSON list of objects in their order (read by the expressions, the filter, the
    /// dates)
    ///
    /// # Errors
    /// If the text is not a JSON list
    pub fn set_properties(&mut self, text: &str) -> Result<(), String> {
        match Json::parse(text) {
            Ok(Json::Array(records)) => {
                self.properties = records;
                self.spans.clear();

                Ok(())
            }
            _ => Err("feature properties that are not a JSON list".to_owned()),
        }
    }

    /// The features' geometry types and ids, for a style whose expressions read them
    pub fn set_identities(&mut self, identities: Identities) {
        self.identities = identities;
    }

    /// The style, evaluated at the map's time `now` (ms since 1970): each feature's `FLOATS`, and the mask
    pub fn set_style(&mut self, style: FeatureStyle, now: f64) -> (Vec<f32>, &[u8]) {
        self.spans.clear();
        self.now = now;
        self.style = Some(style);

        let floats = self.floats();

        self.mask = self.drawn();

        (floats, &self.mask)
    }

    /// The filter of `change`, over the style last set: the new mask. None without another filter, or without a style
    pub fn refilter(&mut self, change: LayerRestyle) -> Option<&[u8]> {
        self.style.as_mut()?.keep = change.keep?;
        self.mask = self.drawn();

        Some(&self.mask)
    }

    /// The style last set
    #[must_use]
    pub fn style(&self) -> Option<&FeatureStyle> {
        self.style.as_ref()
    }

    /// The map's time changed: the new mask if other features stand then
    pub fn set_time(&mut self, now: f64) -> Option<&[u8]> {
        self.now = now;
        if self.style.as_ref().is_none_or(|s| s.time.is_none()) {
            return None;
        }

        let mask = self.drawn();

        if mask == self.mask {
            return None;
        }
        self.mask = mask;

        Some(&self.mask)
    }

    /// The context an expression reads feature `index` in, of the layer's `kind` where its own type is not given
    fn context(&self, index: usize, kind: GeometryType) -> Context<'_> {
        Context {
            zoom: 0.0,
            geometry_type: match self.identities.geometry_type(index) {
                GeometryType::Unknown => kind,
                own => own,
            },
            id: self.identities.id(index),
            properties: self
                .properties
                .get(index)
                .map_or(&NoProperties, |record| record as &dyn Properties),
        }
    }

    /// Each feature's floats; the first copied to the others when the style is the same for all
    fn floats(&self) -> Vec<f32> {
        let mut out = vec![0.0; self.count * FLOATS];
        let Some(style) = &self.style else {
            return out;
        };
        let kind = style.look.geometry_type();

        let features = out.as_chunks_mut::<FLOATS>().0;

        if style.look.is_constant() {
            // The first feature's, copied to the others
            if let Some((first, others)) = features.split_first_mut() {
                style.look.write(0, &self.context(0, kind), first);
                others.fill(*first);
            }
        } else {
            for (index, floats) in features.iter_mut().enumerate() {
                style.look.write(index, &self.context(index, kind), floats);
            }
        }

        out
    }

    /// The features drawn: 255 for those the filter keeps that stand at the map's time, 0 for the others
    fn drawn(&mut self) -> Vec<u8> {
        if let Some(time) = self.style.as_ref().and_then(|s| s.time.as_ref())
            && self.spans.len() != self.count
        {
            self.spans = (0..self.count)
                .map(|i| {
                    span(time.properties().map(|key| {
                        let value = self.properties.get(i)?.get(key?)?;

                        dates::of_property(value.as_f64(), value.as_str())
                    }))
                })
                .collect();
        }

        let mut mask = vec![255; self.count];
        let Some(style) = &self.style else {
            return mask;
        };
        let kind = style.look.geometry_type();

        match &style.keep {
            Keep::All => {}
            Keep::Expression(filter) => mask.iter_mut().enumerate().for_each(|(i, m)| {
                if !filter.holds(&self.context(i, kind)) {
                    *m = 0;
                }
            }),
            Keep::PerFeature(kept) => mask.iter_mut().zip(kept).for_each(|(m, &k)| {
                if !k {
                    *m = 0;
                }
            }),
        }
        if style.time.is_some() {
            mask.iter_mut().zip(&self.spans).for_each(|(m, &span)| {
                if !stands_at(span, self.now) {
                    *m = 0;
                }
            });
        }

        mask
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_style_following_the_zoom_by_an_expression_is_warned_about() {
        let warned = |width: &str| {
            FeatureStyle::parse("lines", &format!(r#"{{"width":{width}}}"#))
                .expect("a style")
                .unsupported_warnings(&mut BTreeSet::new())
                .len()
        };

        assert_eq!(warned(r#"["interpolate",["linear"],["zoom"],10,1,16,6]"#), 1);
        assert_eq!(warned("[[10,1],[16,6]]"), 0);
        assert_eq!(warned(r#"["get","zoom"]"#), 0);
    }

    #[test]
    fn a_feature_s_own_geometry_type_and_id_are_read_the_layer_s_kind_without_them() {
        let style = |filter: &str| {
            let text = format!(r#"{{ "color": "red", "filter": {filter} }}"#);

            FeatureStyle::parse("lines", &text).expect("a style")
        };
        let mut features = StyledFeatures::new(3);

        // An outlined polygon, a line, a collection
        features.set_identities(Identities::new(&[3, 2, 0], vec![7.0, 8.0, f64::NAN]));
        assert_eq!(
            features
                .set_style(style(r#"["==", ["geometry-type"], "LineString"]"#), 0.0)
                .1,
            [0, 255, 255]
        );
        assert_eq!(
            features.set_style(style(r#"["==", "$type", "Polygon"]"#), 0.0).1,
            [255, 0, 0]
        );
        assert_eq!(features.set_style(style(r#"["==", ["id"], 8]"#), 0.0).1, [0, 255, 0]);
    }

    #[test]
    fn another_filter_changes_the_mask_alone_and_the_layer_s_values_leave_it() {
        let style = r#"{ "color": "red", "time": { "start": "from" }, "filter": ["==", ["get", "kind"], "a"] }"#;
        let mut features = StyledFeatures::new(3);

        features
            .set_properties(r#"[{ "kind": "a" }, { "kind": "b" }, { "kind": "b", "from": "2020-06-01" }]"#)
            .expect("properties");
        assert_eq!(
            features
                .set_style(FeatureStyle::parse("lines", style).expect("a style"), 0.0)
                .1,
            [255, 0, 0]
        );

        let restyled = |text: &str| LayerRestyle::parse(text).expect("a change");
        let hidden = restyled(r#"{ "opacity": 0.5, "minZoom": 3, "visible": false }"#);

        assert_eq!(
            (hidden.layer.visible, hidden.layer.min_zoom, hidden.layer.max_zoom),
            (false, 3.0, 24.0)
        );
        assert_eq!(features.refilter(hidden), None);
        // The third does not stand yet at the map's time, which the filter leaves as it is
        assert_eq!(
            features.refilter(restyled(r#"{ "filter": ["==", ["get", "kind"], "b"] }"#)),
            Some([0, 255, 0].as_slice())
        );
        assert_eq!(
            features.refilter(restyled(r#"{ "filter": { "values": [true, false, true] } }"#)),
            Some([255, 0, 0].as_slice())
        );
        assert_eq!(
            features.refilter(restyled(r#"{ "filter": null }"#)),
            Some([255, 255, 0].as_slice())
        );
        assert_eq!(features.set_time(1.6e12), Some([255, 255, 255].as_slice()));
    }

    #[test]
    fn a_constant_color_that_is_not_one_is_refused_with_its_option() {
        for (kind, option) in [
            ("lines", "color"),
            ("circles", "color"),
            ("circles", "strokeColor"),
            ("fills", "color"),
            ("volumes", "color"),
            ("volumes", "outlineColor"),
            ("extrusions", "color"),
        ] {
            let refused = FeatureStyle::parse(kind, &format!(r#"{{ "{option}": "nocolor" }}"#)).expect_err("refused");

            assert_eq!(refused, format!("{option}: \"nocolor\" is not a CSS color"), "{kind}");
        }

        let ramp = r##"{ "ramp": [[0, "#fff"], [9, "nocolor"]] }"##;

        assert_eq!(
            FeatureStyle::parse("fills", ramp).expect_err("refused"),
            "ramp: \"nocolor\" is not a CSS color"
        );
    }

    #[test]
    fn a_feature_s_color_that_is_not_one_is_the_default_and_said_once() {
        let text = r#"{ "strokeColor": { "values": ["nocolor", "neither", "red"] } }"#;
        let style = FeatureStyle::parse("circles", text).expect("a style");
        let mut said = BTreeSet::new();

        assert_eq!(
            style.unsupported_warnings(&mut said),
            ["isard: strokeColor: \"nocolor\", given for a feature, is not a CSS color: its default drawn"]
        );
        assert_eq!(style.unsupported_warnings(&mut said), [""; 0]);

        let mut features = StyledFeatures::new(3);
        let (floats, _) = features.set_style(style, 0.0);
        let stroke = |feature: usize| &floats[feature * FLOATS + SECOND_COLOR..feature * FLOATS + SECOND_COLOR + 4];

        assert_eq!(stroke(0), [1.0; 4]);
        assert_eq!(stroke(2), [1.0, 0.0, 0.0, 1.0]);
    }

    #[test]
    fn a_feature_past_the_values_given_takes_the_style_s_default() {
        let style = FeatureStyle::parse(
            "circles",
            r#"{ "radius": { "values": [2] }, "color": { "values": [] } }"#,
        );
        let mut features = StyledFeatures::new(2);
        let (floats, _) = features.set_style(style.expect("a style"), 0.0);
        let radius = |feature: usize| floats[feature * FLOATS + SIZE + 4];

        // The public API's default: a radius of 5, black
        assert_eq!([radius(0), radius(1)], [2.0, 5.0]);
        assert_eq!(floats[FLOATS + COLOR..FLOATS + COLOR + 4], BLACK);
    }
}
