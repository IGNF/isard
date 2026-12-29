//! Domain · geodesy — a CRS's WKT text read into its tree of keywords and values (WKT1 as GDAL and ESRI write it,
//! WKT2); does not know what the nodes mean (`file_crs` reads them).
//!
//! Numbers are read without the standard library's float parser, which the engines' modules do not carry for so
//! little: a plain decimal (`0.3048`, `-45`, `298.257222101`, `1e-5`) as an integer and a power of ten.

/// A WKT node: its keyword (upper case) and its values, in order
#[derive(Clone, Debug, PartialEq)]
pub struct Node {
    /// Upper case: `PROJCS`, `PARAMETER`
    pub keyword: String,
    /// Its values in the order written
    pub values: Vec<Value>,
}

/// A value of a WKT node
#[derive(Clone, Debug, PartialEq)]
pub enum Value {
    /// A quoted text, its doubled quotes made single
    Text(String),
    /// A number (NaN for one this reader does not take)
    Number(f64),
    /// A bare word (`AXIS["Easting", EAST]`)
    Word(String),
    /// A node inside it
    Node(Node),
}

impl Value {
    /// The value as a number: a number, or a text holding one (`AUTHORITY["EPSG","2154"]`)
    #[must_use]
    pub fn number(&self) -> Option<f64> {
        match self {
            Self::Number(n) => Some(*n),
            Self::Text(text) => decimal(text.trim().as_bytes()),
            _ => None,
        }
        .filter(|n| n.is_finite())
    }

    /// The value as text: a quoted text or a bare word
    #[must_use]
    pub fn text(&self) -> Option<&str> {
        match self {
            Self::Text(text) | Self::Word(text) => Some(text),
            _ => None,
        }
    }
}

impl Node {
    /// Its child nodes of a keyword, in order
    pub fn children<'a, 'k>(&'a self, keyword: &'k str) -> impl Iterator<Item = &'a Self> + use<'a, 'k> {
        self.values.iter().filter_map(move |value| match value {
            Value::Node(node) if node.keyword == keyword => Some(node),
            _ => None,
        })
    }

    /// Its first child node of a keyword
    #[must_use]
    pub fn child(&self, keyword: &str) -> Option<&Self> {
        self.children(keyword).next()
    }

    /// The first node of one of `keywords`, itself or a descendant, in the text's order
    #[must_use]
    pub fn find(&self, keywords: &[&str]) -> Option<&Self> {
        if keywords.contains(&self.keyword.as_str()) {
            return Some(self);
        }

        self.values.iter().find_map(|value| match value {
            Value::Node(node) => node.find(keywords),
            _ => None,
        })
    }

    /// Every node of one of `keywords`, itself and its descendants, in the text's order
    #[must_use]
    pub fn all(&self, keywords: &[&str]) -> Vec<&Self> {
        let mut found = Vec::new();

        self.collect(keywords, &mut found);

        found
    }

    fn collect<'a>(&'a self, keywords: &[&str], found: &mut Vec<&'a Self>) {
        if keywords.contains(&self.keyword.as_str()) {
            found.push(self);
        }
        for value in &self.values {
            if let Value::Node(node) = value {
                node.collect(keywords, found);
            }
        }
    }

    /// Its own EPSG code: its `AUTHORITY["EPSG", …]` (WKT1) or `ID["EPSG", …]` (WKT2)
    #[must_use]
    pub fn epsg_code(&self) -> Option<u32> {
        self.children("AUTHORITY")
            .chain(self.children("ID"))
            .next()
            .and_then(code_of)
    }

    /// Its first value, when a text: its name
    #[must_use]
    pub fn name(&self) -> Option<&str> {
        self.values.first().and_then(Value::text)
    }
}

/// The code of an `AUTHORITY` or `ID` node naming EPSG
fn code_of(node: &Node) -> Option<u32> {
    let [authority, code, ..] = node.values.as_slice() else {
        return None;
    };
    let code = code.number()?;

    (authority.text() == Some("EPSG") && code >= 0.0 && code <= f64::from(u32::MAX) && code.fract() == 0.0)
        .then_some(code as u32)
}

