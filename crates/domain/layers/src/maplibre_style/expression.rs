//! A style's expressions (`["get", "class"]`, `["interpolate", …]`) and legacy functions (`{ "stops": … }`), compiled
//! once from the style's JSON and evaluated for a feature at a zoom, as MapLibre evaluates them
//! (`tests/fixtures/maplibre-style.json`). Where MapLibre raises an evaluation error (a property the feature does not
//! have given to an operator that needs a number, a text, a truth), the expression gives no value, whatever is around
//! the error: a filter then drops the feature, a property takes its default. An operator isard does not know (`within`)
//! is not an error, since MapLibre evaluates it: it has no value (`Value::Unsupported`), is false in a condition, and the
//! rest is evaluated, its errors included; the compiler lists them, for the style's reader to say so once. The known
//! differences are listed, each with its reason, in `KNOWN` (`tests/maplibre_style.rs`): a text is read as its number
//! in arithmetic, `min` and `max` leave out what is not a number, and the outputs' types are not checked.

use super::color::Color;
use super::function;
use super::json::Json;
use super::value::{Value, number_text};
use crate::mvt::GeometryType;
use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet};
use std::f64::consts::{E, LN_2, PI};

/// A property's name, as an expression reads it: its text, and its number among the names the style reads (the
/// features of a tile find their value by it without comparing texts)
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Name {
    /// The property's key
    pub text: String,
    /// Its number among the style's names (`Compiler::names`)
    pub id: u32,
}

/// A feature's properties, as the expressions read them
pub trait Properties {
    /// The value of the property `name`; None if the feature has none
    fn get(&self, name: &Name) -> Option<Value<'_>>;
    /// The value of a property named at evaluation (`["get", ["concat", …]]`)
    fn get_text(&self, name: &str) -> Option<Value<'_>>;
}

/// What an expression reads of the feature it is evaluated for, and the zoom
#[derive(Clone, Copy)]
pub struct Context<'a> {
    /// The zoom it is evaluated at (`["zoom"]`)
    pub zoom: f64,
    /// The feature's geometry type (`["geometry-type"]`, a legacy filter's `$type`)
    pub geometry_type: GeometryType,
    /// The feature's id (`["id"]`): a tile's whole number, or a GeoJSON feature's (`Identities`)
    pub id: Option<f64>,
    /// The feature's properties (`["get", …]`)
    pub properties: &'a dyn Properties,
}

/// No properties: a value of the zoom only
pub struct NoProperties;

impl Properties for NoProperties {
    fn get(&self, _: &Name) -> Option<Value<'_>> {
        None
    }

    fn get_text(&self, _: &str) -> Option<Value<'_>> {
        None
    }
}

/// A value written in the style: what a literal holds
#[derive(Clone, Debug, PartialEq)]
pub enum Constant {
    /// `null`
    Null,
    /// `true` or `false`
    Bool(bool),
    /// A number
    Number(f64),
    /// A text
    String(String),
    /// A list
    Array(Vec<Constant>),
    /// An object, by its keys: a table a style writes and looks into (`get`, `has`)
    Object(BTreeMap<String, Constant>),
}

impl Constant {
    /// From the style's JSON (an object, which no value of a property is, as null: `literal` reads one)
    #[must_use]
    pub(super) fn of(json: &Json) -> Self {
        match json {
            Json::Bool(b) => Self::Bool(*b),
            Json::Number(n) => Self::Number(*n),
            Json::String(s) => Self::String(s.clone()),
            Json::Array(a) => Self::Array(a.iter().map(Self::of).collect()),
            Json::Null | Json::Object(_) => Self::Null,
        }
    }

    /// What a `literal` holds: an object too, at any depth
    fn literal(json: &Json) -> Self {
        match json {
            Json::Array(a) => Self::Array(a.iter().map(Self::literal).collect()),
            Json::Object(o) => Self::Object(o.iter().map(|(key, v)| (key.clone(), Self::literal(v))).collect()),
            other => Self::of(other),
        }
    }

    /// As a value, its texts and its objects borrowed
    #[must_use]
    pub(super) fn value(&self) -> Value<'_> {
        match self {
            Self::Null => Value::Null,
            Self::Bool(b) => Value::Bool(*b),
            Self::Number(n) => Value::Number(*n),
            Self::String(s) => Value::str(s),
            Self::Array(a) => Value::Array(a.iter().map(Self::value).collect()),
            Self::Object(o) => Value::Object(o),
        }
    }
}

/// A comparison
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Comparison {
    /// `<`
    Less,
    /// `<=`
    LessOrEqual,
    /// `>`
    Greater,
    /// `>=`
    GreaterOrEqual,
}

/// An operator of numbers
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Arithmetic {
    Sum,
    Product,
    Minus,
    Divide,
    Remainder,
    Power,
    Min,
    Max,
}

/// What an assertion keeps: the first value of its type, none if no value is
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Asserted {
    Number,
    String,
    Boolean,
}

/// How an interpolation goes from one stop to the next
#[derive(Clone, Copy, Debug)]
enum Curve {
    /// Linear (a base of 1) or exponential of its base
    Exponential(f64),
    /// A cubic Bézier curve of its two control points (x1, y1, x2, y2)
    CubicBezier([f64; 4]),
}

/// Where colors are interpolated (`interpolate`, `interpolate-hcl`, `interpolate-lab`)
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Space {
    Rgb,
    Hcl,
    Lab,
}

/// How long before a `step` stop on the zoom its curve still has the former value (`Expression::zoom_stops`)
const STEP_BEFORE: f64 = 0.01;

/// A compiled expression (or legacy function, or literal)
#[derive(Debug)]
pub struct Expression {
    node: Node,
    /// `reads_zoom` and `reads_feature`, worked out once: they are asked for every feature of a tile
    reads_zoom: bool,
    reads_feature: bool,
}

/// What an expression is, operator by operator
#[derive(Debug)]
enum Node {
    Literal(Constant),
    Zoom,
    Get(Name),
    GetComputed(Box<Node>),
    Has(Name),
    HasComputed(Box<Node>),
    /// `get` of a key in an object: the key, the object
    GetIn(Box<Node>, Box<Node>),
    /// `has` of a key in an object: the key, the object
    HasIn(Box<Node>, Box<Node>),
    NotHas(Name),
    Id,
    GeometryType,
    Concat(Vec<Node>),
    /// `format`: its texts, its options left out
    Format(Vec<Node>),
    /// `number-format`: its number, how it is written, what writes it
    NumberFormat(Box<Node>, NumberFormat, WriteNumber),
    ToNumber(Vec<Node>),
    ToString(Box<Node>),
    ToBoolean(Box<Node>),
    ToColor(Vec<Node>),
    Assert(Asserted, Vec<Node>),
    TypeOf(Box<Node>),
    Length(Box<Node>),
    At(Box<Node>, Box<Node>),
    Upcase(Box<Node>),
    Downcase(Box<Node>),
    Coalesce(Vec<Node>),
    Not(Box<Node>),
    All(Vec<Node>),
    Any(Vec<Node>),
    Equal(Box<Node>, Box<Node>),
    NotEqual(Box<Node>, Box<Node>),
    Compare(Comparison, Box<Node>, Box<Node>),
    In(Box<Node>, Box<Node>),
    Case(Vec<(Node, Node)>, Box<Node>),
    Match(Box<Node>, Vec<(Vec<Constant>, Node)>, Box<Node>),
    Step(Box<Node>, Box<Node>, Vec<(f64, Node)>),
    Interpolate(Curve, Space, Box<Node>, Vec<(f64, Node)>),
    Rgb(Vec<Node>),
    Arithmetic(Arithmetic, Vec<Node>),
    Math(fn(f64) -> f64, Box<Node>),
    ToRgba(Box<Node>),
    Slice(Box<Node>, Box<Node>, Option<Box<Node>>),
    IndexOf(Box<Node>, Box<Node>, Option<Box<Node>>),
    /// `let`: its values, then its body, which reads them as the last names bound (`Var`)
    Let(Vec<Node>, Box<Node>),
    /// A name bound by a `let` around: its place among the values bound, from the outermost
    Var(usize),
    /// An operator isard does not know: no value (`Value::Unsupported`)
    Unsupported,
}

