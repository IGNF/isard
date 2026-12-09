//! The tile matrix sets of WMTS layers, OGC's JSON and OGC API tilesets against what the former TypeScript readers gave
//! (`tests/fixtures/tile-matrix-sets.json`, `scripts/test/tile-matrix-sets-fixture.ts`), the services module's steps
//! played as the SDK plays them.

use isard_bindings_services::{Step, map_tiles, ogc_tiles_step, ogc_tiles_urls, wmts_grid};
use isard_layers::xyz::tile_matrix_set::TileMatrixSet;
use isard_services::catalog::wmts;
use serde_json::Value;

/// The tile matrix sets' fixture, first recorded on the TypeScript readers (`scripts/test/tile-matrix-sets-fixture.ts`)
const FIXTURE: &str = include_str!("../../../tests/fixtures/tile-matrix-sets.json");

/// Where `actual` differs from `expected`, numbers within the fixture's relative tolerance
fn difference(actual: &Value, expected: &Value, tolerance: f64, at: &str) -> Option<String> {
    match (actual, expected) {
        (Value::Number(a), Value::Number(e)) => {
            let (a, e) = (a.as_f64()?, e.as_f64()?);

            ((a - e).abs() > tolerance * e.abs().max(1.0)).then(|| format!("{at}: {a}, expected {e}"))
        }
        (Value::Object(a), Value::Object(e)) => a.keys().chain(e.keys()).find_map(|k| {
            let none = Value::Null;

            difference(
                a.get(k).unwrap_or(&none),
                e.get(k).unwrap_or(&none),
                tolerance,
                &format!("{at}.{k}"),
            )
        }),
        (Value::Array(a), Value::Array(e)) if a.len() == e.len() => a
            .iter()
            .zip(e)
            .enumerate()
            .find_map(|(i, (a, e))| difference(a, e, tolerance, &format!("{at}[{i}]"))),
        _ => (actual != expected).then(|| format!("{at}: {actual}, expected {expected}")),
    }
}

/// A case's reading against what was recorded: its result, or the message of its error
fn check(case: &Value, read: Result<Value, String>, tolerance: f64) {
    match (read, case["error"].as_str()) {
        (Err(error), Some(expected)) => assert!(error.contains(expected), "{error}, expected {expected}"),
        (Ok(value), None) => {
            if let Some(d) = difference(&value, &case["expected"], tolerance, "") {
                panic!("{case}: {d}");
            }
        }
        (read, _) => panic!("{case}: {read:?}"),
    }
}

fn text(case: &Value, key: &str) -> Option<String> {
    case[key].as_str().map(str::to_owned)
}

#[test]
fn tile_matrix_sets_as_the_typescript_readers_gave_them() {
    let fixture: Value = serde_json::from_str(FIXTURE).unwrap();
    let tolerance = fixture["tolerance"].as_f64().unwrap();

    for case in fixture["wmts"].as_array().unwrap() {
        let xml = match case["capabilities"].as_str() {
            Some(file) => std::fs::read(format!("../../tests/fixtures/{file}")).unwrap(),
            None => case["xml"].as_str().unwrap().as_bytes().to_vec(),
        };
        let capabilities = wmts::read(&xml).unwrap();
        let grid = wmts_grid(
            &capabilities,
            case["layer"].as_str().unwrap(),
            case["matrixSet"].as_str(),
        );

        check(case, grid.map(|g| serde_json::to_value(g).unwrap()), tolerance);
    }
    for case in fixture["ogc"].as_array().unwrap() {
        let limits: Vec<_> = case["limits"]
            .as_array()
            .into_iter()
            .flatten()
            .map(|l| {
                let n = |k: &str| l[k].as_f64().unwrap();

                (
                    text(l, "tileMatrix").unwrap(),
                    [n("minTileCol"), n("minTileRow"), n("maxTileCol"), n("maxTileRow")],
                )
            })
            .collect();
        let set = TileMatrixSet::from_ogc_json(case["json"].as_str().unwrap().as_bytes());

        check(
            case,
            set.map(|s| serde_json::to_value(s.limited_to(&limits)).unwrap()),
            tolerance,
        );
    }
    for case in fixture["tilesets"].as_array().unwrap() {
        check(case, read_tileset_case(case), tolerance);
    }
}

/// A tileset's case played as the SDK plays it: each request answered from the case's answers, its read the next step
fn read_tileset_case(case: &Value) -> Result<Value, String> {
    let first: Value = serde_json::from_str(&ogc_tiles_urls(
        case["url"].as_str().unwrap(),
        text(case, "tileMatrixSet"),
    ))
    .unwrap();
    let (mut ask, mut carry) = (text(&first, "ask").unwrap(), text(&first, "carry").unwrap());

    loop {
        let answer = serde_json::to_vec(&case["answers"][&ask]).unwrap();
        let tiles = match ogc_tiles_step(&answer, &ask, &carry)? {
            Ok(tiles) => tiles,
            Err(Step::Ask {
                ask: next,
                carry: carried,
            }) => {
                (ask, carry) = (next, carried);
                continue;
            }
            Err(Step::Done { .. }) => unreachable!("a step to ask"),
        };

        return if case["mapTiles"].as_bool() == Some(true) {
            map_tiles(tiles, &carry).map(|m| serde_json::to_value(m).unwrap())
        } else {
            Ok(serde_json::to_value(tiles).unwrap())
        };
    }
}
