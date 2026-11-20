//! The second renderer's proof (#529): the blocks of `isard-wgpu`'s native test `blocks_alone` (a grid of blocks and a
//! translucent tower, no ground, no sun), made by the scene's extrusion layer (`isard-scene`) into Metal's memory,
//! prepared from the same camera, drawn by `isard-metal` from its draw list, and compared with the picture wgpu drew
//! of them (`crates/engine-wgpu/data/native/blocks-alone.png`) as the visual tests compare theirs. Without Metal (not
//! an Apple system, no device), the test says so and passes.

#![cfg(target_vendor = "apple")]

use glam::DVec2;
use isard_core::city::extrusion::Roofs;
use isard_core::draw::Resources;
use isard_core::draw::gpu::Gpu;
use isard_core::mesh::shapes::Polygons;
use isard_core::view::camera::Camera;
use isard_metal::draw::Renderer;
use isard_scene::Frame;
use isard_scene::extrusions::ExtrusionLayer;
use std::io::Write;
use std::path::PathBuf;

/// The native tests' size, color threshold and share of differing pixels that fails
const WIDTH: u32 = 640;
const HEIGHT: u32 = 400;
const THRESHOLD: f64 = 0.1;
const MAX_DIFF: f64 = 0.005;
/// Where the camera looks (`blocks_alone`'s)
const CENTER: (f64, f64) = (6.865, 45.832);
/// The frame's background where nothing is drawn (wgpu's, no ground)
const CLEAR: [f64; 4] = [242.0 / 255.0, 242.0 / 255.0, 240.0 / 255.0, 1.0];
/// Floats of a feature's style, and metres per Mercator unit at the equator
const STYLE_FLOATS: usize = 32;
const WORLD_METRES: f64 = 40_075_016.686;

/// A block: its place east and north of the center (metres), its height (metres) and color
type Block = ((f64, f64), f64, [f32; 4]);

/// `blocks_alone`'s grid of blocks rising towards its far corner
fn grid() -> Vec<Block> {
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

/// `blocks_alone`'s translucent tower
const TOWER: [Block; 1] = [((190.0, 0.0), 150.0, [0.9, 0.3, 0.2, 0.5])];

/// The screen's center in Mercator
fn mercator_center() -> DVec2 {
    DVec2::new(
        (CENTER.0 + 180.0) / 360.0,
        (1.0 - CENTER.1.to_radians().tan().asinh() / std::f64::consts::PI) / 2.0,
    )
}

/// An extrusion layer of square blocks `side` metres each round `center`, as `blocks_alone` adds them through the page
/// API (`setExtrusionBatch`, `setFeatureStyle`)
fn layer(gpu: &dyn Gpu, center: DVec2, blocks: &[Block], side: f64) -> ExtrusionLayer {
    let lat = (std::f64::consts::PI * (1.0 - 2.0 * center.y)).sinh().atan();
    let unit = 1.0 / (WORLD_METRES * lat.cos());
    let points: Vec<DVec2> = blocks
        .iter()
        .flat_map(|&((east, north), _, _)| {
            let at = DVec2::new(center.x + east * unit, center.y - north * unit);
            let half = side / 2.0 * unit;

            [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0), (-1.0, -1.0)]
                .map(|(x, y)| at + DVec2::new(x, y) * half)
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
            floats[4..8].copy_from_slice(&color);
            floats[12..16].fill(height as f32);

            floats
        })
        .collect();
    let zeros = vec![0; blocks.len()];
    let heights = vec![0.0; blocks.len()];
    let mut layer = ExtrusionLayer::new(gpu);

    layer
        .set_batch(
            gpu,
            0,
            (
                &Polygons {
                    points: &points,
                    ring_start: &ring_start,
                    polygon_start: &polygon_start,
                },
                &feature,
                blocks.len(),
            ),
            Roofs {
                shapes: &zeros,
                heights: &heights,
                metres: 1.0 / unit,
                ..Roofs::default()
            },
        )
        .expect("a batch of blocks");
    for features in layer.features(None) {
        features.set_style(gpu, &style);
    }

    layer
}

/// pixelmatch's color distance between two opaque pixels (YIQ, squared, weighted)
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

/// The wgpu picture, RGBA
fn baseline() -> Vec<u8> {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../engine-wgpu/data/native/blocks-alone.png");
    let mut reader = png::Decoder::new(std::io::Cursor::new(std::fs::read(&path).expect("wgpu's picture")))
        .read_info()
        .expect("a PNG");
    let mut pixels = vec![0; reader.output_buffer_size().expect("its size")];
    let info = reader.next_frame(&mut pixels).expect("its pixels");

    assert_eq!((info.width, info.height), (WIDTH, HEIGHT), "wgpu's picture's size");
    pixels.truncate(info.buffer_size());

    pixels
}

/// `pixels` written as a PNG at `path`
fn write_png(path: &PathBuf, pixels: &[u8]) {
    let file = std::fs::File::create(path).expect("the picture's file");
    let mut encoder = png::Encoder::new(std::io::BufWriter::new(file), WIDTH, HEIGHT);

    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    encoder
        .write_header()
        .and_then(|mut writer| writer.write_image_data(pixels))
        .expect("the picture written");
}

#[test]
fn blocks() {
    let Some(renderer) = Renderer::new() else {
        let _ = writeln!(std::io::stderr(), "skipped: no Metal device");

        return;
    };
    let gpu = renderer.memory();
    let center = mercator_center();
    let mut layers = [layer(gpu, center, &grid(), 30.0), layer(gpu, center, &TOWER, 40.0)];
    let mut camera = Camera::new(CENTER.0, CENTER.1, 15.6);

    camera.set_view(CENTER.0, CENTER.1, 15.6, 55.0, 20.0);
    camera.width = f64::from(WIDTH);
    camera.height = f64::from(HEIGHT);

    let view = camera.view();
    let frame = Frame {
        gpu,
        camera: &camera,
        view: &view,
        pixel_ratio: 1.0,
        relief: None,
        drape: None,
        night: 0.0,
        images: isard_scene::Images::default(),
    };

    gpu.release();
    for layer in &mut layers {
        layer.prepare(&frame);
    }

    let lists: Vec<(&isard_core::draw::DrawList, &dyn Resources)> =
        layers.iter().map(|l| (l.list(), l as &dyn Resources)).collect();
    let drawn = renderer
        .draw(&view, &lists, CLEAR, (WIDTH, HEIGHT))
        .unwrap_or_else(|e| panic!("drawn on {}: {e}", renderer.name()));
    let out = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("metal-blocks.png");

    write_png(&out, &drawn);

    let max = 35_215.0 * THRESHOLD * THRESHOLD;
    let expected = baseline();
    let apart = drawn
        .as_chunks::<4>()
        .0
        .iter()
        .zip(expected.as_chunks::<4>().0)
        .filter(|(a, b)| color_delta(**a, **b) > max)
        .count() as f64
        / f64::from(WIDTH * HEIGHT);

    assert!(
        apart <= MAX_DIFF,
        "{:.3} % of the pixels apart from wgpu's, drawn on {}: {}",
        apart * 100.0,
        renderer.name(),
        out.display()
    );
}
