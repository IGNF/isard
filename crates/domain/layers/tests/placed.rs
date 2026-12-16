//! The placed objects against the page's former jobs (`tests/fixtures/placed.json`, recorded on the TypeScript
//! workers before their port): for one tile each, the trees, the street lamps and the street furniture, the same
//! objects in the same order, their numbers within the fixture's rounding (12 significant digits)

use isard_layers::city::placed::{Placed, furniture::furniture, lamps::lamps, trees::trees};
use isard_layers::maplibre_style::Style;
use isard_layers::vector_tiles::mvt;
use isard_map::camera::tiles::TileId;
use serde_json::Value;

/// The fixture's case `name`
fn case(name: &str) -> Value {
    let text = std::fs::read_to_string(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../../tests/fixtures/placed.json"
    ))
    .expect("the placed objects' fixture");
    let fixture: Value = serde_json::from_str(&text).expect("JSON");

    fixture[name].clone()
}

/// Standard base64, padded
fn base64(text: &str) -> Vec<u8> {
    const ALPHABET: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let sextets: Vec<u32> = text
        .bytes()
        .filter(|&b| b != b'=')
        .map(|b| ALPHABET.iter().position(|&a| a == b).expect("base64") as u32)
        .collect();

    sextets
        .chunks(4)
        .flat_map(|chunk| {
            let bits = chunk
                .iter()
                .enumerate()
                .fold(0, |bits, (i, s)| bits | s << (18 - 6 * i));

            [bits >> 16, bits >> 8, bits]
                .into_iter()
                .take(chunk.len() - 1)
                .map(|b| b as u8)
        })
        .collect()
}

/// A case's tile decoded, its style layers compiled, its tile
fn inputs(case: &Value) -> (Vec<mvt::TileLayer>, Style, TileId) {
    let layers = mvt::decode(&base64(case["tile"].as_str().expect("tile")), |_| true).expect("the tile");
    let style = Style::parse(&case["layers"].to_string()).expect("the style layers");
    let work = &case["work"];
    let n = |key: &str| work[key].as_u64().expect("an integer") as u32;

    (layers, style, TileId::new(n("z") as u8, n("x"), n("y")))
}

/// The objects placed match the fixture's numbers, 6 each
fn assert_matches(found: &[Placed], case: &Value) {
    let expected: Vec<f64> = case["numbers"]
        .as_array()
        .expect("numbers")
        .iter()
        .map(|v| v.as_f64().expect("a number"))
        .collect();
    let numbers: Vec<f64> = found
        .iter()
        .flat_map(|p| [p.lon, p.lat, p.scale, p.heading, p.rank, f64::from(p.kind)])
        .collect();

    assert_eq!(numbers.len(), expected.len(), "as many objects");
    for (i, (a, b)) in numbers.iter().zip(&expected).enumerate() {
        assert!(
            (a - b).abs() <= 1e-9 * b.abs().max(1.0),
            "number {i} of object {}: {a} for {b}",
            i / 6
        );
    }
}

#[test]
fn trees_over_a_wood_thinned_as_the_page_placed_them() {
    let case = case("trees");
    let (layers, style, tile) = inputs(&case);
    let work = &case["work"];
    let spacing: Vec<f64> = work["spacing"]
        .as_array()
        .expect("spacing")
        .iter()
        .filter_map(Value::as_f64)
        .collect();
    let max = work["maxTrees"].as_u64().expect("maxTrees") as usize;

    assert_matches(&trees(&layers, &style, tile, &spacing, max), &case);
}

#[test]
fn lamps_along_the_streets_as_the_page_placed_them() {
    let case = case("lamps");
    let (layers, style, tile) = inputs(&case);
    let work = &case["work"];
    let found = lamps(
        &layers,
        &style,
        tile,
        work["spacing"].as_f64().expect("spacing"),
        work["maxLamps"].as_u64().expect("maxLamps") as usize,
    );

    assert_matches(&found, &case);
}

#[test]
fn furniture_facing_its_streets_as_the_page_placed_it() {
    let case = case("furniture");
    let (layers, _, tile) = inputs(&case);
    let found = furniture(
        &layers,
        tile,
        case["work"]["maxObjects"].as_u64().expect("maxObjects") as usize,
    );

    assert_matches(&found, &case);
}
