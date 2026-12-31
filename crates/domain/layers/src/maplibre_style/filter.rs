//! A style layer's filter: which features it draws. Its parts are legacy (`["==", "class", "river"]`, `["in", "class",
//! "a", "b"]`, `["has", "name"]`, `$type` for the geometry) or expressions, under `all`, `any` and `none`; isard reads
//! both in one filter, which MapLibre refuses.

use super::expression::{Comparison, Compiler, Constant, Context, Expression, Name, compare, same};
use super::json::Json;
use super::value::Value;

/// A compiled filter
#[derive(Debug)]
pub struct Filter {
    part: Part,
    /// `reads_zoom`, worked out once: it is asked for every feature of a tile
    reads_zoom: bool,
}

/// A filter's part
#[derive(Debug)]
enum Part {
    /// No filter, or a constant one
    Constant(bool),
    All(Vec<Part>),
    Any(Vec<Part>),
    None(Vec<Part>),
    /// A legacy comparison of a property (`$type`: the geometry's) to values
    Legacy(LegacyTest, Key, Vec<Constant>),
    Expression(Expression),
}

/// What a legacy filter's part tests
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum LegacyTest {
    Equal,
    NotEqual,
    Compare(Comparison),
    In,
    NotIn,
    Has,
    NotHas,
}

/// The key of a legacy filter's part
#[derive(Debug)]
enum Key {
    Property(Name),
    GeometryType,
    /// `$id`: the feature's identifier
    Id,
}

const COMPARISONS: [&str; 6] = ["==", "!=", "<", "<=", ">", ">="];

/// Whether a filter's part (not `all`, `any`, `none`) is in the legacy form: a key and literal values, as MapLibre
/// tells them from expressions
fn is_legacy(f: &[Json]) -> bool {
    let [Json::String(op), Json::String(_), rest @ ..] = f else {
        return false;
    };

    if rest.iter().any(Json::is_array) {
        return false;
    }
    if COMPARISONS.contains(&op.as_str()) {
        return f.len() == 3;
    }

    matches!(op.as_str(), "in" | "!in" | "has" | "!has")
}

impl Filter {
    /// A style layer's filter (None: every feature)
    pub fn compile(json: Option<&Json>, compiler: &mut Compiler) -> Self {
        let part = Part::compile(json, compiler);

        Self {
            reads_zoom: part.any(&Expression::reads_zoom),
            part,
        }
    }

    /// Whether it holds for a feature at a zoom: not where one of its expressions has no value
    /// (`Expression::holds`), unless a part before it settles the filter; an operator isard does not know is only
    /// false
    #[must_use]
    pub fn holds<'a>(&'a self, ctx: &Context<'a>) -> bool {
        self.part.holds(ctx).unwrap_or(false)
    }

    /// Whether it reads the zoom (it then holds at some zooms only)
    #[must_use]
    pub fn reads_zoom(&self) -> bool {
        self.reads_zoom
    }

    /// Whether a part of it is no condition (`Expression::is_no_condition`)
    #[must_use]
    pub fn has_no_condition(&self) -> bool {
        self.part.any(&Expression::is_no_condition)
    }

    /// Whether it reads a property whose name it computes: any of them, then
    #[must_use]
    pub fn computes_names(&self) -> bool {
        self.part.any(&Expression::computes_names)
    }
}

impl Part {
    fn compile(json: Option<&Json>, compiler: &mut Compiler) -> Self {
        match json {
            None | Some(Json::Null) => Part::Constant(true),
            Some(Json::Bool(b)) => Part::Constant(*b),
            // As MapLibre reads an empty filter
            Some(Json::Array(f)) if f.is_empty() => Part::Constant(true),
            Some(Json::Array(f)) => Part::of_list(f, compiler),
            Some(other) => Part::Expression(compiler.value(other)),
        }
    }

    fn of_list(f: &[Json], compiler: &mut Compiler) -> Self {
        let parts = |compiler: &mut Compiler| {
            f[1..]
                .iter()
                .map(|p| Part::compile(Some(p), compiler))
                .collect::<Vec<_>>()
        };

        match f.first().and_then(Json::as_str) {
            Some("all") => return Part::All(parts(compiler)),
            Some("any") => return Part::Any(parts(compiler)),
            Some("none") => return Part::None(parts(compiler)),
            _ => {}
        }
        if !is_legacy(f) {
            return Part::Expression(compiler.value(&Json::Array(f.to_vec())));
        }

        let (op, key) = (f[0].as_str().unwrap_or_default(), f[1].as_str().unwrap_or_default());
        let key = if key == "$type" {
            Key::GeometryType
        } else if key == "$id" {
            Key::Id
        } else {
            Key::Property(compiler.name(key))
        };
        let test = match op {
            "==" => LegacyTest::Equal,
            "!=" => LegacyTest::NotEqual,
            "<" => LegacyTest::Compare(Comparison::Less),
            "<=" => LegacyTest::Compare(Comparison::LessOrEqual),
            ">" => LegacyTest::Compare(Comparison::Greater),
            ">=" => LegacyTest::Compare(Comparison::GreaterOrEqual),
            "in" => LegacyTest::In,
            "!in" => LegacyTest::NotIn,
            "has" => LegacyTest::Has,
            _ => LegacyTest::NotHas,
        };

        Part::Legacy(test, key, f[2..].iter().map(Constant::of).collect())
    }

