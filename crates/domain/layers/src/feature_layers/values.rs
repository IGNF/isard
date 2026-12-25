//! The MapLibre expressions of a style the page evaluates for its features at once (`evaluate`): those of the layers
//! whose features the page still lists itself, the labels' texts and icons, the volumes' floors and ceilings, the
//! buildings' roofs, the military symbols' codes. What the application's functions give is the page's; what the
//! expressions give is evaluated here, as the lines, circles and fills' (`style`).

use crate::maplibre_style::expression::{Compiler, Context, NoProperties, Properties};
use crate::maplibre_style::filter::Filter;
use crate::maplibre_style::json::Json;
use crate::maplibre_style::value::Value;
use crate::vector_tiles::mvt::GeometryType;

/// What expressions give for features
#[derive(Clone, Debug, PartialEq)]
pub struct Evaluated {
    /// Per expression, its value for each feature: a color as CSS, null for none
    pub values: Vec<Vec<Json>>,
    /// Whether the filter keeps each feature; None without a filter
    pub kept: Option<Vec<bool>>,
    /// The operators the expressions name that isard does not know (they give no value)
    pub unsupported: Vec<String>,
}

/// `expressions` and `filter` evaluated for each feature, given by its properties (an object of a JSON list). The zoom
/// they read is 0: a size following it is given as zoom stops
#[must_use]
pub fn evaluate(expressions: &[Json], filter: Option<&Json>, features: &[Json]) -> Evaluated {
    let mut compiler = Compiler::default();
    let filter = filter.map(|f| Filter::compile(Some(f), &mut compiler));
    let expressions: Vec<_> = expressions.iter().map(|e| compiler.value(e)).collect();
    let contexts: Vec<Context> = features
        .iter()
        .map(|feature| Context {
            zoom: 0.0,
            geometry_type: GeometryType::Unknown,
            id: None,
            properties: if feature.is_object() {
                feature as &dyn Properties
            } else {
                &NoProperties
            },
        })
        .collect();

    Evaluated {
        values: expressions
            .iter()
            .map(|e| contexts.iter().map(|context| json_of(&e.evaluate(context))).collect())
            .collect(),
        kept: filter.map(|f| contexts.iter().map(|context| f.holds(context)).collect()),
        unsupported: compiler.unsupported.into_iter().collect(),
    }
}

impl Evaluated {
    /// As the page reads it: `{ "values": [[…], …], "kept": [true, …], "unsupported": ["…"] }`
    #[must_use]
    pub fn json(self) -> Json {
        let kept = self.kept.map_or(Json::Null, |kept| {
            Json::Array(kept.into_iter().map(Json::Bool).collect())
        });

        Json::Object(vec![
            (
                "values".to_owned(),
                Json::Array(self.values.into_iter().map(Json::Array).collect()),
            ),
            ("kept".to_owned(), kept),
            (
                "unsupported".to_owned(),
                Json::Array(self.unsupported.into_iter().map(Json::String).collect()),
            ),
        ])
    }
}

/// An expression's value as JSON: a number JSON has no text for (NaN, an infinity) as null
fn json_of(value: &Value) -> Json {
    match value {
        Value::Bool(b) => Json::Bool(*b),
        Value::Number(n) if n.is_finite() => Json::Number(*n),
        Value::Null | Value::Number(_) => Json::Null,
        Value::String(text) => Json::String(text.to_string()),
        Value::Color(color) => Json::String(color.css()),
        Value::Array(list) => Json::Array(list.iter().map(json_of).collect()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn list(text: &str) -> Vec<Json> {
        match Json::parse(text) {
            Ok(Json::Array(list)) => list,
            other => panic!("a JSON list: {other:?}"),
        }
    }

    #[test]
    fn each_expression_gives_a_value_a_feature_and_the_filter_says_those_kept() {
        let evaluated = evaluate(
            &list(
                r#"[["get", "name"], ["*", ["get", "lanes"], 2], ["rgb", 255, 0, 0], ["literal", [1, 2]],
                    ["/", 1, ["get", "lanes"]]]"#,
            ),
            Json::parse(r#"[">", ["get", "lanes"], 1]"#).ok().as_ref(),
            &list(r#"[{"name": "A6", "lanes": 3}, {"lanes": 0}, null]"#),
        );

        assert_eq!(
            Json::Array(evaluated.values.into_iter().map(Json::Array).collect()).to_string(),
            concat!(
                r#"[["A6",null,null],[6,0,0],["rgba(255,0,0,1)","rgba(255,0,0,1)","rgba(255,0,0,1)"],"#,
                r#"[[1,2],[1,2],[1,2]],[0.3333333333333333,null,null]]"#
            )
        );
        assert_eq!(evaluated.kept, Some(vec![true, false, false]));
    }

    #[test]
    fn an_operator_isard_does_not_know_gives_no_value_and_is_named() {
        let evaluated = evaluate(&list(r#"[["distance", {}]]"#), None, &list("[{}]"));

        assert_eq!(
            evaluated.json().to_string(),
            r#"{"values":[[null]],"kept":null,"unsupported":["distance"]}"#
        );
    }
}