/// How `number-format` writes a number, what the style leaves out None
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct NumberFormat {
    /// The language it is written in (`fr`)
    pub locale: Option<String>,
    /// Its fraction digits at least
    pub least_digits: Option<usize>,
    /// Its fraction digits at most
    pub most_digits: Option<usize>,
}

/// Writes a finite number for `number-format`: `plain_number`, or the host's own, which knows the languages (a browser's
/// `Intl.NumberFormat`)
pub type WriteNumber = fn(f64, &NumberFormat) -> String;

/// Most digits after the point `number-format` writes, as `Intl.NumberFormat`
const MOST_DIGITS: f64 = 100.0;

/// A number rounded to its most digits (3 by default), then written with its fewest, its thousands not grouped whatever
/// the locale
#[must_use]
pub fn plain_number(number: f64, format: &NumberFormat) -> String {
    let least = format.least_digits.unwrap_or(0);
    let most = format.most_digits.unwrap_or(3).max(least);
    let scale = 10f64.powi(most as i32);
    let rounded = (number * scale).round() / scale;
    // Past the digits a number holds, it is itself
    let mut text = number_text(if rounded.is_finite() { rounded } else { number });
    let digits = text.find('.').map_or(0, |dot| text.len() - dot - 1);

    if digits < least {
        if digits == 0 {
            text.push('.');
        }
        text.extend(std::iter::repeat_n('0', least - digits));
    }

    text
}

/// The deepest zoom of a MapLibre style
const DEEPEST_ZOOM: f64 = 24.0;

/// Compiles the expressions of a style: the property names they read, the operators it does not know
#[derive(Debug, Default)]
pub struct Compiler {
    /// What writes the numbers of `number-format`: `plain_number` if None
    write_number: Option<WriteNumber>,
    names: Vec<String>,
    /// The operators met that isard does not know
    pub unsupported: BTreeSet<String>,
    /// The names bound by the `let` being compiled, the innermost last
    scope: Vec<String>,
}

/// The operators `compile` knows (each compiled to its own node: a test checks it)
const OPERATORS: &[&str] = &[
    "literal",
    "zoom",
    "get",
    "has",
    "!has",
    "id",
    "geometry-type",
    "concat",
    "format",
    "image",
    "number-format",
    "to-number",
    "to-string",
    "to-boolean",
    "to-color",
    "number",
    "string",
    "boolean",
    "typeof",
    "length",
    "at",
    "upcase",
    "downcase",
    "coalesce",
    "!",
    "all",
    "any",
    "==",
    "!=",
    "<",
    "<=",
    ">",
    ">=",
    "in",
    "case",
    "match",
    "step",
    "interpolate",
    "interpolate-hcl",
    "interpolate-lab",
    "rgb",
    "rgba",
    "+",
    "-",
    "*",
    "/",
    "%",
    "^",
    "min",
    "max",
    "abs",
    "round",
    "floor",
    "ceil",
    "sqrt",
    "ln",
    "log10",
    "log2",
    "ln2",
    "pi",
    "e",
    "sin",
    "cos",
    "tan",
    "asin",
    "acos",
    "atan",
    "to-rgba",
    "slice",
    "index-of",
    "let",
    "var",
];

/// MapLibre's operators (and `number-format`'s options) isard does not know: a list headed by one is an expression that
/// gives no value (reported), not a literal
const MAPLIBRE_ONLY: &[&str] = &[
    "number-format currency",
    "number-format unit",
    "properties",
    "semiliteral",
    "pitch",
    "bearing",
    "distance-from-camera",
    "array",
    "object",
    "collator",
    "resolved-locale",
    "is-supported-script",
    "feature-state",
    "global-state",
    "accumulated",
    "line-progress",
    "heatmap-density",
    "elevation",
    "distance",
    "within",
    "split",
    "join",
    "interpolate-oklch",
    "interpolate-oklab",
    "to-padding",
    "to-number-array",
    "to-color-array",
    "variable-anchor-offset-collection",
];

/// Whether a JSON value is an expression: a list whose first item is an operator isard knows (a literal list
/// otherwise, as `["Noto Sans Regular"]`)
#[must_use]
fn is_expression(json: &Json) -> bool {
    json.as_array()
        .and_then(|a| a.first())
        .and_then(Json::as_str)
        .is_some_and(|op| OPERATORS.contains(&op) || MAPLIBRE_ONLY.contains(&op))
}

/// Whether a JSON value is a legacy function: an object with its stops, or an identity function
fn is_legacy(json: &Json) -> bool {
    json.get("stops").is_some_and(Json::is_array) || json.get("type").and_then(Json::as_str) == Some("identity")
}

impl Compiler {
    /// An operator met that `MapLibre` does not know either: a mistake, where one isard alone does not know has no value
    #[must_use]
    pub fn mistaken_operator(&self) -> Option<&str> {
        self.unsupported
            .iter()
            .map(String::as_str)
            .find(|op| !MAPLIBRE_ONLY.contains(op))
    }

    /// A compiler whose expressions write their numbers (`number-format`) with `write_number`
    #[must_use]
    pub fn writing_numbers(write_number: WriteNumber) -> Self {
        Self {
            write_number: Some(write_number),
            ..Self::default()
        }
    }

    /// The names the compiled expressions read, by their number (`Name::id`)
    #[must_use]
    pub fn names(&self) -> &[String] {
        &self.names
    }

    /// A property's name, numbered once
    pub fn name(&mut self, text: &str) -> Name {
        let id = self.names.iter().position(|n| n == text).unwrap_or_else(|| {
            self.names.push(text.to_owned());
            self.names.len() - 1
        });

        Name {
            text: text.to_owned(),
            id: id as u32,
        }
    }

    /// A style's value of a property that interpolates (a color, a width), or a filter's part: a legacy function, an
    /// expression, or a literal (a list that is not an expression, as `"line-dasharray": [2, 1]`)
    pub fn value(&mut self, json: &Json) -> Expression {
        self.property(json, true)
    }

    /// A property's value, its legacy function stepping between its stops where the property does not interpolate (a
    /// pattern's image), as MapLibre reads it
    pub fn property(&mut self, json: &Json, interpolated: bool) -> Expression {
        Expression::of(if is_legacy(json) {
            self.compile(&function::converted(json, interpolated))
        } else if json.is_array() && !is_expression(json) {
            Node::Literal(Constant::of(json))
        } else {
            self.compile(json)
        })
    }

    /// An expression, inside another or at the top
    fn compile(&mut self, json: &Json) -> Node {
        let Some(list) = json.as_array() else {
            return if is_legacy(json) {
                self.compile(&function::converted(json, true))
            } else {
                Node::Literal(Constant::of(json))
            };
        };
        let Some((Json::String(op), args)) = list.split_first() else {
            return Node::Literal(Constant::of(json));
        };

        self.operator(op, args)
    }

    fn boxed(&mut self, json: Option<&Json>) -> Box<Node> {
        Box::new(json.map_or(Node::Literal(Constant::Null), |j| self.compile(j)))
    }

    fn all(&mut self, args: &[Json]) -> Vec<Node> {
        args.iter().map(|a| self.compile(a)).collect()
    }

    /// The stops of a `step` or an `interpolate` from `args` (input, output pairs)
    /// None if an input is not a number, as MapLibre refuses the expression
    fn stops(&mut self, args: &[Json]) -> Option<Vec<(f64, Node)>> {
        args.chunks(2)
            .filter(|pair| pair.len() == 2)
            .map(|pair| Some((pair[0].as_f64()?, self.compile(&pair[1]))))
            .collect()
    }

