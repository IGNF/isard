//! The second renderer's proof (#529): the scenes of `tests/wgpu.rs`'s native tests `blocks_alone` (a grid of blocks and
//! a translucent tower), `vector_blocks_alone` (a vector style's tiles: a fill, solid blocks with their windows, a
//! translucent tower), no ground, no sun, and `raster_alone` (the ground: a raster layer over Web Mercator's plane, its
//! tiles in a pool written as the host's images are copied in), made by the layers (`isard-layers`) into Metal's memory,
//! prepared from the same camera, drawn on Metal from their draw lists, and compared with the pictures wgpu drew
//! of them (`data/pictures/`) as the visual tests compare theirs. Without Metal (not an Apple system,
//! no device), a test says so and passes.

#![cfg(target_vendor = "apple")]

#[expect(dead_code, reason = "the scenes are shared: some are drawn on wgpu alone")]
mod scenes;

use glam::{DVec2, DVec3};
use isard_data::style::layer::{self, LayerRule, ZoomCurve, stops_of};
use isard_graphic_engine::renderer::collisions;
use isard_graphic_engine::renderer::compute::{DispatchList, Dispatched};
use isard_graphic_engine::renderer::draw::{DrawList, Resources};
use isard_graphic_engine::renderer::effects::{EffectDraw, EffectFrame, Effects};
use isard_graphic_engine::renderer::frame::nodes;
use isard_graphic_engine::renderer::frame::{Scene, SceneAnalyses, SceneImages, Targets, walk};
use isard_graphic_engine::renderer::graph::Drawn;
use isard_graphic_engine::renderer::ground::{Clock, Grid, Ground, GroundSource, Look, VECTOR_PAGE_SIDE};
use isard_graphic_engine::renderer::ground_pages::{AltitudeRange, Cut, MaskPages, PageMask};
use isard_graphic_engine::renderer::images;
use isard_graphic_engine::renderer::meshes::UploadedMesh;
use isard_graphic_engine::renderer::overlay::{Drape, DrapeStyle};
use isard_graphic_engine::renderer::pages::{Pool, Sample, SourcePages, Tile as GroundTile};
use isard_graphic_engine::renderer::picking as pick;
use isard_graphic_engine::renderer::projections::panorama::PanoramaImages;
use isard_graphic_engine::renderer::projections::projectors::{ProjectorImage, SIDE};
use isard_graphic_engine::renderer::projections::quads::QuadImage;
use isard_graphic_engine::renderer::shadows::{Shadows, Sun};
use isard_graphic_engine::renderer::tiles::{ReadyTile, UploadedTile};
use isard_graphic_engine::renderer::tiles3d::{
    DrapeLook, FINEST, Look as TileLook, Ordered, SplatsInto, Tile, TileDraws, TileStyle, TilesFrame,
};
use isard_graphic_engine::renderer::view::Clip;
use isard_graphic_engine::scene::polylines::Polylines;
use isard_graphic_engine::scene::shapes::Polygons;
use isard_layers::Frame;
use isard_layers::backdrop::{Backdrop, depth};
use isard_layers::city::extrusion::ExtrusionLayer;
use isard_layers::city::extrusion::Roofs;
use isard_layers::city::models::layer::HeldModels;
use isard_layers::city::models::{Instance, ModelLayer};
use isard_layers::city::tiles3d::layer::{tile_drape, tile_mesh, tile_place};
use isard_layers::city::volumes::VolumeLayer;
use isard_layers::custom::CustomLayer;
use isard_layers::feature_layers::circles::CircleLayer;
use isard_layers::feature_layers::fills::FillLayer;
use isard_layers::feature_layers::lines::LineLayer;
use isard_layers::fields::layer::{FlowLayer, spawn};
use isard_layers::imagery::panorama::Settings;
use isard_layers::imagery::projector::Projector;
use isard_layers::labels::layer::SymbolLayer;
use isard_layers::labels::placement as symbols_core;
use isard_layers::networks::layer::NetworkLayer;
use isard_layers::relief::encodings::Encoding;
use isard_layers::relief::terrain_levels;
use isard_layers::vector_tiles::drawn::VectorLayer;
use isard_layers::vector_tiles::drawn::tile::Tile as VectorTile;
use isard_layers::vector_tiles::geometry as vector_tiles;
use isard_layers::vector_tiles::geometry::{TileFills, TileLines};
use isard_layers::xyz::tiles::{Kind, RasterTiles};
use isard_map::camera::sunlight;
use isard_map::camera::tiles::ReliefTops;
use isard_map::camera::tiles::TileId;
use isard_map::camera::{Camera, View};
use isard_map::ground::AltitudeReference;
use isard_map::ground::kept::KeptAltitudes;
use isard_map::ground::tiles::ground_view;
use isard_map::map::layer::Layer as _;
use isard_map::map::update::FrameLoading;
use isard_rhi::encode::Backend as _;
use isard_rhi::memory::{ArrayFormat, Gpu, ImageSource, Read, TargetFormat};
use isard_rhi::metal::frame::{Metal, Output};
use scenes::comparison::*;
use scenes::*;
use std::cell::RefCell;
use std::io::Write;
use std::path::PathBuf;
use std::rc::Rc;

/// The frame's background where nothing is drawn (wgpu's, no ground)
const CLEAR: [f64; 4] = [242.0 / 255.0, 242.0 / 255.0, 240.0 / 255.0, 1.0];

/// The renderer on Metal, for pictures of the tests' size
struct Renderer {
    metal: Metal,
    nodes: RefCell<nodes::Renderer<Metal>>,
}

impl Renderer {
    /// None without Metal
    fn new() -> Option<Self> {
        Some(Self {
            metal: Metal::headless((WIDTH, HEIGHT))?,
            nodes: RefCell::default(),
        })
    }

    fn memory(&self) -> &dyn Gpu {
        self.metal.memory()
    }

    fn name(&self) -> String {
        self.metal.device().name()
    }

    /// The nodes and the effects drawn, read back
    fn draw_nodes(&self, nodes: &[Drawn<'_, View>], effects: &[EffectDraw<'_>]) -> Result<Vec<u8>, String> {
        self.nodes
            .borrow_mut()
            .draw(&self.metal, (nodes, effects), CLEAR, Output::Target)?;

        self.metal.read_target()
    }

    fn draw_off_frame(&self, nodes: &[Drawn<'_, View>]) -> Result<(), String> {
        self.nodes.borrow_mut().draw_off_frame(&self.metal, nodes)
    }

    fn dispatch(&self, view: (&View, &Clip), lists: &[(&DispatchList, &dyn Dispatched)]) -> Result<(), String> {
        self.nodes.borrow_mut().dispatch(&self.metal, view, lists)
    }

    fn pick(
        &self,
        view: &View,
        lists: (Option<Listed<'_>>, &[Listed<'_>]),
        size: (u32, u32),
        block: &pick::Block,
    ) -> Result<Read, String> {
        let (ground, layers) = lists;
        let layers: Vec<_> = layers.iter().copied().map(Into::into).collect();

        self.nodes.borrow_mut().pick(
            &self.metal,
            (view, &[], &isard_graphic_engine::renderer::view::NO_CLIP),
            (ground.map(Into::into), &layers),
            (size, block),
        )
    }
}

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

/// An extrusion layer of square blocks `side` metres each round `center`, as `blocks_alone` adds them through the page
/// API (`setExtrusionBatch`, `styleFeatures`)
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
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(format!("data/pictures/{name}.png"));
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
fn frame<'a>(gpu: &'a dyn Gpu, (camera, view): (&'a Camera, &'a isard_map::camera::View)) -> Frame<'a> {
    Frame {
        gpu,
        camera: isard_map::camera::visible::layer_camera(camera, view),
        view,
        sun: None,
        pixel_ratio: 1.0,
        relief: None,
        drape: None,
        night: 0.0,
        canvas: (WIDTH, HEIGHT),
        effect_ids: false,
        now: 0.0,
        float_targets: true,
        images: isard_graphic_engine::renderer::frame::FrameImages::default(),
    }
}

/// The relief of `tiles` under the layers, not exaggerated
fn relief_of(tiles: &RasterTiles) -> Option<isard_graphic_engine::renderer::frame::Relief<'_, KeptAltitudes>> {
    Some(isard_graphic_engine::renderer::frame::Relief {
        pages: tiles.pages(),
        exaggeration: 1.0,
        altitudes: tiles.kept_altitudes()?,
        raised_by_geoid: false,
    })
}

/// The frame the 3D Tiles are drawn in: the tests' size, by day
fn tiles_frame() -> TilesFrame {
    TilesFrame {
        size: (f64::from(WIDTH), f64::from(HEIGHT)),
        pixel_ratio: 1.0,
        night: 0.0,
    }
}

/// `lists` drawn by `renderer` from `view`, written to the test's folder as `metal-<name>.png`, compared with wgpu's
/// picture `name`
fn compare(
    renderer: &Renderer,
    view: &isard_map::camera::View,
    lists: &[(&DrawList, &dyn Resources)],
    name: &str,
) -> Vec<u8> {
    compare_cut(
        renderer,
        (view, &isard_graphic_engine::renderer::view::NO_CLIP),
        lists,
        name,
    )
}

/// The same, cut by `clip` (the clipping volume in the view's local frame)
fn compare_cut(
    renderer: &Renderer,
    (view, clip): (&isard_map::camera::View, &isard_graphic_engine::renderer::view::Clip),
    lists: &[(&DrawList, &dyn Resources)],
    name: &str,
) -> Vec<u8> {
    let scene = Scene {
        view,
        backdrop: None,
        layers: lists.iter().map(|&l| l.into()).collect(),
        copies: &[],
        shadows: None,
        analyses: SceneAnalyses::default(),
        depth_copy: None,
        images: SceneImages::default(),
        clip: *clip,
    };

    compare_nodes(renderer, &walk(&scene, &Targets::default()), name)
}

/// A list and what draws it
type Listed<'a> = (&'a DrawList, &'a dyn Resources);

