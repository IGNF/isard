//! An XML document read into a tree of elements, for COLLADA, whose parts point at each other by id (`#id`): each
//! element's name without its namespace prefix, its attributes, its children and its own text. An end tag that does
//! not match is taken as the end of the element open, as browsers read HTML.

use quick_xml::Reader;
use quick_xml::events::{BytesStart, Event};

/// An element of the tree: its name, its attributes, its children (their places in `Tree::elements`) and its text
#[derive(Default)]
pub struct Element {
    pub name: String,
    attributes: Vec<(String, String)>,
    pub children: Vec<usize>,
    pub text: String,
}

/// The elements of a document, the first its root element
pub struct Tree {
    pub elements: Vec<Element>,
}

impl Tree {
    /// The tree of an XML document
    ///
    /// # Errors
    ///
    /// Not XML (a tag not closed, a text not UTF-8), or no element in it
    pub fn parse(document: &[u8]) -> Result<Self, String> {
        let mut reader = Reader::from_reader(document);

        reader.config_mut().check_end_names = false;

        let mut elements: Vec<Element> = Vec::new();
        // The elements open, innermost last
        let mut open: Vec<usize> = Vec::new();

        loop {
            match reader.read_event().map_err(|e| e.to_string())? {
                Event::Start(e) => {
                    let at = add(&mut elements, &open, &e)?;

                    open.push(at);
                }
                Event::Empty(e) => {
                    add(&mut elements, &open, &e)?;
                }
                Event::End(_) => {
                    open.pop();
                }
                Event::Text(t) => {
                    if let Some(&at) = open.last() {
                        elements[at].text.push_str(&t.decode().map_err(|e| e.to_string())?);
                    }
                }
                Event::CData(t) => {
                    if let Some(&at) = open.last() {
                        elements[at].text.push_str(&t.decode().map_err(|e| e.to_string())?);
                    }
                }
                Event::GeneralRef(r) => {
                    let Some(&at) = open.last() else { continue };
                    let name = r.decode().map_err(|e| e.to_string())?;

                    if let Some(c) = r.resolve_char_ref().map_err(|e| e.to_string())? {
                        elements[at].text.push(c);
                    } else if let Some(entity) = quick_xml::escape::resolve_predefined_entity(&name) {
                        elements[at].text.push_str(entity);
                    }
                }
                Event::Eof => break,
                _ => {}
            }
        }

        if elements.is_empty() {
            return Err("no element in the document".to_owned());
        }

        Ok(Self { elements })
    }

    /// The first child of `element` named `name`
    pub fn child(&self, element: usize, name: &str) -> Option<usize> {
        self.children(element, name).next()
    }

    /// The children of `element` named `name`
    pub fn children(&self, element: usize, name: &str) -> impl Iterator<Item = usize> {
        self.elements[element]
            .children
            .iter()
            .copied()
            .filter(move |&c| self.elements[c].name == name)
    }

    /// The trimmed text of the first child of `element` named `name`; None without one
    pub fn child_text(&self, element: usize, name: &str) -> Option<&str> {
        self.child(element, name).map(|c| self.elements[c].text.trim())
    }

    /// An attribute of `element`
    pub fn attribute(&self, element: usize, name: &str) -> Option<&str> {
        self.elements[element]
            .attributes
            .iter()
            .find(|(key, _)| key == name)
            .map(|(_, value)| value.as_str())
    }
}

/// Adds the element a start tag opens under the innermost element open, and gives its place
fn add(elements: &mut Vec<Element>, open: &[usize], tag: &BytesStart) -> Result<usize, String> {
    let name = String::from_utf8_lossy(tag.local_name().as_ref()).into_owned();
    let mut attributes = Vec::new();

    for attribute in tag.attributes().with_checks(false) {
        let attribute = attribute.map_err(|e| e.to_string())?;
        let value = attribute
            .normalized_value(quick_xml::XmlVersion::default())
            .map_err(|e| e.to_string())?
            .into_owned();

        attributes.push((
            String::from_utf8_lossy(attribute.key.local_name().as_ref()).into_owned(),
            value,
        ));
    }

    let at = elements.len();

    elements.push(Element {
        name,
        attributes,
        ..Element::default()
    });
    if let Some(&parent) = open.last() {
        elements[parent].children.push(at);
    }

    Ok(at)
}
