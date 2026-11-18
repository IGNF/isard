use super::super::tests::view;
use super::super::{Node, select};
use super::*;
use isard_core::loading::Readiness;
use isard_core::view::camera::Camera;

/// A quadtree over a region around Lille: subtrees of 2 levels, 4 levels in all
fn implicit() -> Tree {
    let r = |d: f64| d.to_radians();
    let json = format!(
        r#"{{"asset":{{"version":"1.1"}},"geometricError":1000,"root":{{
                "boundingVolume":{{"region":[{},{},{},{},0,100]}},"geometricError":500,"refine":"REPLACE",
                "content":{{"uri":"content/{{level}}/{{x}}/{{y}}.glb"}},
                "implicitTiling":{{"subdivisionScheme":"QUADTREE","subtreeLevels":2,"availableLevels":4,
                    "subtrees":{{"uri":"subtrees/{{level}}/{{x}}/{{y}}.subtree"}}}}}}}}"#,
        r(3.0),
        r(50.58),
        r(3.12),
        r(50.68)
    );
    let mut tree = Tree::default();

    tree.add(json.as_bytes(), "https://example.org/implicit/tileset.json?key=1", None)
        .unwrap();

    tree
}

/// A binary subtree file
fn subtree_file(json: &str, binary: &[u8]) -> Vec<u8> {
    let mut text = json.as_bytes().to_vec();

    while !text.len().is_multiple_of(8) {
        text.push(b' ');
    }

    let mut out = b"subt".to_vec();

    out.extend(1u32.to_le_bytes());
    out.extend((text.len() as u64).to_le_bytes());
    out.extend((binary.len() as u64).to_le_bytes());
    out.extend(text);
    out.extend(binary);

    out
}

/// Subtree 0/0/0 of `implicit()`: the root (no content), tiles 1/0/0 and 1/1/1 (with content), subtree 2/0/0 below
fn root_subtree() -> Vec<u8> {
    let mut binary = vec![0u8; 24];

    binary[0] = 0b1_0011;
    binary[8] = 0b1_0010;
    binary[16] = 0b1;

    subtree_file(
        r#"{"buffers":[{"byteLength":24}],"bufferViews":[
                {"buffer":0,"byteOffset":0,"byteLength":1},{"buffer":0,"byteOffset":8,"byteLength":1},
                {"buffer":0,"byteOffset":16,"byteLength":2}],
                "tileAvailability":{"bitstream":0},"contentAvailability":[{"bitstream":1}],
                "childSubtreeAvailability":{"bitstream":2}}"#,
        &binary,
    )
}

#[test]
fn implicit_tiling_grows_from_its_subtrees() {
    let mut tree = implicit();

    assert_eq!(tree.nodes.len(), 1);

    let url = |s: &str| format!("https://example.org/implicit/{s}?key=1");

    assert_eq!(tree.nodes[0].content, Content::Tileset(url("subtrees/0/0/0.subtree")));

    let file = root_subtree();

    assert!(!tree.expandable(0));

    let root = tree.add(&file, &url("subtrees/0/0/0.subtree"), Some(0)).unwrap();

    assert_eq!(tree.nodes[0].content, Content::None, "the placeholder, once expanded");
    assert_eq!(tree.nodes[0].children, [root]);
    assert_eq!(tree.nodes[root].content, Content::None);

    let children: Vec<&Node> = tree.nodes[root].children.iter().map(|&c| &tree.nodes[c]).collect();

    assert_eq!(children.len(), 2);
    assert_eq!(children[0].content, Content::Mesh(url("content/1/0/0.glb")));
    assert_eq!(children[1].content, Content::Mesh(url("content/1/1/1.glb")));
    assert!((children[0].error - 250.0).abs() < 1e-9);

    // The south-west child is west and south of the north-east one
    let (a, b) = (children[0].geodetic, children[1].geodetic);

    assert!(a.x < b.x && a.y < b.y, "{a} {b}");
    // Below 1/0/0, the placeholder of subtree 2/0/0
    assert_eq!(children[0].children.len(), 1);
    assert_eq!(children[1].children, Vec::<usize>::new());

    let placeholder = children[0].children[0];

    assert_eq!(
        tree.nodes[placeholder].content,
        Content::Tileset(url("subtrees/2/0/0.subtree"))
    );

    // Subtree 2/0/0 in JSON, everything available: its root and 4 children, the last level
    let before = tree.nodes.len();
    let constant = br#"{"tileAvailability":{"constant":1},"contentAvailability":[{"constant":1}],
            "childSubtreeAvailability":{"constant":0}}"#;
    let sub = tree
        .add(constant, &url("subtrees/2/0/0.subtree"), Some(placeholder))
        .unwrap();

    assert_eq!(tree.nodes.len(), before + 5);
    assert_eq!(tree.nodes[sub].content, Content::Mesh(url("content/2/0/0.glb")));
    assert_eq!(tree.nodes[sub].children.len(), 4);
    assert!(
        tree.nodes[sub]
            .children
            .iter()
            .all(|&c| tree.nodes[c].children.is_empty())
    );

    // The traversal goes through the placeholders down to the fine tiles
    let mut c = Camera::new(3.015, 50.5925, 17.0);

    c.width = 1200.0;
    c.height = 800.0;

    let s = select(&tree, 0, &c.view(), 16.0, &|i| match tree.nodes[i].content {
        Content::Mesh(_) => Readiness::Ready,
        _ => Readiness::Empty,
    });

    assert!(s.draw.iter().any(|&i| tree.nodes[i].depth >= 4), "{s:?}");
}

