//! `formats::tiff` against the `tiff` crate: every tile of every directory of the fixtures (`tests/fixtures/cog`, made
//! by GDAL: LZW with horizontal differencing, Deflate with the floating point predictor, of one band and of two, a big-endian `BigTIFF` of
//! signed integers) gives the samples the `tiff` crate decodes, exactly. The JPEG fixture's tiles are images for the
//! platform's decoder, not compared here.

#![expect(clippy::float_cmp, reason = "a sample is the file's number, exactly")]

use isard_graphic_engine::formats::bytes::ReadBytes;
use isard_graphic_engine::formats::tiff::{self, Samples};
use std::io::Cursor;
use std::task::{Context, Poll, Waker};
use tiff_reference::decoder::{Decoder, DecodingResult};

/// A file in memory
struct Memory(Vec<u8>);

impl ReadBytes for Memory {
    #[expect(clippy::unused_async_trait_impl, reason = "answered at once")]
    async fn read_bytes(&self, offset: u64, length: u64) -> Result<Vec<u8>, String> {
        let start = (offset as usize).min(self.0.len());
        let end = (start + length as usize).min(self.0.len());

        Ok(self.0[start..end].to_vec())
    }
}

/// The reference's samples as numbers
fn reference_numbers(decoded: DecodingResult) -> Vec<f64> {
    match decoded {
        DecodingResult::U8(v) => v.into_iter().map(f64::from).collect(),
        DecodingResult::I8(v) => v.into_iter().map(f64::from).collect(),
        DecodingResult::U16(v) => v.into_iter().map(f64::from).collect(),
        DecodingResult::I16(v) => v.into_iter().map(f64::from).collect(),
        DecodingResult::U32(v) => v.into_iter().map(f64::from).collect(),
        DecodingResult::I32(v) => v.into_iter().map(f64::from).collect(),
        DecodingResult::F32(v) => v.into_iter().map(f64::from).collect(),
        DecodingResult::F64(v) => v,
        other => panic!("a fixture of samples the reader does not read: {other:?}"),
    }
}

/// How many tiles of `name` were compared, each equal to the reference's
fn compared(name: &str) -> usize {
    let path = format!("{}/../../../tests/fixtures/cog/{name}.tif", env!("CARGO_MANIFEST_DIR"));
    let file = std::fs::read(&path).unwrap_or_else(|error| panic!("{path}: {error}"));
    let memory = Memory(file.clone());
    let read = std::pin::pin!(tiff::read(&memory));
    let Poll::Ready(Ok(ours)) = read.poll(&mut Context::from_waker(Waker::noop())) else {
        panic!("{name}: not read");
    };
    let mut reference = Decoder::new(Cursor::new(file)).expect("the reference opens it");
    let mut tiles_compared = 0;

    for (i, directory) in ours.directories.iter().enumerate() {
        let Some(tiles) = directory.tiles() else { continue };
        let decoding = directory.decoding(ours.little).expect("a decoding read");
        let (across, down) = tiles.across();
        let (tile_width, tile_height) = (tiles.tile.0 as usize, tiles.tile.1 as usize);

        reference.seek_to_image(i).expect("the reference has the directory");
        for index in 0..across * down {
            let ((offset, length), within) = tiles
                .tile(index % across, index / across)
                .expect("the fixtures leave no tile out");
            let bytes = &memory.0[offset as usize..(offset + length) as usize];
            let samples = decoding
                .samples(bytes, tile_width, tile_height)
                .expect("a tile decoded");
            let expected = reference_numbers(reference.read_chunk(index).expect("the reference decodes the tile"));
            // The reference gives a tile's pixels within the image only
            let (width, height) = (within.0 as usize, within.1 as usize);

            assert_eq!(expected.len(), width * height * decoding.samples, "{name} {i} {index}");
            assert_eq!(samples.len(), tile_width * tile_height * decoding.samples);
            for row in 0..height {
                for k in 0..width * decoding.samples {
                    let ours = samples.get(row * tile_width * decoding.samples + k);
                    let theirs = expected[row * width * decoding.samples + k];

                    assert!(
                        ours == theirs || (ours.is_nan() && theirs.is_nan()),
                        "{name}, directory {i}, tile {index}, row {row}, sample {k}: {ours} is not {theirs}"
                    );
                }
            }
            assert!(!matches!(samples, Samples::F64(_)), "no fixture of doubles");
            tiles_compared += 1;
        }
    }

    tiles_compared
}

#[test]
fn every_tile_of_the_fixtures_decodes_as_the_tiff_crate_does() {
    // 300 × 200 pixels in tiles of 128 (3 × 2), and but for the last an overview of 150 × 100 (2 × 1)
    for (name, tiles) in [
        ("rgb-lzw", 8),
        ("dem-deflate", 8),
        ("dem-point", 8),
        ("two-floats", 8),
        ("int16-big", 6),
    ] {
        assert_eq!(compared(name), tiles, "{name}");
    }
}