    #[expect(clippy::too_many_lines, reason = "an arm an operator, a line or a few each")]
    fn operator(&mut self, op: &str, args: &[Json]) -> Node {
        use Node as E;

        let arg = |i: usize| args.get(i);

        match op {
            "literal" => E::Literal(arg(0).map_or(Constant::Null, Constant::literal)),
            "zoom" => E::Zoom,
            "get" if args.len() > 1 => E::GetIn(self.boxed(arg(0)), self.boxed(arg(1))),
            "has" if args.len() > 1 => E::HasIn(self.boxed(arg(0)), self.boxed(arg(1))),
            "get" => match arg(0) {
                Some(Json::String(key)) => E::Get(self.name(key)),
                key => E::GetComputed(self.boxed(key)),
            },
            "has" => match arg(0) {
                Some(Json::String(key)) => E::Has(self.name(key)),
                key => E::HasComputed(self.boxed(key)),
            },
            "!has" => match arg(0) {
                Some(Json::String(key)) => E::NotHas(self.name(key)),
                key => E::Not(Box::new(E::HasComputed(self.boxed(key)))),
            },
            "id" => E::Id,
            "geometry-type" => E::GeometryType,
            "concat" => E::Concat(self.all(args)),
            "format" => E::Format(
                args.iter()
                    .filter(|a| !a.is_object())
                    .map(|a| self.compile(a))
                    .collect(),
            ),
            "image" => *self.boxed(arg(0)),
            "number-format" => {
                let option = |key: &str| arg(1).and_then(|o| o.get(key));
                let digits = |key: &str| {
                    option(key)
                        .and_then(Json::as_f64)
                        .map(|n| n.clamp(0.0, MOST_DIGITS) as usize)
                };
                let format = NumberFormat {
                    locale: option("locale").and_then(Json::as_str).map(str::to_owned),
                    least_digits: digits("min-fraction-digits"),
                    most_digits: digits("max-fraction-digits"),
                };

                // Written as a plain number, which is said
                for style in ["currency", "unit"] {
                    if option(style).is_some() {
                        self.unsupported.insert(format!("number-format {style}"));
                    }
                }

                E::NumberFormat(self.boxed(arg(0)), format, self.write_number.unwrap_or(plain_number))
            }
            "to-number" => E::ToNumber(self.all(args)),
            "to-string" => E::ToString(self.boxed(arg(0))),
            "to-boolean" => E::ToBoolean(self.boxed(arg(0))),
            "to-color" => E::ToColor(self.all(args)),
            "number" => E::Assert(Asserted::Number, self.all(args)),
            "string" => E::Assert(Asserted::String, self.all(args)),
            "boolean" => E::Assert(Asserted::Boolean, self.all(args)),
            "typeof" => E::TypeOf(self.boxed(arg(0))),
            "length" => E::Length(self.boxed(arg(0))),
            "at" => E::At(self.boxed(arg(0)), self.boxed(arg(1))),
            "upcase" => E::Upcase(self.boxed(arg(0))),
            "downcase" => E::Downcase(self.boxed(arg(0))),
            "coalesce" => E::Coalesce(self.all(args)),
            "!" => E::Not(self.boxed(arg(0))),
            "all" => E::All(self.all(args)),
            "any" => E::Any(self.all(args)),
            "==" => E::Equal(self.boxed(arg(0)), self.boxed(arg(1))),
            "!=" => E::NotEqual(self.boxed(arg(0)), self.boxed(arg(1))),
            "<" | "<=" | ">" | ">=" => E::Compare(comparison(op), self.boxed(arg(0)), self.boxed(arg(1))),
            "in" => E::In(self.boxed(arg(0)), self.boxed(arg(1))),
            "case" => {
                let fallback = if args.len() % 2 == 1 { args.last() } else { None };
                let branches = args
                    .as_chunks::<2>()
                    .0
                    .iter()
                    .map(|pair| (self.compile(&pair[0]), self.compile(&pair[1])))
                    .collect();

                E::Case(branches, self.boxed(fallback))
            }
            "match" => {
                let input = self.boxed(arg(0));
                let rest = args.get(1..).unwrap_or_default();
                let fallback = if rest.len() % 2 == 1 { rest.last() } else { None };
                let branches = rest
                    .as_chunks::<2>()
                    .0
                    .iter()
                    .map(|pair| {
                        let labels = match &pair[0] {
                            Json::Array(labels) => labels.iter().map(Constant::of).collect(),
                            label => vec![Constant::of(label)],
                        };

                        (labels, self.compile(&pair[1]))
                    })
                    .collect();

                E::Match(input, branches, self.boxed(fallback))
            }
            "step" => {
                let input = self.boxed(arg(0));
                let first = self.boxed(arg(1));

                match self.stops(args.get(2..).unwrap_or_default()) {
                    Some(stops) => E::Step(input, first, stops),
                    None => E::Literal(Constant::Null),
                }
            }
            "interpolate" | "interpolate-hcl" | "interpolate-lab" => {
                let number = |j: &Json| j.as_f64().unwrap_or(f64::NAN);
                let curve = match arg(0).and_then(Json::as_array).map(Vec::as_slice) {
                    Some([Json::String(kind), base, ..]) if kind == "exponential" => Curve::Exponential(number(base)),
                    Some([Json::String(kind), x1, y1, x2, y2, ..]) if kind == "cubic-bezier" => {
                        Curve::CubicBezier([number(x1), number(y1), number(x2), number(y2)])
                    }
                    _ => Curve::Exponential(1.0),
                };
                let space = match op {
                    "interpolate-hcl" => Space::Hcl,
                    "interpolate-lab" => Space::Lab,
                    _ => Space::Rgb,
                };
                let input = self.boxed(arg(1));

                match self.stops(args.get(2..).unwrap_or_default()) {
                    Some(stops) => E::Interpolate(curve, space, input, stops),
                    None => E::Literal(Constant::Null),
                }
            }
            "rgb" | "rgba" => E::Rgb(self.all(args)),
            "+" => E::Arithmetic(Arithmetic::Sum, self.all(args)),
            "*" => E::Arithmetic(Arithmetic::Product, self.all(args)),
            "-" => E::Arithmetic(Arithmetic::Minus, self.all(args)),
            "/" => E::Arithmetic(Arithmetic::Divide, self.all(args)),
            "%" => E::Arithmetic(Arithmetic::Remainder, self.all(args)),
            "^" => E::Arithmetic(Arithmetic::Power, self.all(args)),
            "min" => E::Arithmetic(Arithmetic::Min, self.all(args)),
            "max" => E::Arithmetic(Arithmetic::Max, self.all(args)),
            "abs" => E::Math(f64::abs, self.boxed(arg(0))),
            // Half away from zero, as MapLibre
            "round" => E::Math(f64::round, self.boxed(arg(0))),
            "floor" => E::Math(f64::floor, self.boxed(arg(0))),
            "ceil" => E::Math(f64::ceil, self.boxed(arg(0))),
            "sqrt" => E::Math(f64::sqrt, self.boxed(arg(0))),
            "ln" => E::Math(f64::ln, self.boxed(arg(0))),
            "log10" => E::Math(f64::log10, self.boxed(arg(0))),
            "log2" => E::Math(f64::log2, self.boxed(arg(0))),
            "sin" => E::Math(f64::sin, self.boxed(arg(0))),
            "cos" => E::Math(f64::cos, self.boxed(arg(0))),
            "tan" => E::Math(f64::tan, self.boxed(arg(0))),
            "asin" => E::Math(f64::asin, self.boxed(arg(0))),
            "acos" => E::Math(f64::acos, self.boxed(arg(0))),
            "atan" => E::Math(f64::atan, self.boxed(arg(0))),
            "ln2" => E::Literal(Constant::Number(LN_2)),
            "pi" => E::Literal(Constant::Number(PI)),
            "e" => E::Literal(Constant::Number(E)),
            "to-rgba" => E::ToRgba(self.boxed(arg(0))),
            "slice" => E::Slice(
                self.boxed(arg(0)),
                self.boxed(arg(1)),
                arg(2).map(|a| Box::new(self.compile(a))),
            ),
            "index-of" => E::IndexOf(
                self.boxed(arg(0)),
                self.boxed(arg(1)),
                arg(2).map(|a| Box::new(self.compile(a))),
            ),
            "let" => self.binding(args),
            "var" => {
                let name = arg(0).and_then(Json::as_str).unwrap_or_default();

                // The innermost binding of the name; none: no value
                self.scope
                    .iter()
                    .rposition(|n| n == name)
                    .map_or(E::Literal(Constant::Null), E::Var)
            }
            _ => {
                self.unsupported.insert(op.to_owned());
                E::Unsupported
            }
        }
    }

