//! The label candidates of a vector tile: the texts and icons of a style's `symbol` layers for the tile's features, in
//! style terms evaluated at the tile's zoom (text, font, size, colors, anchor, overlap rules, icon), each at its place
//! (longitude, latitude) and, along a line, with its direction and the line around it. Points labelled where they are
//! (on the roof of a building under them, when asked), lines labelled every `symbol-spacing`: the texts at `MapLibre`'s
//! places (`getAnchors`, the lines of one text joined first), icons alone from half a spacing in, isard's own; polygons
//! at their pole of inaccessibility. Checked against
//! the TypeScript written first (`tests/fixtures/label-candidates.json`, `tests/label_candidates.rs`).

use crate::labels::pole::pole_of_inaccessibility;
use crate::maplibre_style::color::{Color, parse_css_color};
use crate::maplibre_style::expression::{Compiler, Context, Expression, Properties};
use crate::maplibre_style::filter::Filter;
use crate::maplibre_style::json::Json;
use crate::maplibre_style::tile_properties::{TileProperties, key_indices};
use crate::maplibre_style::value::Value;
use crate::mvt::{GeometryType, TileFeature, TileLayer, polygons};
use glam::DVec2;
use isard_geodesy::crs::lon_lat;
use isard_graphic_engine::scene::clip::clip_line;
use isard_graphic_engine::scene::lines::{self, Piece};
use isard_graphic_engine::scene::text::{IconImage, allows_letter_spacing};
use std::collections::HashMap;

/// The line kept on each side of a text along it (CSS pixels): half the longest text that follows a line's bends
const PATH_PIXELS: f64 = 300.0;
/// A character's width in ems where its font's glyphs are not known (no glyph URL, a range that failed to load):
/// Noto Sans' average on street names is near 0.47
const GLYPH_EM: f64 = 0.47;
/// Squares across a tile of the grid the buildings are found by
const ROOF_GRID: usize = 16;
/// The font of labels that name none
pub const DEFAULT_FONT: &str = "Noto Sans Regular";

/// How a text or an icon meets the others (`*-allow-overlap`, `*-ignore-placement`)
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Overlap {
    /// Shown only where nothing is, and taking its place
    #[default]
    Never,
    /// Shown over the others, still taking its place
    Allow,
    /// Shown only where nothing is, taking no place
    Ignore,
    /// Shown over the others, taking no place
    Always,
}

/// A size: a number, or a curve of the zoom (zoom, value), linear between its stops
#[derive(Clone, Debug, PartialEq)]
pub enum Size {
    /// The same at every zoom
    Fixed(f64),
    /// By zoom
    Stops(Vec<[f64; 2]>),
}

/// The icon of a label, in style terms evaluated at the tile's zoom
#[derive(Clone, Debug, PartialEq)]
pub struct CandidateIcon {
    /// Its image in the style's sprite
    pub image: String,
    /// Its size against the sprite's, `icon-size`
    pub size: Size,
    /// The side or corner at its place, `*-anchor`
    pub anchor: String,
    /// How far it is moved from its place (its own pixels)
    pub offset: [f64; 2],
    /// Its turn (degrees clockwise)
    pub rotate: f64,
    /// Turned with the map (`map`, `auto` along a line), else facing the screen
    pub with_map: bool,
    /// How it meets the others
    pub overlap: Overlap,
    /// The text shown without it where it does not fit
    pub optional: bool,
    /// `icon-text-fit`: `none`, `width`, `height` or `both`
    pub fit: String,
    /// `icon-text-fit-padding`: top, right, bottom, left
    pub padding: [f64; 4],
    /// Its color (an SDF icon's, or the text's)
    pub color: Color,
    /// Its opacity
    pub opacity: f64,
}

/// A run of a label's text with its own scale and font (a GeoJSON layer's `TextPart`, `MapLibre`'s `format`)
#[derive(Clone, Debug, PartialEq)]
pub struct CandidatePart {
    /// Its characters
    pub text: String,
    /// Its size against the label's
    pub scale: f64,
    /// Its font
    pub font: String,
}

/// A label to shape and place, in style terms evaluated at the tile's zoom
#[derive(Clone, Debug, PartialEq)]
pub struct Candidate {
    /// Its style layer's index among all the style's layers: higher ones are placed first
    pub layer: usize,
    /// Its text, empty for an icon alone
    pub text: String,
    /// Its text in runs of their own scale and font, when it has several; empty: `text` in `font` at scale 1
    pub parts: Vec<CandidatePart>,
    /// Longitude and latitude (degrees)
    pub at: DVec2,
    /// On a line: the direction there (degrees of longitude and latitude)
    pub along: Option<DVec2>,
    /// A text along a line: the line around it (longitudes and latitudes), as long before it as after it, for the
    /// text to follow its bends
    pub path: Option<Vec<DVec2>>,
    /// Its text runs along the line (`symbol-placement: line`, `text-rotation-alignment` not `viewport`)
    pub text_along: bool,
    /// Its text along the line lies on the ground (`lies_on_ground`), else it faces the screen
    pub text_on_ground: bool,
    /// The icon shown without the text where the text does not fit
    pub text_optional: bool,
    /// A text along a line: CSS pixels within which it is not shown where the same text shows (half its
    /// `symbol-spacing`, as `MapLibre`'s)
    pub repeat: Option<f64>,
    /// Its icon
    pub icon: Option<CandidateIcon>,
    /// Over the ground (the buildings' units): a point in a building of the style's, on its roof
    pub height: Option<f64>,
    /// The font its text is shaped with
    pub font: String,
    /// Its text's size (CSS pixels), `text-size`
    pub size: Size,
    /// Its text's color
    pub color: Color,
    /// Its halo's color
    pub halo_color: Color,
    /// Its halo's width (CSS pixels)
    pub halo_width: f64,
    /// The side or corner at its place, `*-anchor`
    pub anchor: String,
    /// How far its text is moved from its place (ems)
    pub offset: [f64; 2],
    /// Past this width (ems) its lines wrap
    pub max_width: f64,
    /// From one baseline to the next (ems)
    pub line_height: f64,
    /// Between its letters, added to their advances (ems)
    pub letter_spacing: f64,
    /// How it meets the others
    pub overlap: Overlap,
}

