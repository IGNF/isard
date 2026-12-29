//! A SOG file of Gaussian splats as downloaded (`addSplats`): its zip, its `meta.json` and its lossless WebP images read
//! by `sog::decode`. Any input must give splats or an error, never a panic, a hang or a huge allocation.
#![no_main]

use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    let _ = isard_graphic_engine::formats::sog::decode(data);
});
