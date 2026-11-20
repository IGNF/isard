//! The engine drawn natively, headless (`Engine::headless`: Vulkan, Metal or DirectX 12 through wgpu): a raster layer
//! fetched through the host's network and decoded by its image decoder, over a relief drawn by a loader of the
//! application, the camera tilted; blocks in the sun (an extrusion layer drawn through its draw list: the sun's depth,
//! the frame, a translucent layer's two steps, picking); a vector style's blocks between its fills (its tiles' draws
//! in the list, the same steps, their windows lit at night). Each picture compared with `data/native/<name>.png` as the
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

/// The visual tests' size, color threshold and share of differing pixels that fails (`scripts/test/visual.ts`)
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
            _ if url == MODEL_URL => (200, model_glb()),
            _ => (404, Vec::new()),
        };

        Box::pin(std::future::ready(Some(answer)))
    }
}

/// PNGs decoded by the `png` crate
struct Png;

impl Decoder for Png {
    fn decode(&self, bytes: Vec<u8>, size: Option<u32>) -> LocalFuture<Option<Image>> {
        let image = decode(&bytes)
            .filter(|&(width, height, _)| size.is_none_or(|size| width == size && height == size))
            .and_then(|(width, height, pixels)| Image::new(width, height, pixels));

        Box::pin(std::future::ready(image))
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
    let mut reader = png::Decoder::new(std::io::Cursor::new(bytes)).read_info().ok()?;
    let mut pixels = vec![0; reader.output_buffer_size()?];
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

/// Compares a frame with its baseline (`data/native/<name>.png`), or writes it with `ISARD_NATIVE_UPDATE=1`
fn compare(name: &str, frame: &Image) {
    let baseline = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(format!("data/native/{name}.png"));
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

/// The ground alone: a raster layer over Web Mercator's plane, seen from above and turned, its tiles covering the
/// frame (no backdrop seen, no relief): the picture `isard-metal` draws from the scene's ground too
#[test]
fn raster_alone() {
    let mut engine = match Engine::headless(WIDTH, HEIGHT, true, Rc::new(|| {})) {
        Ok(engine) => engine,
        Err(error) => {
            let _ = writeln!(std::io::stderr(), "skipped: no adapter to draw natively ({error})");

            return;
        }
    };

    set_network(Some(Rc::new(Server)));
    set_decoder(Some(Rc::new(Png)));
    engine.add_raster(TILES.to_owned(), 0, 19, 1.0, 1.0, None, None, None, None, None);
    engine.set_camera(CENTER.0, CENTER.1, RASTER_ALONE_ZOOM, 0.0, 30.0);
    draw_loaded(&mut engine);

    let frame = engine.read_frame().expect("a headless frame read back");

    compare("raster-alone", &frame);
}

/// `raster_alone`'s zoom: between two levels, its tiles enlarged
const RASTER_ALONE_ZOOM: f64 = 10.6;

/// The backdrop alone: the globe seen from afar, no layer, space behind it (its sky, stars, the halo round its
/// silhouette) and its plain sphere: the picture `isard-metal` draws from the scene's backdrop too
#[test]
fn globe_alone() {
    let mut engine = match Engine::headless(WIDTH, HEIGHT, true, Rc::new(|| {})) {
        Ok(engine) => engine,
        Err(error) => {
            let _ = writeln!(std::io::stderr(), "skipped: no adapter to draw natively ({error})");

            return;
        }
    };

    engine.set_globe(true);
    engine.set_camera(CENTER.0, CENTER.1, GLOBE_ALONE_ZOOM, 0.0, 0.0);
    draw_loaded(&mut engine);

    let frame = engine.read_frame().expect("a headless frame read back");

    compare("globe-alone", &frame);
}

/// `globe_alone`'s zoom: the whole globe in the frame
const GLOBE_ALONE_ZOOM: f64 = 1.2;

/// `feature_lines`' lines: on the ground a road and a translucent line crossing itself (`LINES`' points), in space a line
/// rising from the ground to 300 metres over them (metres east and north, then its heights)
const SPACE_LINE: [(f64, f64, f64); 4] = [
    (-200.0, 120.0, 0.0),
    (-60.0, 120.0, 150.0),
    (60.0, 120.0, 300.0),
    (200.0, 120.0, 300.0),
];

/// A line layer's points (Mercator, interleaved), its lines' first points and their features, from `lines` (metres round
/// `center`, `unit` Mercator units a metre)
fn line_geometry(center: (f64, f64), unit: f64, lines: &[&[(f64, f64)]]) -> (Vec<f64>, Vec<u32>, Vec<u32>) {
    let points = lines
        .iter()
        .flat_map(|points| points.iter())
        .flat_map(|&(east, north)| [center.0 + east * unit, center.1 - north * unit])
        .collect();
    let start = std::iter::once(0)
        .chain(lines.iter().scan(0, |end, points| {
            *end += points.len() as u32;
            Some(*end)
        }))
        .collect();

    (points, start, (0..lines.len() as u32).collect())
}

/// A line's style: its color, its width (CSS pixels)
fn line_style(color: [f32; 4], width: f32) -> [f32; STYLE_FLOATS] {
    let mut floats = [0.0; STYLE_FLOATS];

    floats[..4].copy_from_slice(&color);
    floats[4..8].copy_from_slice(&color);
    floats[12..16].fill(width);

    floats
}

/// `feature_fills`' polygons (metres east and north round the center, outer ring first): a square with a hole, a
/// triangle over it
const FILL_POLYGONS: [&[&[(f64, f64)]]; 2] = [
    &[
        &[(-250.0, -150.0), (150.0, -150.0), (150.0, 200.0), (-250.0, 200.0)],
        &[(-120.0, -40.0), (20.0, -40.0), (20.0, 80.0), (-120.0, 80.0)],
    ],
    &[&[(-50.0, -250.0), (250.0, -50.0), (-50.0, 250.0)]],
];

/// Their colors: translucent, the triangle's over the square's
const FILL_COLORS: [[f32; 4]; 2] = [[0.9, 0.3, 0.2, 0.7], [0.2, 0.4, 0.9, 0.8]];

/// `fills_over_relief`'s polygon over the hill (kilometres, outer ring first): a square with a hole, of one color
const RELIEF_POLYGON: [&[(f64, f64)]; 2] = [
    &[(-14.0, -10.0), (12.0, -10.0), (12.0, 14.0), (-14.0, 14.0)],
    &[(-5.0, -2.0), (3.0, -2.0), (3.0, 5.0), (-5.0, 5.0)],
];

/// A fill layer's points (Mercator, interleaved), its rings' first points and its polygons' first rings, from
/// `polygons` (each its rings, the outer first; metres round `center`, `unit` Mercator units a metre)
fn fill_geometry(center: (f64, f64), unit: f64, polygons: &[&[&[(f64, f64)]]]) -> (Vec<f64>, Vec<u32>, Vec<u32>) {
    let rings: Vec<&[(f64, f64)]> = polygons.iter().flat_map(|rings| rings.iter().copied()).collect();
    let points = rings
        .iter()
        .flat_map(|ring| ring.iter())
        .flat_map(|&(east, north)| [center.0 + east * unit, center.1 - north * unit])
        .collect();
    let ring_start = std::iter::once(0)
        .chain(rings.iter().scan(0, |end, ring| {
            *end += ring.len() as u32;
            Some(*end)
        }))
        .collect();
    let polygon_start = std::iter::once(0)
        .chain(polygons.iter().scan(0, |end, rings| {
            *end += rings.len() as u32;
            Some(*end)
        }))
        .collect();

    (points, ring_start, polygon_start)
}

/// A fill's style: its color
fn fill_style(color: [f32; 4]) -> [f32; STYLE_FLOATS] {
    let mut floats = [0.0; STYLE_FLOATS];

    floats[..4].copy_from_slice(&color);
    floats[4..8].copy_from_slice(&color);

    floats
}

/// Fill layers (a GeoJSON's polygons: `Material::Fills`) on flat ground: a square with a hole and a triangle over it,
/// translucent, tilted: the picture `isard-metal` draws the same layer to (its test `feature_fills`)
#[test]
fn feature_fills() {
    let mut engine = match Engine::headless(WIDTH, HEIGHT, true, Rc::new(|| {})) {
        Ok(engine) => engine,
        Err(error) => {
            let _ = writeln!(std::io::stderr(), "skipped: no adapter to draw natively ({error})");

            return;
        }
    };
    let center = mercator_center();
    let unit = squares(center, &[]).unit;
    let (points, ring_start, polygon_start) = fill_geometry(center, unit, &FILL_POLYGONS);
    let fills = engine
        .add_fills(&points, &ring_start, &polygon_start, &[0, 1], 2)
        .expect("a fill layer");
    let style: Vec<f32> = FILL_COLORS.iter().flat_map(|&color| fill_style(color)).collect();

    engine.set_feature_style(fills, &style, None);
    engine.set_camera(CENTER.0, CENTER.1, 15.6, 55.0, 20.0);
    draw_loaded(&mut engine);

    let frame = engine.read_frame().expect("a headless frame read back");

    compare("feature-fills", &frame);
}

/// A fill layer over the hill's relief (`raster_over_relief`'s), of one color: a shadow volume, its prisms held to
/// the ground under each square: the picture `isard-metal` draws the same layer to (its test `fills_over_relief`)
#[test]
fn fills_over_relief() {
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

    let center = mercator_center();
    let unit = squares(center, &[]).unit * 1000.0;
    let (points, ring_start, polygon_start) = fill_geometry(center, unit, &[&RELIEF_POLYGON]);
    let fills = engine
        .add_fills(&points, &ring_start, &polygon_start, &[0], 1)
        .expect("a fill layer");

    engine.set_feature_style(fills, &fill_style([0.95, 0.6, 0.1, 0.6]), None);
    engine.set_camera(CENTER.0, CENTER.1, 10.0, 70.0, 30.0);
    draw_loaded(&mut engine);

    let frame = engine.read_frame().expect("a headless frame read back");

    compare("fills-over-relief", &frame);
}

/// `feature_volumes`' heights: per feature its floor and ceiling (metres), above the ground; `FILL_POLYGONS` their
/// polygons
const VOLUME_HEIGHTS: [f32; 8] = [0.0, 60.0, 0.0, 0.0, 40.0, 120.0, 0.0, 0.0];

/// A volume's style: its color, its outline's color and width (CSS pixels)
fn volume_style(color: [f32; 4]) -> [f32; STYLE_FLOATS] {
    let mut floats = [0.0; STYLE_FLOATS];

    floats[..4].copy_from_slice(&color);
    floats[4..8].copy_from_slice(&[0.1, 0.1, 0.15, 1.0]);
    floats[12..16].fill(2.0);

    floats
}

/// A volume layer (airspace: `Material::Volumes`): a square with a hole from the ground to 60 metres and a triangle
/// from 40 to 120 metres over it, translucent, outlined, tilted: the picture `isard-metal` draws the same layer to (its
/// test `feature_volumes`)
#[test]
fn feature_volumes() {
    let mut engine = match Engine::headless(WIDTH, HEIGHT, true, Rc::new(|| {})) {
        Ok(engine) => engine,
        Err(error) => {
            let _ = writeln!(std::io::stderr(), "skipped: no adapter to draw natively ({error})");

            return;
        }
    };
    let center = mercator_center();
    let unit = squares(center, &[]).unit;
    let (points, ring_start, polygon_start) = fill_geometry(center, unit, &FILL_POLYGONS);
    let volumes = engine
        .add_volumes(&points, &ring_start, &polygon_start, &[0, 1], 2)
        .expect("a volume layer");
    let style: Vec<f32> = FILL_COLORS.iter().flat_map(|&color| volume_style(color)).collect();

    engine.set_feature_style(volumes, &style, None);
    engine.set_volume_heights(volumes, &VOLUME_HEIGHTS);
    engine.set_camera(CENTER.0, CENTER.1, 15.6, 55.0, 20.0);
    draw_loaded(&mut engine);

    let frame = engine.read_frame().expect("a headless frame read back");

    compare("feature-volumes", &frame);
}

/// A network's grid: `side` × `side` nodes `spacing` metres apart round `center` (`unit` Mercator units a metre), each
/// joined to its east and south neighbours; its nodes (Mercator, interleaved), its edges, and the values of a front
/// from the north-west corner (one node unreached)
fn network_grid(center: (f64, f64), unit: f64, (side, spacing): (u32, f64)) -> (Vec<f64>, Vec<u32>, Vec<f32>) {
    let half = f64::from(side - 1) / 2.0;
    let nodes: Vec<(u32, u32)> = (0..side).flat_map(|j| (0..side).map(move |i| (i, j))).collect();
    let mercator = nodes
        .iter()
        .flat_map(|&(i, j)| {
            let (east, north) = ((f64::from(i) - half) * spacing, (half - f64::from(j)) * spacing);

            [center.0 + east * unit, center.1 - north * unit]
        })
        .collect();
    let edges = nodes
        .iter()
        .flat_map(|&(i, j)| {
            let n = j * side + i;
            let east = (i + 1 < side).then_some([n, n + 1]);
            let south = (j + 1 < side).then_some([n, n + side]);

            east.into_iter().chain(south).flatten()
        })
        .collect();
    let values = nodes
        .iter()
        .map(|&(i, j)| {
            if (i, j) == (side - 1, 0) {
                -1.0
            } else {
                (i + j) as f32 * 60.0
            }
        })
        .collect();

    (mercator, edges, values)
}

/// A network's style (`NetworkStyle::from_floats`): its width and halo's (CSS pixels, at every zoom), its maximum,
/// contours every 120, opaque, its halo's opacity, grey where unreached, no fade
fn network_style(width: f32, halo: (f32, f32), max: f32) -> [f32; 25] {
    let mut floats = [0.0; 25];

    floats[..4].copy_from_slice(&[0.0, 10.0, 15.0, 22.0]);
    floats[4..8].fill(width);
    floats[8..12].copy_from_slice(&[0.0, 10.0, 15.0, 22.0]);
    floats[12..16].fill(halo.0);
    floats[16..20].copy_from_slice(&[max, 120.0, 1.0, halo.1]);
    floats[20..24].copy_from_slice(&[0.5, 0.5, 0.5, 1.0]);

    floats
}

/// A network (`Material::Network`) on flat ground: a grid of streets colored by a front from a corner, one node
/// unreached, no halo, tilted: the picture `isard-metal` draws the same layer to (its test `network`)
#[test]
fn network() {
    let mut engine = match Engine::headless(WIDTH, HEIGHT, true, Rc::new(|| {})) {
        Ok(engine) => engine,
        Err(error) => {
            let _ = writeln!(std::io::stderr(), "skipped: no adapter to draw natively ({error})");

            return;
        }
    };
    let center = mercator_center();
    let unit = squares(center, &[]).unit;
    let (mercator, edges, values) = network_grid(center, unit, (6, 80.0));
    let network = engine
        .add_network(
            &mercator,
            &edges,
            None,
            None,
            None,
            &network_style(6.0, (0.0, 0.0), 600.0),
        )
        .expect("a network");

    engine.set_network_values(network, &values);
    engine.set_camera(CENTER.0, CENTER.1, 15.6, 55.0, 20.0);
    draw_loaded(&mut engine);

    let frame = engine.read_frame().expect("a headless frame read back");

    compare("network", &frame);
}

/// A network over the hill's relief (`raster_over_relief`'s), with its halo drawn directly before its lines (no heat
/// map in relief), its pieces bent along the ground: the picture `isard-metal` draws the same layer to (its test
/// `network_over_relief`)
#[test]
fn network_over_relief() {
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

    let center = mercator_center();
    let unit = squares(center, &[]).unit;
    let (mercator, edges, values) = network_grid(center, unit, (7, 3000.0));
    let network = engine
        .add_network(
            &mercator,
            &edges,
            None,
            None,
            None,
            &network_style(4.0, (18.0, 0.4), 720.0),
        )
        .expect("a network");

    engine.set_network_values(network, &values);
    engine.set_camera(CENTER.0, CENTER.1, 10.0, 70.0, 30.0);
    draw_loaded(&mut engine);

    let frame = engine.read_frame().expect("a headless frame read back");

    compare("network-over-relief", &frame);
}

/// `flow`'s field: 4 × 4 points over a tenth of a degree round the center, a wind of 5 m/s towards the east and 2
/// towards the north; its bounds (west, south, east, north)
fn flow_field() -> (Vec<f32>, Vec<f32>, [f64; 4]) {
    (
        vec![5.0; 16],
        vec![2.0; 16],
        [CENTER.0 - 0.05, CENTER.1 - 0.05, CENTER.0 + 0.05, CENTER.1 + 0.05],
    )
}

/// `flow`'s look: blue to red from 0 to 10 m/s, 2 CSS pixels wide, opaque, on the ground, 80 pixels a second for 10
/// m/s, 40 particles each 100 × 100 CSS pixels
const FLOW_SPEEDS: [f32; 2] = [0.0, 10.0];
const FLOW_COLORS: [f32; 8] = [0.2, 0.4, 0.9, 1.0, 0.9, 0.2, 0.2, 1.0];

/// `flow`'s steps: a second at 30 frames a second
const FLOW_STEPS: usize = 30;

/// A flow (wind particles: `Material::Flow`) on flat ground: its particles born in the view and moved for a second,
/// their trails fading with their age, colored by their speed, tilted: the picture `isard-metal` draws the same layer
/// to (its test `flow`, its particles moved the same: their births are drawn from a fixed seed)
#[test]
fn flow() {
    let mut engine = match Engine::headless(WIDTH, HEIGHT, true, Rc::new(|| {})) {
        Ok(engine) => engine,
        Err(error) => {
            let _ = writeln!(std::io::stderr(), "skipped: no adapter to draw natively ({error})");

            return;
        }
    };

    engine.set_camera(CENTER.0, CENTER.1, 15.6, 55.0, 20.0);

    let flow = engine.add_flow(4096, 16).expect("a flow");
    let (u, v, bounds) = flow_field();

    engine.set_flow_field(flow, 4, 4, u, v, &bounds);
    engine.set_flow_style(flow, &FLOW_SPEEDS, &FLOW_COLORS, 2.0, 1.0, 0.0, 80.0, 40.0);
    for _ in 0..FLOW_STEPS {
        engine.step_flow(flow, 1.0 / 30.0);
    }
    draw_loaded(&mut engine);

    let frame = engine.read_frame().expect("a headless frame read back");

    compare("flow", &frame);
}

/// `symbols`' glyph atlas: a page of 64 × 64 texels holding 16 glyphs of 16 × 16, each a disc of signed distances
/// (its edge at 0.75, 192 of 255, as the glyph ranges have it), a little smaller from one glyph to the next
fn glyph_page() -> Vec<u8> {
    (0..64 * 64)
        .map(|i| {
            let (x, y) = (i % 64, i / 64);
            let glyph = (y / 16) * 4 + x / 16;
            let (dx, dy) = (f64::from(x % 16) - 7.5, f64::from(y % 16) - 7.5);
            let radius = 6.0 - f64::from(glyph) * 0.2;
            let distance = (dx * dx + dy * dy).sqrt() - radius;

            ((0.75 - distance / 16.0).clamp(0.0, 1.0) * 255.0) as u8
        })
        .collect()
}

/// `symbols`' labels (metres east and north round the center): four words of four glyphs, the glyph atlas's in turn;
/// their anchors (Mercator, interleaved), boxes, styles and quads as `setSymbols` takes them
fn symbol_labels(center: (f64, f64), unit: f64) -> (Vec<f64>, Vec<f32>, Vec<f32>, Vec<f32>) {
    const PLACES: [(f64, f64); 4] = [(-150.0, 100.0), (120.0, 80.0), (-60.0, -90.0), (160.0, -120.0)];
    const FILLS: [[f32; 4]; 4] = [
        [0.1, 0.1, 0.15, 1.0],
        [0.6, 0.1, 0.1, 1.0],
        [0.1, 0.3, 0.6, 1.0],
        [0.1, 0.45, 0.2, 1.0],
    ];
    let anchors = PLACES
        .iter()
        .flat_map(|&(east, north)| [center.0 + east * unit, center.1 - north * unit])
        .collect();
    let boxes = PLACES.iter().flat_map(|_| [-24.0, -8.0, 24.0, 8.0]).collect();
    let styles = FILLS
        .iter()
        .flat_map(|&fill| isard_core::cartography::symbols::text_style(fill, [1.0; 4], 2.0))
        .collect();
    let quads = (0..4u32)
        .flat_map(|label| {
            (0..4u32).flat_map(move |k| {
                let glyph = (label * 4 + k) % 16;
                let (u, v) = (f64::from(glyph % 4) * 16.0, f64::from(glyph / 4) * 16.0);

                [
                    label as f32,
                    -24.0 + k as f32 * 12.0,
                    -8.0,
                    12.0,
                    16.0,
                    u as f32,
                    v as f32,
                    (u + 16.0) as f32,
                    (v + 16.0) as f32,
                    1.0,
                    0.0,
                ]
            })
        })
        .collect();

    (anchors, boxes, styles, quads)
}

/// `symbols`' layer style: its shaped size at every zoom, opaque, shown at every zoom, not hidden by buildings
const SYMBOL_STOPS: [f32; 8] = [0.0, 10.0, 15.0, 22.0, 1.0, 1.0, 1.0, 1.0];

/// A symbol layer (labels: `Material::Symbols`) on flat ground: four words of distance field glyphs with their halos,
/// placed against each other and faded in, tilted: the picture `isard-metal` draws the same layer to (its test
/// `symbols`)
#[test]
fn symbols() {
    let mut engine = match Engine::headless(WIDTH, HEIGHT, true, Rc::new(|| {})) {
        Ok(engine) => engine,
        Err(error) => {
            let _ = writeln!(std::io::stderr(), "skipped: no adapter to draw natively ({error})");

            return;
        }
    };
    let center = mercator_center();
    let unit = squares(center, &[]).unit;
    let (anchors, boxes, styles, quads) = symbol_labels(center, unit);

    engine
        .set_glyph_atlas(64, 64, Some(glyph_page().into_boxed_slice()))
        .expect("a glyph atlas");

    let symbols = engine.add_symbols().expect("a symbol layer");

    engine
        .set_symbols(symbols, &anchors, &boxes, &styles, &quads, &[])
        .expect("labels");
    engine.set_symbol_layer(symbols, &SYMBOL_STOPS, &SYMBOL_STOPS, 0.0, 24.0, true, false);
    engine.set_camera(CENTER.0, CENTER.1, 15.6, 55.0, 20.0);
    draw_loaded(&mut engine);

    // Their fade in, on the clock: drawn until it is over
    let start = std::time::Instant::now();

    while start.elapsed() < std::time::Duration::from_millis(500) {
        engine.render();
    }

    let frame = engine.read_frame().expect("a headless frame read back");

    compare("symbols", &frame);
}

/// `picking`'s points (CSS pixels): a grid of 16 × 10 over the frame
fn pick_points() -> Vec<(u32, u32)> {
    (0..10)
        .flat_map(|j| (0..16).map(move |i| (20 + 40 * i, 20 + 40 * j)))
        .collect()
}

/// A point picked (CSS pixels) and what is under it: the layer's place among those picked and the feature
type Picked = ((u32, u32), Option<(u32, u32)>);

/// `picking`'s answers as written: a line a point, `x y` then the layer's place among those picked and the feature, or
/// `-` for none
fn pick_lines(hits: &[Picked]) -> String {
    hits.iter()
        .map(|&((x, y), hit)| match hit {
            Some((layer, index)) => format!("{x} {y} {layer} {index}\n"),
            None => format!("{x} {y} -\n"),
        })
        .collect()
}

/// The picking pass (`Pass::Pick`): `circles`' discs, `feature_lines`' lines on the ground and in space and
/// `feature_volumes`' volumes, tilted, picked at a grid of points, each answer the feature under it and its layer's
/// place among them: the answers `isard-metal` gives from the same layers (its test `picking`), kept in
/// `data/native/picking.txt`
#[test]
fn picking() {
    let mut engine = match Engine::headless(WIDTH, HEIGHT, true, Rc::new(|| {})) {
        Ok(engine) => engine,
        Err(error) => {
            let _ = writeln!(std::io::stderr(), "skipped: no adapter to draw natively ({error})");

            return;
        }
    };
    let ids = add_picked_layers(&mut engine);

    engine.set_camera(CENTER.0, CENTER.1, 15.6, 55.0, 20.0);
    draw_loaded(&mut engine);

    check_picks("picking", &pick_all(&mut engine, &ids, 0.0));
}

/// `circles`' discs over the hill's relief (`raster_over_relief`'s), spread over kilometres, tilted: the hills hiding
/// some (the relief's depth drawn first in the picking pass), picked at `picking`'s points: the answers `isard-metal`
/// gives from the same layers (its test `picking_over_relief`), kept in `data/native/picking-over-relief.txt`
#[test]
fn picking_over_relief() {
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

    let center = mercator_center();
    let unit = squares(center, &[]).unit * RELIEF_CIRCLES;
    let points: Vec<f64> = circle_points()
        .into_iter()
        .flat_map(|(east, north)| [center.0 + east * unit, center.1 - north * unit])
        .collect();
    let feature: Vec<u32> = (0..35).collect();
    let style: Vec<f32> = (0..35).flat_map(circle_style).collect();
    let circles = engine.add_circles(&points, &feature, 35).expect("a circle layer");

    engine.set_feature_style(circles, &style, None);
    engine.set_camera(CENTER.0, CENTER.1, 10.0, 70.0, 30.0);
    draw_loaded(&mut engine);
    check_picks("picking-over-relief", &pick_all(&mut engine, &[circles], PICK_RADIUS));
}

/// What is under each of `picking`'s points within `radius` (CSS pixels: the nearest), picked one at a time (a few in flight at most), each read back a frame or
/// two later: the layer's place among `ids` and the feature
fn pick_all(engine: &mut Engine, ids: &[u32], radius: f64) -> Vec<Picked> {
    pick_points()
        .into_iter()
        .map(|(x, y)| {
            let id = engine.request_pick(f64::from(x), f64::from(y), Some(radius), None);
            let answer = (0..FRAMES)
                .find_map(|_| {
                    engine.render();
                    engine.take_pick(id)
                })
                .expect("the pick answered");
            let hit = answer.hit.map(|(layer, index)| {
                let place = ids.iter().position(|&id| id == layer).expect("a layer picked");

                (place as u32, index)
            });

            ((x, y), hit)
        })
        .collect()
}

/// Compares picking answers with `data/native/<name>.txt`, or writes them with `ISARD_NATIVE_UPDATE=1`
fn check_picks(name: &str, hits: &[Picked]) {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(format!("data/native/{name}.txt"));
    let lines = pick_lines(hits);

    assert!(
        hits.iter().filter(|(_, hit)| hit.is_some()).count() > 10,
        "{name}: features picked"
    );
    if std::env::var_os("ISARD_NATIVE_UPDATE").is_some() {
        std::fs::write(&path, lines).expect("the answers written");
    } else {
        assert_eq!(
            lines,
            std::fs::read_to_string(&path).expect("the answers (ISARD_NATIVE_UPDATE=1)"),
            "{name}"
        );
    }
}

/// `picking_over_relief`'s discs: `circles`' spread this many times wider, over kilometres; picked within this radius
/// (CSS pixels: the nearest)
const RELIEF_CIRCLES: f64 = 120.0;
const PICK_RADIUS: f64 = 16.0;

/// `effect_ids`' effect: each feature tinted by its index, its layer's drawn or not, the rest as it is
const IDS_EFFECT: &str = "fn effect(p: vec2<f32>, uv: vec2<f32>) -> vec4<f32> {
  let c = color(uv);
  let at = vec2<i32>(p);
  let feature = feature_at(at);

  if (feature == 0xffffffffu || layer_at(at) == 0u) {
    return c;
  }

  let h = f32(feature % 7u) / 6.0;

  return vec4<f32>(mix(c.rgb, vec3<f32>(h, 1.0 - h, 0.5), 0.6), c.a);
}";

/// An effect reading the features' ids (`layer_at`, `feature_at`: the picking pass over the canvas, `Id::Ids`) over
/// `picking`'s layers, each feature tinted by its index: the picture `isard-metal` draws the same layers and effect to
/// (its test `effect_ids`)
#[test]
fn effect_ids() {
    let mut engine = match Engine::headless(WIDTH, HEIGHT, true, Rc::new(|| {})) {
        Ok(engine) => engine,
        Err(error) => {
            let _ = writeln!(std::io::stderr(), "skipped: no adapter to draw natively ({error})");

            return;
        }
    };

    add_picked_layers(&mut engine);
    engine.add_effect(IDS_EFFECT, 0.0, false, true);
    engine.set_camera(CENTER.0, CENTER.1, 15.6, 55.0, 20.0);
    draw_loaded(&mut engine);

    let frame = engine.read_frame().expect("a headless frame read back");

    compare("effect-ids", &frame);
}

/// `picking`'s layers: `feature_volumes`' volumes, `feature_lines`' lines on the ground, `circles`' discs, in that
/// order; their ids
fn add_picked_layers(engine: &mut Engine) -> Vec<u32> {
    let center = mercator_center();
    let unit = squares(center, &[]).unit;
    let mut ids = Vec::new();
    // The volumes first, under the lines and discs
    let (points, ring_start, polygon_start) = fill_geometry(center, unit, &FILL_POLYGONS);
    let volumes = engine
        .add_volumes(&points, &ring_start, &polygon_start, &[0, 1], 2)
        .expect("a volume layer");
    let style: Vec<f32> = FILL_COLORS.iter().flat_map(|&color| volume_style(color)).collect();

    engine.set_feature_style(volumes, &style, None);
    engine.set_volume_heights(volumes, &VOLUME_HEIGHTS);
    ids.push(volumes);

    let ground: Vec<&[(f64, f64)]> = LINES.iter().map(|&(_, points, ..)| points).collect();
    let (points, start, feature) = line_geometry(center, unit, &ground);
    let lines = engine
        .add_lines(&points, &start, &feature, LINES.len(), None, None)
        .expect("a line layer");
    let style: Vec<f32> = LINES
        .iter()
        .flat_map(|&(_, _, width, color)| line_style(color, width))
        .collect();

    engine.set_feature_style(lines, &style, None);
    ids.push(lines);

    let points: Vec<f64> = circle_points()
        .into_iter()
        .flat_map(|(east, north)| [center.0 + east * unit, center.1 - north * unit])
        .collect();
    let feature: Vec<u32> = (0..35).collect();
    let style: Vec<f32> = (0..35).flat_map(circle_style).collect();
    let circles = engine.add_circles(&points, &feature, 35).expect("a circle layer");

    engine.set_feature_style(circles, &style, None);
    ids.push(circles);

    ids
}

/// `models`' file: a GLB of two primitives, a box 40 metres wide and 30 high textured with a checker of colors, and a
/// pyramid of glass over it (its color's alpha under 1), glTF's Y up; written to `data/native/model.glb` for
/// `isard-metal` (its test `models` decodes the same file)
fn model_glb() -> Vec<u8> {
    let (w, h) = (20.0f32, 30.0f32);
    // The box: a face of four corners each, its texture's corners on it
    let faces: [[[f32; 3]; 4]; 6] = [
        [[-w, 0.0, w], [w, 0.0, w], [w, h, w], [-w, h, w]],
        [[w, 0.0, -w], [-w, 0.0, -w], [-w, h, -w], [w, h, -w]],
        [[w, 0.0, w], [w, 0.0, -w], [w, h, -w], [w, h, w]],
        [[-w, 0.0, -w], [-w, 0.0, w], [-w, h, w], [-w, h, -w]],
        [[-w, h, w], [w, h, w], [w, h, -w], [-w, h, -w]],
        [[-w, 0.0, -w], [w, 0.0, -w], [w, 0.0, w], [-w, 0.0, w]],
    ];
    let box_positions: Vec<f32> = faces.iter().flatten().flatten().copied().collect();
    let box_uvs: Vec<f32> = (0..6).flat_map(|_| [0.0, 1.0, 1.0, 1.0, 1.0, 0.0, 0.0, 0.0]).collect();
    let box_indices: Vec<u16> = (0..6u16).flat_map(|f| [0, 1, 2, 0, 2, 3].map(|k| f * 4 + k)).collect();
    let pyramid_positions: Vec<f32> = [[-w, h, w], [w, h, w], [w, h, -w], [-w, h, -w], [0.0, h + 25.0, 0.0]]
        .iter()
        .flatten()
        .copied()
        .collect();
    let pyramid_indices: Vec<u16> = vec![0, 1, 4, 1, 2, 4, 2, 3, 4, 3, 0, 4];
    let checker: Vec<u8> = (0..64 * 64)
        .flat_map(|i| {
            let (x, y) = (i % 64, i / 64);

            if (x / 8 + y / 8) % 2 == 0 {
                [220, 80, 40, 255]
            } else {
                [40, 90 + (x * 2) as u8, 200, 255]
            }
        })
        .collect();
    let image = encode_png(&checker, (64, 64));
    // The binary chunk: each part 4-byte aligned, its view's offset and length
    let mut bin: Vec<u8> = Vec::new();
    let mut views = Vec::new();
    let mut part = |bytes: &[u8]| {
        let offset = bin.len();

        bin.extend_from_slice(bytes);
        while !bin.len().is_multiple_of(4) {
            bin.push(0);
        }
        views.push((offset, bytes.len()));
    };

    part(bytemuck::cast_slice(&box_positions));
    part(bytemuck::cast_slice(&box_uvs));
    part(bytemuck::cast_slice(&box_indices));
    part(bytemuck::cast_slice(&pyramid_positions));
    part(bytemuck::cast_slice(&pyramid_indices));
    part(&image);

    let view =
        |(offset, length): (usize, usize)| format!(r#"{{"buffer":0,"byteOffset":{offset},"byteLength":{length}}}"#);
    let json = format!(
        r#"{{"asset":{{"version":"2.0"}},"scene":0,"scenes":[{{"nodes":[0]}}],"nodes":[{{"mesh":0}}],
"meshes":[{{"primitives":[{{"attributes":{{"POSITION":0,"TEXCOORD_0":1}},"indices":2,"material":0}},
{{"attributes":{{"POSITION":3}},"indices":4,"material":1}}]}}],
"materials":[{{"pbrMetallicRoughness":{{"baseColorTexture":{{"index":0}}}}}},
{{"pbrMetallicRoughness":{{"baseColorFactor":[0.3,0.6,0.9,0.5]}},"alphaMode":"BLEND"}}],
"textures":[{{"source":0}}],"images":[{{"bufferView":5,"mimeType":"image/png"}}],
"accessors":[{{"bufferView":0,"componentType":5126,"count":24,"type":"VEC3","min":[-{w},0,-{w}],"max":[{w},{h},{w}]}},
{{"bufferView":1,"componentType":5126,"count":24,"type":"VEC2"}},
{{"bufferView":2,"componentType":5123,"count":36,"type":"SCALAR"}},
{{"bufferView":3,"componentType":5126,"count":5,"type":"VEC3","min":[-{w},{h},-{w}],"max":[{w},{top},{w}]}},
{{"bufferView":4,"componentType":5123,"count":12,"type":"SCALAR"}}],
"bufferViews":[{},{},{},{},{},{}],"buffers":[{{"byteLength":{length}}}]}}"#,
        view(views[0]),
        view(views[1]),
        view(views[2]),
        view(views[3]),
        view(views[4]),
        view(views[5]),
        top = h + 25.0,
        length = bin.len(),
    );
    let mut json = json.replace('\n', "").into_bytes();

    while !json.len().is_multiple_of(4) {
        json.push(b' ');
    }

    let mut glb = Vec::new();

    glb.extend_from_slice(b"glTF");
    glb.extend_from_slice(&2u32.to_le_bytes());
    glb.extend_from_slice(&((12 + 8 + json.len() + 8 + bin.len()) as u32).to_le_bytes());
    glb.extend_from_slice(&(json.len() as u32).to_le_bytes());
    glb.extend_from_slice(b"JSON");
    glb.extend_from_slice(&json);
    glb.extend_from_slice(&(bin.len() as u32).to_le_bytes());
    glb.extend_from_slice(b"BIN\0");
    glb.extend_from_slice(&bin);

    glb
}

/// `models`' instances (`Instance::parse`'s numbers each: longitude, latitude, altitude, heading, pitch, roll, scale):
/// three round the center, turned and of different sizes
fn model_instances() -> Vec<f64> {
    [
        (-0.0012, 0.0006, 0.0, 3.0),
        (0.0013, 0.0004, 35.0, 3.5),
        (0.0, -0.0010, 70.0, 2.5),
    ]
    .iter()
    .flat_map(|&(dlon, dlat, heading, scale)| [CENTER.0 + dlon, CENTER.1 + dlat, 0.0, heading, 0.0, 0.0, scale])
    .collect()
}

/// `models`' file's URL, served by `Server`
const MODEL_URL: &str = "https://models.test/model.glb";

/// A model layer (a glTF / GLB file: `Material::Models`), fetched through the application's network and decoded here,
/// its image by the application's decoder: a textured box and a pyramid of glass at three instances, tilted: the picture
/// `isard-metal` draws the same model to (its test `models`, from `data/native/model.glb`)
#[test]
fn models() {
    let mut engine = match Engine::headless(WIDTH, HEIGHT, true, Rc::new(|| {})) {
        Ok(engine) => engine,
        Err(error) => {
            let _ = writeln!(std::io::stderr(), "skipped: no adapter to draw natively ({error})");

            return;
        }
    };

    set_network(Some(Rc::new(Server)));
    set_decoder(Some(Rc::new(Png)));
    if std::env::var_os("ISARD_NATIVE_UPDATE").is_some() {
        let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("data/native/model.glb");

        std::fs::write(path, model_glb()).expect("the model written");
    }
    engine.add_models(MODEL_URL.to_owned(), &model_instances(), false);
    engine.set_camera(CENTER.0, CENTER.1, 15.6, 55.0, 20.0);
    draw_loaded(&mut engine);

    let frame = engine.read_frame().expect("a headless frame read back");

    compare("models", &frame);
}

/// Line layers (a GeoJSON's lines: `Material::Lines`): on the ground a road and a translucent line crossing itself
/// (each pixel blended once), in space a line rising over them, tilted: the picture `isard-metal` draws the same layers
/// to (its test `feature_lines`, from the scene's line layers)
#[test]
fn feature_lines() {
    let mut engine = match Engine::headless(WIDTH, HEIGHT, true, Rc::new(|| {})) {
        Ok(engine) => engine,
        Err(error) => {
            let _ = writeln!(std::io::stderr(), "skipped: no adapter to draw natively ({error})");

            return;
        }
    };
    let center = mercator_center();
    let unit = squares(center, &[]).unit;
    let ground: Vec<&[(f64, f64)]> = LINES.iter().map(|&(_, points, ..)| points).collect();
    let (points, start, feature) = line_geometry(center, unit, &ground);
    let style: Vec<f32> = LINES
        .iter()
        .flat_map(|&(_, _, width, color)| line_style(color, width))
        .collect();
    let on_ground = engine
        .add_lines(&points, &start, &feature, LINES.len(), None, None)
        .expect("a line layer");

    engine.set_feature_style(on_ground, &style, None);

    let rising: Vec<(f64, f64)> = SPACE_LINE.iter().map(|&(e, n, _)| (e, n)).collect();
    let (points, start, feature) = line_geometry(center, unit, &[&rising]);
    let heights: Vec<f64> = SPACE_LINE.iter().map(|&(.., h)| h).collect();
    let in_space = engine
        .add_lines(&points, &start, &feature, 1, Some(heights), None)
        .expect("a line layer");

    engine.set_feature_style(in_space, &line_style([0.2, 0.4, 0.9, 1.0], 6.0), None);
    engine.set_camera(CENTER.0, CENTER.1, 15.6, 55.0, 20.0);
    draw_loaded(&mut engine);

    let frame = engine.read_frame().expect("a headless frame read back");

    compare("feature-lines", &frame);
}

/// `circles`' points: a grid of 7 × 5, 40 metres apart round the center (metres east and north)
fn circle_points() -> Vec<(f64, f64)> {
    (0..35)
        .map(|i| (f64::from(i % 7 - 3) * 40.0, f64::from(i / 7 - 2) * 40.0))
        .collect()
}

/// `circles`' style of point `i`: its color across the grid, a dark stroke, its radius growing (CSS pixels)
fn circle_style(i: usize) -> [f32; STYLE_FLOATS] {
    let mut floats = [0.0; STYLE_FLOATS];
    let shade = i as f32 / 35.0;

    floats[..4].copy_from_slice(&[0.9 - 0.6 * shade, 0.4, 0.2 + 0.7 * shade, 1.0]);
    floats[4..8].copy_from_slice(&[0.1, 0.1, 0.15, 1.0]);
    floats[12..16].fill(4.0 + (i % 7) as f32 * 1.5);
    floats[20..24].fill(1.5);

    floats
}

/// A circle layer (a GeoJSON's points: `Material::Circles`), facing the screen, tilted: the picture `isard-metal` draws
/// the same layer to (its test `circles`, from the scene's circle layer)
#[test]
fn circles() {
    let mut engine = match Engine::headless(WIDTH, HEIGHT, true, Rc::new(|| {})) {
        Ok(engine) => engine,
        Err(error) => {
            let _ = writeln!(std::io::stderr(), "skipped: no adapter to draw natively ({error})");

            return;
        }
    };
    let center = mercator_center();
    let unit = squares(center, &[]).unit;
    let points: Vec<f64> = circle_points()
        .into_iter()
        .flat_map(|(east, north)| [center.0 + east * unit, center.1 - north * unit])
        .collect();
    let feature: Vec<u32> = (0..35).collect();
    let style: Vec<f32> = (0..35).flat_map(circle_style).collect();
    let id = engine.add_circles(&points, &feature, 35).expect("a circle layer");

    engine.set_feature_style(id, &style, None);
    engine.set_camera(CENTER.0, CENTER.1, 15.6, 55.0, 20.0);
    draw_loaded(&mut engine);

    let frame = engine.read_frame().expect("a headless frame read back");

    compare("circles", &frame);
}

/// Frames a timing draws, after as many to warm up
const TIMED_FRAMES: usize = 200;

/// The CPU time of a frame (`render`: the scene prepared and encoded) and its whole time until the GPU is done, the
/// median of `TIMED_FRAMES` (ms), the camera turned a little each frame (a still map draws none)
fn frame_times(engine: &mut Engine, bearing: f64) -> (f64, f64) {
    let mut times: Vec<(f64, f64)> = (0..2 * TIMED_FRAMES)
        .map(|k| {
            let turn = if k % 2 == 0 { 0.0 } else { 0.001 };

            engine.set_camera(CENTER.0, CENTER.1, 15.6, 55.0, bearing + turn);

            let start = std::time::Instant::now();

            engine.render();

            let cpu = start.elapsed();

            engine.finish_gpu();

            (cpu.as_secs_f64() * 1000.0, start.elapsed().as_secs_f64() * 1000.0)
        })
        .skip(TIMED_FRAMES)
        .collect();
    let median = |times: &mut Vec<(f64, f64)>, pick: fn(&(f64, f64)) -> f64| {
        times.sort_by(|a, b| pick(a).total_cmp(&pick(b)));
        pick(&times[times.len() / 2])
    };

    (median(&mut times, |t| t.0), median(&mut times, |t| t.1))
}

/// The frame of `vector_blocks` at night (the raster, the vector style's fills and blocks, the sun's map, the camera's
/// depth, the night and the lights) timed on wgpu natively: `cargo test --release -p isard-wgpu --test native --
/// --ignored --nocapture frame_time`; `isard-metal`'s `frame_time` times the same frame
#[test]
#[ignore = "a timing, run on a quiet machine"]
fn frame_time() {
    let mut engine = match Engine::headless(WIDTH, HEIGHT, true, Rc::new(|| {})) {
        Ok(engine) => engine,
        Err(error) => {
            let _ = writeln!(std::io::stderr(), "skipped: no adapter to draw natively ({error})");

            return;
        }
    };

    set_network(Some(Rc::new(Server)));
    set_decoder(Some(Rc::new(Png)));
    engine.add_raster(TILES.to_owned(), 0, 19, 1.0, 1.0, None, None, None, None, None);
    add_vector_blocks(&mut engine);
    engine.set_sun(f64::NAN, f64::NAN, 0.0, 0.9);
    engine.set_camera(CENTER.0, CENTER.1, 15.6, 55.0, 20.0);
    draw_loaded(&mut engine);

    let (cpu, whole) = frame_times(&mut engine, 20.0);

    // What it drew: its picture of the frame at the bearing of `vector_blocks`
    engine.set_camera(CENTER.0, CENTER.1, 15.6, 55.0, 20.0);
    engine.render();
    compare(
        "vector-blocks-at-night",
        &engine.read_frame().expect("a headless frame read back"),
    );

    let _ = writeln!(
        std::io::stdout(),
        "wgpu ({}): vector blocks at night (the picture vector_blocks' at night), CPU {cpu:.2} ms, whole frame \
         {whole:.2} ms (median of {TIMED_FRAMES})",
        engine.backend()
    );
}

/// `vector_lines`' style (a basemap's, `basic`'s): a fill, an opaque line, a translucent one, each pixel of which is
/// blended once
const LINE_SUBLAYERS: [u8; 3] = [0, 1, 1];

/// A line of `vector_lines`: its sublayer, its points (metres east and north of the center), its width (CSS pixels)
/// and color
type Line = (u16, &'static [(f64, f64)], f32, [f32; 4]);

/// A road zigzagging across the fill, then a translucent line crossing itself over it
const LINES: [Line; 2] = [
    (
        1,
        &[(-180.0, -60.0), (-60.0, 40.0), (60.0, -40.0), (180.0, 60.0)],
        8.0,
        [0.25, 0.25, 0.3, 1.0],
    ),
    (
        2,
        &[(-120.0, -100.0), (120.0, 100.0), (120.0, -100.0), (-120.0, 100.0)],
        14.0,
        [0.9, 0.3, 0.2, 0.5],
    ),
];

/// `vector_lines`' fill under the lines
const LINES_GROUND: [Square; 1] = [((0.0, 0.0), 400.0, 0.0, [0.35, 0.5, 0.3, 1.0])];

/// A layer of `vector_lines`' style, its one tile: the fill, then the lines (their features after the fill's); its id
fn add_vector_lines(engine: &mut Engine) -> u32 {
    let id = engine.add_vector_tiles().expect("a vector tile layer");
    let center = mercator_center();
    let fill = squares(center, &LINES_GROUND);
    let line_points: Vec<f64> = LINES
        .iter()
        .flat_map(|(_, points, ..)| points.iter())
        .flat_map(|&(east, north)| [center.0 + east * fill.unit, center.1 - north * fill.unit])
        .collect();
    let line_first: Vec<u32> = std::iter::once(0)
        .chain(LINES.iter().scan(0, |end, (_, points, ..)| {
            *end += points.len() as u32;
            Some(*end)
        }))
        .collect();
    let line_feature: Vec<u32> = (1..=LINES.len() as u32).collect();
    let feature_sublayer: Vec<u16> = std::iter::once(0).chain(LINES.iter().map(|&(s, ..)| s)).collect();
    let line_styles = LINES.iter().flat_map(|&(_, _, width, color)| {
        let mut floats = [0.0; STYLE_FLOATS];

        floats[..4].copy_from_slice(&color);
        floats[4..8].copy_from_slice(&color);
        floats[12..16].fill(width);

        floats
    });
    let style: Vec<f32> = fill.style.iter().copied().chain(line_styles).collect();

    engine.set_vector_sublayers(id, &LINE_SUBLAYERS, &[], &[], &[], &[], &[], &[], &[], &[], &[]);
    engine
        .set_vector_tile(
            id,
            0,
            &fill.points,
            &fill.ring_start,
            &fill.polygon_start,
            &fill.feature,
            &[0, 1, 1, 1],
            &line_points,
            &line_first,
            &line_feature,
            &[0, 0, 1, 2],
            &feature_sublayer,
            &[],
            &[],
            &[],
            &[],
            &[],
            1.0 / fill.unit,
        )
        .expect("a vector tile");
    engine.set_feature_style(id, &style, Some(0));

    id
}

/// A basemap's lines (`basic`'s, without its labels): a vector style's fill, an opaque road and a translucent line
/// crossing itself, each pixel of it blended once, tilted: the picture `isard-metal` draws the same layer to (its test
/// `vector_lines`, from the scene's vector layer)
#[test]
fn vector_lines() {
    let mut engine = match Engine::headless(WIDTH, HEIGHT, true, Rc::new(|| {})) {
        Ok(engine) => engine,
        Err(error) => {
            let _ = writeln!(std::io::stderr(), "skipped: no adapter to draw natively ({error})");

            return;
        }
    };

    add_vector_lines(&mut engine);
    engine.set_camera(CENTER.0, CENTER.1, 15.6, 55.0, 20.0);
    draw_loaded(&mut engine);

    let frame = engine.read_frame().expect("a headless frame read back");

    compare("vector-lines", &frame);
}

/// `blocks_with_effects`' effects: the frame greyed (its colors, filtered), then what stands solid warmed (where the
/// scene's depth, read pixel by pixel, has something), the rest left as it is
const EFFECTS: [(&str, bool); 2] = [
    (
        "fn effect(p: vec2<f32>, uv: vec2<f32>) -> vec4<f32> {
  let c = color(uv);
  let grey = dot(c.rgb, vec3<f32>(0.3, 0.59, 0.11));

  return vec4<f32>(mix(c.rgb, vec3<f32>(grey), fx.values[0].x), c.a);
}",
        false,
    ),
    (
        "fn effect(p: vec2<f32>, uv: vec2<f32>) -> vec4<f32> {
  let c = color_at(vec2<i32>(p));
  let d = depth_at(vec2<i32>(p));

  if (d >= 1.0) {
    return c;
  }

  return vec4<f32>(mix(c.rgb, vec3<f32>(1.0, 0.55, 0.2), 0.35), c.a);
}",
        true,
    ),
];

