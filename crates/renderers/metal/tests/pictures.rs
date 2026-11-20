//! The second renderer's proof (#529): the scenes of `isard-wgpu`'s native tests `blocks_alone` (a grid of blocks and
//! a translucent tower), `vector_blocks_alone` (a vector style's tiles: a fill, solid blocks with their windows, a
//! translucent tower), no ground, no sun, and `raster_alone` (the ground: a raster layer over Web Mercator's plane, its
//! tiles in a pool written as the host's images are copied in), made by the scene (`isard-scene`) into Metal's memory,
//! prepared from the same camera, drawn by `isard-metal` from their draw lists, and compared with the pictures wgpu drew
//! of them (`crates/renderers/wgpu/data/native/`) as the visual tests compare theirs. Without Metal (not an Apple system,
//! no device), a test says so and passes.

#![cfg(target_vendor = "apple")]

use glam::DVec2;
use isard_core::cartography::symbols::{self as symbols_core, collision};
use isard_core::cartography::vector_layer::{Sublayer, SublayerArrays};
use isard_core::cartography::vector_tiles::{self, TileFills, TileLines};
use isard_core::city::extrusion::Roofs;
use isard_core::city::models::Instance;
use isard_core::draw::effect::EffectDraw;
use isard_core::draw::gpu::ArrayFormat;
use isard_core::draw::gpu::Gpu;
use isard_core::draw::graph::Drawn;
use isard_core::draw::{DrawList, Resources};
use isard_core::mesh::polylines::Polylines;
use isard_core::mesh::shapes::Polygons;
use isard_core::networks::NetworkStyle;
use isard_core::pick;
use isard_core::raster::cache::Motion;
use isard_core::relief::terrain_levels;
use isard_core::style::stops_of;
use isard_core::view::camera::Camera;
use isard_core::view::camera::ReliefTops;
use isard_core::view::tiles::TileId;
use isard_metal::draw::Renderer;
use isard_scene::Frame;
use isard_scene::backdrop::{Backdrop, depth};
use isard_scene::cartography::symbols::SymbolLayer;
use isard_scene::cartography::vectors::{ReadyTile, VectorLayer};
use isard_scene::city::extrusions::ExtrusionLayer;
use isard_scene::city::meshes::Mesh as SceneMesh;
use isard_scene::city::models::ModelLayer;
use isard_scene::data::circles::CircleLayer;
use isard_scene::data::fills::FillLayer;
use isard_scene::data::lines::LineLayer;
use isard_scene::data::volumes::VolumeLayer;
use isard_scene::effects::Effects;
use isard_scene::graph::{Scene, Targets, walk};
use isard_scene::ground::{Clock, Grid, Ground, Look};
use isard_scene::networks::network::NetworkLayer;
use isard_scene::raster::{Kind, RasterTiles};
use isard_scene::shadows::{Shadows, Sun};
use isard_scene::weather::flow::FlowLayer;
use isard_weather::flow::Spawn;
use std::io::Write;
use std::path::PathBuf;
use std::rc::Rc;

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

/// A PNG's size and pixels, RGBA (a model's image)
fn decode_png(bytes: &[u8]) -> (u32, u32, Vec<u8>) {
    let mut reader = png::Decoder::new(std::io::Cursor::new(bytes.to_vec()))
        .read_info()
        .expect("a PNG");
    let mut pixels = vec![0; reader.output_buffer_size().expect("its size")];
    let info = reader.next_frame(&mut pixels).expect("its pixels");

    pixels.truncate(info.buffer_size());

    (info.width, info.height, pixels)
}

/// wgpu's picture `name`, RGBA
fn baseline(name: &str) -> Vec<u8> {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(format!("../wgpu/data/native/{name}.png"));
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
        sun: None,
        pixel_ratio: 1.0,
        relief: None,
        drape: None,
        night: 0.0,
        canvas: (WIDTH, HEIGHT),
        effect_ids: false,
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
    let scene = Scene {
        view,
        backdrop: None,
        layers: lists.to_vec(),
        shadows: None,
    };

    compare_nodes(renderer, &walk(&scene, &Targets::default()), name);
}

/// A scene under `sun` drawn through the frame's graph (`walk`) and compared with wgpu's picture `name`: the `solid`
/// lists' depth from the sun into its map and from the camera, then the frame (the ground, the lists, the shadows and
/// the night multiplied into them, the lists' lights added on the depth drawn)
fn compare_sunlit(
    renderer: &Renderer,
    (view, ground): (&isard_core::view::camera::View, (&DrawList, &dyn Resources)),
    solid: &[(&DrawList, &dyn Resources)],
    (sun, name): (Sun, &str),
) {
    let gpu = renderer.memory();
    let mut shadows = Shadows::new(gpu, sun);
    let sun_view = shadows.sun_view(view);
    let mut targets = Targets::default();

    targets
        .prepare(gpu, (WIDTH, HEIGHT), (true, true, false))
        .expect("the frame's targets");
    shadows.prepare(
        gpu,
        (view, &sun_view),
        ((WIDTH, HEIGHT), true),
        (
            targets.camera_depth().expect("the camera's depth"),
            targets.sun_map().expect("the sun's map"),
        ),
    );

    let scene = Scene {
        view,
        backdrop: None,
        layers: std::iter::once(ground).chain(solid.iter().copied()).collect(),
        shadows: Some((&shadows, &sun_view)),
    };

    compare_nodes(renderer, &walk(&scene, &targets), name);
}

