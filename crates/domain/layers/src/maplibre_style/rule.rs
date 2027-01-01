//! A style layer read as the rule a vector layer draws it by (`isard_data::style::layer::LayerRule`): what it draws,
//! its zoom range and visibility, and its values of the zoom alone as curves (`*-opacity`, `line-cap`, `line-join`,
//! `line-miter-limit`, `*-translate`, `line-dasharray`), sampled at their expression's stops
//! (`Expression::zoom_stops`). MapLibre also reads `line-cap`, `line-join` and `line-miter-limit` per feature: here an
//! expression of the feature gives them its fallback. MapLibre's defaults for what the style leaves out.

use super::Drawn;
use super::expression::{Compiler, Context, Expression, NoProperties};
use super::json::Json;
use super::value::Value;
use crate::mvt::GeometryType;
use isard_data::style::Rgba;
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
    let [min_zoom, max_zoom] = super::zoom_range(layer);
    let number = |value: &Value| value.number() as f32;
    let line = drawn == Kind::Line;
    let dashes = paint("line-dasharray").filter(|_| line);

    Some(LayerRule {
        kind: drawn,
        min_zoom,
        max_zoom,
        visible: super::visible(layer),
        opacity: opacity(paint(&format!("{kind}-opacity"))),
        color: color(kind, layer.get("paint")),
        cap: curve(layout("line-cap"), Between::Step, |v| match v.text().as_ref() {
            "round" => 1.0,
            "square" => 2.0,
            _ => 0.0,
        }),
        join: curve(layout("line-join"), Between::Step, |v| match v.text().as_ref() {
            "round" => 0.0,
            "bevel" => 2.0,
            _ => 1.0,
        }),
        miter_limit: curve(layout("line-miter-limit"), Between::Mix, |v| {
            let limit = if v.is_null() { 2.0 } else { number(v) };

            if limit.is_finite() { limit } else { 2.0 }
        }),
        translate: [0, 1].map(|k| curve(paint(&format!("{kind}-translate")), Between::Mix, |v| translation(v)[k])),
        translate_viewport: paint(&format!("{kind}-translate-anchor")).and_then(Json::as_str) == Some("viewport"),
        patterned: paint("fill-pattern").is_some() || paint("background-pattern").is_some(),
        lit: line && lit,
        dash: [0, 1, 2, 3].map(|k| curve(dashes, Between::Step, |v| dash(v)[k])),
    })
}

/// What a legacy function of a property (`{ "stops": … }`) gives between two of its stops, as MapLibre's style
/// specification says of each property (`interpolated`)
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Between {
    /// The value of the stop before (a `line-cap`, a `line-join`, a `line-dasharray`)
    Step,
    /// A mix of the two (a number, a translation)
    Mix,
}