/// A layer's `text-field` or `icon-image`: a text with `{property}` tokens, one by zoom (`{ "stops": … }`), or an
/// expression
#[derive(Debug)]
enum Field {
    Tokens(String),
    TokensByZoom(Expression),
    Expression(Expression),
}

/// The values that are not a label's style: they may change with the feature and its style not
const READ_APART: [&str; 3] = ["text-field", "icon-image", "symbol-sort-key"];
/// The precision of a polygon's label point, a share of the tile: `MapLibre`'s 16 units of a tile of 8192
const POLE_PRECISION: f64 = 16.0 / 8192.0;

/// A style layer's values, compiled: by key, layout and paint together (a symbol layer's names do not repeat)
#[derive(Debug)]
struct Values {
    by_key: Vec<(String, Expression, Json)>,
    /// Whether one of them reads the feature (else they are the same for every feature at a zoom)
    read_feature: bool,
}

/// A `symbol` or `fill-extrusion` layer of the style, compiled once
#[derive(Debug)]
struct CompiledLayer {
    /// Its index among all the style's layers
    index: usize,
    source_layer: String,
    filter: Filter,
    /// Hidden (`visibility: none`), or shown from `min_zoom` up to `max_zoom`
    visible: bool,
    min_zoom: f64,
    max_zoom: f64,
    text: Option<Field>,
    icon: Option<Field>,
    values: Values,
}

impl CompiledLayer {
    fn shown(&self, zoom: f64) -> bool {
        self.visible && zoom >= self.min_zoom && zoom < self.max_zoom
    }
}

/// What the labels of a style read: its `symbol` layers and the buildings labels stand on (`fill-extrusion`)
#[derive(Debug)]
pub struct LabelStyle {
    labels: Vec<CompiledLayer>,
    buildings: Vec<CompiledLayer>,
    /// The property names its expressions read, numbered as they find them
    names: Vec<String>,
    /// The images of its sprites its icons show, by name (`with_sprites`)
    pub sprite: HashMap<String, IconImage>,
}

impl LabelStyle {
    /// Its `symbol` and `fill-extrusion` layers compiled from a style's JSON (the style, or its list of layers)
    #[must_use]
    pub fn from_json(style: &Json) -> Self {
        let layers = style
            .as_array()
            .or_else(|| style.get("layers").and_then(Json::as_array));
        let mut compiler = Compiler::default();
        let (mut labels, mut buildings) = (Vec::new(), Vec::new());

        for (index, json) in layers.into_iter().flatten().enumerate() {
            match json.get("type").and_then(Json::as_str) {
                Some("symbol") => labels.push(CompiledLayer::compile(index, json, &mut compiler)),
                Some("fill-extrusion") => buildings.push(CompiledLayer::compile(index, json, &mut compiler)),
                _ => {}
            }
        }

        Self {
            labels,
            buildings,
            names: compiler.names().to_vec(),
            sprite: HashMap::new(),
        }
    }

    /// With the images of its style's sprites (`[{"id", "index"}]`, `maplibre_style::sprites::images_of_sprites`), their places left
    /// out: the icon atlas has them
    #[must_use]
    pub fn with_sprites(mut self, sprites: &Json) -> Self {
        self.sprite = crate::maplibre_style::sprites::images_of_sprites(sprites);

        self
    }

    /// Whether a source layer holds features it labels or stands labels on
    #[must_use]
    pub fn reads(&self, source_layer: &str) -> bool {
        self.labels
            .iter()
            .chain(&self.buildings)
            .any(|l| l.source_layer == source_layer)
    }
}

impl CompiledLayer {
    fn compile(index: usize, json: &Json, compiler: &mut Compiler) -> Self {
        let number = |key: &str, fallback: f64| json.get(key).and_then(Json::as_f64).unwrap_or(fallback);
        let layout = json.get("layout");
        let field = |key: &str, compiler: &mut Compiler| match layout.and_then(|l| l.get(key)) {
            None | Some(Json::Null) => None,
            Some(Json::String(text)) => Some(Field::Tokens(text.clone())),
            Some(stops @ Json::Object(function)) if function.iter().all(|(key, _)| key != "property") => {
                Some(Field::TokensByZoom(compiler.property(stops, false)))
            }
            Some(e) => Some(Field::Expression(compiler.property(e, false))),
        };
        let text = field("text-field", compiler);
        let icon = field("icon-image", compiler);
        let mut values = Vec::new();

        for group in ["layout", "paint"] {
            let Some(Json::Object(entries)) = json.get(group) else {
                continue;
            };

            for (key, value) in entries {
                // Numbers and colors interpolate between a legacy function's stops, the rest steps
                let interpolated = !key.ends_with("-anchor")
                    && !key.ends_with("-placement")
                    && !key.ends_with("-alignment")
                    && !key.ends_with("-fit")
                    && key != "text-font"
                    && !key.ends_with("-transform");

                values.push((key.clone(), compiler.property(value, interpolated), value.clone()));
            }
        }

        Self {
            index,
            source_layer: json
                .get("source-layer")
                .and_then(Json::as_str)
                .unwrap_or_default()
                .to_owned(),
            filter: Filter::compile(json.get("filter"), compiler),
            visible: layout.and_then(|l| l.get("visibility")).and_then(Json::as_str) != Some("none"),
            min_zoom: number("minzoom", 0.0),
            max_zoom: number("maxzoom", 24.0),
            text,
            icon,
            values: Values {
                read_feature: values
                    .iter()
                    .any(|(key, e, _)| !READ_APART.contains(&key.as_str()) && e.reads_feature()),
                by_key: values,
            },
        }
    }
}