/// The frame's `nodes` drawn by `renderer` in turn, written to the test's folder as `metal-<name>.png`, compared with
/// wgpu's picture `name`
fn compare_nodes(renderer: &Renderer, nodes: &[Drawn<'_>], name: &str) {
    compare_with_effects(renderer, (nodes, &[]), name);
}

/// The same, the page's `effects` drawn over the frame
fn compare_with_effects(renderer: &Renderer, (nodes, effects): (&[Drawn<'_>], &[EffectDraw<'_>]), name: &str) {
    let drawn = renderer
        .draw_nodes(nodes, effects, CLEAR, (WIDTH, HEIGHT))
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
fn add_vector_tile(
    layer: &mut VectorLayer,
    gpu: &dyn Gpu,
    (key, center): (u32, DVec2),
    (squares, lines): (&[Square], &[Line]),
) {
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
    let sublayer: Vec<u16> = squares
        .iter()
        .map(|&(s, _)| s)
        .chain(lines.iter().map(|&(s, ..)| s))
        .collect();
    // The first polygon of each sublayer, and the end; the same of the lines, their features after the polygons'
    let fill_start: Vec<u32> = (0..=3u16)
        .map(|s| squares.iter().filter(|&&(of, _)| of < s).count() as u32)
        .collect();
    let line_start: Vec<u32> = (0..=3u16)
        .map(|s| lines.iter().filter(|&&(of, ..)| of < s).count() as u32)
        .collect();
    let line_points: Vec<f64> = lines
        .iter()
        .flat_map(|(_, points, ..)| points.iter())
        .flat_map(|&(east, north)| [center.x + east * unit, center.y - north * unit])
        .collect();
    let line_first: Vec<u32> = std::iter::once(0)
        .chain(lines.iter().scan(0, |end, (_, points, ..)| {
            *end += points.len() as u32;
            Some(*end)
        }))
        .collect();
    let line_feature: Vec<u32> = (count..count + lines.len() as u32).collect();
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
    let tile_lines = TileLines {
        lines: Polylines {
            points: &line_points,
            start: &line_first,
            feature: &line_feature,
        },
        start: &line_start,
    };
    let mesh = vector_tiles::tessellate(&fills, &tile_lines, false);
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
        .chain(lines.iter().flat_map(|&(_, _, width, color)| {
            let mut floats = [0.0; STYLE_FLOATS];

            floats[..4].copy_from_slice(&color);
            floats[4..8].copy_from_slice(&color);
            floats[12..16].fill(width);

            floats
        }))
        .collect();

    layer
        .install(gpu, key, &ready, (&fills, &sublayer))
        .expect("a vector tile");
    for features in layer.features(Some(key)) {
        features.set_style(gpu, &style);
    }
}

/// A line of `isard-wgpu`'s `vector_lines`: its sublayer, its points (metres east and north of the center), its width
/// (CSS pixels) and color
type Line = (u16, &'static [(f64, f64)], f32, [f32; 4]);

/// `vector_lines`' lines: a road zigzagging across the fill, then a translucent line crossing itself over it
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

/// `isard-wgpu`'s `vector_lines` (`basic`'s basemap without its labels): a vector style's fill, an opaque road and a
/// translucent line crossing itself, each pixel of it blended once (`Stencil::Once`), drawn from the scene's vector
/// layer
#[test]
fn vector_lines() {
    let Some(renderer) = Renderer::new() else {
        let _ = writeln!(std::io::stderr(), "skipped: no Metal device");

        return;
    };
    let gpu = renderer.memory();
    let mut layer = VectorLayer::new(gpu);

    // A fill, two line sublayers (`isard-wgpu`'s `LINE_SUBLAYERS`)
    layer.sublayers = Sublayer::parse(&SublayerArrays {
        kinds: &[0, 1, 1],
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

    let ground: [Square; 1] = [(0, ((0.0, 0.0), 400.0, 0.0, [0.35, 0.5, 0.3, 1.0]))];

    add_vector_tile(&mut layer, gpu, (0, mercator_center()), (&ground, &LINES));

    let camera = camera();
    let view = camera.view();
    let frame = frame(gpu, (&camera, &view));

    gpu.release();
    if layer.prepare(&frame) {
        layer.finish(&frame, None);
    }

    compare(&renderer, &view, &[(&layer.list, &layer)], "vector-lines");
}

/// `isard-wgpu`'s `vector_blocks`' layer: a fill, solid blocks, translucent blocks (its `VECTOR_SUBLAYERS`, as
/// `setVectorSublayers` parses them), its two tiles, their walls' windows shown
fn vector_blocks_layer(gpu: &dyn Gpu) -> VectorLayer {
    let mut layer = VectorLayer::new(gpu);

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
        add_vector_tile(&mut layer, gpu, (key, mercator_center()), (&vector_tile(key), &[]));
    }
    layer.facades = true;

    layer
}

/// Frames a timing draws, after as many to warm up
const TIMED_FRAMES: usize = 200;

/// `isard-wgpu`'s `frame_time` on Metal: the frame of `vector_blocks` at night (the raster, the vector style's fills
/// and blocks, the sun's map, the camera's depth, the night and the lights), each prepared by the scene, walked from
/// its graph and encoded, then drawn: its CPU time and whole time until the GPU is done, the median of
/// `TIMED_FRAMES` (ms), the camera turned a little each frame as wgpu's. `cargo test --release -p isard-metal --test
/// pictures -- --ignored --nocapture frame_time`
#[test]
#[ignore = "a timing, run on a quiet machine"]
fn frame_time() {
    let Some(renderer) = Renderer::new() else {
        let _ = writeln!(std::io::stderr(), "skipped: no Metal device");

        return;
    };
    let gpu = renderer.memory();
    let mut layer = vector_blocks_layer(gpu);
    let mut raster = raster(gpu, &camera().view(), &ReliefTops::default());
    let mut ground = Ground::new(Rc::new(Grid::new(gpu)));
    let mut shadows = Shadows::new(gpu, Sun::new(f64::NAN, f64::NAN, 0.0, 0.9).expect("a night"));
    let mut targets = Targets::default();

    targets
        .prepare(gpu, (WIDTH, HEIGHT), (true, true, false))
        .expect("the frame's targets");

    // The last frame at the native tests' bearing: the picture compared below
    let mut drawn = (0, 0);
    let mut times: Vec<(f64, f64)> = (0..=2 * TIMED_FRAMES)
        .map(|k| {
            let mut camera = camera();

            camera.set_view(CENTER.0, CENTER.1, 15.6, 55.0, if k % 2 == 0 { 20.0 } else { 20.001 });

            let view = camera.view();
            let start = std::time::Instant::now();
            let frame = Frame {
                night: 0.9,
                ..frame(gpu, (&camera, &view))
            };

            gpu.release();
            if layer.prepare(&frame) {
                layer.finish(&frame, None);
            }
            ground.begin_frame();

            let clock = Clock {
                frame: k as u64 + LOADING_FRAMES + 1,
                now: 0.0,
                fade_ms: 0.0,
            };
            let index = ground
                .draw(&view, &mut [&mut raster], None, clock, None)
                .expect("tiles to draw");

            ground.upload(gpu);

            let ground_list = ground.list(index, &view);
            let sun_view = shadows.sun_view(&view);

            shadows.prepare(
                gpu,
                (&view, &sun_view),
                ((WIDTH, HEIGHT), true),
                (
                    targets.camera_depth().expect("the camera's depth"),
                    targets.sun_map().expect("the sun's map"),
                ),
            );

            let scene = Scene {
                view: &view,
                backdrop: None,
                layers: vec![(&ground_list, &ground as &dyn Resources), (&layer.list, &layer)],
                shadows: Some((&shadows, &sun_view)),
            };
            let prepared = start.elapsed().as_secs_f64() * 1000.0;
            let nodes = walk(&scene, &targets);
            let time = renderer
                .time_nodes(&nodes, &[], CLEAR, (WIDTH, HEIGHT))
                .expect("the frame drawn");

            drawn = (time.passes, time.draws);
            if k == 2 * TIMED_FRAMES {
                // What it drew: wgpu's picture of the same frame
                compare_nodes(&renderer, &nodes, "vector-blocks-at-night");
            }

            (prepared + time.cpu, prepared + time.whole)
        })
        .skip(TIMED_FRAMES)
        .collect();
    let median = |times: &mut Vec<(f64, f64)>, pick: fn(&(f64, f64)) -> f64| {
        times.sort_by(|a, b| pick(a).total_cmp(&pick(b)));
        pick(&times[times.len() / 2])
    };
    let (cpu, whole) = (median(&mut times, |t| t.0), median(&mut times, |t| t.1));

    let _ = writeln!(
        std::io::stdout(),
        "Metal ({}): vector blocks at night ({} passes, {} draws, the picture wgpu's), CPU {cpu:.2} ms, whole frame \
         {whole:.2} ms (median of {TIMED_FRAMES}; the frame's textures kept)",
        renderer.name(),
        drawn.0,
        drawn.1
    );
}

/// `isard-wgpu`'s `circles`' points: a grid of 7 × 5, 40 metres apart round the center (metres east and north)
fn circle_points() -> Vec<(f64, f64)> {
    (0..35)
        .map(|i| (f64::from(i % 7 - 3) * 40.0, f64::from(i / 7 - 2) * 40.0))
        .collect()
}

/// `isard-wgpu`'s `circles`' style of point `i`: its color across the grid, a dark stroke, its radius growing (CSS pixels)
fn circle_style(i: usize) -> [f32; STYLE_FLOATS] {
    let mut floats = [0.0; STYLE_FLOATS];
    let shade = i as f32 / 35.0;

    floats[..4].copy_from_slice(&[0.9 - 0.6 * shade, 0.4, 0.2 + 0.7 * shade, 1.0]);
    floats[4..8].copy_from_slice(&[0.1, 0.1, 0.15, 1.0]);
    floats[12..16].fill(4.0 + (i % 7) as f32 * 1.5);
    floats[20..24].fill(1.5);

    floats
}

/// `isard-wgpu`'s `circles`: a circle layer facing the screen, tilted, drawn from the scene's circle layer
/// (`isard_scene::data::circles`)
/// `circles`' layer: its discs round `center` (`unit` Mercator units a metre), styled
fn circle_layer(gpu: &dyn Gpu, center: DVec2, unit: f64) -> CircleLayer {
    let points: Vec<f64> = circle_points()
        .into_iter()
        .flat_map(|(east, north)| [center.x + east * unit, center.y - north * unit])
        .collect();
    let feature: Vec<u32> = (0..35).collect();
    let style: Vec<f32> = (0..35).flat_map(circle_style).collect();
    let mut layer = CircleLayer::new(gpu, (&points, &feature), 35).expect("a circle layer");

    layer.features.set_style(gpu, &style);

    layer
}

#[test]
fn circles() {
    let Some(renderer) = Renderer::new() else {
        let _ = writeln!(std::io::stderr(), "skipped: no Metal device");

        return;
    };
    let gpu = renderer.memory();
    let center = mercator_center();
    let mut layer = circle_layer(gpu, center, unit_at(center));
    let camera = camera();
    let view = camera.view();
    let frame = frame(gpu, (&camera, &view));

    gpu.release();
    layer.prepare(&frame);
    compare(&renderer, &view, &[(layer.list(), &layer)], "circles");
}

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
fn line_geometry(center: DVec2, unit: f64, lines: &[&[(f64, f64)]]) -> (Vec<f64>, Vec<u32>, Vec<u32>) {
    let points = lines
        .iter()
        .flat_map(|points| points.iter())
        .flat_map(|&(east, north)| [center.x + east * unit, center.y - north * unit])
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
fn fill_geometry(center: DVec2, unit: f64, polygons: &[&[&[(f64, f64)]]]) -> (Vec<f64>, Vec<u32>, Vec<u32>) {
    let rings: Vec<&[(f64, f64)]> = polygons.iter().flat_map(|rings| rings.iter().copied()).collect();
    let points = rings
        .iter()
        .flat_map(|ring| ring.iter())
        .flat_map(|&(east, north)| [center.x + east * unit, center.y - north * unit])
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

/// Mercator units a metre at `center`
fn unit_at(center: DVec2) -> f64 {
    let lat = (std::f64::consts::PI * (1.0 - 2.0 * center.y)).sinh().atan();

    1.0 / (WORLD_METRES * lat.cos())
}

/// `isard-wgpu`'s `feature_fills`: a fill layer on flat ground (a square with a hole, a triangle over it,
/// translucent), drawn from the scene's fill layer (`isard_scene::data::fills`)
#[test]
fn feature_fills() {
    let Some(renderer) = Renderer::new() else {
        let _ = writeln!(std::io::stderr(), "skipped: no Metal device");

        return;
    };
    let gpu = renderer.memory();
    let center = mercator_center();
    let (points, ring_start, polygon_start) = fill_geometry(center, unit_at(center), &FILL_POLYGONS);
    let points = isard_core::view::anchor::points(&points);
    let polygons = Polygons {
        points: &points,
        ring_start: &ring_start,
        polygon_start: &polygon_start,
    };
    let mut fills = FillLayer::new(gpu, &polygons, &[0, 1], 2).expect("a fill layer");
    let style: Vec<f32> = FILL_COLORS.iter().flat_map(|&color| fill_style(color)).collect();

    fills.features.set_style(gpu, &style);

    let camera = camera();
    let view = camera.view();
    let frame = frame(gpu, (&camera, &view));

    gpu.release();
    fills.prepare(&frame);
    compare(&renderer, &view, &[(fills.list(), &fills)], "feature-fills");
}

/// `isard-wgpu`'s `fills_over_relief`: a fill layer of one color over `raster_over_relief`'s ground, a shadow volume
/// counted behind the ground then colored, drawn from the scene's fill layer
#[test]
fn fills_over_relief() {
    let Some(renderer) = Renderer::new() else {
        let _ = writeln!(std::io::stderr(), "skipped: no Metal device");

        return;
    };
    let gpu = renderer.memory();
    let mut camera = Camera::new(CENTER.0, CENTER.1, 10.0);

    camera.set_view(CENTER.0, CENTER.1, 10.0, 70.0, 30.0);
    camera.width = f64::from(WIDTH);
    camera.height = f64::from(HEIGHT);

    let mut relief = relief(gpu, &mut camera);
    let view = camera.view();
    let tops = ReliefTops::new(relief.tops(1.0));
    let mut raster = raster(gpu, &view, &tops);
    let mut ground = Ground::new(Rc::new(Grid::new(gpu)));
    let clock = Clock {
        frame: LOADING_FRAMES + 1,
        now: 0.0,
        fade_ms: 0.0,
    };
    let index = ground
        .draw(&view, &mut [&mut raster], Some((&mut relief, 1.0)), clock, None)
        .expect("tiles to draw");

    ground.upload(gpu);

    let list = ground.list(index, &view);
    let center = mercator_center();
    let (points, ring_start, polygon_start) = fill_geometry(center, unit_at(center) * 1000.0, &[&RELIEF_POLYGON]);
    let points = isard_core::view::anchor::points(&points);
    let polygons = Polygons {
        points: &points,
        ring_start: &ring_start,
        polygon_start: &polygon_start,
    };
    let mut fills = FillLayer::new(gpu, &polygons, &[0], 1).expect("a fill layer");

    fills.features.set_style(gpu, &fill_style([0.95, 0.6, 0.1, 0.6]));

    let frame = Frame {
        relief: Some((&relief, 1.0)),
        ..frame(gpu, (&camera, &view))
    };

    fills.prepare(&frame);
    compare(
        &renderer,
        &view,
        &[(&list, &ground), (fills.list(), &fills)],
        "fills-over-relief",
    );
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

/// `isard-wgpu`'s `feature_volumes`: a volume layer (a square with a hole from the ground, a triangle in the air over
/// it), drawn from the scene's volume layer (`isard_scene::data::volumes`)
#[test]
fn feature_volumes() {
    let Some(renderer) = Renderer::new() else {
        let _ = writeln!(std::io::stderr(), "skipped: no Metal device");

        return;
    };
    let gpu = renderer.memory();
    let center = mercator_center();
    let (points, ring_start, polygon_start) = fill_geometry(center, unit_at(center), &FILL_POLYGONS);
    let points = isard_core::view::anchor::points(&points);
    let polygons = Polygons {
        points: &points,
        ring_start: &ring_start,
        polygon_start: &polygon_start,
    };
    let mut volumes = VolumeLayer::new(gpu, &polygons, &[0, 1], 2).expect("a volume layer");
    let style: Vec<f32> = FILL_COLORS.iter().flat_map(|&color| volume_style(color)).collect();

    volumes.features.set_style(gpu, &style);
    volumes.set_heights(gpu, &VOLUME_HEIGHTS);

    let camera = camera();
    let view = camera.view();
    let frame = frame(gpu, (&camera, &view));

    gpu.release();
    volumes.prepare(&frame);
    compare(&renderer, &view, &[(volumes.list(), &volumes)], "feature-volumes");
}

/// A network's grid: `side` × `side` nodes `spacing` metres apart round `center` (`unit` Mercator units a metre), each
/// joined to its east and south neighbours; its nodes (Mercator, interleaved), its edges, and the values of a front
/// from the north-west corner (one node unreached)
fn network_grid(center: DVec2, unit: f64, (side, spacing): (u32, f64)) -> (Vec<f64>, Vec<u32>, Vec<f32>) {
    let half = f64::from(side - 1) / 2.0;
    let nodes: Vec<(u32, u32)> = (0..side).flat_map(|j| (0..side).map(move |i| (i, j))).collect();
    let mercator = nodes
        .iter()
        .flat_map(|&(i, j)| {
            let (east, north) = ((f64::from(i) - half) * spacing, (half - f64::from(j)) * spacing);

            [center.x + east * unit, center.y - north * unit]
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

/// `isard-wgpu`'s `network`: a grid of streets on flat ground colored by a front from a corner, drawn from the scene's
/// network (`isard_scene::networks::network`)
#[test]
fn network() {
    let Some(renderer) = Renderer::new() else {
        let _ = writeln!(std::io::stderr(), "skipped: no Metal device");

        return;
    };
    let gpu = renderer.memory();
    let center = mercator_center();
    let (mercator, edges, values) = network_grid(center, unit_at(center), (6, 80.0));
    let style = NetworkStyle::from_floats(&network_style(6.0, (0.0, 0.0), 600.0)).expect("a style");
    let mut network = NetworkLayer::new(gpu, &mercator, &edges, None, None, style).expect("a network");

    network.set_values(gpu, &values);

    let camera = camera();
    let view = camera.view();
    let frame = frame(gpu, (&camera, &view));

    gpu.release();
    network.prepare(&frame, None);
    compare(&renderer, &view, &[(network.list(), &network)], "network");
}

/// `isard-wgpu`'s `network_over_relief`: a network over `raster_over_relief`'s ground, its halo drawn directly
/// before its lines, drawn from the scene's network
#[test]
fn network_over_relief() {
    let Some(renderer) = Renderer::new() else {
        let _ = writeln!(std::io::stderr(), "skipped: no Metal device");

        return;
    };
    let gpu = renderer.memory();
    let mut camera = Camera::new(CENTER.0, CENTER.1, 10.0);

    camera.set_view(CENTER.0, CENTER.1, 10.0, 70.0, 30.0);
    camera.width = f64::from(WIDTH);
    camera.height = f64::from(HEIGHT);

    let mut relief = relief(gpu, &mut camera);
    let view = camera.view();
    let tops = ReliefTops::new(relief.tops(1.0));
    let mut raster = raster(gpu, &view, &tops);
    let mut ground = Ground::new(Rc::new(Grid::new(gpu)));
    let clock = Clock {
        frame: LOADING_FRAMES + 1,
        now: 0.0,
        fade_ms: 0.0,
    };
    let index = ground
        .draw(&view, &mut [&mut raster], Some((&mut relief, 1.0)), clock, None)
        .expect("tiles to draw");

    ground.upload(gpu);

    let list = ground.list(index, &view);
    let center = mercator_center();
    let (mercator, edges, values) = network_grid(center, unit_at(center), (7, 3000.0));
    let style = NetworkStyle::from_floats(&network_style(4.0, (18.0, 0.4), 720.0)).expect("a style");
    let mut network = NetworkLayer::new(gpu, &mercator, &edges, None, None, style).expect("a network");

    network.set_values(gpu, &values);

    let frame = Frame {
        relief: Some((&relief, 1.0)),
        ..frame(gpu, (&camera, &view))
    };

    network.prepare(&frame, None);
    compare(
        &renderer,
        &view,
        &[(&list, &ground), (network.list(), &network)],
        "network-over-relief",
    );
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

/// `isard-wgpu`'s `flow`: wind particles moved for a second on flat ground, their trails drawn from the scene's flow
/// (`isard_scene::weather::flow`)
#[test]
fn flow() {
    let Some(renderer) = Renderer::new() else {
        let _ = writeln!(std::io::stderr(), "skipped: no Metal device");

        return;
    };
    let gpu = renderer.memory();
    let camera = camera();
    let mut flow = FlowLayer::new(gpu, 4096, 16).expect("a flow");
    let (u, v, bounds) = flow_field();
    let spawn = Spawn::new(&camera, camera.view_bounds());

    flow.set_field((4, 4), (u, v), &bounds);
    flow.flow
        .set_style(&FLOW_SPEEDS, &FLOW_COLORS, [2.0, 1.0, 0.0], 80.0, 40.0);
    for _ in 0..FLOW_STEPS {
        flow.step(gpu, 1.0 / 30.0, &spawn);
    }

    let view = camera.view();
    let frame = frame(gpu, (&camera, &view));

    gpu.release();
    flow.prepare(&frame);
    compare(&renderer, &view, &[(flow.list(), &flow)], "flow");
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
fn symbol_labels(center: DVec2, unit: f64) -> (Vec<f64>, Vec<f32>, Vec<f32>, Vec<f32>) {
    const PLACES: [(f64, f64); 4] = [(-150.0, 100.0), (120.0, 80.0), (-60.0, -90.0), (160.0, -120.0)];
    const FILLS: [[f32; 4]; 4] = [
        [0.1, 0.1, 0.15, 1.0],
        [0.6, 0.1, 0.1, 1.0],
        [0.1, 0.3, 0.6, 1.0],
        [0.1, 0.45, 0.2, 1.0],
    ];
    let anchors = PLACES
        .iter()
        .flat_map(|&(east, north)| [center.x + east * unit, center.y - north * unit])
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

/// `isard-wgpu`'s `symbols`: four words of distance field glyphs placed and faded in, drawn from the scene's symbol
/// layer (`isard_scene::cartography::symbols`) over a glyph atlas of the GPU's memory
#[test]
fn symbols() {
    let Some(renderer) = Renderer::new() else {
        let _ = writeln!(std::io::stderr(), "skipped: no Metal device");

        return;
    };
    let gpu = renderer.memory();
    let center = mercator_center();
    let (anchors, boxes, styles, quads) = symbol_labels(center, unit_at(center));
    let atlas = gpu.atlas(ArrayFormat::R8, (64, 64), Some(1)).expect("a glyph atlas");

    gpu.write_region(&atlas, 0, (0, 0), (64, 64), &glyph_page());

    let mut symbols = SymbolLayer::new(gpu).expect("a symbol layer");

    symbols
        .set_labels(gpu, (&anchors, &boxes, &styles), &quads, &[])
        .expect("labels");

    let style = &mut symbols.labels.style;

    style.size = stops_of(&SYMBOL_STOPS).expect("stops");
    style.opacity = style.size;
    (style.min_zoom, style.max_zoom, style.visible, style.occluded) = (0.0, 24.0, true, false);

    let camera = camera();
    let view = camera.view();
    let copies = view.copies();
    let mut grid = collision::Grid::new(camera.width, camera.height);

    symbols.labels.place(
        &symbols_core::Scene {
            camera: &camera,
            view: &view,
            copies: &copies,
            relief: None,
        },
        &mut grid,
        true,
    );
    symbols.labels.commit();

    let frame = Frame {
        images: isard_scene::Images {
            glyphs: Some((atlas.object(), (64, 64))),
            ..isard_scene::Images::default()
        },
        ..frame(gpu, (&camera, &view))
    };

    gpu.release();
    // Faded in: from nothing, then a fade's length on
    symbols.prepare(&frame, 0.0);
    symbols.prepare(&frame, 1000.0);
    compare(&renderer, &view, &[(symbols.list(), &symbols)], "symbols");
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

/// `isard-wgpu`'s `picking`: the same layers (volumes, lines on the ground, discs) picked by Metal's picking pass
/// (`Renderer::pick`) at the same points, each answer as wgpu's (`data/native/picking.txt`)
#[test]
fn picking() {
    let Some(renderer) = Renderer::new() else {
        let _ = writeln!(std::io::stderr(), "skipped: no Metal device");

        return;
    };
    let gpu = renderer.memory();
    let center = mercator_center();
    let unit = unit_at(center);
    let (points, ring_start, polygon_start) = fill_geometry(center, unit, &FILL_POLYGONS);
    let points = isard_core::view::anchor::points(&points);
    let polygons = Polygons {
        points: &points,
        ring_start: &ring_start,
        polygon_start: &polygon_start,
    };
    let mut volumes = VolumeLayer::new(gpu, &polygons, &[0, 1], 2).expect("a volume layer");
    let style: Vec<f32> = FILL_COLORS.iter().flat_map(|&color| volume_style(color)).collect();

    volumes.features.set_style(gpu, &style);
    volumes.set_heights(gpu, &VOLUME_HEIGHTS);

    let ground: Vec<&[(f64, f64)]> = LINES.iter().map(|&(_, points, ..)| points).collect();
    let (points, start, feature) = line_geometry(center, unit, &ground);
    let geometry = Polylines {
        points: &points,
        start: &start,
        feature: &feature,
    };
    let mut lines = LineLayer::new(gpu, &geometry, (&[], false), LINES.len()).expect("a line layer");
    let style: Vec<f32> = LINES
        .iter()
        .flat_map(|&(_, _, width, color)| line_style(color, width))
        .collect();

    lines.features.set_style(gpu, &style);

    let mut circles = circle_layer(gpu, center, unit);
    let camera = camera();
    let view = camera.view();
    let frame = frame(gpu, (&camera, &view));

    gpu.release();
    volumes.prepare(&frame);
    lines.prepare(&frame);
    circles.prepare(&frame);

    let layers: [(&DrawList, &dyn Resources); 3] = [
        (volumes.list(), &volumes),
        (lines.list(), &lines),
        (circles.list(), &circles),
    ];
    let hits: Vec<Picked> = pick_points()
        .into_iter()
        .map(|(x, y)| {
            let block = pick::Block::around((x as i32, y as i32), 0.0, (WIDTH as i32, HEIGHT as i32));
            let pixels = renderer
                .pick(&view, (None, &layers), (WIDTH, HEIGHT), &block)
                .expect("a picking pass");

            ((x, y), block.hit(&pixels, &[0, 1, 2]))
        })
        .collect();

    check_picks("picking", &hits);
}

/// `isard-wgpu`'s `picking_over_relief`: `circles`' discs spread over `raster_over_relief`'s hill, picked by Metal over
/// the relief's depth (the ground's picking steps first), each answer as wgpu's
#[test]
fn picking_over_relief() {
    let Some(renderer) = Renderer::new() else {
        let _ = writeln!(std::io::stderr(), "skipped: no Metal device");

        return;
    };
    let gpu = renderer.memory();
    let mut camera = Camera::new(CENTER.0, CENTER.1, 10.0);

    camera.set_view(CENTER.0, CENTER.1, 10.0, 70.0, 30.0);
    camera.width = f64::from(WIDTH);
    camera.height = f64::from(HEIGHT);

    let mut relief = relief(gpu, &mut camera);
    let view = camera.view();
    let tops = ReliefTops::new(relief.tops(1.0));
    let mut raster = raster(gpu, &view, &tops);
    let mut ground = Ground::new(Rc::new(Grid::new(gpu)));
    let clock = Clock {
        frame: LOADING_FRAMES + 1,
        now: 0.0,
        fade_ms: 0.0,
    };
    let index = ground
        .draw(&view, &mut [&mut raster], Some((&mut relief, 1.0)), clock, None)
        .expect("tiles to draw");

    ground.upload(gpu);

    let list = ground.list(index, &view);
    let center = mercator_center();
    let mut circles = circle_layer(gpu, center, unit_at(center) * RELIEF_CIRCLES);
    let frame = Frame {
        relief: Some((&relief, 1.0)),
        ..frame(gpu, (&camera, &view))
    };

    circles.prepare(&frame);

    let layers: [(&DrawList, &dyn Resources); 1] = [(circles.list(), &circles)];
    let hits: Vec<Picked> = pick_points()
        .into_iter()
        .map(|(x, y)| {
            let block = pick::Block::around((x as i32, y as i32), PICK_RADIUS, (WIDTH as i32, HEIGHT as i32));
            let pixels = renderer
                .pick(&view, (Some((&list, &ground)), &layers), (WIDTH, HEIGHT), &block)
                .expect("a picking pass");

            ((x, y), block.hit(&pixels, &[0]))
        })
        .collect();

    check_picks("picking-over-relief", &hits);
}

/// `picking_over_relief`'s discs: `circles`' spread this many times wider, over kilometres; picked within this radius
/// (CSS pixels: the nearest)
const RELIEF_CIRCLES: f64 = 120.0;
const PICK_RADIUS: f64 = 16.0;

/// Compares Metal's picking answers with wgpu's (`data/native/<name>.txt`)
fn check_picks(name: &str, hits: &[Picked]) {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(format!("../wgpu/data/native/{name}.txt"));

    assert_eq!(
        pick_lines(hits),
        std::fs::read_to_string(&path).expect("wgpu's answers"),
        "{name}"
    );
}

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

/// `isard-wgpu`'s `effect_ids`: `picking`'s layers and an effect reading the features' ids, drawn from the scene's
/// graph (its `ids` node: the picking pass over the canvas into a target, each layer's ordinal in turn)
#[test]
fn effect_ids() {
    let Some(renderer) = Renderer::new() else {
        let _ = writeln!(std::io::stderr(), "skipped: no Metal device");

        return;
    };
    let gpu = renderer.memory();
    let center = mercator_center();
    let unit = unit_at(center);
    let (points, ring_start, polygon_start) = fill_geometry(center, unit, &FILL_POLYGONS);
    let points = isard_core::view::anchor::points(&points);
    let polygons = Polygons {
        points: &points,
        ring_start: &ring_start,
        polygon_start: &polygon_start,
    };
    let mut volumes = VolumeLayer::new(gpu, &polygons, &[0, 1], 2).expect("a volume layer");
    let style: Vec<f32> = FILL_COLORS.iter().flat_map(|&color| volume_style(color)).collect();

    volumes.features.set_style(gpu, &style);
    volumes.set_heights(gpu, &VOLUME_HEIGHTS);

    let ground: Vec<&[(f64, f64)]> = LINES.iter().map(|&(_, points, ..)| points).collect();
    let (points, start, feature) = line_geometry(center, unit, &ground);
    let geometry = Polylines {
        points: &points,
        start: &start,
        feature: &feature,
    };
    let mut lines = LineLayer::new(gpu, &geometry, (&[], false), LINES.len()).expect("a line layer");
    let style: Vec<f32> = LINES
        .iter()
        .flat_map(|&(_, _, width, color)| line_style(color, width))
        .collect();

    lines.features.set_style(gpu, &style);

    let mut circles = circle_layer(gpu, center, unit);
    let camera = camera();
    let view = camera.view();
    let frame = frame(gpu, (&camera, &view));

    gpu.release();
    volumes.prepare(&frame);
    lines.prepare(&frame);
    circles.prepare(&frame);

    let mut effects = Effects::new(gpu);
    let id = effects.add(gpu, IDS_EFFECT, (0.0, false, true));

    effects.set_compiled(id);
    // The layers' ids by their ordinal: any, the effect telling only a layer from none
    effects.set_layers(gpu, &[1, 2, 3]);

    let mut targets = Targets::default();

    targets
        .prepare(gpu, (WIDTH, HEIGHT), (false, false, effects.wants_ids()))
        .expect("the frame's targets");

    let read = (None, targets.ids());

    effects.prepare(gpu, &view, ((WIDTH, HEIGHT), 0.0, 1.0), read);

    let scene = Scene {
        view: &view,
        backdrop: None,
        layers: vec![
            (volumes.list(), &volumes as &dyn Resources),
            (lines.list(), &lines),
            (circles.list(), &circles),
        ],
        shadows: None,
    };

    compare_with_effects(&renderer, (&walk(&scene, &targets), &effects.draws(read)), "effect-ids");
}

/// `isard-wgpu`'s `models`' instances (`Instance::parse`'s numbers each)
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

/// `isard-wgpu`'s `models`: its file (`data/native/model.glb`) decoded here, its image made a mipmapped image of the
/// GPU's memory, drawn from the scene's model layer (`isard_scene::city::models`) at the same instances
#[test]
fn models() {
    let Some(renderer) = Renderer::new() else {
        let _ = writeln!(std::io::stderr(), "skipped: no Metal device");

        return;
    };
    let gpu = renderer.memory();
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../wgpu/data/native/model.glb");
    let bytes = std::fs::read(path).expect("wgpu's model");
    let mut mesh = tiles3d::decode::decode(&bytes, &glam::DMat4::IDENTITY, true, &[], &[]).expect("a model");
    let images = mesh
        .images
        .iter()
        .map(|(bytes, _)| {
            let (width, height, rgba) = decode_png(bytes);
            let image = gpu.image(&rgba, (width, height), true).expect("an image");

            Some((image, rgba.len()))
        })
        .collect();
    let reach = SceneMesh::reach(
        mesh.anchor,
        mesh.primitives
            .iter()
            .flat_map(|p| p.positions.as_chunks::<3>().0.iter().copied()),
    );
    let rig = mesh.rig.take();
    let scene_mesh = SceneMesh::of_decoded(gpu, &mesh, images);
    let mut models = ModelLayer::new(gpu, (Instance::parse(&model_instances()), false));

    models.set_mesh(scene_mesh, rig, reach);

    let camera = camera();
    let view = camera.view();
    let frame = frame(gpu, (&camera, &view));

    models.prepare(&frame);
    compare(&renderer, &view, &[(models.list(), &models)], "models");
}

/// `isard-wgpu`'s `feature_lines`: line layers on the ground (a road, a translucent line crossing itself) and in space
/// (a line rising over them), drawn from the scene's line layers (`isard_scene::data::lines`)
#[test]
fn feature_lines() {
    let Some(renderer) = Renderer::new() else {
        let _ = writeln!(std::io::stderr(), "skipped: no Metal device");

        return;
    };
    let gpu = renderer.memory();
    let center = mercator_center();
    let lat = (std::f64::consts::PI * (1.0 - 2.0 * center.y)).sinh().atan();
    let unit = 1.0 / (WORLD_METRES * lat.cos());
    let ground: Vec<&[(f64, f64)]> = LINES.iter().map(|&(_, points, ..)| points).collect();
    let (points, start, feature) = line_geometry(center, unit, &ground);
    let geometry = Polylines {
        points: &points,
        start: &start,
        feature: &feature,
    };
    let mut on_ground = LineLayer::new(gpu, &geometry, (&[], false), LINES.len()).expect("a line layer");
    let style: Vec<f32> = LINES
        .iter()
        .flat_map(|&(_, _, width, color)| line_style(color, width))
        .collect();

    on_ground.features.set_style(gpu, &style);

    let rising: Vec<(f64, f64)> = SPACE_LINE.iter().map(|&(e, n, _)| (e, n)).collect();
    let (points, start, feature) = line_geometry(center, unit, &[&rising]);
    let heights: Vec<f64> = SPACE_LINE.iter().map(|&(.., h)| h).collect();
    let geometry = Polylines {
        points: &points,
        start: &start,
        feature: &feature,
    };
    let mut in_space = LineLayer::new(gpu, &geometry, (&heights, false), 1).expect("a line layer");

    in_space.features.set_style(gpu, &line_style([0.2, 0.4, 0.9, 1.0], 6.0));

    let camera = camera();
    let view = camera.view();
    let frame = frame(gpu, (&camera, &view));

    gpu.release();
    on_ground.prepare(&frame);
    in_space.prepare(&frame);
    compare(
        &renderer,
        &view,
        &[(on_ground.list(), &on_ground), (in_space.list(), &in_space)],
        "feature-lines",
    );
}

#[test]
fn vector_blocks() {
    let Some(renderer) = Renderer::new() else {
        let _ = writeln!(std::io::stderr(), "skipped: no Metal device");

        return;
    };
    let gpu = renderer.memory();
    let mut layer = vector_blocks_layer(gpu);
    let camera = camera();
    let view = camera.view();
    let frame = frame(gpu, (&camera, &view));

    gpu.release();
    if layer.prepare(&frame) {
        layer.finish(&frame, None);
    }

    compare(&renderer, &view, &[(&layer.list, &layer)], "vector-blocks-alone");

    // Over `raster_alone`'s raster, in the sun, then at night: their windows lit
    let mut raster = raster(gpu, &view, &ReliefTops::default());
    let mut ground = Ground::new(Rc::new(Grid::new(gpu)));
    let clock = Clock {
        frame: 3,
        now: 0.0,
        fade_ms: 0.0,
    };
    let index = ground
        .draw(&view, &mut [&mut raster], None, clock, None)
        .expect("tiles to draw");

    ground.upload(gpu);

    let ground_list = ground.list(index, &view);
    let sunlit = [
        (Sun::new(220.0, 35.0, 0.6, 0.0), 0.0, "vector-blocks-in-the-sun"),
        (Sun::new(f64::NAN, f64::NAN, 0.0, 0.9), 0.9, "vector-blocks-at-night"),
    ];

    for (sun, night, name) in sunlit {
        let frame = Frame { night, ..frame };

        if layer.prepare(&frame) {
            layer.finish(&frame, None);
        }
        compare_sunlit(
            &renderer,
            (&view, (&ground_list, &ground)),
            &[(&layer.list, &layer)],
            (sun.expect("a sun or a night"), name),
        );
    }
}

/// `raster_alone`'s zoom: between two levels, its tiles enlarged
const RASTER_ALONE_ZOOM: f64 = 10.6;
/// The slots of `raster_alone`'s pool
const SLOTS: usize = 256;

/// A tile's pixels as `isard-wgpu`'s native tests serve them: its color, darker squares of 32 pixels, a border of 2
fn tile_pixels(tile: TileId) -> Vec<u8> {
    let (z, x, y) = (u32::from(tile.z), tile.x, tile.y);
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

/// Frames a source is given at most to load what its view wants (each loads what the last one's plan misses)
const LOADING_FRAMES: u64 = 32;

/// How `isard-wgpu` shows a layer added as the native tests add theirs: whole, its colors, unclipped
const SHOWN: Look = Look {
    opacity: 1.0,
    saturation: 1.0,
    clip: [-1e9, 1e9],
};

/// A raster source as `isard-wgpu`'s (the scene's tiles, `RasterTiles`), its tiles of `view` lifted by the relief's
/// `tops` loaded as the host's images are copied in: frame after frame, each the tiles its plan misses
fn raster(gpu: &dyn Gpu, view: &isard_core::view::camera::View, tops: &ReliefTops) -> RasterTiles {
    let kind = Kind {
        zooms: (0, 19),
        slots: SLOTS,
        side: 256,
        elevation: false,
    };
    let mut raster = RasterTiles::new(gpu, kind, SHOWN).expect("a pool");

    for frame in 1..=LOADING_FRAMES {
        raster.want(view, tops, &[]);
        raster.plan_frame(&[], (frame, 0.0), Motion::default());

        let missing = raster.plan().missing.clone();

        if missing.is_empty() {
            break;
        }
        for tile in missing {
            if let Some(slot) = raster.install(tile, None, frame, 0.0) {
                gpu.write_array(raster.pool(), u32::from(slot), &tile_pixels(tile));
            }
        }
    }

    raster
}

/// `isard-wgpu`'s native tests' hill (metres, its radius in degrees) round `CENTER`
const HILL: (f64, f64) = (1500.0, 0.05);

/// The hill's altitudes over `tile` (256², rows from the north), as the native tests' application draws them
fn hill(tile: TileId) -> Vec<f32> {
    let n = f64::from(1u32 << tile.z);

    (0..256 * 256)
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
        .collect()
}

/// The relief of the hill under `camera` (exaggerated 1), loaded as `isard-wgpu`'s engine loads it: frame after frame
/// its tiles the view lifted by the tops so far wants, the camera set at the ground under its center (the application's
/// camera rises and sinks with it)
fn relief(gpu: &dyn Gpu, camera: &mut Camera) -> RasterTiles {
    let kind = Kind {
        zooms: terrain_levels(&camera.body, None),
        slots: SLOTS,
        side: 256,
        elevation: true,
    };
    let mut relief = RasterTiles::new(gpu, kind, SHOWN).expect("a pool");

    for frame in 1..=LOADING_FRAMES {
        let tops = ReliefTops::new(relief.tops(1.0));

        relief.want(&camera.view(), &tops, &[]);
        relief.plan_frame(&[], (frame, 0.0), Motion::default());

        let missing = relief.plan().missing.clone();

        for &tile in &missing {
            relief.install_heights(gpu, tile, &hill(tile), (frame, 0.0));
        }
        if let Some(h) = relief.altitude(mercator_center()) {
            camera.elevation = h;
        }
        if missing.is_empty() {
            break;
        }
    }

    relief
}

/// `isard-wgpu`'s `raster_over_relief`: a raster layer over the hill's relief, the camera tilted (zoom 10, pitch 70°,
/// bearing 30°), the ground lifted and drawn with its depth by the scene's ground from its relief and raster
#[test]
fn raster_over_relief() {
    let Some(renderer) = Renderer::new() else {
        let _ = writeln!(std::io::stderr(), "skipped: no Metal device");

        return;
    };
    let gpu = renderer.memory();
    let mut camera = Camera::new(CENTER.0, CENTER.1, 10.0);

    camera.set_view(CENTER.0, CENTER.1, 10.0, 70.0, 30.0);
    camera.width = f64::from(WIDTH);
    camera.height = f64::from(HEIGHT);

    let mut relief = relief(gpu, &mut camera);
    let view = camera.view();
    let tops = ReliefTops::new(relief.tops(1.0));
    let mut raster = raster(gpu, &view, &tops);
    let mut ground = Ground::new(Rc::new(Grid::new(gpu)));
    let clock = Clock {
        frame: LOADING_FRAMES + 1,
        now: 0.0,
        fade_ms: 0.0,
    };
    let index = ground
        .draw(&view, &mut [&mut raster], Some((&mut relief, 1.0)), clock, None)
        .expect("tiles to draw");

    ground.upload(gpu);

    let list = ground.list(index, &view);

    compare(&renderer, &view, &[(&list, &ground)], "raster-over-relief");
}

/// `isard-wgpu`'s `raster_alone`: a raster layer over Web Mercator's plane from above, turned, its tiles covering the
/// frame, drawn by the scene's ground (`isard_scene::ground`) from its draw list
#[test]
fn raster_alone() {
    let Some(renderer) = Renderer::new() else {
        let _ = writeln!(std::io::stderr(), "skipped: no Metal device");

        return;
    };
    let gpu = renderer.memory();
    let mut camera = Camera::new(CENTER.0, CENTER.1, RASTER_ALONE_ZOOM);

    camera.set_view(CENTER.0, CENTER.1, RASTER_ALONE_ZOOM, 0.0, 30.0);
    camera.width = f64::from(WIDTH);
    camera.height = f64::from(HEIGHT);

    let view = camera.view();
    let mut raster = raster(gpu, &view, &ReliefTops::default());
    let mut ground = Ground::new(Rc::new(Grid::new(gpu)));
    let clock = Clock {
        frame: 3,
        now: 0.0,
        fade_ms: 0.0,
    };
    let index = ground
        .draw(&view, &mut [&mut raster], None, clock, None)
        .expect("tiles to draw");

    ground.upload(gpu);

    let list = ground.list(index, &view);

    compare(&renderer, &view, &[(&list, &ground)], "raster-alone");
}

/// `isard-wgpu`'s `blocks_in_the_sun`: `blocks_alone`'s blocks over `raster_alone`'s raster, the sun casting their
/// shadows (azimuth 220°, altitude 35°, opacity 0.6): the blocks' depth drawn from the sun into its map and from the
/// camera, then the frame, the ground and the blocks, and the shadows multiplied into it (`isard_scene::shadows`), the
/// passes of the frame's graph drawn by `isard-metal` in turn (`Renderer::draw_nodes`)
#[test]
fn blocks_in_the_sun() {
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

    // The ground: `raster_alone`'s raster under the camera
    let mut raster = raster(gpu, &view, &ReliefTops::default());
    let mut ground = Ground::new(Rc::new(Grid::new(gpu)));
    let clock = Clock {
        frame: 3,
        now: 0.0,
        fade_ms: 0.0,
    };
    let index = ground
        .draw(&view, &mut [&mut raster], None, clock, None)
        .expect("tiles to draw");

    ground.upload(gpu);

    let ground_list = ground.list(index, &view);

    let blocks: Vec<(&DrawList, &dyn Resources)> = layers.iter().map(|l| (l.list(), l as &dyn Resources)).collect();

    compare_sunlit(
        &renderer,
        (&view, (&ground_list, &ground)),
        &blocks,
        (
            Sun::new(220.0, 35.0, 0.6, 0.0).expect("a sun casting shadows"),
            "blocks-in-the-sun",
        ),
    );
}

/// `globe_alone`'s zoom: the whole globe in the frame
const GLOBE_ALONE_ZOOM: f64 = 1.2;

/// `isard-wgpu`'s `EFFECTS`: the frame greyed (its colors, filtered), then what stands solid warmed (where the scene's
/// depth has something)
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

/// `isard-wgpu`'s `blocks_with_effects`: `blocks_alone`'s blocks, the camera's depth drawn, then the page's effects over
/// the frame from the scene's (`isard_scene::effects`), each from the last one's image into the next
#[test]
fn blocks_with_effects() {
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

    let mut effects = Effects::new(gpu);

    for (order, (source, depth)) in (0..).zip(EFFECTS) {
        let id = effects.add(gpu, source, (f64::from(order), depth, false));

        effects.set_values(id, &[0.7]);
        effects.set_compiled(id);
    }

    let mut targets = Targets::default();

    targets
        .prepare(
            gpu,
            (WIDTH, HEIGHT),
            (false, effects.wants_depth(), effects.wants_ids()),
        )
        .expect("the frame's targets");

    let read = (targets.camera_depth(), None);

    effects.prepare(gpu, &view, ((WIDTH, HEIGHT), 0.0, 1.0), read);

    let scene = Scene {
        view: &view,
        backdrop: None,
        layers: layers.iter().map(|l| (l.list(), l as &dyn Resources)).collect(),
        shadows: None,
    };

    compare_with_effects(
        &renderer,
        (&walk(&scene, &targets), &effects.draws(read)),
        "blocks-with-effects",
    );
}

/// `isard-wgpu`'s `globe_alone`: the globe seen from afar, no layer, drawn by the scene's backdrop
/// (`isard_scene::backdrop`: space, its stars and halo, the globe's sphere) from its draw list
#[test]
fn globe_alone() {
    let Some(renderer) = Renderer::new() else {
        let _ = writeln!(std::io::stderr(), "skipped: no Metal device");

        return;
    };
    let gpu = renderer.memory();
    let mut camera = Camera::new(CENTER.0, CENTER.1, GLOBE_ALONE_ZOOM);

    camera.globe = true;
    camera.set_view(CENTER.0, CENTER.1, GLOBE_ALONE_ZOOM, 0.0, 0.0);
    camera.width = f64::from(WIDTH);
    camera.height = f64::from(HEIGHT);

    let view = camera.view();
    let mut backdrop = Backdrop::new(gpu, Rc::new(Grid::new(gpu)));

    backdrop.prepare(gpu, &view, depth(&view, None));
    compare(&renderer, &view, &[(backdrop.list(), &backdrop)], "globe-alone");
}
