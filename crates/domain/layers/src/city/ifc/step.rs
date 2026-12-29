//! The STEP physical file (ISO 10303-21) an IFC file is written in: its header's schema, and the instances of its
//! `DATA` section by their number, each read only when asked (`File::entity`), so that the thousands of points and
//! faces the geometry is made of are only split into lines, never read.

use std::collections::HashMap;
use std::ops::Range;

/// Lists and typed values nested one inside the other at most, `Null` past it: a list of lists of points is 3 deep, a
/// file of nothing but parentheses would overflow the stack
const MAX_NESTING: usize = 64;

/// An attribute's value
#[derive(Clone, Debug, PartialEq)]
pub enum Value {
    /// Not given (`$`), or derived from another attribute (`*`)
    Null,
    /// A reference to another instance (`#12`)
    Ref(u32),
    /// A real or an integer
    Number(f64),
    /// A string, its escapes decoded
    Text(String),
    /// An enumeration's value, without its dots (`.ELEMENT.`); `.T.` and `.F.` are read as `Bool`
    Enum(String),
    /// A boolean (`.T.`, `.F.`)
    Bool(bool),
    /// A list, a set
    List(Vec<Value>),
    /// A value of a defined type (`IFCLABEL('Wall')`), its type's name in capitals
    Typed(String, Box<Value>),
}

impl Value {
    /// The value itself, a defined type's taken out of it
    #[must_use]
    pub fn inner(&self) -> &Self {
        match self {
            Self::Typed(_, value) => value.inner(),
            other => other,
        }
    }

    /// Its text, if it is one
    #[must_use]
    pub fn text(&self) -> Option<&str> {
        match self.inner() {
            Self::Text(text) => Some(text),
            _ => None,
        }
    }

    /// Its number, if it is one
    #[must_use]
    pub fn number(&self) -> Option<f64> {
        match self.inner() {
            Self::Number(number) => Some(*number),
            _ => None,
        }
    }

    /// The instance it refers to, if it is a reference
    #[must_use]
    pub const fn reference(&self) -> Option<u32> {
        match self {
            Self::Ref(id) => Some(*id),
            _ => None,
        }
    }

    /// Its items if it is a list; none for anything else
    #[must_use]
    pub fn items(&self) -> &[Self] {
        match self {
            Self::List(items) => items,
            _ => &[],
        }
    }
}

/// An instance: its class in capitals (`IFCWALL`) and its attributes in their order
#[derive(Clone, Debug, PartialEq)]
pub struct Entity {
    /// Its class, in capitals
    pub class: String,
    /// Its attributes, in their order
    pub attributes: Vec<Value>,
}

impl Entity {
    /// Attribute `index`, `Null` past the last one
    #[must_use]
    pub fn get(&self, index: usize) -> &Value {
        self.attributes.get(index).unwrap_or(&Value::Null)
    }
}

/// A STEP file split into its instances, read when asked
pub struct File {
    /// The schema its header names (`IFC2X3`, `IFC4`, `IFC4X3_ADD2`), in capitals; empty if none
    pub schema: String,
    /// Its text
    text: String,
    /// Each instance's number, and where its class and its attributes still written are in `text`, in the file's
    /// order
    lines: Vec<(u32, Range<usize>, Range<usize>)>,
    /// Each instance's place in `lines`
    places: HashMap<u32, usize>,
}

impl File {
    /// The file `text` split into its instances
    ///
    /// # Errors
    ///
    /// Not a STEP file (no `ISO-10303-21;` at its start)
    pub fn read(text: String) -> Result<Self, String> {
        if !text.trim_start().starts_with("ISO-10303-21") {
            return Err("not an IFC file (a STEP file starts with ISO-10303-21)".to_owned());
        }

        let mut schema = String::new();
        let mut lines = Vec::new();
        // Where a piece of `text` starts in it
        let offset = |piece: &str| piece.as_ptr().addr() - text.as_ptr().addr();

        for statement in statements(&text) {
            if let Some(rest) = statement.strip_prefix("FILE_SCHEMA") {
                schema = arguments(rest)
                    .first()
                    .and_then(|names| names.items().first().and_then(Value::text).map(str::to_uppercase))
                    .unwrap_or_default();
            }

            let Some((number, written)) = statement.strip_prefix('#').and_then(|s| s.split_once('=')) else {
                continue;
            };
            let Ok(number) = number.trim().parse() else {
                continue;
            };
            let written = written.trim_start();
            // A complex instance (`(IFCA() IFCB())`) has no single class: left out
            let Some(open) = written.find('(').filter(|&open| open > 0) else {
                continue;
            };

            let start = offset(written);
            let class = start..start + written[..open].trim_end().len();
            let attributes = start + open..start + written.len();

            lines.push((number, class, attributes));
        }

        let places = lines
            .iter()
            .enumerate()
            .map(|(place, &(number, ..))| (number, place))
            .collect();

        Ok(Self {
            schema,
            text,
            lines,
            places,
        })
    }