/// A scene under `sun` drawn through the frame's graph (`walk`) and compared with wgpu's picture `name`: the `solid`
/// lists' depth from the sun into its map and from the camera, then the frame (the ground, the lists, the shadows and
/// the night multiplied into them, the lists' lights added on the depth drawn); `pages`: the lists off the frame into
/// the ground's pages, before it
fn compare_sunlit(
    renderer: &Renderer,
    (view, pages, ground): (&isard_map::camera::View, &[Listed<'_>], Listed<'_>),
    solid: &[(&DrawList, &dyn Resources)],
    (sun, name): (Sun, &str),
) {
    let gpu = renderer.memory();
    let mut shadows = Shadows::new(gpu, sun);
    let sun_view = sunlight::sun_view(view, &shadows.sun);
    let mut targets = Targets::default();

    targets
        .prepare(gpu, (WIDTH, HEIGHT), (true, true, false))
        .expect("the frame's targets");
    shadows.prepare(
        gpu,
        &sunlight::shadow_frame(view, &sun_view, (WIDTH, HEIGHT), true),
        (
            targets.camera_depth().expect("the camera's depth"),
            targets.sun_map().expect("the sun's map"),
        ),
    );

    let scene = Scene {
        view,
        backdrop: None,
        layers: pages
            .iter()
            .copied()
            .chain(std::iter::once(ground))
            .chain(solid.iter().copied())
            .map(Into::into)
            .collect(),
        copies: &[],
        shadows: Some(shadows.drawn(&sun_view)),
        analyses: SceneAnalyses::default(),
        depth_copy: None,
        images: SceneImages::default(),
        clip: isard_graphic_engine::renderer::view::NO_CLIP,
    };

    compare_nodes(renderer, &walk(&scene, &targets), name);
}

/// The frame's `nodes` drawn by `renderer` in turn, written to the test's folder as `metal-<name>.png`, compared with
/// wgpu's picture `name`; the pixels drawn
fn compare_nodes(renderer: &Renderer, nodes: &[Drawn<'_, View>], name: &str) -> Vec<u8> {
    compare_with_effects(renderer, (nodes, &[]), name)
}

/// The same, the page's `effects` drawn over the frame
fn compare_with_effects(
    renderer: &Renderer,
    (nodes, effects): (&[Drawn<'_, View>], &[EffectDraw<'_>]),
    name: &str,
) -> Vec<u8> {
    let drawn = renderer
        .draw_nodes(nodes, effects)
        .unwrap_or_else(|e| panic!("drawn on {}: {e}", renderer.name()));
    let out = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!("metal-{name}.png"));

    write_png(&out, &drawn);

    // The share of pixels apart from wgpu's picture `picture`
    let apart_from = |picture: &str| {
        let apart = drawn
            .as_chunks::<4>()
            .0
            .iter()
            .zip(baseline(picture).as_chunks::<4>().0)
            .filter(|(a, b)| differ(**a, **b))
            .count();

        apart as f64 / f64::from(WIDTH * HEIGHT)
    };
    let apart = apart_from(name);

    assert!(
        apart <= MAX_DIFF,
        "{name}: {:.3} % of the pixels apart from wgpu's, drawn on {}: {}",
        apart * 100.0,
        renderer.name(),
        out.display()
    );
    if let Some(other) = near_picture(name) {
        assert!(apart < apart_from(other), "{name}: the frame is nearer to {other}");
    }

    drawn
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
    // `tests/wgpu.rs`'s `blocks_clipped`: cut by `CITY_CLIP`, the blocks' pipelines the cut variant
    compare_cut(&renderer, (&view, &city_clip(&view)), &lists, "blocks_clipped");
}

/// `tests/wgpu.rs`'s `blocks_draped`: a raster layer draped on the blocks' roofs, then on every face
#[test]
fn blocks_draped() {
    let Some(renderer) = Renderer::new() else {
        let _ = writeln!(std::io::stderr(), "skipped: no Metal device");

        return;
    };
    let gpu = renderer.memory();
    let center = mercator_center();
    let mut layers = [layer(gpu, center, &grid(), 30.0), layer(gpu, center, &TOWER, 40.0)];
    let camera = camera();
    let view = camera.view();
    let raster = raster(gpu, &view, &ReliefTops::default());
    let frame = Frame {
        drape: Some(raster.pages()),
        ..frame(gpu, (&camera, &view))
    };

    gpu.release();
    for (all_faces, name) in [(false, "blocks-draped-roofs"), (true, "blocks-draped")] {
        for layer in &mut layers {
            layer.drape = Some(DrapeStyle {
                raster: 0,
                all_faces,
                opacity: 1.0,
            });
            layer.prepare(&frame);
        }

        let lists: Vec<(&DrawList, &dyn Resources)> = layers.iter().map(|l| (l.list(), l as &dyn Resources)).collect();

        compare(&renderer, &view, &lists, name);
    }
}

/// `tests/wgpu.rs`'s `blocks_draped_cut`: the raster draped on every face, cut where another raster's altitudes, rising
/// eastwards across each of its tiles, are below sea level (`Ground::draw_cut`)
#[test]
fn blocks_draped_cut() {
    let Some(renderer) = Renderer::new() else {
        let _ = writeln!(std::io::stderr(), "skipped: no Metal device");

        return;
    };
    let gpu = renderer.memory();
    let center = mercator_center();
    let mut layers = [layer(gpu, center, &grid(), 30.0), layer(gpu, center, &TOWER, 40.0)];
    let camera = camera();
    let view = camera.view();
    let clock = Clock {
        frame: LOADING_FRAMES + 1,
        now: 0.0,
        fade_ms: 0.0,
    };
    let relief = raster_of(gpu, &view, &ReliefTops::default(), 19, |_| height_pixels());
    let above_sea = Cut {
        outside: false,
        altitudes: Some(AltitudeRange {
            weights: Encoding::Terrarium.weights().map(|weight| weight as f32),
            range: [0.0, 9000.0],
        }),
    };
    let mut masked = Source::Masked(Masked {
        tiles: raster(gpu, &view, &ReliefTops::default()),
        mask: MaskPages::of(GroundSource::pool(&relief), above_sea),
    });
    let mut ground = Ground::in_one_frame(Rc::new(Grid::new(gpu)));
    let drawn = ground
        .draw_cut(gpu, &mut masked, clock)
        .expect("pages for the cut raster");
    let frame = Frame {
        drape: Some(SourcePages {
            pool: ground.pages(drawn).expect("its pages").pool(),
            ..masked.tiles().pages()
        }),
        ..frame(gpu, (&camera, &view))
    };

    gpu.release();
    for layer in &mut layers {
        layer.drape = Some(DrapeStyle {
            raster: 0,
            all_faces: true,
            opacity: 1.0,
        });
        layer.prepare(&frame);
    }
    ground.upload(gpu);

    let mut lists = ground.compositions(drawn);

    lists.extend(layers.iter().map(|l| (l.list(), l as &dyn Resources)));
    compare(&renderer, &view, &lists, "blocks-draped-cut");
}

/// The pixels of a tile of a relief in Terrarium: from 96 m under the sea at its west edge to 159 m at its east one, a
/// metre a pixel (`tests/wgpu.rs`'s tests serve the same)
fn height_pixels() -> Vec<u8> {
    (0..256u32 * 256)
        .flat_map(|i| {
            let coded = 32768 - 96 + i % 256;

            [(coded >> 8) as u8, coded as u8, 0, 255]
        })
        .collect()
}

/// A picture of `projections` as the native host gives it: its pixels and its size
fn image((width, height, pixels): &(u32, u32, Vec<u8>)) -> (ImageSource<'_>, (u32, u32)) {
    (ImageSource::Rgba(pixels), (*width, *height))
}

/// Images in the scene over `blocks_alone`'s blocks, as `tests/wgpu.rs`'s `projections` draws them through the engine: a
/// photo laid on a quad, one thrown from a camera (the blocks' depth drawn from it first, the graph's
/// `ProjectorDepths`), a 360° panorama between the blocks seen from above, their lists drawn over the frame in the
/// overlays' order (quads, panoramas, projectors), reading the camera's depth of the blocks
#[test]
fn projections() {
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
    let canvas = (WIDTH, HEIGHT);
    let mut targets = Targets::default();

    gpu.release();
    for layer in &mut layers {
        layer.prepare(&frame);
    }
    targets
        .prepare(gpu, canvas, (false, true, false))
        .expect("the frame's targets");

    let camera_depth = targets.camera_depth().expect("the camera's depth");
    let [quad_picture, projector_picture, panorama_picture] = projections_pictures();

    // The quad: its corners on the flat ground (0 m), in the view's local frame
    let mut quad = QuadImage::new(gpu);
    let (source, size) = image(&quad_picture);

    quad.set_image(gpu, source, size).expect("the quad's picture");
    quad.prepare(
        gpu,
        projected_quad().map(|[lon, lat, up]| view.geodetic(DVec3::new(lon, lat, up))),
        1.0,
    );

    // The projector: its angle of view up from its picture's size, its depth of the blocks drawn from its view
    let mut projector = ProjectorImage::new(gpu).expect("a projector");
    let (source, size) = image(&projector_picture);
    let flat = view.globe.factor <= 0.0;
    let (from, projector_frame) =
        Projector::from_camera(&projector_camera(), Some(size)).frame(&view, (0.0, flat), (canvas, 1.0), camera_depth);
    let projector_depth = gpu
        .target(TargetFormat::Depth, (SIDE, SIDE))
        .expect("the projectors' depth");

    projector.set_image(gpu, source, size).expect("the projector's picture");
    projector.prepare(gpu, &projector_frame);

    // The panorama, seen from above (not at street level)
    let ((lon, lat, height), calibration) = panorama_place();
    let settings = Settings::new(
        (lon, lat, height),
        &PANORAMA_ROTATION,
        &[calibration],
        PANORAMA_RADIUS,
        1.0,
    )
    .expect("a panorama");
    let mut panorama = PanoramaImages::new(gpu, 1);
    let mut cameras = Vec::new();
    let (source, size) = image(&panorama_picture);

    panorama
        .set_image(gpu, 0, source, size)
        .expect("the panorama's picture");
    panorama.prepare(gpu, &settings.frame(&mut cameras, (&view, canvas, false), camera_depth));

    let lists: Vec<(&DrawList, &dyn Resources)> = layers.iter().map(|l| (l.list(), l as &dyn Resources)).collect();
    // The blocks' depth drawn from the projector before the frame, the images over the frame in their order: the walk's
    let scene = Scene {
        view: &view,
        backdrop: None,
        layers: lists.iter().map(|&l| l.into()).collect(),
        copies: &[],
        shadows: None,
        analyses: SceneAnalyses::default(),
        depth_copy: None,
        clip: isard_graphic_engine::renderer::view::NO_CLIP,
        images: SceneImages {
            depths: vec![(&from, projector.depth_target(&projector_depth))],
            observed_relief: None,
            quads: vec![quad.listed()],
            panoramas: vec![panorama.listed()],
            projected: vec![projector.listed()],
        },
    };
    let nodes = walk(&scene, &targets);

    compare_nodes(&renderer, &nodes, "projections");
}

/// A viewshed over `blocks_alone`'s blocks, as `tests/wgpu.rs`'s `viewshed` draws it through the engine: the blocks' depth
/// drawn from the six faces of each observer's cube, each observer compared into the accumulation, then the tint, the
/// coverage volume and the cone's edges over the frame, all the frame's walk's nodes
#[test]
fn viewshed() {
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
    let canvas = (WIDTH, HEIGHT);
    let mut targets = Targets::default();

    gpu.release();
    for layer in &mut layers {
        layer.prepare(&frame);
    }
    targets
        .prepare(gpu, canvas, (false, true, false))
        .expect("the frame's targets");

    let rgb = |css: &str| {
        let isard_layers::maplibre_style::color::Color([red, green, blue, _]) =
            isard_layers::maplibre_style::color::parse_css_color(css)?;

        Some([red as f32, green as f32, blue as f32])
    };
    let settings = isard_analysis::visibility::viewshed::Settings::from_json(&viewshed_observers(), rgb);
    let mut viewshed = isard_analysis::visibility::viewshed::drawn::Viewshed::default();

    viewshed.set(Some(settings.expect("two observers")));
    // Flat ground under the observers, no relief
    viewshed.prepare(
        gpu,
        (&view, canvas, 1.0),
        targets.camera_depth(),
        (|_, _| 0.0, |_, _| 0.0, None),
    );

    let lists: Vec<(&DrawList, &dyn Resources)> = layers.iter().map(|l| (l.list(), l as &dyn Resources)).collect();
    let scene = Scene {
        view: &view,
        backdrop: None,
        layers: lists.iter().map(|&l| l.into()).collect(),
        copies: &[],
        shadows: None,
        analyses: SceneAnalyses {
            observer_depths: viewshed.observer_depths(),
            comparisons: viewshed.comparisons(),
            outlines: viewshed.outlines(),
            tints: viewshed.tints(),
        },
        depth_copy: None,
        clip: isard_graphic_engine::renderer::view::NO_CLIP,
        images: SceneImages::default(),
    };
    let nodes = walk(&scene, &targets);

    compare_nodes(&renderer, &nodes, "viewshed");
}

/// `CITY_CLIP` in `view`'s local frame
fn city_clip(view: &isard_map::camera::View) -> isard_graphic_engine::renderer::view::Clip {
    Some(clip_box(CITY_CLIP, Some(TILESET_SECTION))).map_or(isard_graphic_engine::renderer::view::NO_CLIP, |volume| {
        volume.in_view(view, 0.0)
    })
}

/// A square of `vector_blocks_alone`'s tiles: its place east and north of the center, its side (metres), its height
/// (metres) and color; and its sublayer (0 the fill, 1 the solid blocks, 2 the translucent ones)
type Square = (u16, ((f64, f64), f64, f64, [f32; 4]));

/// The tree of a test's vector tiles: as many roots as its number, each a tile of its own, none refined
struct VectorRoots(u32);

impl isard_graphic_engine::streaming::Source for VectorRoots {
    fn roots(&self, out: &mut Vec<isard_graphic_engine::spatial::Node>) {
        out.extend((0..self.0).map(|key| isard_graphic_engine::spatial::Node {
            key: u64::from(key),
            bounds: [0.0, 0.0, 0.0, 1.0],
            error: 0.0,
            flags: isard_graphic_engine::spatial::HAS_CONTENT,
        }));
    }

    fn children(&self, _: u64, _: &mut Vec<isard_graphic_engine::spatial::Node>) {}
}

/// A view seeing every node of a tree, none past its error
struct SeesAll;

impl isard_graphic_engine::streaming::View for SeesAll {
    fn measure<C>(
        &self,
        _: &isard_graphic_engine::spatial::SpatialTree<C>,
        _: u32,
    ) -> Option<isard_graphic_engine::streaming::Measure> {
        Some(isard_graphic_engine::streaming::Measure {
            error: 0.0,
            priority: 0.0,
        })
    }
}

/// `tiles` held and drawn by `layer` as its streaming brings them (asked for, loaded), tile `k` the content of root
/// `k`
fn show_vector_tiles(layer: &mut VectorLayer, tiles: Vec<VectorTile>) {
    let roots = VectorRoots(tiles.len() as u32);
    let mut tiles: Vec<Option<VectorTile>> = tiles.into_iter().map(Some).collect();

    layer
        .streaming
        .update(&roots, &SeesAll, isard_graphic_engine::streaming::Motion::ARRIVED, 0.0);
    for load in layer.streaming.take_work().load {
        let tile = tiles[load.key as usize].take().expect("a tile per root");
        let bytes = tile.bytes();

        assert!(layer.streaming.loaded(load.node, tile, bytes).is_ok());
    }
    layer
        .streaming
        .update(&roots, &SeesAll, isard_graphic_engine::streaming::Motion::STILL, 0.0);
    layer.show_drawn(0);
}

/// A tile of `layer` as the page API makes it (ready for the GPU, then styled): its squares round `center`,
/// tessellated flat, each its feature, styled
fn vector_tile_content(
    layer: &VectorLayer,
    gpu: &dyn Gpu,
    center: DVec2,
    (squares, lines): (&[Square], &[Line]),
) -> VectorTile {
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
    let mesh = vector_tiles::tessellate(&fills, &tile_lines);
    let ready = ReadyTile {
        vertices: bytemuck::cast_slice(&mesh.vertices),
        indices: &mesh.indices,
        fill_ranges: mesh.fill_ranges,
        pieces: bytemuck::cast_slice(&mesh.pieces),
        line_table: &mesh.line_table,
        line_ranges: mesh.line_ranges,
        blocks: bytemuck::cast_slice(&mesh.blocks),
        block_indices: &mesh.block_indices,
        block_ranges: mesh.block_ranges,
        circle_points: &[],
        circle_feature: &[],
        circle_ranges: Vec::new(),
        min: mesh.min,
        max: mesh.max,
        fill_boxes: Vec::new(),
        line_boxes: Vec::new(),
    };
    // The fills of sublayer 0, the blocks of the others, then the lines
    let styles = vector_tile_styles(
        squares
            .iter()
            .map(|&(s, (_, _, height, color))| {
                if s == 0 {
                    vector_fill(color)
                } else {
                    vector_block(color, height as f32)
                }
            })
            .chain(lines.iter().map(|&(_, _, width, color)| vector_line(color, width))),
    );
    let texels = isard_graphic_engine::renderer::feature_texels(&styles, &[]);

    let uploaded = UploadedTile::upload(gpu, &ready).expect("a vector tile's buffers");
    let mut tile = VectorTile::new(gpu, uploaded, (&fills, &sublayer), ready.extent()).expect("a vector tile");

    tile.features.set_texels(gpu, &texels);

    tile
}

/// A line style layer with round caps and joins (`tests/wgpu.rs`'s `style_layers`)
fn round_line() -> LayerRule {
    LayerRule {
        cap: ZoomCurve::constant(1.0),
        join: ZoomCurve::constant(0.0),
        ..LayerRule::new(layer::Kind::Line)
    }
}

/// As the map's frame: the ground's draw recorded into `ground` with the pages `layer` draws its fills and lines into
/// (`renderer::ground_pages`), over `raster` when given, else over the ground's own tiles of `view`, flat; the pages given
/// to the layer. The draw's index
fn ground_under(
    (gpu, ground): (&dyn Gpu, &mut Ground),
    (camera, view): (&Camera, &View),
    layer: &mut VectorLayer,
    raster: Option<&mut RasterTiles>,
) -> usize {
    let clock = Clock {
        frame: LOADING_FRAMES + 1,
        now: 0.0,
        fade_ms: 0.0,
    };
    let page_content = layer
        .page_content(camera.zoom, camera.bearing)
        .expect("its tiles over the ground");
    let mut own = isard_map::ground::tiles::GroundTiles::default();
    let tiles = own.update(view, &ReliefTops::default());
    let mut sources: Vec<&mut RasterTiles> = raster.into_iter().collect();
    let index = ground
        .draw(
            gpu,
            &ground_view(view),
            &mut sources,
            None,
            clock,
            None,
            Some((&page_content, tiles)),
        )
        .expect("tiles to draw");

    layer.take_pages(ground.vector_pages());

    index
}

/// The lists off the frame of the ground's draw `index` under `layer`: its pages' compositions, then the layer's
/// fills and lines into them
fn pages_lists<'a>(ground: &'a Ground, index: usize, layer: &'a VectorLayer) -> Vec<(&'a DrawList, &'a dyn Resources)> {
    let mut lists = ground.compositions(index);

    lists.extend(layer.stages().map(|stage| (stage, layer as &dyn Resources)));

    lists
}

