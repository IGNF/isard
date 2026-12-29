//! The values a style's expressions take and give, and how one is read as another (a number, a text, a truth), as
//! MapLibre's expressions read them.

use super::color::{Color, parse_css_color};
use super::expression::Constant;
use crate::mvt;
use std::borrow::Cow;
use std::collections::BTreeMap;

/// A value of an expression: borrowed from the style or the feature where it can be
#[derive(Clone, Debug, PartialEq)]
pub enum Value<'a> {
    /// No value
    Null,
    /// The value of an operator isard does not know: read as null, but not an evaluation error where a value is needed.
    /// `Expression::evaluate` gives it as null
    Unsupported,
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
    /// An object the style writes (`["literal", { … }]`)
    Object(&'a BTreeMap<String, Constant>),
}

/// The value of a vector tile's property
impl<'a> From<mvt::Value<'a>> for Value<'a> {
    fn from(value: mvt::Value<'a>) -> Self {
        match value {
            mvt::Value::String(text) => Self::str(text),
            mvt::Value::Number(number) => Self::Number(number),
            mvt::Value::Bool(truth) => Self::Bool(truth),
        }
    }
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
            Self::Null | Self::Unsupported => 0.0,
            Self::Bool(b) => f64::from(u8::from(*b)),
            Self::Number(n) => *n,
            Self::String(s) => text_number(s),
            Self::Color(_) | Self::Object(_) => f64::NAN,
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
            Self::Null | Self::Unsupported => false,
            Self::Bool(b) => *b,
            Self::Number(n) => *n != 0.0 && !n.is_nan(),
            Self::String(s) => !s.is_empty(),
            Self::Color(_) | Self::Array(_) | Self::Object(_) => true,
        }
    }

    /// As a text, as `MapLibre`'s `valueToString`: null empty, a list or an object as JSON
    #[must_use]
    pub fn text(&self) -> Cow<'a, str> {
        match self {
            Self::Null | Self::Unsupported => Cow::Borrowed(""),
            Self::Bool(b) => Cow::Borrowed(if *b { "true" } else { "false" }),
            Self::Number(n) => Cow::Owned(number_text(*n)),
            Self::String(s) => s.clone(),
            Self::Color(c) => Cow::Owned(c.css()),
            Self::Array(_) | Self::Object(_) => Cow::Owned(self.json()),
        }
    }

    /// As JSON, the way JavaScript's `JSON.stringify` writes it
    fn json(&self) -> String {
        match self {
            Self::Null | Self::Unsupported => "null".to_owned(),
            Self::Number(n) if !n.is_finite() => "null".to_owned(),
            Self::Bool(_) | Self::Number(_) => self.text().into_owned(),
            Self::String(_) | Self::Color(_) => quoted(&self.text()),
            Self::Array(items) => format!("[{}]", items.iter().map(Self::json).collect::<Vec<_>>().join(",")),
            Self::Object(entries) => {
                let entries: Vec<String> = entries
                    .iter()
                    .map(|(key, value)| format!("{}:{}", quoted(key), value.value().json()))
                    .collect();

                format!("{{{}}}", entries.join(","))
            }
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

/// A text as a JSON string (written here: `serde_json`'s writer weighs on the vector tiles module)
fn quoted(text: &str) -> String {
    let mut out = String::from('"');

    for c in text.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            '\u{8}' => out.push_str("\\b"),
            '\u{c}' => out.push_str("\\f"),
            c if c < ' ' => {
                let code = u32::from(c);
                let digit = |n: u32| char::from_digit(n, 16).unwrap_or('0');

                out.push_str("\\u00");
                out.extend([digit(code >> 4), digit(code & 15)]);
            }
            c => out.push(c),
        }
    }
    out.push('"');

    out
}

