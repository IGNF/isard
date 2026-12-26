//! The contract of the MapLibre style's evaluation with MapLibre's own (`tests/fixtures/maplibre-style.json`, made by
//! `scripts/test/maplibre-style-fixture.ts` from `@maplibre/maplibre-gl-style-spec`): the fixture's expressions and
//! filters, then the values and filters of recorded styles on features of recorded tiles.

use isard_layers::maplibre_style::expression::{Compiler, Context, Name, Properties};
use isard_layers::maplibre_style::filter::Filter;
use isard_layers::maplibre_style::json::Json as StyleJson;
use isard_layers::maplibre_style::value::Value;
use isard_layers::mvt::{self, GeometryType};
use serde_json::{Map, Value as Json};
use std::io::Read as _;

fn root() -> String {
    format!("{}/../../..", env!("CARGO_MANIFEST_DIR"))
}

fn fixture() -> Json {
    let text = std::fs::read_to_string(format!("{}/tests/fixtures/maplibre-style.json", root())).expect("the fixture");

    serde_json::from_str(&text).expect("JSON")
}

/// A value of the fixture as the style's reader holds it
fn ours(v: &Json) -> StyleJson {
    StyleJson::parse(&v.to_string()).expect("JSON")
}

fn gunzipped(file: &str) -> Vec<u8> {
    let raw = std::fs::read(format!("{}/{file}", root())).expect("a recording");
    let mut out = Vec::new();

    flate2::read::GzDecoder::new(raw.as_slice())
        .read_to_end(&mut out)
        .expect("gzipped");

    out
}

/// A feature's properties from the fixture's JSON
struct JsonProperties<'a>(&'a Map<String, Json>);

fn json_value(v: &Json) -> Value<'_> {
    match v {
        Json::Bool(b) => Value::Bool(*b),
        Json::Number(n) => Value::Number(n.as_f64().unwrap_or(f64::NAN)),
        Json::String(s) => Value::str(s),
        _ => Value::Null,
    }
}

impl Properties for JsonProperties<'_> {
    fn get(&self, name: &Name) -> Option<Value<'_>> {
        self.0.get(&name.text).map(json_value)
    }

    fn get_text(&self, name: &str) -> Option<Value<'_>> {
        self.0.get(name).map(json_value)
    }
}

/// A feature of a recorded tile, found by names
struct TileProperties<'a>(mvt::TileFeature<'a>);

impl Properties for TileProperties<'_> {
    fn get(&self, name: &Name) -> Option<Value<'_>> {
        self.0.property(&name.text).map(Value::from)
    }

    fn get_text(&self, name: &str) -> Option<Value<'_>> {
        self.0.property(name).map(Value::from)
    }
}

fn geometry_type(n: u64) -> GeometryType {
    match n {
        1 => GeometryType::Point,
        2 => GeometryType::Line,
        3 => GeometryType::Polygon,
        _ => GeometryType::Unknown,
    }
}

/// Whether isard's value matches the reference's within `tolerance`: a color as `{ rgba }`, an expression the reference
/// refuses as `{ error }` (no value)
fn matches(actual: &Value, expected: &Json, tolerance: f64) -> bool {
    let near = |a: f64, b: f64| (a - b).abs() <= tolerance || (a.is_nan() && b.is_nan());

    match expected {
        Json::Null => actual.is_null(),
        Json::Object(o) if o.contains_key("error") => actual.is_null(),
        Json::Object(o) if o.contains_key("nan") => matches!(actual, Value::Number(n) if n.is_nan()),
        Json::Object(o) => {
            let rgba = o.get("rgba").and_then(Json::as_array);

            match (actual.color(), rgba) {
                (Some(c), Some(e)) => c.0.iter().zip(e).all(|(a, b)| near(*a, b.as_f64().unwrap_or(f64::NAN))),
                _ => false,
            }
        }
        Json::Number(n) => {
            let n = n.as_f64().unwrap_or(f64::NAN);

            match actual {
                Value::Number(a) => near(*a, n),
                _ => false,
            }
        }
        Json::Array(e) => match actual {
            Value::Array(a) => a.len() == e.len() && a.iter().zip(e).all(|(a, e)| matches(a, e, tolerance)),
            _ => false,
        },
        Json::String(s) => matches!(actual, Value::String(a) if a == s),
        Json::Bool(b) => matches!(actual, Value::Bool(a) if a == b),
    }
}