/// `tests/wgpu.rs`'s `vector_lines` (`basic`'s basemap without its labels): a vector style's fill, an opaque road and a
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

    // A fill, two line sublayers (`tests/wgpu.rs`'s `LINE_SUBLAYERS`)
    layer.set_rules(vec![LayerRule::new(layer::Kind::Fill), round_line(), round_line()]);

    let ground: [Square; 1] = [(0, ((0.0, 0.0), 400.0, 0.0, [0.35, 0.5, 0.3, 1.0]))];

    let tile = vector_tile_content(&layer, gpu, mercator_center(), (&ground, &LINES));

    show_vector_tiles(&mut layer, vec![tile]);

    let camera = camera();
    let view = camera.view();
    let frame = frame(gpu, (&camera, &view));
    let mut ground = Ground::in_one_frame(Rc::new(Grid::new(gpu)));
    let index = ground_under((gpu, &mut ground), (&camera, &view), &mut layer, None);

    gpu.release();
    if layer.prepare(&frame) {
        layer.finish(&frame);
    }
    ground.upload(gpu);

    let list = ground.list(index, &ground_view(&view));
    let mut lists = pages_lists(&ground, index, &layer);

    lists.push((&list, &ground));
    lists.push((&layer.list, &layer));
    compare(&renderer, &view, &lists, "vector-lines");
}

/// A vector style of two fill sublayers seen from above at `zoom`, over `raster`, its first `under` sublayers drawn
/// under the raster in the ground's pages and the whole at `opacity`, compared with `tests/wgpu.rs`'s picture `name`
fn vector_fills_over_a_raster(
    squares: &[Square],
    zoom: f64,
    (max_z, look): (u8, f32),
    (under, opacity): (usize, f32),
    name: &str,
) {
    let Some(renderer) = Renderer::new() else {
        let _ = writeln!(std::io::stderr(), "skipped: no Metal device");

        return;
    };
    let gpu = renderer.memory();
    let mut layer = VectorLayer::new(gpu);

    layer.set_rules(vec![
        LayerRule::new(layer::Kind::Fill),
        LayerRule::new(layer::Kind::Fill),
    ]);
    layer.under = under;
    layer.opacity = opacity;

    let tile = vector_tile_content(&layer, gpu, mercator_center(), (squares, &[]));

    show_vector_tiles(&mut layer, vec![tile]);

    let mut camera = camera();

    camera.set_view(CENTER.0, CENTER.1, zoom, 0.0, 0.0);

    let view = camera.view();
    let mut raster = raster_to(gpu, &view, &ReliefTops::default(), max_z);

    raster.look.opacity = look;

    let frame = frame(gpu, (&camera, &view));
    let mut ground = Ground::in_one_frame(Rc::new(Grid::new(gpu)));
    // As the map's frame: a translucent layer has pages of its own, drawn over the raster's draw of the ground
    let alone = (opacity < 1.0).then(|| {
        let clock = Clock {
            frame: LOADING_FRAMES + 1,
            now: 0.0,
            fade_ms: 0.0,
        };

        ground
            .draw(gpu, &ground_view(&view), &mut [&mut raster], None, clock, None, None)
            .expect("the raster's tiles to draw")
    });
    let under_it = if alone.is_some() { None } else { Some(&mut raster) };
    let index = ground_under((gpu, &mut ground), (&camera, &view), &mut layer, under_it);

    gpu.release();
    if layer.prepare(&frame) {
        layer.finish(&frame);
    }
    ground.upload(gpu);

    let ground_lists: Vec<DrawList> = alone
        .into_iter()
        .chain([index])
        .map(|k| ground.list(k, &ground_view(&view)))
        .collect();
    let mut lists = pages_lists(&ground, index, &layer);

    lists.extend(ground_lists.iter().map(|list| (list, &ground as &dyn Resources)));
    lists.push((&layer.list, &layer));
    compare(&renderer, &view, &lists, name);
}

/// `tests/wgpu.rs`'s two squares of a vector style, an orange one then a blue one over it
const TWO_SQUARES: [Square; 2] = [
    (0, ((-3000.0, 2000.0), 16000.0, 0.0, [0.95, 0.6, 0.1, 1.0])),
    (1, ((5000.0, -4000.0), 14000.0, 0.0, [0.1, 0.4, 0.9, 1.0])),
];

/// `tests/wgpu.rs`'s `vector_style_translucent`: a vector style at half its opacity as a whole, its pages drawn by a draw
/// of the ground of their own over the raster's
#[test]
fn vector_style_translucent() {
    vector_fills_over_a_raster(&TWO_SQUARES, 10.0, (19, 1.0), (0, 0.5), "vector-style-translucent");
}

/// `tests/wgpu.rs`'s `vector_style_raster_between`: a style's background drawn under a half opaque raster layer of few
/// levels in the ground's pages (`Blend::Under`), its other fill over it, the pages those of the ground's own tiles
#[test]
fn vector_style_raster_between() {
    vector_fills_over_a_raster(
        &[
            (0, ((0.0, 0.0), 60000.0, 0.0, [0.95, 0.9, 0.7, 1.0])),
            (1, ((3000.0, -2000.0), 8000.0, 0.0, [0.1, 0.4, 0.9, 1.0])),
        ],
        11.0,
        (8, 0.5),
        (1, 1.0),
        "vector-style-raster-between",
    );
}

/// `tests/wgpu.rs`'s `vector_lines_over_relief`: `vector_lines`' style over the hill's relief and a raster, its fill and
/// its lines drawn into the ground's pages composed under them (`renderer::ground_pages`), each from its page's own view
#[test]
fn vector_lines_over_relief() {
    let Some(renderer) = Renderer::new() else {
        let _ = writeln!(std::io::stderr(), "skipped: no Metal device");

        return;
    };
    let gpu = renderer.memory();
    let mut layer = VectorLayer::new(gpu);

    layer.set_rules(vec![LayerRule::new(layer::Kind::Fill), round_line(), round_line()]);

    let square: [Square; 1] = [(0, ((0.0, 0.0), 400.0, 0.0, [0.35, 0.5, 0.3, 1.0]))];
    let tile = vector_tile_content(&layer, gpu, mercator_center(), (&square, &LINES));

    show_vector_tiles(&mut layer, vec![tile]);

    let mut camera = camera();

    camera.set_view(CENTER.0, CENTER.1, 15.6, 55.0, 20.0);

    let mut relief = relief(gpu, &mut camera);
    let view = camera.view();
    let tops = ReliefTops::new(relief.kept_altitudes().expect("altitudes").tops(1.0));
    let mut raster = raster(gpu, &view, &tops);
    let mut ground = Ground::in_one_frame(Rc::new(Grid::new(gpu)));
    let clock = Clock {
        frame: LOADING_FRAMES + 1,
        now: 0.0,
        fade_ms: 0.0,
    };
    // As the map's frame: what the layer draws into the ground's pages, the ground's draw, its pages given to the layer
    let page_content = layer
        .page_content(camera.zoom, camera.bearing)
        .expect("its tile over the ground");
    let index = ground
        .draw(
            gpu,
            &ground_view(&view),
            &mut [&mut raster],
            Some((&mut relief, 1.0)),
            clock,
            None,
            Some((&page_content, &[])),
        )
        .expect("tiles to draw");

    layer.take_pages(ground.vector_pages());

    let frame = Frame {
        relief: relief_of(&relief),
        ..frame(gpu, (&camera, &view))
    };

    gpu.release();
    if layer.prepare(&frame) {
        layer.finish(&frame);
    }
    ground.upload(gpu);

    let list = ground.list(index, &ground_view(&view));
    let mut lists = ground.compositions(index);

    lists.extend(layer.stages().map(|stage| (stage, &layer as &dyn Resources)));
    lists.push((&list, &ground));
    lists.push((&layer.list, &layer));
    compare(&renderer, &view, &lists, "vector-lines-over-relief");
}

/// `tests/wgpu.rs`'s `vector_blocks`' layer: a fill, solid blocks, translucent blocks (its `VECTOR_SUBLAYERS`, as
/// `setVectorTileLayer` reads them), its two tiles, their walls' windows shown
fn vector_blocks_layer(gpu: &dyn Gpu) -> VectorLayer {
    let mut layer = VectorLayer::new(gpu);

    layer.set_rules(vec![
        LayerRule::new(layer::Kind::Fill),
        LayerRule::new(layer::Kind::Extrusion),
        LayerRule::new(layer::Kind::Extrusion),
    ]);
    let tiles = (0..2)
        .map(|key| vector_tile_content(&layer, gpu, mercator_center(), (&vector_tile(key), &[])))
        .collect();

    show_vector_tiles(&mut layer, tiles);
    layer.facades = true;

    layer
}

/// `tests/wgpu.rs`'s `frame_time` on Metal: the frame of `vector_blocks` at night (the raster, the vector style's fills
/// and blocks, the sun's map, the camera's depth, the night and the lights), each prepared by the scene, walked from
/// its graph and encoded, then drawn: its CPU time and whole time until the GPU is done, the median of
/// `TIMED_FRAMES` (ms), the camera turned a little each frame as wgpu's. `cargo test --release -p isard-native --test
/// metal -- --ignored --nocapture frame_time`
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
    let mut ground = Ground::in_one_frame(Rc::new(Grid::new(gpu)));
    let mut shadows = Shadows::new(gpu, sunlight::sunlight(f64::NAN, f64::NAN, 0.0, 0.9).expect("a night"));
    let mut targets = Targets::default();

    targets
        .prepare(gpu, (WIDTH, HEIGHT), (true, true, false))
        .expect("the frame's targets");

    // The last frame at the native tests' bearing: the picture compared below
    let mut passes = 0;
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
            ground.begin_frame();

            let index = ground_under((gpu, &mut ground), (&camera, &view), &mut layer, Some(&mut raster));

            if layer.prepare(&frame) {
                layer.finish(&frame);
            }
            ground.upload(gpu);

            let ground_list = ground.list(index, &ground_view(&view));
            let sun_view = sunlight::sun_view(&view, &shadows.sun);

            shadows.prepare(
                gpu,
                &sunlight::shadow_frame(&view, &sun_view, (WIDTH, HEIGHT), true),
                (
                    targets.camera_depth().expect("the camera's depth"),
                    targets.sun_map().expect("the sun's map"),
                ),
            );

            let scene = Scene {
                view: &view,
                backdrop: None,
                layers: pages_lists(&ground, index, &layer)
                    .into_iter()
                    .chain([
                        (&ground_list, &ground as &dyn Resources),
                        (&layer.list, &layer as &dyn Resources),
                    ])
                    .map(Into::into)
                    .collect(),
                copies: &[],
                shadows: Some(shadows.drawn(&sun_view)),
                analyses: SceneAnalyses::default(),
                depth_copy: None,
                images: SceneImages::default(),
                clip: isard_graphic_engine::renderer::view::NO_CLIP,
            };
            let nodes = walk(&scene, &targets);

            renderer
                .nodes
                .borrow_mut()
                .draw(&renderer.metal, (&nodes, &[]), CLEAR, Output::Target)
                .expect("the frame drawn");

            let sent = start.elapsed().as_secs_f64() * 1000.0;

            renderer.metal.finish().expect("the GPU done");

            let whole = start.elapsed().as_secs_f64() * 1000.0;

            passes = nodes.len();
            if k == 2 * TIMED_FRAMES {
                // What it drew: wgpu's picture of the same frame
                compare_nodes(&renderer, &nodes, "vector-blocks-at-night");
            }

            (sent, whole)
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
        "Metal ({}): vector blocks at night ({passes} passes, the picture wgpu's), CPU {cpu:.2} ms, whole frame \
         {whole:.2} ms (median of {TIMED_FRAMES}; the frame's textures kept)",
        renderer.name(),
    );
}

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

/// `tests/wgpu.rs`'s `circles`: a circle layer facing the screen, tilted, drawn from the scene's circle layer
/// (`isard_layers::feature_layers::circles`)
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

/// Mercator units a metre at `center`
fn unit_at(center: DVec2) -> f64 {
    let lat = (std::f64::consts::PI * (1.0 - 2.0 * center.y)).sinh().atan();

    1.0 / (WORLD_METRES * lat.cos())
}

