//! `xyz::cog` on files made by GDAL (`tests/fixtures/cog`): the head read into levels, a CRS and a place, the tiles
//! decoded to the pixels GDAL wrote. Their samples against the `tiff` crate: `isard-graphic-engine`'s
//! `crates/technique/graphic-engine/tests/tiff_reference.rs`; read by range requests: `tests/archives.rs`.

use isard_graphic_engine::formats::bytes::ReadBytes;
use isard_graphic_engine::formats::tiff::Samples;
use isard_layers::xyz::cog::{Cog, Colors};
use std::task::{Context, Poll, Waker};

/// A fixture (`tests/fixtures/cog`, made by GDAL): 300 × 200 pixels in tiles of 128, an overview each but
/// `int16-big`. `rgb-*`: red the column, green the row, blue their sum (bytes, Lambert-93, 10 m); `dem-*`: the
/// column plus 500 times the row plus 0.25 (floats, no data -9999 in the first 10 × 10, longitudes and latitudes
/// from 6° E, 46° N, 0.001° by 0.0005°); `int16-big`: the column less 3 times the row (big-endian `BigTIFF`, UTM
/// 31N, 20 m). `palette`, written by hand from TIFF 6.0: 32 × 32 pixels in tiles of 16, the column as the index of a color (red 200 less the index, green
/// three times it, blue 7)
struct File(Vec<u8>);

impl File {
    fn named(name: &str) -> Self {
        let path = format!("{}/../../../tests/fixtures/cog/{name}.tif", env!("CARGO_MANIFEST_DIR"));

        Self(std::fs::read(&path).unwrap_or_else(|error| panic!("{path}: {error}")))
    }

    /// The first sample of pixel (`col`, `row`) of the full image and sample `sample`, from the tile it is in
    fn pixel(&self, cog: &Cog, col: u32, row: u32, sample: usize) -> f64 {
        let level = &cog.levels[0];
        let (tile_col, tile_row) = (col / level.tile.0, row / level.tile.1);
        let ((offset, length), _) = level.tile(tile_col, tile_row).expect("a tile there");
        let bytes = &self.0[offset as usize..(offset + length) as usize];
        let samples = cog
            .decoding
            .samples(bytes, level.tile.0 as usize, level.tile.1 as usize)
            .expect("a tile decoded");
        let at = ((row % level.tile.1) * level.tile.0 + col % level.tile.0) as usize;

        samples.get(at * cog.decoding.samples + sample)
    }
}

impl ReadBytes for File {
    #[expect(clippy::unused_async_trait_impl, reason = "answered at once")]
    async fn read_bytes(&self, offset: u64, length: u64) -> Result<Vec<u8>, String> {
        let start = (offset as usize).min(self.0.len());
        let end = (start + length as usize).min(self.0.len());

        Ok(self.0[start..end].to_vec())
    }
}

fn cog(file: &File) -> Cog {
    read(file).expect("a COG")
}

fn read(file: &File) -> Result<Cog, String> {
    let read = std::pin::pin!(Cog::read(file));

    match read.poll(&mut Context::from_waker(Waker::noop())) {
        Poll::Ready(cog) => cog,
        Poll::Pending => panic!("a read in memory never waits"),
    }
}

