//! The format readers against what the TypeScript readers they replace returned (`tests/fixtures/feature-formats.json`,
//! recorded from them): each case read in the three kinds, compared with its recorded GeoJSON read in the same kind by
//! GeoJSON's reader — the geometry within the fixture's tolerance, every property and id equal. What differs on
//! purpose is listed in the fixture's `stated`.

use isard_data::features::formats::{csv, geojson, gpx, kml, shapefile, topojson, wkb};
use isard_data::features::{Features, FeaturesWriter, Kind};
use serde_json::{Value, json};
use std::path::Path;

/// The repository's root, where the fixture's paths start
fn root() -> &'static Path {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .ancestors()
        .nth(3)
        .unwrap_or(Path::new("."))
}

fn hex(text: &str) -> Vec<u8> {
    (0..text.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&text[i..i + 2], 16).unwrap())
        .collect()
}

/// A case read by its format's reader in one kind
fn read(case: &Value, kind: Kind) -> Features {
    let option = |name: &str| case["options"][name].as_str().map(str::to_owned);
    let file = || std::fs::read(root().join(case["files"][0].as_str().unwrap())).unwrap();

    match case["format"].as_str().unwrap() {
        "kml" => kml::read(&file(), kind).unwrap(),
        "gpx" => gpx::read(&file(), kind).unwrap(),
        "csv" => {
            let options = csv::Options {
                lon: option("lon"),
                lat: option("lat"),
                wkt: option("wkt"),
                delimiter: option("delimiter").and_then(|d| d.chars().next()),
            };

            csv::read(&file(), &options, kind).unwrap()
        }
        "topojson" => topojson::read(&file(), option("object").as_deref(), kind).unwrap(),
        "shapefile" => {
            let parts = shapefile::Parts::from_zip(&file(), None).unwrap();

            assert_eq!(parts.prj.as_deref(), case["prj"].as_str(), "{}: its .prj", case["name"]);
            shapefile::read(&parts, kind).unwrap()
        }
        "wkb" => {
            let mut writer = FeaturesWriter::new(kind);

            for blob in case["hex"].as_array().unwrap() {
                let blob = hex(blob.as_str().unwrap());

                writer.feature();
                if blob.starts_with(b"GP") {
                    wkb::write_geopackage(&blob, &mut writer.geometry);
                } else {
                    let _ = wkb::write(&blob, &mut writer.geometry);
                }
            }

            writer.finish()
        }
        other => panic!("a format not in the fixture: {other}"),
    }
}

/// A case's recorded GeoJSON read in one kind (the WKB case's geometries as features of their own)
fn expected(case: &Value, kind: Kind) -> Features {
    let collection = if case["format"] == "wkb" {
        let features: Vec<Value> = case["expected"]
            .as_array()
            .unwrap()
            .iter()
            .map(|geometry| json!({ "type": "Feature", "geometry": geometry, "properties": {} }))
            .collect();

        json!({ "type": "FeatureCollection", "features": features })
    } else {
        case["expected"].clone()
    };

    geojson::read(collection.to_string().as_bytes(), kind).unwrap()
}

#[test]
fn every_format_reads_as_the_typescript_readers_did() {
    let fixture: Value =
        serde_json::from_slice(&std::fs::read(root().join("tests/fixtures/feature-formats.json")).unwrap()).unwrap();
    let tolerance = fixture["tolerance"].as_f64().unwrap();

    for case in fixture["cases"].as_array().unwrap() {
        let name = case["name"].as_str().unwrap();

        for kind in [Kind::Points, Kind::Lines, Kind::Polygons] {
            let (read, expected) = (read(case, kind), expected(case, kind));
            let at = format!("{name}, {kind:?}");

            assert_eq!(read.geometry.offsets, expected.geometry.offsets, "{at}: offsets");
            assert_eq!(
                read.geometry.positions.len(),
                expected.geometry.positions.len(),
                "{at}: positions"
            );
            for (i, (a, b)) in read
                .geometry
                .positions
                .iter()
                .zip(&expected.geometry.positions)
                .enumerate()
            {
                assert!(
                    (a - b).abs() <= tolerance * b.abs().max(1.0),
                    "{at}: position {i}: {a} against {b}"
                );
            }
            assert_eq!(read.geometry.heights, expected.geometry.heights, "{at}: heights");
            assert_eq!(read.ids, expected.ids, "{at}: ids");
            for (name, column) in expected.attributes.names.iter().zip(&expected.attributes.columns) {
                for i in 0..column.len() {
                    assert_eq!(
                        read.attributes.value(name, i),
                        column.value(i),
                        "{at}: {name} of feature {i}"
                    );
                }
            }
            assert_eq!(
                read.attributes.names.len(),
                expected.attributes.names.len(),
                "{at}: the properties"
            );
        }
    }
}