/// `tests/wgpu.rs`'s `feature_fills`: a fill layer on flat ground (a square with a hole, a triangle over it,
/// translucent), drawn from the scene's fill layer (`isard_layers::feature_layers::fills`)
#[test]
fn feature_fills() {
    let Some(renderer) = Renderer::new() else {
        let _ = writeln!(std::io::stderr(), "skipped: no Metal device");

        return;
    };
    let gpu = renderer.memory();
    let center = mercator_center();
    let (points, ring_start, polygon_start) = fill_geometry(center, unit_at(center), &FILL_POLYGONS);
    let points = isard_graphic_engine::scene::points(&points);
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

/// `tests/wgpu.rs`'s `raster_layers_over_relief`, `five_raster_layers_over_relief` and `raster_layers_to_the_horizon`:
/// raster layers over the hill's relief, each its deepest level, opacity and saturation, composed into a page a tile
/// off the frame (its mipmaps made after), then the ground drawn once reading them
#[test]
fn raster_layers_over_relief() {
    let Some(renderer) = Renderer::new() else {
        let _ = writeln!(std::io::stderr(), "skipped: no Metal device");

        return;
    };
    let four = [(19, 1.0, 1.0), (8, 0.6, 0.0), (12, 0.5, 1.0), (5, 0.4, 0.5)];
    let five = [
        (19, 1.0, 1.0),
        (8, 0.6, 0.0),
        (12, 0.5, 1.0),
        (5, 0.4, 0.5),
        (10, 0.3, 1.0),
    ];

    for (layers, (zoom, pitch), name) in [
        (&four[..], (10.0, 70.0), "raster-layers-over-relief"),
        (&five[..], (10.0, 70.0), "five-raster-layers-over-relief"),
        (&four[..], (12.0, 85.0), "raster-layers-to-the-horizon"),
    ] {
        let gpu = renderer.memory();
        let mut camera = Camera::new(CENTER.0, CENTER.1, zoom);

        camera.set_max_pitch(pitch);
        camera.set_view(CENTER.0, CENTER.1, zoom, pitch, 30.0);
        camera.width = f64::from(WIDTH);
        camera.height = f64::from(HEIGHT);

        let mut relief = relief(gpu, &mut camera);
        let view = camera.view();
        let tops = ReliefTops::new(relief.kept_altitudes().expect("altitudes").tops(1.0));
        let mut rasters: Vec<RasterTiles> = layers
            .iter()
            .map(|&(max_z, opacity, saturation)| {
                let mut raster = raster_to(gpu, &view, &tops, max_z);

                raster.look = Look {
                    opacity,
                    saturation,
                    clip: [-1e9, 1e9],
                };
                raster
            })
            .collect();
        let mut group: Vec<&mut RasterTiles> = rasters.iter_mut().collect();
        let mut ground = Ground::in_one_frame(Rc::new(Grid::new(gpu)));
        let clock = Clock {
            frame: LOADING_FRAMES + 1,
            now: 0.0,
            fade_ms: 0.0,
        };
        let index = ground
            .draw(
                gpu,
                &ground_view(&view),
                &mut group,
                Some((&mut relief, 1.0)),
                clock,
                None,
                None,
            )
            .expect("tiles to draw");

        ground.upload(gpu);

        let list = ground.list(index, &ground_view(&view));
        let mut lists = ground.compositions(index);

        lists.push((&list, &ground));
        compare(&renderer, &view, &lists, name);
    }
}

/// A raster source cut by a mask of data: its tiles, and the tiles of the source that cuts it
struct Masked {
    tiles: RasterTiles,
    mask: MaskPages,
}

/// Either source of `masked_raster_layer_over_relief`'s group
enum Source {
    Whole(RasterTiles),
    Masked(Masked),
}

impl Source {
    fn tiles(&self) -> &RasterTiles {
        match self {
            Self::Whole(tiles) | Self::Masked(Masked { tiles, .. }) => tiles,
        }
    }

    fn tiles_mut(&mut self) -> &mut RasterTiles {
        match self {
            Self::Whole(tiles) | Self::Masked(Masked { tiles, .. }) => tiles,
        }
    }
}

impl GroundSource for Source {
    fn pool(&self) -> &Pool {
        GroundSource::pool(self.tiles())
    }

    fn max_z(&self) -> u8 {
        GroundSource::max_z(self.tiles())
    }

    fn tiles(&self) -> &[GroundTile] {
        GroundSource::tiles(self.tiles())
    }

    fn look(&self) -> Look {
        GroundSource::look(self.tiles())
    }

    fn sample(&mut self, tile: GroundTile, clock: Clock) -> Sample {
        GroundSource::sample(self.tiles_mut(), tile, clock)
    }

    fn heights(&mut self, tile: GroundTile, frame: u64) -> [f32; 4] {
        GroundSource::heights(self.tiles_mut(), tile, frame)
    }

    fn masked(&self) -> bool {
        matches!(self, Self::Masked(_))
    }

    fn mask(&self, tile: GroundTile) -> Option<PageMask> {
        match self {
            Self::Whole(_) => None,
            Self::Masked(masked) => masked.mask.over(tile),
        }
    }
}

/// `tests/wgpu.rs`'s `masked_raster_layer_over_relief`: a grey layer over a layer in colors on the hill's relief, cut by
/// the layer under it where its colors, read as Terrarium altitudes, are below sea level
/// (`renderer::ground_pages::PageMask`)
#[test]
fn masked_raster_layer_over_relief() {
    let Some(renderer) = Renderer::new() else {
        let _ = writeln!(std::io::stderr(), "skipped: no Metal device");

        return;
    };
    let gpu = renderer.memory();
    let mut camera = Camera::new(CENTER.0, CENTER.1, 10.0);

    camera.set_max_pitch(70.0);
    camera.set_view(CENTER.0, CENTER.1, 10.0, 70.0, 30.0);
    camera.width = f64::from(WIDTH);
    camera.height = f64::from(HEIGHT);

    let mut relief = Source::Whole(relief(gpu, &mut camera));
    let view = camera.view();
    let tops = ReliefTops::new(relief.tiles().kept_altitudes().expect("altitudes").tops(1.0));
    let colors = raster_to(gpu, &view, &tops, 19);
    let mut grey = raster_to(gpu, &view, &tops, 8);

    grey.look.saturation = 0.0;

    let above_sea = Cut {
        outside: false,
        altitudes: Some(AltitudeRange {
            weights: Encoding::Terrarium.weights().map(|weight| weight as f32),
            range: [0.0, 30000.0],
        }),
    };
    let mask = MaskPages::of(GroundSource::pool(&colors), above_sea);
    let mut sources = [Source::Whole(colors), Source::Masked(Masked { tiles: grey, mask })];
    let mut group: Vec<&mut Source> = sources.iter_mut().collect();
    let mut ground = Ground::in_one_frame(Rc::new(Grid::new(gpu)));
    let clock = Clock {
        frame: LOADING_FRAMES + 1,
        now: 0.0,
        fade_ms: 0.0,
    };
    let index = ground
        .draw(
            gpu,
            &ground_view(&view),
            &mut group,
            Some((&mut relief, 1.0)),
            clock,
            None,
            None,
        )
        .expect("tiles to draw");

    ground.upload(gpu);

    let list = ground.list(index, &ground_view(&view));
    let mut lists = ground.compositions(index);

    lists.push((&list, &ground));
    compare(&renderer, &view, &lists, "masked-raster-layer-over-relief");
}

/// `tests/wgpu.rs`'s `raster_vector_mask`: a raster layer cut by a vector layer's polygons, drawn into pages of their own
/// (`Ground::draw_mask`), the raster shown in them, then outside them
#[test]
fn raster_vector_mask() {
    let Some(renderer) = Renderer::new() else {
        let _ = writeln!(std::io::stderr(), "skipped: no Metal device");

        return;
    };
    let gpu = renderer.memory();
    let mut layer = VectorLayer::new(gpu);

    layer.set_rules(vec![
        LayerRule::new(layer::Kind::Fill),
        LayerRule::new(layer::Kind::Fill),
    ]);

    let tile = vector_tile_content(&layer, gpu, mercator_center(), (&TWO_SQUARES, &[]));

    show_vector_tiles(&mut layer, vec![tile]);

    let mut camera = camera();

    camera.set_view(CENTER.0, CENTER.1, 11.0, 0.0, 0.0);

    let view = camera.view();
    let clock = Clock {
        frame: LOADING_FRAMES + 1,
        now: 0.0,
        fade_ms: 0.0,
    };

    for (outside, name) in [(false, "raster-vector-mask"), (true, "raster-vector-mask-outside")] {
        let tiles = raster_to(gpu, &view, &ReliefTops::default(), 19);
        let mut asked = GroundSource::tiles(&tiles).to_vec();

        asked.sort_unstable();

        let mut ground = Ground::in_one_frame(Rc::new(Grid::new(gpu)));
        let page_content = layer
            .page_content(camera.zoom, camera.bearing)
            .expect("its tiles over the ground");
        let drawn = ground
            .draw_mask(gpu, VECTOR_PAGE_SIDE, &asked, &page_content, clock.frame)
            .expect("pages for the mask");
        let pages = ground.pages(drawn).expect("the mask's pages");
        let mask = MaskPages::of(
            pages.pool(),
            Cut {
                outside,
                altitudes: None,
            },
        );

        layer.take_pages(Some(pages));

        let mut masked = Source::Masked(Masked { tiles, mask });
        let index = ground
            .draw(gpu, &ground_view(&view), &mut [&mut masked], None, clock, None, None)
            .expect("tiles to draw");
        let frame = frame(gpu, (&camera, &view));

        gpu.release();
        if layer.prepare(&frame) {
            layer.finish(&frame);
        }
        ground.upload(gpu);

        let list = ground.list(index, &ground_view(&view));
        let mut lists = pages_lists(&ground, drawn, &layer);

        lists.extend(ground.compositions(index));
        lists.push((&list, &ground));
        compare(&renderer, &view, &lists, name);
    }
}

/// The picture `name` of a fill or line layer over `raster_over_relief`'s ground, as the map's frame draws it: what the
/// layer draws into the ground's pages (`page_content`), the ground's draw, its pages given to the layer (`take_pages`),
/// the layer prepared, then the compositions, the layer's lists into the pages, the ground
fn compare_over_relief<L: Resources>(
    renderer: &Renderer,
    layer: &mut L,
    (page_content, take_pages, prepare, stages): (
        impl Fn(&L, f64) -> Option<isard_graphic_engine::renderer::ground_pages::PageContent>,
        impl Fn(&mut L, Option<&isard_graphic_engine::renderer::ground_pages::GroundPages>),
        impl Fn(&mut L, &Frame),
        impl Fn(&L) -> Vec<&DrawList>,
    ),
    name: &str,
) {
    let gpu = renderer.memory();
    let mut camera = Camera::new(CENTER.0, CENTER.1, 10.0);

    camera.set_view(CENTER.0, CENTER.1, 10.0, 70.0, 30.0);
    camera.width = f64::from(WIDTH);
    camera.height = f64::from(HEIGHT);

    let mut relief = relief(gpu, &mut camera);
    let view = camera.view();
    let tops = ReliefTops::new(relief.kept_altitudes().expect("altitudes").tops(1.0));
    let mut raster = raster(gpu, &view, &tops);
    let mut ground = Ground::in_one_frame(Rc::new(Grid::new(gpu)));
    let clock = Clock {
        frame: LOADING_FRAMES + 1,
        now: 0.0,
        fade_ms: 0.0,
    };
    let over = page_content(layer, camera.zoom).expect("the layer over the ground");
    let index = ground
        .draw(
            gpu,
            &ground_view(&view),
            &mut [&mut raster],
            Some((&mut relief, 1.0)),
            clock,
            None,
            Some((&over, &[])),
        )
        .expect("tiles to draw");

    take_pages(layer, ground.vector_pages());

    let frame = Frame {
        relief: relief_of(&relief),
        ..frame(gpu, (&camera, &view))
    };

    prepare(layer, &frame);
    ground.upload(gpu);

    let list = ground.list(index, &ground_view(&view));
    let mut lists = ground.compositions(index);

    lists.extend(
        stages(layer)
            .into_iter()
            .map(|stage| (stage, &*layer as &dyn Resources)),
    );
    lists.push((&list, &ground));
    compare(renderer, &view, &lists, name);
}

/// `tests/wgpu.rs`'s `fills_over_relief`: a fill layer of one color over `raster_over_relief`'s ground, drawn into the
/// ground's pages composed under it, from the scene's fill layer
#[test]
fn fills_over_relief() {
    let Some(renderer) = Renderer::new() else {
        let _ = writeln!(std::io::stderr(), "skipped: no Metal device");

        return;
    };
    let gpu = renderer.memory();
    let center = mercator_center();
    let (points, ring_start, polygon_start) = fill_geometry(center, unit_at(center) * 1000.0, &[&RELIEF_POLYGON]);
    let points = isard_graphic_engine::scene::points(&points);
    let polygons = Polygons {
        points: &points,
        ring_start: &ring_start,
        polygon_start: &polygon_start,
    };
    let mut fills = FillLayer::new(gpu, &polygons, &[0], 1).expect("a fill layer");

    fills.features.set_style(gpu, &fill_style([0.95, 0.6, 0.1, 0.6]));
    compare_over_relief(
        &renderer,
        &mut fills,
        (
            FillLayer::page_content,
            FillLayer::take_pages,
            |layer: &mut FillLayer, frame: &Frame| {
                layer.prepare(frame);
            },
            |layer: &FillLayer| layer.stages().collect(),
        ),
        "fills-over-relief",
    );
}

/// `tests/wgpu.rs`'s `feature_lines_over_relief`: three opaque lines and a translucent one crossing them over
/// `raster_over_relief`'s ground, drawn into the ground's pages composed under them, from the scene's line layer
#[test]
fn feature_lines_over_relief() {
    let Some(renderer) = Renderer::new() else {
        let _ = writeln!(std::io::stderr(), "skipped: no Metal device");

        return;
    };
    let gpu = renderer.memory();
    let center = mercator_center();
    let lines: [&[(f64, f64)]; 4] = [
        &[(-9000.0, -6000.0), (9000.0, -6000.0)],
        &[(-9000.0, 0.0), (0.0, 3000.0), (9000.0, 0.0)],
        &[(-9000.0, 6000.0), (9000.0, 6000.0)],
        &[(-6000.0, -9000.0), (6000.0, 9000.0)],
    ];
    let (points, start, feature) = line_geometry(center, unit_at(center), &lines);
    let geometry = Polylines {
        points: &points,
        start: &start,
        feature: &feature,
    };
    let mut layer =
        LineLayer::new(gpu, &geometry, (&[], AltitudeReference::Ground), lines.len()).expect("a line layer");
    let style: Vec<f32> = [
        line_style([0.1, 0.1, 0.5, 1.0], 4.0),
        line_style([0.8, 0.1, 0.1, 1.0], 4.0),
        line_style([0.1, 0.5, 0.1, 1.0], 4.0),
        line_style([0.95, 0.6, 0.1, 0.5], 10.0),
    ]
    .concat();

    layer.features.set_style(gpu, &style);
    compare_over_relief(
        &renderer,
        &mut layer,
        (
            LineLayer::page_content,
            LineLayer::take_pages,
            |layer: &mut LineLayer, frame: &Frame| {
                layer.prepare(frame);
            },
            |layer: &LineLayer| layer.stages().collect(),
        ),
        "feature-lines-over-relief",
    );
}

/// `tests/wgpu.rs`'s `feature_volumes`: a volume layer (a square with a hole from the ground, a triangle in the air over
/// it), drawn from the scene's volume layer (`isard_layers::city::volumes`)
#[test]
fn feature_volumes() {
    let Some(renderer) = Renderer::new() else {
        let _ = writeln!(std::io::stderr(), "skipped: no Metal device");

        return;
    };
    let gpu = renderer.memory();
    let center = mercator_center();
    let (points, ring_start, polygon_start) = fill_geometry(center, unit_at(center), &FILL_POLYGONS);
    let points = isard_graphic_engine::scene::points(&points);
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

/// `tests/wgpu.rs`'s `network`: a grid of streets on flat ground colored by a front from a corner, drawn from the scene's
/// network (`isard_layers::networks::layer`)
#[test]
fn network() {
    let Some(renderer) = Renderer::new() else {
        let _ = writeln!(std::io::stderr(), "skipped: no Metal device");

        return;
    };
    let gpu = renderer.memory();
    let center = mercator_center();
    let (mercator, edges, values) = network_grid(center, unit_at(center), (6, 80.0));
    let mut network = NetworkLayer::new(gpu, &mercator, &edges, None).expect("a network");

    network.set_style(gpu, &network_style(6.0, (0.0, 0.0), 600.0));

    network.set_values(gpu, Some(&values)).expect("a value a node");

    let camera = camera();
    let view = camera.view();
    let frame = frame(gpu, (&camera, &view));

    gpu.release();
    network.prepare(&frame, None);
    compare(&renderer, &view, &[(network.list(), &network)], "network");
}

/// `tests/wgpu.rs`'s `network_over_relief`: a network over `raster_over_relief`'s ground, its halo drawn directly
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
    let tops = ReliefTops::new(relief.kept_altitudes().expect("altitudes").tops(1.0));
    let mut raster = raster(gpu, &view, &tops);
    let mut ground = Ground::in_one_frame(Rc::new(Grid::new(gpu)));
    let clock = Clock {
        frame: LOADING_FRAMES + 1,
        now: 0.0,
        fade_ms: 0.0,
    };
    let index = ground
        .draw(
            gpu,
            &ground_view(&view),
            &mut [&mut raster],
            Some((&mut relief, 1.0)),
            clock,
            None,
            None,
        )
        .expect("tiles to draw");

    ground.upload(gpu);

    let list = ground.list(index, &ground_view(&view));
    let center = mercator_center();
    let (mercator, edges, values) = network_grid(center, unit_at(center), (7, 3000.0));
    let mut network = NetworkLayer::new(gpu, &mercator, &edges, None).expect("a network");

    network.set_style(gpu, &network_style(4.0, (18.0, 0.4), 720.0));

    network.set_values(gpu, Some(&values)).expect("a value a node");

    let frame = Frame {
        relief: relief_of(&relief),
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

/// `tests/wgpu.rs`'s `flow`: wind particles moved for a second on flat ground, their trails drawn from the scene's flow
/// (`isard_graphic_engine::renderer::flow`)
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
    let spawn = spawn(&camera, camera.view_bounds());

    flow.trails.set_field((4, 4), (u, v), &bounds);
    flow.trails
        .flow
        .set_style(&FLOW_SPEEDS, &FLOW_COLORS, [2.0, 1.0, 0.0], 80.0, 40.0);
    for _ in 0..FLOW_STEPS {
        flow.trails.step(gpu, 1.0 / 30.0, &spawn);
    }

    let view = camera.view();
    let frame = frame(gpu, (&camera, &view));

    gpu.release();
    flow.trails.prepare(&frame);
    compare(&renderer, &view, &[(flow.trails.list(), &flow.trails)], "flow");
}

/// `tests/wgpu.rs`'s `symbols`: four words of distance field glyphs placed and faded in, drawn from the scene's symbol
/// layer (`isard_layers::labels::layer`) over a glyph atlas of the GPU's memory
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
    let mut grid = collisions::BoxGrid::new(camera.width, camera.height);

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
        images: isard_graphic_engine::renderer::frame::FrameImages {
            glyphs: Some((atlas.object(), (64, 64))),
            ..isard_graphic_engine::renderer::frame::FrameImages::default()
        },
        ..frame(gpu, (&camera, &view))
    };

    gpu.release();
    // Faded in: from nothing, then a fade's length on
    symbols.prepare(&frame, 0.0);
    symbols.prepare(&frame, 1000.0);

    let drawn = compare(&renderer, &view, &[(symbols.list(), &symbols)], "symbols");

    assert_words_drawn(&drawn, &baseline("symbols"));
}

