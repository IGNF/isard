//! Bytes from the network as a native application reads them: a Mapbox Vector Tile (`data::mvt::decode`), every
//! property of every feature read back, and a glyph range (`cartography::glyphs::read`). Errors are fine, panics are not.
#![no_main]

use isard_core::cartography::glyphs;
use isard_core::data::mvt;
use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    if let Ok(layers) = mvt::decode(data, |_| true) {
        for layer in &layers {
            for feature in &layer.features {
                assert!(layer.properties(feature).count() <= data.len(), "more properties than bytes");
            }
        }
    }
    let _ = glyphs::read(data);
});