/// Where isard's evaluation differs from MapLibre's, known, with why
const KNOWN: &[(&str, &str)] = &[
    ("* of a text", "isard reads a text as its number, MapLibre refuses it"),
    (
        "min of what is not a number",
        "isard leaves NaN out, MapLibre gives it (the default, then)",
    ),
    ("number asserted, none, coalesced", ASSERTION),
    ("case tested by < of a missing property", ASSERTION),
    ("! of < of a missing property", ASSERTION),
    ("interpolate of a missing property", MISSING_IS_0),
    ("interpolate of what is not a number", "isard takes the last stop"),
    (
        "interpolate to a missing property",
        "isard takes the nearer stop's output, here the other one",
    ),
    ("step of a missing property", MISSING_IS_0),
    ("rgb of a missing property", MISSING_IS_0),
    ("upcase of a missing property", "isard reads it as an empty text"),
    ("legacy exponential function of a missing property", MISSING_IS_0),
    ("legacy interval function of a missing property", MISSING_IS_0),
];
const ASSERTION: &str = "a failed assertion or comparison is null in isard, which the expressions around it read";
const MISSING_IS_0: &str = "isard reads a missing property as 0 there, MapLibre raises an error";

#[test]
fn the_expressions_and_filters_evaluate_as_maplibre_s() {
    let fixture = fixture();
    let tolerance = fixture["tolerance"].as_f64().expect("a tolerance");
    let context = &fixture["context"];
    let mut differences = Vec::new();

    for case in fixture["expressions"].as_array().expect("expressions") {
        let name = case["name"].as_str().unwrap_or_default();
        let properties = case
            .get("properties")
            .unwrap_or(&context["properties"])
            .as_object()
            .expect("properties");
        let mut compiler = Compiler::default();
        let interpolated = case.get("interpolated").and_then(Json::as_bool).unwrap_or(true);
        let expression = compiler.property(&ours(&case["expression"]), interpolated);
        let props = JsonProperties(properties);
        let ctx = Context {
            zoom: case["zoom"].as_f64().unwrap_or(12.0),
            geometry_type: GeometryType::Line,
            id: None,
            properties: &props,
        };
        let actual = expression.evaluate(&ctx);

        if matches(&actual, &case["expected"], tolerance) == KNOWN.iter().any(|(k, _)| *k == name) {
            differences.push(format!("{name}: {actual:?}, expected {}", case["expected"]));
        }
    }
    for case in fixture["filters"].as_array().expect("filters") {
        let name = case["name"].as_str().unwrap_or_default();
        let properties = case
            .get("properties")
            .unwrap_or(&context["properties"])
            .as_object()
            .expect("properties");
        let mut compiler = Compiler::default();
        let filter = Filter::compile(Some(&ours(&case["filter"])), &mut compiler);
        let props = JsonProperties(properties);
        let ctx = Context {
            zoom: 12.0,
            geometry_type: geometry_type(case.get("geometryType").and_then(Json::as_u64).unwrap_or(2)),
            id: None,
            properties: &props,
        };

        if filter.holds(&ctx) != case["expected"].as_bool().unwrap_or_default() {
            differences.push(format!("filter {name}"));
        }
    }

    assert_eq!(differences, Vec::<String>::new());
}