/// `tests/wgpu.rs`'s `picking`: the same layers (volumes, lines on the ground, discs) picked by Metal's picking pass
/// (`Renderer::pick`) at the same points, each answer as wgpu's (`data/pictures/picking.txt`)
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
    let points = isard_graphic_engine::scene::points(&points);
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
    let mut lines =
        LineLayer::new(gpu, &geometry, (&[], AltitudeReference::Ground), LINES.len()).expect("a line layer");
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
            let read = renderer
                .pick(&view, (None, &layers), (WIDTH, HEIGHT), &block)
                .expect("a picking pass");
            let pixels = read_back(gpu, &read);

            ((x, y), block.hit(&pixels, &[0, 1, 2]))
        })
        .collect();

    check_picks("picking", &hits);
}

/// `tests/wgpu.rs`'s `picking_over_relief`: `circles`' discs spread over `raster_over_relief`'s hill, picked by Metal over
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
    let tops = ReliefTops::new(relief.kept_altitudes().expect("altitudes").tops(1.0));
    let mut raster = raster(gpu, &view, &tops);
    let mut ground = Ground::in_one_frame(Rc::new(Grid::new(gpu)));
    let clock = Clock {
        frame: LOADING_FRAMES + 1,
        now: 0.0,
        fade_ms: 0.0,
    };
    let index = ground
        .draw(
            gpu,
            &ground_view(&view),
            &mut [&mut raster],
            Some((&mut relief, 1.0)),
            clock,
            None,
            None,
        )
        .expect("tiles to draw");

    ground.upload(gpu);

    let list = ground.list(index, &ground_view(&view));
    let center = mercator_center();
    let mut circles = circle_layer(gpu, center, unit_at(center) * RELIEF_CIRCLES);
    let frame = Frame {
        relief: relief_of(&relief),
        ..frame(gpu, (&camera, &view))
    };

    circles.prepare(&frame);

    let layers: [(&DrawList, &dyn Resources); 1] = [(circles.list(), &circles)];
    let hits: Vec<Picked> = pick_points()
        .into_iter()
        .map(|(x, y)| {
            let block = pick::Block::around((x as i32, y as i32), PICK_RADIUS, (WIDTH as i32, HEIGHT as i32));
            let read = renderer
                .pick(&view, (Some((&list, &ground)), &layers), (WIDTH, HEIGHT), &block)
                .expect("a picking pass");
            let pixels = read_back(gpu, &read);

            ((x, y), block.hit(&pixels, &[0]))
        })
        .collect();

    check_picks("picking-over-relief", &hits);
}

/// The pixels of a picking pass once the GPU has read them back (`Gpu::take`), waited for
fn read_back(gpu: &dyn Gpu, read: &isard_rhi::memory::Read) -> Vec<u8> {
    loop {
        if let Some(pixels) = gpu.take(read) {
            return pixels.expect("the picking pass's pixels");
        }
        std::thread::sleep(std::time::Duration::from_millis(1));
    }
}

/// Compares Metal's picking answers with wgpu's (`data/pictures/<name>.txt`)
fn check_picks(name: &str, hits: &[Picked]) {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(format!("data/pictures/{name}.txt"));

    assert_eq!(
        pick_lines(hits),
        std::fs::read_to_string(&path).expect("wgpu's answers"),
        "{name}"
    );
}

/// `tests/wgpu.rs`'s `effect_ids`: `picking`'s layers and an effect reading the features' ids, drawn from the scene's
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
    let points = isard_graphic_engine::scene::points(&points);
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
    let mut lines =
        LineLayer::new(gpu, &geometry, (&[], AltitudeReference::Ground), LINES.len()).expect("a line layer");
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

    effects.prepare(
        gpu,
        &EffectFrame {
            inverse: &view.inverse,
            vertical: view.vertical,
            size: (WIDTH, HEIGHT),
            time: 0.0,
            pixel_ratio: 1.0,
        },
        read,
    );

    let scene = Scene {
        view: &view,
        backdrop: None,
        layers: vec![
            (volumes.list(), &volumes as &dyn Resources).into(),
            (lines.list(), &lines as &dyn Resources).into(),
            (circles.list(), &circles as &dyn Resources).into(),
        ],
        copies: &[],
        shadows: None,
        analyses: SceneAnalyses::default(),
        depth_copy: None,
        images: SceneImages::default(),
        clip: isard_graphic_engine::renderer::view::NO_CLIP,
    };

    compare_with_effects(&renderer, (&walk(&scene, &targets), &effects.draws(read)), "effect-ids");
}

/// `tests/wgpu.rs`'s `models`: its file (`data/pictures/model.glb`) decoded here, its image made a mipmapped image of the
/// GPU's memory, drawn from the engine's model layer (`isard_layers::city::models::layer`) at the same instances
#[test]
fn models() {
    model_picture("model", "models", Some("models_clipped"));
}

/// `tests/wgpu.rs`'s `models_repeated`: the image three times along each side of the box's faces
#[test]
fn models_repeated() {
    model_picture("model_repeated", "models_repeated", None);
}

/// The model `data/pictures/<file>.glb` compared with wgpu's picture `name`, and cut by `CITY_CLIP` with its picture
/// `clipped`, if any
fn model_picture(file: &str, name: &str, clipped: Option<&str>) {
    let Some(renderer) = Renderer::new() else {
        let _ = writeln!(std::io::stderr(), "skipped: no Metal device");

        return;
    };
    let gpu = renderer.memory();
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(format!("data/pictures/{file}.glb"));
    let bytes = std::fs::read(path).expect("wgpu's model");
    let mut mesh = isard_layers::city::models::file::decode(&bytes).expect("a model");
    let images = mesh
        .images
        .iter()
        .map(|(bytes, _)| {
            let (width, height, rgba) = decode_png(bytes);
            let image = gpu.image(&rgba, (width, height), true).expect("an image");

            Some((image, rgba.len()))
        })
        .collect();
    let reach = isard_layers::city::models::reach(
        mesh.anchor,
        mesh.primitives
            .iter()
            .flat_map(|p| p.positions.as_chunks::<3>().0.iter().copied()),
    );
    let rig = mesh.rig.take();
    let scene_mesh = UploadedMesh::of_primitives(gpu, (mesh.anchor, &mesh.primitives), images, mesh.listed_features);
    let mut models = HeldModels::new(
        gpu,
        ModelLayer::new(
            Instance::parse(&model_instances()),
            isard_map::ground::AltitudeReference::Ellipsoid,
        ),
    );

    models.set_mesh(gpu, scene_mesh, rig, reach);

    let camera = camera();
    let view = camera.view();
    let frame = frame(gpu, (&camera, &view));

    models.prepare(&frame);
    compare(&renderer, &view, &[(models.list(), &models)], name);
    // `tests/wgpu.rs`'s `models_clipped`: cut by `CITY_CLIP`, the models' pipelines the cut variant
    if let Some(clipped) = clipped {
        compare_cut(
            &renderer,
            (&view, &city_clip(&view)),
            &[(models.list(), &models)],
            clipped,
        );
    }
}

/// `tests/wgpu.rs`'s `tiles3d`: a tileset of one tile (the models' file, decoded with its tile's transform), drawn from
/// the scene's 3D Tiles draws (`isard_graphic_engine::renderer::tiles3d`), its mesh made as `tests/wgpu.rs`'s layer makes it
#[test]
fn tiles3d() {
    tileset_picture("tiles3d", false, false);
}

/// `tests/wgpu.rs`'s `tiles3d_clipped`: the tile cut by `TILESET_CLIP`, its sections filled, the meshes' pipelines the cut
/// variant (`CLIPPED` 1)
#[test]
fn tiles3d_clipped() {
    tileset_picture("tiles3d_clipped", true, false);
}

/// `tests/wgpu.rs`'s `tiles3d_draped`: the tests' raster layer draped on every face of the tileset's mesh
#[test]
fn tiles3d_draped() {
    tileset_picture("tiles3d_draped", false, true);
}

/// The root tile of a tileset, as a 3D Tiles layer reads it
fn root_tile(json: &[u8], url: &str) -> isard_layers::city::tiles3d::tileset::Tile {
    use isard_layers::city::tiles3d::tileset::{Inherited, read};
    let mut tiles = Vec::new();

    read(json, url, &Inherited::ROOT, &mut tiles).expect("the tileset");
    tiles.swap_remove(0)
}

/// How far round the scenes' center the tileset's drape's page table reaches (Mercator; some 100 metres): past its mesh
const TILESET_REACH: f64 = 4e-6;

/// `tests/wgpu.rs`'s `tileset_picture`: the model's tileset from the scene's 3D Tiles draws, cut by `TILESET_CLIP` when
/// `clip`, the tests' raster layer on every face of its mesh when `draped`, compared with wgpu's picture `name`
fn tileset_picture(name: &str, clip: bool, draped: bool) {
    let Some(renderer) = Renderer::new() else {
        let _ = writeln!(std::io::stderr(), "skipped: no Metal device");

        return;
    };
    let gpu = renderer.memory();
    let node = root_tile(tileset_json().as_bytes(), TILESET_URL);
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("data/pictures/model.glb");
    let bytes = std::fs::read(path).expect("wgpu's model");
    let mesh =
        isard_layers::city::tiles3d::content::decode(&bytes, &node.transform, node.y_up, &[], &[]).expect("a tile");
    // Made as the layer makes them: compressed where opaque (`compressTextures` of `addTiles3d`, on by default)
    let images = mesh
        .images
        .iter()
        .map(|(bytes, _)| {
            let (width, height, rgba) = decode_png(bytes);

            Some(images::decoded(gpu, &rgba, (width, height), true).expect("an image"))
        })
        .collect();
    let tile = Tile::new(tile_mesh(gpu, &mesh, images));
    let mut camera = Camera::new(TILESET_VIEW.0, TILESET_VIEW.1, TILESET_ZOOM);

    camera.set_view(TILESET_VIEW.0, TILESET_VIEW.1, TILESET_ZOOM, 55.0, 20.0);
    camera.width = f64::from(WIDTH);
    camera.height = f64::from(HEIGHT);

    let view = camera.view();
    let mut draws = TileDraws::default();
    // The raster draped on the mesh: its page table over the tile, as the layer builds it over the tile's volume
    let raster = raster(gpu, &view, &ReliefTops::default());
    let source = raster.pages();
    let mut table = Drape::default();

    if draped {
        // The tileset stands at the scenes' center
        let center = mercator_center();
        let reach = DVec2::splat(TILESET_REACH);

        table.update(gpu, (center - reach, center + reach), source);
    }

    let ordered = Ordered {
        tile: 0,
        reference: FINEST,
        content: &tile,
        fade: 1.0,
        place: tile_place(&view, tile.mesh.anchor),
        drape: tile_drape(&table, tile.mesh.anchor),
        page: table.texture().map(isard_rhi::memory::Table::object),
    };
    let look = TileLook {
        style: TileStyle {
            color: None,
            opacity: 1.0,
            point_size: 2.0,
        },
        facades: false,
        colored: false,
        drape: draped.then(|| DrapeLook {
            strength: source.strength,
            all_faces: true,
            pool: source.pool.image().object(),
        }),
    };

    draws.prepare((gpu, &tiles_frame()), std::iter::once(ordered), &look);

    let one = OneTile {
        draws: &draws,
        tile: &tile,
    };

    let cut = if clip {
        Some(clip_box(TILESET_CLIP, Some(TILESET_SECTION)))
            .map_or(isard_graphic_engine::renderer::view::NO_CLIP, |volume| {
                volume.in_view(&view, 0.0)
            })
    } else {
        isard_graphic_engine::renderer::view::NO_CLIP
    };

    compare_cut(&renderer, (&view, &cut), &[(draws.list(), &one)], name);
}