impl Values {
    fn get(&self, key: &str) -> Option<&(String, Expression, Json)> {
        self.by_key.iter().find(|(k, _, _)| k == key)
    }

    /// Its value of `key` for a feature, None where it has none or it evaluates to null
    fn value<'a>(&'a self, key: &str, ctx: &Context<'a>) -> Option<Value<'a>> {
        let (_, e, _) = self.get(key)?;
        let v = e.evaluate(ctx);

        (!v.is_null()).then_some(v)
    }

    fn number(&self, key: &str, ctx: &Context<'_>, fallback: f64) -> f64 {
        self.value(key, ctx).map_or(fallback, |v| v.number())
    }

    fn truthy(&self, key: &str, ctx: &Context<'_>) -> bool {
        self.value(key, ctx).is_some_and(|v| v.truthy())
    }

    fn text(&self, key: &str, ctx: &Context<'_>, fallback: &str) -> String {
        self.value(key, ctx)
            .map_or_else(|| fallback.to_owned(), |v| v.text().into_owned())
    }

    fn color(&self, key: &str, ctx: &Context<'_>, fallback: &str) -> Color {
        self.value(key, ctx)
            .and_then(|v| v.color())
            .or_else(|| parse_css_color(fallback))
            .unwrap_or(Color([0.0; 4]))
    }

    /// Numbers of a list (`text-offset`, `icon-text-fit-padding`), a number alone as a list of one
    fn numbers(&self, key: &str, ctx: &Context<'_>) -> Vec<f64> {
        match self.value(key, ctx) {
            Some(Value::Array(items)) => items.iter().map(Value::number).collect(),
            Some(v) => vec![v.number()],
            None => Vec::new(),
        }
    }

    fn pair(&self, key: &str, ctx: &Context<'_>) -> [f64; 2] {
        match self.numbers(key, ctx)[..] {
            [x, y, ..] => [x, y],
            [x] => [x, 0.0],
            [] => [0.0, 0.0],
        }
    }

    /// Top, right, bottom, left of one to four numbers, as CSS's sides
    fn sides(&self, key: &str, ctx: &Context<'_>) -> [f64; 4] {
        let n: Vec<f64> = self
            .numbers(key, ctx)
            .into_iter()
            .map(|x| if x.is_nan() { 0.0 } else { x })
            .collect();
        let top = n.first().copied().unwrap_or(0.0);
        let right = n.get(1).copied().unwrap_or(top);
        let bottom = n.get(2).copied().unwrap_or(top);

        [top, right, bottom, n.get(3).copied().unwrap_or(right)]
    }

    /// A size: of the feature when it reads it, else a number or a curve of the zoom
    fn size(&self, key: &str, ctx: &Context<'_>, fallback: f64) -> Size {
        let Some((_, e, _)) = self.get(key) else {
            return Size::Fixed(fallback);
        };

        if e.reads_feature() {
            return Size::Fixed(self.number(key, ctx, fallback));
        }
        if !e.reads_zoom() {
            return Size::Fixed(self.number(key, ctx, fallback));
        }

        Size::Stops(
            e.zoom_stops()
                .into_iter()
                .map(|zoom| [zoom, e.evaluate(&Context { zoom, ..*ctx }).number()])
                .collect(),
        )
    }

    fn overlap(&self, prefix: &str, ctx: &Context<'_>) -> Overlap {
        let allow = self.truthy(&format!("{prefix}-allow-overlap"), ctx);
        let ignore = self.truthy(&format!("{prefix}-ignore-placement"), ctx);

        match (allow, ignore) {
            (true, true) => Overlap::Always,
            (true, false) => Overlap::Allow,
            (false, true) => Overlap::Ignore,
            (false, false) => Overlap::Never,
        }
    }
}

/// What a style's expressions read of a feature at a zoom
fn context_of<'a>(feature: TileFeature<'_>, properties: &'a TileProperties<'_>, zoom: f64) -> Context<'a> {
    Context {
        zoom,
        geometry_type: feature.geometry_type(),
        id: feature.id().map(|id| id as f64),
        properties,
    }
}

/// A field's text for a feature: its tokens replaced by the feature's properties, or its expression's value (a
/// `format`'s texts joined)
fn field_text(field: Option<&Field>, ctx: &Context<'_>) -> String {
    match field {
        None => String::new(),
        Some(Field::Tokens(text)) => resolve_tokens(text, ctx.properties),
        Some(Field::TokensByZoom(stops)) => resolve_tokens(&stops.evaluate(ctx).text(), ctx.properties),
        Some(Field::Expression(e)) => match e.evaluate(ctx) {
            Value::Array(items) => items
                .iter()
                .filter(|v| matches!(v, Value::String(_)))
                .map(Value::text)
                .collect(),
            v => v.text().into_owned(),
        },
    }
}