    /// A `let`: its names and values, then its body; each value is compiled with the names bound around the `let`
    /// only, the body with them too
    fn binding(&mut self, args: &[Json]) -> Node {
        let Some((body, pairs)) = args.split_last() else {
            return Node::Literal(Constant::Null);
        };
        let (names, values): (Vec<String>, Vec<Node>) = pairs
            .as_chunks::<2>()
            .0
            .iter()
            .map(|pair| (pair[0].as_str().unwrap_or_default().to_owned(), self.compile(&pair[1])))
            .unzip();
        let outer = self.scope.len();

        self.scope.extend(names);

        let body = self.compile(body);

        self.scope.truncate(outer);

        Node::Let(values, Box::new(body))
    }
}

fn comparison(op: &str) -> Comparison {
    match op {
        "<" => Comparison::Less,
        "<=" => Comparison::LessOrEqual,
        ">" => Comparison::Greater,
        _ => Comparison::GreaterOrEqual,
    }
}

/// The factor between two stops, as MapLibre's `interpolationFactor`
fn factor(curve: Curve, x: f64, x0: f64, x1: f64) -> f64 {
    let exponential = |base: f64| {
        let d = x1 - x0;

        if d == 0.0 {
            return 0.0;
        }

        let t = x - x0;

        #[expect(
            clippy::float_cmp,
            reason = "a linear interpolation is written with a base of exactly 1"
        )]
        let linear = base == 1.0;

        if linear {
            t / d
        } else {
            (base.powf(t) - 1.0) / (base.powf(d) - 1.0)
        }
    };

    match curve {
        Curve::Exponential(base) => exponential(base),
        Curve::CubicBezier([x1, y1, x2, y2]) => unit_bezier(x1, y1, x2, y2, exponential(1.0)),
    }
}

/// The height of the cubic Bézier curve from (0, 0) to (1, 1) of control points (`x1`, `y1`), (`x2`, `y2`) at `x`: its
/// parameter found by Newton's method, by bisection if it does not converge (`@mapbox/unitbezier`, MapLibre's)
fn unit_bezier(x1: f64, y1: f64, x2: f64, y2: f64, x: f64) -> f64 {
    const EPSILON: f64 = 1e-6;

    let (cx, cy) = (3.0 * x1, 3.0 * y1);
    let (bx, by) = (3.0 * (x2 - x1) - cx, 3.0 * (y2 - y1) - cy);
    let (ax, ay) = (1.0 - cx - bx, 1.0 - cy - by);
    let curve_x = |t: f64| ((ax * t + bx) * t + cx) * t;
    let curve_y = |t: f64| ((ay * t + by) * t + cy) * t;

    if x <= 0.0 {
        return 0.0;
    }
    if x >= 1.0 {
        return 1.0;
    }

    let mut t = x;

    for _ in 0..8 {
        let error = curve_x(t) - x;

        if error.abs() < EPSILON {
            return curve_y(t);
        }

        let slope = (3.0 * ax * t + 2.0 * bx) * t + cx;

        if slope.abs() < EPSILON {
            break;
        }
        t -= error / slope;
    }

    let (mut low, mut high) = (0.0, 1.0);

    t = x;
    for _ in 0..20 {
        let at = curve_x(t);

        if (at - x).abs() < EPSILON {
            break;
        }
        if x > at {
            low = t;
        } else {
            high = t;
        }
        t = f64::midpoint(low, high);
    }

    curve_y(t)
}

/// Two values `t` of the way from `a` to `b`: numbers, colors (or texts of colors), lists item by item; the nearer one
/// otherwise
fn mix<'a>(a: Value<'a>, b: Value<'a>, t: f64, space: Space) -> Value<'a> {
    match (&a, &b) {
        (Value::Number(x), Value::Number(y)) => Value::Number(x + (y - x) * t),
        (Value::Array(x), Value::Array(y)) => Value::Array(
            x.iter()
                .zip(y)
                .map(|(p, q)| mix(p.clone(), q.clone(), t, space))
                .collect(),
        ),
        _ => match (a.color(), b.color()) {
            (Some(x), Some(y)) => Value::Color(match space {
                Space::Rgb => x.mix(y, t),
                Space::Hcl => x.mix_hcl(y, t),
                Space::Lab => x.mix_lab(y, t),
            }),
            _ if t < 0.5 => a,
            _ => b,
        },
    }
}

/// Whether two values are the same (a number and its text are not; an operator isard does not know gives null)
#[must_use]
#[expect(
    clippy::float_cmp,
    reason = "as JavaScript's `===`: two numbers the same, bit for bit but 0 and -0"
)]
pub(super) fn same(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Number(x), Value::Number(y)) => x == y,
        // Before the rest: what a `match` or a filter compares most
        (Value::String(x), Value::String(y)) => x == y,
        (Value::Array(_), Value::Array(_)) | (Value::Object(_), Value::Object(_)) => false,
        (Value::Unsupported, other) | (other, Value::Unsupported) => {
            matches!(other, Value::Null | Value::Unsupported)
        }
        _ => a == b,
    }
}

/// A comparison of two values: two numbers, or two texts in text order; none for values of two types (a missing
/// property, a number's text), which MapLibre refuses
#[must_use]
pub(super) fn compare(op: Comparison, a: &Value, b: &Value) -> Option<bool> {
    // NaN is in no order: false
    let ordering = match (a, b) {
        (Value::String(x), Value::String(y)) => Some(x.cmp(y)),
        (Value::Number(x), Value::Number(y)) => x.partial_cmp(y),
        _ => return None,
    };

    Some(ordering.is_some_and(|o| match op {
        Comparison::Less => o.is_lt(),
        Comparison::LessOrEqual => o.is_le(),
        Comparison::Greater => o.is_gt(),
        Comparison::GreaterOrEqual => o.is_ge(),
    }))
}

/// A constant as a value compared to a feature's (`match`, `in`)
fn constant_is(c: &Constant, v: &Value) -> bool {
    same(&c.value(), v)
}

/// The geometry types' names, as expressions read them
pub(super) fn geometry_name(t: GeometryType) -> &'static str {
    match t {
        GeometryType::Point => "Point",
        GeometryType::Line => "LineString",
        GeometryType::Polygon => "Polygon",
        GeometryType::Unknown => "Unknown",
    }
}

/// A position within a text of `length` characters or a list: from its end if negative, within its bounds
fn position(i: f64, length: usize) -> usize {
    let n = length as f64;
    let at = if i < 0.0 { (n + i).max(0.0) } else { i.min(n) };

    at as usize
}

impl Expression {
    fn of(node: Node) -> Self {
        Self {
            reads_zoom: node.any(&|e| matches!(e, Node::Zoom)),
            reads_feature: node.any(&|e| {
                matches!(
                    e,
                    Node::Get(_)
                        | Node::GetComputed(_)
                        | Node::Has(_)
                        | Node::HasComputed(_)
                        | Node::NotHas(_)
                        | Node::Id
                        | Node::GeometryType
                )
            }),
            node,
        }
    }

    /// Its value for a feature at a zoom; null where it has none, an evaluation error included
    #[must_use]
    pub fn evaluate<'a>(&'a self, ctx: &Context<'a>) -> Value<'a> {
        match self.node.evaluate(ctx, &mut Vec::new()) {
            None | Some(Value::Unsupported) => Value::Null,
            Some(value) => value,
        }
    }

    /// Every value it can take, as the style writes them, null where an operator isard does not know stands; None if one
    /// of them is computed (from a property, by joining texts…)
    #[must_use]
    pub fn outcomes(&self) -> Option<Vec<Value<'_>>> {
        let mut found = Vec::new();

