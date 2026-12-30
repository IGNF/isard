//! The NITF reader against `tests/fixtures/nitf/` (`scripts/test/nitf-fixture.py`): files GDAL wrote, one of them
//! rewritten as NITF 2.0, and what GDAL reads in them (each image's size, blocks, bands, compression and a lattice of its pixels' colors). The frame of
//! vector quantization is the exception: isard's own writer made it and its pixels were recorded once from the previous
//! implementation, so that no CADRG or CIB frame of another tool has checked the reader yet.

use isard_graphic_engine::formats::nitf::{Error, File, Image};
use serde_json::Value;

/// A file of `tests/fixtures/nitf/` (`scripts/test/nitf-fixture.py`)
fn fixture(name: &str) -> Vec<u8> {
    let path = format!("{}/../../../tests/fixtures/nitf/{name}", env!("CARGO_MANIFEST_DIR"));

    std::fs::read(&path).unwrap_or_else(|error| panic!("{path}: {error}"))
}

fn json(name: &str) -> Value {
    serde_json::from_slice(&fixture(name)).expect("a fixture is JSON")
}

/// The file of one image `bytes` with this image twice: its header counting two (`NUMI`), their lengths written twice,
/// the header 16 bytes longer (`HL`)
fn with_its_image_twice(bytes: &[u8]) -> Vec<u8> {
    let number = |at: usize, digits: usize| {
        let text = std::str::from_utf8(&bytes[at..at + digits]).expect("digits");

        text.parse::<usize>().expect("a number")
    };
    let header = number(354, 6);
    let image = &bytes[header..header + number(363, 6) + number(369, 10)];

    [
        &bytes[..354],
        format!("{:06}", header + 16).as_bytes(),
        b"002",
        &bytes[363..379],
        &bytes[363..header],
        image,
        image,
    ]
    .concat()
}

/// The pixels of `image` at the places `expected` lists (`[x, y, red, green, blue]` each) are those colors, within
/// `tolerance` a channel
fn assert_pixels(file: &str, bytes: &[u8], image: &Image, expected: &Value, tolerance: i64) {
    for pixel in expected.as_array().expect("a list of pixels") {
        let number = |i: usize| pixel[i].as_i64().expect("a number");
        let (x, y) = (number(0) as usize, number(1) as usize);
        let block = (y / image.block_height) * image.blocks_per_row + x / image.block_width;
        let pixels = image
            .block_pixels(bytes, block)
            .unwrap_or_else(|| panic!("{file}: block {block} is not read"));
        let at = ((y % image.block_height) * image.block_width + x % image.block_width) * 4;

        for channel in 0..3 {
            let (found, wanted) = (i64::from(pixels[at + channel]), number(2 + channel));

            assert!(
                (found - wanted).abs() <= tolerance,
                "{file}: pixel ({x}, {y}) channel {channel}: {found}, expected {wanted} within {tolerance}"
            );
        }
        assert_eq!(pixels[at + 3], 255, "{file}: pixel ({x}, {y}) is opaque");
    }
}

#[test]
fn images_are_read_as_gdal_reads_them() {
    let reference = json("nitf.json");

    for case in reference["cases"].as_array().expect("the fixture's cases") {
        let file = case["file"].as_str().expect("a file's name");
        let bytes = fixture(file);
        let image = &File::parse(&bytes)
            .unwrap_or_else(|error| panic!("{file}: {error}"))
            .images[0];
        let image = image.as_ref().expect("a compression read");
        let size = |key: &str| case[key].as_u64().map(|n| n as usize);

        assert_eq!(Some(image.columns), size("columns"), "{file}: columns");
        assert_eq!(Some(image.rows), size("rows"), "{file}: rows");
        assert_eq!(Some(image.bands), size("bands"), "{file}: bands");
        assert_eq!(Some(image.compression.as_str()), case["compression"].as_str(), "{file}");
        if let Some(block) = case["block"].as_array() {
            let block = [block[0].as_u64(), block[1].as_u64()];

            assert_eq!(
                [Some(image.block_width as u64), Some(image.block_height as u64)],
                block,
                "{file}: block"
            );
        }
        assert_pixels(
            file,
            &bytes,
            image,
            &case["pixels"],
            case["tolerance"].as_i64().expect("a tolerance"),
        );
    }
}

#[test]
fn a_frame_of_vector_quantization_is_read_as_the_former_reader_read_it() {
    let recorded = json("frame-pixels.json");
    let bytes = fixture("frame.ntf");
    let image = &File::parse(&bytes).expect("a NITF file").images[0];
    let image = image.as_ref().expect("a compression read");
    let corners = serde_json::to_value(image.corners).expect("corners as JSON");

    assert_eq!(corners, recorded["corners"]);
    assert!(!image.corners_at_pixel_centers);
    assert_pixels("frame.ntf", &bytes, image, &recorded["pixels"], 0);
}

#[test]
fn bytes_that_are_not_a_whole_nitf_file_are_refused() {
    let bytes = fixture("rgb.ntf");

    assert_eq!(File::parse(b"GIF89a").err(), Some(Error::NotNitf));
    assert_eq!(File::parse(&bytes[..500]).err(), Some(Error::Truncated));
    // Its header whole but its blocks cut: the image is described, its last block not read
    let cut = &bytes[..bytes.len() - 10];
    let image = &File::parse(cut).expect("the headers are whole").images[0];
    let image = image.as_ref().expect("a compression read");

    assert!(image.block_pixels(cut, 0).is_some());
    assert_eq!(image.block_pixels(cut, 5), None);
    assert_eq!(image.block_pixels(cut, 6), None);
}

