//! The engine drawn natively, headless (`Engine::headless`: Vulkan, Metal or DirectX 12 through wgpu): a raster layer
//! fetched through the host's network and decoded by its image decoder, over a relief drawn by a loader of the
//! application, the camera tilted; blocks in the sun (an extrusion layer drawn through its draw list: the sun's depth,
//! the frame, a translucent layer's two steps, picking). Each picture compared with `tests/native/<name>.png` as the
//! visual tests compare theirs (pixelmatch's color distance, the same threshold and share of pixels);
//! `ISARD_NATIVE_UPDATE=1` writes the baseline. Without an adapter (no GPU, no software Vulkan such as lavapipe), the
//! test says so and passes.

use isard_wgpu::Engine;
use isard_wgpu::host::Fetch;
use isard_wgpu::host::native::{
    Abort, Decoder, Image, LocalFuture, Network, TileId, TileLoader, Tiles, run_tasks, set_decoder, set_network,
};
use std::io::Write;
use std::path::PathBuf;
use std::rc::Rc;

/// The visual tests' size, color threshold and share of differing pixels that fails (`scripts/visual.ts`)
const WIDTH: u32 = 640;
const HEIGHT: u32 = 400;
const THRESHOLD: f64 = 0.1;
const MAX_DIFF: f64 = 0.005;
/// Frames drawn at most before the map is loaded, and the quiet frames (nothing loading) that say it is
const FRAMES: usize = 600;
const QUIET: usize = 3;
/// Where the camera looks, and the hill the relief rises into there (metres, its radius in degrees)
const CENTER: (f64, f64) = (6.865, 45.832);
const HILL: (f64, f64) = (1500.0, 0.05);
/// The raster's tiles, by URL
const TILES: &str = "https://tiles.test/{z}/{x}/{y}.png";

/// Tiles served as PNGs: a color of their own each, a checkerboard and a border, so that their levels and seams show
struct Server;

impl Network for Server {
    fn get(&self, url: &str, _reload: bool, _abort: &Abort) -> LocalFuture<Option<(u16, Vec<u8>)>> {
        let tile = url
            .strip_prefix("https://tiles.test/")
            .and_then(|path| path.strip_suffix(".png"))
            .map(|path| {
                path.split('/')
                    .filter_map(|n| n.parse::<u32>().ok())
                    .collect::<Vec<_>>()
            });
        let answer = match tile.as_deref() {
            Some(&[z, x, y]) => (200, encode_png(&tile_pixels(z, x, y), (256, 256))),
            _ => (404, Vec::new()),
        };

        Box::pin(std::future::ready(Some(answer)))
    }
}

/// PNGs decoded by the `png` crate
struct Png;

impl Decoder for Png {
    fn decode(&self, bytes: &[u8], size: u32) -> Option<Image> {
        let (width, height, pixels) = decode(bytes)?;

        (width == size && height == size).then(|| Image::new(width, height, pixels))?
    }
}

/// A relief drawn by the application: a hill round the center
struct Hill;

impl Tiles for Hill {
    fn image(&self, _tile: TileId, _size: u32, _abort: &Abort) -> LocalFuture<Result<Image, Fetch>> {
        Box::pin(std::future::ready(Err(Fetch::Missing)))
    }

    fn heights(&self, tile: TileId, _abort: &Abort) -> LocalFuture<Result<Vec<f32>, Fetch>> {
        let n = f64::from(1u32 << tile.z);
        let heights = (0..256 * 256)
            .map(|i| {
                let (u, v) = (
                    (f64::from(tile.x) + (f64::from(i % 256) + 0.5) / 256.0) / n,
                    (f64::from(tile.y) + (f64::from(i / 256) + 0.5) / 256.0) / n,
                );
                let lon = u * 360.0 - 180.0;
                let lat = (std::f64::consts::PI * (1.0 - 2.0 * v)).sinh().atan().to_degrees();
                let d2 = ((lon - CENTER.0).powi(2) + (lat - CENTER.1).powi(2)) / HILL.1.powi(2);

                (HILL.0 * (-d2).exp()) as f32
            })
            .collect();

        Box::pin(std::future::ready(Ok(heights)))
    }
}

/// A tile's pixels: its color, darker squares of 32 pixels, a border of 2
fn tile_pixels(z: u32, x: u32, y: u32) -> Vec<u8> {
    let hash = (z.wrapping_mul(73_856_093) ^ x.wrapping_mul(19_349_663) ^ y.wrapping_mul(83_492_791)).to_le_bytes();
    let base = [96 + hash[0] / 2, 96 + hash[1] / 2, 96 + hash[2] / 2];

    (0..256u32 * 256)
        .flat_map(|i| {
            let (px, py) = (i % 256, i / 256);
            let border = px < 2 || py < 2 || px > 253 || py > 253;
            let dark = (px / 32 + py / 32) % 2 == 1;
            let shade = |c: u8| match (border, dark) {
                (true, _) => c / 3,
                (false, true) => c - c / 5,
                (false, false) => c,
            };

            [shade(base[0]), shade(base[1]), shade(base[2]), 255]
        })
        .collect()
}

