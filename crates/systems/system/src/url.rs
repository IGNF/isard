//! URLs: a reference resolved against the URL of the document holding it (a tileset's content, a Virtual Point
//! Cloud's files, an OGC API's links), every format's and service's alike; a value written into a URL's query as the
//! browser writes it (`component`, `form_value`), so that the requests are the SDK's byte for byte

/// A URL or a reference cut into its parts (RFC 3986, appendix B); None: the part is not there
struct Parts<'a> {
    scheme: Option<&'a str>,
    authority: Option<&'a str>,
    path: &'a str,
    query: Option<&'a str>,
    fragment: Option<&'a str>,
}

impl<'a> Parts<'a> {
    fn of(url: &'a str) -> Self {
        let cut = |text: &'a str, at: char| text.split_once(at).map_or((text, None), |(a, b)| (a, Some(b)));
        let (rest, fragment) = cut(url, '#');
        let (rest, query) = cut(rest, '?');
        // A scheme starts with a letter; a `:` after another character is the path's
        let (scheme, rest) = rest
            .split_once(':')
            .filter(|(scheme, _)| {
                scheme.starts_with(|c: char| c.is_ascii_alphabetic())
                    && scheme
                        .bytes()
                        .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'+' | b'-' | b'.'))
            })
            .map_or((None, rest), |(scheme, rest)| (Some(scheme), rest));
        let (authority, path) = match rest.strip_prefix("//") {
            Some(rest) => {
                let (authority, path) = rest.split_at(rest.find('/').unwrap_or(rest.len()));

                (Some(authority), path)
            }
            None => (None, rest),
        };

        Self {
            scheme,
            authority,
            path,
            query,
            fragment,
        }
    }
}

/// `path` without its `.` and `..` segments (RFC 3986, 5.2.4); the `..` above the start of a path without a root (a
/// file beside the working directory) kept
fn without_dots(path: &str) -> String {
    let is_dots = |segment: &str| segment == "." || segment == "..";

    if !path.split('/').any(is_dots) {
        return path.to_owned();
    }

    let (root, rest) = path.strip_prefix('/').map_or(("", path), |rest| ("/", rest));
    let mut kept: Vec<&str> = Vec::new();

    for segment in rest.split('/') {
        match segment {
            "." => {}
            ".." if kept.last().is_some_and(|last| *last != "..") => _ = kept.pop(),
            ".." if !root.is_empty() => {}
            _ => kept.push(segment),
        }
    }
    // A path ending with one is a directory
    if rest.rsplit('/').next().is_some_and(is_dots) && !kept.is_empty() {
        kept.push("");
    }

    format!("{root}{}", kept.join("/"))
}

/// The scheme and the server of `url` (`https://host:8080`), empty when it names none
#[must_use]
pub fn origin(url: &str) -> &str {
    let server = Parts::of(url).authority;

    server.map_or("", |server| &url[..url.find("//").map_or(0, |i| i + 2) + server.len()])
}

/// `uri` resolved against `base`, the URL of the document holding it, as a browser does (RFC 3986, 5.2.2): as it is
/// with a scheme, else what it leaves out taken from `base`. A `\\` in its path is read as `/` (tilesets written on
/// Windows)
#[must_use]
pub fn resolve(base: &str, uri: &str) -> String {
    resolved(base, uri, false)
}

/// `resolve`, `base`'s query kept on a reference to the same server without its own: a signed document's (a tileset's
/// key) signs what it holds
#[must_use]
pub fn resolve_signed(base: &str, uri: &str) -> String {
    resolved(base, uri, true)
}

fn resolved(base: &str, uri: &str, signed: bool) -> String {
    let reference = Parts::of(uri);

    if reference.scheme.is_some() {
        return uri.to_owned();
    }

    let base = Parts::of(base);
    let given = reference.path.replace('\\', "/");
    let same_server = reference.authority.is_none();
    let same_document = same_server && given.is_empty();
    let path = if same_document {
        base.path.to_owned()
    } else if !same_server || given.starts_with('/') {
        without_dots(&given)
    } else if base.path.is_empty() && base.authority.is_some() {
        without_dots(&format!("/{given}"))
    } else {
        let directory = &base.path[..base.path.rfind('/').map_or(0, |i| i + 1)];

        without_dots(&format!("{directory}{given}"))
    };
    let query = reference
        .query
        .or(base.query.filter(|_| same_document || (signed && same_server)));
    let part = |before: &str, part: Option<&str>, after: &str| {
        part.map_or_else(String::new, |part| format!("{before}{part}{after}"))
    };

    [
        part("", base.scheme, ":"),
        part("//", reference.authority.or(base.authority), ""),
        path,
        part("?", query, ""),
        part("#", reference.fragment, ""),
    ]
    .concat()
}