#[test]
fn the_values_and_filters_of_recorded_styles_evaluate_as_maplibre_s() {
    let fixture = fixture();
    let tolerance = fixture["tolerance"].as_f64().expect("a tolerance");
    let defaults = fixture["defaults"].as_object().expect("defaults");
    let mut differences = Vec::new();

    for style in fixture["styles"].as_array().expect("styles") {
        let json: Json =
            serde_json::from_slice(&gunzipped(style["style"].as_str().unwrap_or_default())).expect("a style");
        let layers = json["layers"].as_array().expect("layers");
        let layer = |id: &str| layers.iter().find(|l| l["id"] == id).expect("its layer");
        let bytes = gunzipped(style["tile"].as_str().unwrap_or_default());
        let tile = mvt::decode(&bytes, |_| true).expect("a tile");
        let feature = |layer: &Json, index: i64| {
            let source = layer["source-layer"].as_str().unwrap_or_default();

            (index >= 0)
                .then(|| tile.iter().find(|t| t.name == source))
                .flatten()
                .and_then(|t| t.features().nth(index as usize))
        };

        for case in style["cases"].as_array().expect("cases") {
            let (id, group, name) = (
                case[0].as_str().unwrap_or_default(),
                case[1].as_str().unwrap_or_default(),
                case[2].as_str().unwrap_or_default(),
            );
            let (zoom, index, expected) = (
                case[3].as_f64().unwrap_or_default(),
                case[4].as_i64().unwrap_or(-1),
                &case[5],
            );
            let l = layer(id);
            let f = feature(l, index);
            let p = f.map(TileProperties);
            let none = JsonProperties(&Map::new());
            let ctx = Context {
                zoom,
                geometry_type: f.map_or(GeometryType::Line, mvt::TileFeature::geometry_type),
                id: f.and_then(mvt::TileFeature::id),
                properties: p.as_ref().map_or(&none as &dyn Properties, |p| p as &dyn Properties),
            };
            let mut compiler = Compiler::default();
            let value = compiler.value(&ours(&l[group][name]));
            let mut actual = value.evaluate(&ctx);

            // No value: the property's default, as the style's reader takes it
            if actual.is_null() {
                actual = defaults
                    .get(&format!("{group}.{name}"))
                    .map_or(Value::Null, |d| json_value_owned(d));
            }
            if !matches(&actual, expected, tolerance) {
                differences.push(format!(
                    "{} {id} {name} z{zoom} #{index}: {actual:?}, expected {expected}",
                    style["name"]
                ));
            }
        }
        for case in style["filters"].as_array().expect("filters") {
            let (id, zoom, index) = (
                case[0].as_str().unwrap_or_default(),
                case[1].as_f64().unwrap_or_default(),
                case[2].as_i64().unwrap_or(-1),
            );
            let l = layer(id);
            let Some(f) = feature(l, index) else {
                continue;
            };
            let p = TileProperties(f);
            let mut compiler = Compiler::default();
            let filter = Filter::compile(l.get("filter").map(ours).as_ref(), &mut compiler);
            let ctx = Context {
                zoom,
                geometry_type: f.geometry_type(),
                id: f.id(),
                properties: &p,
            };

            if filter.holds(&ctx) != case[3].as_bool().unwrap_or_default() {
                differences.push(format!("{} {id} filter z{zoom} #{index}", style["name"]));
            }
        }
    }

    assert_eq!(differences, Vec::<String>::new());
}

/// A default of the fixture as a value (a list of numbers, a text, a number)
fn json_value_owned(v: &Json) -> Value<'static> {
    match v {
        Json::Array(a) => Value::Array(a.iter().map(json_value_owned).collect()),
        Json::String(s) => Value::String(s.clone().into()),
        Json::Object(o) => o.get("rgba").and_then(Json::as_array).map_or(Value::Null, |c| {
            let c: Vec<f64> = c.iter().map(|x| x.as_f64().unwrap_or_default()).collect();

            Value::Color(isard_layers::maplibre_style::color::Color([c[0], c[1], c[2], c[3]]))
        }),
        Json::Bool(b) => Value::Bool(*b),
        Json::Number(n) => Value::Number(n.as_f64().unwrap_or(f64::NAN)),
        Json::Null => Value::Null,
    }
}
