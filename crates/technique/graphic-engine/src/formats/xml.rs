//! What the XML readers share (COLLADA's tree here, a WMTS's capabilities in `isard-services`): the text an event of
//! quick-xml's reader adds to the element open, its references resolved.

use quick_xml::events::Event;
use std::borrow::Cow;

/// The text `event` adds to the element open: a text or a CDATA section as it is, a character reference (`&#233;`)
/// or a predefined entity (`&amp;`) resolved; none for another event or an entity not known
///
/// # Errors
///
/// A character reference that is not a number
pub fn text<'a>(event: &'a Event) -> Result<Option<Cow<'a, str>>, String> {
    match event {
        Event::Text(t) => Ok(Some(Cow::Borrowed(t))),
        Event::CData(t) => Ok(Some(Cow::Borrowed(t))),
        Event::GeneralRef(r) => {
            if let Some(c) = r.resolve_char_ref().map_err(|e| e.to_string())? {
                return Ok(Some(Cow::Owned(c.to_string())));
            }

            Ok(quick_xml::escape::resolve_predefined_entity(r).map(Cow::Borrowed))
        }
        _ => Ok(None),
    }
}

#[cfg(test)]
mod tests {
    use super::text;
    use quick_xml::Reader;
    use quick_xml::events::Event;

    #[test]
    fn texts_cdata_and_references_give_their_text() {
        let mut reader = Reader::from_reader(&b"<a>x &amp; &#233;<![CDATA[<y>]]>&unknown;</a>"[..]);
        let mut read = String::new();

        loop {
            let event = reader.read_event().unwrap();

            if matches!(event, Event::Eof) {
                break;
            }
            if let Some(t) = text(&event).unwrap() {
                read.push_str(&t);
            }
        }

        assert_eq!(read, "x & é<y>");
    }
}
