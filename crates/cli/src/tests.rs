use super::*;

fn args(words: &[&str]) -> Args {
    Args::parse(words.iter().map(|w| (*w).to_owned())).unwrap()
}

#[test]
fn options_and_paths() {
    let a = args(&["in.tif", "--to", "EPSG:2154", "out.tif", "--nearest"]);
    let (input, output) = a.paths().unwrap();

    assert_eq!((input, output), (Path::new("in.tif"), Path::new("out.tif")));
    assert_eq!(a.crs("--to").unwrap().map(|c| c.code), Some(2154));
    assert!(a.flag("--nearest") && !a.flag("--write"));
    assert_eq!(a.unknown(&["--to", "--nearest"]), None);
    assert_eq!(a.unknown(&["--to"]), Some("--nearest"));
    assert!(Args::parse(["--to".to_owned()].into_iter()).is_err());
    assert!(a.crs("--from").unwrap().is_none());
    assert!(args(&["--to", "EPSG:27572"]).crs("--to").is_err());
}

#[test]
fn heights_both_ways() {
    // Paris: the geoid some 44 m above the ellipsoid
    let h = Heights::Ellipsoidal.convert(2.35, 48.85, 35.0);

    assert!((h - 35.0 - 44.6).abs() < 1.0, "{h}");
    assert!((Heights::Altitude.convert(2.35, 48.85, h) - 35.0).abs() < 1e-12);
    // Out of the grids, unchanged
    assert!((Heights::Ellipsoidal.convert(-100.0, 40.0, 35.0) - 35.0).abs() < 1e-12);
}

#[test]
fn commands_say_what_they_take() {
    assert!(run("warp", &args(&[])).unwrap_err().contains("no such command"));
    assert!(
        run("heights", &args(&["--crs", "EPSG:2154", "--bogus", "1"]))
            .unwrap_err()
            .contains("--bogus")
    );
    assert!(
        run("heights", &args(&["a.json", "b.json"]))
            .unwrap_err()
            .contains("--to")
    );
}
