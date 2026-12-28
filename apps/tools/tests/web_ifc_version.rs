//! `isard assets` gathers the version of web-ifc the page's workers load

/// The first web-ifc version a source file writes (`0.0.` and its last number)
fn version(source: &str) -> &str {
    let from = &source[source.find("0.0.").expect("a web-ifc version")..];
    let end = from[4..]
        .find(|c: char| !c.is_ascii_digit())
        .map_or(from.len(), |n| n + 4);

    &from[..end]
}

#[test]
fn the_version_gathered_is_the_one_the_workers_load() {
    assert_eq!(
        version(include_str!("../src/assets.rs")),
        version(include_str!("../../../packages/typescript/src/decoding/tasks.ts"))
    );
}
