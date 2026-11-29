//! The former MVT reader (`data::mvt`) against the reference: the summaries of `tests/fixtures/mvt.json` (made by
//! `bun scripts/test/mvt-fixture.ts` from `@mapbox/vector-tile`, described in
//! `packages/typescript/test/data/mvt-fingerprint.ts`), before the reader of `isard-layers` replaces it.

use isard_core::data::mvt::{self, Kind, Value};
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

fn value_text(value: &Value) -> String {
    match value {
        Value::String(s) => format!("s:{s}"),
        Value::Number(n) => format!("n:{:016x}", n.to_bits()),
        Value::Bool(b) => format!("b:{b}"),
    }
}

/// A layer's summary, as `mvt-fingerprint.ts` makes it (without the first feature, compared apart)
fn summary(layer: &mvt::Layer) -> serde_json::Value {
    let (mut kinds, mut lists, mut points) = ([0u32; 4], 0, 0);
    let (mut geometry, mut properties, mut ids) = (OFFSET, OFFSET, OFFSET);

    for f in &layer.features {
        let kind = f.kind as u32;
        // The former reader leaves a ring open where its `ClosePath` closes it: closed here, as the reference reads it
        let parts: Vec<Vec<[i32; 2]>> = f
            .geometry
            .iter()
            .map(|part| {
                let mut part = part.clone();

                if f.kind == Kind::Polygon
                    && let Some(&first) = part.first()
                {
                    part.push(first);
                }

                part
            })
            .collect();

        kinds[kind as usize] += 1;
        geometry = fnv_word(fnv_word(geometry, kind), parts.len() as u32);
        for part in &parts {
            geometry = fnv_word(geometry, part.len() as u32);
            for &[x, y] in part {
                geometry = fnv_word(fnv_word(geometry, x as u32), y as u32);
            }
            points += part.len();
        }
        lists += parts.len();
        ids = match f.id {
            None => fnv_word(ids, 0),
            Some(id) => fnv_word(fnv_word(fnv_word(ids, 1), id as u32), (id >> 32) as u32),
        };

        // Sorted by key, the last of a key kept
        let mut sorted: Vec<(&str, &Value)> = Vec::new();

        for (key, value) in layer.properties(f) {
            sorted.retain(|&(k, _)| k != key);
            sorted.push((key, value));
        }
        sorted.sort_by_key(|&(key, _)| key);

        let mut text = String::new();

        for (key, value) in sorted {
            let _ = write!(text, "{key}={};", value_text(value));
        }
        text.push('\n');
        properties = fnv_bytes(properties, text.as_bytes());
    }

    serde_json::json!({
        "name": layer.name,
        "extent": layer.extent,
        "features": layer.features.len(),
        "kinds": kinds,
        "lists": lists,
        "points": points,
        "geometry": format!("{geometry:08x}"),
        "properties": format!("{properties:08x}"),
        "ids": format!("{ids:08x}"),
    })
}

/// A fixture's summaries without their first feature
fn expected(layers: &serde_json::Value) -> Vec<serde_json::Value> {
    layers
        .as_array()
        .unwrap()
        .iter()
        .map(|layer| {
            let mut layer = layer.clone();

            layer.as_object_mut().unwrap().remove("first");

            layer
        })
        .collect()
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

fn fixture() -> serde_json::Value {
    serde_json::from_str(include_str!("../../../../tests/fixtures/mvt.json")).unwrap()
}

fn file_bytes(file: &str) -> Vec<u8> {
    let raw = std::fs::read(format!("{}/../../../{file}", env!("CARGO_MANIFEST_DIR"))).unwrap();

    if !file.ends_with(".gz") {
        return raw;
    }

    let mut out = Vec::new();

    flate2::read::GzDecoder::new(raw.as_slice())
        .read_to_end(&mut out)
        .unwrap();

    out
}

#[test]
fn reads_the_recorded_tiles_as_the_reference() {
    for tile in fixture()["tiles"].as_array().unwrap() {
        let file = tile["file"].as_str().unwrap();
        let layers = mvt::decode(&file_bytes(file), |_| true).unwrap();

        assert_eq!(
            layers.iter().map(summary).collect::<Vec<_>>(),
            expected(&tile["layers"]),
            "{file}"
        );
    }
}

/// The cases the former reader reads otherwise than the reference
const KNOWN: [&str; 1] = ["a feature without geometry, one without type, a LineTo before any MoveTo (left out)"];

#[test]
fn reads_the_edge_cases_as_the_reference() {
    for case in fixture()["cases"].as_array().unwrap() {
        let name = case["name"].as_str().unwrap();
        let layers = mvt::decode(&case_bytes(case), |_| true).unwrap();
        let same = layers.iter().map(summary).collect::<Vec<_>>() == expected(&case["layers"]);

        // A LineTo before any MoveTo starts a list in the former reader
        assert_eq!(same, !KNOWN.contains(&name), "{name}");
    }
}

#[test]
fn reads_no_malformed_tile() {
    for case in fixture()["malformed"].as_array().unwrap() {
        let name = case["name"].as_str().unwrap();

        assert!(mvt::decode(&case_bytes(case), |_| true).is_err(), "{name}");
    }
}
