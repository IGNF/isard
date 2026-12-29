//! A GeoTIFF as downloaded (`addRaster`): its head, then the first tile of each of its images decoded. Any input must
//! give samples or an error, never a panic, a hang or a huge allocation.
#![no_main]

use isard_graphic_engine::formats::bytes::ReadBytes;
use isard_graphic_engine::formats::tiff;
use libfuzzer_sys::fuzz_target;
use std::pin::pin;
use std::task::{Context, Poll, Waker};

/// The file in memory
struct Bytes<'a>(&'a [u8]);

impl ReadBytes for Bytes<'_> {
    async fn read_bytes(&self, offset: u64, length: u64) -> Result<Vec<u8>, String> {
        let start = (offset as usize).min(self.0.len());
        let end = start.saturating_add(length as usize).min(self.0.len());

        Ok(self.0[start..end].to_vec())
    }
}

fuzz_target!(|data: &[u8]| {
    // In memory, a read waits on nothing
    let Poll::Ready(Ok(file)) = pin!(tiff::read(&Bytes(data))).poll(&mut Context::from_waker(Waker::noop())) else {
        return;
    };

    for image in file.directories.iter().take(4) {
        let (Some(tiles), Ok(decoding)) = (image.tiles(), image.decoding(file.little)) else {
            continue;
        };
        let Some(((offset, length), _)) = tiles.tile(0, 0) else {
            continue;
        };
        let start = (offset as usize).min(data.len());
        let tile = &data[start..start.saturating_add(length as usize).min(data.len())];
        let _ = decoding.samples(tile, tiles.tile.0 as usize, tiles.tile.1 as usize);
        let _ = decoding.encoded_image(tile);
    }
});
