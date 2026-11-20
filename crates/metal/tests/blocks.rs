//! The second renderer's proof (#529): the scenes of `isard-wgpu`'s native tests `blocks_alone` (a grid of blocks and
//! a translucent tower) and `vector_blocks_alone` (a vector style's tiles: a fill, solid blocks with their windows, a
//! translucent tower), no ground, no sun, made by the scene's layers (`isard-scene`) into Metal's memory, prepared from
//! the same camera, drawn by `isard-metal` from their draw lists, and compared with the pictures wgpu drew of them
//! (`crates/engine-wgpu/data/native/`) as the visual tests compare theirs. Without Metal (not an Apple system, no
//! device), a test says so and passes.

#![cfg(target_vendor = "apple")]

use glam::DVec2;
use isard_core::cartography::vector_layer::{Sublayer, SublayerArrays};
use isard_core::cartography::vector_tiles::{self, Polylines, TileFills, TileLines};
use isard_core::city::extrusion::Roofs;
use isard_core::draw::gpu::Gpu;
use isard_core::draw::{DrawList, Resources};
use isard_core::mesh::shapes::Polygons;
use isard_core::view::camera::Camera;
use isard_metal::draw::Renderer;
use isard_scene::Frame;
use isard_scene::extrusions::ExtrusionLayer;
use isard_scene::vectors::{ReadyTile, VectorLayer};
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

/// wgpu's picture `name`, RGBA
fn baseline(name: &str) -> Vec<u8> {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(format!("../engine-wgpu/data/native/{name}.png"));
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

/// The native tests' camera: `blocks_alone`'s, at their size
fn camera() -> Camera {
    let mut camera = Camera::new(CENTER.0, CENTER.1, 15.6);

    camera.set_view(CENTER.0, CENTER.1, 15.6, 55.0, 20.0);
    camera.width = f64::from(WIDTH);
    camera.height = f64::from(HEIGHT);

    camera
}

/// A frame of `camera` on flat ground, by day, with no image of the backend's
fn frame<'a>(gpu: &'a dyn Gpu, (camera, view): (&'a Camera, &'a isard_core::view::camera::View)) -> Frame<'a> {
    Frame {
        gpu,
        camera,
        view,
        pixel_ratio: 1.0,
        relief: None,
        drape: None,
        night: 0.0,
        images: isard_scene::Images::default(),
    }
}

/// `lists` drawn by `renderer` from `view`, written to the test's folder as `metal-<name>.png`, compared with wgpu's
/// picture `name`
fn compare(
    renderer: &Renderer,
    view: &isard_core::view::camera::View,
    lists: &[(&DrawList, &dyn Resources)],
    name: &str,
) {
    let drawn = renderer
        .draw(view, lists, CLEAR, (WIDTH, HEIGHT))
        .unwrap_or_else(|e| panic!("drawn on {}: {e}", renderer.name()));
    let out = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!("metal-{name}.png"));

    write_png(&out, &drawn);

    let max = 35_215.0 * THRESHOLD * THRESHOLD;
    let expected = baseline(name);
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
        "{name}: {:.3} % of the pixels apart from wgpu's, drawn on {}: {}",
        apart * 100.0,
        renderer.name(),
        out.display()
    );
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
    let camera = camera();
    let view = camera.view();
    let frame = frame(gpu, (&camera, &view));

    gpu.release();
    for layer in &mut layers {
        layer.prepare(&frame);
    }

    let lists: Vec<(&DrawList, &dyn Resources)> = layers.iter().map(|l| (l.list(), l as &dyn Resources)).collect();

    compare(&renderer, &view, &lists, "blocks-alone");
}

/// A square of `vector_blocks_alone`'s tiles: its place east and north of the center, its side (metres), its height
/// (metres) and color; and its sublayer (0 the fill, 1 the solid blocks, 2 the translucent ones)
type Square = (u16, ((f64, f64), f64, f64, [f32; 4]));