/// RGBA8 pixels as a PNG
fn encode_png(pixels: &[u8], (width, height): (u32, u32)) -> Vec<u8> {
    let mut bytes = Vec::new();
    let mut encoder = png::Encoder::new(&mut bytes, width, height);

    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    encoder
        .write_header()
        .and_then(|mut writer| writer.write_image_data(pixels))
        .expect("a PNG of RGBA8 pixels");

    bytes
}

/// A PNG's size and RGBA8 pixels
fn decode(bytes: &[u8]) -> Option<(u32, u32, Vec<u8>)> {
    let mut reader = png::Decoder::new(bytes).read_info().ok()?;
    let mut pixels = vec![0; reader.output_buffer_size()];
    let info = reader.next_frame(&mut pixels).ok()?;

    (info.color_type == png::ColorType::Rgba && info.bit_depth == png::BitDepth::Eight).then(|| {
        pixels.truncate(info.buffer_size());

        (info.width, info.height, pixels)
    })
}

/// pixelmatch's color distance between two pixels (YIQ, squared, weighted), opaque pixels
fn color_delta(a: [u8; 4], b: [u8; 4]) -> f64 {
    let yiq = |p: [u8; 4]| {
        let [r, g, b] = [p[0], p[1], p[2]].map(f64::from);

        [
            r * 0.298_895_31 + g * 0.586_622_47 + b * 0.114_482_23,
            r * 0.595_977_99 - g * 0.274_176_10 - b * 0.321_801_89,
            r * 0.211_470_17 - g * 0.522_617_11 + b * 0.311_146_94,
        ]
    };
    let ([ya, ia, qa], [yb, ib, qb]) = (yiq(a), yiq(b));

    0.5053 * (ya - yb).powi(2) + 0.299 * (ia - ib).powi(2) + 0.1957 * (qa - qb).powi(2)
}

/// The share of pixels of `drawn` too far from `baseline`'s (pixelmatch without its antialiasing pass: stricter)
fn differing(drawn: &[u8], baseline: &[u8]) -> f64 {
    let max = 35_215.0 * THRESHOLD * THRESHOLD;
    let count = drawn
        .as_chunks::<4>()
        .0
        .iter()
        .zip(baseline.as_chunks::<4>().0)
        .filter(|(a, b)| color_delta(**a, **b) > max)
        .count();

    count as f64 / f64::from(WIDTH * HEIGHT)
}

/// Draws frames until nothing loads any more (the engine's tasks run between them)
fn draw_loaded(engine: &mut Engine) {
    let mut quiet = 0;

    for _ in 0..FRAMES {
        run_tasks();
        quiet = if engine.render() { 0 } else { quiet + 1 };
        if quiet == QUIET {
            return;
        }
    }

    panic!("still loading after {FRAMES} frames");
}

/// Compares a frame with its baseline (`tests/native/<name>.png`), or writes it with `ISARD_NATIVE_UPDATE=1`
fn compare(name: &str, frame: &Image) {
    let baseline = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(format!("tests/native/{name}.png"));
    let drawn = encode_png(frame.pixels(), (WIDTH, HEIGHT));

    if std::env::var_os("ISARD_NATIVE_UPDATE").is_some() {
        std::fs::write(&baseline, drawn).expect("the baseline written");

        return;
    }

    let (width, height, expected) = std::fs::read(&baseline)
        .ok()
        .and_then(|bytes| decode(&bytes))
        .unwrap_or_else(|| panic!("no baseline at {} (ISARD_NATIVE_UPDATE=1)", baseline.display()));

    assert_eq!((width, height), (WIDTH, HEIGHT), "{name}: the baseline's size");

    let ratio = differing(frame.pixels(), &expected);

    if ratio > MAX_DIFF {
        let out = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!("native-{name}.png"));

        std::fs::write(&out, drawn).expect("the frame written");
        panic!(
            "{name}: {:.3} % of the pixels differ, drawn: {}",
            ratio * 100.0,
            out.display()
        );
    }
}

#[test]
fn raster_over_relief() {
    let mut engine = match Engine::headless(WIDTH, HEIGHT, true, Rc::new(|| {})) {
        Ok(engine) => engine,
        Err(error) => {
            let _ = writeln!(std::io::stderr(), "skipped: no adapter to draw natively ({error})");

            return;
        }
    };

    set_network(Some(Rc::new(Server)));
    set_decoder(Some(Rc::new(Png)));
    engine.set_terrain(
        Some("hill".to_owned()),
        1.0,
        None,
        Some(false),
        Some(TileLoader(Rc::new(Hill))),
    );
    engine.add_raster(TILES.to_owned(), 0, 19, 1.0, 1.0, None, None, None, None, None);
    engine.set_camera(CENTER.0, CENTER.1, 10.0, 70.0, 30.0);
    draw_loaded(&mut engine);

    let frame = engine.read_frame().expect("a headless frame read back");

    compare("raster-over-relief", &frame);
}

