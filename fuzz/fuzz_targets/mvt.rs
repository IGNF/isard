//! Bytes from the network as a native application reads them: a Mapbox Vector Tile (`vector_tiles::mvt::decode` of
//! `isard-layers`), every property and point of every feature read back, and a glyph range
//! (`cartography::glyphs::read`). Errors are fine, panics are not.
#![no_main]

use isard_core::cartography::glyphs;
use isard_layers::vector_tiles::mvt;
use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    if let Ok(layers) = mvt::decode(data, |_| true) {
        for layer in &layers {
            for feature in layer.features() {
                assert!(feature.properties().count() <= data.len(), "more properties than bytes");
                // A point takes a byte at least (a `ClosePath`'s)
                assert!(feature.geometry().map(<[_]>::len).sum::<usize>() <= data.len(), "more points than bytes");
            }
        }
    }
    let _ = glyphs::read(data);
});
