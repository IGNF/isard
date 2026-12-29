//! The XML tree KML and GPX are read from: each element's local name (its namespace prefix left out, `gx:Track` is
//! `Track`), its attributes and the text directly inside it (CDATA included, references resolved), built with
//! quick-xml. A document's elements are few (a placemark, a track point), so a tree costs little against its text.

use super::MAX_DEPTH;
use quick_xml::Reader;
use quick_xml::events::{BytesStart, Event};

/// An element of the tree
#[derive(Debug, Default)]
pub struct Element {
    /// Its local name
    pub name: String,
    /// Its attributes, by local name
    pub attributes: Vec<(String, String)>,
    /// The text directly inside it
    pub text: String,
    /// The elements inside it, in order
    pub children: Vec<Element>,
}

impl Element {
    /// The value of an attribute
    pub fn attribute(&self, name: &str) -> Option<&str> {
        self.attributes.iter().find(|(n, _)| n == name).map(|(_, v)| v.as_str())
    }

    /// Its first child of a name
    pub fn child(&self, name: &str) -> Option<&Element> {
        self.children.iter().find(|c| c.name == name)
    }

    /// Its children of a name
    pub fn children<'a>(&'a self, name: &'a str) -> impl Iterator<Item = &'a Element> {
        self.children.iter().filter(move |c| c.name == name)
    }

    /// The trimmed text of its first child of a name
    pub fn child_text(&self, name: &str) -> Option<&str> {
        self.child(name).map(|c| c.text.trim())
    }

    /// Its elements of a name at any depth, in document order
    pub fn descendants<'a>(&'a self, name: &str, out: &mut Vec<&'a Element>) {
        for child in &self.children {
            if child.name == name {
                out.push(child);
            }
            child.descendants(name, out);
        }
    }
}

/// A name without its namespace prefix
fn local(name: &[u8]) -> String {
    let local = name.rsplit(|&b| b == b':').next().unwrap_or(name);

    String::from_utf8_lossy(local).into_owned()
}

/// An element as it opens: its name and attributes
fn open(start: &BytesStart) -> Element {
    let attributes = start
        .attributes()
        .flatten()
        .map(|a| {
            let value = a.normalized_value(quick_xml::XmlVersion::Implicit1_0).map_or_else(
                |_| String::from_utf8_lossy(&a.value).into_owned(),
                std::borrow::Cow::into_owned,
            );

            (local(a.key.as_ref()), value)
        })
        .collect();

    Element {
        name: local(start.name().as_ref()),
        attributes,
        ..Element::default()
    }
}

/// The document's tree, its root an element named `#document` holding the document's element
///
/// # Errors
/// When the text is not well-formed XML (an element closed that was not open, a text not UTF-8), or nests its elements
/// past `MAX_DEPTH`
pub fn parse(text: &[u8]) -> Result<Element, String> {
    let mut reader = Reader::from_reader(text);
    let mut open_elements = vec![Element {
        name: "#document".to_owned(),
        ..Element::default()
    }];

    loop {
        let event = reader.read_event().map_err(|e| e.to_string())?;
        let top = open_elements.len() - 1;

        match &event {
            Event::Eof => break,
            Event::Start(_) if open_elements.len() > MAX_DEPTH => {
                return Err(format!("XML elements nested more than {MAX_DEPTH} deep"));
            }
            Event::Start(start) => open_elements.push(open(start)),
            Event::Empty(start) => open_elements[top].children.push(open(start)),
            Event::End(_) if top > 0 => {
                let element = open_elements.pop().unwrap_or_default();

                open_elements[top - 1].children.push(element);
            }
            Event::Text(t) => open_elements[top].text += &t.decode().map_err(|e| e.to_string())?,
            Event::CData(t) => open_elements[top].text += &t.decode().map_err(|e| e.to_string())?,
            Event::GeneralRef(r) => {
                if let Some(c) = r.resolve_char_ref().map_err(|e| e.to_string())? {
                    open_elements[top].text.push(c);
                } else if let Some(entity) =
                    quick_xml::escape::resolve_predefined_entity(&r.decode().map_err(|e| e.to_string())?)
                {
                    open_elements[top].text += entity;
                }
            }
            _ => {}
        }
    }
    // Elements left open at the end: closed there
    while open_elements.len() > 1 {
        let element = open_elements.pop().unwrap_or_default();
        let top = open_elements.len() - 1;

        open_elements[top].children.push(element);
    }

    Ok(open_elements.pop().unwrap_or_default())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_without_prefix_text_and_references() {
        let root =
            parse(b"<kml><gx:Track a='1 &amp; 2'>x &amp; &#233;<![CDATA[<y>]]><when/></gx:Track></kml>").unwrap();
        let track = root.child("kml").and_then(|k| k.child("Track")).unwrap();

        assert_eq!(track.attribute("a"), Some("1 & 2"));
        assert_eq!(track.text, "x & é<y>");
        assert_eq!(track.children("when").count(), 1);
    }

    #[test]
    fn elements_nested_past_the_limit_are_an_error_not_a_stack_overflow() {
        assert!(parse("<a>".repeat(MAX_DEPTH).as_bytes()).is_ok());
        assert!(parse("<a>".repeat(1_000_000).as_bytes()).is_err());
    }
}