#[test]
fn deep_subtrees_expand_a_few_levels_at_a_time() {
    let r = |d: f64| d.to_radians();
    let json = format!(
        r#"{{"asset":{{"version":"1.1"}},"geometricError":1000,"root":{{
                "boundingVolume":{{"region":[{},{},{},{},0,100]}},"geometricError":500,
                "content":{{"uri":"c/{{level}}/{{x}}/{{y}}/{{z}}"}},
                "implicitTiling":{{"subdivisionScheme":"OCTREE","subtreeLevels":6,"availableLevels":6,
                    "subtrees":{{"uri":"s/{{level}}/{{x}}/{{y}}/{{z}}.json"}}}}}}}}"#,
        r(3.0),
        r(50.58),
        r(3.12),
        r(50.68)
    );
    let mut tree = Tree::default();

    tree.add(json.as_bytes(), "https://example.org/o/tileset.json", None)
        .unwrap();

    let constant = br#"{"tileAvailability":{"constant":1},"contentAvailability":[{"constant":1}],
            "childSubtreeAvailability":{"constant":0}}"#;

    tree.add(constant, "https://example.org/o/s/0/0/0/0.json", Some(0))
        .unwrap();
    // 3 levels (1 + 8 + 64 tiles), then 512 placeholders expanding from memory
    assert_eq!(tree.nodes.len(), 1 + 73 + 512);
    // Contents without extension are taken for meshes (the decoder tells by the bytes)
    assert_eq!(
        tree.nodes[1].content,
        Content::Mesh("https://example.org/o/c/0/0/0/0".into())
    );

    let placeholder = tree.nodes.len() - 1;

    assert!(tree.expandable(placeholder));

    let before = tree.nodes.len();
    let tile = tree.add(&[], "", Some(placeholder)).unwrap();

    assert_eq!(tree.nodes.len(), before + 73);
    assert_eq!(
        tree.nodes[tile].content,
        Content::Mesh("https://example.org/o/c/3/7/7/7".into())
    );
    assert!(!tree.expandable(placeholder));
}

#[test]
fn malformed_implicit_tilesets_are_errors() {
    let mut tree = implicit();
    // Too short a bitstream, an external buffer, garbage
    let short = subtree_file(
        r#"{"buffers":[{"byteLength":1}],"bufferViews":[{"buffer":0,"byteLength":1}],
                "tileAvailability":{"bitstream":0},"childSubtreeAvailability":{"bitstream":0}}"#,
        &[0xff],
    );

    assert!(tree.add(&short, "", Some(0)).is_err());

    let mut tree = implicit();
    let external = br#"{"buffers":[{"byteLength":8,"uri":"a.bin"}],"bufferViews":[{"buffer":0,"byteLength":8}],
            "tileAvailability":{"bitstream":0},"childSubtreeAvailability":{"constant":0}}"#;

    assert!(tree.add(external, "", Some(0)).is_err());

    let mut tree = implicit();

    assert!(
        tree.add(b"subt\x01\0\0\0\xff\xff\xff\xff\xff\xff\xff\xff", "", Some(0))
            .is_err()
    );

    // Schemes and levels
    for implicit in [
        r#""subdivisionScheme":"S2","subtreeLevels":2,"availableLevels":2"#,
        r#""subdivisionScheme":"QUADTREE","subtreeLevels":0,"availableLevels":2"#,
        r#""subdivisionScheme":"QUADTREE","subtreeLevels":40,"availableLevels":2"#,
        r#""subdivisionScheme":"QUADTREE","subtreeLevels":2,"availableLevels":0"#,
    ] {
        let json = format!(
            r#"{{"asset":{{"version":"1.1"}},"geometricError":1,"root":{{"boundingVolume":{{"region":[0,0,0.1,0.1,0,1]}},
                "geometricError":1,"implicitTiling":{{{implicit},"subtrees":{{"uri":"s"}}}}}}}}"#
        );

        assert!(Tree::default().add(json.as_bytes(), "", None).is_err(), "{implicit}");
    }
}

#[test]
fn mutated_subtrees_never_panic() {
    let file = root_subtree();
    let mut r = 0x2545_F491_4F6C_DD1Du64;
    let mut next = move |n: usize| {
        r ^= r << 13;
        r ^= r >> 7;
        r ^= r << 17;

        (r % n as u64) as usize
    };

    for _ in 0..3000 {
        let mut bytes = file.clone();

        for _ in 0..=next(4) {
            let i = next(bytes.len());

            bytes[i] = [0, 0xff, b'9', b'"', b'{', next(256) as u8][next(6)];
        }
        bytes.truncate(bytes.len() - next(8));

        let mut tree = implicit();

        if tree.add(&bytes, "", Some(0)).is_ok() {
            let _ = select(&tree, 0, &view(16.0), 16.0, &|_| Readiness::Pending);
        }
    }
}
