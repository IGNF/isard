//! URLs: a reference resolved against the URL of the document holding it (a tileset's content, a Virtual Point
//! Cloud's files, an OGC API's links), every format's and service's alike; a value written into a URL's query as the
//! browser writes it (`component`, `form_value`), so that the requests are the SDK's byte for byte

/// `uri` resolved against `base`, the URL of the document holding it: as it is when absolute (a scheme, or `data:`),
/// against `base`'s scheme when it starts with `//`, its origin when it starts with `/`, else against its directory; `base`'s query left out
#[must_use]
pub fn resolve(base: &str, uri: &str) -> String {
    if !uri.starts_with('/') && (uri.contains("://") || uri.starts_with("data:")) {
        return uri.to_owned();
    }

    if uri.starts_with("//") {
        let scheme = base.split_once("//").map_or("", |(scheme, _)| scheme);

        return format!("{scheme}{uri}");
    }

    if uri.starts_with('/') {
        return format!("{}{uri}", origin(base));
    }

    let path = without_query(base);
    let dir = &path[..path.rfind('/').map_or(0, |i| i + 1)];

    format!("{dir}{}", uri.replace('\\', "/"))
}

/// The scheme and the server of `url` (`https://host:8080`), empty when it names none
#[must_use]
pub fn origin(url: &str) -> &str {
    let path = without_query(url);
    let end = path
        .find("://")
        .map_or(0, |i| path[i + 3..].find('/').map_or(path.len(), |j| i + 3 + j));

    &path[..end]
}

/// `url` without its query nor its fragment
fn without_query(url: &str) -> &str {
    url.split_once(['?', '#']).map_or(url, |(path, _)| path)
}

/// `resolve`, `base`'s query kept on a reference without its own: a signed document's (a tileset's key) signs what it
/// holds
#[must_use]
pub fn resolve_signed(base: &str, uri: &str) -> String {
    let resolved = resolve(base, uri);

    match base.split_once('?') {
        Some((_, query)) if !uri.contains("://") && !uri.starts_with("data:") && !uri.contains('?') => {
            format!("{resolved}?{query}")
        }
        _ => resolved,
    }
}

/// `text` as a value of a URL's query, encoded as JavaScript's `encodeURIComponent` encodes it: everything but letters,
/// digits and `-_.!~*'()` as `%XX` of its UTF-8 bytes
#[must_use]
pub fn component(text: &str) -> String {
    escaped(text, b"-_.!~*'()", false)
}

/// `text` as a value of a URL's query, encoded as the browser's `URLSearchParams` encodes it: everything but letters,
/// digits and `*-._` as `%XX` of its UTF-8 bytes, a space as `+`
#[must_use]
pub fn form_value(text: &str) -> String {
    escaped(text, b"*-._", true)
}

/// Each byte of `text` kept when a letter, a digit or one of `kept`, else written `%XX` (a space `+` if `space_plus`)
fn escaped(text: &str, kept: &[u8], space_plus: bool) -> String {
    use std::fmt::Write;

    text.bytes().fold(String::with_capacity(text.len()), |mut out, b| {
        if b.is_ascii_alphanumeric() || kept.contains(&b) {
            out.push(char::from(b));
        } else if b == b' ' && space_plus {
            out.push('+');
        } else {
            let _ = write!(out, "%{b:02X}");
        }

        out
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_component_is_encoded_as_encode_uri_component() {
        assert_eq!(component("rue de rivoli"), "rue%20de%20rivoli");
        assert_eq!(component("cathédrale"), "cath%C3%A9drale");
        assert_eq!(component("a-b_c.d!e~f*g'h(i)"), "a-b_c.d!e~f*g'h(i)");
        assert_eq!(component("a&b=c/d?e#f+g"), "a%26b%3Dc%2Fd%3Fe%23f%2Bg");
    }

    #[test]
    fn a_form_value_is_encoded_as_url_search_params() {
        assert_eq!(form_value("a b"), "a+b");
        assert_eq!(
            form_value("48.84,2.41,urn:ogc:def:crs:EPSG::4326"),
            "48.84%2C2.41%2Curn%3Aogc%3Adef%3Acrs%3AEPSG%3A%3A4326"
        );
        assert_eq!(form_value("a*b-c.d_e~f'g!"), "a*b-c.d_e%7Ef%27g%21");
    }

    #[test]
    fn against_the_origin_the_directory_or_as_it_is() {
        assert_eq!(resolve("https://h.org/a/b/t.json", "/x.b3dm"), "https://h.org/x.b3dm");
        assert_eq!(
            resolve("https://h.org/a/b/t.json", "c/x.b3dm"),
            "https://h.org/a/b/c/x.b3dm"
        );
        assert_eq!(
            resolve("https://h.org/a/t.json", "https://o.org/x.glb"),
            "https://o.org/x.glb"
        );
        assert_eq!(
            resolve("https://h.org/a/t.vpc?k=1", "x.copc.laz"),
            "https://h.org/a/x.copc.laz"
        );
        assert_eq!(resolve("https://h.org/a/t", "//o.org/x"), "https://o.org/x");
        assert_eq!(
            resolve("https://h.org/a/t", "/login?next=https://o.org"),
            "https://h.org/login?next=https://o.org"
        );
    }

    #[test]
    fn a_signed_documents_query_kept() {
        assert_eq!(
            resolve_signed("https://h.org/a/t.json?key=1", "x.b3dm"),
            "https://h.org/a/x.b3dm?key=1"
        );
        assert_eq!(
            resolve_signed("https://h.org/a/t.json?key=1", "x.b3dm?v=2"),
            "https://h.org/a/x.b3dm?v=2"
        );
        assert_eq!(
            resolve_signed("https://h.org/a/t.json?key=1", "https://o.org/x.glb"),
            "https://o.org/x.glb"
        );
    }
}