/// A text with each `{property}` replaced by the feature's, by nothing where it has none; braces around nothing, or
/// left open, stay (`MapLibre`'s `resolveTokens`)
fn resolve_tokens(text: &str, properties: &dyn Properties) -> String {
    let mut out = String::new();
    let mut rest = text;

    while let Some(close) = rest.find('}') {
        if let Some(open) = rest[..close].rfind('{').filter(|open| open + 1 < close) {
            out.push_str(&rest[..open]);
            if let Some(value) = properties.get_text(&rest[open + 1..close]) {
                out.push_str(&value.text());
            }
        } else {
            out.push_str(&rest[..=close]);
        }
        rest = &rest[close + 1..];
    }
    out.push_str(rest);

    out
}

/// The font of a label from the first of its `text-font`: a family without its weight takes the regular one (`Noto
/// Sans` is `Noto Sans Regular`). isard's own choice: `MapLibre` asks for the name as it is, and the glyph servers,
/// which name their fonts with the weight, have no file for a family alone
#[must_use]
pub fn label_font(font: &str) -> String {
    let weights = ["Regular", "Bold", "Italic", "Semibold", "Light", "Medium", "Black"];

    if weights.iter().any(|w| font.contains(w)) {
        font.to_owned()
    } else {
        format!("{font} Regular")
    }
}

/// The font of a label from the value of its `text-font`, none for a value that names no font
fn font_of(value: &Value<'_>) -> Option<String> {
    match value {
        Value::Array(fonts) => match fonts.first() {
            Some(Value::String(font)) => Some(label_font(font)),
            _ => None,
        },
        _ => None,
    }
}

/// Every font the labels of a symbol layer can take, from its `text-font` as the style writes it: what a closed network
/// has to serve. None where the style computes a font's name from the features
#[must_use]
pub fn layer_fonts(text_font: Option<&Json>) -> Option<Vec<String>> {
    let expression = text_font.map(|json| Compiler::default().property(json, false));
    // A feature without the property an expression reads takes the default font
    let mut fonts = if expression.as_ref().is_none_or(Expression::reads_feature) {
        vec![DEFAULT_FONT.to_owned()]
    } else {
        Vec::new()
    };

    if let Some(expression) = &expression {
        for value in expression.outcomes()? {
            fonts.push(font_of(&value).unwrap_or_else(|| DEFAULT_FONT.to_owned()));
        }
    }

    fonts.sort_unstable();
    fonts.dedup();

    Some(fonts)
}

/// The tile labels are listed for: its address, its units across, the zoom its style is evaluated at
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LabelTile {
    /// Its level
    pub z: u32,
    /// Its column
    pub x: u32,
    /// Its row
    pub y: u32,
    /// The zoom the style is evaluated at: `z`, or deeper for a tile drawn past its level
    pub zoom: f64,
    /// Whether points in a building stand on its roof (only when the labels are hidden behind the buildings)
    pub roofs: bool,
}

impl LabelTile {
    /// Longitude and latitude of a point of the tile (tile units, `extent` across)
    fn lon_lat(&self, extent: f64, p: DVec2) -> DVec2 {
        let n = f64::from(1_u32 << self.z);

        lon_lat((DVec2::new(f64::from(self.x), f64::from(self.y)) + p / extent) / n)
    }
}

/// The height of the building under a point of a tile, the highest if several: the buildings of the style's
/// `fill-extrusion` layers shown at the zoom, at their `fill-extrusion-height`; None outside them. Found through a
/// grid of the tile's squares
struct Roofs<'a> {
    buildings: Vec<Building<'a>>,
    /// Per square, the rings whose box reaches it (their building, their index in it), building after building: a ring
    /// at a time, as `OpenMapTiles` merges a block's buildings into one feature of hundreds of rings
    cells: Vec<Vec<(usize, usize)>>,
}

/// A building of a tile
struct Building<'a> {
    /// Its rings with their boxes, in its layer's units
    rings: Vec<Ring<'a>>,
    height: f64,
    /// Its layer's units across the tile
    extent: f64,
}

impl<'a> Roofs<'a> {
    fn new(style: &'a LabelStyle, layers: &'a [TileLayer], zoom: f64) -> Self {
        let mut buildings = Vec::new();

        for layer in style.buildings.iter().filter(|l| l.shown(zoom)) {
            let Some(data) = layers.iter().find(|d| d.name == layer.source_layer) else {
                continue;
            };

            let keys = key_indices(data, &style.names);

            for feature in data.features() {
                let properties = TileProperties {
                    layer: data,
                    tags: feature.tags(),
                    keys: &keys,
                };
                let ctx = context_of(feature, &properties, zoom);

                if feature.geometry_type() != GeometryType::Polygon || !layer.filter.holds(&ctx) {
                    continue;
                }

                let height = layer.values.number("fill-extrusion-height", &ctx, 0.0);

                if height.is_nan() || height <= 0.0 {
                    continue;
                }

                buildings.push(Building {
                    rings: feature.geometry().map(|points| (points, box_of(points))).collect(),
                    height,
                    extent: f64::from(data.extent),
                });
            }
        }

        Self::of(buildings)
    }

    fn of(buildings: Vec<Building<'a>>) -> Self {
        let mut cells = vec![Vec::new(); ROOF_GRID * ROOF_GRID];

        for (b, &Building { ref rings, extent, .. }) in buildings.iter().enumerate() {
            for (r, (_, [lo, hi])) in rings.iter().enumerate() {
                for cy in roof_cell(lo.y / extent)..=roof_cell(hi.y / extent) {
                    for cx in roof_cell(lo.x / extent)..=roof_cell(hi.x / extent) {
                        cells[cy * ROOF_GRID + cx].push((b, r));
                    }
                }
            }
        }

        Self { buildings, cells }
    }

