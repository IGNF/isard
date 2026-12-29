//! A NITF file as downloaded (`addNitf`): its images, then the first and the last block of each. Any input must give
//! pixels, none or an error, never a panic, a hang or a huge allocation.
#![no_main]

use isard_graphic_engine::formats::nitf::File;
use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    let Ok(file) = File::parse(data) else {
        return;
    };

    for image in file.images.iter().flatten().take(4) {
        for block in [0, 1, (image.blocks_per_row * image.blocks_per_column).saturating_sub(1)] {
            let _ = image.block_pixels(data, block);
        }
    }
});