    /// The numbers of the instances of `class` (in capitals), in the file's order
    pub fn ids(&self, class: &str) -> impl Iterator<Item = u32> {
        self.lines
            .iter()
            .filter(move |(_, written, _)| self.text[written.clone()] == *class)
            .map(|&(number, ..)| number)
    }

    /// Instance `number`, read; None if the file has none
    #[must_use]
    pub fn entity(&self, number: u32) -> Option<Entity> {
        let (_, class, attributes) = self.lines.get(*self.places.get(&number)?)?;

        Some(Entity {
            class: self.text[class.clone()].to_owned(),
            attributes: arguments(&self.text[attributes.clone()]),
        })
    }

    /// The instance a value refers to, read
    #[must_use]
    pub fn follow(&self, value: &Value) -> Option<Entity> {
        self.entity(value.reference()?)
    }
}

/// The statements of a STEP file, each without its `;`, the strings in them kept whole and comments left out
fn statements(text: &str) -> impl Iterator<Item = &str> {
    let bytes = text.as_bytes();
    let mut start = 0;
    let mut at = 0;

    std::iter::from_fn(move || {
        let mut in_string = false;

        while at < bytes.len() {
            match bytes[at] {
                b'\'' => in_string = !in_string,
                b'/' if !in_string && bytes.get(at + 1) == Some(&b'*') => {
                    let end = text[at..].find("*/").map_or(bytes.len(), |end| at + end + 2);

                    // A comment at a statement's start is left out of it
                    if text[start..at].trim().is_empty() {
                        start = end;
                    }
                    at = end;

                    continue;
                }
                b';' if !in_string => {
                    let statement = text[start..at].trim();

                    at += 1;
                    start = at;

                    return Some(statement);
                }
                _ => {}
            }
            at += 1;
        }

        None
    })
}

/// The values of an attribute list as written (`('a',#2,$,(1.,2.))`)
fn arguments(written: &str) -> Vec<Value> {
    let mut reader = Reader {
        bytes: written.as_bytes(),
        at: 0,
        depth: 0,
    };

    match reader.value() {
        Value::List(values) => values,
        _ => Vec::new(),
    }
}

/// A cursor over written values
struct Reader<'a> {
    bytes: &'a [u8],
    at: usize,
    /// Values being read, one inside the other (`MAX_NESTING`)
    depth: usize,
}