/// `text` as a value of a URL's query, encoded as JavaScript's `encodeURIComponent` encodes it: everything but letters,
/// digits and `-_.!~*'()` as `%XX` of its UTF-8 bytes
#[must_use]
pub fn component(text: &str) -> String {
    escaped(text, b"-_.!~*'()", false)
}

/// A URL's component as it was before `component` escaped it; None where an escape is cut short or the bytes are not
/// UTF-8
#[must_use]
pub fn decoded(text: &str) -> Option<String> {
    let mut bytes = Vec::with_capacity(text.len());
    let mut rest = text.as_bytes();

    while let [first, after @ ..] = rest {
        if *first == b'%' {
            let (escape, after) = after.split_at_checked(2)?;

            // `from_str_radix` takes a sign, which an escape has not
            if !escape.iter().all(u8::is_ascii_hexdigit) {
                return None;
            }
            bytes.push(u8::from_str_radix(std::str::from_utf8(escape).ok()?, 16).ok()?);
            rest = after;
        } else {
            bytes.push(*first);
            rest = after;
        }
    }

    String::from_utf8(bytes).ok()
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
    fn a_reference_is_resolved_as_the_rfcs_examples() {
        // RFC 3986, 5.4.1 and 5.4.2, against its base
        for (reference, target) in [
            ("g:h", "g:h"),
            ("g", "http://a/b/c/g"),
            ("./g", "http://a/b/c/g"),
            ("g/", "http://a/b/c/g/"),
            ("/g", "http://a/g"),
            ("//g", "http://g"),
            ("?y", "http://a/b/c/d;p?y"),
            ("g?y", "http://a/b/c/g?y"),
            ("#s", "http://a/b/c/d;p?q#s"),
            ("g#s", "http://a/b/c/g#s"),
            ("g?y#s", "http://a/b/c/g?y#s"),
            (";x", "http://a/b/c/;x"),
            ("g;x", "http://a/b/c/g;x"),
            ("g;x?y#s", "http://a/b/c/g;x?y#s"),
            ("", "http://a/b/c/d;p?q"),
            (".", "http://a/b/c/"),
            ("./", "http://a/b/c/"),
            ("..", "http://a/b/"),
            ("../", "http://a/b/"),
            ("../g", "http://a/b/g"),
            ("../..", "http://a/"),
            ("../../", "http://a/"),
            ("../../g", "http://a/g"),
            ("../../../g", "http://a/g"),
            ("../../../../g", "http://a/g"),
            ("/./g", "http://a/g"),
            ("/../g", "http://a/g"),
            ("g.", "http://a/b/c/g."),
            (".g", "http://a/b/c/.g"),
            ("g..", "http://a/b/c/g.."),
            ("..g", "http://a/b/c/..g"),
            ("./../g", "http://a/b/g"),
            ("./g/.", "http://a/b/c/g/"),
            ("g/./h", "http://a/b/c/g/h"),
            ("g/../h", "http://a/b/c/h"),
            ("g;x=1/./y", "http://a/b/c/g;x=1/y"),
            ("g;x=1/../y", "http://a/b/c/y"),
            ("g?y/./x", "http://a/b/c/g?y/./x"),
            ("g?y/../x", "http://a/b/c/g?y/../x"),
            ("g#s/./x", "http://a/b/c/g#s/./x"),
            ("g#s/../x", "http://a/b/c/g#s/../x"),
            ("http:g", "http:g"),
        ] {
            assert_eq!(resolve("http://a/b/c/d;p?q", reference), target, "{reference}");
        }
    }

    #[test]
    fn a_query_holding_a_url_leaves_its_reference_relative() {
        assert_eq!(
            resolve("https://h.org/a/t.json", "tile?src=https://o.org/x"),
            "https://h.org/a/tile?src=https://o.org/x"
        );
    }

    #[test]
    fn a_file_beside_the_working_directory_keeps_its_way_up() {
        assert_eq!(resolve("clouds/index.vpc", "../../x.laz"), "../x.laz");
        assert_eq!(resolve("index.vpc", "a/x.laz"), "a/x.laz");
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
        // Before the fragment, and never to another server
        assert_eq!(
            resolve_signed("https://h.org/a/t.json?key=1", "x.glb#n"),
            "https://h.org/a/x.glb?key=1#n"
        );
        assert_eq!(
            resolve_signed("https://h.org/a/t.json?key=1", "//o.org/x.glb"),
            "https://o.org/x.glb"
        );
    }

    #[test]
    fn a_component_decodes_to_what_was_encoded() {
        let text = r#"{"tiles":"https://s/{z}/{y}/{x}.pbf?clé=é"}"#;
        let encoded = component(text);

        assert!(!encoded.contains(['/', '{', '"']));
        assert_eq!(decoded(&encoded).as_deref(), Some(text));
        assert_eq!(decoded("a%2"), None);
        assert_eq!(decoded("%FF"), None);
    }
}