    /// The height at `p`, a share of the tile across and down: the labels' layer may have other units than the buildings'
    fn at(&self, p: DVec2) -> Option<f64> {
        self.cells[roof_cell(p.y) * ROOF_GRID + roof_cell(p.x)]
            .chunk_by(|(a, _), (b, _)| a == b)
            .filter_map(|reaching| {
                let Building { rings, height, extent } = &self.buildings[reaching.first()?.0];

                inside(reaching.iter().map(|&(_, r)| &rings[r]), p * *extent).then_some(*height)
            })
            .reduce(f64::max)
    }
}

/// The row or column of the roofs' grid a coordinate is in (a share of the tile), the nearest for one outside the tile
fn roof_cell(share: f64) -> usize {
    ((share * ROOF_GRID as f64).floor().max(0.0) as usize).min(ROOF_GRID - 1)
}

/// A ring's points and its box
type Ring<'a> = (&'a [[i32; 2]], [DVec2; 2]);

/// The lowest and highest corners of points
fn box_of(points: &[[i32; 2]]) -> [DVec2; 2] {
    points
        .iter()
        .fold([DVec2::INFINITY, DVec2::NEG_INFINITY], |[lo, hi], &p| {
            [lo.min(as_point(p)), hi.max(as_point(p))]
        })
}

/// Whether a point is inside rings (even-odd: the holes left out). A ring whose box does not hold the point is crossed
/// an even number of times, if at all: left out
fn inside<'a>(rings: impl Iterator<Item = &'a Ring<'a>>, p: DVec2) -> bool {
    let mut odd = false;
    let holding = rings
        .filter(|(_, [lo, hi])| p.cmpge(*lo).all() && p.cmple(*hi).all())
        .map(|(points, _)| points);

    for ring in holding {
        for i in 0..ring.len() {
            let j = if i == 0 { ring.len() - 1 } else { i - 1 };
            let (a, b) = (as_point(ring[i]), as_point(ring[j]));

            if (a.y > p.y) != (b.y > p.y) && p.x < (b.x - a.x) * (p.y - a.y) / (b.y - a.y) + a.x {
                odd = !odd;
            }
        }
    }

    odd
}

fn as_point([x, y]: [i32; 2]) -> DVec2 {
    DVec2::new(f64::from(x), f64::from(y))
}

fn points_of(list: &[[i32; 2]]) -> Vec<DVec2> {
    list.iter().map(|&p| as_point(p)).collect()
}

/// What a text along a line is placed by: its label, its spacing and its size (tile units)
#[derive(Clone)]
struct AlongLine {
    base: Candidate,
    spacing: f64,
    size: f64,
}

/// The label candidates of a tile's decoded layers. `advance` gives a glyph's advance in a font (pixels at 24 px a
/// em), None where the font or the glyph is not known: a text along a line is measured by it to be placed where it
/// fits
#[must_use]
pub fn candidates(
    style: &LabelStyle,
    layers: &[TileLayer],
    tile: &LabelTile,
    advance: impl Fn(&str, char) -> Option<f64>,
) -> Vec<Candidate> {
    let zoom = tile.zoom;
    let roofs = tile.roofs.then(|| Roofs::new(style, layers, zoom));
    let mut out = Vec::new();

    for layer in &style.labels {
        if !layer.shown(zoom) || (layer.text.is_none() && layer.icon.is_none()) {
            continue;
        }

        let Some(data) = layers.iter().find(|d| d.name == layer.source_layer) else {
            continue;
        };
        let extent = f64::from(data.extent);
        let values = &layer.values;
        let zoom_only = Context {
            zoom,
            geometry_type: GeometryType::Unknown,
            id: None,
            properties: &crate::maplibre_style::expression::NoProperties,
        };
        let placement = values.text("symbol-placement", &zoom_only, "point");
        let at_line_center = placement == "line-center";
        let on_line = at_line_center || placement == "line";
        let text_along = on_line && values.text("text-rotation-alignment", &zoom_only, "auto") != "viewport";
        // Tile units per CSS pixel: a tile is 512 across at its level, twice as many at each zoom past it
        let pixels = extent / (512.0 * (zoom - f64::from(tile.z)).exp2());
        let mut pieces = Vec::new();
        let mut template = None;
        let keys = key_indices(data, &style.names);

        // The tile's data drawn at a deeper zoom: MapLibre's overscaling
        let overscaling = (zoom - f64::from(tile.z)).exp2();
        let along = Along {
            tile,
            extent,
            pixels,
            overscaling,
            curved: text_along,
        };

        for feature in in_order(layer, data, &keys, zoom) {
            let properties = TileProperties {
                layer: data,
                tags: feature.tags(),
                keys: &keys,
            };
            let ctx = context_of(feature, &properties, zoom);

            if !layer.filter.holds(&ctx) {
                continue;
            }

            let Some(texts) = texts_of(layer, &ctx) else {
                continue;
            };
            // The same style for every feature where the layer's values read none
            let style = if layer.values.read_feature {
                style_of(layer, &ctx, on_line, text_along)
            } else {
                template
                    .get_or_insert_with(|| style_of(layer, &ctx, on_line, text_along))
                    .clone()
            };
            let base = with_texts(style, texts);
            let in_tile = |p: DVec2| p.x >= 0.0 && p.y >= 0.0 && p.x < extent && p.y < extent;

            if feature.geometry_type() == GeometryType::Point {
                for p in feature.geometry().flatten().map(|&p| as_point(p)) {
                    // Points in the buffer belong to the neighbouring tile
                    if in_tile(p) {
                        let height = roofs.as_ref().and_then(|r| r.at(p / extent));

                        out.push(Candidate {
                            at: tile.lon_lat(extent, p),
                            height,
                            ..base.clone()
                        });
                    }
                }
            } else if at_line_center {
                for line in feature.geometry() {
                    out.extend(along.center(&points_of(line), &base));
                }
            } else if base.text.is_empty() && on_line {
                // Icons alone along lines (one-way arrows): every `symbol-spacing` CSS pixels
                let spacing = values.number("symbol-spacing", &ctx, 250.0) * pixels;

                for line in feature.geometry() {
                    out.extend(icons_along(tile, extent, line, spacing, &base));
                }
            } else if on_line {
                // Placed after the loop, once the layer's lines of the same text are joined
                let label = AlongLine::new(values, &ctx, base, pixels);

                for line in feature.geometry() {
                    pieces.push(Piece {
                        text: label.base.text.clone(),
                        line: points_of(line),
                        label: label.clone(),
                    });
                }
            } else {
                out.extend(middles(feature, extent).into_iter().map(|at| Candidate {
                    at: tile.lon_lat(extent, at),
                    ..base.clone()
                }));
            }
        }

        for Piece { line, label, .. } in lines::merge(pieces) {
            let ems = label.ems(&advance);

            out.extend(along.texts(&line, &label, ems * label.size / 2.0));
        }
    }

    out
}

