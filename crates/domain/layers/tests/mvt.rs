//! The MVT reader against the reference, through its public API: the summaries of `tests/fixtures/mvt.json` (made by
//! `bun scripts/test/mvt-fixture.ts` from `@mapbox/vector-tile`, described in
//! `packages/typescript/test/data/mvt-fingerprint.ts`). The SDK's workers read their tiles through this reader and are
//! tested on the same fixture (`packages/typescript/test/data/mvt.test.ts`).

use isard_layers::vector_tiles::mvt::{self, Value};
use serde_json::json;
use std::fmt::Write as _;
use std::io::Read as _;

const OFFSET: u32 = 0x811c_9dc5;
const PRIME: u32 = 0x0100_0193;

fn fnv_bytes(hash: u32, bytes: &[u8]) -> u32 {
    bytes.iter().fold(hash, |h, &b| (h ^ u32::from(b)).wrapping_mul(PRIME))
}

fn fnv_word(hash: u32, word: u32) -> u32 {
    fnv_bytes(hash, &word.to_le_bytes())
}

fn value_text(value: Value) -> String {
    match value {
        Value::String(s) => format!("s:{s}"),
        Value::Number(n) => format!("n:{:016x}", n.to_bits()),
        Value::Bool(b) => format!("b:{b}"),
    }
}

fn value_json(value: Value) -> serde_json::Value {
    match value {
        Value::String(s) => json!(s),
        Value::Number(n) => json!(n),
        Value::Bool(b) => json!(b),
    }
}

/// A feature's properties sorted by key, the last of a key kept (as an object of JavaScript keeps it)
fn sorted_properties(feature: mvt::TileFeature<'_>) -> Vec<(&str, Value<'_>)> {
    let mut sorted: Vec<(&str, Value)> = Vec::new();

    for (key, value) in feature.properties() {
        sorted.retain(|&(k, _)| k != key);
        sorted.push((key, value));
    }
    sorted.sort_by_key(|&(key, _)| key);

    sorted
}

/// A layer's summary, as `mvt-fingerprint.ts` makes it
fn summary(layer: &mvt::TileLayer) -> serde_json::Value {
    let (mut geometry_types, mut lists, mut points) = ([0u32; 4], 0, 0);
    let (mut geometry, mut properties, mut ids) = (OFFSET, OFFSET, OFFSET);
    let mut first = None;

    for f in layer.features() {
        let geometry_type = f.geometry_type() as u32;

        geometry_types[geometry_type as usize] += 1;
        geometry = fnv_word(fnv_word(geometry, geometry_type), f.geometry().len() as u32);
        for list in f.geometry() {
            geometry = fnv_word(geometry, list.len() as u32);
            for &[x, y] in list {
                geometry = fnv_word(fnv_word(geometry, x as u32), y as u32);
            }
            points += list.len();
        }
        lists += f.geometry().len();
        ids = match f.id() {
            None => fnv_word(ids, 0),
            Some(id) => fnv_word(fnv_word(fnv_word(ids, 1), id as u32), (id >> 32) as u32),
        };

        let mut text = String::new();

        for (key, value) in sorted_properties(f) {
            let _ = write!(text, "{key}={};", value_text(value));
        }
        text.push('\n');
        properties = fnv_bytes(properties, text.as_bytes());
        if first.is_none() && f.geometry().map(<[_]>::len).sum::<usize>() <= 32 {
            let object: serde_json::Map<String, serde_json::Value> = sorted_properties(f)
                .into_iter()
                .map(|(key, value)| (key.to_owned(), value_json(value)))
                .collect();

            first = Some(json!({
                "type": geometry_type,
                "properties": object,
                "geometry": f.geometry().map(<[_]>::as_flattened).collect::<Vec<_>>(),
            }));
        }
    }

    let mut out = json!({
        "name": layer.name,
        "extent": layer.extent,
        "features": layer.len(),
        "geometryTypes": geometry_types,
        "lists": lists,
        "points": points,
        "geometry": format!("{geometry:08x}"),
        "properties": format!("{properties:08x}"),
        "ids": format!("{ids:08x}"),
    });

    if let Some(first) = first {
        out["first"] = first;
    }

    out
}