impl Reader<'_> {
    /// Past the spaces from here, and the comments (`/* … */`) among them
    fn skip_spaces(&mut self) {
        loop {
            while self.bytes.get(self.at).is_some_and(u8::is_ascii_whitespace) {
                self.at += 1;
            }

            let rest = self.bytes.get(self.at..).unwrap_or_default();

            if !rest.starts_with(b"/*") {
                return;
            }
            self.at = rest[2..]
                .windows(2)
                .position(|two| two == b"*/")
                .map_or(self.bytes.len(), |end| self.at + end + 4);
        }
    }

    /// The bytes from here while `keep` takes them
    fn take_while(&mut self, keep: impl Fn(u8) -> bool) -> &str {
        let start = self.at;

        while self.bytes.get(self.at).is_some_and(|&b| keep(b)) {
            self.at += 1;
        }

        std::str::from_utf8(&self.bytes[start..self.at]).unwrap_or_default()
    }

    /// The value from here; `Null` for anything not understood, and for the rest of what is nested past `MAX_NESTING`
    fn value(&mut self) -> Value {
        if self.depth == MAX_NESTING {
            self.at = self.bytes.len();

            return Value::Null;
        }

        self.depth += 1;

        let value = self.value_here();

        self.depth -= 1;

        value
    }

    /// `value`, its nesting counted
    fn value_here(&mut self) -> Value {
        self.skip_spaces();

        let Some(&first) = self.bytes.get(self.at) else {
            return Value::Null;
        };

        match first {
            b'(' => {
                self.at += 1;

                let mut items = Vec::new();

                loop {
                    self.skip_spaces();
                    match self.bytes.get(self.at) {
                        None => break,
                        Some(b')') => {
                            self.at += 1;
                            break;
                        }
                        Some(b',') => self.at += 1,
                        Some(_) => items.push(self.value()),
                    }
                }

                Value::List(items)
            }
            b'#' => {
                self.at += 1;
                self.take_while(|b| b.is_ascii_digit())
                    .parse()
                    .map_or(Value::Null, Value::Ref)
            }
            b'\'' => {
                self.at += 1;

                let start = self.at;

                loop {
                    match self.bytes.get(self.at) {
                        None => break,
                        Some(b'\'') if self.bytes.get(self.at + 1) != Some(&b'\'') => break,
                        // A quote doubled is one quote of the text
                        Some(b'\'') => self.at += 2,
                        Some(_) => self.at += 1,
                    }
                }

                let written = std::str::from_utf8(&self.bytes[start..self.at]).unwrap_or_default();

                self.at += 1;
                Value::Text(decode(written))
            }
            b'.' => {
                self.at += 1;

                let name = self.take_while(|b| b != b'.').to_owned();

                self.at += 1;
                match name.as_str() {
                    "T" => Value::Bool(true),
                    "F" => Value::Bool(false),
                    _ => Value::Enum(name),
                }
            }
            b'-' | b'+' | b'0'..=b'9' => self
                .take_while(|b| b.is_ascii_digit() || matches!(b, b'-' | b'+' | b'.' | b'E' | b'e'))
                .parse()
                .map_or(Value::Null, Value::Number),
            b'A'..=b'Z' | b'a'..=b'z' => {
                let name = self
                    .take_while(|b| b.is_ascii_alphanumeric() || b == b'_')
                    .to_uppercase();

                self.skip_spaces();
                match self.value() {
                    Value::List(mut values) if values.len() == 1 => Value::Typed(name, Box::new(values.remove(0))),
                    other => Value::Typed(name, Box::new(other)),
                }
            }
            _ => {
                self.at += 1;
                Value::Null
            }
        }
    }
}

/// A STEP string's text: `''` a quote, `\\` a backslash, `\X2\…\X0\` UTF-16 in hexadecimal, `\X4\…\X0\` UTF-32,
/// `\X\hh` a Latin-1 byte, `\S\c` the character 128 above `c`; the code page directives (`\P…\`) left out
fn decode(written: &str) -> String {
    if !written.contains(['\\', '\'']) {
        return written.to_owned();
    }

    let mut text = String::with_capacity(written.len());
    let mut rest = written;

    while let Some(c) = rest.chars().next() {
        if c == '\'' && rest.starts_with("''") {
            text.push('\'');
            rest = &rest[2..];
        } else if rest.starts_with("\\\\") {
            text.push('\\');
            rest = &rest[2..];
        } else if let Some(after) = rest.strip_prefix("\\X2\\").or_else(|| rest.strip_prefix("\\X4\\")) {
            let digits = if rest.starts_with("\\X2\\") { 4 } else { 8 };
            let end = after.find("\\X0\\").unwrap_or(after.len());
            let units: Vec<u32> = after.as_bytes()[..end]
                .chunks(digits)
                .filter_map(|chunk| u32::from_str_radix(std::str::from_utf8(chunk).ok()?, 16).ok())
                .collect();

            if digits == 4 {
                let units: Vec<u16> = units.iter().filter_map(|&u| u16::try_from(u).ok()).collect();

                text.extend(char::decode_utf16(units).map(|c| c.unwrap_or(char::REPLACEMENT_CHARACTER)));
            } else {
                text.extend(units.into_iter().filter_map(char::from_u32));
            }
            rest = after.get(end + 4..).unwrap_or_default();
        } else if let Some(after) = rest.strip_prefix("\\X\\") {
            text.extend(
                after
                    .get(..2)
                    .and_then(|hex| u8::from_str_radix(hex, 16).ok())
                    .map(char::from),
            );
            rest = after.get(2..).unwrap_or_default();
        } else if let Some(after) = rest.strip_prefix("\\S\\") {
            let c = after.chars().next().unwrap_or_default();

            text.extend(u8::try_from(u32::from(c) + 128).ok().map(char::from));
            rest = &after[c.len_utf8().min(after.len())..];
        } else if let Some(after) = rest.strip_prefix("\\P").and_then(|after| after.get(2..)) {
            rest = after;
        } else {
            text.push(c);
            rest = &rest[c.len_utf8()..];
        }
    }

    text
}