/// A feature's text (in its layer's `text-transform` case) and icon image; None if it has neither
fn texts_of(layer: &CompiledLayer, ctx: &Context<'_>) -> Option<(String, String)> {
    let field = field_text(layer.text.as_ref(), ctx).trim().to_owned();
    let image = field_text(layer.icon.as_ref(), ctx).trim().to_owned();

    if field.is_empty() && image.is_empty() {
        return None;
    }

    let text = match layer.values.text("text-transform", ctx, "none").as_str() {
        "uppercase" => field.to_uppercase(),
        "lowercase" => field.to_lowercase(),
        _ => field,
    };

    Some((text, image))
}

/// Whether a text along a line lies on the ground (`text-pitch-alignment`): for `auto`, where it turns with the map
/// (`text-rotation-alignment`, itself `map` for `auto` along a line), as MapLibre resolves both
fn lies_on_ground(layer: &CompiledLayer, ctx: &Context<'_>) -> bool {
    match layer.values.text("text-pitch-alignment", ctx, "auto").as_ref() {
        "map" => true,
        "viewport" => false,
        _ => matches!(
            layer.values.text("text-rotation-alignment", ctx, "auto").as_ref(),
            "auto" | "map"
        ),
    }
}

/// A feature's label in its layer's style terms, without its text, its icon's image or its place
fn style_of(layer: &CompiledLayer, ctx: &Context<'_>, on_line: bool, text_along: bool) -> Candidate {
    let values = &layer.values;
    let font = values
        .value("text-font", ctx)
        .and_then(|value| font_of(&value))
        .unwrap_or_else(|| DEFAULT_FONT.to_owned());
    let alignment = values.text("icon-rotation-alignment", ctx, "auto");
    let icon = CandidateIcon {
        image: String::new(),
        size: values.size("icon-size", ctx, 1.0),
        anchor: values.text("icon-anchor", ctx, "center"),
        offset: values.pair("icon-offset", ctx),
        rotate: Some(values.number("icon-rotate", ctx, 0.0))
            .filter(|r| !r.is_nan())
            .unwrap_or(0.0),
        with_map: alignment == "map" || (alignment == "auto" && on_line),
        overlap: values.overlap("icon", ctx),
        optional: values.truthy("icon-optional", ctx),
        fit: Some(values.text("icon-text-fit", ctx, "none"))
            .filter(|f| ["width", "height", "both"].contains(&f.as_str()))
            .unwrap_or_else(|| "none".to_owned()),
        padding: values.sides("icon-text-fit-padding", ctx),
        color: values.color("icon-color", ctx, "#000"),
        opacity: values.number("icon-opacity", ctx, 1.0),
    };

    Candidate {
        layer: layer.index,
        text: String::new(),
        parts: Vec::new(),
        at: DVec2::ZERO,
        along: None,
        path: None,
        text_along,
        text_on_ground: text_along && lies_on_ground(layer, ctx),
        text_optional: values.truthy("text-optional", ctx),
        repeat: None,
        icon: Some(icon),
        height: None,
        font,
        size: values.size("text-size", ctx, 16.0),
        color: values.color("text-color", ctx, "#000"),
        halo_color: values.color("text-halo-color", ctx, "rgba(0,0,0,0)"),
        halo_width: values.number("text-halo-width", ctx, 0.0),
        anchor: values.text("text-anchor", ctx, "center"),
        offset: values.pair("text-offset", ctx),
        max_width: values.number("text-max-width", ctx, 10.0),
        line_height: values.number("text-line-height", ctx, 1.2),
        letter_spacing: Some(values.number("text-letter-spacing", ctx, 0.0))
            .filter(|s| !s.is_nan())
            .unwrap_or(0.0),
        overlap: values.overlap("text", ctx),
    }
}

/// A style (`style_of`) with a feature's text and icon image: its icon only if it has an image
fn with_texts(style: Candidate, (text, image): (String, String)) -> Candidate {
    let icon = style
        .icon
        .filter(|_| !image.is_empty())
        .map(|icon| CandidateIcon { image, ..icon });

    let letter_spacing = if allows_letter_spacing(&text) {
        style.letter_spacing
    } else {
        0.0
    };

    Candidate {
        text,
        icon,
        letter_spacing,
        ..style
    }
}

