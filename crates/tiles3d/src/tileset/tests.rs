use super::*;
use isard_core::view::camera::{Camera, View};

/// A small REPLACE tileset over Lille: a root, four children, one external tileset
pub(super) fn tree() -> (Tree, usize) {
    let c = geodesy::to_ecef(3.06, 50.63, 30.0);
    let child = |dx: f64, dy: f64, uri: &str| {
        let p = geodesy::to_ecef(3.06 + dx, 50.63 + dy, 30.0);

        format!(
            r#"{{"boundingVolume":{{"sphere":[{},{},{},800]}},"geometricError":2,"content":{{"uri":"{uri}"}}}}"#,
            p.x, p.y, p.z
        )
    };
    let json = format!(
        r#"{{"asset":{{"version":"1.0"}},"geometricError":500,"root":{{"boundingVolume":{{"sphere":[{},{},{},3000]}},"geometricError":64,"refine":"REPLACE","content":{{"uri":"root.b3dm"}},"children":[{},{},{},{}]}}}}"#,
        c.x,
        c.y,
        c.z,
        child(-0.01, -0.01, "a.b3dm"),
        child(0.01, -0.01, "b.b3dm"),
        child(-0.01, 0.01, "c.glb"),
        child(0.01, 0.01, "sub/tileset.json"),
    );
    let mut tree = Tree::default();
    let root = tree
        .add(json.as_bytes(), "https://example.org/mesh/tileset.json?key=1", None)
        .unwrap();

    (tree, root)
}

pub(super) fn view(zoom: f64) -> View {
    let mut c = Camera::new(3.06, 50.63, zoom);

    c.width = 1200.0;
    c.height = 800.0;

    c.view()
}

#[test]
fn parses_and_resolves_uris() {
    let (tree, root) = tree();

    assert_eq!(tree.nodes.len(), 5);
    assert_eq!(
        tree.nodes[root].content,
        Content::Mesh("https://example.org/mesh/root.b3dm?key=1".into())
    );
    assert_eq!(
        tree.nodes[4].content,
        Content::Tileset("https://example.org/mesh/sub/tileset.json?key=1".into())
    );
    assert!(tree.nodes[root].replace && tree.nodes[root].y_up);
    assert_eq!(resolve("https://h.org/a/b/t.json", "/x.b3dm"), "https://h.org/x.b3dm");
    assert_eq!(
        resolve("https://h.org/a/t.json", "https://o.org/x.glb"),
        "https://o.org/x.glb"
    );
}

/// A sphere tile at a longitude and latitude, as JSON
pub(super) fn sphere_tile(lon: f64, lat: f64, radius: f64, error: f64, extra: &str) -> String {
    let p = geodesy::to_ecef(lon, lat, 30.0);

    format!(
        r#"{{"boundingVolume":{{"sphere":[{},{},{},{radius}]}},"geometricError":{error}{extra}}}"#,
        p.x, p.y, p.z
    )
}

pub(super) fn tileset(root: &str) -> Tree {
    let mut tree = Tree::default();
    let json = format!(r#"{{"asset":{{"version":"1.1"}},"geometricError":500,"root":{root}}}"#);

    tree.add(json.as_bytes(), "https://example.org/t/tileset.json", None)
        .unwrap();

    tree
}

#[test]
fn content_kinds_by_their_bytes() {
    assert_eq!(sniff(b"b3dm...."), Kind::Mesh);
    assert_eq!(sniff(b"glTF...."), Kind::Mesh);
    assert_eq!(sniff(b"subt...."), Kind::Subtree);
    assert_eq!(sniff(b" \n{\"asset\":{}}"), Kind::Json);
    assert_eq!(sniff(b"pnts"), Kind::Mesh);
    assert_eq!(sniff(b"i3dm"), Kind::Mesh);
    assert_eq!(sniff(b"cmpt"), Kind::Mesh);
    assert_eq!(sniff(b"vctr"), Kind::Other);
    assert_eq!(sniff(b""), Kind::Other);
}

#[test]
fn tilesets_grafting_themselves_are_refused() {
    let (mut tree, _) = tree();
    let external = 4;
    let sub = "https://example.org/mesh/sub/tileset.json?key=1";
    // The external tileset holds a tile whose content is itself
    let p = geodesy::to_ecef(3.07, 50.64, 30.0);
    let json = format!(
        r#"{{"asset":{{"version":"1.0"}},"geometricError":5,"root":{{"boundingVolume":{{"sphere":[{},{},{},800]}},"geometricError":2,"content":{{"uri":"tileset.json"}}}}}}"#,
        p.x, p.y, p.z
    );
    let root = tree.add(json.as_bytes(), sub, Some(external)).unwrap();

    assert_eq!(tree.nodes[root].content, Content::Tileset(sub.into()));

    let before = tree.nodes.len();
    let err = tree.add(json.as_bytes(), sub, Some(root)).unwrap_err();

    assert!(err.contains("includes itself"), "{err}");
    // So is the root tileset, deeper down
    assert!(
        tree.add(
            json.as_bytes(),
            "https://example.org/mesh/tileset.json?key=1",
            Some(root)
        )
        .is_err()
    );
    assert_eq!(tree.nodes.len(), before);
    // Another tileset is grafted, and the same one elsewhere (a sibling, not an ancestor) too
    assert!(
        tree.add(
            json.as_bytes(),
            "https://example.org/mesh/sub/other.json?key=1",
            Some(root)
        )
        .is_ok()
    );
    assert!(tree.add(json.as_bytes(), sub, Some(0)).is_ok());
}

#[test]
fn a_tree_stops_growing_at_its_limit() {
    let (mut tree, root) = tree();

    tree.max_nodes = 7;

    let json = |n: usize| {
        let children = vec![sphere_tile(3.06, 50.63, 100.0, 1.0, ""); n].join(",");

        format!(
            r#"{{"asset":{{"version":"1.0"}},"geometricError":5,"root":{}}}"#,
            sphere_tile(3.06, 50.63, 800.0, 2.0, &format!(r#","children":[{children}]"#))
        )
    };
    // 5 nodes and 3 more: past the limit, refused, nothing added
    let err = tree
        .add(json(2).as_bytes(), "https://example.org/x.json", Some(root))
        .unwrap_err();

    assert!(err.contains("more than 7"), "{err}");
    assert_eq!(tree.nodes.len(), 5);
    assert!(
        tree.add(json(1).as_bytes(), "https://example.org/x.json", Some(root))
            .is_ok()
    );
    assert_eq!(tree.nodes.len(), 7);
    assert!(
        tree.add(json(0).as_bytes(), "https://example.org/y.json", Some(root))
            .is_err()
    );
}