#[cfg(test)]
mod tests {
    use super::*;

    const FILE: &str = "ISO-10303-21;\nHEADER;\nFILE_SCHEMA(('IFC4'));\nENDSEC;\nDATA;\n\
        #1= IFCPROJECT('0x',$,'A; ''quoted'' name',$,$,$,$,(#2),#3);\n\
        /* a comment */ #2=IFCWALL('1y',#9,'Wand \\X2\\00FC\\X0\\ber',$,*,(1.5,-2.E-1,3),.T.,.NOTDEFINED.,IFCLABEL('x'));\n\
        #3=(IFCA() IFCB());\nENDSEC;\nEND-ISO-10303-21;\n";

    #[test]
    fn a_file_gives_its_schema_and_its_instances_read_when_asked() {
        let file = File::read(FILE.to_owned()).unwrap();
        let wall = file.entity(2).unwrap();

        assert_eq!(file.schema, "IFC4");
        assert_eq!(file.ids("IFCWALL").collect::<Vec<_>>(), [2]);
        assert_eq!(file.entity(1).unwrap().get(2).text(), Some("A; 'quoted' name"));
        assert_eq!(wall.get(2).text(), Some("Wand über"));
        assert_eq!(wall.get(1).reference(), Some(9));
        assert_eq!(wall.get(4), &Value::Null);
        assert_eq!(
            wall.get(5).items().iter().filter_map(Value::number).collect::<Vec<_>>(),
            [1.5, -0.2, 3.0]
        );
        assert_eq!(wall.get(6), &Value::Bool(true));
        assert_eq!(wall.get(7), &Value::Enum("NOTDEFINED".to_owned()));
        assert_eq!(wall.get(8).text(), Some("x"));
        assert!(file.entity(3).is_none(), "a complex instance is left out");
        assert!(File::read("<xml/>".to_owned()).is_err());
    }

    #[test]
    fn a_comment_among_the_attributes_is_left_out() {
        let file = "ISO-10303-21;\nDATA;\n#1=IFCWALL('a',/* the owner, (none) */$,'Wall'/**/,#4);\nENDSEC;\n";
        let wall = File::read(file.to_owned()).unwrap().entity(1).unwrap();

        assert_eq!(wall.attributes.len(), 4);
        assert_eq!(wall.get(2).text(), Some("Wall"));
        assert_eq!(wall.get(3).reference(), Some(4));
    }

    #[test]
    fn values_nested_without_end_do_not_overflow_the_stack() {
        let list = |depth: usize| format!("({}{})", "(".repeat(depth), ")".repeat(depth));

        assert_eq!(arguments(&list(2)), [Value::List(vec![Value::List(Vec::new())])]);
        assert_eq!(arguments(&list(1_000_000)).len(), 1);
        assert_eq!(arguments(&format!("({}", "IFCLABEL(".repeat(1_000_000))).len(), 1);
    }

    #[test]
    fn strings_decode_their_escapes() {
        assert_eq!(decode("Gel\\X\\E4nde"), "Gelände");
        assert_eq!(decode("\\S\\d"), "ä");
        assert_eq!(decode("a\\\\b"), "a\\b");
        assert_eq!(decode("\\X4\\0001F600\\X0\\!"), "😀!");
        assert_eq!(decode("\\PA\\plain"), "plain");
    }
}