/// `tests/wgpu.rs`'s `tiles3d_ktx2`: the Lille photomesh tile, its KTX2 images transcoded as the layer transcodes them
/// (`isard_graphic_engine::renderer::images::ktx2`: the best format the GPU reads), drawn from the scene's 3D Tiles draws
#[test]
fn tiles3d_ktx2() {
    let Some(renderer) = Renderer::new() else {
        let _ = writeln!(std::io::stderr(), "skipped: no Metal device");

        return;
    };
    let gpu = renderer.memory();
    let node = root_tile(ktx2_tileset_json().as_bytes(), KTX2_TILESET_URL);
    let bytes = include_bytes!("../../../crates/technique/graphic-engine/data/lille_ktx2.glb");
    let mesh =
        isard_layers::city::tiles3d::content::decode(bytes, &node.transform, node.y_up, &[], &[]).expect("a tile");
    let images = mesh
        .images
        .iter()
        .map(|(bytes, _)| Some(images::ktx2(gpu, bytes).expect("a KTX2 image")))
        .collect();
    let tile = Tile::new(tile_mesh(gpu, &mesh, images));
    let (lon, lat) = ktx2_view();
    let mut camera = Camera::new(lon, lat, KTX2_ZOOM);

    camera.set_view(lon, lat, KTX2_ZOOM, 55.0, 0.0);
    camera.width = f64::from(WIDTH);
    camera.height = f64::from(HEIGHT);

    let view = camera.view();
    let mut draws = TileDraws::default();
    let ordered = Ordered {
        tile: 0,
        reference: FINEST,
        content: &tile,
        fade: 1.0,
        place: tile_place(&view, tile.mesh.anchor),
        drape: None,
        page: None,
    };
    let look = TileLook {
        style: TileStyle {
            color: None,
            opacity: 1.0,
            point_size: 2.0,
        },
        facades: false,
        colored: false,
        drape: None,
    };

    draws.prepare((gpu, &tiles_frame()), std::iter::once(ordered), &look);

    let one = OneTile {
        draws: &draws,
        tile: &tile,
    };

    compare(&renderer, &view, &[(draws.list(), &one)], "tiles3d_ktx2");
}

/// `tests/wgpu.rs`'s `tiles3d_features`: the instanced tile of the 3D Tiles samples, its features colored as an
/// application's function gives them (`isard_graphic_engine::renderer::tiles3d::Tile::color_features`), every fifth hidden
#[test]
fn tiles3d_features() {
    let Some(renderer) = Renderer::new() else {
        let _ = writeln!(std::io::stderr(), "skipped: no Metal device");

        return;
    };
    let gpu = renderer.memory();
    let node = root_tile(features_tileset_json().as_bytes(), FEATURES_TILESET_URL);
    let bytes = include_bytes!("../../../crates/domain/layers/data/tiles3d/instancedWithBatchTable.i3dm");
    let mesh = isard_layers::city::tiles3d::task::decode(bytes, &node.transform, node.y_up).expect("a tile");
    let images = mesh
        .images
        .iter()
        .map(|(bytes, _)| {
            let (width, height, rgba) = decode_png(bytes);

            Some(images::decoded(gpu, &rgba, (width, height), true).expect("an image"))
        })
        .collect();
    let mut tile = Tile::new(tile_mesh(gpu, &mesh, images));
    let count = tile.mesh.feature_count;

    assert!(tile.color_features(gpu, &feature_rgba(count), 1));

    let (lon, lat) = features_view();
    let mut camera = Camera::new(lon, lat, FEATURES_ZOOM);

    camera.set_view(lon, lat, FEATURES_ZOOM, 55.0, 0.0);
    camera.width = f64::from(WIDTH);
    camera.height = f64::from(HEIGHT);

    let view = camera.view();
    let mut draws = TileDraws::default();
    let ordered = Ordered {
        tile: 0,
        reference: FINEST,
        content: &tile,
        fade: 1.0,
        place: tile_place(&view, tile.mesh.anchor),
        drape: None,
        page: None,
    };
    let look = TileLook {
        style: TileStyle {
            color: None,
            opacity: 1.0,
            point_size: 2.0,
        },
        facades: false,
        colored: true,
        drape: None,
    };

    draws.prepare((gpu, &tiles_frame()), std::iter::once(ordered), &look);

    let one = OneTile {
        draws: &draws,
        tile: &tile,
    };

    compare(&renderer, &view, &[(draws.list(), &one)], "tiles3d_features");
}

/// `tests/wgpu.rs`'s `tiles3d_splats`: 36 Gaussian splats at their own depths, sorted and projected by Metal's compute
/// from the scene's dispatches (`isard_graphic_engine::renderer::splats`), drawn back to front
#[test]
fn tiles3d_splats() {
    splats_picture("tiles3d_splats", None);
}

/// `tests/wgpu.rs`'s `tiles3d_splats_clipped`: the splats cut by `SPLATS_CLIP`, the projection's kernel the cut variant
/// (`CLIPPED` 1) with the volume in the view's uniforms
#[test]
fn tiles3d_splats_clipped() {
    splats_picture("tiles3d_splats_clipped", Some(&SPLATS_CLIP));
}

/// The splats' tile drawn by Metal from the scene's dispatches and list, off the frame then laid over it, cut by `clip` (`clip_box`'s numbers,
/// above the ellipsoid) if any, compared with wgpu's picture `name`
fn splats_picture(name: &str, clip: Option<&[f64; 7]>) {
    let Some(renderer) = Renderer::new() else {
        let _ = writeln!(std::io::stderr(), "skipped: no Metal device");

        return;
    };
    let gpu = renderer.memory();
    let node = root_tile(splats_tileset_json().as_bytes(), SPLATS_TILESET_URL);
    let mesh = isard_layers::city::tiles3d::task::decode(&splats_glb(), &node.transform, node.y_up).expect("a tile");
    let mut tile = Tile::new(tile_mesh(gpu, &mesh, Vec::new()));

    for splats in &mesh.splats {
        if let Some(piece) = isard_graphic_engine::renderer::splats::SplatPiece::new(
            gpu,
            &isard_graphic_engine::renderer::splats::vertices(splats),
        )
        .expect("splats")
        {
            tile.splats.push(piece);
        }
    }

    let mut camera = camera();

    camera.set_view(TILESET_VIEW.0, TILESET_VIEW.1, TILESET_ZOOM, 55.0, 20.0);

    let view = camera.view();
    // The scene's preparation, as the layer's: the tile's direction, its pieces ordered, sorted and projected
    let to_clip = view.view_proj * view.ecef_matrix(tile.mesh.anchor);

    for (_, direction) in isard_graphic_engine::renderer::splats::splat_order([(0, to_clip)]) {
        isard_graphic_engine::renderer::splats::prepare_pieces(&mut tile.splats, gpu, direction);
    }

    let mut draws = TileDraws::default();
    let ordered = Ordered {
        tile: 0,
        reference: FINEST,
        content: &tile,
        fade: 1.0,
        place: tile_place(&view, tile.mesh.anchor),
        drape: None,
        page: None,
    };
    let look = TileLook {
        style: TileStyle {
            color: None,
            opacity: 1.0,
            point_size: 2.0,
        },
        facades: false,
        colored: false,
        drape: None,
    };

    // Off the frame, as wgpu draws them: single-sampled into their own target, hidden by the camera's depth, then laid
    // over the frame (`SplatsInto::Alone`)
    let mut targets = Targets::default();

    targets
        .prepare(gpu, (WIDTH, HEIGHT), (false, true, false))
        .expect("the frame's targets");

    let depth = targets.camera_depth().expect("the camera's depth");

    draws.prepare((gpu, &tiles_frame()), std::iter::once(ordered), &look);
    draws.list_splats(
        gpu,
        (
            &[0],
            SplatsInto::Alone {
                size: (WIDTH, HEIGHT),
                depth,
            },
        ),
        |_| Some(&tile),
    );

    let one = OneTile {
        draws: &draws,
        tile: &tile,
    };

    let cut = clip
        .map(|numbers| clip_box(*numbers, None))
        .map_or(isard_graphic_engine::renderer::view::NO_CLIP, |volume| {
            volume.in_view(&view, 0.0)
        });

    renderer
        .dispatch((&view, &cut), &[(draws.dispatches(), &one)])
        .expect("the splats sorted and projected");

    // The frame's graph: the camera's depth, the splats off the frame, the frame with them laid over it
    let scene = Scene {
        view: &view,
        backdrop: None,
        layers: vec![(draws.list(), &one as &dyn Resources).into()],
        copies: &[],
        shadows: None,
        analyses: SceneAnalyses::default(),
        depth_copy: None,
        images: SceneImages::default(),
        clip: cut,
    };

    compare_nodes(&renderer, &walk(&scene, &targets), name);
}

/// A point cloud's draws (`isard_graphic_engine::renderer::points`) and its nodes' points by number, as the renderer
/// reads them
struct Cloud<'a> {
    draws: &'a isard_graphic_engine::renderer::points::PointDraws,
    nodes: &'a [(isard_rhi::memory::Buffer, u32)],
}

impl Resources for Cloud<'_> {
    fn mesh(
        &self,
        draw: &isard_graphic_engine::renderer::draw::Draw,
    ) -> Option<isard_graphic_engine::renderer::draw::Mesh<'_>> {
        self.draws
            .mesh(draw, |node| self.nodes.get(node as usize).map(|(buffer, _)| buffer))
    }

    fn bindings(
        &self,
        draw: &isard_graphic_engine::renderer::draw::Draw,
    ) -> Option<isard_graphic_engine::renderer::draw::Bindings<'_>> {
        self.draws.bindings(draw)
    }

    fn offscreen(
        &self,
        _: &isard_graphic_engine::renderer::draw::DrawList,
    ) -> Option<isard_graphic_engine::renderer::graph::Target<'_>> {
        self.draws.target()
    }
}

/// `tests/wgpu.rs`'s `copc`: the COPC file of the shared scenes read as the native layer reads it (its head, its
/// hierarchy's page, its root's chunk decoded by `isard_layers::lidar::points`, placed by the same CRS), its root's
/// points drawn by Metal from the graphic engine's list (`Material::Points`), colored by their RGB
#[test]
fn copc() {
    copc_picture("copc", None, None);
}

/// `tests/wgpu.rs`'s `copc_clipped`: `copc` cut by `COPC_CLIP`, each point tested in its vertex shader (`CLIPPED`, the
/// volume in the view's uniforms)
#[test]
fn copc_clipped() {
    copc_picture("copc_clipped", None, Some(&COPC_CLIP));
}

/// `tests/wgpu.rs`'s `copc_edl_clipped`: `copc_edl` cut by `COPC_CLIP`, the lit points cut as the frame's are
#[test]
fn copc_edl_clipped() {
    copc_picture(
        "copc_edl_clipped",
        Some(
            r#"{"colorBy":"elevation","pointSize":4,"maxPointSize":4,"sizeMode":"fixed","edl":true,"elevationRange":[0,18]}"#,
        ),
        Some(&COPC_CLIP),
    );
}

/// `tests/wgpu.rs`'s `copc_edl`: the same cloud styled as its page's numbers say (round points of 4 pixels, colored by
/// their altitude through a grey ramp), lit by Eye-Dome Lighting: drawn into the layer's targets (`Pass::Offscreen`,
/// the scene's "offscreen" node), then laid over the frame (`Material::Edl`)
#[test]
fn copc_edl() {
    copc_picture(
        "copc_edl",
        Some(
            r#"{"colorBy":"elevation","pointSize":4,"maxPointSize":4,"sizeMode":"fixed","edl":true,"elevationRange":[0,18]}"#,
        ),
        None,
    );
}

/// `copc_file`'s root drawn by Metal from the scene's list, styled by the page's numbers (`style`, its classes and ramp
/// grey) if any, as the layer looks it (`PointStyle::look`), cut by `clip` (`clip_box`'s numbers, above the
/// ellipsoid) if any, compared with wgpu's picture `name`
fn copc_picture(name: &str, style: Option<&str>, clip: Option<&[f64; 7]>) {
    use isard_graphic_engine::renderer::points::{PointDraws, PointNode, PointsFrame};
    use isard_layers::lidar::copc::{Copc, Head, Key, parse_page};
    use isard_layers::lidar::frame::{Units, geodetic, node_grid};
    use isard_layers::lidar::style::PointCloudStyle;

    let Some(renderer) = Renderer::new() else {
        let _ = writeln!(std::io::stderr(), "skipped: no Metal device");

        return;
    };
    let gpu = renderer.memory();
    let file = copc_file();
    let Ok(Head::Ready(copc)) = Copc::parse(&file) else {
        panic!("the COPC head");
    };
    let page = copc.info.root_page;
    let inverse = |xy: &[f64]| Ok(copc_inverse(xy));
    let units = Units {
        geoid: false,
        vertical: 1.0,
        metres: isard_layers::lidar::frame::unit_metres(&copc.info, inverse).expect("the CRS places the points"),
        offset: 0.0,
    };
    let entries = parse_page(&copc_range(&file, page.offset..page.offset + page.size)).expect("the page");
    let root = entries
        .iter()
        .find(|entry| entry.key == Key::ROOT && entry.count > 0)
        .expect("the root holds points");
    let (offset, size, count) = (root.offset, root.size, root.count.unsigned_abs());
    let (grid, anchor, up, base) = node_grid(Key::ROOT.cube(&copc.info), &units, inverse).expect("the root's grid");
    let root_lat = geodetic(&[copc.info.center], &units, inverse).expect("the root placed")[0].y;
    let header = &copc.header;
    let layout = isard_layers::lidar::points::Layout {
        format: header.point_format,
        record_length: usize::from(header.record_length),
        scale: header.scale,
        offset: header.offset,
    };
    let chunk = copc_range(&file, offset..offset + u64::from(size));
    let vertices =
        isard_layers::lidar::points::copc_vertices(&chunk, &copc.laz, &layout, &grid, count).expect("the root decoded");
    let nodes = [(gpu.buffer(isard_rhi::memory::BufferUse::Instances, &vertices), count)];
    let (lon, lat, zoom, pitch, bearing) = COPC_VIEW;
    let mut camera = camera();

    camera.set_view(lon, lat, zoom, pitch, bearing);

    let view = camera.view();
    let frame = frame(gpu, (&camera, &view));
    // As the layer looks and places them (`PointStyle::look`, `lidar::layer`'s `place_node`): the file has colors, its
    // altitudes its header's
    let parsed = style
        .map_or_else(|| Ok(PointCloudStyle::default()), PointCloudStyle::from_json)
        .expect("the page's style")
        .points();
    let look = parsed.look(true, Some([header.min[2], header.max[2]]), None);
    let (strength, radius) = parsed.edl;
    let shading = (strength > 0.0).then_some(isard_graphic_engine::renderer::edl::Shading {
        strength,
        radius_px: radius,
    });
    let local = view.ecef_matrix(anchor);
    let node = PointNode {
        to_clip: view.view_proj * local,
        local,
        up,
        base,
        spacing: copc.info.spacing * units.metres * view.pixels_per_metre(root_lat) * view.center_distance,
        node: 0,
        count,
    };
    let points_frame = PointsFrame {
        size: frame.camera.size,
        pixel_ratio: frame.pixel_ratio,
        canvas: frame.canvas,
        depth: isard_graphic_engine::renderer::edl::DepthRange {
            near: view.near,
            far: view.far,
            orthographic: view.orthographic,
        },
    };
    let defaults = PointCloudStyle::default();
    let mut draws = PointDraws::new(gpu, &defaults.palette(), &defaults.ramp()).expect("the points' tables");

    if style.is_some() {
        let grey: Vec<u8> = (0..=255u8).flat_map(|v| [v, v, v, 255]).collect();

        draws.set_palette(gpu, &grey);
        draws.set_ramp(gpu, &grey);
    }
    draws.prepare((gpu, &points_frame), &look, &[node], shading);

    let cut = clip
        .map(|numbers| clip_box(*numbers, None))
        .map_or(isard_graphic_engine::renderer::view::NO_CLIP, |volume| {
            volume.in_view(&view, 0.0)
        });

    compare_cut(
        &renderer,
        (&view, &cut),
        &[(
            draws.list(),
            &Cloud {
                draws: &draws,
                nodes: &nodes,
            },
        )],
        name,
    );
}