        self.node.outcomes(&mut found).then_some(found)
    }

    /// Whether it holds for a feature at a zoom, as a condition: false for an operator isard does not know, None where
    /// it has no value otherwise, an evaluation error included
    pub(super) fn holds<'a>(&'a self, ctx: &Context<'a>) -> Option<bool> {
        self.node.condition(ctx, &mut Vec::new())
    }

    /// The zooms a value of the zoom alone is sampled at to follow it as a curve, linear between them: its
    /// `interpolate` stops, its `step` stops and just before each, and each whole zoom between the first and the last
    /// (0 alone for a constant), up to `DEEPEST_ZOOM`. An exponential or cubic interpolation is followed linearly
    /// between whole zooms
    #[must_use]
    pub fn zoom_stops(&self) -> Vec<f64> {
        let mut zooms = Vec::new();

        self.node.zoom_stops(&mut zooms);
        zooms.retain(|z| z.is_finite());

        let (low, high) = zooms
            .iter()
            .fold((f64::INFINITY, f64::NEG_INFINITY), |(l, h), &z| (l.min(z), h.max(z)));

        if zooms.is_empty() {
            zooms.push(0.0);
        } else {
            let whole = |zoom: f64| zoom.clamp(0.0, DEEPEST_ZOOM) as i32;

            zooms.extend((whole(low.ceil())..=whole(high.floor())).map(f64::from));
        }
        zooms.sort_by(f64::total_cmp);
        zooms.dedup();

        zooms
    }

    /// Whether it reads the zoom (a filter that does holds at some zooms only)
    #[must_use]
    pub fn reads_zoom(&self) -> bool {
        self.reads_zoom
    }

    /// Whether it is a value written in the style that is not a boolean, so no condition (a list whose first text is no
    /// operator is one)
    #[must_use]
    pub fn is_no_condition(&self) -> bool {
        matches!(&self.node, Node::Literal(value) if !matches!(value, Constant::Bool(_)))
    }

    /// Whether it reads a property whose name it computes (`["get", ["concat", …]]`): any of them, then
    #[must_use]
    pub fn computes_names(&self) -> bool {
        self.node
            .any(&|e| matches!(e, Node::GetComputed(_) | Node::HasComputed(_)))
    }

    /// Whether it reads the feature (else it is the same for every feature at a zoom)
    #[must_use]
    pub fn reads_feature(&self) -> bool {
        self.reads_feature
    }
}

/// What a key names in an object
enum Lookup<'a> {
    /// The object looked into: its value there, if it has the key
    In(Option<&'a Constant>),
    /// The key or the object is of an operator isard does not know
    Unsupported,
}

/// What `key` names in `object`; None, an evaluation error, where the one is not a text or the other not an object
fn looked_up<'a>(
    key: &'a Node,
    object: &'a Node,
    ctx: &Context<'a>,
    bound: &mut Vec<Option<Value<'a>>>,
) -> Option<Lookup<'a>> {
    let key = key.evaluate(ctx, bound)?;

    match (key, object.evaluate(ctx, bound)?) {
        (Value::String(key), Value::Object(object)) => Some(Lookup::In(object.get(key.as_ref()))),
        (Value::Unsupported, _) | (_, Value::Unsupported) => Some(Lookup::Unsupported),
        _ => None,
    }
}

/// A color of its channels from 0 to 1; none when one is out of them, an evaluation error (`validateRGBA`)
fn color_of_channels(channels: [f64; 4]) -> Option<Color> {
    channels
        .iter()
        .all(|channel| (0.0..=1.0).contains(channel))
        .then_some(Color(channels))
}

/// A list as `to-color` reads it: red, green and blue from 0 to 255, then the alpha from 0 to 1 if there is one
fn color_of_list(list: &Value<'_>) -> Option<Color> {
    let Value::Array(items) = list else {
        return None;
    };
    let number = |item: &Value<'_>| match item {
        Value::Number(n) => Some(*n),
        _ => None,
    };

    match items.iter().map(number).collect::<Option<Vec<f64>>>()?[..] {
        [r, g, b] => color_of_channels([r / 255.0, g / 255.0, b / 255.0, 1.0]),
        [r, g, b, a] => color_of_channels([r / 255.0, g / 255.0, b / 255.0, a]),
        _ => None,
    }
}

