//! The values a style's expressions take and give, and how one is read as another (a number, a text, a truth), as
//! MapLibre's expressions read them.

use super::color::{Color, parse_css_color};
use std::borrow::Cow;

/// A value of an expression: borrowed from the style or the feature where it can be
#[derive(Clone, Debug, PartialEq)]
pub enum Value<'a> {
    /// No value
    Null,
    /// `true` or `false`
    Bool(bool),
    /// A number
    Number(f64),
    /// A text
    String(Cow<'a, str>),
    /// A color (`rgb`, `to-color`, an interpolation of colors)
    Color(Color),
    /// A list
    Array(Vec<Value<'a>>),
}

impl<'a> Value<'a> {
    /// A string borrowed
    #[must_use]
    pub fn str(text: &'a str) -> Self {
        Self::String(Cow::Borrowed(text))
    }

    /// Whether it is null
    #[must_use]
    pub fn is_null(&self) -> bool {
        matches!(self, Self::Null)
    }

    /// As a number, the way JavaScript's `Number()` reads it (null and an empty text 0, a boolean 0 or 1, a text its
    /// number or NaN, a list of one value that value's)
    #[must_use]
    pub fn number(&self) -> f64 {
        match self {
            Self::Null => 0.0,
            Self::Bool(b) => f64::from(u8::from(*b)),
            Self::Number(n) => *n,
            Self::String(s) => text_number(s),
            Self::Color(_) => f64::NAN,
            Self::Array(a) => match a.as_slice() {
                [] => 0.0,
                [one] => one.number(),
                _ => f64::NAN,
            },
        }
    }

    /// Whether it counts as true: not null, false, 0, NaN or an empty text
    #[must_use]
    pub fn truthy(&self) -> bool {
        match self {
            Self::Null => false,
            Self::Bool(b) => *b,
            Self::Number(n) => *n != 0.0 && !n.is_nan(),
            Self::String(s) => !s.is_empty(),
            Self::Color(_) | Self::Array(_) => true,
        }
    }

    /// As a text, the way JavaScript writes it (null as empty)
    #[must_use]
    pub fn text(&self) -> Cow<'a, str> {
        match self {
            Self::Null => Cow::Borrowed(""),
            Self::Bool(b) => Cow::Borrowed(if *b { "true" } else { "false" }),
            Self::Number(n) => Cow::Owned(number_text(*n)),
            Self::String(s) => s.clone(),
            Self::Color(c) => Cow::Owned(c.css()),
            Self::Array(a) => Cow::Owned(a.iter().map(Value::text).collect::<Vec<_>>().join(",")),
        }
    }

    /// As a color: itself, or a text that is a CSS color; None otherwise
    #[must_use]
    pub fn color(&self) -> Option<Color> {
        match self {
            Self::Color(c) => Some(*c),
            Self::String(s) => parse_css_color(s),
            _ => None,
        }
    }
}

/// A text's number as JavaScript's `Number()` reads it: blanks around it ignored, empty 0, `0x` hexadecimal, NaN when it
/// is not one
fn text_number(s: &str) -> f64 {
    let t = s.trim();

    if t.is_empty() {
        return 0.0;
    }
    if let Some(hex) = t.strip_prefix("0x").or_else(|| t.strip_prefix("0X")) {
        return u64::from_str_radix(hex, 16).map_or(f64::NAN, |n| n as f64);
    }

    match t {
        "Infinity" | "+Infinity" => f64::INFINITY,
        "-Infinity" => f64::NEG_INFINITY,
        // Rust reads these, JavaScript does not
        _ if t.eq_ignore_ascii_case("inf") || t.eq_ignore_ascii_case("nan") || t.contains("infinity") => f64::NAN,
        _ => t.parse().unwrap_or(f64::NAN),
    }
}

/// A number as JavaScript writes it: the shortest text that reads back to it, an exponent past 1e21
#[must_use]
pub fn number_text(n: f64) -> String {
    if n.is_nan() {
        return "NaN".to_owned();
    }
    if n.is_infinite() {
        return if n > 0.0 { "Infinity" } else { "-Infinity" }.to_owned();
    }
    if n == 0.0 {
        return "0".to_owned();
    }
    if n.abs() >= 1e21 || n.abs() < 1e-6 {
        // `1e21` as `1e+21`, as JavaScript
        let e = format!("{n:e}");

        return if e.contains("e-") { e } else { e.replace('e', "e+") };
    }

    format!("{n}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn values_read_as_javascript_reads_them() {
        assert_eq!(Value::str(" 12.5 ").number(), 12.5);
        assert_eq!(Value::str("").number(), 0.0);
        assert!(Value::str("abc").number().is_nan());
        assert!(Value::str("inf").number().is_nan());
        assert_eq!(Value::Bool(true).number(), 1.0);
        assert_eq!(Value::Null.number(), 0.0);
        assert!(!Value::str("").truthy() && Value::str("0").truthy() && !Value::Number(f64::NAN).truthy());
        assert_eq!(Value::Number(2.0).text(), "2");
        assert_eq!(Value::Number(0.1 + 0.2).text(), "0.30000000000000004");
        assert_eq!(Value::Number(1e21).text(), "1e+21");
        assert_eq!(Value::Number(-0.0).text(), "0");
        assert_eq!(Value::Array(vec![Value::Number(1.0), Value::str("a")]).text(), "1,a");
    }
}