/// An icon alone every `spacing` along a line (tile units), at the places in the tile
fn icons_along(tile: &LabelTile, extent: f64, line: &[[i32; 2]], spacing: f64, base: &Candidate) -> Vec<Candidate> {
    lines::every(&points_of(line), spacing.max(1.0), None)
        .into_iter()
        .filter(|a| a.at.x >= 0.0 && a.at.y >= 0.0 && a.at.x < extent && a.at.y < extent)
        .map(|anchor| Candidate {
            at: tile.lon_lat(extent, anchor.at),
            along: Some(direction(tile, extent, anchor.segment)),
            ..base.clone()
        })
        .collect()
}

/// A segment's direction (degrees of longitude and latitude)
fn direction(tile: &LabelTile, extent: f64, [a, b]: [DVec2; 2]) -> DVec2 {
    tile.lon_lat(extent, b) - tile.lon_lat(extent, a)
}

/// Where a feature that is no point is labelled once, or once a polygon (tile units): each polygon at its pole of
/// inaccessibility, as `MapLibre`; the longest of its lines at its middle, where `MapLibre` labels each line at its
/// first point. The places out of the tile left out, the neighbouring tile's to label, and a line shorter than a 32nd
/// of it
fn middles(feature: TileFeature<'_>, extent: f64) -> Vec<DVec2> {
    let mut places: Vec<DVec2> = if feature.geometry_type() == GeometryType::Polygon {
        polygons(feature.geometry())
            .into_iter()
            .filter_map(|polygon| {
                let rings: Vec<Vec<DVec2>> = polygon.into_iter().map(points_of).collect();

                pole_of_inaccessibility(&rings, POLE_PRECISION * extent)
            })
            .collect()
    } else {
        feature
            .geometry()
            .map(points_of)
            .map(|line| (lines::length(&line), line))
            .filter(|&(length, _)| length >= extent / 32.0)
            .max_by(|(a, _), (b, _)| a.total_cmp(b))
            .and_then(|(length, line)| Some(lines::every(&line, f64::INFINITY, Some(length / 2.0)).first()?.at))
            .into_iter()
            .collect()
    };

    places.retain(|at| at.x >= 0.0 && at.y >= 0.0 && at.x < extent && at.y < extent);
    places
}

/// A layer's features in the order their labels are placed, the first before the others: by the layer's
/// `symbol-sort-key` where it has one, else as the tile holds them. In a tile: `MapLibre` also sorts across the tiles
fn in_order<'a>(layer: &CompiledLayer, data: &'a TileLayer, keys: &[Option<u32>], zoom: f64) -> Vec<TileFeature<'a>> {
    let mut features: Vec<TileFeature<'a>> = data.features().collect();

    if layer.values.get("symbol-sort-key").is_some() {
        features.sort_by_cached_key(|feature| {
            let properties = TileProperties {
                layer: data,
                tags: feature.tags(),
                keys,
            };
            let ctx = context_of(*feature, &properties, zoom);

            SortKey(layer.values.number("symbol-sort-key", &ctx, 0.0))
        });
    }

    features
}

/// A `symbol-sort-key`, in the order of the numbers
struct SortKey(f64);

impl Ord for SortKey {
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.0.total_cmp(&other.0)
    }
}

impl PartialOrd for SortKey {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}

impl PartialEq for SortKey {
    fn eq(&self, other: &Self) -> bool {
        self.cmp(other).is_eq()
    }
}

impl Eq for SortKey {}

/// The centroid of the largest of polygons, given by their outer rings (closed, any unit). None without one that has an
/// area
pub(super) fn largest_center(rings: &[Vec<DVec2>]) -> Option<DVec2> {
    let mut largest = (0.0, None);

    for ring in rings {
        let Some(&origin) = ring.first() else {
            continue;
        };
        // Around the ring's own first point: around 0, 0 the products of a building's degrees lose its few metres
        let (area, moment) = ring.windows(2).fold((0.0, DVec2::ZERO), |(area, moment), edge| {
            let (a, b) = (edge[0] - origin, edge[1] - origin);
            let cross = a.perp_dot(b);

            (area + cross, moment + (a + b) * cross)
        });

        if area.abs() > largest.0 {
            largest = (area.abs(), Some(origin + moment / (3.0 * area)));
        }
    }

    largest.1
}

/// How texts are placed along a tile's lines
struct Along<'a> {
    tile: &'a LabelTile,
    extent: f64,
    /// Tile units per CSS pixel
    pixels: f64,
    /// The tile's data drawn at a deeper zoom: 2 to the zooms past its level
    overscaling: f64,
    /// Each text carries the line around it, to follow its bends
    curved: bool,
}

impl AlongLine {
    /// Its text's length in ems as `MapLibre` shapes it on one line: each glyph's advance and the letter spacing after
    /// it, `GLYPH_EM` for a glyph not known. `MapLibre` places a line's first text by it (`getAnchors`)
    fn ems(&self, advance: impl Fn(&str, char) -> Option<f64>) -> f64 {
        self.base
            .text
            .chars()
            .map(|c| advance(&self.base.font, c).map_or(GLYPH_EM, |a| a / 24.0) + self.base.letter_spacing)
            .sum()
    }

    /// A text along a line in its layer's terms. The engine shows the same text once within half a spacing, as
    /// `MapLibre`'s `anchorIsTooClose`; its places along the line are found for its size at zoom 18, as `MapLibre`'s
    /// (`textMaxSize`)
    fn new(values: &Values, ctx: &Context<'_>, base: Candidate, pixels: f64) -> Self {
        let spacing = values.number("symbol-spacing", ctx, 250.0);

        Self {
            base: Candidate {
                repeat: Some(spacing / 2.0),
                ..base
            },
            spacing: spacing * pixels,
            size: values.number("text-size", &Context { zoom: 18.0, ..*ctx }, 16.0) * pixels,
        }
    }
}

