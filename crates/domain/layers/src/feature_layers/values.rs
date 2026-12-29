//! The MapLibre expressions of a style the page evaluates for its features at once (`FeatureExpressions`): those of the
//! layers whose features the page still lists itself, the labels' texts and icons, the volumes' floors and ceilings,
//! the buildings' roofs, the military symbols' codes. What the application's functions give is the page's; what the
//! expressions give is evaluated here, as the lines, circles and fills' (`style`). The page gives the properties the
//! expressions read a column each, not an object a feature: numbers then cross to WebAssembly and back as numbers, not
//! as text.

use crate::feature_layers::identities::Identities;
use crate::feature_layers::style::value_of;
use crate::maplibre_style::expression::{Compiler, Context, Expression, Name, Properties, WriteNumber};
use crate::maplibre_style::filter::Filter;
use crate::maplibre_style::json::{self, Json};
use crate::maplibre_style::value::Value;

/// The place of the value of a feature that does not have the property (`Column::Values`)
pub const ABSENT: u32 = u32::MAX;

/// A property of every feature
#[derive(Clone, Debug, PartialEq)]
pub enum Column {
    /// Numbers only, None where a feature does not have the property
    Numbers(Vec<Option<f64>>),
    /// Values of any type
    Values {
        /// The distinct values: many features share a few
        values: Vec<Json>,
        /// The place of each feature's value among them, `ABSENT` where it does not have the property
        places: Vec<u32>,
    },
}

impl Column {
    /// Numbers, one a feature: those numbered `absent` without one
    #[must_use]
    pub fn numbers(numbers: &[f64], absent: &[u32]) -> Self {
        let mut numbers: Vec<Option<f64>> = numbers.iter().copied().map(Some).collect();

        for &index in absent {
            if let Some(number) = numbers.get_mut(index as usize) {
                *number = None;
            }
        }

        Self::Numbers(numbers)
    }

    /// The value of a feature, None where it does not have the property
    fn value(&self, index: usize) -> Option<Value<'_>> {
        match self {
            Self::Numbers(numbers) => numbers.get(index)?.map(Value::Number),
            Self::Values { values, places } => values.get(*places.get(index)? as usize).map(value_of),
        }
    }
}

/// The values of an expression, one a feature; a single one if the expression reads nothing of the features
#[derive(Clone, Debug, PartialEq)]
pub enum Values {
    /// Each a finite number, or NaN for a feature without a value (null, or a number that is not finite)
    Numbers(Vec<f64>),
    /// Where a value is neither a number nor null, a JSON list: a color as CSS, null for none or for a number JSON has
    /// no text for (NaN, an infinity)
    Json(String),
}

/// The expressions of a style and its filter, compiled, and the properties they read of a list of features
#[derive(Debug, Default)]
pub struct FeatureExpressions {
    expressions: Vec<Expression>,
    filter: Option<Filter>,
    /// The names of the columns
    names: Vec<String>,
    /// Each name's column, None until given: no feature has the property
    columns: Vec<Option<Column>>,
    identities: Identities,
    unsupported: Vec<String>,
}

impl FeatureExpressions {
    /// The expressions and the filter compiled, the numbers of `number-format` written by `write_number`
    #[must_use]
    pub fn compile(expressions: &[Json], filter: Option<&Json>, write_number: WriteNumber) -> Self {
        let mut compiler = Compiler::writing_numbers(write_number);
        let expressions = expressions.iter().map(|e| compiler.value(e)).collect();
        let filter = filter.map(|f| Filter::compile(Some(f), &mut compiler));
        let names = compiler.names().to_vec();

        Self {
            expressions,
            filter,
            columns: vec![None; names.len()],
            names,
            identities: Identities::default(),
            unsupported: compiler.unsupported.into_iter().collect(),
        }
    }

    /// The names of the properties they read, those an expression computes left out (`computes_names`)
    #[must_use]
    pub fn names(&self) -> &[String] {
        &self.names
    }