/// A frame's 3D Tiles draws and the one tile they draw, as the renderer reads them
struct OneTile<'a> {
    draws: &'a TileDraws,
    tile: &'a Tile,
}

impl isard_graphic_engine::renderer::compute::Dispatched for OneTile<'_> {
    fn groups(
        &self,
        dispatch: &isard_graphic_engine::renderer::compute::Dispatch,
    ) -> Option<[isard_rhi::memory::Group<'_>; isard_graphic_engine::renderer::compute::KERNEL_GROUPS]> {
        self.draws.dispatch_groups(dispatch, self.tile)
    }
}

impl Resources for OneTile<'_> {
    fn mesh(
        &self,
        draw: &isard_graphic_engine::renderer::draw::Draw,
    ) -> Option<isard_graphic_engine::renderer::draw::Mesh<'_>> {
        self.draws.mesh(draw, |_| Some(self.tile))
    }

    fn bindings(
        &self,
        draw: &isard_graphic_engine::renderer::draw::Draw,
    ) -> Option<isard_graphic_engine::renderer::draw::Bindings<'_>> {
        self.draws.bindings(draw, |_| Some(self.tile))
    }

    fn offscreen(
        &self,
        _: &isard_graphic_engine::renderer::draw::DrawList,
    ) -> Option<isard_graphic_engine::renderer::graph::Target<'_>> {
        self.draws.target()
    }
}

/// `tests/wgpu.rs`'s `feature_lines`: line layers on the ground (a road, a translucent line crossing itself) and in space
/// (a line rising over them), drawn from the scene's line layers (`isard_layers::feature_layers::lines`)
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
    let mut on_ground =
        LineLayer::new(gpu, &geometry, (&[], AltitudeReference::Ground), LINES.len()).expect("a line layer");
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
    let mut in_space = LineLayer::new(gpu, &geometry, (&heights, AltitudeReference::Ground), 1).expect("a line layer");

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

    {
        let mut ground = Ground::in_one_frame(Rc::new(Grid::new(gpu)));
        let index = ground_under((gpu, &mut ground), (&camera, &view), &mut layer, None);

        gpu.release();
        if layer.prepare(&frame) {
            layer.finish(&frame);
        }
        ground.upload(gpu);

        let list = ground.list(index, &ground_view(&view));
        let mut lists = pages_lists(&ground, index, &layer);

        lists.push((&list, &ground));
        lists.push((&layer.list, &layer));
        compare(&renderer, &view, &lists, "vector-blocks-alone");
    }

    // Over `raster_alone`'s raster, in the sun, then at night: their windows lit
    let mut raster = raster(gpu, &view, &ReliefTops::default());
    let mut ground = Ground::in_one_frame(Rc::new(Grid::new(gpu)));
    let index = ground_under((gpu, &mut ground), (&camera, &view), &mut layer, Some(&mut raster));

    ground.upload(gpu);

    let ground_list = ground.list(index, &ground_view(&view));
    let sunlit = [
        (
            sunlight::sunlight(220.0, 35.0, 0.6, 0.0),
            0.0,
            "vector-blocks-in-the-sun",
        ),
        (
            sunlight::sunlight(f64::NAN, f64::NAN, 0.0, 0.9),
            0.9,
            "vector-blocks-at-night",
        ),
    ];

    for (sun, night, name) in sunlit {
        let frame = Frame { night, ..frame };

        if layer.prepare(&frame) {
            layer.finish(&frame);
        }
        compare_sunlit(
            &renderer,
            (&view, &pages_lists(&ground, index, &layer), (&ground_list, &ground)),
            &[(&layer.list, &layer)],
            (sun.expect("a sun or a night"), name),
        );
    }
}

/// The slots of `raster_alone`'s pool
const SLOTS: usize = 256;

/// Frames a source is given at most to load what its view wants (each loads what the last one's plan misses)
const LOADING_FRAMES: u64 = 32;

/// How `tests/wgpu.rs` shows a layer added as the native tests add theirs: whole, its colors, unclipped
const SHOWN: Look = Look {
    opacity: 1.0,
    saturation: 1.0,
    clip: [-1e9, 1e9],
};

/// A raster source as `tests/wgpu.rs`'s (the scene's tiles, `RasterTiles`), its tiles of `view` lifted by the relief's
/// `tops` loaded as the host's images are copied in: frame after frame, each the tiles its tree asks
fn raster(gpu: &dyn Gpu, view: &isard_map::camera::View, tops: &ReliefTops) -> RasterTiles {
    raster_to(gpu, view, tops, 19)
}

/// The same, loading its tiles down to `max_z` (enlarged past it)
fn raster_to(gpu: &dyn Gpu, view: &isard_map::camera::View, tops: &ReliefTops, max_z: u8) -> RasterTiles {
    raster_of(gpu, view, tops, max_z, |tile| {
        tile_pixels(u32::from(tile.z), tile.x, tile.y)
    })
}

/// The same, each tile's pixels given by `pixels`
fn raster_of(
    gpu: &dyn Gpu,
    view: &isard_map::camera::View,
    tops: &ReliefTops,
    max_z: u8,
    pixels: impl Fn(TileId) -> Vec<u8>,
) -> RasterTiles {
    let kind = Kind {
        zooms: (0, max_z),
        slots: SLOTS,
        side: 256,
        elevation: false,
    };
    let mut raster = RasterTiles::new(gpu, kind, SHOWN).expect("a pool");

    for frame in 1..=LOADING_FRAMES {
        raster.update(view, tops, (false, frame as f64));

        let (asked, _) = raster.take_requests();

        if asked.is_empty() {
            break;
        }
        for (load, tile) in asked {
            if let Some(slot) = raster.install(load.node, None, 0.0) {
                gpu.write_array(raster.pool(), u32::from(slot), &pixels(tile));
            }
        }
        raster.show_loaded();
    }

    raster
}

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

/// The relief of the hill under `camera` (exaggerated 1), loaded as `tests/wgpu.rs`'s engine loads it: frame after frame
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
        let tops = ReliefTops::new(relief.kept_altitudes().expect("altitudes").tops(1.0));

        relief.update(&camera.view(), &tops, (false, frame as f64));

        let (asked, _) = relief.take_requests();

        for &(load, tile) in &asked {
            relief.install_heights(gpu, load.node, &hill(tile), 0.0);
        }
        relief.show_loaded();
        if let Some(h) = relief
            .kept_altitudes()
            .and_then(|kept| kept.altitude(mercator_center()))
        {
            camera.elevation = h;
        }
        if asked.is_empty() {
            break;
        }
    }

    relief
}

/// `tests/wgpu.rs`'s `ground_layer_over_relief`: a ground layer (the application's WGSL `ground(offset)` over the
/// ground's tiles drawn again) over a raster on the hill, Metal's slots for the ground's group and the layer's own
#[test]
fn ground_layer_over_relief() {
    ground_layer(true, "ground-layer-over-relief");
}

/// `tests/wgpu.rs`'s `ground_layer_flat`: the same on flat ground, drawn over everything there
#[test]
fn ground_layer_flat() {
    ground_layer(false, "ground-layer-flat");
}

/// A raster, over the hill when `lifted`, and the ground layer of `GROUND_LAYER` over it, compared with picture `name`
fn ground_layer(lifted: bool, name: &str) {
    use isard_layers::relief::ground_layer::{GroundCamera, GroundLayer};

    let Some(renderer) = Renderer::new() else {
        let _ = writeln!(std::io::stderr(), "skipped: no Metal device");

        return;
    };
    let gpu = renderer.memory();
    let mut camera = Camera::new(CENTER.0, CENTER.1, 10.0);

    camera.set_view(CENTER.0, CENTER.1, 10.0, 70.0, 30.0);
    camera.width = f64::from(WIDTH);
    camera.height = f64::from(HEIGHT);

    let mut relief = lifted.then(|| relief(gpu, &mut camera));
    let view = camera.view();
    let tops = relief.as_ref().map_or_else(ReliefTops::default, |relief| {
        ReliefTops::new(relief.kept_altitudes().expect("altitudes").tops(1.0))
    });
    let mut raster = raster(gpu, &view, &tops);
    let mut ground = Ground::in_one_frame(Rc::new(Grid::new(gpu)));
    let clock = Clock {
        frame: LOADING_FRAMES + 1,
        now: 0.0,
        fade_ms: 0.0,
    };
    let index = ground
        .draw(
            gpu,
            &ground_view(&view),
            &mut [&mut raster],
            relief.as_mut().map(|relief| (relief, 1.0)),
            clock,
            None,
            None,
        )
        .expect("tiles to draw");
    let (center, half) = (mercator_center(), glam::DVec2::splat(GROUND_LAYER_SPAN / 2.0));
    let uniforms = [
        ("tint".to_owned(), "vec4f".to_owned()),
        ("span".to_owned(), "f32".to_owned()),
    ];
    let mut layer = GroundLayer::new(
        gpu,
        (GROUND_LAYER, &uniforms),
        camera.body.circumference(),
        center,
        (center - half, center + half),
    )
    .expect("a ground layer well described");

    layer
        .draws
        .set_uniform(gpu, "tint", &GROUND_LAYER_TINT)
        .expect("its tint declared");
    layer
        .draws
        .set_uniform(gpu, "span", &[GROUND_LAYER_SPAN])
        .expect("its span declared");
    layer
        .draws
        .set_texture(
            gpu,
            "checker",
            isard_rhi::memory::ArrayFormat::Rgba8,
            (2, 2, 0),
            Some(&CUSTOM_CHECKER),
        )
        .expect("its checker made");
    layer.prepare(
        &frame(gpu, (&camera, &view)),
        &ground,
        &GroundCamera {
            center: camera.center,
            zoom: camera.zoom,
            fog: None,
        },
    );
    ground.upload(gpu);

    let list = ground.list(index, &ground_view(&view));
    let over = layer.draws.over(&ground);

    compare(&renderer, &view, &[(&list, &ground), (layer.draws.list(), &over)], name);
}

/// `tests/wgpu.rs`'s `raster_over_relief`: a raster layer over the hill's relief, the camera tilted (zoom 10, pitch 70°,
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
    let tops = ReliefTops::new(relief.kept_altitudes().expect("altitudes").tops(1.0));
    let mut raster = raster(gpu, &view, &tops);
    let mut ground = Ground::in_one_frame(Rc::new(Grid::new(gpu)));
    let clock = Clock {
        frame: LOADING_FRAMES + 1,
        now: 0.0,
        fade_ms: 0.0,
    };
    let index = ground
        .draw(
            gpu,
            &ground_view(&view),
            &mut [&mut raster],
            Some((&mut relief, 1.0)),
            clock,
            None,
            None,
        )
        .expect("tiles to draw");

    ground.upload(gpu);

    let list = ground.list(index, &ground_view(&view));

    compare(&renderer, &view, &[(&list, &ground)], "raster-over-relief");
}

/// `tests/wgpu.rs`'s `raster_alone`: a raster layer over Web Mercator's plane from above, turned, its tiles covering the
/// frame, drawn by the renderer's ground (`isard_graphic_engine::renderer::ground`) from its draw list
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
    let mut ground = Ground::in_one_frame(Rc::new(Grid::new(gpu)));
    let clock = Clock {
        frame: 3,
        now: 0.0,
        fade_ms: 0.0,
    };
    let index = ground
        .draw(gpu, &ground_view(&view), &mut [&mut raster], None, clock, None, None)
        .expect("tiles to draw");

    ground.upload(gpu);

    let list = ground.list(index, &ground_view(&view));

    compare(&renderer, &view, &[(&list, &ground)], "raster-alone");
}

/// `tests/wgpu.rs`'s `blocks_in_the_sun`: `blocks_alone`'s blocks over `raster_alone`'s raster, the sun casting their
/// shadows (azimuth 220°, altitude 35°, opacity 0.6): the blocks' depth drawn from the sun into its map and from the
/// camera, then the frame, the ground and the blocks, and the shadows multiplied into it (`isard_graphic_engine::renderer::shadows`), the
/// passes of the frame's graph drawn on Metal in turn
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
    let mut ground = Ground::in_one_frame(Rc::new(Grid::new(gpu)));
    let clock = Clock {
        frame: 3,
        now: 0.0,
        fade_ms: 0.0,
    };
    let index = ground
        .draw(gpu, &ground_view(&view), &mut [&mut raster], None, clock, None, None)
        .expect("tiles to draw");

    ground.upload(gpu);

    let ground_list = ground.list(index, &ground_view(&view));

    let blocks: Vec<(&DrawList, &dyn Resources)> = layers.iter().map(|l| (l.list(), l as &dyn Resources)).collect();

    compare_sunlit(
        &renderer,
        (&view, &[], (&ground_list, &ground)),
        &blocks,
        (
            sunlight::sunlight(220.0, 35.0, 0.6, 0.0).expect("a sun casting shadows"),
            "blocks-in-the-sun",
        ),
    );
}

