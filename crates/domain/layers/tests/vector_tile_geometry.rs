//! A vector tile's geometry against its characterization (`tests/fixtures/vector-tile-geometry.json`, recorded once
//! from the former cut, the basemap worker's TypeScript, and the former tessellation, which this task replaced, at main
//! 228724bc; the recorder's text is in the description of the pull request that ported the cut): every array the
//! engine is given, its length, a hash of its bytes (FNV-1a, as
//! `packages/typescript/test/decoding/vector-tile-geometry-fingerprint.ts` computes it) and its sum. Bit for bit: the
//! cut, the clip, the simplification and the Mercator arithmetic are the former ones, in the same order.
//!
//! One difference, stated (`STATED`): the metres per Mercator unit the roofs are built with come from `isard-geodesy`
//! (the WGS 84 equator, 2π × 6,378,137 m = 40,075,016.6856 m) where the former cut wrote 40,075,016.686 m, a relative
//! 1.1e-11: a few generated roofs fall the other side of a threshold (a slope built or not), so the blocks of the case
//! with generated roofs are compared by their numbers and sums within a thousandth.

use isard_layers::city::RoofMode;
use isard_layers::maplibre_style::Style;
use isard_layers::vector_tiles::prepare::prepare;
use isard_layers::vector_tiles::styles::TileAt;
use serde_json::{Value as Json, json};
use std::io::Read as _;

fn root() -> String {
    format!("{}/../../..", env!("CARGO_MANIFEST_DIR"))
}

fn gunzipped(file: &str) -> Vec<u8> {
    let raw = std::fs::read(format!("{}/{file}", root())).expect("a recording");
    let mut out = Vec::new();

    flate2::read::GzDecoder::new(raw.as_slice())
        .read_to_end(&mut out)
        .expect("gzipped");

    out
}

/// Numbers whose bytes and sum are fingerprinted
trait Number: Copy {
    fn bytes(self) -> Vec<u8>;
    fn value(self) -> f64;
}

macro_rules! number {
    ($($t:ty),*) => {$(
        impl Number for $t {
            fn bytes(self) -> Vec<u8> {
                self.to_le_bytes().to_vec()
            }

            fn value(self) -> f64 {
                f64::from(self)
            }
        }
    )*};
}

number!(f64, f32, u32, u16, u8);

/// An array's length, the FNV-1a hash of its bytes and the sum of its numbers (those that are not numbers left out)
fn fingerprint<T: Number>(array: &[T]) -> Json {
    let mut hash: u32 = 0x811c_9dc5;
    let mut sum = 0.0;

    for &v in array {
        for byte in v.bytes() {
            hash = (hash ^ u32::from(byte)).wrapping_mul(0x0100_0193);
        }
        if !v.value().is_nan() {
            sum += v.value();
        }
    }

    json!({ "length": array.len(), "hash": format!("{hash:08x}"), "sum": sum })
}

/// The arrays allowed to differ a little, and in which cases (see the module)
const STATED: [(&str, &str); 3] = [
    ("roofs generated", "blocks"),
    ("roofs generated", "blockIndices"),
    ("roofs generated", "blockRanges"),
];

/// Whether two fingerprints are within a thousandth in their length and sum
fn near(a: &Json, b: &Json) -> bool {
    let close = |key: &str| {
        let (a, b) = (a[key].as_f64().unwrap_or(f64::NAN), b[key].as_f64().unwrap_or(f64::NAN));

        (a - b).abs() <= 1e-3 * a.abs().max(b.abs())
    };

    close("length") && close("sum")
}

/// Whether two values are the same, numbers by their value (JavaScript writes a whole float as an integer)
fn same(a: &Json, b: &Json) -> bool {
    match (a, b) {
        (Json::Number(a), Json::Number(b)) => a.as_f64() == b.as_f64(),
        (Json::Array(a), Json::Array(b)) => a.len() == b.len() && a.iter().zip(b).all(|(a, b)| same(a, b)),
        (Json::Object(a), Json::Object(b)) => {
            a.len() == b.len() && a.iter().all(|(k, v)| b.get(k).is_some_and(|w| same(v, w)))
        }
        _ => a == b,
    }
}

/// Pairs of first and end, flat
fn pairs(ranges: &[(u32, u32)]) -> Vec<u32> {
    ranges.iter().flat_map(|&(a, b)| [a, b]).collect()
}