/// Tile `key` of `vector_blocks_alone` (`isard-wgpu`'s `vector_tile`): a ground under it, blocks rising east, a
/// translucent tower in the east tile
fn vector_tile(key: u32) -> Vec<Square> {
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

/// Tile `key` installed in `layer` as the page API does it (`setVectorTile`, then `setFeatureStyle` with the key):
/// its squares round `center`, tessellated flat, each its feature, styled
fn add_vector_tile(layer: &mut VectorLayer, gpu: &dyn Gpu, (key, center): (u32, DVec2), squares: &[Square]) {
    let lat = (std::f64::consts::PI * (1.0 - 2.0 * center.y)).sinh().atan();
    let unit = 1.0 / (WORLD_METRES * lat.cos());
    let points: Vec<DVec2> = squares
        .iter()
        .flat_map(|&(_, ((east, north), side, _, _))| {
            let at = DVec2::new(center.x + east * unit, center.y - north * unit);
            let half = side / 2.0 * unit;

            [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0), (-1.0, -1.0)]
                .map(|(x, y)| at + DVec2::new(x, y) * half)
        })
        .collect();
    let count = squares.len() as u32;
    let ring_start: Vec<u32> = (0..=count).map(|i| i * 5).collect();
    let polygon_start: Vec<u32> = (0..=count).collect();
    let feature: Vec<u32> = (0..count).collect();
    let sublayer: Vec<u16> = squares.iter().map(|&(s, _)| s).collect();
    // The first polygon of each sublayer, and the end
    let fill_start: Vec<u32> = (0..=3u16)
        .map(|s| sublayer.iter().filter(|&&of| of < s).count() as u32)
        .collect();
    let raised = layer.raised();
    let fills = TileFills {
        polygons: Polygons {
            points: &points,
            ring_start: &ring_start,
            polygon_start: &polygon_start,
        },
        feature: &feature,
        start: &fill_start,
        raised: &raised,
        tile: None,
        roofs: Roofs {
            metres: 1.0 / unit,
            ..Roofs::default()
        },
    };
    let lines = TileLines {
        lines: Polylines {
            points: &[],
            start: &[0],
            feature: &[],
        },
        start: &[0; 4],
    };
    let mesh = vector_tiles::tessellate(&fills, &lines, false);
    let ready = ReadyTile {
        vertices: bytemuck::cast_slice(&mesh.vertices),
        indices: &mesh.indices,
        fill_ranges: mesh.fill_ranges,
        prism: mesh.prism,
        pieces: bytemuck::cast_slice(&mesh.pieces),
        line_table: &mesh.line_table,
        line_ranges: mesh.line_ranges,
        blocks: bytemuck::cast_slice(&mesh.blocks),
        block_indices: &mesh.block_indices,
        block_ranges: mesh.block_ranges,
        min: mesh.min,
        max: mesh.max,
    };
    let style: Vec<f32> = squares
        .iter()
        .flat_map(|&(_, (_, _, height, color))| {
            let mut floats = [0.0; STYLE_FLOATS];

            // The same color at either end of a vector tile's zooms
            floats[..4].copy_from_slice(&color);
            floats[4..8].copy_from_slice(&color);
            floats[12..16].fill(height as f32);

            floats
        })
        .collect();

    layer
        .install(gpu, key, &ready, (&fills, &sublayer))
        .expect("a vector tile");
    for features in layer.features(Some(key)) {
        features.set_style(gpu, &style);
    }
}

#[test]
fn vector_blocks() {
    let Some(renderer) = Renderer::new() else {
        let _ = writeln!(std::io::stderr(), "skipped: no Metal device");

        return;
    };
    let gpu = renderer.memory();
    let mut layer = VectorLayer::new(gpu);

    // A fill, solid blocks, translucent blocks (`isard-wgpu`'s `VECTOR_SUBLAYERS`), as `setVectorSublayers` parses them
    layer.sublayers = Sublayer::parse(&SublayerArrays {
        kinds: &[0, 2, 2],
        zooms: &[],
        visible: &[],
        dashes: &[],
        opacities: &[],
        caps: &[],
        lit: &[],
        joins: &[],
        translates: &[],
        patterned: &[],
    });
    for key in 0..2 {
        add_vector_tile(&mut layer, gpu, (key, mercator_center()), &vector_tile(key));
    }
    layer.facades = true;

    let camera = camera();
    let view = camera.view();
    let frame = frame(gpu, (&camera, &view));

    gpu.release();
    if layer.prepare(&frame) {
        layer.finish(&frame, None);
    }

    compare(&renderer, &view, &[(&layer.list, &layer)], "vector-blocks-alone");
}
