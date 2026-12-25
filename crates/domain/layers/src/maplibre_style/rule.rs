//! A style layer read as the rule a vector layer draws it by (`isard_data::style::layer::LayerRule`): what it draws,
//! its zoom range and visibility, and its values of the zoom alone as curves (`*-opacity`, `line-cap`, `line-join`,
//! `line-miter-limit`, `*-translate`, `line-dasharray`), sampled at their expression's stops
//! (`Expression::zoom_stops`). MapLibre's defaults for what the style leaves out.

use super::Drawn;
use super::expression::{Compiler, Context, Expression, NoProperties};
use super::json::Json;
use super::value::Value;
use crate::vector_tiles::mvt::GeometryType;
use isard_data::style::layer::{Kind, LayerRule, ZoomCurve};

/// The rule of a style layer drawn as vectors (a fill, a background, a line, a circle or a fill-extrusion; None for
/// the others), its lines glowing at night when `lit`
#[must_use]
pub fn rule(layer: &Json, lit: bool) -> Option<LayerRule> {
    let kind = layer.get("type").and_then(Json::as_str)?;
    let drawn = match Drawn::of(kind)? {
        Drawn::Fill | Drawn::Background => Kind::Fill,
        Drawn::Line => Kind::Line,
        Drawn::Extrusion => Kind::Extrusion,
        Drawn::Circle => Kind::Circle,
    };
    let layout = |key: &str| layer.get("layout").and_then(|l| l.get(key));
    let paint = |key: &str| layer.get("paint").and_then(|p| p.get(key));
    let zoom = |key: &str, fallback: f64| layer.get(key).and_then(Json::as_f64).unwrap_or(fallback);
    let number = |value: &Value| value.number() as f32;
    let line = drawn == Kind::Line;
    let dashes = paint("line-dasharray").filter(|_| line);

    Some(LayerRule {
        kind: drawn,
        min_zoom: zoom("minzoom", 0.0),
        max_zoom: zoom("maxzoom", 24.0),
        visible: layout("visibility").and_then(Json::as_str) != Some("none"),
        opacity: opacity(paint(&format!("{kind}-opacity"))),
        cap: curve(layout("line-cap"), |v| match v.text().as_ref() {
            "round" => 1.0,
            "square" => 2.0,
            _ => 0.0,
        }),
        join: curve(layout("line-join"), |v| match v.text().as_ref() {
            "round" => 0.0,
            "bevel" => 2.0,
            _ => 1.0,
        }),
        miter_limit: curve(layout("line-miter-limit"), |v| {
            let limit = if v.is_null() { 2.0 } else { number(v) };

            if limit.is_finite() { limit } else { 2.0 }
        }),
        translate: [0, 1].map(|k| curve(paint(&format!("{kind}-translate")), |v| translation(v)[k])),
        translate_viewport: paint(&format!("{kind}-translate-anchor")).and_then(Json::as_str) == Some("viewport"),
        patterned: paint("fill-pattern").is_some() || paint("background-pattern").is_some(),
        lit: line && lit,
        dash: [0, 1, 2, 3].map(|k| curve(dashes, |v| dash(v)[k])),
    })
}

/// A value of the zoom alone as a curve of `number`, sampled at its stops (`number` of null where the style leaves it
/// out)
fn curve(json: Option<&Json>, number: impl Fn(&Value) -> f32) -> ZoomCurve {
    let Some(expression) = json.map(|j| Compiler::default().value(j)) else {
        return ZoomCurve::constant(number(&Value::Null));
    };

    ZoomCurve {
        stops: expression
            .zoom_stops()
            .into_iter()
            .map(|zoom| [zoom as f32, number(&at(&expression, zoom))])
            .collect(),
    }
}

/// An opacity: 1 where the style leaves it out or where it depends on the feature (its colors hold it)
fn opacity(json: Option<&Json>) -> ZoomCurve {
    let compiled = json.map(|j| Compiler::default().value(j));

    match compiled {
        Some(e) if !e.reads_feature() => curve(json, |v| v.number() as f32),
        _ => ZoomCurve::constant(1.0),
    }
}

/// An expression's value at `zoom`, whatever the feature
fn at(expression: &Expression, zoom: f64) -> Value<'_> {
    expression.evaluate(&Context {
        zoom,
        geometry_type: GeometryType::Unknown,
        id: None,
        properties: &NoProperties,
    })
}

/// A translation: two numbers, else none
fn translation(value: &Value) -> [f32; 2] {
    match value {
        Value::Array(items) => match items.as_slice() {
            [x, y] if x.number().is_finite() && y.number().is_finite() => [x.number() as f32, y.number() as f32],
            _ => [0.0; 2],
        },
        _ => [0.0; 2],
    }
}

/// A `line-dasharray` as the engine takes it: two dashes and gaps in line widths (an odd count repeated, as the
/// canvas's `setLineDash`; past four, the first four), zeros for a solid line
fn dash(value: &Value) -> [f32; 4] {
    let list: Vec<f32> = match value {
        Value::Array(items) => items
            .iter()
            .map(|d| d.number() as f32)
            .filter(|d| d.is_finite() && *d >= 0.0)
            .collect(),
        _ => Vec::new(),
    };
    let even = if list.len() % 2 == 1 {
        [list.clone(), list].concat()
    } else {
        list
    };

    if even.len() < 2 || even.iter().all(|&d| d == 0.0) {
        return [0.0; 4];
    }

    std::array::from_fn(|k| even.get(k).copied().unwrap_or(0.0))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_dasharray_of_an_odd_count_is_repeated_and_one_without_a_dash_is_solid() {
        let numbers = |list: &[f64]| Value::Array(list.iter().map(|&n| Value::Number(n)).collect());

        assert_eq!(dash(&numbers(&[2.0])), [2.0, 2.0, 0.0, 0.0]);
        assert_eq!(dash(&numbers(&[3.0, 1.0, 1.0])), [3.0, 1.0, 1.0, 3.0]);
        assert_eq!(dash(&numbers(&[0.0, 0.0])), [0.0; 4]);
        assert_eq!(dash(&Value::Null), [0.0; 4]);
    }

    #[test]
    fn a_layer_not_drawn_as_vectors_has_no_rule() {
        assert!(rule(&Json::parse(r#"{"id":"a","type":"symbol"}"#).unwrap(), false).is_none());
    }
}