impl Node {
    /// Its value for a feature at a zoom, None on an evaluation error, which stops the expressions around it too
    /// (a `coalesce` does not catch it); `bound`: the values of the `let`s around (empty at the top), None for one in
    /// error, which counts only where it is read
    #[expect(clippy::too_many_lines, reason = "an arm an operator, a few lines each")]
    fn evaluate<'a>(&'a self, ctx: &Context<'a>, bound: &mut Vec<Option<Value<'a>>>) -> Option<Value<'a>> {
        use Node as E;

        Some(match self {
            E::Literal(c) => c.value(),
            E::Zoom => Value::Number(ctx.zoom),
            E::Get(name) => ctx.properties.get(name).unwrap_or(Value::Null),
            E::GetComputed(key) => match key.present(ctx, bound)? {
                Value::String(k) => ctx.properties.get_text(&k).unwrap_or(Value::Null),
                Value::Unsupported => Value::Unsupported,
                _ => Value::Null,
            },
            E::Has(name) => Value::Bool(ctx.properties.get(name).is_some()),
            E::HasComputed(key) => Value::Bool(ctx.properties.get_text(&key.present(ctx, bound)?.text()).is_some()),
            E::GetIn(key, object) => match looked_up(key, object, ctx, bound)? {
                Lookup::In(found) => found.map_or(Value::Null, Constant::value),
                Lookup::Unsupported => Value::Unsupported,
            },
            E::HasIn(key, object) => match looked_up(key, object, ctx, bound)? {
                Lookup::In(found) => Value::Bool(found.is_some()),
                Lookup::Unsupported => Value::Unsupported,
            },
            E::NotHas(name) => Value::Bool(ctx.properties.get(name).is_none()),
            E::Id => ctx.id.map_or(Value::Null, Value::Number),
            E::GeometryType => Value::str(geometry_name(ctx.geometry_type)),
            E::Concat(parts) | E::Format(parts) => {
                let mut joined = String::new();

                for part in parts {
                    joined.push_str(&part.evaluate(ctx, bound)?.text());
                }

                Value::String(Cow::Owned(joined))
            }
            E::NumberFormat(n, format, write) => {
                let n = n.operand(ctx, bound)?;

                if n.is_finite() {
                    Value::String(Cow::Owned(write(n, format)))
                } else {
                    Value::str("")
                }
            }
            E::ToNumber(values) => {
                for v in values {
                    let v = v.evaluate(ctx, bound)?;
                    let n = v.number();

                    // Null is 0, as JavaScript's `Number(null)`
                    if !n.is_nan() {
                        return Some(Value::Number(n));
                    }
                }

                return None;
            }
            E::ToString(v) => Value::String(v.evaluate(ctx, bound)?.text()),
            E::ToBoolean(v) => Value::Bool(v.evaluate(ctx, bound)?.truthy()),
            // The first color; none: an error, unless one of the values is that of an operator isard does not know
            E::ToColor(values) => {
                let mut none = None;

                for v in values {
                    let v = v.evaluate(ctx, bound)?;

                    if let Some(color) = v.color().or_else(|| color_of_list(&v)) {
                        return Some(Value::Color(color));
                    }
                    if matches!(v, Value::Unsupported) {
                        none = Some(v);
                    }
                }

                return none;
            }
            // The first value of its type; none: as `to-color`
            E::Assert(kind, values) => {
                let mut none = None;

                for v in values {
                    let v = v.evaluate(ctx, bound)?;
                    let typed = match kind {
                        Asserted::Number => matches!(v, Value::Number(_)),
                        Asserted::String => matches!(v, Value::String(_)),
                        Asserted::Boolean => matches!(v, Value::Bool(_)),
                    };

                    if typed {
                        return Some(v);
                    }
                    if matches!(v, Value::Unsupported) {
                        none = Some(v);
                    }
                }

                return none;
            }
            E::TypeOf(v) => Value::str(match v.evaluate(ctx, bound)? {
                Value::Null | Value::Unsupported => "null",
                Value::Bool(_) => "boolean",
                Value::Number(_) => "number",
                Value::String(_) => "string",
                Value::Color(_) => "color",
                Value::Array(_) => "array",
                Value::Object(_) => "object",
            }),
            E::Length(v) => match v.evaluate(ctx, bound)? {
                Value::String(s) => Value::Number(s.chars().count() as f64),
                Value::Array(a) => Value::Number(a.len() as f64),
                Value::Unsupported => Value::Unsupported,
                _ => return None,
            },
            E::At(i, list) => {
                let i = i.operand(ctx, bound)?;

                match list.evaluate(ctx, bound)? {
                    Value::Array(a) if i >= 0.0 && i.fract() == 0.0 => a.into_iter().nth(i as usize)?,
                    Value::Unsupported => Value::Unsupported,
                    _ => return None,
                }
            }
            E::Upcase(v) => Value::String(Cow::Owned(v.present_text(ctx, bound)?.to_uppercase())),
            E::Downcase(v) => Value::String(Cow::Owned(v.present_text(ctx, bound)?.to_lowercase())),
            E::Coalesce(values) => {
                let mut none = Value::Null;

                for v in values {
                    match v.evaluate(ctx, bound)? {
                        Value::Null => {}
                        Value::Unsupported => none = Value::Unsupported,
                        v => return Some(v),
                    }
                }

                none
            }
            E::Not(v) => Value::Bool(!v.condition(ctx, bound)?),
            E::All(values) => {
                for v in values {
                    if !v.condition(ctx, bound)? {
                        return Some(Value::Bool(false));
                    }
                }

                Value::Bool(true)
            }
            E::Any(values) => {
                for v in values {
                    if v.condition(ctx, bound)? {
                        return Some(Value::Bool(true));
                    }
                }

                Value::Bool(false)
            }
            E::Equal(a, b) => {
                let a = a.evaluate(ctx, bound)?;

                Value::Bool(same(&a, &b.evaluate(ctx, bound)?))
            }
            E::NotEqual(a, b) => {
                let a = a.evaluate(ctx, bound)?;

                Value::Bool(!same(&a, &b.evaluate(ctx, bound)?))
            }
            E::Compare(op, a, b) => {
                let a = a.evaluate(ctx, bound)?;
                let b = b.evaluate(ctx, bound)?;

                match compare(*op, &a, &b) {
                    Some(holds) => Value::Bool(holds),
                    // Not compared for want of the value of an operator isard does not know: not an error, unless the
                    // other value is missing
                    None => match (a, b) {
                        (Value::Unsupported, other) | (other, Value::Unsupported) if !other.is_null() => {
                            Value::Unsupported
                        }
                        _ => return None,
                    },
                }
            }
            E::In(needle, haystack) => {
                let needle = needle.evaluate(ctx, bound)?;

                // A list written in the style is compared in place: no list made for each feature
                if let E::Literal(Constant::Array(list)) = &**haystack {
                    return Some(Value::Bool(list.iter().any(|c| constant_is(c, &needle))));
                }

                Value::Bool(match haystack.evaluate(ctx, bound)? {
                    Value::String(s) => s.contains(sought(&needle).as_ref()),
                    Value::Array(a) => a.iter().any(|v| same(v, &needle)),
                    _ => false,
                })
            }
            E::Case(branches, fallback) => {
                for (test, value) in branches {
                    if test.condition(ctx, bound)? {
                        return value.evaluate(ctx, bound);
                    }
                }

                fallback.evaluate(ctx, bound)?
            }
            E::Match(input, branches, fallback) => {
                let input = input.evaluate(ctx, bound)?;

                match branches
                    .iter()
                    .find(|(labels, _)| labels.iter().any(|l| constant_is(l, &input)))
                {
                    Some((_, value)) => value.evaluate(ctx, bound)?,
                    None => fallback.evaluate(ctx, bound)?,
                }
            }
            E::Step(input, first, stops) => {
                let x = input.operand(ctx, bound)?;

                match stops.iter().take_while(|(at, _)| x >= *at).last() {
                    Some((_, value)) => value.evaluate(ctx, bound)?,
                    None => first.evaluate(ctx, bound)?,
                }
            }
            E::Interpolate(curve, space, input, stops) => {
                let (x0, first) = stops.first()?;

                // One value whatever the input, which MapLibre then does not evaluate: it may be in error
                if stops.len() == 1 {
                    return first.present(ctx, bound);
                }

                let x = input.operand(ctx, bound)?;

                if x <= *x0 {
                    return first.present(ctx, bound);
                }

                let Some(at) = stops.iter().position(|(at, _)| x < *at) else {
                    return stops.last()?.1.present(ctx, bound);
                };
                let ((xa, va), (xb, vb)) = (&stops[at - 1], &stops[at]);
                let a = va.present(ctx, bound)?;

                mix(a, vb.present(ctx, bound)?, factor(*curve, x, *xa, *xb), *space)
            }
            E::Rgb(channels) => {
                let mut c = [0.0, 0.0, 0.0, 1.0];

                for (k, channel) in channels.iter().take(4).enumerate() {
                    let v = channel.operand(ctx, bound)?;

                    c[k] = if k < 3 { v / 255.0 } else { v };
                }

                Value::Color(color_of_channels(c)?)
            }
            E::Arithmetic(op, values) => {
                let mut numbers = values.iter().map(|v| v.operand(ctx, bound));
                let mut next = || numbers.next().flatten();

                Value::Number(match op {
                    Arithmetic::Sum => numbers.sum::<Option<f64>>()?,
                    Arithmetic::Product => numbers.product::<Option<f64>>()?,
                    Arithmetic::Minus if values.len() == 1 => -next()?,
                    Arithmetic::Minus => next()? - next()?,
                    Arithmetic::Divide => next()? / next()?,
                    // As JavaScript's `%`: the sign of the dividend
                    Arithmetic::Remainder => next()? % next()?,
                    Arithmetic::Power => next()?.powf(next()?),
                    Arithmetic::Min => numbers.try_fold(f64::INFINITY, |least, n| Some(least.min(n?)))?,
                    Arithmetic::Max => numbers.try_fold(f64::NEG_INFINITY, |most, n| Some(most.max(n?)))?,
                })
            }
            E::Math(f, v) => Value::Number(f(v.operand(ctx, bound)?)),
            E::ToRgba(v) => {
                let v = v.evaluate(ctx, bound)?;

                if matches!(v, Value::Unsupported) {
                    return Some(v);
                }

                let Color([r, g, b, a]) = v.color()?;

                Value::Array(vec![
                    Value::Number(r * 255.0),
                    Value::Number(g * 255.0),
                    Value::Number(b * 255.0),
                    Value::Number(a),
                ])
            }
            E::Slice(input, start, end) => {
                let input = input.evaluate(ctx, bound)?;
                let start = start.operand(ctx, bound)?;
                let end = match end {
                    Some(end) => Some(end.operand(ctx, bound)?),
                    None => None,
                };

                match input {
                    Value::String(s) => {
                        let chars: Vec<char> = s.chars().collect();
                        let (from, to) = (
                            position(start, chars.len()),
                            end.map_or(chars.len(), |e| position(e, chars.len())),
                        );

                        Value::String(Cow::Owned(
                            chars.get(from..to.max(from)).unwrap_or_default().iter().collect(),
                        ))
                    }
                    Value::Array(a) => {
                        let (from, to) = (position(start, a.len()), end.map_or(a.len(), |e| position(e, a.len())));

                        Value::Array(a.get(from..to.max(from)).unwrap_or_default().to_vec())
                    }
                    Value::Unsupported => Value::Unsupported,
                    _ => return None,
                }
            }
            E::IndexOf(needle, haystack, from) => {
                let needle = needle.evaluate(ctx, bound)?;
                let haystack = haystack.evaluate(ctx, bound)?;
                // A negative start counts as 0, as JavaScript's `indexOf`
                let from = match from {
                    Some(from) => from.operand(ctx, bound)?.max(0.0) as usize,
                    None => 0,
                };

                match haystack {
                    Value::String(s) => {
                        let text = sought(&needle);
                        let start = s.char_indices().nth(from).map_or(s.len(), |(i, _)| i);

                        Value::Number(
                            s[start..]
                                .find(text.as_ref())
                                .map_or(-1.0, |byte| (from + s[start..start + byte].chars().count()) as f64),
                        )
                    }
                    Value::Array(a) => Value::Number(
                        a.iter()
                            .skip(from)
                            .position(|v| same(v, &needle))
                            .map_or(-1.0, |i| (from + i) as f64),
                    ),
                    Value::Unsupported => Value::Unsupported,
                    _ => return None,
                }
            }
            E::Let(values, body) => {
                let outer = bound.len();
                let values: Vec<Option<Value<'a>>> = values.iter().map(|v| v.evaluate(ctx, bound)).collect();

                bound.extend(values);

                let out = body.evaluate(ctx, bound);

                bound.truncate(outer);

                return out;
            }
            E::Var(at) => return bound.get(*at)?.clone(),
            E::Unsupported => Value::Unsupported,
        })
    }

    /// Its value where the operator needs one (a number, a text, a truth): null, as a property the feature does not
    /// have, is an evaluation error; `Value::Unsupported` is not
    fn present<'a>(&'a self, ctx: &Context<'a>, bound: &mut Vec<Option<Value<'a>>>) -> Option<Value<'a>> {
        self.evaluate(ctx, bound).filter(|value| !value.is_null())
    }

    /// Its truth, where the operator needs one: a value of another type is an evaluation error; that of an operator
    /// isard does not know is false
    fn condition<'a>(&'a self, ctx: &Context<'a>, bound: &mut Vec<Option<Value<'a>>>) -> Option<bool> {
        match self.present(ctx, bound)? {
            Value::Bool(truth) => Some(truth),
            Value::Unsupported => Some(false),
            _ => None,
        }
    }

    /// Its text, where the operator needs one, as `condition`: empty for an operator isard does not know
    fn present_text<'a>(&'a self, ctx: &Context<'a>, bound: &mut Vec<Option<Value<'a>>>) -> Option<Cow<'a, str>> {
        match self.present(ctx, bound)? {
            Value::String(text) => Some(text),
            Value::Unsupported => Some(Cow::Borrowed("")),
            _ => None,
        }
    }

    /// Its number, where the operator needs one (`present`)
    fn operand<'a>(&'a self, ctx: &Context<'a>, bound: &mut Vec<Option<Value<'a>>>) -> Option<f64> {
        match self {
            // The numbers written in the style and the zoom, the most frequent, without a value made then dropped
            Node::Literal(Constant::Number(n)) => Some(*n),
            Node::Zoom => Some(ctx.zoom),
            _ => self.present(ctx, bound).map(|value| value.number()),
        }
    }

    /// Whether it or one of its parts is one `test` takes
    fn any(&self, test: &dyn Fn(&Node) -> bool) -> bool {
        test(self) || self.parts().into_iter().any(|p| p.any(test))
    }

    /// The values it can take added to `found`; false if one is computed (`Expression::outcomes`)
    fn outcomes<'a>(&'a self, found: &mut Vec<Value<'a>>) -> bool {
        let mut chosen: Vec<&Node> = match self {
            Node::Literal(value) => {
                found.push(value.value());

                return true;
            }
            Node::Unsupported => {
                found.push(Value::Null);

                return true;
            }
            Node::Coalesce(values) => values.iter().collect(),
            Node::Case(branches, _) => branches.iter().map(|(_, value)| value).collect(),
            Node::Match(_, branches, _) => branches.iter().map(|(_, value)| value).collect(),
            Node::Step(_, _, stops) => stops.iter().map(|(_, value)| value).collect(),
            Node::Let(..) => Vec::new(),
            _ => return false,
        };

        if let Node::Case(_, last) | Node::Match(_, _, last) | Node::Step(_, last, _) | Node::Let(_, last) = self {
            chosen.push(last);
        }

        chosen.into_iter().all(|value| value.outcomes(found))
    }

    /// The zooms of its `interpolate` and `step` stops on the zoom, anywhere in it (a step's also just before it)
    fn zoom_stops(&self, zooms: &mut Vec<f64>) {
        match self {
            Node::Interpolate(_, _, input, stops) if matches!(**input, Node::Zoom) => {
                zooms.extend(stops.iter().map(|(z, _)| z));
            }
            Node::Step(input, _, stops) if matches!(**input, Node::Zoom) => {
                zooms.extend(stops.iter().flat_map(|(z, _)| [z - STEP_BEFORE, *z]));
            }
            _ => {}
        }
        self.parts().into_iter().for_each(|p| p.zoom_stops(zooms));
    }

    /// The expressions it is made of
    fn parts(&self) -> Vec<&Node> {
        use Node as E;

        match self {
            E::Literal(_)
            | E::Zoom
            | E::Get(_)
            | E::Has(_)
            | E::NotHas(_)
            | E::Id
            | E::GeometryType
            | E::Var(_)
            | E::Unsupported => Vec::new(),
            E::GetComputed(e)
            | E::HasComputed(e)
            | E::NumberFormat(e, _, _)
            | E::ToString(e)
            | E::ToBoolean(e)
            | E::TypeOf(e)
            | E::Length(e)
            | E::Upcase(e)
            | E::Downcase(e)
            | E::Not(e)
            | E::Math(_, e)
            | E::ToRgba(e) => vec![e],
            E::Concat(v)
            | E::Format(v)
            | E::ToNumber(v)
            | E::ToColor(v)
            | E::Assert(_, v)
            | E::Coalesce(v)
            | E::All(v)
            | E::Any(v)
            | E::Rgb(v)
            | E::Arithmetic(_, v) => v.iter().collect(),
            E::At(a, b)
            | E::Equal(a, b)
            | E::NotEqual(a, b)
            | E::Compare(_, a, b)
            | E::In(a, b)
            | E::GetIn(a, b)
            | E::HasIn(a, b) => vec![a, b],
            E::Case(branches, fallback) => branches.iter().flat_map(|(a, b)| [a, b]).chain([&**fallback]).collect(),
            E::Match(input, branches, fallback) => [&**input]
                .into_iter()
                .chain(branches.iter().map(|(_, v)| v))
                .chain([&**fallback])
                .collect(),
            E::Step(input, first, stops) => [&**input, &**first]
                .into_iter()
                .chain(stops.iter().map(|(_, v)| v))
                .collect(),
            E::Interpolate(_, _, input, stops) => [&**input].into_iter().chain(stops.iter().map(|(_, v)| v)).collect(),
            E::Slice(a, b, c) | E::IndexOf(a, b, c) => [&**a, &**b].into_iter().chain(c.as_deref()).collect(),
            E::Let(values, body) => values.iter().chain([&**body]).collect(),
        }
    }
}

