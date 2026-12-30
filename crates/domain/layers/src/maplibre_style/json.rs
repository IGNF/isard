//! A style's JSON, read in one pass into values: the little of JSON a style needs, without a serialization framework
//! (`serde_json` made the vector tiles module some 20 KB larger gzipped for this one read per style), and written back.

use std::fmt;

/// How deep a text's lists and objects may be, one in another: past it the text is refused, since each level is a call
/// deeper of the reading (and of the expressions' compilation), and a file from outside must not overflow the stack.
/// The limit of `serde_json`; styles stay under 20
const MAX_DEPTH: usize = 128;

/// A JSON value
#[derive(Clone, Debug, PartialEq)]
pub enum Json {
    /// `null`
    Null,
    /// `true` or `false`
    Bool(bool),
    /// A number
    Number(f64),
    /// A text
    String(String),
    /// A list
    Array(Vec<Json>),
    /// An object: its keys and values, in their order
    Object(Vec<(String, Json)>),
}

/// The text is not JSON, or its values are too deep (`MAX_DEPTH`): the byte where reading it stopped
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Malformed {
    /// Its place in the text, in bytes
    pub at: usize,
}

impl Json {
    /// A JSON text read
    ///
    /// # Errors
    ///
    /// The text is not JSON, has something past its value, or is more than `MAX_DEPTH` lists and objects deep
    /// (`Malformed`)
    pub fn parse(text: &str) -> Result<Self, Malformed> {
        let mut reader = Reader {
            bytes: text.as_bytes(),
            at: 0,
            depth: 0,
        };
        let value = reader.value()?;

        reader.blanks();
        if reader.at < reader.bytes.len() {
            return Err(reader.malformed());
        }

        Ok(value)
    }

    /// Its value at `key`, if it is an object that has one: the last of a key written twice, as `JSON.parse` keeps it
    #[must_use]
    pub fn get(&self, key: &str) -> Option<&Json> {
        match self {
            Json::Object(entries) => entries.iter().rev().find(|(k, _)| k == key).map(|(_, v)| v),
            _ => None,
        }
    }

    /// Sets its value at `key` (in its place, or added last); nothing if it is not an object
    pub fn set(&mut self, key: &str, value: Json) {
        let Json::Object(entries) = self else {
            return;
        };

        match entries.iter_mut().rev().find(|(k, _)| k == key) {
            Some((_, v)) => *v = value,
            None => entries.push((key.to_owned(), value)),
        }
    }

    /// Its text, if it is one
    #[must_use]
    pub fn as_str(&self) -> Option<&str> {
        match self {
            Json::String(s) => Some(s),
            _ => None,
        }
    }

    /// Its number, if it is one
    #[must_use]
    pub fn as_f64(&self) -> Option<f64> {
        match self {
            Json::Number(n) => Some(*n),
            _ => None,
        }
    }

    /// Its items, if it is a list
    #[must_use]
    pub fn as_array(&self) -> Option<&Vec<Json>> {
        match self {
            Json::Array(items) => Some(items),
            _ => None,
        }
    }

    /// Whether it is a list
    #[must_use]
    pub fn is_array(&self) -> bool {
        matches!(self, Json::Array(_))
    }

    /// Whether it is an object
    #[must_use]
    pub fn is_object(&self) -> bool {
        matches!(self, Json::Object(_))
    }
}

/// Written back as JSON text, its objects' keys in their order: a loaded style handed to the page
impl fmt::Display for Json {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Json::Null => f.write_str("null"),
            Json::Bool(b) => write!(f, "{b}"),
            Json::Number(n) => write!(f, "{n}"),
            Json::String(s) => write_string(f, s),
            Json::Array(items) => {
                f.write_str("[")?;
                for (i, item) in items.iter().enumerate() {
                    if i > 0 {
                        f.write_str(",")?;
                    }
                    write!(f, "{item}")?;
                }
                f.write_str("]")
            }
            Json::Object(entries) => {
                f.write_str("{")?;
                for (i, (key, value)) in entries.iter().enumerate() {
                    if i > 0 {
                        f.write_str(",")?;
                    }
                    write_string(f, key)?;
                    write!(f, ":{value}")?;
                }
                f.write_str("}")
            }
        }
    }
}

fn write_string(f: &mut fmt::Formatter<'_>, text: &str) -> fmt::Result {
    let mut quoted = String::with_capacity(text.len() + 2);

    push_string(&mut quoted, text);
    f.write_str(&quoted)
}

/// A text written between quotes, its quotes, backslashes and control characters escaped as `JSON.stringify` does (the
/// runs between them whole). Written here: `serde_json`'s writer weighs on the vector tiles module
pub(crate) fn push_string(out: &mut String, text: &str) {
    out.push('"');

    let mut run = 0;

    for (at, byte) in text.bytes().enumerate() {
        let escaped = match byte {
            b'"' => "\\\"",
            b'\\' => "\\\\",
            b'\n' => "\\n",
            b'\r' => "\\r",
            b'\t' => "\\t",
            0x08 => "\\b",
            0x0c => "\\f",
            byte if byte < 0x20 => &format!("\\u{byte:04x}"),
            _ => continue,
        };

        *out += &text[run..at];
        *out += escaped;
        run = at + 1;
    }
    *out += &text[run..];
    out.push('"');
}

