//! A KTX2 image of a tile or a model as downloaded: transcoded to BC7, ETC and uncompressed pixels. Any input must give
//! an image or an error, never a panic, a hang or a huge allocation.
#![no_main]

use isard_graphic_engine::formats::ktx2::{Formats, transcode};
use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    let none = Formats::default();

    for formats in [none, Formats { bptc: true, ..none }, Formats { etc: true, ..none }] {
        let _ = transcode(data, formats);
    }
});