    /// Whether it holds, None where an expression has no value; a legacy part always tells
    fn holds<'a>(&'a self, ctx: &Context<'a>) -> Option<bool> {
        Some(match self {
            Part::Constant(b) => *b,
            Part::All(parts) => !Self::one_is(parts, false, ctx)?,
            Part::Any(parts) => Self::one_is(parts, true, ctx)?,
            Part::None(parts) => !Self::one_is(parts, true, ctx)?,
            Part::Legacy(test, key, values) => {
                let v = match key {
                    Key::GeometryType => Some(Value::str(super::expression::geometry_name(ctx.geometry_type))),
                    Key::Id => ctx.id.map(Value::Number),
                    Key::Property(name) => ctx.properties.get(name),
                };
                let first = || values.first().map_or(Value::Null, Constant::value);
                let listed = |v: &Value| values.iter().any(|c| same(&c.value(), v));

                match (test, v) {
                    (LegacyTest::Has, v) => v.is_some(),
                    (LegacyTest::NotHas, v) => v.is_none(),
                    (LegacyTest::Equal, Some(v)) => same(&v, &first()),
                    (LegacyTest::NotEqual, Some(v)) => !same(&v, &first()),
                    (LegacyTest::Compare(op), Some(v)) => compare(*op, &v, &first()).unwrap_or(false),
                    (LegacyTest::In, Some(v)) => listed(&v),
                    (LegacyTest::NotIn, Some(v)) => !listed(&v),
                    // A property missing: equal to nothing, in no list
                    (LegacyTest::NotEqual | LegacyTest::NotIn, None) => true,
                    (LegacyTest::Equal | LegacyTest::Compare(_) | LegacyTest::In, None) => false,
                }
            }
            Part::Expression(e) => e.holds(ctx)?,
        })
    }

    /// Whether one of `parts` holds (`wanted` true) or does not (false), the parts after it not evaluated; None where
    /// one met before does not tell
    fn one_is<'a>(parts: &'a [Part], wanted: bool, ctx: &Context<'a>) -> Option<bool> {
        for part in parts {
            if part.holds(ctx)? == wanted {
                return Some(true);
            }
        }

        Some(false)
    }

    /// Whether one of its expressions is one `test` takes
    fn any(&self, test: &dyn Fn(&Expression) -> bool) -> bool {
        match self {
            Part::Constant(_) | Part::Legacy(..) => false,
            Part::All(parts) | Part::Any(parts) | Part::None(parts) => parts.iter().any(|p| p.any(test)),
            Part::Expression(e) => test(e),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::maplibre_style::expression::NoProperties;
    use crate::mvt::GeometryType;

    #[test]
    fn an_empty_filter_keeps_every_feature() {
        let filter = Filter::compile(Some(&Json::Array(Vec::new())), &mut Compiler::default());

        assert!(filter.holds(&Context {
            zoom: 0.0,
            geometry_type: crate::mvt::GeometryType::Point,
            id: None,
            properties: &crate::maplibre_style::expression::NoProperties,
        }));
    }

    #[test]
    fn an_operator_isard_does_not_know_does_not_hold_and_leaves_the_rest_of_the_filter() {
        for (filter, holds) in [
            (r#"["within", {}]"#, false),
            (r#"["!", ["within", {}]]"#, true),
            (r#"["any", ["within", {}], ["!", ["has", "nope"]]]"#, true),
            (r#"["none", ["within", {}]]"#, true),
            (r#"["all", ["within", {}], true]"#, false),
            // A property the feature does not have is still an error
            (r#"["none", ["get", "nope"]]"#, false),
            (r#"["!", ["any", ["within", {}], [">", ["get", "nope"], 2]]]"#, false),
            (r#"["none", ["any", ["within", {}], [">", ["get", "nope"], 2]]]"#, false),
            (
                r#"["==", ["*", ["case", ["boolean", ["feature-state", "hover"], false], 2, ["get", "nope"]], 2], 0]"#,
                false,
            ),
        ] {
            let compiled = Filter::compile(Some(&Json::parse(filter).expect("JSON")), &mut Compiler::default());
            let context = Context {
                zoom: 0.0,
                geometry_type: GeometryType::Unknown,
                id: None,
                properties: &NoProperties,
            };

            assert_eq!(compiled.holds(&context), holds, "{filter}");
        }
    }
}
