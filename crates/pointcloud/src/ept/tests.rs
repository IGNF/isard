use super::*;

/// The USGS's EPT of Los Angeles (2016): Web Mercator, 75 billion points
const USGS: &[u8] = include_bytes!("../../tests/data/ept_usgs.json");

#[test]
fn reads_the_metadata_of_an_ept() {
    let ept = parse(USGS).unwrap();

    assert_eq!(ept.info.halfsize, 206_728.0 / 2.0);
    assert_eq!(ept.info.center[0], f64::midpoint(-13_271_559.0, -13_064_831.0));
    assert_eq!(ept.info.spacing, 206_728.0 / 256.0);
    assert!(
        ept.crs
            .as_deref()
            .is_some_and(|w| w.contains("PROJCS") || w.starts_with("EPSG:"))
    );
    assert_eq!(ept.points, 75_242_414_417);
    assert!(!ept.colors);

    // Not LAZ, not a cube: errors
    let binary = String::from_utf8_lossy(USGS).replace("\"laszip\"", "\"binary\"");

    assert!(parse(binary.as_bytes()).unwrap_err().contains("binary"));
    assert!(parse(br#"{"bounds":[0,0,0,1,2,1],"span":128,"dataType":"laszip"}"#).is_err());
    assert!(parse(b"not json").is_err());
}

#[test]
fn reads_a_hierarchy_as_page_entries() {
    let entries = parse_hierarchy(br#"{"0-0-0-0": 36873, "1-0-1-1": 8473, "4-3-2-9": -1}"#).unwrap();
    let find = |name: &str| entries.iter().find(|e| key_name(&e.key) == name).map(|e| e.count);

    assert_eq!(entries.len(), 3);
    assert_eq!(find("0-0-0-0"), Some(36_873));
    assert_eq!(find("4-3-2-9"), Some(-1));
    // A content each, as the hierarchy reads its entries
    let mut tree = crate::copc::Hierarchy::new(parse(USGS).unwrap().info);
    let added = tree.add_page(0, entries).unwrap();

    assert!(
        added
            .iter()
            .any(|&i| matches!(tree.nodes[i].content, crate::copc::Content::Points { count: 8473, .. }))
    );
    assert!(matches!(
        tree.nodes[0].content,
        crate::copc::Content::Points { count: 36_873, .. }
    ));
    assert!(parse_hierarchy(br#"{"0-0-0": 1}"#).is_err());
    assert!(parse_hierarchy(br#"{"0-0-0-0": -2}"#).is_err());
    assert!(parse_hierarchy(b"[1, 2]").is_err());
}