    /// Whether one reads a property whose name it computes (`["get", ["concat", …]]`): it may be any of them
    #[must_use]
    pub fn computes_names(&self) -> bool {
        self.expressions.iter().any(Expression::computes_names)
            || self.filter.as_ref().is_some_and(Filter::computes_names)
    }

    /// The operators isard does not know (they give no value)
    #[must_use]
    pub fn unsupported(&self) -> &[String] {
        &self.unsupported
    }

    /// The features' values of the property `name`
    pub fn set_column(&mut self, name: &str, column: Column) {
        if let Some(k) = self.names.iter().position(|n| n == name) {
            self.columns[k] = Some(column);
        } else {
            self.names.push(name.to_owned());
            self.columns.push(Some(column));
        }
    }

    /// The features' geometry types and ids
    pub fn set_identities(&mut self, identities: Identities) {
        self.identities = identities;
    }

    /// The columns and the identities forgotten, for other features
    pub fn clear(&mut self) {
        self.columns.fill(None);
        self.identities = Identities::default();
    }

    /// The values of the expression number `k` for the first `count` features
    #[must_use]
    pub fn values(&self, k: usize, count: usize) -> Values {
        let Some(expression) = self.expressions.get(k) else {
            return Values::Numbers(Vec::new());
        };
        let count = if expression.reads_feature() {
            count
        } else {
            count.min(1)
        };
        let mut numbers = Vec::with_capacity(count);

        for index in 0..count {
            match expression.evaluate(&context(&Feature { of: self, index })) {
                Value::Number(n) if n.is_finite() => numbers.push(n),
                // No value (a property the feature does not have) leaves the others numbers
                Value::Null | Value::Number(_) => numbers.push(f64::NAN),
                // A text, a color, a list: all are written as JSON
                value => return Values::Json(self.json(expression, &numbers, &value, count)),
            }
        }

        Values::Numbers(numbers)
    }

    /// The values of an expression for the first `count` features, as a JSON list: the `numbers` of the first ones,
    /// already evaluated (NaN for none), the `value` after them, which is not a number, and the rest, evaluated here
    fn json(&self, expression: &Expression, numbers: &[f64], value: &Value, count: usize) -> String {
        let mut text = String::from("[");

        for &number in numbers {
            write_json(&mut text, &Value::Number(number));
            text.push(',');
        }
        write_json(&mut text, value);

        for index in numbers.len() + 1..count {
            text.push(',');
            write_json(&mut text, &expression.evaluate(&context(&Feature { of: self, index })));
        }
        text.push(']');

        text
    }

    /// Whether the filter keeps each of the first `count` features: 1 or 0; empty without a filter
    #[must_use]
    pub fn kept(&self, count: usize) -> Vec<u8> {
        self.filter.as_ref().map_or_else(Vec::new, |filter| {
            (0..count)
                .map(|index| u8::from(filter.holds(&context(&Feature { of: self, index }))))
                .collect()
        })
    }
}

/// One feature's properties, read in their columns
struct Feature<'a> {
    of: &'a FeatureExpressions,
    index: usize,
}

impl Feature<'_> {
    fn value(&self, column: usize) -> Option<Value<'_>> {
        self.of.columns.get(column)?.as_ref()?.value(self.index)
    }
}

impl Properties for Feature<'_> {
    fn get(&self, name: &Name) -> Option<Value<'_>> {
        self.value(name.id as usize)
    }

    fn get_text(&self, name: &str) -> Option<Value<'_>> {
        self.value(self.of.names.iter().position(|n| n == name)?)
    }
}

/// What the expressions read. The zoom is 0: a size following it is given as zoom stops
fn context<'a>(feature: &'a Feature) -> Context<'a> {
    Context {
        zoom: 0.0,
        geometry_type: feature.of.identities.geometry_type(feature.index),
        id: feature.of.identities.id(feature.index),
        properties: feature,
    }
}

