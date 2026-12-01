//! URLs: a reference resolved against the URL of the document holding it (a tileset's content, a Virtual Point
//! Cloud's files, an OGC API's links), every format's and service's alike

/// `uri` resolved against `base`, the URL of the document holding it: as it is when absolute (a scheme, or `data:`),
/// against `base`'s origin when it starts with `/`, else against its directory; `base`'s query left out
#[must_use]
pub fn resolve(base: &str, uri: &str) -> String {
    if uri.contains("://") || uri.starts_with("data:") {
        return uri.to_owned();
    }

    let path = base.split_once(['?', '#']).map_or(base, |(path, _)| path);

    if let Some(rest) = uri.strip_prefix('/') {
        let origin_end = path
            .find("://")
            .map_or(0, |i| path[i + 3..].find('/').map_or(path.len(), |j| i + 3 + j));

        return format!("{}/{rest}", &path[..origin_end]);
    }

    let dir = &path[..path.rfind('/').map_or(0, |i| i + 1)];

    format!("{dir}{}", uri.replace('\\', "/"))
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

#[cfg(test)]
mod tests {
    use super::*;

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