/// A text's number as JavaScript's `Number()` reads it: blanks around it ignored, empty 0, `0x`, `0o` and `0b`
/// prefixes, `Infinity` as it is written, NaN when it is not one
fn text_number(s: &str) -> f64 {
    let t = s.trim();

    if t.is_empty() {
        return 0.0;
    }

    // `0x`, `0o`, `0b` and their digits (no sign before them)
    let radix = match t.get(..2) {
        Some("0x" | "0X") => 16,
        Some("0o" | "0O") => 8,
        Some("0b" | "0B") => 2,
        _ => 10,
    };

    if radix != 10 {
        return u64::from_str_radix(&t[2..], radix).map_or(f64::NAN, |n| n as f64);
    }

    match t {
        "Infinity" | "+Infinity" => f64::INFINITY,
        "-Infinity" => f64::NEG_INFINITY,
        // Only digits, a point, an exponent and signs: Rust reads `inf`, `NaN`, `INFINITY`, JavaScript does not
        _ if !t
            .bytes()
            .all(|b| b.is_ascii_digit() || matches!(b, b'.' | b'e' | b'E' | b'+' | b'-')) =>
        {
            f64::NAN
        }
        _ => t.parse().unwrap_or(f64::NAN),
    }
}

/// A number as JavaScript writes it: the fewest digits that read back to it, in an exponent from 1e21 up and under
/// 1e-6. Written here rather than by the standard library's formatting of floats, which weighed some 6 KB gzipped in
/// the vector tiles module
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

    let sign = if n < 0.0 { "-" } else { "" };
    let x = n.abs();

    // A whole number up to 2^53, where every whole number is a float: its digits as they are
    if x.fract() == 0.0 && x <= 9_007_199_254_740_992.0 {
        return format!("{sign}{}", x as u128);
    }

    let (digits, exponent) = shortest_digits(x);

    format!("{sign}{}", placed(&digits, exponent))
}

/// The fewest significant digits of a positive number that read back to it, and the power of ten of the first: its
/// exact decimal value rounded to one digit, two… (half to even), the first that reads back, as JavaScript's
/// `Number.prototype.toString` chooses them
fn shortest_digits(x: f64) -> (String, i32) {
    let (exact, exponent) = exact_decimal(x);

    for precision in 1..exact.len() {
        let (digits, exponent) = rounded(&exact, exponent, precision);

        if placed(&digits, exponent).parse::<f64>() == Ok(x) {
            return (digits, exponent);
        }
    }

    (exact.trim_end_matches('0').to_owned(), exponent)
}

/// Every decimal digit of a positive float (it is `m × 2^e`: `m × 5^-e / 10^-e` when `e` is negative), and the power
/// of ten of the first
fn exact_decimal(x: f64) -> (String, i32) {
    /// Limbs of a big number, base 10^9, the lowest first
    const BASE: u64 = 1_000_000_000;

    let bits = x.to_bits();
    let (biased, fraction) = ((bits >> 52) & 0x7ff, bits & ((1 << 52) - 1));
    let (mantissa, power_of_two) = if biased == 0 {
        (fraction, -1074)
    } else {
        (fraction | 1 << 52, biased as i32 - 1075)
    };
    let mut limbs = vec![mantissa % BASE, mantissa / BASE % BASE, mantissa / BASE / BASE];
    let (factor, times) = if power_of_two >= 0 {
        (2, power_of_two)
    } else {
        (5, -power_of_two)
    };

    for _ in 0..times {
        let mut carry = 0;

        for limb in &mut limbs {
            let v = *limb * factor + carry;

            *limb = v % BASE;
            carry = v / BASE;
        }
        if carry > 0 {
            limbs.push(carry);
        }
    }
    while limbs.len() > 1 && limbs.last() == Some(&0) {
        limbs.pop();
    }

    let mut digits = limbs.last().map(u64::to_string).unwrap_or_default();

    for limb in limbs.iter().rev().skip(1) {
        let limb = limb.to_string();

        digits.push_str(&"0".repeat(9 - limb.len()));
        digits.push_str(&limb);
    }

    let exponent = digits.len() as i32 - 1 + power_of_two.min(0);

    (digits, exponent)
}

/// Decimal digits (the first at 10^`exponent`) rounded to `precision`, half to even, trailing zeros left out; the power
/// of ten of the first again (one more when the rounding carries past it)
fn rounded(digits: &str, exponent: i32, precision: usize) -> (String, i32) {
    let (kept, rest) = digits.as_bytes().split_at(precision);
    let mut kept = kept.to_vec();
    let up = match rest.first() {
        Some(b'6'..=b'9') => true,
        Some(b'5') => rest[1..].iter().any(|&d| d != b'0') || kept.last().is_some_and(|d| (d - b'0') % 2 == 1),
        _ => false,
    };
    let mut exponent = exponent;

    if up {
        let mut at = kept.len();

        loop {
            if at == 0 {
                kept.insert(0, b'1');
                kept.pop();
                exponent += 1;
                break;
            }
            at -= 1;
            if kept[at] == b'9' {
                kept[at] = b'0';
            } else {
                kept[at] += 1;
                break;
            }
        }
    }

    let text = String::from_utf8(kept).unwrap_or_default();

    (text.trim_end_matches('0').to_owned(), exponent)
}