/// A value of the zoom alone as a curve of `number`, sampled at its stops (`number` of null where the style leaves it
/// out)
fn curve(json: Option<&Json>, between: Between, number: impl Fn(&Value) -> f32) -> ZoomCurve {
    let Some(expression) = json.map(|j| Compiler::default().property(j, between == Between::Mix)) else {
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

/// An opacity: 1 where the style leaves it out, where its expression has no value and where it depends on the feature
/// (its colors hold it)
fn opacity(json: Option<&Json>) -> ZoomCurve {
    let compiled = json.map(|j| Compiler::default().value(j));

    match compiled {
        Some(e) if !e.reads_feature() => curve(json, Between::Mix, |v| match v.number() as f32 {
            _ if v.is_null() => 1.0,
            opacity if opacity.is_nan() => 1.0,
            opacity => opacity,
        }),
        _ => ZoomCurve::constant(1.0),
    }
}

/// The color all the features of a layer of type `kind` have at every zoom, black where its `paint` leaves it out; None
/// when the features' own are read: it follows the feature or the zoom, their opacity does, a pattern is drawn in its
/// place, or a fill's outline has another
fn color(kind: &str, paint: Option<&Json>) -> Option<Rgba> {
    let property = |name: &str| paint.and_then(|p| p.get(&format!("{kind}-{name}")));

    if property("pattern").is_some() || property("outline-color").is_some() {
        return None;
    }
    if property("opacity").is_some_and(|json| Compiler::default().value(json).reads_feature()) {
        return None;
    }

    let Some(color) = property("color").map(|json| Compiler::default().value(json)) else {
        return Some(BLACK);
    };

    (!color.reads_feature() && !color.reads_zoom())
        .then(|| at(&color, 0.0).color().map_or(BLACK, |c| c.0.map(|part| part as f32)))
}

/// MapLibre's color of a fill, a line or a circle whose style leaves it out
const BLACK: Rgba = [0.0, 0.0, 0.0, 1.0];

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

/// A `line-dasharray` as the engine takes it: two dashes and gaps in line widths, zeros for a solid line. Of an odd
/// count, the last value is a dash joined to the first (`MapLibre`'s `getDashRanges`, whose line then starts that much
/// into it). The engine takes four values: past them, the first four, another pattern
fn dash(value: &Value) -> [f32; 4] {
    let mut list: Vec<f32> = match value {
        Value::Array(items) => items
            .iter()
            .map(|d| d.number() as f32)
            .filter(|d| d.is_finite() && *d >= 0.0)
            .collect(),
        _ => Vec::new(),
    };

    if list.len() % 2 == 1
        && let Some(last) = list.pop()
        && let Some(first) = list.first_mut()
    {
        *first += last;
    }
    if list.iter().all(|&d| d == 0.0) {
        return [0.0; 4];
    }

    std::array::from_fn(|k| list.get(k).copied().unwrap_or(0.0))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_dasharray_of_an_odd_count_joins_its_last_dash_to_its_first() {
        let numbers = |list: &[f64]| Value::Array(list.iter().map(|&n| Value::Number(n)).collect());

        assert_eq!(dash(&numbers(&[2.0])), [0.0; 4]);
        assert_eq!(dash(&numbers(&[3.0, 1.0, 1.0])), [4.0, 1.0, 0.0, 0.0]);
        assert_eq!(dash(&numbers(&[0.0, 0.0])), [0.0; 4]);
        assert_eq!(dash(&Value::Null), [0.0; 4]);
    }

    /// The rule of a line layer with this `layout` and `paint`
    fn line(layout: &str, paint: &str) -> LayerRule {
        let layer = format!(r#"{{"id":"a","type":"line","layout":{layout},"paint":{paint}}}"#);

        rule(&Json::parse(&layer).unwrap(), false).unwrap()
    }

    #[test]
    fn a_legacy_function_of_a_cap_a_join_or_dashes_steps_at_its_stops() {
        // MapLibre's specification: `"interpolated": false` for the three, so the value of the last stop reached
        let rule = line(
            r#"{"line-cap":{"stops":[[10,"butt"],[14,"round"]]},"line-join":{"stops":[[10,"round"],[14,"bevel"]]}}"#,
            r#"{"line-dasharray":{"stops":[[10,[2,1]],[14,[4,3]]]}}"#,
        );
        let codes = |zoom| [&rule.cap, &rule.join, &rule.dash[0], &rule.dash[1]].map(|curve| curve.at(zoom));

        for zoom in [9.0, 10.0, 12.0, 13.9] {
            assert_eq!(codes(zoom), [0.0, 0.0, 2.0, 1.0], "zoom {zoom}");
        }
        for zoom in [14.0, 16.0] {
            assert_eq!(codes(zoom), [1.0, 2.0, 4.0, 3.0], "zoom {zoom}");
        }
    }

    #[test]
    fn an_opacity_without_a_value_is_1() {
        for opacity in [
            r#"["distance", {}]"#,
            r#"["interpolate", ["linear"], ["zoom"], 5, ["feature-state", "a"], 8, ["feature-state", "a"]]"#,
            r#"["at", 9, ["literal", [0.5]]]"#,
        ] {
            let rule = line("{}", &format!(r#"{{"line-opacity":{opacity}}}"#));

            assert_eq!(rule.opacity.at(6.0), 1.0, "{opacity}");
        }
    }

    #[test]
    fn a_color_the_same_for_all_the_features_is_the_rule_s() {
        let color = |paint: &str| line("{}", paint).color;

        assert_eq!(color(r#"{"line-color":"red"}"#), Some([1.0, 0.0, 0.0, 1.0]));
        assert_eq!(color("{}"), Some([0.0, 0.0, 0.0, 1.0]));
        for own in [
            r#"{"line-color":["get","color"]}"#,
            r#"{"line-color":["interpolate",["linear"],["zoom"],5,"red",8,"blue"]}"#,
            r#"{"line-color":"red","line-opacity":["get","opacity"]}"#,
            r#"{"line-color":"red","line-pattern":"dots"}"#,
        ] {
            assert_eq!(color(own), None, "{own}");
        }
    }

    #[test]
    fn a_fill_with_an_outline_of_its_own_color_keeps_its_features_colors() {
        let layer = r#"{"id":"a","type":"fill","paint":{"fill-color":"red","fill-outline-color":"blue"}}"#;

        assert_eq!(rule(&Json::parse(layer).unwrap(), false).unwrap().color, None);
    }

    #[test]
    fn a_layer_not_drawn_as_vectors_has_no_rule() {
        assert!(rule(&Json::parse(r#"{"id":"a","type":"symbol"}"#).unwrap(), false).is_none());
    }
}