/// A WKT text's tokens: quoted texts, words, numbers and the brackets and commas; any other character skipped
fn tokens(text: &str) -> Vec<&str> {
    let bytes = text.as_bytes();
    let mut found = Vec::new();
    let mut at = 0;

    while at < bytes.len() {
        let start = at;
        let c = bytes[at];

        if c == b'"' {
            // To the closing quote, a doubled quote kept inside
            at += 1;
            while at < bytes.len() {
                if bytes[at] == b'"' {
                    if bytes.get(at + 1) == Some(&b'"') {
                        at += 2;
                        continue;
                    }
                    break;
                }
                at += 1;
            }
            if at >= bytes.len() {
                // An unclosed quote: no more tokens
                break;
            }
            at += 1;
        } else if c.is_ascii_alphabetic() || c == b'_' {
            while at < bytes.len() && (bytes[at].is_ascii_alphanumeric() || bytes[at] == b'_') {
                at += 1;
            }
        } else if c.is_ascii_digit()
            || c == b'.'
            || (c == b'-' && bytes.get(at + 1).is_some_and(|b| b.is_ascii_digit() || *b == b'.'))
        {
            at += 1;
            while at < bytes.len() && (bytes[at].is_ascii_digit() || bytes[at] == b'.') {
                at += 1;
            }
            // An exponent, when digits follow
            if matches!(bytes.get(at), Some(b'e' | b'E')) {
                let sign = usize::from(matches!(bytes.get(at + 1), Some(b'+' | b'-')));

                if bytes.get(at + 1 + sign).is_some_and(u8::is_ascii_digit) {
                    at += 1 + sign;
                    while at < bytes.len() && bytes[at].is_ascii_digit() {
                        at += 1;
                    }
                }
            }
        } else if matches!(c, b'[' | b']' | b'(' | b')' | b',') {
            at += 1;
        } else {
            at += 1;
            continue;
        }
        found.push(&text[start..at]);
    }

    found
}

/// The deepest brackets read. A CRS's WKT has ten levels at most; a text of a file that opens thousands would otherwise
/// overflow the stack, the parser calling itself at each
const MAX_DEPTH: usize = 32;

/// The tree of a WKT text, its first node; None if it does not parse
#[must_use]
pub fn parse(text: &str) -> Option<Node> {
    node(&tokens(text), &mut 0, MAX_DEPTH)
}

/// The trees of a WKT text whose nodes follow one another: ESRI writes a vertical CRS after the projected one,
/// `PROJCS[…],VERTCS[…]`. Those before the first that does not parse
#[must_use]
pub fn parse_all(text: &str) -> Vec<Node> {
    let tokens = tokens(text);
    let mut at = 0;
    let mut roots = Vec::new();

    while let Some(root) = node(&tokens, &mut at, MAX_DEPTH) {
        roots.push(root);
        if tokens.get(at) == Some(&",") {
            at += 1;
        }
    }

    roots
}

/// A quoted token's text: without its quotes, its doubled quotes made single
fn unquoted(token: &str) -> String {
    let mut text = String::with_capacity(token.len());
    let mut quote = false;

    for c in token.chars().skip(1).take(token.chars().count().saturating_sub(2)) {
        // The second quote of a pair is skipped
        if c == '"' && quote {
            quote = false;
            continue;
        }
        quote = c == '"';
        text.push(c);
    }

    text
}

fn is_open(token: Option<&&str>) -> bool {
    matches!(token, Some(&"[" | &"("))
}

/// The node starting at `at`: its keyword, its bracket, its values to the closing bracket; none past `depth` levels
fn node(tokens: &[&str], at: &mut usize, depth: usize) -> Option<Node> {
    let inside = depth.checked_sub(1)?;
    let keyword = *tokens.get(*at)?;

    *at += 1;
    if !is_open(tokens.get(*at)) {
        return None;
    }
    *at += 1;

    let mut values = Vec::new();

    while let Some(&token) = tokens.get(*at) {
        match token {
            "]" | ")" => {
                *at += 1;

                return Some(Node {
                    keyword: keyword.to_ascii_uppercase(),
                    values,
                });
            }
            "," => *at += 1,
            _ if token.starts_with('"') => {
                values.push(Value::Text(unquoted(token)));
                *at += 1;
            }
            _ if token.starts_with(|c: char| c.is_ascii_digit() || c == '.' || c == '-') => {
                values.push(Value::Number(decimal(token.as_bytes()).unwrap_or(f64::NAN)));
                *at += 1;
            }
            _ if is_open(tokens.get(*at + 1)) => values.push(Value::Node(node(tokens, at, inside)?)),
            _ => {
                values.push(Value::Word(token.to_owned()));
                *at += 1;
            }
        }
    }

    None
}

/// The unsigned integer of its leading digits; none without one
#[must_use]
pub fn digits(bytes: &[u8]) -> Option<u32> {
    let end = bytes.iter().position(|b| !b.is_ascii_digit()).unwrap_or(bytes.len());

    (end > 0).then(|| {
        bytes[..end]
            .iter()
            .try_fold(0u32, |n, &b| n.checked_mul(10)?.checked_add(u32::from(b - b'0')))
    })?
}

/// Ten to a power, exactly up to 10^22
fn power_of_ten(n: u32) -> f64 {
    10f64.powi(n.min(308) as i32)
}