#[test]
fn the_head_gives_the_levels_the_crs_and_the_place() {
    let rgb = cog(&File::named("rgb-lzw"));

    assert_eq!(rgb.epsg, Some(2154));
    assert_eq!((rgb.origin, rgb.resolution), ([650_000.0, 6_865_000.0], [10.0, 10.0]));
    assert_eq!(rgb.extent(), [650_000.0, 6_863_000.0, 653_000.0, 6_865_000.0]);
    assert_eq!(
        rgb.levels.iter().map(|l| (l.size, l.tile)).collect::<Vec<_>>(),
        [((300, 200), (128, 128)), ((150, 100), (128, 128))]
    );
    assert!(!rgb.takes_colors());

    let matrices = rgb.matrices();

    assert_eq!((matrices[1].id.as_str(), matrices[1].resolution), ("1", 20.0));
    assert_eq!((matrices[0].matrix_width, matrices[0].matrix_height), (3.0, 2.0));

    // Longitudes and latitudes, the pixels not square
    let dem = cog(&File::named("dem-deflate"));
    let point = cog(&File::named("dem-point"));

    assert_eq!((dem.epsg, dem.no_data), (Some(4326), Some(-9999.0)));
    assert_eq!(dem.resolution, [0.001, 0.0005]);
    assert!(dem.takes_colors());
    // GDAL wrote the same place for both: the point's coordinates half a pixel in, brought back to the corner
    assert!((point.origin[0] - dem.origin[0]).abs() < 1e-9 && (point.origin[1] - dem.origin[1]).abs() < 1e-9);
    assert!(
        (dem.origin[0] - 6.0).abs() < 1e-9 && (dem.origin[1] - 46.0).abs() < 1e-9,
        "{:?}",
        dem.origin
    );

    // A big-endian BigTIFF
    let int16 = cog(&File::named("int16-big"));

    assert_eq!((int16.epsg, int16.resolution), (Some(32631), [20.0, 20.0]));
}

#[test]
fn a_striped_image_with_tiled_overviews_is_refused() {
    let mut file = File::named("rgb-lzw");
    // The full image's tile width set to 0, as if it had none: the first field 322 (a short, little-endian)
    let field = [322u16.to_le_bytes(), 3u16.to_le_bytes()].concat();
    let at = file
        .0
        .windows(4)
        .position(|bytes| bytes == field)
        .expect("a tile width");

    file.0[at + 8..at + 12].fill(0);

    assert_eq!(
        read(&file).unwrap_err(),
        "a TIFF that is not tiled: made a COG by `gdal_translate -of COG in.tif out.tif`"
    );
}

#[test]
fn an_image_without_a_pixel_or_without_a_place_is_refused() {
    // The full image's width set to 0: the first field 256 (a short, little-endian)
    let mut empty = File::named("rgb-lzw");
    let field = [256u16.to_le_bytes(), 3u16.to_le_bytes()].concat();
    let at = empty
        .0
        .windows(4)
        .position(|bytes| bytes == field)
        .expect("a width");

    empty.0[at + 8..at + 12].fill(0);
    assert_eq!(
        read(&empty).err().as_deref(),
        Some("a TIFF whose image has no width or no height")
    );

    // The width of its pixels, 10 m as their height, set to 0, then to not a number
    for width in [0.0, f64::NAN] {
        let mut flat = File::named("rgb-lzw");
        let scale = [10f64.to_le_bytes(), 10f64.to_le_bytes()].concat();
        let at = flat
            .0
            .windows(16)
            .position(|bytes| bytes == scale)
            .expect("a pixel scale");

        flat.0[at..at + 8].copy_from_slice(&width.to_le_bytes());

        let error = read(&flat).expect_err("no place");

        assert!(error.contains("have no place"), "{error}");
    }
}

#[test]
fn the_tiles_decode_to_the_pixels_gdal_wrote() {
    let file = File::named("rgb-lzw");
    let rgb = cog(&file);

    assert_eq!(
        [0, 1, 2].map(|sample| file.pixel(&rgb, 200, 150, sample)),
        [200.0, 150.0, f64::from((200 + 150) % 256)]
    );

    let file = File::named("dem-deflate");
    let dem = cog(&file);

    assert_eq!(file.pixel(&dem, 290, 190, 0), 290.0 + 500.0 * 190.0 + 0.25);
    assert_eq!(file.pixel(&dem, 3, 3, 0), -9999.0);

    // The floating point predictor of two bands: the second the first's opposite over 8
    let file = File::named("two-floats");
    let two = cog(&file);
    let first = 290.0 + 500.0 * 190.0 + 0.25;

    assert_eq!(
        [0, 1].map(|sample| file.pixel(&two, 290, 190, sample)),
        [first, -first / 8.0]
    );

    let file = File::named("int16-big");
    let int16 = cog(&file);

    assert_eq!(file.pixel(&int16, 250, 199, 0), 250.0 - 3.0 * 199.0);
}

