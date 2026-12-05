//! What styling a vector tile's features costs (`vector_tiles::styles::style_tile`, its style compiled once), on tiles
//! and styles the visual tests recorded: a city's tile (Paris, OpenFreeMap under Liberty, PLAN IGN under its own),
//! and the world's at level 1 under Positron; and what evaluating every rule of a style's drawn layers at a frame's
//! zoom costs (`LayerRule::at`, once a frame). `cargo bench -p isard-layers --bench styles`.

use criterion::{Criterion, criterion_group, criterion_main};
use isard_layers::maplibre_style::Style;
use isard_layers::maplibre_style::json::Json;
use isard_layers::vector_tiles::mvt;
use isard_layers::vector_tiles::rules::rules;
use isard_layers::vector_tiles::styles::{TileAt, reads_geometry, source_layers, style_tile};
use std::hint::black_box;
use std::io::Read as _;

/// A case: its name, the recordings (the bodies gzipped) of the style and of the tile, and where the tile is
type Case = (&'static str, &'static str, &'static str, (u8, u32, u32));

const CASES: [Case; 3] = [
    (
        "paris-z14-liberty",
        "1ccbbe201f3da17e3387",
        "b2d19b54710781f19f62",
        (14, 8298, 5636),
    ),
    (
        "paris-z14-plan-ign",
        "ef7edac9aac7e5fdffd3",
        "89b67950a7878321de96",
        (14, 8298, 5636),
    ),
    (
        "world-z1-positron",
        "e313979dcb8dc34d5fa0",
        "1bd82b99cb537302d8b6",
        (1, 0, 0),
    ),
];

fn recording(name: &str) -> Vec<u8> {
    let path = format!(
        "{}/../../../tests/visual/fixtures/{name}.gz",
        env!("CARGO_MANIFEST_DIR")
    );
    let raw = std::fs::read(path).expect("a recording");
    let mut out = Vec::new();

    flate2::read::GzDecoder::new(raw.as_slice())
        .read_to_end(&mut out)
        .expect("gzipped");

    out
}

/// A style's layers `vectors()` draws, numbered as its sublayers, as JSON text
fn drawn_json(style: &[u8]) -> String {
    let json: serde_json::Value = serde_json::from_slice(style).expect("a style");
    let drawn: Vec<&serde_json::Value> = json["layers"]
        .as_array()
        .expect("layers")
        .iter()
        .filter(|l| {
            ["fill", "line", "circle", "fill-extrusion", "background"].contains(&l["type"].as_str().unwrap_or(""))
        })
        .collect();

    serde_json::to_string(&drawn).expect("JSON")
}

/// A style's layers `vectors()` draws, numbered as its sublayers
fn drawn_layers(style: &[u8]) -> Style {
    Style::parse(&drawn_json(style)).expect("its layers")
}

fn styling(c: &mut Criterion) {
    let mut group = c.benchmark_group("styles::style_tile");

    for (name, style, tile, (z, x, y)) in CASES {
        let style = drawn_layers(&recording(style));
        let bytes = recording(tile);
        let at = TileAt {
            z,
            x,
            y,
            source_max_zoom: 14,
            deepest: 18,
            covered: &[],
        };

        // Read as the vector tiles module reads it for its styles, then styled
        group.bench_function(name, |b| {
            b.iter(|| {
                let layers = if reads_geometry(&style, &at) {
                    mvt::decode(black_box(&bytes), source_layers(&style))
                } else {
                    mvt::decode_without_geometry(black_box(&bytes), source_layers(&style))
                }
                .expect("a tile");

                style_tile(&style, &layers, at)
            });
        });
    }
    group.finish();
}

/// Every rule of a style's drawn layers at a zoom between whole ones, as a frame evaluates them
fn rules_at_a_frame_s_zoom(c: &mut Criterion) {
    let mut group = c.benchmark_group("rules::at");

    for (name, style, _, _) in CASES {
        let drawn = Json::parse(&drawn_json(&recording(style))).expect("the style layers");
        let rules = rules(drawn.as_array().expect("an array"), &[]).expect("the rules");
        let mut at = Vec::with_capacity(rules.len());

        group.bench_function(format!("{name} ({} layers)", rules.len()), |b| {
            b.iter(|| {
                at.clear();
                at.extend(rules.iter().map(|r| r.at(black_box(14.37))));
                at.len()
            });
        });
    }
    group.finish();
}

criterion_group!(benches, styling, rules_at_a_frame_s_zoom);
criterion_main!(benches);
