//! The icon layout against the page's it replaces (`tests/fixtures/icon-layout.json`, written by
//! `bun scripts/test/icon-layout-fixture.ts` from the legacy `icons.ts` `layoutIcon`): every case's quads and box.

use isard_graphic_engine::scene::text::{Anchor, IconFit, IconImage, IconLayout, layout_icon};
use serde_json::Value;
use std::path::Path;

fn read() -> Value {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../tests/fixtures/icon-layout.json");
    let text = std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));

    serde_json::from_str(&text).expect("JSON")
}

fn numbers(v: &Value) -> Vec<f64> {
    v.as_array()
        .map(|a| a.iter().map(|n| n.as_f64().expect("a number")).collect())
        .unwrap_or_default()
}

fn pairs(v: &Value) -> Vec<[f64; 2]> {
    v.as_array()
        .map(|a| {
            a.iter()
                .map(|p| {
                    let n = numbers(p);

                    [n[0], n[1]]
                })
                .collect()
        })
        .unwrap_or_default()
}

fn icon(v: &Value) -> IconImage {
    IconImage {
        at: [v["x"].as_f64().expect("x"), v["y"].as_f64().expect("y")],
        width: v["width"].as_f64().expect("width"),
        height: v["height"].as_f64().expect("height"),
        pixel_ratio: v["pixelRatio"].as_f64().expect("pixelRatio"),
        sdf: v["sdf"].as_bool().expect("sdf"),
        stretch_x: pairs(&v["stretchX"]),
        stretch_y: pairs(&v["stretchY"]),
        content: v["content"].as_array().map(|_| {
            let c = numbers(&v["content"]);

            [c[0], c[1], c[2], c[3]]
        }),
    }
}

fn layout(v: &Value) -> IconLayout {
    let offset = numbers(&v["offset"]);
    let padding = numbers(&v["padding"]);

    IconLayout {
        size: v["size"].as_f64().expect("size"),
        anchor: Anchor::from_name(v["anchor"].as_str().expect("anchor")),
        offset: [offset[0], offset[1]],
        rotate: v["rotate"].as_f64().expect("rotate"),
        fit: IconFit::from_name(v["fit"].as_str().expect("fit")),
        padding: [padding[0], padding[1], padding[2], padding[3]],
        text: v["text"].as_array().map(|_| {
            let t = numbers(&v["text"]);

            [t[0] as f32, t[1] as f32, t[2] as f32, t[3] as f32]
        }),
    }
}

fn close(name: &str, what: &str, rust: &[f64], page: &[f64], tolerance: f64) {
    assert_eq!(rust.len(), page.len(), "{name}: {what} length");
    for (r, p) in rust.iter().zip(page) {
        assert!((r - p).abs() <= tolerance, "{name}: {what} {rust:?} against {page:?}");
    }
}

#[test]
fn icons_are_laid_out_as_the_page_laid_them_out() {
    let fixture = read();
    let tolerance = fixture["tolerance"].as_f64().expect("tolerance");
    let cases = fixture["cases"].as_array().expect("cases");

    assert!(cases.len() > 15);
    for case in cases {
        let name = case["name"].as_str().expect("name");
        let laid = layout_icon(&icon(&case["icon"]), &layout(&case["options"]));
        let page_quads = case["quads"].as_array().expect("quads");
        let (quads, bounds) = laid.map_or((Vec::new(), vec![0.0; 4]), |l| {
            (l.quads, l.bounds.iter().map(|&b| f64::from(b)).collect())
        });

        assert_eq!(quads.len(), page_quads.len(), "{name}: quads");
        for (quad, page) in quads.iter().zip(page_quads) {
            // The Rust quad starts with its label, the page's does not
            let rust: Vec<f64> = quad[1..].iter().map(|&q| f64::from(q)).collect();

            close(name, "quad", &rust, &numbers(page), tolerance);
        }
        close(name, "box", &bounds, &numbers(&case["box"]), tolerance);
    }
}
