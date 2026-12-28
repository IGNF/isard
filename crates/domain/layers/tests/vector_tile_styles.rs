//! The styles of a vector tile's features against their characterization (`tests/fixtures/vector-tile-styles.json`,
//! recorded once from the TypeScript evaluation this one replaced, which `228724bc2~1` of main still holds; the script
//! that recorded it was not kept):
//! the texels the engine draws them with (`isard_graphic_engine::renderer::feature_texels`), per sublayer, as sums
//! over its features: per float, the sum, and the sum weighted by each feature's rank in the sublayer plus one (an
//! order changed shows). The tolerances are the fixture's.

use isard_graphic_engine::renderer::{FEATURE_TEXELS, PatternPlace, feature_texels_of_floats};
use isard_layers::maplibre_style::Style;
use isard_layers::maplibre_style::paint::Part;
use isard_layers::mvt;
use isard_layers::vector_tiles::styles::{TileAt, reads_geometry, source_layers, style_tile};
use serde_json::Value as Json;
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

/// The made-up place in the atlas of a tile's pattern `k`, as the fixture's script placed it
fn pattern_place(k: usize) -> PatternPlace {
    let k = k as f32;

    [k * 10.0 + 1.0, k * 10.0 + 2.0, k * 10.0 + 3.0, k * 10.0 + 4.0, k + 1.0]
}

/// The sums of a sublayer's texels, as the fixture holds them
#[derive(Default)]
struct Sums {
    features: u64,
    /// The sum of the ranks (one past each feature's place in the sublayer)
    ranks: f64,
    sum: Vec<f64>,
    weighted: Vec<f64>,
    /// Its fills' outlines: their number and the sum of their ranks
    outlines: (f64, f64),
}

/// Floats of the texels a color is in (0: its color, 6: its second color)
const COLOR_FLOATS: [usize; 8] = [0, 1, 2, 3, 24, 25, 26, 27];
/// Floats of the texel of the zooms of a line's second values (its offset), which the former evaluation left at 0 for
/// a fill's outline (an offset of 0 at each zoom: drawn alike)
const OFFSET_ZOOM_FLOATS: std::ops::Range<usize> = 12..16;

fn sublayer_sums(texels: &[[f32; 4]], features: &[(u16, bool)]) -> std::collections::BTreeMap<u16, Sums> {
    let floats = FEATURE_TEXELS * 4;
    let mut out = std::collections::BTreeMap::<u16, Sums>::new();

    for (f, &(s, outline)) in features.iter().enumerate() {
        let sums = out.entry(s).or_insert_with(|| Sums {
            sum: vec![0.0; floats],
            weighted: vec![0.0; floats],
            ..Sums::default()
        });
        let rank = (sums.features + 1) as f64;

        for (k, &v) in texels[f * FEATURE_TEXELS..(f + 1) * FEATURE_TEXELS]
            .as_flattened()
            .iter()
            .enumerate()
        {
            sums.sum[k] += f64::from(v);
            sums.weighted[k] += rank * f64::from(v);
        }
        if outline {
            sums.outlines.0 += 1.0;
            sums.outlines.1 += rank;
        }
        sums.features += 1;
        sums.ranks += rank;
    }

    out
}

/// Where a case's tile is, and the levels of the fixture
fn tile_at<'a>(fixture: &Json, case: &Json) -> TileAt<'a> {
    let at: Vec<u32> = case["at"]
        .as_array()
        .expect("where")
        .iter()
        .map(|v| v.as_u64().unwrap_or_default() as u32)
        .collect();

    TileAt {
        z: at[0] as u8,
        x: at[1],
        y: at[2],
        source_max_zoom: fixture["sourceMaxZoom"].as_u64().unwrap_or_default() as u8,
        deepest: fixture["deepest"].as_u64().unwrap_or_default() as u8,
        covered: &[],
    }
}

#[test]
fn a_tile_s_styles_give_the_texels_of_the_former_evaluation() {
    let text = std::fs::read_to_string(format!("{}/tests/fixtures/vector-tile-styles.json", root())).expect("fixture");
    let fixture: Json = serde_json::from_str(&text).expect("JSON");
    let tolerance = fixture["tolerance"].as_f64().expect("a tolerance");
    let color_tolerance = fixture["colorTolerance"].as_f64().expect("a tolerance of the colors");
    let number = |v: &Json| v.as_f64().unwrap_or(f64::NAN);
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
        let at = tile_at(&fixture, case);
        // As the vector tiles module reads it: its geometry only where the styles read it
        let layers = if reads_geometry(&style, &at) {
            mvt::decode(&bytes, source_layers(&style))
        } else {
            mvt::decode_without_geometry(&bytes, source_layers(&style))
        }
        .expect("a tile");
        let styled = style_tile(&style, &layers, at);
        let places: Vec<PatternPlace> = (0..styled.styles.patterns.len()).map(pattern_place).collect();
        // As the engine packs them on the web: from the floats the vector tiles module hands over
        let texels = feature_texels_of_floats(&styled.styles.to_floats(), &places).expect("styles");
        let features: Vec<(u16, bool)> = styled
            .features
            .iter()
            .map(|f| (f.sublayer, f.part == Part::Outline))
            .collect();
        let sums = sublayer_sums(&texels, &features);
        let zooms = styled.styles.zooms;
        let expected_patterns: Vec<&str> = case["patterns"]
            .as_array()
            .expect("patterns")
            .iter()
            .filter_map(Json::as_str)
            .collect();

        if styled.styles.patterns != expected_patterns {
            differences.push(format!("{name}: patterns {:?}", styled.styles.patterns));
        }
        for e in case["sublayers"].as_array().expect("sublayers") {
            let s = e["sublayer"].as_u64().unwrap_or_default() as u16;
            let Some(sums) = sums.get(&s) else {
                differences.push(format!("{name} sublayer {s}: none"));
                continue;
            };

            if sums.features != e["features"].as_u64().unwrap_or_default() {
                differences.push(format!(
                    "{name} sublayer {s}: {} features, expected {}",
                    sums.features, e["features"]
                ));
                continue;
            }

            let magnitude = e["magnitude"].as_array().expect("magnitudes");

            for (k, (a, w)) in sums.sum.iter().zip(&sums.weighted).enumerate() {
                let allowed = tolerance * number(&magnitude[k]).max(1.0);
                let (colors, ranks) = if COLOR_FLOATS.contains(&k) {
                    (color_tolerance * sums.features as f64, color_tolerance * sums.ranks)
                } else {
                    (0.0, 0.0)
                };
                // The outlines' zooms of their offset, now written
                let zoom = if OFFSET_ZOOM_FLOATS.contains(&k) {
                    f64::from(zooms[k - OFFSET_ZOOM_FLOATS.start])
                } else {
                    0.0
                };
                let (es, ew) = (
                    number(&e["sum"][k]) + zoom * sums.outlines.0,
                    number(&e["weighted"][k]) + zoom * sums.outlines.1,
                );

                if (a - es).abs() > allowed + colors || (w - ew).abs() > allowed + ranks {
                    differences.push(format!(
                        "{name} sublayer {s} float {k}: sum {a} (expected {es}), weighted {w} (expected {ew})"
                    ));
                }
            }
        }
        if sums.len() != case["sublayers"].as_array().map_or(0, Vec::len) {
            differences.push(format!("{name}: {} sublayers", sums.len()));
        }
    }

    assert_eq!(differences, Vec::<String>::new());
}
