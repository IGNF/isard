use super::*;

const MANIFEST: &str = include_str!("../../../data/geoid/grids.json");

#[test]
fn the_manifest_read() {
    let m = parse(MANIFEST).unwrap();

    assert_eq!((m.margin, m.fade, m.island_edge), (1.0, 3.0, 0.015));
    assert_eq!(m.grids[0].name, "raf20");
    // RAF20's step a fraction of a degree, as written in the JSON (4 / 30)
    assert_eq!(m.grids[0].step_lon.to_bits(), (4.0f64 / 30.0).to_bits());
    assert!(m.grids.iter().any(|g| g.layer == Layer::Island));
}

/// The manifest with `from` replaced by `to`
fn broken(from: &str, to: &str) -> String {
    assert!(MANIFEST.contains(from), "{from}");

    MANIFEST.replacen(from, to, 1)
}

#[test]
fn a_manifest_error_says_which_grid_and_why() {
    for (from, to, says) in [
        (
            "\"stepLat\": 0.1",
            "\"stepLat\": -0.1",
            "grid 0 (`raf20`): `stepLat` must be a positive number",
        ),
        (
            "\"columns\": 106",
            "\"columns\": 1",
            "grid 0 (`raf20`): `columns` must be a whole number of nodes",
        ),
        (
            "\"layer\": \"island\"",
            "\"layer\": \"atoll\"",
            "`layer` must be \"base\" or \"island\"",
        ),
        (
            "\"name\": \"guadeloupe\"",
            "\"name\": \"raf20\"",
            "grid `raf20` given twice",
        ),
        (
            "\"name\": \"martinique\"",
            "\"name\": \"Martinique.bin\"",
            "`name` must be a file name",
        ),
        ("\"west\": -5.5", "\"west\": 170.5", "out of -180° to 180°"),
        (
            "\"datum\": \"NGF-IGN69\"",
            "\"datum\": \"\"",
            "`datum` must be a non-empty string",
        ),
        (
            "\"fade\": 3",
            "\"fade\": 0",
            "the manifest: `fade` must be a positive number",
        ),
        ("\"grids\": [", "\"grids\": {", "not JSON"),
    ] {
        let error = parse(&broken(from, to)).unwrap_err();

        assert!(error.contains(says), "{to}: {error}");
    }

    // An island before a base grid
    let mut m: serde_json::Value = serde_json::from_str(MANIFEST).unwrap();
    let grids = m["grids"].as_array_mut().unwrap();
    let island = grids.pop().unwrap();

    grids.insert(1, island);
    assert!(
        parse(&m.to_string())
            .unwrap_err()
            .contains("the base grids come before the islands")
    );
}

#[test]
fn each_file_holds_its_nodes() {
    // As build.rs checks it: a file of another grid's size fails the build
    for grid in parse(MANIFEST).unwrap().grids {
        let bytes = std::fs::read(format!("{}/data/geoid/{}.bin", env!("CARGO_MANIFEST_DIR"), grid.name)).unwrap();

        assert_eq!(numbers(&bytes), grid.columns * grid.rows, "{}", grid.name);
    }
}