impl Along<'_> {
    /// A label at the middle of a line (`line-center`), whether it fits on it or not, as `MapLibre`; None on a line
    /// without length, or whose middle is out of the tile
    fn center(&self, line: &[DVec2], label: &Candidate) -> Option<Candidate> {
        let length = lines::length(line);
        let middle = lines::every(line, f64::INFINITY, Some(length / 2.0))
            .into_iter()
            .next()
            .filter(|a| a.at.x >= 0.0 && a.at.y >= 0.0 && a.at.x < self.extent && a.at.y < self.extent)?;

        Some(self.label_at(line, length, &middle, label))
    }

    /// A label at a place of a line, with the line around it when its text follows it
    fn label_at(&self, line: &[DVec2], length: f64, anchor: &lines::Along, label: &Candidate) -> Candidate {
        let s = anchor.distance;
        let path = (self.curved && !label.text.is_empty()).then(|| {
            let half = s.min(length - s).min(PATH_PIXELS * self.pixels);

            lines::between(line, s - half, s + half)
                .into_iter()
                .map(|p| self.tile.lon_lat(self.extent, p))
                .collect::<Vec<_>>()
        });

        Candidate {
            at: self.tile.lon_lat(self.extent, anchor.at),
            along: Some(direction(self.tile, self.extent, anchor.segment)),
            path: path.filter(|p| p.len() >= 2),
            ..label.clone()
        }
    }

    /// A text along a line at `MapLibre`'s places (`getAnchors`): the line cut to the tile, each piece labelled every
    /// `spacing` (widened to the text's length and a quarter spacing for a long text). A piece that comes from the
    /// neighbouring tile is labelled from half a spacing at the zoom of the tile's data (past it, `overscaling` times
    /// that); a piece that starts in the tile from as soon as the text fits, two characters in; a piece too short for
    /// that at its middle. Only where the whole text lies on the piece. `half`: half the text's length (tile units)
    fn texts(&self, line: &[DVec2], label: &AlongLine, half: f64) -> Vec<Candidate> {
        let extent = self.extent;
        let spacing = label.spacing;
        let every = if spacing - 2.0 * half < spacing / 4.0 {
            2.0 * half + spacing / 4.0
        } else {
            spacing
        };
        let in_square = |p: &DVec2| p.x >= 0.0 && p.y >= 0.0 && p.x <= extent && p.y <= extent;
        // Most lines lie in the tile: cut only those that leave it
        let mut runs = Vec::new();

        if line.iter().all(in_square) {
            runs.push(line.to_vec());
        } else {
            clip_line(line, DVec2::ZERO, DVec2::splat(extent), |run| runs.push(run.to_vec()));
        }

        let mut out = Vec::new();

        for piece in runs {
            let length = lines::length(&piece);
            let start = piece[0];
            let continued = start.x <= 0.0 || start.y <= 0.0 || start.x >= extent || start.y >= extent;
            let first = if continued {
                (every / 2.0 * self.overscaling) % every
            } else {
                ((half + 2.0 * label.size) * self.overscaling) % every
            };
            // The text must fit on the piece both sides of its anchor, as `MapLibre`'s `resample` keeps them: an
            // anchor where a piece comes in from the neighbouring tile has no line behind it (its text would follow a
            // line of no length)
            let fits = |a: &lines::Along| a.distance - half >= 0.0 && a.distance + half <= length;
            let mut anchors: Vec<_> = lines::every(&piece, every, Some(first))
                .into_iter()
                .filter(|a| a.at.x < extent && a.at.y < extent && fits(a))
                .collect();

            if anchors.is_empty() && !continued {
                anchors = lines::every(&piece, every, Some(length / 2.0))
                    .into_iter()
                    .filter(fits)
                    .collect();
            }
            out.extend(
                anchors
                    .iter()
                    .map(|anchor| self.label_at(&piece, length, anchor, &label.base)),
            );
        }

        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn square(x: i32, y: i32, side: i32) -> Vec<[i32; 2]> {
        vec![[x, y], [x + side, y], [x + side, y + side], [x, y + side]]
    }

    fn rings(points: &[Vec<[i32; 2]>]) -> Vec<Ring<'_>> {
        points.iter().map(|p| (p.as_slice(), box_of(p))).collect()
    }

    #[test]
    fn a_roof_is_the_highest_over_a_point_its_courtyards_left_out() {
        // A tower on the block's corner, partly out of the tile
        let tower = [square(-50, -50, 300)];
        // A block merged into one feature: a building with a courtyard across the grid's squares, a triangle far from
        // it, a ring without points
        let block = [
            square(100, 100, 1000),
            square(400, 400, 400),
            vec![[3000, 3000], [3200, 3000], [3000, 3200]],
            Vec::new(),
        ];
        // The tower of a layer twice as fine
        let tower = [tower[0].iter().map(|&[x, y]| [2 * x, 2 * y]).collect()];
        let building = |points, height, extent| Building {
            rings: rings(points),
            height,
            extent,
        };
        let roofs = Roofs::of(vec![building(&tower, 40.0, 8192.0), building(&block, 12.0, 4096.0)]);

        for (point, height) in [
            ([200.0, 900.0], Some(12.0)),
            ([600.0, 600.0], None),
            ([3050.0, 3050.0], Some(12.0)),
            // In the triangle's box, out of the triangle
            ([3180.0, 3180.0], None),
            ([150.0, 150.0], Some(40.0)),
            ([-20.0, -20.0], Some(40.0)),
            ([2000.0, 2000.0], None),
        ] {
            assert_eq!(roofs.at(DVec2::from(point) / 4096.0), height, "{point:?}");
        }
    }
}
