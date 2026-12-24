//! The military symbols over the map, as a page writes `addMilitarySymbols(map, { provider, data, sidc, symbol, size,
//! height, overlap })` (`isard/military`): points drawn as the symbols of their codes (APP-6, MIL-STD-2525). The
//! options come as JSON, each value of a feature a MapLibre expression of its properties (`["get", "sidc"]`) where the
//! page gives a function; the provider is isard's own symbols (`defense::symbols::DrawnSymbols`). As on the page, the
//! images missing are asked of the provider once each and their offsets kept (`defense::symbol_images::SymbolImages`),
//! the images packed into the map's icons, and the points labelled by a symbol layer of their own with those icons.

use super::target::MapTarget;
use isard_layers::defense::symbol_images::{Symbol, SymbolImages};
use isard_layers::defense::symbols::DrawnSymbols;
use isard_layers::maplibre_style::expression::{Compiler, Context, Expression};
use isard_layers::maplibre_style::json::Json;
use isard_layers::maplibre_style::value::Value;
use isard_layers::vector_tiles::mvt::GeometryType;
use serde_json::{Map as JsonObject, Value as JsonValue, json};

/// The military symbols of `options` (`addMilitarySymbols`' options as JSON: `data` a GeoJSON feature collection or a
/// file's path, `sidc` and each field of `symbol` an expression, `size`, `height`, `overlap`) in a new symbol layer
/// of `engine`; its id
///
/// # Errors
///
/// When the options are not JSON, their data not a feature collection, or the labels not made
pub fn add_military_symbols(engine: &mut impl MapTarget, options: &str) -> Result<u32, String> {
    let read = |text: &str| Json::parse(text).map_err(|e| format!("--military: JSON malformed at {}", e.at));
    let options = read(options)?;
    let data = match options.get("data") {
        Some(Json::String(path)) => {
            read(&std::fs::read_to_string(path).map_err(|e| format!("--military: {path}: {e}"))?)?
        }
        Some(data) => data.clone(),
        None => return Err("--military: its data, a feature collection".to_owned()),
    };
    let features = data
        .get("features")
        .and_then(Json::as_array)
        .ok_or("--military: data is not a feature collection")?;

    let mut compiler = Compiler::default();
    let sidc = compiler.value(options.get("sidc").ok_or("--military: its sidc")?);
    let fields: Vec<(String, Expression)> = match options.get("symbol") {
        Some(Json::Object(fields)) => fields.iter().map(|(name, value)| (name.clone(), compiler.value(value))).collect(),
        _ => Vec::new(),
    };
    let height = options.get("height").map(|h| compiler.value(h));
    let size = options.get("size").and_then(Json::as_f64);
    let overlap = options.get("overlap").map_or(JsonValue::Bool(false), json_of_style);

    // Each point feature's places, symbol and height, as the page evaluates its options feature by feature
    let mut points: Vec<(Vec<[f64; 2]>, f64)> = Vec::new();
    let mut symbols: Vec<Symbol> = Vec::new();

    for feature in features {
        let places = point_places(feature.get("geometry"));

        if places.is_empty() {
            continue;
        }

        let properties = feature.get("properties").cloned().unwrap_or(Json::Null);
        let context = Context {
            zoom: 0.0,
            geometry_type: GeometryType::Point,
            id: None,
            properties: &properties,
        };
        let symbol_fields: JsonObject<String, JsonValue> = fields
            .iter()
            .map(|(name, value)| (name.clone(), json_of(&value.evaluate(&context))))
            .collect();

        symbols.push(Symbol {
            sidc: sidc.evaluate(&context).text().into_owned(),
            fields: JsonValue::Object(symbol_fields).to_string(),
        });
        points.push((places, height.as_ref().map_or(0.0, |h| h.evaluate(&context).number())));
    }

    // The images missing asked of the provider and packed into the map's icons, as the page's `addImage` adds them
    let mut index = JsonObject::new();
    let icons = SymbolImages::default().resolve(&symbols, size, Some(&mut DrawnSymbols), &mut |request, image| {
        if let Some((x, y)) = engine.add_icon(image.width, image.height, &image.rgba) {
            index.insert(
                request.key.clone(),
                json!({ "x": x, "y": y, "width": image.width, "height": image.height, "pixelRatio": request.pixel_ratio }),
            );
        }
    });

    // Each symbol's label: its icon alone, its anchor on the point, as the layer's preset (`MilitarySymbolIcons`)
    let labels: Vec<JsonValue> = points
        .iter()
        .zip(&icons)
        .filter(|(_, icon)| !icon.image.is_empty())
        .map(|((places, height), icon)| {
            json!({
                "points": places,
                "parts": [],
                "height": height,
                "icon": { "image": icon.image, "offset": icon.offset, "overlap": overlap },
            })
        })
        .collect();

    let id = engine.add_symbols()?;
    let made = engine.label_features(&JsonValue::Array(labels).to_string(), &JsonValue::Object(index).to_string())?;

    engine.set_symbol_style(id, &isard_layers::labels::placement::SymbolStyle::default());
    engine.set_symbols(id, &made)?;

    Ok(id)
}

/// The points of a GeoJSON point or multipoint (longitude, latitude); none for another geometry
fn point_places(geometry: Option<&Json>) -> Vec<[f64; 2]> {
    let position = |p: &Json| match p.as_array()?.as_slice() {
        [lon, lat, ..] => Some([lon.as_f64()?, lat.as_f64()?]),
        _ => None,
    };
    let coordinates = geometry.and_then(|g| g.get("coordinates"));

    match geometry.and_then(|g| g.get("type")).and_then(Json::as_str) {
        Some("Point") => coordinates.and_then(position).into_iter().collect(),
        Some("MultiPoint") => coordinates
            .and_then(Json::as_array)
            .into_iter()
            .flatten()
            .filter_map(position)
            .collect(),
        _ => Vec::new(),
    }
}

/// An evaluated value as the provider's fields hold it
fn json_of(value: &Value<'_>) -> JsonValue {
    match value {
        Value::Null | Value::Color(_) => JsonValue::Null,
        Value::Bool(b) => JsonValue::Bool(*b),
        Value::Number(n) => json!(n),
        Value::String(text) => JsonValue::String(text.clone().into_owned()),
        Value::Array(list) => JsonValue::Array(list.iter().map(json_of).collect()),
    }
}

/// A value of the options written as it is (the symbols' `overlap`: `true`, `"allow"`, `"ignore"`)
fn json_of_style(value: &Json) -> JsonValue {
    serde_json::from_str(&value.to_string()).unwrap_or(JsonValue::Null)
}