/// The page's effects over the frame: `blocks_alone`'s blocks, greyed, then warmed by the scene's depth (`EFFECTS`):
/// the picture `isard-metal` draws from the scene's effects too
#[test]
fn blocks_with_effects() {
    let mut engine = match Engine::headless(WIDTH, HEIGHT, true, Rc::new(|| {})) {
        Ok(engine) => engine,
        Err(error) => {
            let _ = writeln!(std::io::stderr(), "skipped: no adapter to draw natively ({error})");

            return;
        }
    };
    let center = mercator_center();

    add_blocks(&mut engine, center, &blocks_grid(), 30.0);
    add_blocks(&mut engine, center, &TOWER, 40.0);
    for (order, (source, depth)) in (0..).zip(EFFECTS) {
        let id = engine.add_effect(source, f64::from(order), depth, false);

        engine.set_effect_values(id, &[0.7]);
    }
    engine.set_camera(CENTER.0, CENTER.1, 15.6, 55.0, 20.0);
    draw_loaded(&mut engine);

    let frame = engine.read_frame().expect("a headless frame read back");

    compare("blocks-with-effects", &frame);
}

/// Floats of a feature's style (`setFeatureStyle`): its color, its second color, its two sizes as zoom stops
const STYLE_FLOATS: usize = 32;
/// Metres per Mercator unit at the equator (the world's width)
const WORLD_METRES: f64 = 40_075_016.686;