/// What `in` and `index-of` seek in a text: a missing value as "null", as JavaScript's `indexOf` reads it (its text
/// elsewhere, an empty one, is in every text)
fn sought<'a>(needle: &Value<'a>) -> Cow<'a, str> {
    if needle.is_null() {
        Cow::Borrowed("null")
    } else {
        needle.text()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_number_is_written_plainly_or_as_the_host_writes_it() {
        let json =
            Json::parse(r#"["number-format", 1234.5678, {"locale": "fr", "max-fraction-digits": 1}]"#).expect("JSON");
        let written = |mut compiler: Compiler| {
            let context = Context {
                zoom: 0.0,
                geometry_type: GeometryType::Unknown,
                id: None,
                properties: &NoProperties,
            };

            compiler.value(&json).evaluate(&context).text().into_owned()
        };

        assert_eq!(written(Compiler::default()), "1234.6");
        assert_eq!(
            written(Compiler::writing_numbers(|number, format| format!(
                "{number} {format:?}"
            ))),
            "1234.5678 NumberFormat { locale: Some(\"fr\"), least_digits: None, most_digits: Some(1) }"
        );
        assert_eq!(
            plain_number(
                3.0,
                &NumberFormat {
                    least_digits: Some(2),
                    ..NumberFormat::default()
                }
            ),
            "3.00"
        );
    }

    #[test]
    fn sizes_written_in_a_style_stay_bounded() {
        let compile = |json: &str| {
            let mut compiler = Compiler::default();
            let expression = compiler.value(&Json::parse(json).expect("JSON"));

            (expression, compiler.unsupported)
        };
        let text = |json: &str| {
            let (expression, _) = compile(json);
            let ctx = Context {
                zoom: 0.0,
                geometry_type: crate::mvt::GeometryType::Point,
                id: None,
                properties: &NoProperties,
            };

            expression.evaluate(&ctx).text().into_owned()
        };

        assert_eq!(text(r#"["number-format", 1, {"min-fraction-digits": 1e6}]"#).len(), 102);
        assert_eq!(
            text(r#"["number-format", 1.5e300, {"max-fraction-digits": 400}]"#),
            "1.5e+300"
        );

        let (expression, _) = compile(r#"["interpolate", ["linear"], ["zoom"], 22, 0, 1e6, 1]"#);

        assert_eq!(expression.zoom_stops(), [22.0, 23.0, 24.0, 1e6]);
        assert!(
            compile(r#"["number-format", 5, {"currency": "EUR"}]"#)
                .1
                .contains("number-format currency")
        );
    }

    /// Every property 50
    struct FiftyEverywhere;

    impl Properties for FiftyEverywhere {
        fn get(&self, _: &Name) -> Option<Value<'_>> {
            Some(Value::Number(50.0))
        }

        fn get_text(&self, _: &str) -> Option<Value<'_>> {
            Some(Value::Number(50.0))
        }
    }

    #[test]
    fn a_function_of_the_zoom_and_a_property_keeps_its_base_for_the_zoom() {
        // MapLibre's `createFunction` gives 51 at zoom 10
        let function = Json::parse(
            r#"{"property":"n","base":2,"stops":[[{"zoom":10,"value":0},1],[{"zoom":10,"value":100},101]]}"#,
        )
        .expect("JSON");
        let mut compiler = Compiler::default();
        let expression = compiler.property(&function, true);
        let ctx = Context {
            zoom: 10.0,
            geometry_type: crate::mvt::GeometryType::Point,
            id: None,
            properties: &FiftyEverywhere,
        };

        assert_eq!(expression.evaluate(&ctx).number(), 51.0);
    }

    #[test]
    fn every_operator_listed_is_compiled_and_maplibre_s_others_are_reported() {
        for op in OPERATORS {
            let mut compiler = Compiler::default();
            let expression = compiler.value(&Json::Array(vec![Json::String((*op).to_owned())]));

            assert!(!matches!(expression.node, Node::Unsupported), "{op}");
            assert!(compiler.unsupported.is_empty(), "{op}");
        }

        let mut compiler = Compiler::default();
        let state = compiler.value(&Json::parse(r#"["feature-state", "hover"]"#).expect("JSON"));

        assert!(matches!(state.node, Node::Unsupported));
        assert_eq!(compiler.unsupported.iter().collect::<Vec<_>>(), ["feature-state"]);
        // A list of texts that names no operator is a literal (`text-font`)
        assert!(matches!(
            compiler
                .value(&Json::parse(r#"["Noto Sans Regular"]"#).expect("JSON"))
                .node,
            Node::Literal(_)
        ));
    }

    /// What the evaluation of an expression gives for a feature with no property: None on an error, null and the value
    /// of an operator isard does not know told apart
    fn outcome_of(expression: &str) -> String {
        let context = Context {
            zoom: 0.0,
            geometry_type: GeometryType::Unknown,
            id: None,
            properties: &NoProperties,
        };
        let expression = Compiler::default().value(&Json::parse(expression).expect("JSON"));
        let outcome = expression.node.evaluate(&context, &mut Vec::new());

        // Outside the evaluator, an error and an operator isard does not know are both null
        if matches!(outcome, None | Some(Value::Unsupported)) {
            assert_eq!(expression.evaluate(&context), Value::Null);
        }

        format!("{outcome:?}")
    }

    #[test]
    fn an_operator_isard_does_not_know_has_no_value_and_leaves_the_rest_evaluated() {
        for (expression, expected) in [
            (r#"["within", {}]"#, "Some(Unsupported)"),
            (r#"["case", ["within", {}], 1, 2]"#, "Some(Number(2.0))"),
            (r#"["!", ["is-supported-script", "a"]]"#, "Some(Bool(true))"),
            (r#"["any", ["within", {}], true]"#, "Some(Bool(true))"),
            (r#"["all", ["within", {}], true]"#, "Some(Bool(false))"),
            (r#"["+", ["distance", {}], 1]"#, "Some(Number(1.0))"),
            (r#"["coalesce", ["within", {}], 3]"#, "Some(Number(3.0))"),
            (r#"["==", ["feature-state", "hover"], null]"#, "Some(Bool(true))"),
            // Deeper in the condition
            (r#"["!", ["coalesce", ["within", {}], null]]"#, "Some(Bool(true))"),
            (
                r#"["case", ["boolean", ["feature-state", "hover"]], 1, 2]"#,
                "Some(Number(2.0))",
            ),
            (
                r#"["let", "in", ["within", {}], ["case", ["var", "in"], 1, 2]]"#,
                "Some(Number(2.0))",
            ),
            // Given to an operator that takes values of one type only
            (r#"["!", ["<", ["distance", {}], 5]]"#, "Some(Bool(true))"),
            (r#"["get", ["feature-state", "key"]]"#, "Some(Unsupported)"),
            (r#"["to-color", ["feature-state", "color"]]"#, "Some(Unsupported)"),
            (r#"["to-rgba", ["feature-state", "color"]]"#, "Some(Unsupported)"),
            (r#"["length", ["split", "a,b", ","]]"#, "Some(Unsupported)"),
            (r#"["at", 0, ["split", "a,b", ","]]"#, "Some(Unsupported)"),
            (r#"["slice", ["split", "a,b", ","], 1]"#, "Some(Unsupported)"),
            (r#"["index-of", "a", ["split", "a,b", ","]]"#, "Some(Unsupported)"),
        ] {
            assert_eq!(outcome_of(expression), expected, "{expression}");
        }
    }

    #[test]
    fn a_missing_property_beside_an_operator_isard_does_not_know_is_still_an_error() {
        for expression in [
            r#"["case", ["within", {}], 1, ["+", ["get", "nope"], 1]]"#,
            r#"["case", ["get", "nope"], 1, ["within", {}]]"#,
            r#"["<", ["distance", {}], ["get", "nope"]]"#,
            r#"["+", ["distance", {}], ["get", "nope"]]"#,
            r#"["let", "in", ["within", {}], ["!", ["get", "nope"]]]"#,
        ] {
            assert_eq!(outcome_of(expression), "None", "{expression}");
            // The error is that of the whole, whatever is around it
            for around in [
                format!(r#"["coalesce", {expression}, 3]"#),
                format!(r#"["to-boolean", {expression}]"#),
                format!(r#"["any", ["within", {{}}], {expression}]"#),
            ] {
                assert_eq!(outcome_of(&around), "None", "{around}");
            }
        }

        // Null by itself, an error once an operator needs a number
        let lanes = r#"["case", ["boolean", ["feature-state", "hover"], false], 2, ["get", "lanes"]]"#;

        assert_eq!(outcome_of(lanes), "Some(Null)");
        assert_eq!(outcome_of(&format!(r#"["*", {lanes}, 2]"#)), "None");
    }

    #[test]
    fn a_missing_needle_is_sought_as_null_in_a_text() {
        // JavaScript's `indexOf(null)` seeks "null" in a text; in a list, null itself
        assert_eq!(
            outcome_of(r#"["in", ["get", "nope"], "motorway trunk"]"#),
            "Some(Bool(false))"
        );
        assert_eq!(
            outcome_of(r#"["index-of", ["get", "nope"], "motorway"]"#),
            "Some(Number(-1.0))"
        );
        assert_eq!(
            outcome_of(r#"["in", ["get", "nope"], "null and void"]"#),
            "Some(Bool(true))"
        );
        assert_eq!(outcome_of(r#"["in", "", "motorway"]"#), "Some(Bool(true))");
    }
}