#[test]
fn a_tile_s_geometry_is_the_former_cut_s() {
    let text =
        std::fs::read_to_string(format!("{}/tests/fixtures/vector-tile-geometry.json", root())).expect("fixture");
    let fixture: Json = serde_json::from_str(&text).expect("JSON");
    let level = |key: &str| fixture[key].as_u64().unwrap_or_default() as u8;
    let mut differences = Vec::new();

    for case in fixture["cases"].as_array().expect("cases") {
        let name = format!("{} {}", case["name"], case["at"]);
        let style: Json =
            serde_json::from_slice(&gunzipped(case["style"].as_str().unwrap_or_default())).expect("style");
        // The layers `vectors()` draws, numbered as its sublayers
        let drawn: Vec<&Json> = style["layers"]
            .as_array()
            .expect("layers")
            .iter()
            .filter(|l| {
                ["fill", "line", "circle", "fill-extrusion", "background"]
                    .contains(&l["type"].as_str().unwrap_or_default())
            })
            .collect();
        let style = Style::parse(&serde_json::to_string(&drawn).expect("JSON")).expect("a style");
        let bytes = gunzipped(case["tile"].as_str().unwrap_or_default());
        let [z, x, y] = [0, 1, 2].map(|i| case["at"][i].as_u64().unwrap_or_default() as u32);
        let covered: Vec<f64> = case["covered"]
            .as_array()
            .expect("covered")
            .iter()
            .filter_map(Json::as_f64)
            .collect();
        let at = TileAt {
            z: z as u8,
            x,
            y,
            source_max_zoom: level("sourceMaxZoom"),
            deepest: level("deepest"),
            covered: covered.as_chunks::<4>().0,
        };
        let roofs = match case["roofs"].as_str() {
            Some("generated") => RoofMode::Generated,
            Some("flat") => RoofMode::Flat,
            _ => RoofMode::Data,
        };
        let prism = case["prism"].as_bool().unwrap_or_default();
        let tile = prepare(&style, &bytes, at, roofs, prism).expect("a tile");
        let (fills, lines, circles, mesh) = (&tile.cut.fills, &tile.cut.lines, &tile.cut.circles, &tile.mesh);
        let geometry = json!({
            "fills.points": fingerprint(&fills.points),
            "fills.ringStart": fingerprint(&fills.ring_start),
            "fills.polygonStart": fingerprint(&fills.polygon_start),
            "fills.feature": fingerprint(&fills.feature),
            "fills.fillStart": fingerprint(&fills.fill_start),
            "fills.roofs": fingerprint(&fills.roofs),
            "fills.roofHeights": fingerprint(&fills.roof_heights),
            "fills.roofOutlines": fingerprint(&fills.roof_outlines),
            "fills.roofOutlineStart": fingerprint(&fills.roof_outline_start),
            "lines.points": fingerprint(&lines.points),
            "lines.start": fingerprint(&lines.start),
            "lines.feature": fingerprint(&lines.feature),
            "lines.lineStart": fingerprint(&lines.line_start),
            "circles.points": fingerprint(&circles.points),
            "circles.feature": fingerprint(&circles.feature),
            "circles.circleStart": fingerprint(&circles.circle_start),
            "tile": tile.cut.tile,
            "sublayer": fingerprint(&tile.cut.sublayer),
            "styles": fingerprint(&tile.styled.styles.to_floats()),
        });
        let fill_ranges: Vec<u32> = mesh
            .fill_ranges
            .iter()
            .flat_map(|&[(a, b), (c, d)]| [a, b, c, d])
            .collect();
        let bytes_of = |b: &[u8]| fingerprint(b);
        let mesh = json!({
            "vertices": bytes_of(bytemuck::cast_slice(&mesh.vertices)),
            "indices": fingerprint(&mesh.indices),
            "fillRanges": fingerprint(&fill_ranges),
            "prism": mesh.prism,
            "pieces": bytes_of(bytemuck::cast_slice(&mesh.pieces)),
            "lineTable": fingerprint(&mesh.line_table),
            "lineRanges": fingerprint(&pairs(&mesh.line_ranges)),
            "blocks": bytes_of(bytemuck::cast_slice(&mesh.blocks)),
            "blockIndices": fingerprint(&mesh.block_indices),
            "blockRanges": fingerprint(&pairs(&mesh.block_ranges)),
            "bounds": [mesh.min.x, mesh.min.y, mesh.max.x, mesh.max.y],
        });

        for (part, got) in [("geometry", geometry), ("mesh", mesh)] {
            for (key, value) in got.as_object().expect("an object") {
                let stated = STATED.iter().any(|&(c, k)| name.contains(c) && key == k);
                let expected = &case[part][key];
                let kept = same(expected, value) || (stated && near(expected, value));

                if !kept {
                    differences.push(format!("{name} {key}: {value}, expected {}", case[part][key]));
                }
            }
        }
        // The metres per Mercator unit at the tile: the geodesy's circumference, not the former 40,075,016.686 m
        let metres = case["geometry"]["fills.roofMetres"].as_f64().unwrap_or_default();

        if (fills.roof_metres - metres).abs() > metres * 1e-10 {
            differences.push(format!("{name} roofMetres: {}, expected {metres}", fills.roof_metres));
        }
    }

    assert_eq!(differences, Vec::<String>::new());
}
