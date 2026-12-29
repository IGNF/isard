//! The format readers against a recording of isard's own answers, kept since
//! (`tests/fixtures/feature-formats.json`; a CSV's columns have one type
//! each, written there by hand): each case read in the three kinds, compared with its recorded GeoJSON read in the same kind by
//! GeoJSON's reader — the geometry within the fixture's tolerance, every property and id equal. What differs on
//! purpose is listed in the fixture's `stated`.

use isard_data::features::formats::{csv, geojson, gpx, kml, shapefile, topojson, wkb};
use isard_data::features::mixed_geometries::MixedGeometries;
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

/// The next geometry of flat arrays as GeoJSON, as the page makes it (`data/mixed-geometries.ts`)
fn geojson_of(shapes: &mut impl Iterator<Item = u32>, positions: &mut impl Iterator<Item = Vec<f64>>) -> Value {
    fn list(n: u32, mut item: impl FnMut() -> Value) -> Value {
        (0..n).map(|_| item()).collect()
    }

    let kind = shapes.next().unwrap();

    if kind == 0 {
        return Value::Null;
    }
    if kind == 7 {
        let geometries = list(shapes.next().unwrap(), || geojson_of(shapes, positions));

        return json!({ "type": "GeometryCollection", "geometries": geometries });
    }

    let mut line = |shapes: &mut dyn Iterator<Item = u32>| list(shapes.next().unwrap(), || json!(positions.next()));
    let (name, coordinates) = match kind {
        1 => ("Point", json!(positions.next())),
        2 => ("LineString", line(shapes)),
        3 => ("Polygon", list(shapes.next().unwrap(), || line(shapes))),
        4 => ("MultiPoint", line(shapes)),
        5 => ("MultiLineString", list(shapes.next().unwrap(), || line(shapes))),
        _ => (
            "MultiPolygon",
            list(shapes.next().unwrap(), || list(shapes.next().unwrap(), || line(shapes))),
        ),
    };

    json!({ "type": name, "coordinates": coordinates })
}

#[test]
fn wkb_is_written_each_geometry_in_its_own_type() {
    let fixture: Value =
        serde_json::from_slice(&std::fs::read(root().join("tests/fixtures/feature-formats.json")).unwrap()).unwrap();
    let cases = fixture["cases"].as_array().unwrap();
    let case = cases.iter().find(|case| case["format"] == "wkb").unwrap();
    let mut geometries = MixedGeometries::default();

    for blob in case["hex"].as_array().unwrap() {
        let blob = hex(blob.as_str().unwrap());

        if blob.starts_with(b"GP") {
            wkb::write_geopackage_mixed(&blob, &mut geometries);
        } else {
            wkb::write_mixed(&blob, &mut geometries);
        }
    }

    let mut shapes = geometries.shapes.iter().copied();
    let mut positions = geometries.positions.chunks(2).zip(&geometries.heights).map(|(xy, z)| {
        let mut position = xy.to_vec();

        position.extend((!z.is_nan()).then_some(*z));
        position
    });

    for expected in case["expected"].as_array().unwrap() {
        assert_eq!(numbers(&geojson_of(&mut shapes, &mut positions)), numbers(expected));
    }
    assert_eq!((shapes.next(), positions.next()), (None, None));
}

/// A JSON value with every number a float (`35` is `35.0`)
fn numbers(value: &Value) -> Value {
    match value {
        Value::Number(n) => json!(n.as_f64()),
        Value::Array(values) => values.iter().map(numbers).collect(),
        Value::Object(fields) => fields
            .iter()
            .map(|(name, value)| (name.clone(), numbers(value)))
            .collect(),
        other => other.clone(),
    }
}

#[test]
fn every_format_reads_as_the_reference_has_it() {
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