/// The screen's center in Mercator
fn mercator_center() -> (f64, f64) {
    (
        (CENTER.0 + 180.0) / 360.0,
        (1.0 - CENTER.1.to_radians().tan().asinh() / std::f64::consts::PI) / 2.0,
    )
}

/// Square polygons, a feature each, as the layers take them
struct Squares {
    points: Vec<f64>,
    ring_start: Vec<u32>,
    polygon_start: Vec<u32>,
    feature: Vec<u32>,
    /// `STYLE_FLOATS` per feature: its color (twice), its height
    style: Vec<f32>,
    /// Mercator units per metre there
    unit: f64,
}

/// A square: its place east and north of a center, its side (metres), its height (metres) and color
type Square = ((f64, f64), f64, f64, [f32; 4]);

/// Squares round `center` (Mercator)
fn squares(center: (f64, f64), squares: &[Square]) -> Squares {
    let lat = (std::f64::consts::PI * (1.0 - 2.0 * center.1)).sinh().atan();
    let unit = 1.0 / (WORLD_METRES * lat.cos());
    // A closed ring each
    let points = squares
        .iter()
        .flat_map(|&((east, north), side, _, _)| {
            let (x, y) = (center.0 + east * unit, center.1 - north * unit);
            let half = side / 2.0 * unit;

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
    let count = squares.len() as u32;
    let style = squares
        .iter()
        .flat_map(|&(_, _, height, color)| {
            let mut floats = [0.0; STYLE_FLOATS];

            // The same color at either end of a vector tile's zooms
            floats[..4].copy_from_slice(&color);
            floats[4..8].copy_from_slice(&color);
            floats[12..16].fill(height as f32);

            floats
        })
        .collect();

    Squares {
        points,
        ring_start: (0..=count).map(|i| i * 5).collect(),
        polygon_start: (0..=count).collect(),
        feature: (0..count).collect(),
        style,
        unit,
    }
}

/// An extrusion layer of square blocks round `center` (Mercator), `side` metres each: their place east and north of it
/// (metres), their heights and colors; its id
fn add_blocks(engine: &mut Engine, center: (f64, f64), blocks: &[((f64, f64), f64, [f32; 4])], side: f64) -> u32 {
    let blocks: Vec<_> = blocks
        .iter()
        .map(|&(place, height, color)| (place, side, height, color))
        .collect();
    let squares = squares(center, &blocks);
    let id = engine.add_extrusions().expect("an extrusion layer");

    engine
        .set_extrusion_batch(
            id,
            0,
            &squares.points,
            &squares.ring_start,
            &squares.polygon_start,
            &squares.feature,
            blocks.len(),
            &vec![0; blocks.len()],
            &vec![0.0; blocks.len()],
            1.0 / squares.unit,
        )
        .expect("a batch of blocks");
    engine.set_feature_layer(id, &[0.0, 0.0, 0.0, 0.0, 1.0, 1.0, 1.0, 1.0], 0.0, 24.0, true);
    engine.set_feature_style(id, &squares.style, None);

    id
}

/// Sublayers of the vector style of `vector_blocks`: a fill, solid blocks, translucent blocks
const VECTOR_SUBLAYERS: [u8; 3] = [0, 2, 2];

/// Tile `key` of vector tile layer `id`: squares round `center` (Mercator) as `squares` takes them, each with its
/// sublayer (`VECTOR_SUBLAYERS`, in their order), raised into blocks in the extrusion sublayers
fn add_vector_tile(engine: &mut Engine, (id, key): (u32, u32), center: (f64, f64), tile: &[(u16, Square)]) {
    let (sublayer, shapes): (Vec<u16>, Vec<_>) = tile.iter().copied().unzip();
    let squares = squares(center, &shapes);
    // The first polygon of each sublayer, and the end
    let fill_start: Vec<u32> = (0..=VECTOR_SUBLAYERS.len() as u16)
        .map(|s| sublayer.iter().filter(|&&of| of < s).count() as u32)
        .collect();
    let no_line = [0u32; VECTOR_SUBLAYERS.len() + 1];

    engine
        .set_vector_tile(
            id,
            key,
            &squares.points,
            &squares.ring_start,
            &squares.polygon_start,
            &squares.feature,
            &fill_start,
            &[],
            &[0],
            &[],
            &no_line,
            &sublayer,
            &[],
            &[],
            &[],
            &[],
            &[],
            1.0 / squares.unit,
        )
        .expect("a vector tile");
    engine.set_feature_style(id, &squares.style, Some(key));
}

/// The blocks of `blocks_in_the_sun` alone: no ground, no sun. The picture `isard-metal` draws the same layer to (its
/// test `blocks`, from the scene's extrusion layer), compared with this one: two renderers, one scene
#[test]
fn blocks_alone() {
    let mut engine = match Engine::headless(WIDTH, HEIGHT, true, Rc::new(|| {})) {
        Ok(engine) => engine,
        Err(error) => {
            let _ = writeln!(std::io::stderr(), "skipped: no adapter to draw natively ({error})");

            return;
        }
    };
    let center = mercator_center();

    add_blocks(&mut engine, center, &blocks_grid(), 30.0);
    add_blocks(&mut engine, center, &TOWER, 40.0);
    engine.set_camera(CENTER.0, CENTER.1, 15.6, 55.0, 20.0);
    draw_loaded(&mut engine);

    let frame = engine.read_frame().expect("a headless frame read back");

    compare("blocks-alone", &frame);
}

/// A grid of blocks rising towards its far corner, the middle one under the screen's center
fn blocks_grid() -> Vec<((f64, f64), f64, [f32; 4])> {
    (0..25)
        .map(|i| {
            let (column, row) = (f64::from(i % 5) - 2.0, f64::from(i / 5) - 2.0);
            let shade = 0.4 + 0.12 * (column + 2.0);

            (
                (column * 60.0, row * 60.0),
                12.0 + 6.0 * f64::from(i),
                [shade as f32, 0.55, 0.9 - shade as f32 / 2.0, 1.0],
            )
        })
        .collect()
}

/// A translucent tower beside them: its depth, then its colors
const TOWER: [((f64, f64), f64, [f32; 4]); 1] = [((190.0, 0.0), 150.0, [0.9, 0.3, 0.2, 0.5])];

#[test]
fn blocks_in_the_sun() {
    let mut engine = match Engine::headless(WIDTH, HEIGHT, true, Rc::new(|| {})) {
        Ok(engine) => engine,
        Err(error) => {
            let _ = writeln!(std::io::stderr(), "skipped: no adapter to draw natively ({error})");

            return;
        }
    };
    let center = mercator_center();
    set_network(Some(Rc::new(Server)));
    set_decoder(Some(Rc::new(Png)));
    engine.add_raster(TILES.to_owned(), 0, 19, 1.0, 1.0, None, None, None, None, None);

    let solid = add_blocks(&mut engine, center, &blocks_grid(), 30.0);

    add_blocks(&mut engine, center, &TOWER, 40.0);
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

    // The batch removed between two frames and another put elsewhere: a picking pass drawn before the next frame (from
    // the lists as they were) finds nothing under the removed batch's handles, never the new batch's objects
    engine.remove_extrusion_batch(solid, 0);
    add_blocks(
        &mut engine,
        center,
        &[((900.0, 900.0), 20.0, [0.2, 0.2, 0.2, 1.0])],
        30.0,
    );

    let pick = engine.request_pick(f64::from(WIDTH) / 2.0, f64::from(HEIGHT) / 2.0, None, None);
    let answer = (0..FRAMES)
        .find_map(|_| {
            engine.render();
            engine.take_pick(pick)
        })
        .expect("the pick answered");

    assert_ne!(answer.hit.map(|(layer, _)| layer), Some(solid));
}

/// Tile `key` of `vector_blocks`'s style: a ground under it, blocks rising east, the middle one of the west tile under
/// the screen's center; a translucent tower in the east tile
fn vector_tile(key: u32) -> Vec<(u16, Square)> {
    let west = if key == 0 { -120.0 } else { 60.0 };
    let ground = (0, ((west + 60.0, 0.0), 200.0, 0.0, [0.35, 0.5, 0.3, 1.0]));
    let blocks = (0..9).map(move |i| {
        let (column, row) = (f64::from(i % 3), f64::from(i / 3) - 1.0);
        let shade = 0.4 + 0.15 * column;

        (
            1,
            (
                (west + column * 60.0, row * 60.0),
                30.0,
                15.0 + 5.0 * f64::from(i) + 40.0 * f64::from(key),
                [shade as f32, 0.5, 0.85 - shade as f32 / 2.0, 1.0],
            ),
        )
    });
    let tower = (2, ((190.0, 90.0), 40.0, 160.0, [0.9, 0.3, 0.2, 0.5]));

    std::iter::once(ground)
        .chain(blocks)
        .chain((key == 1).then_some(tower))
        .collect()
}

/// A layer of `vector_blocks`'s style, its two tiles, their walls' windows shown; its id
fn add_vector_blocks(engine: &mut Engine) -> u32 {
    let id = engine.add_vector_tiles().expect("a vector tile layer");

    engine.set_vector_sublayers(id, &VECTOR_SUBLAYERS, &[], &[], &[], &[], &[], &[], &[], &[], &[]);
    for key in 0..2 {
        add_vector_tile(engine, (id, key), mercator_center(), &vector_tile(key));
    }
    engine.set_facades(id, true);

    id
}

/// The vector style's blocks and fills of `vector_blocks` alone: no ground, no sun. The picture `isard-metal` draws the
/// same layer to (its test `vector_blocks`, from the scene's vector layer), compared with this one
#[test]
fn vector_blocks_alone() {
    let mut engine = match Engine::headless(WIDTH, HEIGHT, true, Rc::new(|| {})) {
        Ok(engine) => engine,
        Err(error) => {
            let _ = writeln!(std::io::stderr(), "skipped: no adapter to draw natively ({error})");

            return;
        }
    };

    add_vector_blocks(&mut engine);
    engine.set_camera(CENTER.0, CENTER.1, 15.6, 55.0, 20.0);
    draw_loaded(&mut engine);

    let frame = engine.read_frame().expect("a headless frame read back");

    compare("vector-blocks-alone", &frame);
}

#[test]
fn vector_blocks() {
    let mut engine = match Engine::headless(WIDTH, HEIGHT, true, Rc::new(|| {})) {
        Ok(engine) => engine,
        Err(error) => {
            let _ = writeln!(std::io::stderr(), "skipped: no adapter to draw natively ({error})");

            return;
        }
    };

    set_network(Some(Rc::new(Server)));
    set_decoder(Some(Rc::new(Png)));
    engine.add_raster(TILES.to_owned(), 0, 19, 1.0, 1.0, None, None, None, None, None);

    let id = add_vector_blocks(&mut engine);

    // In the sun: the sun's depth, the frame, the translucent sublayer's two steps
    engine.set_sun(220.0, 35.0, 0.6, 0.0);
    engine.set_camera(CENTER.0, CENTER.1, 15.6, 55.0, 20.0);
    draw_loaded(&mut engine);
    compare(
        "vector-blocks-in-the-sun",
        &engine.read_frame().expect("a headless frame read back"),
    );

    // At night: their windows lit
    engine.set_sun(f64::NAN, f64::NAN, 0.0, 0.9);
    draw_loaded(&mut engine);
    compare(
        "vector-blocks-at-night",
        &engine.read_frame().expect("a headless frame read back"),
    );

    // The block under the screen's center picked
    let pick = engine.request_pick(f64::from(WIDTH) / 2.0, f64::from(HEIGHT) / 2.0, None, None);
    let answer = (0..FRAMES)
        .find_map(|_| {
            engine.render();
            engine.take_pick(pick)
        })
        .expect("the pick answered");

    assert_eq!(answer.hit.map(|(layer, _)| layer), Some(id));
}