/// A decimal number (`1`, `-45`, `0.304800609601219`, `298.257222101`, `1e-5`): its digits an integer divided by a
/// power of ten, rounded as a float parser rounds it while the integer is under 2^53 and the power 22 or less (a WKT's
/// numbers are); digits past 2^53 dropped (the last ulp then off). None for another form
#[must_use]
pub fn decimal(bytes: &[u8]) -> Option<f64> {
    let (negative, bytes) = match bytes.split_first() {
        Some((b'-', rest)) => (true, rest),
        Some((b'+', rest)) => (false, rest),
        _ => (false, bytes),
    };
    let (number, exponent) = match bytes.iter().position(|&b| b == b'e' || b == b'E') {
        Some(e) => (&bytes[..e], Some(&bytes[e + 1..])),
        None => (bytes, None),
    };
    let (whole, fraction) = match number.iter().position(|&b| b == b'.') {
        Some(dot) => (&number[..dot], &number[dot + 1..]),
        None => (number, &[][..]),
    };

    if (whole.is_empty() && fraction.is_empty()) || !whole.iter().chain(fraction).all(u8::is_ascii_digit) {
        return None;
    }

    // The digits as an integer while it is exact as a float, the power of ten of the decimal point
    let mut mantissa = 0u64;
    let mut scale = -(fraction.len() as i64);
    let mut full = false;

    for &b in whole.iter().chain(fraction) {
        let next = mantissa
            .checked_mul(10)
            .and_then(|n| n.checked_add(u64::from(b - b'0')));

        if let Some(n) = next.filter(|&n| n < 1 << 53 && !full) {
            mantissa = n;
        } else {
            // Past 2^53 this digit and the next are dropped, each a power of ten less to divide by
            full = true;
            scale += 1;
        }
    }

    let exponent = match exponent {
        Some(text) => {
            let (minus, text) = match text.split_first() {
                Some((b'-', rest)) => (true, rest),
                Some((b'+', rest)) => (false, rest),
                _ => (false, text),
            };
            let value = i64::from(digits(text).filter(|_| text.iter().all(u8::is_ascii_digit))?);

            if minus { -value } else { value }
        }
        None => 0,
    };
    let scale = scale + exponent;
    let magnitude = u32::try_from(scale.unsigned_abs()).unwrap_or(u32::MAX);
    let value = if scale < 0 {
        mantissa as f64 / power_of_ten(magnitude)
    } else {
        mantissa as f64 * power_of_ten(magnitude)
    };

    Some(if negative { -value } else { value })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_as_a_float_parser_reads_them() {
        for text in [
            "1",
            "0.3048",
            "0.304800609601219",
            "1200.0",
            "0.01",
            ".5",
            "-45",
            "298.257222101",
            "6378137.0",
            "1e3",
            "2.5E-2",
            "-0.0",
        ] {
            assert_eq!(decimal(text.as_bytes()), text.parse::<f64>().ok(), "{text}");
        }
        // Past 2^53, within two ulps (sixteen digits kept of seventeen)
        let long = decimal(b"0.017453292519943295").unwrap();

        assert!((long - 0.017_453_292_519_943_295_f64).abs() <= 2.0 * f64::EPSILON * long);
        assert_eq!(decimal(b""), None);
        assert_eq!(decimal(b"1e"), None);
        assert_eq!(decimal(b"abc"), None);
    }

    #[test]
    fn a_tree_of_keywords_texts_numbers_and_words() {
        let root = parse(
            r#"PROJCS["a ""b""",GEOGCS["g"],AXIS["Easting",EAST],PARAMETER["k",0.9996],AUTHORITY["EPSG","2154"]]"#,
        )
        .unwrap();

        assert_eq!(root.keyword, "PROJCS");
        assert_eq!(root.name(), Some(r#"a "b""#));
        assert_eq!(root.epsg_code(), Some(2154));
        assert_eq!(root.child("AXIS").unwrap().values[1], Value::Word("EAST".into()));
        assert_eq!(root.child("PARAMETER").unwrap().values[1].number(), Some(0.9996));
        assert!(parse("PROJCS[\"unclosed\"").is_none());
        assert!(parse("not wkt").is_none());
    }

    #[test]
    fn brackets_opened_without_end_are_refused() {
        assert!(parse(&"A[".repeat(500_000)).is_none());
        assert!(parse(&format!("{}{}", "A[".repeat(33), "]".repeat(33))).is_none());
        assert!(parse(&format!("{}{}", "A[".repeat(32), "]".repeat(32))).is_some());
    }

    #[test]
    fn nodes_beside_one_another() {
        let roots = parse_all(r#"PROJCS["p"],VERTCS["v"]"#);

        assert_eq!(roots.iter().filter_map(Node::name).collect::<Vec<_>>(), ["p", "v"]);
    }
}