/// Where the reading is in the text
struct Reader<'a> {
    bytes: &'a [u8],
    at: usize,
    /// How many lists and objects it is in
    depth: usize,
}

impl Reader<'_> {
    fn malformed(&self) -> Malformed {
        Malformed { at: self.at }
    }

    fn blanks(&mut self) {
        while self.bytes.get(self.at).is_some_and(u8::is_ascii_whitespace) {
            self.at += 1;
        }
    }

    /// Takes `word` if the text goes on with it
    fn word(&mut self, word: &[u8]) -> bool {
        let found = self.bytes[self.at..].starts_with(word);

        if found {
            self.at += word.len();
        }

        found
    }

    fn value(&mut self) -> Result<Json, Malformed> {
        self.blanks();

        match self.bytes.get(self.at) {
            Some(b'{') => self.nested(Self::object),
            Some(b'[') => self.nested(Self::array),
            Some(b'"') => self.string().map(Json::String),
            Some(b't') if self.word(b"true") => Ok(Json::Bool(true)),
            Some(b'f') if self.word(b"false") => Ok(Json::Bool(false)),
            Some(b'n') if self.word(b"null") => Ok(Json::Null),
            Some(b'-' | b'0'..=b'9') => self.number(),
            _ => Err(self.malformed()),
        }
    }

    /// Reads a list or an object, a level deeper
    fn nested(&mut self, read: fn(&mut Self) -> Result<Json, Malformed>) -> Result<Json, Malformed> {
        if self.depth == MAX_DEPTH {
            return Err(self.malformed());
        }

        self.depth += 1;

        let value = read(self);

        self.depth -= 1;

        value
    }

    /// Takes `byte` after blanks, or fails
    fn expect(&mut self, byte: u8) -> Result<(), Malformed> {
        self.blanks();
        if self.bytes.get(self.at) != Some(&byte) {
            return Err(self.malformed());
        }
        self.at += 1;

        Ok(())
    }

    /// Whether the list or object goes on (a comma taken) or ends (`end` taken)
    fn more(&mut self, end: u8) -> Result<bool, Malformed> {
        self.blanks();
        match self.bytes.get(self.at) {
            Some(b',') => {
                self.at += 1;

                Ok(true)
            }
            Some(&b) if b == end => {
                self.at += 1;

                Ok(false)
            }
            _ => Err(self.malformed()),
        }
    }

    fn array(&mut self) -> Result<Json, Malformed> {
        let mut items = Vec::new();

        self.at += 1;
        self.blanks();
        if self.bytes.get(self.at) == Some(&b']') {
            self.at += 1;

            return Ok(Json::Array(items));
        }
        loop {
            items.push(self.value()?);
            if !self.more(b']')? {
                return Ok(Json::Array(items));
            }
        }
    }

    fn object(&mut self) -> Result<Json, Malformed> {
        let mut entries = Vec::new();

        self.at += 1;
        self.blanks();
        if self.bytes.get(self.at) == Some(&b'}') {
            self.at += 1;

            return Ok(Json::Object(entries));
        }
        loop {
            self.blanks();
            if self.bytes.get(self.at) != Some(&b'"') {
                return Err(self.malformed());
            }

            let key = self.string()?;

            self.expect(b':')?;
            entries.push((key, self.value()?));
            if !self.more(b'}')? {
                return Ok(Json::Object(entries));
            }
        }
    }

    fn number(&mut self) -> Result<Json, Malformed> {
        let start = self.at;

        while self
            .bytes
            .get(self.at)
            .is_some_and(|b| b.is_ascii_digit() || matches!(b, b'-' | b'+' | b'.' | b'e' | b'E'))
        {
            self.at += 1;
        }

        // The bytes taken are ASCII
        let text = std::str::from_utf8(&self.bytes[start..self.at]).map_err(|_| self.malformed())?;

        text.parse().map(Json::Number).map_err(|_| Malformed { at: start })
    }

    /// The second half of a character past the first plane, if the text goes on with one (`\udc00` to `\udfff`): nothing
    /// is taken otherwise
    fn low_half(&mut self) -> Option<u32> {
        let start = self.at;
        let low = self
            .word(b"\\u")
            .then(|| self.hex4().ok())
            .flatten()
            .filter(|low| (0xdc00..0xe000).contains(low));

        if low.is_none() {
            self.at = start;
        }

        low
    }

    /// Four hexadecimal digits of a `\u` escape
    fn hex4(&mut self) -> Result<u32, Malformed> {
        let digits = self.bytes.get(self.at..self.at + 4).ok_or_else(|| self.malformed())?;
        let value = digits
            .iter()
            .try_fold(0u32, |v, &d| char::from(d).to_digit(16).map(|d| v * 16 + d));

        self.at += 4;
        value.ok_or_else(|| self.malformed())
    }

    fn string(&mut self) -> Result<String, Malformed> {
        let mut out = Vec::new();

        self.at += 1;
        loop {
            // The bytes up to the next quote or backslash taken whole
            let run = self.bytes[self.at..]
                .iter()
                .position(|&b| b == b'"' || b == b'\\')
                .ok_or_else(|| self.malformed())?;

            out.extend_from_slice(&self.bytes[self.at..self.at + run]);
            self.at += run;

            let quote = self.bytes[self.at] == b'"';

            self.at += 1;
            if quote {
                return String::from_utf8(out).map_err(|_| self.malformed());
            }

            // A backslash: the character it escapes
            let &e = self.bytes.get(self.at).ok_or_else(|| self.malformed())?;

            self.at += 1;

            let c = match e {
                b'"' => '"',
                b'\\' => '\\',
                b'/' => '/',
                b'b' => '\u{8}',
                b'f' => '\u{c}',
                b'n' => '\n',
                b'r' => '\r',
                b't' => '\t',
                b'u' => {
                    let high = self.hex4()?;
                    // A character past the first plane: its two halves (a lone half replaced)
                    let low = if (0xd800..0xdc00).contains(&high) {
                        self.low_half()
                    } else {
                        None
                    };
                    let code = low.map_or(high, |low| 0x10000 + ((high - 0xd800) << 10) + (low - 0xdc00));

                    char::from_u32(code).unwrap_or(char::REPLACEMENT_CHARACTER)
                }
                _ => return Err(self.malformed()),
            };

            out.extend_from_slice(c.encode_utf8(&mut [0; 4]).as_bytes());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_value_written_back_reads_the_same() {
        let text = r#"{"id":"a\"b\\c\n","n":[1,0.5,-3e-7,null,true],"o":{"z":1,"a":"\u0001é"}}"#;
        let value = Json::parse(text).expect("JSON");

        assert_eq!(Json::parse(&value.to_string()), Ok(value));
    }

    #[test]
    fn a_style_s_json_is_read() {
        let json = Json::parse(r#" { "a": [1, -2.5e1, true, null], "b": "x\"é🌊", "c": {} } "#).expect("JSON");

        assert_eq!(
            json.get("a"),
            Some(&Json::Array(vec![
                Json::Number(1.0),
                Json::Number(-25.0),
                Json::Bool(true),
                Json::Null
            ]))
        );
        assert_eq!(json.get("b").and_then(Json::as_str), Some("x\"é🌊"));
        assert!(json.get("c").is_some_and(Json::is_object));
        assert_eq!(json.get("d"), None);
    }

    #[test]
    fn a_key_written_twice_has_its_last_value() {
        let mut json = Json::parse(r#"{"a": 1, "a": 2}"#).expect("JSON");

        assert_eq!(json.get("a"), Some(&Json::Number(2.0)));
        json.set("a", Json::Number(3.0));
        assert_eq!(json.get("a"), Some(&Json::Number(3.0)));
    }

    #[test]
    fn half_a_character_is_replaced_and_what_follows_it_kept() {
        for (text, read) in [
            (r#""\ud83c\udf0a""#, "🌊"),
            (r#""\ud800""#, "\u{fffd}"),
            (r#""\ud800\u0041""#, "\u{fffd}A"),
            (r#""\ud800\ud83c\udf0a""#, "\u{fffd}🌊"),
            (r#""\udf0a""#, "\u{fffd}"),
        ] {
            assert_eq!(Json::parse(text), Ok(Json::String(read.to_owned())), "{text}");
        }
        assert!(Json::parse(r#""\ud800\u00""#).is_err());
    }

    #[test]
    fn values_too_deep_are_refused() {
        let nested = |depth: usize| format!("{}{}", "[".repeat(depth), "]".repeat(depth));

        assert!(Json::parse(&nested(MAX_DEPTH)).is_ok());
        assert_eq!(Json::parse(&nested(MAX_DEPTH + 1)), Err(Malformed { at: MAX_DEPTH }));
        // Far deeper than the stack would take, never closed
        assert!(Json::parse(&"[".repeat(1_000_000)).is_err());
        assert!(Json::parse(&r#"{"a":"#.repeat(1_000_000)).is_err());
        // Side by side, not one in another
        assert!(Json::parse(&format!("[{}0]", "[1],".repeat(1_000))).is_ok());
    }

    #[test]
    fn what_is_not_json_says_where() {
        assert_eq!(Json::parse("[1, 2"), Err(Malformed { at: 5 }));
        assert_eq!(Json::parse("{\"a\" 1}"), Err(Malformed { at: 5 }));
        assert_eq!(Json::parse("[1] x"), Err(Malformed { at: 4 }));
        assert!(Json::parse("tru").is_err());
    }
}
