//! The second renderer's proof (#529): the scenes of `isard-wgpu`'s native tests `blocks_alone` (a grid of blocks and
//! a translucent tower), `vector_blocks_alone` (a vector style's tiles: a fill, solid blocks with their windows, a
//! translucent tower), no ground, no sun, and `raster_alone` (the ground: a raster layer over Web Mercator's plane, its
//! tiles in a pool written as the host's images are copied in), made by the scene (`isard-scene`) into Metal's memory,
//! prepared from the same camera, drawn by `isard-metal` from their draw lists, and compared with the pictures wgpu drew
//! of them (`crates/engine-wgpu/data/native/`) as the visual tests compare theirs. Without Metal (not an Apple system,
//! no device), a test says so and passes.

#![cfg(target_vendor = "apple")]

use glam::DVec2;
use isard_core::cartography::vector_layer::{Sublayer, SublayerArrays};
use isard_core::cartography::vector_tiles::{self, Polylines, TileFills, TileLines};
use isard_core::city::extrusion::Roofs;
use isard_core::draw::effect::EffectDraw;
use isard_core::draw::gpu::Gpu;
use isard_core::draw::gpu::{ArrayFormat, Image};
use isard_core::draw::overlay::TilePool;
use isard_core::draw::{DrawList, Pass, Resources};
use isard_core::mesh::shapes::Polygons;
use isard_core::raster::cache::{Cache, Install, Motion, Plan, Sample};
use isard_core::view::camera::Camera;
use isard_core::view::camera::ReliefTops;
use isard_core::view::tiles::{self, TileId};
use isard_metal::draw::Renderer;
use isard_metal::draw::{Node, Part};
use isard_metal::memory::Target;
use isard_scene::Frame;
use isard_scene::backdrop::{Backdrop, depth};
use isard_scene::cartography::vectors::{ReadyTile, VectorLayer};
use isard_scene::city::extrusions::ExtrusionLayer;
use isard_scene::effects::Effects;
use isard_scene::ground::{Clock, Grid, Ground, GroundSource, Look, TILE_PX};
use isard_scene::shadows::{MAP, Shadows, Sun};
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
    let frame = Node {
        view,
        off_camera: false,
        parts: &[Part {
            pass: Pass::Color,
            lists,
        }],
        target: None,
    };

    compare_nodes(renderer, &[frame], name);
}

/// A scene under `sun` drawn through the frame's graph and compared with wgpu's picture `name`: the `solid` lists'
/// depth from the sun into its map and from the camera, then the frame (the ground, the lists, the shadows and the
/// night multiplied into them, the lists' lights added on the depth drawn), the canvas the frame's
fn compare_sunlit(
    renderer: &Renderer,
    (view, ground): (&isard_core::view::camera::View, (&DrawList, &dyn Resources)),
    solid: &[(&DrawList, &dyn Resources)],
    (sun, name): (Sun, &str),
) {
    let gpu = renderer.memory();
    let mut shadows = Shadows::new(gpu, sun);
    let sun_view = shadows.sun_view(view);
    let sun_map = (
        gpu.target(Target::Packed, (MAP, MAP)),
        gpu.target(Target::Depth, (MAP, MAP)),
    );
    let camera_depth = (
        gpu.target(Target::Packed, (WIDTH, HEIGHT)),
        gpu.target(Target::Depth, (WIDTH, HEIGHT)),
    );

    shadows.prepare(
        gpu,
        (view, &sun_view),
        ((WIDTH, HEIGHT), true),
        (camera_depth.0.object(), sun_map.1.object()),
    );

    let colors: Vec<(&DrawList, &dyn Resources)> = std::iter::once(ground).chain(solid.iter().copied()).collect();
    let shade: [(&DrawList, &dyn Resources); 1] = [(shadows.list(), &shadows)];
    let depth = [Part {
        pass: Pass::Depth,
        lists: solid,
    }];
    let frame = [
        Part {
            pass: Pass::Color,
            lists: &colors,
        },
        Part {
            pass: Pass::Color,
            lists: &shade,
        },
        Part {
            pass: Pass::Lights,
            lists: solid,
        },
    ];
    let nodes = [
        Node {
            view: &sun_view,
            off_camera: true,
            parts: &depth,
            target: Some((&sun_map.0, &sun_map.1)),
        },
        Node {
            view,
            off_camera: false,
            parts: &depth,
            target: Some((&camera_depth.0, &camera_depth.1)),
        },
        Node {
            view,
            off_camera: false,
            parts: &frame,
            target: None,
        },
    ];

    compare_nodes(renderer, &nodes, name);
}

