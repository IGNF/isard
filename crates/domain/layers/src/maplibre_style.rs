//! A MapLibre style, as isard reads it: its layers, their filters and their paint and layout values, expressions and
//! legacy functions compiled once and evaluated as MapLibre evaluates them (`tests/fixtures/maplibre-style.json`, from
//! `@maplibre/maplibre-gl-style-spec`), translated into the style of each feature the engine draws
//! (`isard-data::style`). `vector_tiles` and `labels` read it.
//!
//! - `expression`: the expressions and legacy functions, compiled, evaluated for a feature at a zoom
//! - `filter`: a layer's filter, legacy parts and expressions
//! - `function`: the legacy functions, written as the expressions MapLibre converts them to
//! - `json`: the style's JSON, read and written back
//! - `known_styles`: the vector styles isard knows by name and their credits (`data/vector-styles.json`)
//! - `load`: a style loaded, its vector source resolved (its TileJSON fetched), its raster sources
//! - `color`: CSS colors
//! - `value`: the values expressions take and give
//! - `paint`: a layer's paint values for a feature, as the engine's style of its primitive
//! - `rule`: a layer read as the rule a vector layer draws it by, its values of the zoom as curves
//! - `rasters`: a style's raster layers, shown under its vectors by raster layers of the map
//! - `tile_properties`: a vector tile's feature's properties, as the expressions read them
//! - `sprites`: a style's sprites, their index read and their images cut into the icon atlas
//!
//! Its glyphs are read by `crate::labels::glyphs`, its archived sources (`PMTiles`, `MBTiles`) by the host
//! (`load::Archives`).

pub mod color;
pub mod expression;
pub mod filter;
pub mod function;
pub mod json;
pub mod known_styles;
pub mod load;
pub mod paint;
pub mod rasters;
pub mod rule;
pub mod sprites;
pub(crate) mod tile_properties;
pub mod value;

use expression::{Compiler, Expression};
use filter::Filter;
use json::Json;
use std::fmt;

/// Whether a style layer is shown (its `visibility`)
pub(crate) fn visible(layer: &json::Json) -> bool {
    let visibility = layer.get("layout").and_then(|layout| layout.get("visibility"));

    visibility.and_then(json::Json::as_str) != Some("none")
}

/// The zooms a style layer shows from and up to (`minzoom`, `maxzoom`), every one by default
pub(crate) fn zoom_range(layer: &json::Json) -> [f64; 2] {
    [("minzoom", 0.0), ("maxzoom", 24.0)]
        .map(|(key, fallback)| layer.get(key).and_then(json::Json::as_f64).unwrap_or(fallback))
}

/// What a style layer draws, as the vector tiles draw it: a background as a fill, a `fill-extrusion` as buildings
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Drawn {
    /// `fill`: polygons
    Fill,
    /// `background`: the whole tile
    Background,
    /// `line`: lines and polygons' rings
    Line,
    /// `circle`: points
    Circle,
    /// `fill-extrusion`: polygons raised into buildings
    Extrusion,
}

impl Drawn {
    /// What a layer of type `kind` draws as vectors; None for the others (symbols, rasters)
    #[must_use]
    pub fn of(kind: &str) -> Option<Self> {
        match kind {
            "fill" => Some(Self::Fill),
            "background" => Some(Self::Background),
            "line" => Some(Self::Line),
            "circle" => Some(Self::Circle),
            "fill-extrusion" => Some(Self::Extrusion),
            _ => None,
        }
    }
}

/// A layer of a style
#[derive(Debug)]
pub struct StyleLayer {
    /// Its id
    pub id: String,
    /// Its type, as the style writes it (`fill`, `symbol`…)
    pub kind: String,
    /// What it draws as vectors; None for the others (symbols, rasters)
    pub drawn: Option<Drawn>,
    /// The layer of its source it draws
    pub source_layer: String,
    /// The features it draws
    pub filter: Filter,
    /// Its paint values, compiled
    pub paint: paint::Paint,
}

/// A style's layers, compiled
#[derive(Debug)]
pub struct Style {
    /// Its layers, in drawing order
    pub layers: Vec<StyleLayer>,
    /// The names of the properties its expressions read, by number (`expression::Name::id`)
    pub names: Vec<String>,
    /// The last zoom at which a color of its drawn layers changes, then the last at which another of their paint values
    /// does (`f64::INFINITY`: one follows the zoom without end)
    pub last_stops: [f64; 2],
    /// The operators of its expressions isard does not know (they give no value)
    pub unsupported: Vec<String>,
}

/// Why a style cannot be read
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Error {
    /// Its text is not JSON: where reading it stopped
    Json(json::Malformed),
    /// It has no list of layers
    NoLayers,
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::Json(json::Malformed { at }) => write!(f, "maplibre style: not JSON, from byte {at}"),
            Error::NoLayers => write!(f, "maplibre style: no list of layers"),
        }
    }
}

impl std::error::Error for Error {}

impl Style {
    /// A style from its JSON text: a whole style, or its list of layers alone
    ///
    /// # Errors
    ///
    /// The text is not JSON, or holds no list of layers (`Error`)
    pub fn parse(text: &str) -> Result<Self, Error> {
        Self::from_json(&Json::parse(text).map_err(Error::Json)?)
    }

    /// A style from its JSON read: a whole style, or its list of layers alone
    ///
    /// # Errors
    ///
    /// It holds no list of layers (`Error::NoLayers`)
    pub fn from_json(json: &Json) -> Result<Self, Error> {
        let layers = match json {
            Json::Array(layers) => layers,
            Json::Object(_) => json.get("layers").and_then(Json::as_array).ok_or(Error::NoLayers)?,
            _ => return Err(Error::NoLayers),
        };
        let mut compiler = Compiler::default();
        let layers: Vec<StyleLayer> = layers.iter().map(|l| StyleLayer::compile(l, &mut compiler)).collect();

        Ok(Self {
            last_stops: layers
                .iter()
                .filter(|layer| layer.drawn.is_some())
                .map(|layer| layer.paint.last_stops())
                .fold([0.0; 2], |[color, other], [c, o]| [color.max(c), other.max(o)]),
            layers,
            names: compiler.names().to_vec(),
            unsupported: compiler.unsupported.into_iter().collect(),
        })
    }
}

impl StyleLayer {
    fn compile(json: &Json, compiler: &mut Compiler) -> Self {
        let text = |key: &str| json.get(key).and_then(Json::as_str).unwrap_or_default().to_owned();
        let kind = text("type");
        let drawn = Drawn::of(&kind);
        let paint = json.get("paint");

        Self {
            id: text("id"),
            filter: Filter::compile(json.get("filter"), compiler),
            paint: paint::Paint::compile(&kind, drawn, paint, compiler),
            source_layer: text("source-layer"),
            kind,
            drawn,
        }
    }
}

/// A value of the style's JSON, compiled (None: not set)
fn compiled(json: Option<&Json>, key: &str, compiler: &mut Compiler) -> Option<Expression> {
    json.and_then(|j| j.get(key)).map(|v| compiler.value(v))
}