#[test]
fn a_file_cut_in_its_first_image_shows_the_blocks_it_has() {
    let bytes = with_its_image_twice(&fixture("jpeg.ntf"));
    let whole = File::parse(&bytes).expect("a NITF file");
    let first = whole.images[0].as_ref().expect("an image");
    let cut = &bytes[..first.data_end - 100];
    let images = File::parse(cut).expect("the first image's headers are whole").images;

    assert_eq!(
        images[0].as_ref().expect("an image").block_pixels(cut, 0),
        first.block_pixels(&bytes, 0)
    );
    assert_eq!(images[1], Err(Error::Truncated));
}

#[test]
fn an_uncompressed_image_of_more_than_8_bits_is_an_error() {
    let mut bytes = fixture("rgb.ntf");
    let image = File::parse(&bytes).expect("a NITF file").images[0]
        .clone()
        .expect("an image");
    let sizes = format!(
        "{:04}{:04}{:04}{:04}08",
        image.blocks_per_row, image.blocks_per_column, image.block_width, image.block_height
    );
    let at = bytes
        .windows(sizes.len())
        .position(|w| w == sizes.as_bytes())
        .expect("its blocks and its bits a pixel");

    bytes[at + sizes.len() - 2..at + sizes.len()].copy_from_slice(b"16");
    assert_eq!(
        File::parse(&bytes).expect("a NITF file").images[0],
        Err(Error::BitsPerPixel(16))
    );
}

#[test]
fn an_image_of_a_compression_not_read_leaves_the_file_s_others_read() {
    let mut bytes = with_its_image_twice(&fixture("rgb.ntf"));
    // No comment, then no compression: JPEG 2000 in its place
    let at = bytes.windows(3).position(|w| w == b"0NC").expect("the compression");

    bytes[at + 1..at + 3].copy_from_slice(b"C8");

    let images = File::parse(&bytes).expect("a NITF file").images;

    assert_eq!(images[0], Err(Error::Compression("C8".to_owned())));
    assert_eq!(images.len(), 2);

    // The second one, after it: its first block as in the file of one image
    let alone = fixture("rgb.ntf");
    let first_block = |bytes: &[u8], image: &Result<Image, Error>| {
        let image = image.as_ref().expect("a compression read");

        image.block_pixels(bytes, 0).expect("a block")
    };

    assert_eq!(
        first_block(&bytes, &images[1]),
        first_block(&alone, &File::parse(&alone).expect("a NITF file").images[0])
    );
}

/// The image of three bands made one of two: two of its band descriptions (13 bytes each) are kept, and its bands are
/// laid as `mode` says
fn with_two_bands(mode: u8) -> Vec<u8> {
    let mut bytes = fixture("rgb.ntf");
    let bands = bytes.windows(4).position(|w| w == b"0NC3").expect("the compression") + 3;
    let subheader_length = 363..369;
    let length: usize = std::str::from_utf8(&bytes[subheader_length.clone()])
        .expect("digits")
        .parse()
        .expect("a length");

    bytes[bands] = b'2';
    bytes.drain(bands + 1..bands + 14);
    bytes[subheader_length].copy_from_slice(format!("{:06}", length - 13).as_bytes());
    // After the two descriptions and ISYNC
    bytes[bands + 1 + 2 * 13 + 1] = mode;

    bytes
}

#[test]
fn two_bands_one_after_the_other_are_a_block_of_each() {
    let bytes = with_two_bands(b'S');
    let image = &File::parse(&bytes).expect("a NITF file").images[0];
    let image = image.as_ref().expect("a compression read");
    let block_size = image.block_width * image.block_height;
    let first_block = image.block_offsets[0].expect("a block");
    let second_block = &bytes[first_block + block_size..first_block + 2 * block_size];
    let pixels = image.block_pixels(&bytes, 1).expect("the second block");

    assert_eq!((image.bands, image.mode.as_str()), (2, "S"));
    assert!(pixels.iter().step_by(4).eq(second_block));
}

#[test]
fn the_first_of_two_bands_is_drawn_however_they_are_laid() {
    // Where the first band's sample of a pixel is in its block, 2 samples a pixel: the
    // layouts of GDAL's `frmts/nitf/nitfimage.c`
    type SampleAt = fn(row: usize, column: usize, width: usize) -> usize;

    let layouts: [(u8, SampleAt); 3] = [
        (b'B', |row, column, width| row * width + column),
        (b'P', |row, column, width| 2 * (row * width + column)),
        (b'R', |row, column, width| 2 * row * width + column),
    ];

    for (mode, sample_at) in layouts {
        let bytes = with_two_bands(mode);
        let image = &File::parse(&bytes).expect("a NITF file").images[0];
        let image = image.as_ref().expect("a compression read");
        let block = &bytes[image.block_offsets[0].expect("a block")..];
        let width = image.block_width;
        let expected: Vec<u8> = (0..image.block_height)
            .flat_map(|row| (0..width).map(move |column| block[sample_at(row, column, width)]))
            .collect();
        let pixels = image.block_pixels(&bytes, 0).expect("the first block");
        let reds: Vec<u8> = pixels.iter().step_by(4).copied().collect();

        assert_eq!(reds, expected, "mode {}", char::from(mode));
    }
}