/// Floats of a feature's style (`setFeatureStyle`): its color, its second color, its two sizes as zoom stops
const STYLE_FLOATS: usize = 32;
/// Metres per Mercator unit at the equator (the world's width)
const WORLD_METRES: f64 = 40_075_016.686;

/// An extrusion layer of square blocks round `center` (Mercator), `side` metres each: their place east and north of it
/// (metres), their heights and colors; its id
fn add_blocks(engine: &mut Engine, center: (f64, f64), blocks: &[((f64, f64), f64, [f32; 4])], side: f64) -> u32 {
    let lat = (std::f64::consts::PI * (1.0 - 2.0 * center.1)).sinh().atan();
    let unit = 1.0 / (WORLD_METRES * lat.cos());
    let half = side / 2.0 * unit;
    let id = engine.add_extrusions().expect("an extrusion layer");
    // A closed ring each
    let points: Vec<f64> = blocks
        .iter()
        .flat_map(|&((east, north), _, _)| {
            let (x, y) = (center.0 + east * unit, center.1 - north * unit);

            [
                x - half,
                y - half,
                x + half,
                y - half,
                x + half,
                y + half,
                x - half,
                y + half,
                x - half,
                y - half,
            ]
        })
        .collect();
    let count = blocks.len() as u32;
    let ring_start: Vec<u32> = (0..=count).map(|i| i * 5).collect();
    let polygon_start: Vec<u32> = (0..=count).collect();
    let feature: Vec<u32> = (0..count).collect();
    let style: Vec<f32> = blocks
        .iter()
        .flat_map(|&(_, height, color)| {
            let mut floats = [0.0; STYLE_FLOATS];

            floats[..4].copy_from_slice(&color);
            floats[12..16].fill(height as f32);

            floats
        })
        .collect();

    engine
        .set_extrusion_batch(
            id,
            0,
            &points,
            &ring_start,
            &polygon_start,
            &feature,
            blocks.len(),
            &vec![0; blocks.len()],
            &vec![0.0; blocks.len()],
            1.0 / unit,
        )
        .expect("a batch of blocks");
    engine.set_feature_layer(id, &[0.0, 0.0, 0.0, 0.0, 1.0, 1.0, 1.0, 1.0], 0.0, 24.0, true);
    engine.set_feature_style(id, &style, None);

    id
}

#[test]
fn blocks_in_the_sun() {
    let mut engine = match Engine::headless(WIDTH, HEIGHT, true, Rc::new(|| {})) {
        Ok(engine) => engine,
        Err(error) => {
            let _ = writeln!(std::io::stderr(), "skipped: no adapter to draw natively ({error})");

            return;
        }
    };
    let center = (
        (CENTER.0 + 180.0) / 360.0,
        (1.0 - CENTER.1.to_radians().tan().asinh() / std::f64::consts::PI) / 2.0,
    );
    // A grid of blocks rising towards its far corner, the middle one under the screen's center
    let grid: Vec<_> = (0..25)
        .map(|i| {
            let (column, row) = (f64::from(i % 5) - 2.0, f64::from(i / 5) - 2.0);
            let shade = 0.4 + 0.12 * (column + 2.0);

            (
                (column * 60.0, row * 60.0),
                12.0 + 6.0 * f64::from(i),
                [shade as f32, 0.55, 0.9 - shade as f32 / 2.0, 1.0],
            )
        })
        .collect();

    set_network(Some(Rc::new(Server)));
    set_decoder(Some(Rc::new(Png)));
    engine.add_raster(TILES.to_owned(), 0, 19, 1.0, 1.0, None, None, None, None, None);

    let solid = add_blocks(&mut engine, center, &grid, 30.0);

    // A translucent tower beside them: its depth, then its colors
    add_blocks(
        &mut engine,
        center,
        &[((190.0, 0.0), 150.0, [0.9, 0.3, 0.2, 0.5])],
        40.0,
    );
    engine.set_sun(220.0, 35.0, 0.6, 0.0);
    engine.set_camera(CENTER.0, CENTER.1, 15.6, 55.0, 20.0);
    draw_loaded(&mut engine);

    let frame = engine.read_frame().expect("a headless frame read back");

    compare("blocks-in-the-sun", &frame);

    // The block under the screen's center picked
    let pick = engine.request_pick(f64::from(WIDTH) / 2.0, f64::from(HEIGHT) / 2.0, None, None);
    let answer = (0..FRAMES)
        .find_map(|_| {
            engine.render();
            engine.take_pick(pick)
        })
        .expect("the pick answered");

    assert_eq!(answer.hit.map(|(layer, _)| layer), Some(solid));
}