#[test]
fn a_tile_at_the_edge_keeps_its_pixels_within_the_image() {
    let file = File::named("dem-deflate");
    let dem = cog(&file);
    let level = &dem.levels[0];
    // The last tile: 300 - 2 × 128 = 44 pixels across, 200 - 128 = 72 down
    let ((offset, length), within) = level.tile(2, 1).expect("the last tile");
    let samples = dem
        .decoding
        .samples(&file.0[offset as usize..(offset + length) as usize], 128, 128)
        .expect("decoded");
    let values = dem.values(&samples, level.tile, within);
    let grey = Colors {
        rgba: (0..=255u8).flat_map(|v| [v, v, v, 255]).collect(),
        min: 0.0,
        max: 100_000.0,
    };
    let rgba = dem.rgba(&samples, level.tile, within, Some(&grey));

    assert_eq!(within, (44, 72));
    assert_eq!(values.len(), 44 * 72);
    assert_eq!(values[43 + 71 * 44], 299.0 + 500.0 * 199.0 + 0.25);
    assert_eq!(rgba.len(), 44 * 72 * 4);
    // 299 + 500 × 199 + 0.25 of 100 000, in 255 steps
    assert_eq!(rgba[rgba.len() - 4..], [254, 254, 254, 255]);

    // No data is NaN, and transparent
    let ((offset, length), within) = level.tile(0, 0).expect("the first tile");
    let samples = dem
        .decoding
        .samples(&file.0[offset as usize..(offset + length) as usize], 128, 128)
        .expect("decoded");

    assert!(dem.values(&samples, level.tile, within)[0].is_nan());
    assert_eq!(dem.rgba(&samples, level.tile, within, Some(&grey))[..4], [0, 0, 0, 0]);
}

#[test]
fn a_no_data_of_floats_is_the_float_nearest_its_text() {
    // GDAL writes the value in decimal: -0.1 is no float, the pixels hold the nearest one
    let mut file = File::named("dem-deflate");
    let at = file.0.windows(6).position(|w| w == b"-9999\0").expect("the no data");

    file.0[at..at + 6].copy_from_slice(b"-0.1\0\0");

    let dem = cog(&file);
    let values = dem.values(&Samples::F32(vec![-0.1, 0.1]), (2, 1), (2, 1));

    assert!(values[0].is_nan());
    assert_eq!(values[1], 0.1);
}

#[test]
fn a_fourth_band_is_the_alpha_only_when_the_file_says_so() {
    let mut image = cog(&File::named("rgb-lzw"));
    let samples = Samples::U8(vec![10, 20, 30, 40]);

    image.decoding.samples = 4;
    image.decoding.alpha = None;
    assert_eq!(image.rgba(&samples, (1, 1), (1, 1), None), [10, 20, 30, 255]);
    image.decoding.alpha = Some(3);
    assert_eq!(image.rgba(&samples, (1, 1), (1, 1), None), [10, 20, 30, 40]);
}

#[test]
fn the_indices_of_a_palette_are_drawn_in_its_colors() {
    let file = File::named("palette");
    let image = cog(&file);
    let level = &image.levels[0];
    let ((offset, length), within) = level.tile(1, 0).expect("the second tile");
    let samples = image
        .decoding
        .samples(&file.0[offset as usize..(offset + length) as usize], 16, 16)
        .expect("decoded");
    let rgba = image.rgba(&samples, level.tile, within, None);

    // Column 21: 200 - 21, 3 × 21, 7
    assert_eq!(rgba[5 * 4..6 * 4], [179, 63, 7, 255]);
    // No ramp is asked for: its colors are its own
    assert!(!image.takes_colors());
}