/// Significant digits (`d.ddd` × 10^`exponent`) as JavaScript places them: a decimal point from 1e-6 to under 1e21,
/// an exponent otherwise (`1.5e-7`, `1e+21`)
fn placed(digits: &str, exponent: i32) -> String {
    let (first, rest) = digits.split_at(1);

    if !(-7 < exponent && exponent < 21) {
        let point = if rest.is_empty() { "" } else { "." };
        let sign = if exponent < 0 { "-" } else { "+" };

        return format!("{first}{point}{rest}e{sign}{}", exponent.unsigned_abs());
    }
    if exponent < 0 {
        return format!("0.{}{digits}", "0".repeat(exponent.unsigned_abs() as usize - 1));
    }

    let whole = exponent as usize + 1;

    if digits.len() <= whole {
        format!("{digits}{}", "0".repeat(whole - digits.len()))
    } else {
        format!("{}.{}", &digits[..whole], &digits[whole..])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_are_written_with_the_fewest_digits_that_read_back() {
        // Each reads back to its number (the digits are JavaScript's: `to-string` in tests/fixtures/maplibre-style.json)
        let mut bits = 0x9e37_79b9_7f4a_7c15u64;

        for _ in 0..20_000 {
            bits = bits
                .wrapping_mul(6_364_136_223_846_793_005)
                .wrapping_add(1_442_695_040_888_963_407);

            let x = f64::from_bits(bits);

            if x.is_finite() {
                assert_eq!(number_text(x).parse::<f64>(), Ok(x), "{x:e}");
            }
        }
    }

    #[test]
    fn values_read_as_javascript_reads_them() {
        assert_eq!(Value::str(" 12.5 ").number(), 12.5);
        assert_eq!(Value::str("").number(), 0.0);
        assert!(Value::str("abc").number().is_nan());
        assert!(Value::str("inf").number().is_nan());
        assert!(Value::str("INFINITY").number().is_nan());
        assert_eq!(Value::str("-Infinity").number(), f64::NEG_INFINITY);
        assert_eq!(Value::str("0b101").number(), 5.0);
        assert_eq!(Value::str("0o17").number(), 15.0);
        assert_eq!(Value::str(" 0xff ").number(), 255.0);
        assert!(Value::str("-0x1").number().is_nan());
        assert_eq!(Value::Bool(true).number(), 1.0);
        assert_eq!(Value::Null.number(), 0.0);
        assert!(!Value::str("").truthy() && Value::str("0").truthy() && !Value::Number(f64::NAN).truthy());
        assert_eq!(Value::Number(2.0).text(), "2");
        assert_eq!(Value::Number(0.1 + 0.2).text(), "0.30000000000000004");
        assert_eq!(Value::Number(1e21).text(), "1e+21");
        assert_eq!(Value::Number(-0.0).text(), "0");
        assert_eq!(Value::Number(123.456).text(), "123.456");
        assert_eq!(Value::Number(-0.5).text(), "-0.5");
        assert_eq!(Value::Number(0.000_001).text(), "0.000001");
        assert_eq!(Value::Number(1.5e-7).text(), "1.5e-7");
        assert_eq!(Value::Number(1.234_5e22).text(), "1.2345e+22");
        assert_eq!(Value::Number(std::f64::consts::PI).text(), "3.141592653589793");
        assert_eq!(Value::Number(5e-324).text(), "5e-324");
        assert_eq!(Value::Number(f64::MAX).text(), "1.7976931348623157e+308");
        assert_eq!(Value::Number(9_007_199_254_740_993.0).text(), "9007199254740992");
        assert_eq!(
            Value::Array(vec![Value::Number(1.0), Value::str("a")]).text(),
            "[1,\"a\"]"
        );
        assert_eq!(quoted("a\"\\\n\u{1}é"), r#""a\"\\\n\u0001é""#);
    }
}