/// The frame's `nodes` drawn by `renderer` in turn, written to the test's folder as `metal-<name>.png`, compared with
/// wgpu's picture `name`
fn compare_nodes(renderer: &Renderer, nodes: &[Node<'_>], name: &str) {
    compare_with_effects(renderer, (nodes, &[]), name);
}

/// The same, the page's `effects` drawn over the frame
fn compare_with_effects(renderer: &Renderer, (nodes, effects): (&[Node<'_>], &[EffectDraw<'_>]), name: &str) {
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

    // Over `raster_alone`'s raster, in the sun, then at night: their windows lit
    let mut raster = Raster::loaded(gpu, &view);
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

/// A raster source as `isard-wgpu`'s, its tiles all loaded: the core's cache over a pool in Metal's memory
struct Raster {
    cache: Cache,
    plan: Plan,
    pool: Image,
}

impl Raster {
    /// Every tile `view` wants loaded into the pool (as the host's images are copied in), then the frame's plan
    fn loaded(gpu: &dyn Gpu, view: &isard_core::view::camera::View) -> Self {
        let pool = gpu.array(ArrayFormat::Rgba8, 256, SLOTS as u32).expect("a pool");
        let mut cache = Cache::new(0, 19, SLOTS);
        let wanted = tiles::select_lifted(
            view,
            (0, 19),
            TILE_PX,
            f64::INFINITY,
            (&ReliefTops::default(), &tiles::Previous::default()),
        );

        for selected in &wanted {
            if let Install::Slot(slot, _) = cache.install(selected.tile, None, 1, 0.0) {
                gpu.write_array(&pool, u32::from(slot), &tile_pixels(selected.tile));
            }
        }

        let mut plan = Plan::default();

        cache.plan(&mut plan, &wanted, &[], 2, 0.0, Motion::default());

        Self { cache, plan, pool }
    }
}

impl TilePool for Raster {
    fn generation(&self) -> u64 {
        0
    }

    fn changed_outside(&self, _: u64, _: (DVec2, DVec2)) -> Option<bool> {
        None
    }

    fn loaded(&self) -> Box<dyn Iterator<Item = (TileId, u16)> + '_> {
        Box::new(self.cache.loaded())
    }

    fn max_z(&self) -> u8 {
        19
    }

    fn strength(&self) -> [f32; 2] {
        [1.0, 1.0]
    }

    fn pool(&self) -> &Image {
        &self.pool
    }

    fn height_range(&self, min: DVec2, max: DVec2) -> (f32, f32) {
        self.cache.height_range(min, max)
    }
}

impl GroundSource for Raster {
    fn tiles(&self) -> &[TileId] {
        &self.plan.tiles
    }

    fn look(&self) -> Look {
        Look {
            opacity: 1.0,
            saturation: 1.0,
            clip: [-1e9, 1e9],
        }
    }

    fn sample(&mut self, tile: TileId, clock: Clock) -> Sample {
        self.cache.sample(tile, clock.frame, clock.now, clock.fade_ms).0
    }

    fn heights(&mut self, tile: TileId, frame: u64) -> [f32; 4] {
        self.cache.heights(tile, frame)
    }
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
    let mut raster = Raster::loaded(gpu, &view);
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
    let mut raster = Raster::loaded(gpu, &view);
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

    let camera_depth = (
        gpu.target(Target::Packed, (WIDTH, HEIGHT)),
        gpu.target(Target::Depth, (WIDTH, HEIGHT)),
    );
    let read = (Some(camera_depth.0.object()), None);

    effects.prepare(gpu, &view, ((WIDTH, HEIGHT), 0.0, 1.0), read);

    let blocks: Vec<(&DrawList, &dyn Resources)> = layers.iter().map(|l| (l.list(), l as &dyn Resources)).collect();
    let depth = [Part {
        pass: Pass::Depth,
        lists: &blocks,
    }];
    let colors = [Part {
        pass: Pass::Color,
        lists: &blocks,
    }];
    let nodes = [
        Node {
            view: &view,
            off_camera: false,
            parts: &depth,
            target: Some((&camera_depth.0, &camera_depth.1)),
        },
        Node {
            view: &view,
            off_camera: false,
            parts: &colors,
            target: None,
        },
    ];

    compare_with_effects(&renderer, (&nodes, &effects.draws(read)), "blocks-with-effects");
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