/// `tests/wgpu.rs`'s `blocks_with_effects`: `blocks_alone`'s blocks, the camera's depth drawn, then the page's effects over
/// the frame from the scene's (`isard_graphic_engine::renderer::effects`), each from the last one's image into the next. The layers held
/// as a host without wgpu holds them (`isard_map::map::layer::Layer`): prepared, listed and laid through it
#[test]
fn blocks_with_effects() {
    use isard_map::map::layer::Layer;

    let Some(renderer) = Renderer::new() else {
        let _ = writeln!(std::io::stderr(), "skipped: no Metal device");

        return;
    };
    let gpu = renderer.memory();
    let center = mercator_center();
    let mut layers: Vec<Box<dyn Layer>> = vec![
        Box::new(layer(gpu, center, &grid(), 30.0)),
        Box::new(layer(gpu, center, &TOWER, 40.0)),
    ];
    let camera = camera();
    let view = camera.view();
    let frame = frame(gpu, (&camera, &view));

    gpu.release();
    for layer in &mut layers {
        layer.update(&frame, &FrameLoading::alone(0.0));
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

    effects.prepare(
        gpu,
        &EffectFrame {
            inverse: &view.inverse,
            vertical: view.vertical,
            size: (WIDTH, HEIGHT),
            time: 0.0,
            pixel_ratio: 1.0,
        },
        read,
    );

    let mut scene = Scene {
        view: &view,
        backdrop: None,
        layers: Vec::new(),
        copies: &[],
        shadows: None,
        analyses: SceneAnalyses::default(),
        depth_copy: None,
        images: SceneImages::default(),
        clip: isard_graphic_engine::renderer::view::NO_CLIP,
    };

    for layer in &layers {
        let layering = isard_graphic_engine::renderer::graph::Layering {
            repeats: layer.repeats_on_world_copies(),
            above_shadows: layer.above_shadows(),
            ..isard_graphic_engine::renderer::graph::Layering::PLAIN
        };

        assert!(
            isard_map::map::layer::write_frame_list(layer, &mut scene, layering),
            "a layer of the scene lists its draws"
        );
    }

    compare_with_effects(
        &renderer,
        (&walk(&scene, &targets), &effects.draws(read)),
        "blocks-with-effects",
    );
}

/// `tests/wgpu.rs`'s `globe_alone`: the globe seen from afar, no layer, drawn by the scene's backdrop
/// (`isard_layers::backdrop`: space, its stars and halo, the globe's sphere) from its draw list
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
    compare(
        &renderer,
        &view,
        &[(backdrop.draws.list(), &backdrop.draws)],
        "globe-alone",
    );
}

/// `tests/wgpu.rs`'s `custom_layer`: a custom layer (`isard_graphic_engine::renderer::custom`: an application's own WGSL, a native host's
/// shader layer), a red triangle over the flat ground, its material interned and its pipelines made by Metal
#[test]
fn custom_layer() {
    let Some(renderer) = Renderer::new() else {
        let _ = writeln!(std::io::stderr(), "skipped: no Metal device");

        return;
    };
    let gpu = renderer.memory();
    let mut layer = CustomLayer::new(gpu, custom_material(), glam::DVec3::new(CENTER.0, CENTER.1, 0.0))
        .expect("a material well described");
    let camera = camera();
    let view = camera.view();

    layer.draws.set_attributes(gpu, &[&CUSTOM_TRIANGLE]);
    gpu.release();
    layer.update(&frame(gpu, (&camera, &view)), &FrameLoading::alone(0.0));
    compare(&renderer, &view, &[(layer.draws.list(), &layer.draws)], "custom-layer");
}

/// `tests/wgpu.rs`'s `custom_layer_inputs`: a custom layer reading a uniform and a texture sampled nearest, Metal's slots
/// for the graphic engine's declarations (`isard_nearest` its own sampler)
#[test]
fn custom_layer_inputs() {
    let Some(renderer) = Renderer::new() else {
        let _ = writeln!(std::io::stderr(), "skipped: no Metal device");

        return;
    };
    let gpu = renderer.memory();
    let mut layer = CustomLayer::new(gpu, custom_inputs_material(), glam::DVec3::new(CENTER.0, CENTER.1, 0.0))
        .expect("a material well described");
    let camera = camera();
    let view = camera.view();

    layer.draws.set_attributes(gpu, &[&CUSTOM_SQUARE, &CUSTOM_SQUARE_UV]);
    layer
        .draws
        .set_uniform(gpu, "tint", &CUSTOM_TINT)
        .expect("its tint declared");
    layer
        .draws
        .set_texture(
            gpu,
            "checker",
            isard_rhi::memory::ArrayFormat::Rgba8,
            (2, 2, 0),
            Some(&CUSTOM_CHECKER),
        )
        .expect("its checker declared");
    gpu.release();
    layer.update(&frame(gpu, (&camera, &view)), &FrameLoading::alone(0.0));
    compare(
        &renderer,
        &view,
        &[(layer.draws.list(), &layer.draws)],
        "custom-layer-inputs",
    );
}

/// The camera's depth copied small through the frame's graph (`isard_graphic_engine::renderer::depth_copy`, `Material::DepthCopy`) and read
/// back through the memory once the camera stops: a depth under the solid triangle of `custom_layer`, nothing beside it
#[test]
fn depth_copy() {
    use isard_graphic_engine::renderer::depth_copy::{DepthCopy, Due, STEP};

    let Some(renderer) = Renderer::new() else {
        let _ = writeln!(std::io::stderr(), "skipped: no Metal device");

        return;
    };
    let gpu = renderer.memory();
    let mut layer = CustomLayer::new(gpu, custom_material(), glam::DVec3::new(CENTER.0, CENTER.1, 0.0))
        .expect("a material well described");
    let camera = camera();
    let view = camera.view();
    let mut targets = Targets::default();
    let mut copy = DepthCopy::new(gpu);

    layer.draws.set_attributes(gpu, &[&CUSTOM_TRIANGLE]);
    targets
        .prepare(gpu, (WIDTH, HEIGHT), (false, true, false))
        .expect("the frame's targets");
    gpu.release();
    layer.update(&frame(gpu, (&camera, &view)), &FrameLoading::alone(0.0));

    let depth = targets.camera_depth().expect("the camera's depth");
    let mut frame_at = |now: f64, moving: bool| {
        copy.prepare(gpu, (depth, (WIDTH, HEIGHT)), (&view, 1.0), (now, moving))
            .expect("the copy's target")
    };

    // A move: a frame asked for, at the same time by every move until it is past, then at a later one (a glide
    // outlasting the first); the first still frame copies the view the camera stopped on
    assert_eq!(frame_at(0.0, true), Due::Later(150.0));
    assert_eq!(frame_at(16.0, true), Due::Later(150.0));
    assert_eq!(frame_at(160.0, true), Due::Later(310.0));
    assert_eq!(frame_at(320.0, false), Due::Copy);

    let scene = Scene {
        view: &view,
        backdrop: None,
        layers: vec![(layer.draws.list(), &layer.draws as &dyn Resources).into()],
        copies: &[],
        shadows: None,
        analyses: SceneAnalyses::default(),
        depth_copy: Some(copy.listed()),
        images: SceneImages::default(),
        clip: isard_graphic_engine::renderer::view::NO_CLIP,
    };

    renderer
        .draw_nodes(&walk(&scene, &targets), &[])
        .unwrap_or_else(|e| panic!("drawn on {}: {e}", renderer.name()));
    drop(scene);
    copy.poll(gpu);

    let middle = (f64::from(WIDTH) / 2.0, f64::from(HEIGHT) / 2.0);

    // The depth (0 to 1) of the triangle's plane, 10 m over the ground, under a point of the screen
    let triangle_depth = |x: f64, y: f64| {
        let at = isard_geodesy::crs::lon_lat(camera.ground_at(&view, x, y, 10.0).expect("the triangle's plane"));
        let clip = view.view_proj * view.geodetic(DVec3::new(at.x, at.y, 10.0)).extend(1.0);

        f64::midpoint(clip.z / clip.w, 1.0)
    };
    // The copy keeps a pixel in `STEP`: a depth of the triangle within as many pixels of the middle, the triangle
    // nearer down the tilted view than up it
    let (near, far) = (
        triangle_depth(middle.0, middle.1 + STEP),
        triangle_depth(middle.0, middle.1 - STEP),
    );
    let (copied, _) = copy.depth_at(middle).expect("a depth under the triangle");

    assert!(near < copied && copied < far, "{near} {copied} {far}");
    assert!(copy.depth_at((2.0, 2.0)).is_none(), "nothing in the corner");
}

/// A probe drawn by Metal (`isard_analysis::visibility::probe`): `surface_at` asks for it, `ProbeQueue::next` gives the
/// view looking down at the point, Metal draws the solid triangle of `custom_layer` (10 m over the ground) into the
/// probe's target off the frame (`frame::depth_node`, `Renderer::draw_off_frame`), its block read back answers: the
/// triangle's top, 10 m
#[test]
fn probe_top() {
    use isard_analysis::visibility::probe::{Look, ProbeQueue, SIDE};

    /// Flat ground at 0
    struct Flat;

    impl isard_map::ground::ReliefAltitude for Flat {
        fn relief_at(&self, _: glam::DVec2) -> Option<f64> {
            Some(0.0)
        }
    }

    let Some(renderer) = Renderer::new() else {
        let _ = writeln!(std::io::stderr(), "skipped: no Metal device");

        return;
    };
    let gpu = renderer.memory();
    let mut layer = CustomLayer::new(gpu, custom_material(), glam::DVec3::new(CENTER.0, CENTER.1, 0.0))
        .expect("a material well described");
    let camera = camera();
    let view = camera.view();
    let target = (
        gpu.target(isard_rhi::memory::TargetFormat::Packed, (SIDE, SIDE))
            .expect("the probe's color"),
        gpu.target(isard_rhi::memory::TargetFormat::Depth, (SIDE, SIDE))
            .expect("the probe's depth"),
    );
    let mut probe = ProbeQueue::default();
    let ground = isard_analysis::visibility::probe::ProbedGround {
        relief: &Flat,
        terrain: false,
        tiles_loading: false,
    };

    layer.draws.set_attributes(gpu, &[&CUSTOM_TRIANGLE]);
    gpu.release();
    layer.update(&frame(gpu, (&camera, &view)), &FrameLoading::alone(0.0));

    // Asked: nothing known yet, a frame wanted
    assert_eq!(probe.surface_at(CENTER, ground, 0.0), (None, true));

    let look = probe
        .next((&view, camera.center), &Flat, 0.0)
        .expect("the probe asked for");
    let node = isard_graphic_engine::renderer::frame::depth_node(
        &look.view,
        (&target.0, &target.1),
        vec![(layer.draws.list(), &layer.draws as &dyn Resources).into()],
        "probe",
    );

    // Asked before it is drawn: copied by the commands drawing it, taken once they are done
    let read = gpu.read(&target.0, Look::block());

    renderer
        .draw_off_frame(&[node])
        .unwrap_or_else(|e| panic!("drawn on {}: {e}", renderer.name()));
    probe.sent(look, view.clone(), read, false);

    // Without waiting: answered once the GPU is done, within a second here
    let answered = (0..100).any(|_| {
        std::thread::sleep(std::time::Duration::from_millis(10));
        probe.poll(gpu, 10.0)
    });

    assert!(answered, "an answer, changed");

    let (top, _) = probe.surface_at(CENTER, ground, 20.0);

    assert!(
        top.is_some_and(|t| (t - 10.0).abs() < 0.5),
        "the triangle's top, 10 m: {top:?}"
    );
}

/// A raster tile of another grid drawn into its pool's slot by Metal (`isard_graphic_engine::renderer::pages::slots::Job::Reproject`,
/// `Material::RasterReprojection`): a mosaic of 2 × 2 pixels laid over the whole slot by a mesh from its first pixel's
/// center to its last's, read back: each corner of the slot its pixel's color, the middle the four blended
#[test]
fn raster_reprojection() {
    use isard_graphic_engine::renderer::graph::Part;
    use isard_graphic_engine::renderer::pages::slots::CELLS;
    use isard_graphic_engine::renderer::pages::slots::{Job, SlotDrawing, SlotJobs};

    /// The slot's side, texels
    const SLOT: u32 = 16;

    let Some(renderer) = Renderer::new() else {
        let _ = writeln!(std::io::stderr(), "skipped: no Metal device");

        return;
    };
    let gpu = renderer.memory();
    // Red, green on the first row; blue, white on the second
    let pixels = [
        255, 0, 0, 255, 0, 255, 0, 255, //
        0, 0, 255, 255, 255, 255, 255, 255,
    ];
    let mosaic = gpu.picture((2, 2), false).expect("the mosaic");

    gpu.copy_image(ImageSource::Rgba(&pixels), &mosaic, 0)
        .expect("the mosaic's pixels");

    let pool = gpu
        .target_layers(TargetFormat::Colors, (SLOT, SLOT), 1, false)
        .expect("the pool");
    // From the first pixel's center (0.5) at the slot's north-west to the last's (1.5) at its south-east
    let side = CELLS + 1;
    let mesh = (0..side * side)
        .flat_map(|i| {
            let along = |n: usize| 0.5 + n as f32 / CELLS as f32;

            [along(i % side), along(i / side)]
        })
        .collect();
    let mut jobs = SlotJobs::default();

    jobs.push(Job::Reproject { slot: 0, mosaic, mesh });
    jobs.prepare(gpu, SLOT);

    let slot_drawing = SlotDrawing {
        jobs: &jobs,
        pool: &pool,
    };
    let view = camera().view();
    let nodes = jobs
        .stages()
        .map(|list| Drawn {
            view: &view,
            off_camera: false,
            clip: isard_graphic_engine::renderer::view::NO_CLIP,
            target: Some(Resources::offscreen(&slot_drawing, list).expect("the slot's target")),
            parts: vec![Part {
                node: "raster slots",
                pass: isard_graphic_engine::renderer::draw::Pass::Offscreen,
                lists: vec![(list, &slot_drawing as &dyn Resources).into()],
                copies: &[],
            }],
        })
        .collect::<Vec<_>>();

    assert_eq!(nodes.len(), 1, "one list, the tile's");

    let read = gpu.read(&pool, (0, 0, SLOT, SLOT));

    renderer
        .draw_off_frame(&nodes)
        .unwrap_or_else(|e| panic!("drawn on {}: {e}", renderer.name()));

    let slot = read_back(gpu, &read);
    let at = |x: u32, y: u32| {
        let i = ((y * SLOT + x) * 4) as usize;

        [slot[i], slot[i + 1], slot[i + 2], slot[i + 3]]
    };
    let near = |a: [u8; 4], b: [u8; 4]| a.iter().zip(b).all(|(a, b)| a.abs_diff(b) <= 24);

    assert!(
        near(at(0, 0), [255, 0, 0, 255]),
        "red at the north-west: {:?}",
        at(0, 0)
    );
    assert!(
        near(at(SLOT - 1, 0), [0, 255, 0, 255]),
        "green at the north-east: {:?}",
        at(SLOT - 1, 0)
    );
    assert!(
        near(at(0, SLOT - 1), [0, 0, 255, 255]),
        "blue at the south-west: {:?}",
        at(0, SLOT - 1)
    );
    assert!(
        near(at(SLOT - 1, SLOT - 1), [255, 255, 255, 255]),
        "white at the south-east: {:?}",
        at(SLOT - 1, SLOT - 1)
    );
    assert!(
        near(at(SLOT / 2, SLOT / 2), [128, 128, 128, 255]),
        "the four blended in the middle: {:?}",
        at(SLOT / 2, SLOT / 2)
    );
}
