//! The shaping against the page's it replaces (`tests/fixtures/text-shaping.json`, written by
//! `bun scripts/test/text-shaping-fixture.ts` from the legacy `glyphs.ts` `shape`): every case's quads, ink box and
//! layout box, with the same glyph metrics (`tests/fixtures/glyphs.json`) at the same places in the atlas.

use isard_graphic_engine::scene::text::{Anchor, Placed, TextLayout, TextPart, shape};
use serde_json::Value;
use std::collections::HashMap;
use std::path::Path;

/// Pixels the Rust shaping may differ by (f32 against the page's f64)
const TOLERANCE: f64 = 1e-3;

fn read(name: &str) -> Value {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../../tests/fixtures")
        .join(name);
    let text = std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));

    serde_json::from_str(&text).expect("JSON")
}

fn number(v: &Value) -> f64 {
    v.as_f64().expect("a number")
}

/// The fonts' glyphs by code point, each at its place in the atlas as the fixture's script places them
fn fonts(atlas: &Value) -> HashMap<String, HashMap<u32, Placed>> {
    let (row, cell) = (
        atlas["row"].as_u64().expect("row") as usize,
        number(&atlas["cell"]) as u32,
    );
    let names = ["Noto Sans Regular", "Source Sans Pro Regular"];
    let glyphs = read("glyphs.json");

    names
        .iter()
        .zip(glyphs["ranges"].as_array().expect("ranges"))
        .map(|(name, range)| {
            let font = range["glyphs"]
                .as_array()
                .expect("glyphs")
                .iter()
                .enumerate()
                .map(|(i, g)| {
                    let int = |key: &str| number(&g[key]) as i64;
                    let (width, height) = (int("width") as u32, int("height") as u32);
                    let at = (width > 0 && height > 0).then(|| ((i % row) as u32 * cell, (i / row) as u32 * cell));

                    (
                        int("id") as u32,
                        Placed {
                            width,
                            height,
                            left: int("left") as i32,
                            top: int("top") as i32,
                            advance: int("advance") as u32,
                            at,
                        },
                    )
                })
                .collect();

            ((*name).to_owned(), font)
        })
        .collect()
}

fn close(name: &str, what: &str, got: &[f32], expected: &[Value]) {
    assert_eq!(got.len(), expected.len(), "{name}: {what}");
    for (g, e) in got.iter().zip(expected) {
        assert!(
            (f64::from(*g) - number(e)).abs() < TOLERANCE,
            "{name}: {what} {got:?} against {expected:?}"
        );
    }
}

#[test]
fn texts_are_shaped_as_the_page_shaped_them() {
    let fixture = read("text-shaping.json");
    let fonts = fonts(&fixture["atlas"]);

    for case in fixture["cases"].as_array().expect("cases") {
        let name = case["name"].as_str().expect("name");
        let font = case["font"].as_str().expect("font");
        let parts: Vec<TextPart<'_, &str>> = case["parts"]
            .as_array()
            .expect("parts")
            .iter()
            .map(|p| TextPart {
                text: p["text"].as_str().expect("text"),
                scale: p["scale"].as_f64().unwrap_or(1.0),
                font: p["font"].as_str().unwrap_or(font),
            })
            .collect();
        let offset = &case["offset"];
        let layout = TextLayout {
            size: number(&case["size"]),
            max_width: number(&case["maxWidth"]),
            line_height: number(&case["lineHeight"]),
            anchor: Anchor::from_name(case["anchor"].as_str().expect("anchor")),
            offset: [number(&offset[0]), number(&offset[1])],
        };
        let glyph = |font: &str, c: char| fonts.get(font).and_then(|f| f.get(&u32::from(c))).copied();
        let expected = case["quads"].as_array().expect("quads");

        let Some(shaped) = shape(&parts, glyph, &layout) else {
            assert!(expected.is_empty(), "{name}: not shaped");
            continue;
        };

        assert_eq!(shaped.quads.len(), expected.len(), "{name}: quads");
        for (quad, page) in shaped.quads.iter().zip(expected) {
            // The page's quad is the shaping's but the label in front and the turn at the end
            close(name, "quad", &quad[1..10], page.as_array().expect("quad"));
        }
        close(name, "ink box", &shaped.bounds, case["box"].as_array().expect("box"));
        close(
            name,
            "layout box",
            &shaped.layout,
            case["layout"].as_array().expect("layout"),
        );
    }
}
