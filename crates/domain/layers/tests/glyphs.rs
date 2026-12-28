//! The glyph ranges' reader against the reference, through its public API: two ranges the visual tests recorded, read
//! by `pbf` with `MapLibre`'s glyph schema into `tests/fixtures/glyphs.json` (`bun scripts/test/glyphs-fixture.ts`).
//! Every glyph's metrics and the FNV-1a hash of its bitmap; a code point given twice keeps its last glyph.

use isard_layers::labels::glyphs;
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::io::Read as _;

#[test]
fn the_page_s_fonts_are_the_same() {
    // The page fetches the glyph files itself: its URL and its default font are written there too
    let page =
        std::fs::read_to_string(format!("{ROOT}/packages/typescript/src/cartography/glyphs.ts")).expect("a file");

    for (name, value) in [
        ("GLYPHS_URL", glyphs::GLYPHS_URL),
        ("DEFAULT_FONT", isard_layers::labels::candidates::DEFAULT_FONT),
    ] {
        assert!(page.contains(&format!("export const {name} = '{value}';")), "{name}");
    }
}

const ROOT: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../..");

fn fnv(bytes: &[u8]) -> u32 {
    bytes
        .iter()
        .fold(0x811c_9dc5, |h: u32, &b| (h ^ u32::from(b)).wrapping_mul(0x0100_0193))
}

#[test]
fn glyph_ranges_read_as_maplibre_reads_them() {
    let fixture: Value =
        serde_json::from_str(&std::fs::read_to_string(format!("{ROOT}/tests/fixtures/glyphs.json")).unwrap()).unwrap();

    for range in fixture["ranges"].as_array().unwrap() {
        let file = std::fs::File::open(format!("{ROOT}/{}", range["file"].as_str().unwrap())).unwrap();
        let mut bytes = Vec::new();

        flate2::read::GzDecoder::new(file).read_to_end(&mut bytes).unwrap();

        // By code point, the last glyph of each kept
        let read: BTreeMap<u32, Value> = glyphs::read(&bytes)
            .unwrap()
            .into_iter()
            .map(|g| {
                let summary = json!({
                    "id": g.id, "width": g.width, "height": g.height, "left": g.left, "top": g.top,
                    "advance": g.advance, "bitmap": g.bitmap.len(), "hash": fnv(&g.bitmap),
                });

                (g.id, summary)
            })
            .collect();
        let expected: BTreeMap<u32, Value> = range["glyphs"]
            .as_array()
            .unwrap()
            .iter()
            .map(|g| (u32::try_from(g["id"].as_u64().unwrap()).unwrap(), g.clone()))
            .collect();

        assert_eq!(read, expected, "{}", range["url"]);
    }
}