/// What two summaries differ by, if anything: their numbers compared within the fixture's relative `tolerance` (JSON's
/// decimal numbers read back may differ in their last bit), the rest exactly
fn difference(read: &serde_json::Value, expected: &serde_json::Value, at: &str, tolerance: f64) -> Option<String> {
    match (read, expected) {
        (serde_json::Value::Number(a), serde_json::Value::Number(b)) => {
            let (a, b) = (a.as_f64().unwrap(), b.as_f64().unwrap());

            ((a - b).abs() > tolerance * b.abs()).then(|| format!("{at}: {a}, the reference {b}"))
        }
        (serde_json::Value::Array(a), serde_json::Value::Array(b)) if a.len() == b.len() => a
            .iter()
            .zip(b)
            .enumerate()
            .find_map(|(i, (a, b))| difference(a, b, &format!("{at}[{i}]"), tolerance)),
        (serde_json::Value::Object(a), serde_json::Value::Object(b)) if a.len() == b.len() => {
            b.iter().find_map(|(k, b)| {
                a.get(k).map_or_else(
                    || Some(format!("{at}.{k}: missing")),
                    |a| difference(a, b, &format!("{at}.{k}"), tolerance),
                )
            })
        }
        _ => (read != expected).then(|| format!("{at}: {read}, the reference {expected}")),
    }
}

fn fixture() -> serde_json::Value {
    serde_json::from_str(include_str!("../../../../tests/fixtures/mvt.json")).unwrap()
}

/// A recorded tile's bytes, ungzipped if its file is
fn file_bytes(file: &str) -> Vec<u8> {
    let raw = std::fs::read(format!("{}/../../../{file}", env!("CARGO_MANIFEST_DIR"))).unwrap();

    if !std::path::Path::new(file)
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("gz"))
    {
        return raw;
    }

    let mut out = Vec::new();

    flate2::read::GzDecoder::new(raw.as_slice())
        .read_to_end(&mut out)
        .unwrap();

    out
}

/// A case's bytes, a list of numbers in the fixture
fn case_bytes(case: &serde_json::Value) -> Vec<u8> {
    case["bytes"]
        .as_array()
        .unwrap()
        .iter()
        .map(|b| b.as_u64().unwrap() as u8)
        .collect()
}

fn check(name: &str, bytes: &[u8], expected: &serde_json::Value) {
    let layers = mvt::decode(bytes, |_| true).unwrap_or_else(|error| panic!("{name}: {error}"));
    let read = serde_json::Value::Array(layers.iter().map(summary).collect());
    let tolerance = fixture()["tolerance"]["relative"].as_f64().unwrap();

    if let Some(difference) = difference(&read, expected, name, tolerance) {
        panic!("{difference}");
    }
}

#[test]
fn reads_the_recorded_tiles_as_the_reference() {
    for tile in fixture()["tiles"].as_array().unwrap() {
        let (name, file) = (tile["name"].as_str().unwrap(), tile["file"].as_str().unwrap());

        check(name, &file_bytes(file), &tile["layers"]);
    }
}

#[test]
fn reads_the_edge_cases_as_the_reference() {
    for case in fixture()["cases"].as_array().unwrap() {
        check(case["name"].as_str().unwrap(), &case_bytes(case), &case["layers"]);
    }
}

#[test]
fn reads_no_malformed_tile() {
    for case in fixture()["malformed"].as_array().unwrap() {
        let name = case["name"].as_str().unwrap();

        assert!(mvt::decode(&case_bytes(case), |_| true).is_err(), "{name}");
    }
}

#[test]
fn reads_only_the_layers_asked_for() {
    let paris = file_bytes(fixture()["tiles"][0]["file"].as_str().unwrap());
    let layers = mvt::decode(&paris, |name| name == "building").unwrap();

    assert_eq!(layers.iter().map(|l| l.name.as_str()).collect::<Vec<_>>(), ["building"]);
}