/// An expression's value written as JSON: a number JSON has no text for (NaN, an infinity) as null
fn write_json(out: &mut String, value: &Value) {
    match value {
        Value::Bool(b) => *out += if *b { "true" } else { "false" },
        Value::Number(n) if n.is_finite() => *out += &Json::Number(*n).to_string(),
        Value::Null | Value::Unsupported | Value::Number(_) | Value::Object(_) => *out += "null",
        Value::String(text) => json::push_string(out, text),
        Value::Color(color) => json::push_string(out, &color.css()),
        Value::Array(list) => {
            out.push('[');
            for (i, item) in list.iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                write_json(out, item);
            }
            out.push(']');
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::maplibre_style::expression::plain_number;

    fn list(text: &str) -> Vec<Json> {
        match Json::parse(text) {
            Ok(Json::Array(list)) => list,
            other => panic!("a JSON list: {other:?}"),
        }
    }

    /// The features' properties as columns: an object each, a property missing from one absent there
    fn with_features(expressions: &str, filter: Option<&str>, features: &str) -> FeatureExpressions {
        let filter = filter.map(|f| Json::parse(f).expect("a filter"));
        let mut compiled = FeatureExpressions::compile(&list(expressions), filter.as_ref(), plain_number);
        let features = list(features);

        for name in compiled.names().to_vec() {
            let places = (0..)
                .zip(&features)
                .map(|(i, f)| if f.get(&name).is_some() { i } else { ABSENT })
                .collect();
            let values = features
                .iter()
                .map(|f| f.get(&name).cloned().unwrap_or(Json::Null))
                .collect();

            compiled.set_column(&name, Column::Values { values, places });
        }

        compiled
    }

    fn json(text: &str) -> Values {
        Values::Json(text.to_owned())
    }

    /// The numbers given, None for a feature without a value
    fn numbers(values: &Values) -> Vec<Option<f64>> {
        let Values::Numbers(numbers) = values else {
            panic!("{values:?} are not numbers");
        };

        numbers.iter().map(|&n| (!n.is_nan()).then_some(n)).collect()
    }

    #[test]
    fn features_without_a_value_leave_the_others_numbers() {
        let compiled = with_features(
            r#"[["*", ["get", "floor"], 100], ["get", "floor"], ["to-string", ["get", "floor"]]]"#,
            None,
            r#"[{}, {"floor": 2}, {"floor": null}]"#,
        );

        assert_eq!(numbers(&compiled.values(0, 3)), [None, Some(200.0), None]);
        assert_eq!(numbers(&compiled.values(1, 3)), [None, Some(2.0), None]);
        assert_eq!(compiled.values(2, 3), json(r#"["","2",""]"#));
    }

    #[test]
    fn a_text_after_features_without_a_value_is_evaluated_once_a_feature() {
        use std::cell::Cell;

        thread_local! {
            static WRITTEN: Cell<usize> = const { Cell::new(0) };
        }

        let expressions =
            list(r#"[["case", ["has", "text"], ["number-format", ["get", "floor"], {}], ["get", "floor"]]]"#);
        let mut compiled = FeatureExpressions::compile(&expressions, None, |number, format| {
            WRITTEN.set(WRITTEN.get() + 1);

            plain_number(number, format)
        });

        compiled.set_column("floor", Column::numbers(&[0.0, 1.5, 2.0, 3.0, 0.0], &[0, 4]));
        compiled.set_column("text", Column::numbers(&[0.0, 0.0, 1.0, 1.0, 0.0], &[0, 1, 4]));

        assert_eq!(compiled.values(0, 5), json(r#"[null,1.5,"2","3",null]"#));
        assert_eq!(WRITTEN.get(), 2);
    }

    #[test]
    fn numbers_are_given_as_numbers_the_rest_as_json_and_the_filter_says_the_features_kept() {
        let compiled = with_features(
            r#"[["concat", ["get", "name"], "\""], ["*", ["get", "lanes"], 2], ["/", 1, ["get", "lanes"]]]"#,
            Some(r#"[">", ["get", "lanes"], 1]"#),
            r#"[{"name": "A6", "lanes": 3}, {"lanes": 0}]"#,
        );

        assert_eq!(compiled.values(0, 2), json(r#"["A6\"","\""]"#));
        assert_eq!(compiled.values(1, 2), Values::Numbers(vec![6.0, 0.0]));
        // A number that is not finite is no value
        assert_eq!(numbers(&compiled.values(2, 2)), [Some(1.0 / 3.0), None]);
        assert_eq!(compiled.kept(2), [1, 0]);
    }

    #[test]
    fn an_expression_that_reads_nothing_of_the_features_gives_one_value() {
        let compiled = with_features(
            r#"[["rgb", 255, 0, 0], ["literal", [1, [2]]], ["+", 1, 2]]"#,
            None,
            "[{}, {}]",
        );

        assert_eq!(compiled.values(0, 2), json(r#"["rgba(255,0,0,1)"]"#));
        assert_eq!(compiled.values(1, 2), json("[[1,[2]]]"));
        assert_eq!(compiled.values(2, 2), Values::Numbers(vec![3.0]));
        assert_eq!(compiled.kept(2), [] as [u8; 0]);
    }

    #[test]
    fn the_features_ids_and_geometry_types_are_read_and_forgotten_with_the_columns() {
        let mut compiled = with_features(
            r#"[["id"], ["geometry-type"]]"#,
            Some(r#"["==", "$type", "Polygon"]"#),
            "[{}, {}, {}]",
        );

        compiled.set_identities(Identities::new(&[3, 1, 0], vec![12.0, f64::NAN, -3.0]));
        assert_eq!(numbers(&compiled.values(0, 3)), [Some(12.0), None, Some(-3.0)]);
        assert_eq!(compiled.values(1, 3), json(r#"["Polygon","Point","Unknown"]"#));
        assert_eq!(compiled.kept(3), [1, 0, 0]);
        assert_eq!(compiled.unsupported(), [] as [String; 0]);

        compiled.clear();
        assert_eq!(numbers(&compiled.values(0, 1)), [None]);
    }

    #[test]
    fn a_property_absent_is_not_one_that_is_null() {
        let mut compiled = with_features(r#"[["has", "a"], ["coalesce", ["get", "a"], 7]]"#, None, "[]");

        compiled.set_column(
            "a",
            Column::Values {
                values: vec![Json::Null, Json::Bool(false)],
                places: vec![0, ABSENT, 1],
            },
        );
        assert_eq!(compiled.values(0, 3), json("[true,false,true]"));
        assert_eq!(compiled.values(1, 3), json("[7,7,false]"));

        compiled.set_column("a", Column::numbers(&[0.0, 0.0, 5.0], &[1]));
        assert_eq!(compiled.values(0, 3), json("[true,false,true]"));
        assert_eq!(compiled.values(1, 3), Values::Numbers(vec![0.0, 7.0, 5.0]));

        // No column given: no feature has the property
        compiled.clear();
        assert_eq!(compiled.values(0, 2), json("[false,false]"));
    }

    #[test]
    fn a_property_whose_name_is_computed_is_found_among_all_the_columns_given() {
        let mut compiled = with_features(r#"[["get", ["concat", "height_", ["get", "unit"]]]]"#, None, "[]");

        assert!(compiled.computes_names());
        assert_eq!(compiled.names(), ["unit"]);
        compiled.set_column(
            "unit",
            Column::Values {
                values: vec![Json::String("m".into()), Json::String("ft".into())],
                places: vec![0, 1],
            },
        );
        compiled.set_column("height_m", Column::numbers(&[3.0, 0.0], &[1]));
        compiled.set_column("height_ft", Column::numbers(&[0.0, 9.0], &[0]));
        assert_eq!(compiled.values(0, 2), Values::Numbers(vec![3.0, 9.0]));
    }

    #[test]
    fn an_operator_isard_does_not_know_gives_no_value_and_is_named() {
        let compiled = with_features(r#"[["distance", {}]]"#, None, "[{}]");

        assert_eq!(numbers(&compiled.values(0, 1)), [None]);
        assert_eq!(compiled.unsupported(), ["distance"]);
    }
}
