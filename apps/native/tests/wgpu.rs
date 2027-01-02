//! The application's map drawn without a window (`WgpuMap`: Vulkan, Metal or DirectX 12 through wgpu): a raster layer
//! fetched through the host's network and decoded by its image decoder, over a relief drawn by a loader of the
//! application, the camera tilted; blocks in the sun (an extrusion layer drawn through its draw list: the sun's depth,
//! the frame, a translucent layer's two steps, picking); a vector style's blocks between its fills (its tiles' draws
//! in the list, the same steps, their windows lit at night); a vector tile layer's tiles through a faked `Tasks`. Each
//! picture compared with `data/pictures/<name>.png` as the
//! visual tests compare theirs (pixelmatch's color distance, the same threshold and share of pixels);
//! `ISARD_NATIVE_UPDATE=1` writes the baseline. Without an adapter (no GPU, no software Vulkan such as lavapipe), the
//! test says so and passes; in CI (`CI` set), where lavapipe is installed for it, it fails.

#[path = "wgpu/loading.rs"]
mod loading;
mod scenes;
#[path = "scenes/wgpu_map.rs"]
mod wgpu_map;

use glam::DVec2;
use isard_graphic_engine::renderer::picking::Hit;
use isard_graphic_engine::scene::polylines::Polylines;
use isard_graphic_engine::scene::shapes::Polygons;
use isard_layers::city::RoofMode;
use isard_layers::city::extrusion::Roofs;
use isard_layers::city::models::Instance;
use isard_layers::city::models::file::ModelFormat;
use isard_layers::imagery::layer::NewPlace;
use isard_layers::lidar::layer::{FilesSource, Inverse, PointCloudCrs, Resolve, own_or_built_in};
use isard_layers::lidar::pick::PointCloudPoint;
use isard_layers::lidar::style::{ClassStyle, Edl, PointCloudStyle, PointColor, SizeMode};
use isard_layers::vector_tiles::geometry as vector_tiles;
use isard_layers::vector_tiles::layer::VectorTileLayer;
use isard_layers::xyz::host::FetchFailure;
use isard_layers::xyz::native::{Image, TileLoader, Tiles, cog_grid, geopackage_grid, set_network};
use isard_map::camera::Pose;
use isard_map::camera::tiles::TileId;
use isard_map::ground::AltitudeReference;
use isard_map::navigation::Movement;
use isard_map::time::feature_time::FeatureTime;
use isard_native::{NativeBackend as _, PickAnswer};
use isard_system::Answer;
use isard_system::native::images::{Images, set_images};
use isard_system::native::local::{Abort, LocalFuture, LocalNetwork, run_tasks};
use isard_system::native::threads::Wake;
use scenes::adapter::no_adapter;
use scenes::comparison::*;
use scenes::*;
use std::io::Write;
use std::path::PathBuf;
use std::rc::Rc;
use wgpu_map::WgpuMap;

/// Frames drawn at most before the map is loaded, and the quiet frames (nothing loading) that say it is
const FRAMES: usize = 600;
const QUIET: usize = 3;
/// The time the GPU has to answer a pick, in seconds: a few milliseconds are enough, except on a loaded machine
const ANSWER_SECONDS: f64 = 10.0;
/// The raster's tiles, by URL
const TILES: &str = "https://tiles.test/{z}/{x}/{y}.png";

/// Tiles served as PNGs: a color of their own each, a checkerboard and a border, so that their levels and seams show
struct Server;

impl LocalNetwork for Server {
    fn get(
        &self,
        url: &str,
        range: Option<std::ops::Range<u64>>,
        _reload: bool,
        _abort: &Abort,
    ) -> LocalFuture<Option<Answer>> {
        // The point clouds, a range at a time as a server answers range requests; `LiDAR HD`'s files all the Lambert-93
        // one
        if url == COPC_URL || url == COPC_LAMBERT93_URL || url.starts_with(LIDAR_HD_FILES) {
            let file = if url == COPC_URL {
                copc_file()
            } else {
                copc_lambert93_file()
            };
            let answer = match range {
                Some(range) => Answer::new(206, copc_range(&file, range)),
                None => Answer::new(200, file),
            };

            return Box::pin(std::future::ready(Some(answer)));
        }

        // A Cloud-Optimized `GeoTIFF`, a range at a time
        if url == COG_URL {
            let file = include_bytes!("../../../tests/fixtures/cog/rgb-lzw.tif").to_vec();
            let answer = match range {
                Some(range) => Answer::new(206, copc_range(&file, range)),
                None => Answer::new(200, file),
            };

            return Box::pin(std::future::ready(Some(answer)));
        }

        // A GeoPackage's elevations, a range at a time
        if url == ELEVATIONS_URL {
            let file = include_bytes!("../../../tests/fixtures/archives/elevations-float.gpkg").to_vec();
            let answer = match range {
                Some(range) => Answer::new(206, copc_range(&file, range)),
                None => Answer::new(200, file),
            };

            return Box::pin(std::future::ready(Some(answer)));
        }

        // A relief's tiles, the same everywhere
        if url.starts_with(HEIGHTS.trim_end_matches("{z}/{x}/{y}.png")) {
            let answer = Answer::new(200, encode_png(&height_pixels(), (256, 256)));

            return Box::pin(std::future::ready(Some(answer)));
        }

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
            _ if url == MODEL_URL || url == TILESET_MODEL => (200, model_glb()),
            _ if let Some(file) = tiles3d_file(url) => (200, file),
            _ if url == FILES_VPC => (200, files_vpc().into_bytes()),
            _ if let Some(path) = url.strip_prefix(EPT_URL.trim_end_matches("ept.json")) => {
                served(ept_files(), path, range)
            }
            _ if let Some(path) = url.strip_prefix(POTREE_URL.trim_end_matches("metadata.json")) => {
                served(potree_files(), path, range)
            }
            _ if let Some(path) = url.strip_prefix(POTREE1_URL.trim_end_matches("cloud.js")) => {
                served(potree1_files(), path, range)
            }
            _ if url == LIDAR_HD_PARIS => (
                200,
                include_bytes!("../../../crates/domain/layers/data/lidar/lidar_hd_12_2074_1409.pbf").to_vec(),
            ),
            _ => (404, Vec::new()),
        };

        Box::pin(std::future::ready(Some(Answer::new(answer.0, answer.1))))
    }
}

/// The answer for `path` among a cloud's `files`, a range of it when asked (206): 404 for another
fn served(files: Vec<(&str, Vec<u8>)>, path: &str, range: Option<std::ops::Range<u64>>) -> (u16, Vec<u8>) {
    files
        .into_iter()
        .find(|(name, _)| *name == path)
        .map_or((404, Vec::new()), |(_, bytes)| match range {
            Some(range) => (206, copc_range(&bytes, range)),
            None => (200, bytes),
        })
}

/// A relief drawn by the application: a hill round the center
struct Hill;

impl Tiles for Hill {
    fn image(&self, _tile: TileId, _size: u32, _abort: &Abort) -> LocalFuture<Result<Image, FetchFailure>> {
        Box::pin(std::future::ready(Err(FetchFailure::Missing)))
    }

    fn heights(&self, tile: TileId, _abort: &Abort) -> LocalFuture<Result<Vec<f32>, FetchFailure>> {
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

/// The share of pixels of `drawn` too far from `baseline`'s (pixelmatch without its antialiasing pass: stricter)
fn differing(drawn: &[u8], baseline: &[u8]) -> f64 {
    let count = drawn
        .as_chunks::<4>()
        .0
        .iter()
        .zip(baseline.as_chunks::<4>().0)
        .filter(|(a, b)| differ(**a, **b))
        .count();

    count as f64 / f64::from(WIDTH * HEIGHT)
}

/// Puts the camera at once at a center (degrees), zoom, pitch and bearing, as the page's `setCamera`
fn set_camera(engine: &mut WgpuMap, lon: f64, lat: f64, zoom: f64, pitch: f64, bearing: f64) {
    let pose = Pose {
        lon,
        lat,
        zoom,
        pitch,
        bearing,
    };

    engine.move_to(pose, Movement::Jump);
}

/// The tests' network, and the host's image decoding threads: a test's loop polls its tasks (`draw_loaded`), nothing
/// to wake
fn serve(network: Rc<dyn LocalNetwork>) {
    set_network(Some(network));
    set_images(Images::new(1, &(std::sync::Arc::new(|| {}) as Wake)).expect("a decoding thread"));
}

/// Draws frames until nothing loads any more (the map's tasks run between them)
fn draw_loaded(engine: &mut WgpuMap) {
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

/// `draw_loaded`, bounded by the clock rather than the frames (`seconds` at most): a layer waiting on a server's time
/// (a `Retry-After`) draws hundreds of frames a second meanwhile
fn draw_loaded_within(engine: &mut WgpuMap, seconds: f64) {
    let start = std::time::Instant::now();
    let mut quiet = 0;

    while start.elapsed().as_secs_f64() < seconds {
        run_tasks();
        quiet = if engine.render() { 0 } else { quiet + 1 };
        if quiet == QUIET {
            return;
        }
    }

    panic!("still loading after {seconds} s");
}

/// The answer to pick `id`, waited for by the clock (`ANSWER_SECONDS` at most) and not for a number of frames. A
/// millisecond passes between two frames, as a screen paces them: without it the loop gives the GPU frames faster than
/// it draws them, a thousand queued before the first answer
fn pick_answer(engine: &mut WgpuMap, id: u32) -> PickAnswer {
    let start = std::time::Instant::now();

    while start.elapsed().as_secs_f64() < ANSWER_SECONDS {
        engine.render();
        if let Some(answer) = engine.take_pick(id) {
            return answer;
        }
        std::thread::sleep(std::time::Duration::from_millis(1));
    }

    panic!("the pick not answered after {ANSWER_SECONDS} s");
}

/// Where picture `name` is kept
fn picture_path(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(format!("data/pictures/{name}.png"))
}

/// Picture `name` as it is kept, RGBA
fn baseline(name: &str) -> Vec<u8> {
    let path = picture_path(name);
    let (width, height, pixels) = std::fs::read(&path)
        .ok()
        .and_then(|bytes| decode(&bytes))
        .unwrap_or_else(|| panic!("no baseline at {} (ISARD_NATIVE_UPDATE=1)", path.display()));

    assert_eq!((width, height), (WIDTH, HEIGHT), "{name}: the baseline's size");

    pixels
}

/// Compares a frame with its baseline (`data/pictures/<name>.png`), or writes it with `ISARD_NATIVE_UPDATE=1`
fn compare(name: &str, frame: &Image) {
    let drawn = encode_png(frame.pixels(), (WIDTH, HEIGHT));

    if std::env::var_os("ISARD_NATIVE_UPDATE").is_some() {
        std::fs::write(picture_path(name), drawn).expect("the baseline written");

        return;
    }

    let ratio = differing(frame.pixels(), &baseline(name));

    if ratio > MAX_DIFF {
        let out = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!("native-{name}.png"));

        std::fs::write(&out, drawn).expect("the frame written");
        panic!(
            "{name}: {:.3} % of the pixels differ, drawn: {}",
            ratio * 100.0,
            out.display()
        );
    }
    if let Some(other) = near_picture(name) {
        assert!(
            ratio < differing(frame.pixels(), &baseline(other)),
            "{name}: the frame is nearer to {other}"
        );
    }
}

/// The relief of the hill (`Hill`), read by the application's loader as a page's COG is
fn set_hill(engine: &mut WgpuMap) {
    engine
        .set_terrain(r#"{"url":"hill","loader":0}"#, vec![TileLoader(Rc::new(Hill))])
        .expect("the hill's relief");
}

#[test]
fn raster_over_relief() {
    let mut engine = match WgpuMap::headless(Rc::new(|| {})) {
        Ok(engine) => engine,
        Err(error) => {
            no_adapter(&error);

            return;
        }
    };

    serve(Rc::new(Server));
    set_hill(&mut engine);
    engine.add_raster(TILES.to_owned(), Some(0), Some(19), 1.0, 1.0, None, None, None, None);
    set_camera(&mut engine, CENTER.0, CENTER.1, 10.0, 70.0, 30.0);
    draw_loaded(&mut engine);

    let frame = engine.read_frame().expect("a headless frame read back");

    compare("raster-over-relief", &frame);
}

/// A Cloud-Optimized `GeoTIFF` in Lambert-93 (`tests/fixtures/cog/rgb-lzw.tif`, 3 km by 2 km north of Paris), read by
/// ranges of its file as the web does: its grid from its head with its first tile, its LZW tiles decoded, reprojected
/// by the GPU over the Web Mercator tiles
const COG_URL: &str = "https://cog.test/rgb-lzw.tif";

#[test]
fn raster_of_a_cog() {
    let mut engine = match WgpuMap::headless(Rc::new(|| {})) {
        Ok(engine) => engine,
        Err(error) => {
            no_adapter(&error);

            return;
        }
    };

    serve(Rc::new(Server));
    engine.add_raster(TILES.to_owned(), Some(0), Some(19), 1.0, 1.0, None, None, None, None);
    engine.add_raster(
        COG_URL.to_owned(),
        None,
        None,
        1.0,
        1.0,
        None,
        None,
        None,
        Some(cog_grid(None, None)),
    );
    set_camera(&mut engine, 2.3375, 48.8765, 13.0, 0.0, 0.0);
    draw_loaded(&mut engine);

    let frame = engine.read_frame().expect("a headless frame read back");

    compare("raster-of-a-cog", &frame);
}

/// A `GeoPackage`'s elevations in longitudes and latitudes (`scripts/test/geopackage-elevations-fixture.py`): a slope
/// from its north-west corner (6° E, 45.5° N), 13.7 m higher a column and 2.3 m a row, cells of a thousandth of a degree
const ELEVATIONS_URL: &str = "https://gpkg.test/elevations-float.gpkg";

#[test]
fn a_relief_of_a_geopackage_has_its_altitudes_where_the_file_places_them() {
    let mut engine = match WgpuMap::headless(Rc::new(|| {})) {
        Ok(engine) => engine,
        Err(error) => {
            no_adapter(&error);

            return;
        }
    };

    serve(Rc::new(Server));
    engine
        .set_terrain_of_files(
            &format!(r#"{{"url":"{ELEVATIONS_URL}","fileGrid":0}}"#),
            vec![geopackage_grid(None)],
        )
        .expect("the file's relief");
    set_camera(&mut engine, 6.08, 45.44, 12.0, 0.0, 0.0);
    draw_loaded(&mut engine);

    for (lon, lat) in [(6.08, 45.44), (6.07, 45.45), (6.09, 45.43)] {
        // The columns and rows of cells whose centers are before the position
        let (column, row) = ((lon - 6.0) / 0.001 - 0.5, (45.5 - lat) / 0.001 - 0.5);
        let expected = -20.0 + 13.7 * column + 2.3 * row;
        let altitude = engine.elevation_at(lon, lat).expect("an altitude there");

        // Half a cell's slope: the tile kept on the CPU is coarser than the file
        assert!(
            (altitude - expected).abs() < 7.0,
            "{lon}, {lat}: {altitude}, not {expected}"
        );
    }
}

/// The ground alone: a raster layer over Web Mercator's plane, seen from above and turned, its tiles covering the
/// frame (no backdrop seen, no relief): the picture Metal draws from the scene's ground too
#[test]
fn raster_alone() {
    let mut engine = match WgpuMap::headless(Rc::new(|| {})) {
        Ok(engine) => engine,
        Err(error) => {
            no_adapter(&error);

            return;
        }
    };

    serve(Rc::new(Server));
    engine.add_raster(TILES.to_owned(), Some(0), Some(19), 1.0, 1.0, None, None, None, None);
    set_camera(&mut engine, CENTER.0, CENTER.1, RASTER_ALONE_ZOOM, 0.0, 30.0);
    draw_loaded(&mut engine);

    let frame = engine.read_frame().expect("a headless frame read back");

    compare("raster-alone", &frame);
}

/// Four raster layers over the hill's relief, tilted: each its deepest level (enlarged past it), opacity and
/// saturation, composed over each other into the ground's pages. The tiles' one-texel borders stay continuous lines
/// where the ground is seen from afar, softened by the pages' mipmaps, not broken into dashes
#[test]
fn raster_layers_over_relief() {
    raster_layers(
        &[(19, 1.0, 1.0), (8, 0.6, 0.0), (12, 0.5, 1.0), (5, 0.4, 0.5)],
        (10.0, 70.0),
        "raster-layers-over-relief",
    );
}

/// The same four layers seen at a grazing angle, the horizon far: the distant pages read from their mipmaps (made
/// after each composition), not from their first level, so the checkerboards fade to their mean color instead of
/// shimmering (aliasing) as each layer's pool did, sampled at its only level
#[test]
fn raster_layers_to_the_horizon() {
    raster_layers(
        &[(19, 1.0, 1.0), (8, 0.6, 0.0), (12, 0.5, 1.0), (5, 0.4, 0.5)],
        (12.0, 85.0),
        "raster-layers-to-the-horizon",
    );
}

/// The same view once a layer's opacity changed: the pages composed again, their mipmaps made again with them (the
/// distant pages show the new opacity, as drawn at it from the start)
#[test]
fn raster_layers_composed_again_to_the_horizon() {
    let mut engine = match WgpuMap::headless(Rc::new(|| {})) {
        Ok(engine) => engine,
        Err(error) => {
            no_adapter(&error);

            return;
        }
    };

    serve(Rc::new(Server));
    set_hill(&mut engine);

    let ids: Vec<u32> = [(19, 1.0, 1.0), (8, 0.6, 0.0), (12, 1.0, 0.0), (5, 0.4, 0.5)]
        .iter()
        .map(|&(max_z, opacity, saturation)| {
            engine.add_raster(
                TILES.to_owned(),
                Some(0),
                Some(max_z),
                opacity,
                saturation,
                None,
                None,
                None,
                None,
            )
        })
        .collect();

    engine.set_max_pitch(85.0);
    set_camera(&mut engine, CENTER.0, CENTER.1, 12.0, 85.0, 30.0);
    draw_loaded(&mut engine);
    engine.set_raster_style(ids[2], 0.5, 1.0);
    draw_loaded(&mut engine);

    let frame = engine.read_frame().expect("a headless frame read back");

    compare("raster-layers-to-the-horizon", &frame);
}

/// Five raster layers over the hill's relief: one draw of the ground, its pages composed of the five. A second draw for
/// some of them, over tiles of other levels, would have other vertices on the relief and fight the first in depth
/// (streaks over the hill and the plain)
#[test]
fn five_raster_layers_over_relief() {
    raster_layers(
        &[
            (19, 1.0, 1.0),
            (8, 0.6, 0.0),
            (12, 0.5, 1.0),
            (5, 0.4, 0.5),
            (10, 0.3, 1.0),
        ],
        (10.0, 70.0),
        "five-raster-layers-over-relief",
    );
}

/// A grey layer over a layer in colors on the hill's relief, cut by the layer under it (`setRasterDataMask`): kept
/// where the other's colors, read as Terrarium altitudes, are at sea level or above (its red at 128 or more), its
/// own tiles coarser than the other's. The picture Metal draws too
#[test]
fn masked_raster_layer_over_relief() {
    let mut engine = match WgpuMap::headless(Rc::new(|| {})) {
        Ok(engine) => engine,
        Err(error) => {
            no_adapter(&error);

            return;
        }
    };

    serve(Rc::new(Server));
    set_hill(&mut engine);

    let [colors, grey] = [(19, 1.0), (8, 0.0)].map(|(max_z, saturation)| {
        engine.add_raster(
            TILES.to_owned(),
            Some(0),
            Some(max_z),
            1.0,
            saturation,
            None,
            None,
            None,
            None,
        )
    });

    engine.set_raster_data_mask(grey, Some(colors), false, Some(vec![0.0, 30000.0]), false);
    engine.set_max_pitch(70.0);
    set_camera(&mut engine, CENTER.0, CENTER.1, 10.0, 70.0, 30.0);
    draw_loaded(&mut engine);

    let frame = engine.read_frame().expect("a headless frame read back");

    compare("masked-raster-layer-over-relief", &frame);
}

/// `layers` (deepest level, opacity, saturation) over the hill's relief, seen at `zoom` and `pitch`, compared with
/// picture `name`
fn raster_layers(layers: &[(u8, f32, f32)], (zoom, pitch): (f64, f64), name: &str) {
    let mut engine = match WgpuMap::headless(Rc::new(|| {})) {
        Ok(engine) => engine,
        Err(error) => {
            no_adapter(&error);

            return;
        }
    };

    serve(Rc::new(Server));
    set_hill(&mut engine);
    for &(max_z, opacity, saturation) in layers {
        engine.add_raster(
            TILES.to_owned(),
            Some(0),
            Some(max_z),
            opacity,
            saturation,
            None,
            None,
            None,
            None,
        );
    }
    engine.set_max_pitch(pitch);
    set_camera(&mut engine, CENTER.0, CENTER.1, zoom, pitch, 30.0);
    draw_loaded(&mut engine);

    let frame = engine.read_frame().expect("a headless frame read back");

    compare(name, &frame);
}

/// The backdrop alone: the globe seen from afar, no layer, space behind it (its sky, stars, the halo round its
/// silhouette) and its plain sphere: the picture Metal draws from the scene's backdrop too
#[test]
fn globe_alone() {
    let mut engine = match WgpuMap::headless(Rc::new(|| {})) {
        Ok(engine) => engine,
        Err(error) => {
            no_adapter(&error);

            return;
        }
    };

    engine.set_projection(true, None);
    set_camera(&mut engine, CENTER.0, CENTER.1, GLOBE_ALONE_ZOOM, 0.0, 0.0);
    draw_loaded(&mut engine);

    let frame = engine.read_frame().expect("a headless frame read back");

    compare("globe-alone", &frame);
}

/// Fill layers (a GeoJSON's polygons: `Material::Fills`) on flat ground: a square with a hole and a triangle over it,
/// translucent, tilted: the picture Metal draws the same layer to (its test `feature_fills`)
#[test]
fn feature_fills() {
    let mut engine = match WgpuMap::headless(Rc::new(|| {})) {
        Ok(engine) => engine,
        Err(error) => {
            no_adapter(&error);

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
    set_camera(&mut engine, CENTER.0, CENTER.1, 15.6, 55.0, 20.0);
    draw_loaded(&mut engine);

    let frame = engine.read_frame().expect("a headless frame read back");

    compare("feature-fills", &frame);
}

/// A fill layer over the hill's relief (`raster_over_relief`'s), of one color, drawn into the ground's pages composed
/// under it (`renderer::ground_pages`): the picture Metal draws the same layer to (its test `fills_over_relief`).
/// Recorded first as a shadow volume exact to the screen's pixel: against that picture 0.99 % of the pixels differ, all
/// along its edges, now as sharp as a page's texel laid on the ground (512 a ground tile)
#[test]
fn fills_over_relief() {
    let mut engine = match WgpuMap::headless(Rc::new(|| {})) {
        Ok(engine) => engine,
        Err(error) => {
            no_adapter(&error);

            return;
        }
    };

    serve(Rc::new(Server));
    set_hill(&mut engine);
    engine.add_raster(TILES.to_owned(), Some(0), Some(19), 1.0, 1.0, None, None, None, None);

    let center = mercator_center();
    let unit = squares(center, &[]).unit * 1000.0;
    let (points, ring_start, polygon_start) = fill_geometry(center, unit, &[&RELIEF_POLYGON]);
    let fills = engine
        .add_fills(&points, &ring_start, &polygon_start, &[0], 1)
        .expect("a fill layer");

    engine.set_feature_style(fills, &fill_style([0.95, 0.6, 0.1, 0.6]), None);
    set_camera(&mut engine, CENTER.0, CENTER.1, 10.0, 70.0, 30.0);
    draw_loaded(&mut engine);

    let frame = engine.read_frame().expect("a headless frame read back");

    compare("fills-over-relief", &frame);
}

/// A raster layer cut by its mask (`setRasterMask`): a square round the center with a square hole, the layer kept
/// within, each tile it crosses cut in its pool's slot as it arrives (`Material::RasterMask`: its rings counted, its
/// box joining them, the texels left out cleared), the tiles it leaves out cleared whole
#[test]
fn raster_mask() {
    let mut engine = match WgpuMap::headless(Rc::new(|| {})) {
        Ok(engine) => engine,
        Err(error) => {
            no_adapter(&error);

            return;
        }
    };

    serve(Rc::new(Server));

    let raster = engine.add_raster(TILES.to_owned(), Some(0), Some(19), 1.0, 1.0, None, None, None, None);
    let ring = |half: f64| {
        let (x, y) = CENTER;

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
    };
    let coordinates: Vec<f64> = ring(0.03).into_iter().chain(ring(0.01)).collect();

    engine.set_raster_mask(raster, &coordinates, &[5, 5], &[2], false);
    set_camera(&mut engine, CENTER.0, CENTER.1, 12.0, 30.0, 20.0);
    draw_loaded(&mut engine);

    let frame = engine.read_frame().expect("a headless frame read back");

    compare("raster-mask", &frame);
}

/// A relief's tiles in Terrarium, by URL: a slope rising eastwards across each tile
const HEIGHTS: &str = "https://heights.test/{z}/{x}/{y}.png";

/// The pixels of a tile of `HEIGHTS`: from 96 m under the sea at its west edge to 159 m at its east one, a metre a
/// pixel (Terrarium: red × 256 + green + blue / 256 - 32768)
fn height_pixels() -> Vec<u8> {
    (0..256u32 * 256)
        .flat_map(|i| {
            let coded = 32768 - 96 + i % 256;

            [(coded >> 8) as u8, coded as u8, 0, 255]
        })
        .collect()
}

/// A raster layer cut by a mask of data (`setRasterDataMask`): shown where another raster layer's altitudes are at sea
/// level or above, the eastern five eighths of each tile, cut as it is drawn into the ground's pages
/// (`renderer::ground_pages`'s `PageMask`), the other layer's own colors showing in the west. Then cut outside the other
/// layer's alpha, opaque everywhere: nothing of it left, the frame the other layer's alone
#[test]
fn raster_data_mask() {
    let mut engine = match WgpuMap::headless(Rc::new(|| {})) {
        Ok(engine) => engine,
        Err(error) => {
            no_adapter(&error);

            return;
        }
    };

    serve(Rc::new(Server));

    let add = |engine: &mut WgpuMap, url: &str| {
        engine.add_raster(url.to_owned(), Some(0), Some(19), 1.0, 1.0, None, None, None, None)
    };
    let relief = add(&mut engine, HEIGHTS);

    set_camera(&mut engine, CENTER.0, CENTER.1, 12.0, 30.0, 20.0);
    draw_loaded(&mut engine);

    let relief_alone = engine.read_frame().expect("a headless frame read back");
    let raster = add(&mut engine, TILES);

    engine.set_raster_data_mask(raster, Some(relief), false, Some(vec![0.0, 9000.0]), false);
    draw_loaded(&mut engine);
    compare(
        "raster-data-mask",
        &engine.read_frame().expect("a headless frame read back"),
    );

    engine.set_raster_data_mask(raster, Some(relief), true, None, false);
    draw_loaded(&mut engine);

    let cut_whole = engine.read_frame().expect("a headless frame read back");

    assert!(
        cut_whole.pixels() == relief_alone.pixels(),
        "a layer outside an opaque mask shows nothing"
    );
}

/// A probe of the surface (`surface_at`): the top of the tower measured from above, drawn off the frame and read back
/// through the GPU's memory (`Gpu::read`), as the page's measures and the camera's floor are
#[test]
fn surface_probed() {
    let mut engine = match WgpuMap::headless(Rc::new(|| {})) {
        Ok(engine) => engine,
        Err(error) => {
            no_adapter(&error);

            return;
        }
    };

    add_blocks(&mut engine, mercator_center(), &TOWER, 40.0);
    set_camera(&mut engine, CENTER.0, CENTER.1, 15.6, 55.0, 20.0);
    draw_loaded(&mut engine);

    // The tower's middle, 190 metres east of the center
    let lon = CENTER.0 + 190.0 / (111_320.0 * CENTER.1.to_radians().cos());
    let mut top = None;

    for _ in 0..120 {
        run_tasks();
        engine.render();
        top = engine.surface_at(lon, CENTER.1);
        if top.is_some() {
            break;
        }
    }

    let top = top.expect("the tower's top measured");

    assert!((top - 150.0).abs() < 2.0, "the tower's top at {top} m, not 150");
}

/// `fills_over_relief`'s layer of two features of their own colors, the second over the first: the last polygon drawn
/// on top in the ground's pages, as on flat ground, whatever the relief's height. Against the picture recorded with the
/// shadow volume 1.04 % of the pixels differ, all along the edges
#[test]
fn fills_varied_over_relief() {
    let mut engine = match WgpuMap::headless(Rc::new(|| {})) {
        Ok(engine) => engine,
        Err(error) => {
            no_adapter(&error);

            return;
        }
    };

    serve(Rc::new(Server));
    set_hill(&mut engine);
    engine.add_raster(TILES.to_owned(), Some(0), Some(19), 1.0, 1.0, None, None, None, None);

    let center = mercator_center();
    let unit = squares(center, &[]).unit * 1000.0;
    let over: [&[(f64, f64)]; 1] = [&[(-2.0, -16.0), (18.0, -16.0), (18.0, 4.0), (-2.0, 4.0)]];
    let (points, ring_start, polygon_start) = fill_geometry(center, unit, &[&RELIEF_POLYGON, &over]);
    let fills = engine
        .add_fills(&points, &ring_start, &polygon_start, &[0, 1], 2)
        .expect("a fill layer");
    let style: Vec<f32> = [fill_style([0.95, 0.6, 0.1, 0.8]), fill_style([0.1, 0.4, 0.9, 0.8])].concat();

    engine.set_feature_style(fills, &style, None);
    set_camera(&mut engine, CENTER.0, CENTER.1, 10.0, 70.0, 30.0);
    draw_loaded(&mut engine);

    let frame = engine.read_frame().expect("a headless frame read back");

    compare("fills-varied-over-relief", &frame);
}

/// Mercator points (x, y pairs) as the volumes take them: longitudes and latitudes
fn lon_lat(mercator: &[f64]) -> Vec<f64> {
    mercator
        .as_chunks::<2>()
        .0
        .iter()
        .flat_map(|&[x, y]| {
            let lat = (std::f64::consts::PI * (1.0 - 2.0 * y)).sinh().atan().to_degrees();

            [x * 360.0 - 180.0, lat]
        })
        .collect()
}

/// A volume layer (airspace: `Material::Volumes`): a square with a hole from the ground to 60 metres and a triangle
/// from 40 to 120 metres over it, translucent, outlined, tilted: the picture Metal draws the same layer to (its
/// test `feature_volumes`)
#[test]
fn feature_volumes() {
    let mut engine = match WgpuMap::headless(Rc::new(|| {})) {
        Ok(engine) => engine,
        Err(error) => {
            no_adapter(&error);

            return;
        }
    };
    let center = mercator_center();
    let unit = squares(center, &[]).unit;
    let (points, ring_start, polygon_start) = fill_geometry(center, unit, &FILL_POLYGONS);
    let volumes = engine
        .add_volumes(
            &lon_lat(&points),
            &ring_start,
            &polygon_start,
            &[0, 1],
            &[],
            &[],
            &[],
            &[0],
            &[],
            &[],
            &[],
            2,
        )
        .expect("a volume layer");
    let style: Vec<f32> = FILL_COLORS.iter().flat_map(|&color| volume_style(color)).collect();

    engine.set_feature_style(volumes, &style, None);
    engine.set_volume_heights(volumes, &VOLUME_HEIGHTS);
    set_camera(&mut engine, CENTER.0, CENTER.1, 15.6, 55.0, 20.0);
    draw_loaded(&mut engine);

    let frame = engine.read_frame().expect("a headless frame read back");

    compare("feature-volumes", &frame);
}

/// A network (`Material::Network`) on flat ground: a grid of streets colored by a front from a corner, one node
/// unreached, no halo, tilted: the picture Metal draws the same layer to (its test `network`)
#[test]
fn network() {
    let mut engine = match WgpuMap::headless(Rc::new(|| {})) {
        Ok(engine) => engine,
        Err(error) => {
            no_adapter(&error);

            return;
        }
    };
    let center = mercator_center();
    let unit = squares(center, &[]).unit;
    let (mercator, edges, values) = network_grid(center, unit, (6, 80.0));
    let network = engine.add_network_at(&mercator, &edges, None).expect("a network");

    engine.style_network(network, &network_style(6.0, (0.0, 0.0), 600.0));

    engine.set_network_values(network, Some(&values));
    set_camera(&mut engine, CENTER.0, CENTER.1, 15.6, 55.0, 20.0);
    draw_loaded(&mut engine);

    let frame = engine.read_frame().expect("a headless frame read back");

    compare("network", &frame);
}

/// `network`'s streets with a halo on flat ground: drawn as a heat map (its lines added off the frame, blurred across
/// then down, laid under the lines), where half floats can be drawn into
#[test]
fn network_heat() {
    let mut engine = match WgpuMap::headless(Rc::new(|| {})) {
        Ok(engine) => engine,
        Err(error) => {
            no_adapter(&error);

            return;
        }
    };
    let center = mercator_center();
    let unit = squares(center, &[]).unit;
    let (mercator, edges, values) = network_grid(center, unit, (6, 80.0));
    let network = engine.add_network_at(&mercator, &edges, None).expect("a network");

    engine.style_network(network, &network_style(6.0, (28.0, 0.6), 600.0));

    engine.set_network_values(network, Some(&values));
    set_camera(&mut engine, CENTER.0, CENTER.1, 15.6, 55.0, 20.0);
    draw_loaded(&mut engine);

    let frame = engine.read_frame().expect("a headless frame read back");

    compare("network-heat", &frame);
}

/// A network over the hill's relief (`raster_over_relief`'s), with its halo drawn directly before its lines (no heat
/// map in relief), its pieces bent along the ground: the picture Metal draws the same layer to (its test
/// `network_over_relief`)
#[test]
fn network_over_relief() {
    let mut engine = match WgpuMap::headless(Rc::new(|| {})) {
        Ok(engine) => engine,
        Err(error) => {
            no_adapter(&error);

            return;
        }
    };

    serve(Rc::new(Server));
    set_hill(&mut engine);
    engine.add_raster(TILES.to_owned(), Some(0), Some(19), 1.0, 1.0, None, None, None, None);

    let center = mercator_center();
    let unit = squares(center, &[]).unit;
    let (mercator, edges, values) = network_grid(center, unit, (7, 3000.0));
    let network = engine.add_network_at(&mercator, &edges, None).expect("a network");

    engine.style_network(network, &network_style(4.0, (18.0, 0.4), 720.0));

    engine.set_network_values(network, Some(&values));
    set_camera(&mut engine, CENTER.0, CENTER.1, 10.0, 70.0, 30.0);
    draw_loaded(&mut engine);

    let frame = engine.read_frame().expect("a headless frame read back");

    compare("network-over-relief", &frame);
}

/// A line layer (a GeoJSON's lines: `Material::Lines`) over the hill's relief and a raster: three opaque lines 4 pixels
/// wide and a translucent one 10 pixels wide crossing them, over the hill, on the ground: drawn into the ground's pages
/// composed under them (`renderer::ground_pages`), the picture Metal draws the same layer to (its test
/// `feature_lines_over_relief`). Recorded first with the pieces bent along the relief in the frame: against that picture
/// 1.76 % of the pixels differ, all along the lines, now as wide on the ground all along (narrower far from the eye, as
/// a vector style's lines) where they were as wide on screen at any distance
#[test]
fn feature_lines_over_relief() {
    let mut engine = match WgpuMap::headless(Rc::new(|| {})) {
        Ok(engine) => engine,
        Err(error) => {
            no_adapter(&error);

            return;
        }
    };

    serve(Rc::new(Server));
    set_hill(&mut engine);
    engine.add_raster(TILES.to_owned(), Some(0), Some(19), 1.0, 1.0, None, None, None, None);

    let center = mercator_center();
    let unit = squares(center, &[]).unit;
    let lines: [&[(f64, f64)]; 4] = [
        &[(-9000.0, -6000.0), (9000.0, -6000.0)],
        &[(-9000.0, 0.0), (0.0, 3000.0), (9000.0, 0.0)],
        &[(-9000.0, 6000.0), (9000.0, 6000.0)],
        &[(-6000.0, -9000.0), (6000.0, 9000.0)],
    ];
    let (points, start, feature) = line_geometry(center, unit, &lines);
    let layer = engine
        .add_lines(&points, &start, &feature, lines.len(), None, AltitudeReference::Ground)
        .expect("a line layer");
    let style: Vec<f32> = [
        line_style([0.1, 0.1, 0.5, 1.0], 4.0),
        line_style([0.8, 0.1, 0.1, 1.0], 4.0),
        line_style([0.1, 0.5, 0.1, 1.0], 4.0),
        line_style([0.95, 0.6, 0.1, 0.5], 10.0),
    ]
    .concat();

    engine.set_feature_style(layer, &style, None);
    set_camera(&mut engine, CENTER.0, CENTER.1, 10.0, 70.0, 30.0);

    draw_loaded(&mut engine);

    let frame = engine.read_frame().expect("a headless frame read back");

    compare("feature-lines-over-relief", &frame);
}

/// A flow (wind particles: `Material::Flow`) on flat ground: its particles born in the view and moved for a second,
/// their trails fading with their age, colored by their speed, tilted: the picture Metal draws the same layer
/// to (its test `flow`, its particles moved the same: their births are drawn from a fixed seed)
#[test]
fn flow() {
    let mut engine = match WgpuMap::headless(Rc::new(|| {})) {
        Ok(engine) => engine,
        Err(error) => {
            no_adapter(&error);

            return;
        }
    };

    set_camera(&mut engine, CENTER.0, CENTER.1, 15.6, 55.0, 20.0);

    let flow = engine.add_flow(4096, 16).expect("a flow");
    let (u, v, bounds) = flow_field();
    let layer = engine.flow_mut(flow).expect("the flow layer");
    let field = isard_layers::fields::wind::FlowField {
        width: 4,
        height: 4,
        u,
        v,
        bounds: [bounds[0], bounds[1], bounds[2], bounds[3]],
    };

    layer.set_fields(vec![isard_layers::fields::wind::TimedField { time: 0.0, field }]);
    layer
        .trails
        .flow
        .set_style(&FLOW_SPEEDS, &FLOW_COLORS, [2.0, 1.0, 0.0], 80.0, 40.0);
    for _ in 0..FLOW_STEPS {
        engine.step_flow(flow, 1.0 / 30.0);
    }
    draw_loaded(&mut engine);

    let frame = engine.read_frame().expect("a headless frame read back");

    compare("flow", &frame);
}

/// A symbol layer (labels: `Material::Symbols`) on flat ground: four words of distance field glyphs with their halos,
/// placed against each other and faded in, tilted: the picture Metal draws the same layer to (its test
/// `symbols`)
#[test]
fn symbols() {
    let mut engine = match WgpuMap::headless(Rc::new(|| {})) {
        Ok(engine) => engine,
        Err(error) => {
            no_adapter(&error);

            return;
        }
    };
    let center = mercator_center();
    let unit = squares(center, &[]).unit;
    let (anchors, boxes, styles, quads) = symbol_labels(center, unit);
    let (glyphs, bitmaps) = glyph_bitmaps();
    let places = engine.add_glyphs(&["Test".into()], &glyphs, &bitmaps);
    let quads = quads_at(&quads, &places);

    let symbols = engine.add_symbols().expect("a symbol layer");

    engine
        .set_symbols(symbols, &anchors, &boxes, &styles, &quads, &[])
        .expect("labels");
    engine.set_symbol_layer(symbols, &SYMBOL_STOPS, &SYMBOL_STOPS, 0.0, 24.0, true, false);
    set_camera(&mut engine, CENTER.0, CENTER.1, 15.6, 55.0, 20.0);
    draw_loaded(&mut engine);

    // Their fade in, on the clock: drawn until it is over
    let start = std::time::Instant::now();

    while start.elapsed() < std::time::Duration::from_millis(500) {
        engine.render();
    }

    let frame = engine.read_frame().expect("a headless frame read back");

    compare("symbols", &frame);
    assert_words_drawn(frame.pixels(), &baseline("symbols"));
}

/// The picking pass (`Pass::Pick`): `circles`' discs, `feature_lines`' lines on the ground and in space and
/// `feature_volumes`' volumes, tilted, picked at a grid of points, each answer the feature under it and its layer's
/// place among them: the answers Metal gives from the same layers (its test `picking`), kept in
/// `data/pictures/picking.txt`
#[test]
fn picking() {
    let mut engine = match WgpuMap::headless(Rc::new(|| {})) {
        Ok(engine) => engine,
        Err(error) => {
            no_adapter(&error);

            return;
        }
    };
    let ids = add_picked_layers(&mut engine);

    set_camera(&mut engine, CENTER.0, CENTER.1, 15.6, 55.0, 20.0);
    draw_loaded(&mut engine);

    check_picks("picking", &pick_all(&mut engine, &ids, 0.0));
}

/// `circles`' discs over the hill's relief (`raster_over_relief`'s), spread over kilometres, tilted: the hills hiding
/// some (the relief's depth drawn first in the picking pass), picked at `picking`'s points: the answers Metal
/// gives from the same layers (its test `picking_over_relief`), kept in `data/pictures/picking-over-relief.txt`
#[test]
fn picking_over_relief() {
    let mut engine = match WgpuMap::headless(Rc::new(|| {})) {
        Ok(engine) => engine,
        Err(error) => {
            no_adapter(&error);

            return;
        }
    };

    serve(Rc::new(Server));
    set_hill(&mut engine);
    engine.add_raster(TILES.to_owned(), Some(0), Some(19), 1.0, 1.0, None, None, None, None);

    let center = mercator_center();
    let unit = squares(center, &[]).unit * RELIEF_CIRCLES;
    let points: Vec<f64> = circle_points()
        .into_iter()
        .flat_map(|(east, north)| [center.x + east * unit, center.y - north * unit])
        .collect();
    let feature: Vec<u32> = (0..35).collect();
    let style: Vec<f32> = (0..35).flat_map(circle_style).collect();
    let circles = engine.add_circles(&points, &feature, 35).expect("a circle layer");

    engine.set_feature_style(circles, &style, None);
    set_camera(&mut engine, CENTER.0, CENTER.1, 10.0, 70.0, 30.0);
    draw_loaded(&mut engine);
    check_picks("picking-over-relief", &pick_all(&mut engine, &[circles], PICK_RADIUS));
}

/// What is under each of `picking`'s points within `radius` (CSS pixels: the nearest), picked one at a time (a few in flight at most), each read back a frame or
/// two later: the layer's place among `ids` and the feature
fn pick_all(engine: &mut WgpuMap, ids: &[u32], radius: f64) -> Vec<Picked> {
    pick_points()
        .into_iter()
        .map(|(x, y)| {
            let id = engine.request_pick(f64::from(x), f64::from(y), Some(radius), None);
            let answer = pick_answer(engine, id);
            let hit = answer.hit.map(|Hit { layer, index, .. }| {
                let place = ids.iter().position(|&id| id == layer).expect("a layer picked");

                (place as u32, index)
            });

            ((x, y), hit)
        })
        .collect()
}

/// Compares picking answers with `data/pictures/<name>.txt`, or writes them with `ISARD_NATIVE_UPDATE=1`
fn check_picks(name: &str, hits: &[Picked]) {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(format!("data/pictures/{name}.txt"));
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

/// An effect reading the features' ids (`layer_at`, `feature_at`: the picking pass over the canvas, `Id::Ids`) over
/// `picking`'s layers, each feature tinted by its index: the picture Metal draws the same layers and effect to
/// (its test `effect_ids`)
#[test]
fn effect_ids() {
    let mut engine = match WgpuMap::headless(Rc::new(|| {})) {
        Ok(engine) => engine,
        Err(error) => {
            no_adapter(&error);

            return;
        }
    };

    add_picked_layers(&mut engine);
    engine.add_effect(IDS_EFFECT, 0.0, false, true);
    set_camera(&mut engine, CENTER.0, CENTER.1, 15.6, 55.0, 20.0);
    draw_loaded(&mut engine);

    let frame = engine.read_frame().expect("a headless frame read back");

    compare("effect-ids", &frame);
}

/// `picking`'s layers: `feature_volumes`' volumes, `feature_lines`' lines on the ground, `circles`' discs, in that
/// order; their ids
fn add_picked_layers(engine: &mut WgpuMap) -> Vec<u32> {
    let center = mercator_center();
    let unit = squares(center, &[]).unit;
    let mut ids = Vec::new();
    // The volumes first, under the lines and discs
    let (points, ring_start, polygon_start) = fill_geometry(center, unit, &FILL_POLYGONS);
    let volumes = engine
        .add_volumes(
            &lon_lat(&points),
            &ring_start,
            &polygon_start,
            &[0, 1],
            &[],
            &[],
            &[],
            &[0],
            &[],
            &[],
            &[],
            2,
        )
        .expect("a volume layer");
    let style: Vec<f32> = FILL_COLORS.iter().flat_map(|&color| volume_style(color)).collect();

    engine.set_feature_style(volumes, &style, None);
    engine.set_volume_heights(volumes, &VOLUME_HEIGHTS);
    ids.push(volumes);

    let ground: Vec<&[(f64, f64)]> = LINES.iter().map(|&(_, points, ..)| points).collect();
    let (points, start, feature) = line_geometry(center, unit, &ground);
    let lines = engine
        .add_lines(&points, &start, &feature, LINES.len(), None, AltitudeReference::Ground)
        .expect("a line layer");
    let style: Vec<f32> = LINES
        .iter()
        .flat_map(|&(_, _, width, color)| line_style(color, width))
        .collect();

    engine.set_feature_style(lines, &style, None);
    ids.push(lines);

    let points: Vec<f64> = circle_points()
        .into_iter()
        .flat_map(|(east, north)| [center.x + east * unit, center.y - north * unit])
        .collect();
    let feature: Vec<u32> = (0..35).collect();
    let style: Vec<f32> = (0..35).flat_map(circle_style).collect();
    let circles = engine.add_circles(&points, &feature, 35).expect("a circle layer");

    engine.set_feature_style(circles, &style, None);
    ids.push(circles);

    ids
}

/// `models`' file: a GLB of two primitives, a box 40 metres wide and 30 high textured with a checker of colors, and a
/// pyramid of glass over it (its color's alpha under 1), glTF's Y up; written to `data/pictures/model.glb` for
/// Metal (its test `models` decodes the same file)
fn model_glb() -> Vec<u8> {
    textured_box_glb(1.0)
}

/// `models`' file, the checker `times` along each side of the box's faces
fn textured_box_glb(times: f32) -> Vec<u8> {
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
    let box_uvs: Vec<f32> = (0..6)
        .flat_map(|_| [0.0, times, times, times, times, 0.0, 0.0, 0.0])
        .collect();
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

/// `models`' file's URL, served by `Server`
const MODEL_URL: &str = "https://models.test/model.glb";
/// `models_repeated`'s
const REPEATED_MODEL_URL: &str = "https://models.test/model_repeated.glb";

/// The model file at `url`, None for another URL
fn model_file(url: &str) -> Option<Vec<u8>> {
    match url {
        MODEL_URL => Some(model_glb()),
        REPEATED_MODEL_URL => Some(textured_box_glb(3.0)),
        _ => None,
    }
}

/// The models of the file at `url` at three instances, tilted: fetched through the application's network and decoded
/// here, their image by the application's decoder; None without an adapter
fn models_engine(url: &'static str) -> Option<WgpuMap> {
    let mut engine = match WgpuMap::headless(Rc::new(|| {})) {
        Ok(engine) => engine,
        Err(error) => {
            no_adapter(&error);

            return None;
        }
    };

    serve(Rc::new(Server));
    engine.map_view.layered.model_files.set_host(Box::new(model_threads()));
    let instances = Instance::parse(&model_instances());

    engine.add_model_file(url, ModelFormat::Glb, (instances, AltitudeReference::Ellipsoid));
    set_camera(&mut engine, CENTER.0, CENTER.1, 15.6, 55.0, 20.0);
    draw_loaded_within(&mut engine, 10.0);

    Some(engine)
}

/// `glb` written to `data/pictures/<name>.glb` with `ISARD_NATIVE_UPDATE=1`, for Metal's tests
fn write_model(name: &str, glb: &[u8]) {
    if std::env::var_os("ISARD_NATIVE_UPDATE").is_some() {
        let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(format!("data/pictures/{name}.glb"));

        std::fs::write(path, glb).expect("the model written");
    }
}

/// A model layer (a glTF / GLB file: `Material::Models`), a textured box and a pyramid of glass: the picture Metal
/// draws the same model to (its test `models`, from `data/pictures/model.glb`)
#[test]
fn models() {
    let Some(mut engine) = models_engine(MODEL_URL) else {
        return;
    };

    write_model("model", &model_glb());

    let frame = engine.read_frame().expect("a headless frame read back");

    compare("models", &frame);

    // Cut by `CITY_CLIP`: the models within it cut, the faces it opens filled (`Material::clipped`)
    engine.clip_by(Some(clip_box(CITY_CLIP, Some(TILESET_SECTION))));
    draw_loaded(&mut engine);

    let frame = engine.read_frame().expect("a headless frame read back");

    compare("models_clipped", &frame);
}

/// `models`, the image three times along each side of the box's faces, its texture without a sampler: repeated, not its
/// last texels stretched over two thirds of each face; Metal draws the same (its test `models_repeated`)
#[test]
fn models_repeated() {
    let Some(engine) = models_engine(REPEATED_MODEL_URL) else {
        return;
    };

    write_model("model_repeated", &textured_box_glb(3.0));

    let frame = engine.read_frame().expect("a headless frame read back");

    compare("models_repeated", &frame);
}

/// A pan alone changes the instances models draws: the view's matrix is of its local frame, around its center, the
/// same for every center at a zoom, pitch and bearing; the instances entered by a pan are drawn, as `models`' picture
#[test]
fn models_follow_a_pan() {
    let mut engine = match WgpuMap::headless(Rc::new(|| {})) {
        Ok(engine) => engine,
        Err(error) => {
            no_adapter(&error);

            return;
        }
    };

    serve(Rc::new(Server));
    engine.map_view.layered.model_files.set_host(Box::new(model_threads()));
    let instances = Instance::parse(&model_instances());

    engine.add_model_file(MODEL_URL, ModelFormat::Glb, (instances, AltitudeReference::Ellipsoid));
    // Several screens east of the instances, none in view
    set_camera(&mut engine, CENTER.0 + 0.05, CENTER.1, 15.6, 55.0, 20.0);
    draw_loaded_within(&mut engine, 10.0);
    set_camera(&mut engine, CENTER.0, CENTER.1, 15.6, 55.0, 20.0);
    draw_loaded(&mut engine);

    let frame = engine.read_frame().expect("a headless frame read back");

    compare("models", &frame);
}

/// Whether `WAITING_FINER_TILE`'s request is answered at last: set when the test that keeps it waiting ends
static FINER_TILE_LET_GO: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Lets `WAITING_FINER_TILE`'s request go when dropped, so that the thread loading it ends with the test
struct LetFinerTileGo;

impl Drop for LetFinerTileGo {
    fn drop(&mut self) {
        FINER_TILE_LET_GO.store(true, std::sync::atomic::Ordering::Relaxed);
    }
}

/// The 3D Tiles tests' files, by URL: their tilesets and tiles
fn tiles3d_file(url: &str) -> Option<Vec<u8>> {
    match url {
        TILESET_MODEL | HALF_TILE | WAITING_TILE => Some(model_glb()),
        TILESET_URL => Some(tileset_json().into_bytes()),
        HALF_TILESET_URL => Some(half_tileset_json().into_bytes()),
        WAITING_TILESET_URL => Some(waiting_tileset_json().into_bytes()),
        WAITING_FINER_TILE => {
            // Kept waiting until the test is over: its parent stands in for it meanwhile
            while !FINER_TILE_LET_GO.load(std::sync::atomic::Ordering::Relaxed) {
                std::thread::sleep(std::time::Duration::from_millis(5));
            }

            None
        }
        KTX2_TILESET_URL => Some(ktx2_tileset_json().into_bytes()),
        FEATURES_TILESET_URL => Some(features_tileset_json().into_bytes()),
        SPLATS_TILESET_URL => Some(splats_tileset_json().into_bytes()),
        SPLATS_TILE => Some(splats_glb()),
        FEATURES_TILE => {
            Some(include_bytes!("../../../crates/domain/layers/data/tiles3d/instancedWithBatchTable.i3dm").to_vec())
        }
        KTX2_TILE => Some(include_bytes!("../../../crates/technique/graphic-engine/data/lille_ktx2.glb").to_vec()),
        _ => None,
    }
}

/// The 3D Tiles layers' contents loaded on a thread as the application loads them
/// (`city::tiles3d::task::download_and_decode`), from the test's files (`tiles3d_file`)
fn tiles3d_threads() -> isard_system::native::threads::Threads<()> {
    tiles3d_threads_of(1)
}

/// The same on `threads` threads: more than one when a test keeps a request waiting
fn tiles3d_threads_of(threads: usize) -> isard_system::native::threads::Threads<()> {
    tiles3d_threads_waking(threads, &(std::sync::Arc::new(|| {}) as Wake))
}

/// The same, `wake` called once a tile is in
fn tiles3d_threads_waking(threads: usize, wake: &Wake) -> isard_system::native::threads::Threads<()> {
    isard_system::native::threads::Threads::new(
        threads,
        "isard 3d tiles",
        |_| Ok(()),
        |input, ()| {
            isard_system::native::block_on(isard_layers::city::tiles3d::task::download_and_decode(
                &Tiles3dServer,
                input,
            ))
        },
        wake,
    )
    .expect("a thread")
}

/// The test's server of the 3D Tiles files, through the `Fetch` port
struct Tiles3dServer;

impl isard_system::Fetch for Tiles3dServer {
    type Body = Vec<u8>;

    fn fetch(
        &self,
        request: &isard_system::Request,
    ) -> impl Future<Output = Result<Option<Vec<u8>>, isard_system::FetchError>> {
        std::future::ready(Ok(tiles3d_file(&request.url)))
    }
}

/// The model files loaded on a thread as the application loads them (`city::models::file::download_and_decode`), from
/// the test's server
fn model_threads() -> isard_system::native::threads::Threads<()> {
    model_threads_waking(&(std::sync::Arc::new(|| {}) as Wake))
}

/// The same, `wake` called once a file is in
fn model_threads_waking(wake: &Wake) -> isard_system::native::threads::Threads<()> {
    isard_system::native::threads::Threads::new(
        1,
        "isard models",
        |_| Ok(()),
        |input, ()| {
            isard_system::native::block_on(isard_layers::city::models::file::download_and_decode(
                &ModelServer,
                input,
            ))
        },
        wake,
    )
    .expect("a thread")
}

/// The test's server of the model files, through the `Fetch` port
struct ModelServer;

impl isard_system::Fetch for ModelServer {
    type Body = Vec<u8>;

    fn fetch(
        &self,
        request: &isard_system::Request,
    ) -> impl Future<Output = Result<Option<Vec<u8>>, isard_system::FetchError>> {
        std::future::ready(Ok(model_file(&request.url)))
    }
}

/// A 3D Tiles layer natively (`Material::Tiles3d`): a tileset of one tile, the models' file (a textured box and a glass
/// pyramid) at the center, fetched through the application's network, decoded here, its image by the application's
/// decoder: the picture Metal draws the same tile to (its test `tiles3d`, from the scene's 3D Tiles draws)
#[test]
fn tiles3d() {
    tileset_picture("tiles3d", 1, false, false);
}

/// Two 3D Tiles layers in the solid scene's depth, which a probe of the surface reads from above (`surface_at`): the
/// first draws its one tile, the finest it has (`half_tileset_json`: the models at half their size); the second draws
/// a coarse tile standing in for a finer one still loading (`waiting_tileset_json`: the models at their size, so above
/// the first's). Each layer marks the stencil with its tiles' levels, a stand-in below the finest, and the stencil is
/// cleared before the next layer: were it left as the first layer marked it, the stand-in would not be drawn where
/// the first drew, and the probe would measure the first layer's top, half as high
#[test]
fn two_tiles3d_layers() {
    // Dropped after the engines, whose threads wait for the finer tile
    let _let_go = LetFinerTileGo;
    // The top measured at the center with the tilesets of `urls` as layers, in this order; none without an adapter
    let top_of = |urls: &[&str]| -> Option<f64> {
        let mut engine = match WgpuMap::headless(Rc::new(|| {})) {
            Ok(engine) => engine,
            Err(error) => {
                no_adapter(&error);

                return None;
            }
        };

        serve(Rc::new(Server));
        // A thread waits for the finer tile, the other loads the rest
        engine.set_tiles3d_tasks(Box::new(tiles3d_threads_of(2)));

        let ids: Vec<u32> = urls
            .iter()
            .map(|url| {
                engine
                    .add_tiles3d((*url).to_owned(), None, None, None)
                    .expect("a 3D Tiles layer")
            })
            .collect();

        set_camera(&mut engine, TILESET_VIEW.0, TILESET_VIEW.1, TILESET_ZOOM, 55.0, 20.0);

        // Each draws its tile; the finer one never arrives, so the map never says it is loaded
        let drawn = |engine: &WgpuMap| -> usize {
            ids.iter()
                .map(|&id| engine.tiles3d_stats(id).expect("its counters").drawn)
                .sum()
        };
        let start = std::time::Instant::now();

        while drawn(&engine) < ids.len() {
            assert!(
                start.elapsed().as_secs_f64() < ANSWER_SECONDS,
                "each layer's tile drawn: {} of {}",
                drawn(&engine),
                ids.len()
            );
            run_tasks();
            engine.render();
            std::thread::sleep(std::time::Duration::from_millis(1));
        }

        let mut top = None;

        for _ in 0..120 {
            run_tasks();
            engine.render();
            top = engine.surface_at(CENTER.0, CENTER.1);
            if top.is_some() {
                break;
            }
        }

        Some(top.expect("the models' top measured"))
    };
    let (Some(finest), Some(stand_in), Some(both)) = (
        top_of(&[HALF_TILESET_URL]),
        top_of(&[WAITING_TILESET_URL]),
        top_of(&[HALF_TILESET_URL, WAITING_TILESET_URL]),
    ) else {
        return;
    };

    // The scene is the one meant: the first layer's models stand lower than the stand-in's
    assert!(
        finest > 1.0 && finest < 0.75 * stand_in,
        "the half models' top at {finest} m, the stand-in's at {stand_in} m"
    );
    assert!(
        (both - stand_in).abs() < 0.5,
        "the stand-in's top measured over the first layer's: {both} m, not {stand_in} m (the first's: {finest} m)"
    );
}

/// Two 3D Tiles layers: the first draws its one tile, the finest it has (`half_tileset_json`: the models at half their
/// size); the second draws a coarse tile standing in for a finer one still loading (`waiting_tileset_json`: the models
/// at their size, so in front of the first's). The second is what is picked wherever a tile is, also where the first
/// drew. Each layer marks the picking pass's stencil with its tiles' levels, a stand-in below the finest: were the
/// stencil left as the first layer marked it, the second's stand-in would not be drawn where the first drew
#[test]
fn a_tileset_s_stand_in_is_picked_over_another_layer_s_finest_tile() {
    let mut engine = match WgpuMap::headless(Rc::new(|| {})) {
        Ok(engine) => engine,
        Err(error) => {
            no_adapter(&error);

            return;
        }
    };
    // Dropped before the engine, whose thread waits for the finer tile
    let _let_go = LetFinerTileGo;

    serve(Rc::new(Server));
    // A thread waits for the finer tile, the other loads the rest
    engine.set_tiles3d_tasks(Box::new(tiles3d_threads_of(2)));

    let [finest, stand_in] = [HALF_TILESET_URL, WAITING_TILESET_URL].map(|url| {
        engine
            .add_tiles3d(url.to_owned(), None, None, None)
            .expect("a 3D Tiles layer")
    });

    set_camera(&mut engine, TILESET_VIEW.0, TILESET_VIEW.1, TILESET_ZOOM, 55.0, 20.0);

    // Both draw their tile; the second's finer one never arrives, so the map never says it is loaded
    let drawn = |engine: &WgpuMap, id| engine.tiles3d_stats(id).expect("its counters").drawn;
    let start = std::time::Instant::now();

    while drawn(&engine, finest) + drawn(&engine, stand_in) < 2 {
        assert!(
            start.elapsed().as_secs_f64() < ANSWER_SECONDS,
            "the two tiles drawn: {} and {}",
            drawn(&engine, finest),
            drawn(&engine, stand_in)
        );
        run_tasks();
        engine.render();
        std::thread::sleep(std::time::Duration::from_millis(1));
    }

    // The layers hit at the points of a grid over the canvas, looking in the layers of `only`
    let mut hits = |only: Option<&[u32]>| -> Vec<u32> {
        (8..HEIGHT)
            .step_by(16)
            .flat_map(|y| (8..WIDTH).step_by(16).map(move |x| (x, y)))
            .filter_map(|(x, y)| {
                let only = only.map(Box::from);
                let pick = engine.request_pick(f64::from(x), f64::from(y), Some(0.0), only);

                pick_answer(&mut engine, pick).hit.map(|hit| hit.layer)
            })
            .collect()
    };
    let (of_finest, of_stand_in) = (hits(Some(&[finest])).len(), hits(Some(&[stand_in])).len());
    let of_both = hits(None);

    // The scene is the one meant: the first layer's tile, half the size, covers fewer points, inside the second's
    assert!(
        of_finest > 3,
        "the first layer's tile picked alone at {of_finest} points"
    );
    assert!(
        of_stand_in > of_finest,
        "the stand-in covers more: {of_stand_in} points, {of_finest}"
    );
    assert_eq!(
        of_both.len(),
        of_stand_in,
        "both picked together cover what the stand-in covers"
    );
    assert!(
        of_both.iter().all(|&layer| layer == stand_in),
        "the stand-in in front picked at every point: {} of {} answer the other layer",
        of_both.iter().filter(|&&layer| layer != stand_in).count(),
        of_both.len()
    );
}

/// `tiles3d` cut by `TILESET_CLIP` (`setClipVolume`): a notch in the top of its pyramid, the faces the cut opens
/// filled with `TILESET_SECTION`, as the docs say of the 3D Tiles (`Material::clipped`)
#[test]
fn tiles3d_clipped() {
    tileset_picture("tiles3d_clipped", 1, true, false);
}

/// The tests' raster layer, off the ground, draped on every face of the tileset's mesh (`setDrape`), natively as in
/// the page. Metal draws the same (its `tiles3d_draped`)
#[test]
fn tiles3d_draped() {
    tileset_picture("tiles3d_draped", 1, false, true);
}

/// The model's tileset drawn natively by `layers` layers, cut by `TILESET_CLIP` when `clip`, the tests' raster layer on
/// every face of their mesh when `draped`, compared with picture `name`
fn tileset_picture(name: &str, layers: usize, clip: bool, draped: bool) {
    let mut engine = match WgpuMap::headless(Rc::new(|| {})) {
        Ok(engine) => engine,
        Err(error) => {
            no_adapter(&error);

            return;
        }
    };

    serve(Rc::new(Server));
    engine.set_tiles3d_tasks(Box::new(tiles3d_threads()));
    let ids: Vec<u32> = (0..layers)
        .map(|_| {
            engine
                .add_tiles3d(TILESET_URL.to_owned(), None, None, None)
                .expect("a 3D Tiles layer")
        })
        .collect();

    if clip {
        engine.clip_by(Some(clip_box(TILESET_CLIP, Some(TILESET_SECTION))));
    }
    if draped {
        let raster = add_test_raster(&mut engine, false);

        for id in ids {
            engine.set_drape(id, Some(raster), true, 1.0);
        }
    }
    set_camera(&mut engine, TILESET_VIEW.0, TILESET_VIEW.1, TILESET_ZOOM, 55.0, 20.0);
    draw_loaded(&mut engine);

    // Its fade in, on the clock: drawn until it is over
    let start = std::time::Instant::now();

    while start.elapsed() < std::time::Duration::from_millis(800) {
        engine.render();
    }

    let frame = engine.read_frame().expect("a headless frame read back");

    compare(name, &frame);
}

/// A pan alone moves the 3D Tiles' selection: the view's matrix is of its local frame, around its center, the same
/// for every center at a zoom, pitch and bearing; the tile left behind is no longer drawn
#[test]
fn tiles3d_follow_a_pan() {
    let mut engine = match WgpuMap::headless(Rc::new(|| {})) {
        Ok(engine) => engine,
        Err(error) => {
            no_adapter(&error);

            return;
        }
    };

    serve(Rc::new(Server));
    engine.set_tiles3d_tasks(Box::new(tiles3d_threads()));

    let id = engine
        .add_tiles3d(TILESET_URL.to_owned(), None, None, None)
        .expect("a 3D Tiles layer");
    let drawn = |engine: &WgpuMap| engine.tiles3d_stats(id).expect("its counters").drawn;

    set_camera(&mut engine, TILESET_VIEW.0, TILESET_VIEW.1, TILESET_ZOOM, 55.0, 20.0);
    draw_loaded(&mut engine);
    assert_eq!(drawn(&engine), 1, "the tile drawn at its view");

    // A kilometre east, the same zoom, pitch and bearing
    set_camera(
        &mut engine,
        TILESET_VIEW.0 + 0.015,
        TILESET_VIEW.1,
        TILESET_ZOOM,
        55.0,
        20.0,
    );
    draw_loaded(&mut engine);
    assert_eq!(drawn(&engine), 0, "the tile left behind still drawn");
}

/// A 3D Tiles layer of KTX2 images natively: the Lille photomesh tile, its images transcoded to the best format the
/// GPU reads, as the page's workers transcode them: the picture Metal draws the same tile to
#[test]
fn tiles3d_ktx2() {
    let mut engine = match WgpuMap::headless(Rc::new(|| {})) {
        Ok(engine) => engine,
        Err(error) => {
            no_adapter(&error);

            return;
        }
    };
    let (lon, lat) = ktx2_view();

    serve(Rc::new(Server));
    engine.set_tiles3d_tasks(Box::new(tiles3d_threads()));
    engine
        .add_tiles3d(KTX2_TILESET_URL.to_owned(), None, None, None)
        .expect("a 3D Tiles layer");
    set_camera(&mut engine, lon, lat, KTX2_ZOOM, 55.0, 0.0);
    draw_loaded(&mut engine);

    let start = std::time::Instant::now();

    while start.elapsed() < std::time::Duration::from_millis(800) {
        engine.render();
    }

    let frame = engine.read_frame().expect("a headless frame read back");

    compare("tiles3d_ktx2", &frame);
}

/// A 3D Tiles layer's features colored natively by the application (`set_tiles3d_feature_colors`: a function of a
/// tile's properties, as the page's), every fifth hidden: the picture Metal draws the same tile to
#[test]
fn tiles3d_features() {
    let mut engine = match WgpuMap::headless(Rc::new(|| {})) {
        Ok(engine) => engine,
        Err(error) => {
            no_adapter(&error);

            return;
        }
    };
    let (lon, lat) = features_view();

    serve(Rc::new(Server));
    engine.set_tiles3d_tasks(Box::new(tiles3d_threads()));

    let layer = engine
        .add_tiles3d(FEATURES_TILESET_URL.to_owned(), None, None, None)
        .expect("a 3D Tiles layer");

    engine.set_tiles3d_feature_colors(
        layer,
        Some(Rc::new(|properties, count| {
            properties.map(|p| p.features.len() as u32).filter(|&n| n == count)?;

            Some(feature_rgba(count))
        })),
    );
    set_camera(&mut engine, lon, lat, FEATURES_ZOOM, 55.0, 0.0);
    draw_loaded(&mut engine);

    let start = std::time::Instant::now();

    while start.elapsed() < std::time::Duration::from_millis(800) {
        engine.render();
    }

    let frame = engine.read_frame().expect("a headless frame read back");

    compare("tiles3d_features", &frame);
}

/// A 3D Tiles layer's features shown by the date in their properties (their batch table's `Height`, 20: the year 20):
/// none drawn before it, all from it on, without the layer asked for anything but the map's time
#[test]
fn tiles3d_features_stand_from_their_date() {
    let mut engine = match WgpuMap::headless(Rc::new(|| {})) {
        Ok(engine) => engine,
        Err(error) => {
            no_adapter(&error);

            return;
        }
    };
    let (lon, lat) = features_view();
    let year = |year: i64| isard_map::time::dates::millis(year, 1, 1, 0.0);

    serve(Rc::new(Server));
    engine.set_tiles3d_tasks(Box::new(tiles3d_threads()));
    set_camera(&mut engine, lon, lat, FEATURES_ZOOM, 55.0, 0.0);

    // The tiles faded in
    let settle = |engine: &mut WgpuMap| {
        draw_loaded(engine);

        let start = std::time::Instant::now();

        while start.elapsed() < std::time::Duration::from_millis(800) {
            engine.render();
        }

        engine.read_frame().expect("a headless frame read back")
    };
    let empty = settle(&mut engine);
    let layer = engine
        .add_tiles3d(FEATURES_TILESET_URL.to_owned(), None, None, None)
        .expect("a 3D Tiles layer");
    let undated = settle(&mut engine);

    assert!(undated != empty, "the tile drawn");

    engine.set_tiles3d_time(layer, year(10));
    engine.set_tiles3d_feature_time(
        layer,
        Some(FeatureTime {
            start: Some("Height".to_owned()),
            end: None,
        }),
    );
    assert!(settle(&mut engine) == empty, "none before the year 20");
    assert!(!engine.set_tiles3d_time(layer, year(15)), "the same features stand");
    assert!(engine.set_tiles3d_time(layer, year(30)), "others stand");
    assert!(settle(&mut engine) == undated, "all from the year 20 on");
}

/// A 3D Tiles layer of Gaussian splats natively: 36 splats at their own depths, sorted and projected by compute, drawn
/// back to front: the picture Metal draws the same splats to (its test `tiles3d_splats`)
#[test]
fn tiles3d_splats() {
    splats_picture("tiles3d_splats", None);
}

/// `tiles3d_splats` cut by `SPLATS_CLIP`: the splats at the middle gone, each tested by the projection's kernel
#[test]
fn tiles3d_splats_clipped() {
    splats_picture("tiles3d_splats_clipped", Some(&SPLATS_CLIP));
}

/// The splats' tileset drawn natively, cut by `clip` (`clip_box`'s numbers) if any, compared with picture `name`
fn splats_picture(name: &str, clip: Option<&[f64; 7]>) {
    let mut engine = match WgpuMap::headless(Rc::new(|| {})) {
        Ok(engine) => engine,
        Err(error) => {
            no_adapter(&error);

            return;
        }
    };

    serve(Rc::new(Server));
    engine.set_tiles3d_tasks(Box::new(tiles3d_threads()));
    engine
        .add_tiles3d(SPLATS_TILESET_URL.to_owned(), None, None, None)
        .expect("a 3D Tiles layer");
    if let Some(clip) = clip {
        engine.clip_by(Some(clip_box(*clip, None)));
    }
    set_camera(&mut engine, TILESET_VIEW.0, TILESET_VIEW.1, TILESET_ZOOM, 55.0, 20.0);
    draw_loaded(&mut engine);

    let start = std::time::Instant::now();

    while start.elapsed() < std::time::Duration::from_millis(800) {
        engine.render();
    }

    let frame = engine.read_frame().expect("a headless frame read back");

    compare(name, &frame);
}

/// The test's server as the `Fetch` port of the point clouds' tasks: `Server`'s answers, on the tasks' threads. When
/// `busy`, the point cloud's root chunk is answered 429 the first time it is asked, as the Géoplateforme answers past
/// its rate, and the times it was asked are kept there
#[derive(Clone, Default)]
struct PointsServer {
    busy: Option<std::sync::Arc<std::sync::Mutex<Vec<std::time::Instant>>>>,
}

impl PointsServer {
    /// The answer to `request`: the busy root chunk's 429 the first time, else `Server`'s
    fn answer(&self, request: &isard_system::Request) -> Option<Answer> {
        if let Some(asked) = &self.busy {
            let file = copc_file();
            // The root's chunk: past the point data's start and the chunk table's offset (8 bytes)
            let chunk = u64::from(u32::from_le_bytes([file[96], file[97], file[98], file[99]])) + 8;

            if request.url == COPC_URL && request.range.as_ref().is_some_and(|r| r.start == chunk) {
                let mut asked = asked.lock().expect("the times asked");

                asked.push(std::time::Instant::now());
                if asked.len() == 1 {
                    return Some(Answer::new(429, Vec::new()));
                }
            }
        }

        isard_system::native::block_on(Server.get(
            &request.url,
            request.range.clone(),
            request.reload,
            &Abort::default(),
        ))
    }
}

impl isard_system::Fetch for PointsServer {
    type Body = Vec<u8>;

    fn fetch(
        &self,
        request: &isard_system::Request,
    ) -> impl Future<Output = Result<Option<Vec<u8>>, isard_system::FetchError>> {
        let fetched = match self.answer(request) {
            Some(answer) => isard_system::ports::fetch::has_body(answer.status).map(|body| body.then_some(answer.body)),
            None => Err(isard_system::FetchError::Network("not answered".to_owned())),
        };

        std::future::ready(fetched)
    }
}

/// The point clouds' contents loaded on threads as the application loads them (`lidar::task::download_and_decode`),
/// from `server`
fn point_cloud_threads(server: PointsServer) -> isard_system::native::threads::Threads<()> {
    point_cloud_threads_waking(server, &(std::sync::Arc::new(|| {}) as Wake))
}

/// The same, `wake` called once a chunk is in
fn point_cloud_threads_waking(server: PointsServer, wake: &Wake) -> isard_system::native::threads::Threads<()> {
    isard_system::native::threads::Threads::new(
        2,
        "isard point clouds",
        |_| Ok(()),
        move |input, ()| isard_system::native::block_on(isard_layers::lidar::task::download_and_decode(&server, input)),
        wake,
    )
    .expect("a thread")
}

/// `copc_file`'s point cloud in a headless engine, as `copc`'s camera sees it once loaded, its style `style` (the
/// page's 14 numbers, its classes and ramp grey) if any, cut by `clip` (`clip_box`'s numbers) if any; None
/// without an adapter
fn copc_engine(style: Option<PointCloudStyle>, clip: Option<&[f64; 7]>) -> Option<(WgpuMap, u32)> {
    copc_engine_on(PointsServer::default(), (style, clip))
}

/// By altitude over 0 to 18 m, points of 4 pixels fixed, Eye-Dome Lighting on
fn copc_edl_style() -> PointCloudStyle {
    PointCloudStyle {
        color_by: Some(PointColor::Elevation),
        point_size: 4.0,
        max_point_size: 4.0,
        size_mode: SizeMode::Fixed,
        edl: Edl::Enabled(true),
        elevation_range: Some([0.0, 18.0]),
        ..PointCloudStyle::default()
    }
}

/// The same from `server`
fn copc_engine_on(
    server: PointsServer,
    (style, clip): (Option<PointCloudStyle>, Option<&[f64; 7]>),
) -> Option<(WgpuMap, u32)> {
    // The file names no CRS: the application's own, as the page's `crs`
    let resolve = copc_own_crs();

    copc_engine_of(server, (COPC_URL, resolve, PointCloudCrs::default()), (style, clip))
}

/// The CRS of `copc_file`, which names none: the application's own (`copc_inverse`), as the page's `crs`
fn copc_own_crs() -> Resolve {
    let inverse: Inverse = Rc::new(|xy: &[f64]| Ok(copc_inverse(xy)));

    own_or_built_in(Some((inverse, None)))
}

/// `copc_engine_on` for the cloud at `url`, its CRS as `resolve` and `crs` say
fn copc_engine_of(
    server: PointsServer,
    (url, resolve, crs): (&str, Resolve, PointCloudCrs),
    (style, clip): (Option<PointCloudStyle>, Option<&[f64; 7]>),
) -> Option<(WgpuMap, u32)> {
    let mut engine = match WgpuMap::headless(Rc::new(|| {})) {
        Ok(engine) => engine,
        Err(error) => {
            no_adapter(&error);

            return None;
        }
    };
    set_network(Some(Rc::new(Server)));
    engine.set_point_cloud_tasks(Box::new(point_cloud_threads(server)));

    let id = engine
        .add_point_cloud(Some(url.to_owned()), (resolve, crs))
        .expect("the point cloud's palette and ramp");
    let (lon, lat, zoom, pitch, bearing) = COPC_VIEW;

    if let Some(style) = style {
        // Its classes and ramp grey, as the page's test sets them
        let grey = (0..=255u8).map(|v| {
            (
                v,
                ClassStyle {
                    color: Some(format!("#{v:02x}{v:02x}{v:02x}")),
                    visible: Some(true),
                },
            )
        });
        let style = PointCloudStyle {
            classifications: grey.collect(),
            elevation_ramp: Some(vec![(0.0, "#000000".into()), (1.0, "#ffffff".into())]),
            ..style
        };

        engine.set_point_cloud_style(id, &style);
    }
    if let Some(clip) = clip {
        engine.clip_by(Some(clip_box(*clip, None)));
    }
    set_camera(&mut engine, lon, lat, zoom, pitch, bearing);
    draw_loaded_within(&mut engine, 10.0);

    Some((engine, id))
}

/// A COPC point cloud natively, as in a browser: its head, its hierarchy's page and its root's chunk asked by range
/// requests through the application's network, the chunk decompressed and positioned by a decoding thread (the
/// workers' `isard_layers::lidar::points`), the CRS the application's (`copc_inverse`); a square of ground points and a dome, by their
/// colors
#[test]
fn copc() {
    let Some((engine, id)) = copc_engine(None, None) else {
        return;
    };
    let stats = engine.point_cloud_stats(id).expect("the point cloud's counters");
    let info = engine.point_cloud_info(id).expect("its head read");

    assert_eq!((stats.files, stats.loaded, stats.points), (1, 1, 2200), "{stats:?}");
    assert_eq!((info.points, info.format, info.wkt), (2200, Some(7), None));

    let frame = engine.read_frame().expect("a headless frame read back");

    compare("copc", &frame);
}

/// The same points in Lambert-93, the file's WKT saying so: the engine reads EPSG:2154 from it and takes the CRS built
/// in (`crates/domain/geodesy`), the application giving none, as an IGN `LiDAR HD` file; its heights left as they are (the geoid,
/// Lambert-93's default, turned off) the frame is `copc`'s
#[test]
fn copc_lambert93() {
    let crs = PointCloudCrs {
        geoid: Some(false),
        ..PointCloudCrs::default()
    };
    let Some((engine, id)) = copc_engine_of(
        PointsServer::default(),
        (COPC_LAMBERT93_URL, own_or_built_in(None), crs),
        (None, None),
    ) else {
        return;
    };
    let info = engine.point_cloud_info(id).expect("its head read");

    assert!(info.wkt.is_some_and(|wkt| wkt.contains("Lambert-93")), "the file's WKT");
    // Its center where `copc_file`'s is: the CRS built in inverts Lambert-93 to the same place
    assert!(
        (info.center[0] - CENTER.0).abs() < 1e-7 && (info.center[1] - CENTER.1).abs() < 1e-7,
        "{:?}",
        info.center
    );

    let frame = engine.read_frame().expect("a headless frame read back");

    compare("copc", &frame);
}

/// The first point of `engine`'s point cloud `id` picked on a grid over the screen (every 40 × 20 CSS pixels, within
/// 3 of them), from its top: none if there is none
fn cloud_point(engine: &mut WgpuMap, id: u32) -> Option<PointCloudPoint> {
    (0..HEIGHT)
        .step_by(20)
        .flat_map(|y| (0..WIDTH).step_by(40).map(move |x| (x, y)))
        .find_map(|(x, y)| {
            let pick = engine.request_pick(f64::from(x), f64::from(y), Some(3.0), None);
            let answer = pick_answer(engine, pick);
            let hit = answer.hit?;

            (hit.layer == id).then(|| engine.point_cloud_point(&hit)).flatten()
        })
}

/// The camera over `copc_file`'s cloud from farther and higher than `COPC_VIEW`: the cloud seen whole, at its file's
/// altitudes or raised by the geoid (some 50 m in the Alps)
const COPC_GEOID_VIEW: (f64, f64, f64, f64, f64) = (CENTER.0, CENTER.1, 17.0, 40.0, 20.0);

/// The heights of the clouds, ellipsoidal or above the geoid, as each file says or as the application says over it:
/// the Lambert-93 file (its WKT naming NGF-IGN69) raised by the RAF20 geoid height where each point stands by
/// default, and not with the geoid turned off; `copc_file` (no WKT: its altitudes ellipsoidal) left as they are by
/// default, and raised with the geoid turned on. The browser's engine raises them alike (the same
/// `isard_geodesy::geoid`); each point's file's altitude kept
#[test]
fn copc_ellipsoid_and_geoid() {
    // What the cloud at `url` is raised by over its file's altitudes (a point of it picked), and the geoid there
    let raised = |url: &str, crs: PointCloudCrs| {
        let resolve = if url == COPC_URL {
            copc_own_crs()
        } else {
            own_or_built_in(None)
        };
        let (mut engine, id) = copc_engine_of(PointsServer::default(), (url, resolve, crs), (None, None))?;
        let (lon, lat, zoom, pitch, bearing) = COPC_GEOID_VIEW;

        set_camera(&mut engine, lon, lat, zoom, pitch, bearing);
        draw_loaded_within(&mut engine, 10.0);

        let point = cloud_point(&mut engine, id).expect("a point of the cloud picked");
        let [lon, lat] = point.lon_lat;

        Some((
            engine,
            point.height - point.altitude,
            isard_geodesy::geoid::height(lon, lat),
        ))
    };
    let geoid = |on: Option<bool>| PointCloudCrs {
        geoid: on,
        ..PointCloudCrs::default()
    };
    let cases = [
        (COPC_LAMBERT93_URL, None, true, "Lambert-93 in NGF-IGN69, by default"),
        (
            COPC_LAMBERT93_URL,
            Some(false),
            false,
            "Lambert-93, the geoid turned off",
        ),
        (COPC_URL, None, false, "ellipsoidal (no WKT), by default"),
        (COPC_URL, Some(true), true, "ellipsoidal, the geoid turned on"),
    ];
    let mut frame = None;

    for (url, on, above_geoid, case) in cases {
        let Some((engine, by, height)) = raised(url, geoid(on)) else {
            return;
        };
        let expected = if above_geoid { height } else { 0.0 };

        assert!(height > 40.0, "RAF20 over the Alps: {height} m");
        assert!(
            (by - expected).abs() < 0.01,
            "{case}: raised by {by} m, not {expected} m"
        );
        if url == COPC_LAMBERT93_URL && on.is_none() {
            frame = engine.read_frame().ok();
        }
    }

    compare("copc_lambert93_geoid", &frame.expect("a headless frame read back"));
}

/// `copc` from a server busy at first (`PointsServer::busy`): its node asked again once the streaming's pause after a
/// 429 is over, the cloud drawn as `copc`
#[test]
fn copc_busy() {
    let asked = std::sync::Arc::default();
    let busy = PointsServer {
        busy: Some(std::sync::Arc::clone(&asked)),
    };
    let Some((mut engine, _)) = copc_engine_on(busy, (None, None)) else {
        return;
    };
    // The map is not held back while the node waits for its next attempt: frames drawn until it is asked again
    let start = std::time::Instant::now();

    while asked.lock().expect("the times asked").len() < 2 && start.elapsed().as_secs_f64() < 10.0 {
        run_tasks();
        engine.render();
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    draw_loaded_within(&mut engine, 10.0);

    let asked = asked.lock().expect("the times asked");

    // Asked twice: the second once the streaming's pause after a server asking for fewer requests is over
    assert_eq!(asked.len(), 2, "the node asked again once");

    let waited = asked[1].duration_since(asked[0]).as_secs_f64();
    let pause = isard_graphic_engine::streaming::THROTTLE_PAUSE_MS / 1000.0;

    assert!(
        waited >= pause,
        "asked again after {waited:.2} s: the streaming's pause is {pause} s"
    );

    let frame = engine.read_frame().expect("a headless frame read back");

    compare("copc", &frame);
}

/// The same cloud styled: round points of 4 pixels, colored by their altitude through a grey ramp, shaded by Eye-Dome
/// Lighting (drawn into targets of their own, then laid over the frame)
#[test]
fn copc_edl() {
    let style = copc_edl_style();
    let Some((engine, _)) = copc_engine(Some(style), None) else {
        return;
    };
    let frame = engine.read_frame().expect("a headless frame read back");

    compare("copc_edl", &frame);
}

/// `copc` cut by `COPC_CLIP`: the dome and the middle of the square gone, the rest as `copc`'s
#[test]
fn copc_clipped() {
    let Some((engine, _)) = copc_engine(None, Some(&COPC_CLIP)) else {
        return;
    };
    let frame = engine.read_frame().expect("a headless frame read back");

    compare("copc_clipped", &frame);
}

/// `copc_edl` cut by `COPC_CLIP`: the points lit into the layer's targets are cut as the frame's are
#[test]
fn copc_edl_clipped() {
    let style = copc_edl_style();
    let Some((engine, _)) = copc_engine(Some(style), Some(&COPC_CLIP)) else {
        return;
    };
    let frame = engine.read_frame().expect("a headless frame read back");

    compare("copc_edl_clipped", &frame);
}

/// Line layers (a GeoJSON's lines: `Material::Lines`): on the ground a road and a translucent line crossing itself
/// (each pixel blended once), in space a line rising over them, tilted: the picture Metal draws the same layers
/// to (its test `feature_lines`, from the scene's line layers)
#[test]
fn feature_lines() {
    let mut engine = match WgpuMap::headless(Rc::new(|| {})) {
        Ok(engine) => engine,
        Err(error) => {
            no_adapter(&error);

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
        .add_lines(&points, &start, &feature, LINES.len(), None, AltitudeReference::Ground)
        .expect("a line layer");

    engine.set_feature_style(on_ground, &style, None);

    let rising: Vec<(f64, f64)> = SPACE_LINE.iter().map(|&(e, n, _)| (e, n)).collect();
    let (points, start, feature) = line_geometry(center, unit, &[&rising]);
    let heights: Vec<f64> = SPACE_LINE.iter().map(|&(.., h)| h).collect();
    let in_space = engine
        .add_lines(&points, &start, &feature, 1, Some(heights), AltitudeReference::Ground)
        .expect("a line layer");

    engine.set_feature_style(in_space, &line_style([0.2, 0.4, 0.9, 1.0], 6.0), None);
    set_camera(&mut engine, CENTER.0, CENTER.1, 15.6, 55.0, 20.0);
    draw_loaded(&mut engine);

    let frame = engine.read_frame().expect("a headless frame read back");

    compare("feature-lines", &frame);
}

/// A circle layer (a GeoJSON's points: `Material::Circles`), facing the screen, tilted: the picture Metal draws
/// the same layer to (its test `circles`, from the scene's circle layer)
#[test]
fn circles() {
    let mut engine = match WgpuMap::headless(Rc::new(|| {})) {
        Ok(engine) => engine,
        Err(error) => {
            no_adapter(&error);

            return;
        }
    };
    let center = mercator_center();
    let unit = squares(center, &[]).unit;
    let points: Vec<f64> = circle_points()
        .into_iter()
        .flat_map(|(east, north)| [center.x + east * unit, center.y - north * unit])
        .collect();
    let feature: Vec<u32> = (0..35).collect();
    let style: Vec<f32> = (0..35).flat_map(circle_style).collect();
    let id = engine.add_circles(&points, &feature, 35).expect("a circle layer");

    engine.set_feature_style(id, &style, None);
    set_camera(&mut engine, CENTER.0, CENTER.1, 15.6, 55.0, 20.0);
    draw_loaded(&mut engine);

    let frame = engine.read_frame().expect("a headless frame read back");

    compare("circles", &frame);
}

/// The CPU time of a frame (`render`: the scene prepared and encoded) and its whole time until the GPU is done, the
/// median of `TIMED_FRAMES` (ms), the camera turned a little each frame (a still map draws none)
fn frame_times(engine: &mut WgpuMap, bearing: f64) -> (f64, f64) {
    let mut times: Vec<(f64, f64)> = (0..2 * TIMED_FRAMES)
        .map(|k| {
            let turn = if k % 2 == 0 { 0.0 } else { 0.001 };

            set_camera(engine, CENTER.0, CENTER.1, 15.6, 55.0, bearing + turn);

            let start = std::time::Instant::now();

            engine.render();

            let cpu = start.elapsed();

            engine.backend.finish().expect("the GPU");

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
/// depth, the night and the lights) timed on wgpu natively: `cargo test --release -p isard-native --test wgpu --
/// --ignored --nocapture frame_time`; Metal's `frame_time` times the same frame
#[test]
#[ignore = "a timing, run on a quiet machine"]
fn frame_time() {
    let mut engine = match WgpuMap::headless(Rc::new(|| {})) {
        Ok(engine) => engine,
        Err(error) => {
            no_adapter(&error);

            return;
        }
    };

    serve(Rc::new(Server));
    engine.add_raster(TILES.to_owned(), Some(0), Some(19), 1.0, 1.0, None, None, None, None);
    add_vector_blocks(&mut engine);
    engine.set_sun(f64::NAN, f64::NAN, 0.0, 0.9);
    set_camera(&mut engine, CENTER.0, CENTER.1, 15.6, 55.0, 20.0);
    draw_loaded(&mut engine);

    let (cpu, whole) = frame_times(&mut engine, 20.0);

    // What it drew: its picture of the frame at the bearing of `vector_blocks`
    set_camera(&mut engine, CENTER.0, CENTER.1, 15.6, 55.0, 20.0);
    engine.render();
    compare(
        "vector-blocks-at-night",
        &engine.read_frame().expect("a headless frame read back"),
    );

    let _ = writeln!(
        std::io::stdout(),
        "wgpu ({}): vector blocks at night (the picture vector_blocks' at night), CPU {cpu:.2} ms, whole frame \
         {whole:.2} ms (median of {TIMED_FRAMES})",
        engine.backend.name()
    );
}

/// The burst of compositions of `raster_layers_to_the_horizon`'s view: every page composed again in one frame (a
/// layer's opacity changed: as when a tile arrives over many pages at once, or an opacity slider drags), timed against
/// the same frame at rest (nothing composed), on wgpu natively: `cargo test --release -p isard-native --test wgpu --
/// --ignored --nocapture composition_burst_time`
#[test]
#[ignore = "a timing, run on a quiet machine"]
fn composition_burst_time() {
    let mut engine = match WgpuMap::headless(Rc::new(|| {})) {
        Ok(engine) => engine,
        Err(error) => {
            no_adapter(&error);

            return;
        }
    };

    serve(Rc::new(Server));
    set_hill(&mut engine);

    let ids: Vec<u32> = [(19, 1.0, 1.0), (8, 0.6, 0.0), (12, 0.5, 1.0), (5, 0.4, 0.5)]
        .iter()
        .map(|&(max_z, opacity, saturation)| {
            engine.add_raster(
                TILES.to_owned(),
                Some(0),
                Some(max_z),
                opacity,
                saturation,
                None,
                None,
                None,
                None,
            )
        })
        .collect();

    engine.set_max_pitch(85.0);
    set_camera(&mut engine, CENTER.0, CENTER.1, 12.0, 85.0, 30.0);
    draw_loaded(&mut engine);

    let mut time = |recompose: bool| {
        let mut times: Vec<(f64, f64)> = (0..2 * TIMED_FRAMES)
            .map(|k| {
                let opacity = if recompose && k % 2 == 1 { 0.55 } else { 0.5 };

                engine.set_raster_style(ids[2], opacity, 1.0);
                set_camera(
                    &mut engine,
                    CENTER.0,
                    CENTER.1,
                    12.0,
                    85.0,
                    30.0 + 0.001 * (k % 2) as f64,
                );

                let start = std::time::Instant::now();

                engine.render();

                let cpu = start.elapsed();

                engine.backend.finish().expect("the GPU");

                (cpu.as_secs_f64() * 1000.0, start.elapsed().as_secs_f64() * 1000.0)
            })
            .skip(TIMED_FRAMES)
            .collect();

        times.sort_by(|a, b| a.0.total_cmp(&b.0));

        let cpu = times[times.len() / 2].0;

        times.sort_by(|a, b| a.1.total_cmp(&b.1));

        (cpu, times[times.len() / 2].1)
    };
    let (rest_cpu, rest_whole) = time(false);
    let (burst_cpu, burst_whole) = time(true);

    let _ = writeln!(
        std::io::stdout(),
        "wgpu ({}): four raster layers to the horizon, at rest CPU {rest_cpu:.2} ms, whole frame {rest_whole:.2} ms; \
         every page composed again CPU {burst_cpu:.2} ms, whole frame {burst_whole:.2} ms (medians of {TIMED_FRAMES})",
        engine.backend.name()
    );
}

/// `vector_lines`' style (a basemap's, `basic`'s): a fill, an opaque line, a translucent one, each pixel of which is
/// blended once
const LINE_SUBLAYERS: [u8; 3] = [0, 1, 1];

/// Vector tile layer `id`'s style: the style layers `layers` (JSON text), its tiles from nowhere
fn set_vector_style(engine: &mut WgpuMap, id: u32, layers: &str) {
    let layer = VectorTileLayer::new(layers, &[], ("t/{z}/{x}/{y}", 14), RoofMode::Data).expect("a style");

    set_vector_tile_layer(engine, id, layer).expect("its style");
}

/// New styles of tile `key` of vector tile layer `id`'s features, as a restyle task gives them back: the tile takes
/// them before its upload if it waits for it, else at the next frame's upload
fn set_vector_tile_styles(engine: &mut WgpuMap, id: u32, key: u32, styles: &[f32], places: &[f32]) {
    let packed = isard_layers::vector_tiles::task::pack_styles(styles);

    assert!(
        engine
            .vector_tile_arrived(id, key, packed.into(), places.to_vec())
            .expect("its styles")
    );
}

/// Style layers drawing `kinds` (0 fill, 1 line with round caps and joins, 2 fill-extrusion), as JSON, in the colors
/// their tiles' features have
fn style_layers(kinds: &[u8]) -> String {
    let layers: Vec<String> = kinds
        .iter()
        .enumerate()
        .map(|(i, kind)| match kind {
            1 => format!(r#"{{"id":"{i}","type":"line","layout":{{"line-cap":"round","line-join":"round"}},"paint":{{"line-color":["get","color"]}}}}"#),
            2 => format!(r#"{{"id":"{i}","type":"fill-extrusion","paint":{{"fill-extrusion-color":["get","color"]}}}}"#),
            _ => format!(r#"{{"id":"{i}","type":"fill","paint":{{"fill-color":["get","color"]}}}}"#),
        })
        .collect();

    format!("[{}]", layers.join(","))
}

/// A tile's polygons: points, ring starts, polygon starts, features, each sublayer's first polygon
type TilePolygons<'a> = (&'a [f64], &'a [u32], &'a [u32], &'a [u32], &'a [u32]);

/// Tile `key` of vector tile layer `id` installed as the workers make it: its polygons (points, ring starts,
/// polygon starts, features, each sublayer's first polygon) and its lines (points, line starts, features, each
/// sublayer's first line) made ready for the GPU, flat (`vector_tiles::tessellate`, the polygons of the extrusion
/// sublayers among `kinds` raised into blocks), packed and given to `vectorTileArrived`
fn set_vector_tile(
    engine: &mut WgpuMap,
    (id, key): (u32, u32),
    kinds: &[u8],
    (points, ring_start, polygon_start, feature, fill_start): TilePolygons,
    (line_points, line_first, line_feature, line_start): (&[f64], &[u32], &[u32], &[u32]),
    feature_sublayer: &[u16],
    roof_metres: f64,
) {
    let mercator = isard_graphic_engine::scene::points(points);
    let raised: Vec<bool> = kinds.iter().map(|&k| k == 2).collect();
    let fills = vector_tiles::TileFills {
        polygons: Polygons {
            points: &mercator,
            ring_start,
            polygon_start,
        },
        feature,
        start: fill_start,
        raised: &raised,
        tile: None,
        roofs: Roofs {
            metres: roof_metres,
            ..Roofs::default()
        },
    };
    let lines = vector_tiles::TileLines {
        lines: Polylines {
            points: line_points,
            start: line_first,
            feature: line_feature,
        },
        start: line_start,
    };
    let mesh = vector_tiles::tessellate(&fills, &lines);
    let pairs = |ranges: &[(u32, u32)]| ranges.iter().flat_map(|&(a, b)| [a, b]).collect::<Vec<_>>();
    let fill_ranges = pairs(&mesh.fill_ranges);

    let packed = isard_layers::vector_tiles::task::Packed {
        restyled: false,
        labels_later: false,
        styles: &[],
        features: &[],
        sublayer: feature_sublayer,
        fill_points: points,
        ring_start,
        polygon_start,
        fill_feature: feature,
        fill_start,
        circle_points: &[],
        circle_feature: &[],
        circle_start: &[],
        vertices: bytemuck::cast_slice(&mesh.vertices),
        indices: &mesh.indices,
        fill_ranges: &fill_ranges,
        pieces: bytemuck::cast_slice(&mesh.pieces),
        line_table: &mesh.line_table,
        line_ranges: &pairs(&mesh.line_ranges),
        blocks: bytemuck::cast_slice(&mesh.blocks),
        block_indices: &mesh.block_indices,
        block_ranges: &pairs(&mesh.block_ranges),
        bounds: &[mesh.min.x, mesh.min.y, mesh.max.x, mesh.max.y],
        layer_names: &[],
        layer_name_lengths: &[],
        label_layers: &[],
        label_anchors: &[],
        label_boxes: &[],
        label_styles: &[],
        label_quads: &[],
        label_paths: &[],
        label_fonts: &[],
        label_ranks: &[],
        label_glyphs: &[],
        label_bitmaps: &[],
        label_icons: &[],
        label_icon_names: &[],
        source: Some(&[]),
    };

    // Its styles come after it (`set_vector_tile_styles`), before the frame that uploads it
    assert!(
        engine
            .vector_tile_arrived(id, key, packed.write().into(), Vec::new())
            .expect("a vector tile")
    );
}

/// The nodes vector tile layer `id` (its style set) asks for once the camera is at `zoom`, `pitch` and `bearing` over
/// `CENTER`, in order: its source's levels 0 to 18 streamed, its tasks held by the test (none run), frames drawn until
/// it asks. A test's tile given for one of them is drawn as the page's would be, its place its own
fn asked_vector_tiles(engine: &mut WgpuMap, id: u32, (zoom, pitch, bearing): (f64, f64, f64)) -> (HeldTasks, Vec<u32>) {
    let tasks = HeldTasks::default();

    set_camera(engine, CENTER.0, CENTER.1, zoom, pitch, bearing);
    engine.vector_tiles().0.set_tasks(id, Box::new(tasks.clone()));
    engine.set_vector_tile_loading(id, 18, f64::INFINITY);

    let start = std::time::Instant::now();

    while tasks.started.borrow().is_empty() && start.elapsed().as_secs_f64() < 5.0 {
        std::thread::sleep(std::time::Duration::from_millis(10));
        run_tasks();
        engine.render();
    }

    let mut nodes: Vec<u32> = tasks.started.borrow_mut().drain(..).map(|t| t.id).collect();

    nodes.sort_unstable();

    (tasks, nodes)
}

/// Answers each of `nodes` with a tile holding nothing, as a server's empty tile: the nodes a test asked for but gives
/// no tile of its own, so that the layer is not left waiting on them
fn give_empty_tiles(engine: &mut WgpuMap, id: u32, nodes: &[u32]) {
    for &node in nodes {
        add_vector_tile(engine, (id, node), mercator_center(), &[]);
    }
}

/// A pan alone moves a vector tile layer's selection: the view's matrix is of its local frame, around its center, the
/// same for every center at a zoom, pitch and bearing; the tiles that enter the view are asked for
#[test]
fn vector_tiles_follow_a_pan() {
    let mut engine = match WgpuMap::headless(Rc::new(|| {})) {
        Ok(engine) => engine,
        Err(error) => {
            no_adapter(&error);

            return;
        }
    };
    let id = engine.add_vector_tiles();

    set_vector_style(&mut engine, id, &style_layers(&[0]));

    let (tasks, nodes) = asked_vector_tiles(&mut engine, id, (15.6, 55.0, 20.0));

    assert!(!nodes.is_empty(), "no tile asked at the first view");
    give_empty_tiles(&mut engine, id, &nodes);

    // The arrivals traverse once more, then the view is still
    for _ in 0..3 {
        run_tasks();
        engine.render();
    }

    tasks.started.borrow_mut().clear();

    // Several screens east, the same zoom, pitch and bearing
    set_camera(&mut engine, CENTER.0 + 0.02, CENTER.1, 15.6, 55.0, 20.0);

    let start = std::time::Instant::now();

    while tasks.started.borrow().is_empty() && start.elapsed().as_secs_f64() < 2.0 {
        std::thread::sleep(std::time::Duration::from_millis(10));
        run_tasks();
        engine.render();
    }

    let entered = tasks.started.borrow().iter().filter(|t| !nodes.contains(&t.id)).count();

    assert!(entered > 0, "the tiles entered the view after a pan were not asked for");
}

/// `vector_lines`' fill under the lines
const LINES_GROUND: [Square; 1] = [((0.0, 0.0), 400.0, 0.0, [0.35, 0.5, 0.3, 1.0])];

/// A layer of `vector_lines`' style, its one tile: the fill, then the lines (their features after the fill's); its id
fn add_vector_lines(engine: &mut WgpuMap) -> u32 {
    let id = engine.add_vector_tiles();
    let center = mercator_center();
    let fill = squares(center, &LINES_GROUND);
    let line_points: Vec<f64> = LINES
        .iter()
        .flat_map(|(_, points, ..)| points.iter())
        .flat_map(|&(east, north)| [center.x + east * fill.unit, center.y - north * fill.unit])
        .collect();
    let line_first: Vec<u32> = std::iter::once(0)
        .chain(LINES.iter().scan(0, |end, (_, points, ..)| {
            *end += points.len() as u32;
            Some(*end)
        }))
        .collect();
    let line_feature: Vec<u32> = (1..=LINES.len() as u32).collect();
    let feature_sublayer: Vec<u16> = std::iter::once(0).chain(LINES.iter().map(|&(s, ..)| s)).collect();
    let styles = vector_tile_styles(
        LINES_GROUND
            .iter()
            .map(|&(.., color)| vector_fill(color))
            .chain(LINES.iter().map(|&(_, _, width, color)| vector_line(color, width))),
    );

    set_vector_style(engine, id, &style_layers(&LINE_SUBLAYERS));

    let nodes = asked_vector_tiles(engine, id, (15.6, 55.0, 20.0)).1;
    let node = nodes[0];

    give_empty_tiles(engine, id, &nodes[1..]);

    set_vector_tile(
        engine,
        (id, node),
        &LINE_SUBLAYERS,
        (
            &fill.points,
            &fill.ring_start,
            &fill.polygon_start,
            &fill.feature,
            &[0, 1, 1, 1],
        ),
        (&line_points, &line_first, &line_feature, &[0, 0, 1, 2]),
        &feature_sublayer,
        1.0 / fill.unit,
    );
    set_vector_tile_styles(engine, id, node, &styles.to_floats(), &[]);

    id
}

/// A vector style of `VECTOR_STYLE_SUBLAYERS` fills and lines (a plan's: `closed-network`'s has about a hundred) drawn
/// into the ground's pages, timed on wgpu natively: a frame of a turn at a zoom (no page drawn again: what the layer
/// costs each frame), then a frame of a level change (every page drawn again). `cargo test --release -p isard-native
/// --test wgpu -- --ignored --nocapture vector_style_frame_time`
#[test]
#[ignore = "a timing, run on a quiet machine"]
fn vector_style_frame_time() {
    const VECTOR_STYLE_SUBLAYERS: usize = 120;

    let mut engine = match WgpuMap::headless(Rc::new(|| {})) {
        Ok(engine) => engine,
        Err(error) => {
            no_adapter(&error);

            return;
        }
    };
    let kinds: Vec<u8> = (0..VECTOR_STYLE_SUBLAYERS).map(|s| u8::from(s % 2 == 1)).collect();
    let id = engine.add_vector_tiles();
    let center = mercator_center();
    let fill = squares(center, &LINES_GROUND);
    let line_points: Vec<f64> = LINES[0]
        .1
        .iter()
        .flat_map(|&(east, north)| [center.x + east * fill.unit, center.y - north * fill.unit])
        .collect();
    let styles = vector_tile_styles([vector_fill(LINES_GROUND[0].3), vector_line(LINES[0].3, LINES[0].2)]);
    // The fill in the first sublayer, the line in the second, nothing in the others
    let fill_start: Vec<u32> = std::iter::once(0).chain(kinds.iter().map(|_| 1)).collect();
    let line_start: Vec<u32> = [0, 0].into_iter().chain(kinds.iter().skip(1).map(|_| 1)).collect();

    set_vector_style(&mut engine, id, &style_layers(&kinds));

    let nodes = asked_vector_tiles(&mut engine, id, (15.6, 55.0, 20.0)).1;

    for &node in &nodes {
        set_vector_tile(
            &mut engine,
            (id, node),
            &kinds,
            (
                &fill.points,
                &fill.ring_start,
                &fill.polygon_start,
                &fill.feature,
                &fill_start,
            ),
            (&line_points, &[0, LINES[0].1.len() as u32], &[1], &line_start),
            &[0, 1],
            1.0 / fill.unit,
        );
        set_vector_tile_styles(&mut engine, id, node, &styles.to_floats(), &[]);
    }
    draw_loaded(&mut engine);

    let (turn_cpu, turn_whole) = frame_times(&mut engine, 20.0);
    let mut zooms: Vec<(f64, f64)> = (0..2 * TIMED_FRAMES)
        .map(|k| {
            // Either side of a level's middle: the pages' level changes each frame
            let zoom = if k % 2 == 0 { 15.6 } else { 15.4 };

            set_camera(&mut engine, CENTER.0, CENTER.1, zoom, 55.0, 20.0);

            let start = std::time::Instant::now();

            engine.render();

            let cpu = start.elapsed();

            engine.backend.finish().expect("the GPU");

            (cpu.as_secs_f64() * 1000.0, start.elapsed().as_secs_f64() * 1000.0)
        })
        .skip(TIMED_FRAMES)
        .collect();

    zooms.sort_by(|a, b| a.0.total_cmp(&b.0));

    let zoom_cpu = zooms[zooms.len() / 2].0;

    zooms.sort_by(|a, b| a.1.total_cmp(&b.1));

    let _ = writeln!(
        std::io::stdout(),
        "wgpu ({}): a vector style of {VECTOR_STYLE_SUBLAYERS} sublayers over {} tiles, a turn CPU {turn_cpu:.3} ms, \
         whole frame {turn_whole:.2} ms; a level change CPU {zoom_cpu:.3} ms, whole frame {:.2} ms (medians of \
         {TIMED_FRAMES})",
        engine.backend.name(),
        nodes.len(),
        zooms[zooms.len() / 2].1
    );
}

/// A basemap's lines (`basic`'s, without its labels): a vector style's fill, an opaque road and a translucent line
/// crossing itself, each pixel of it blended once, tilted: the picture Metal draws the same layer to (its test
/// `vector_lines`, from the scene's vector layer)
#[test]
fn vector_lines() {
    let mut engine = match WgpuMap::headless(Rc::new(|| {})) {
        Ok(engine) => engine,
        Err(error) => {
            no_adapter(&error);

            return;
        }
    };

    add_vector_lines(&mut engine);
    draw_loaded(&mut engine);

    let frame = engine.read_frame().expect("a headless frame read back");

    compare("vector-lines", &frame);
}

/// `vector_lines`' style over the hill's relief and a raster (its view): the fill, the opaque road and the translucent
/// line crossing itself, each pixel of it blended once, drawn into the ground's composed pages (`renderer::ground_pages`)
/// and following the ground with them: a line is as wide on the ground all along
#[test]
fn vector_lines_over_relief() {
    let mut engine = match WgpuMap::headless(Rc::new(|| {})) {
        Ok(engine) => engine,
        Err(error) => {
            no_adapter(&error);

            return;
        }
    };

    serve(Rc::new(Server));
    set_hill(&mut engine);
    engine.add_raster(TILES.to_owned(), Some(0), Some(19), 1.0, 1.0, None, None, None, None);
    add_vector_lines(&mut engine);
    draw_loaded(&mut engine);

    let frame = engine.read_frame().expect("a headless frame read back");

    compare("vector-lines-over-relief", &frame);
}

/// A vector style's fill over the hill's relief (`fills_over_relief`'s view): two squares of their own colors, the
/// second over the first, drawn into the ground's composed pages. Against the picture recorded before (each pixel's
/// color found off the frame from the ground point under it), 1.1 % of the pixels differ, all along the squares'
/// edges: an edge is now as sharp as a page's texel laid on the ground (512 a ground tile), no more exact to the
/// screen's pixel
#[test]
fn vector_fills_over_relief() {
    let mut engine = match WgpuMap::headless(Rc::new(|| {})) {
        Ok(engine) => engine,
        Err(error) => {
            no_adapter(&error);

            return;
        }
    };

    serve(Rc::new(Server));
    set_hill(&mut engine);
    engine.add_raster(TILES.to_owned(), Some(0), Some(19), 1.0, 1.0, None, None, None, None);

    let id = engine.add_vector_tiles();
    let shapes = [
        ((-3000.0, 2000.0), 16000.0, 0.0, [0.95, 0.6, 0.1, 1.0]),
        ((5000.0, -4000.0), 14000.0, 0.0, [0.1, 0.4, 0.9, 1.0]),
    ];
    let fill = squares(mercator_center(), &shapes);

    set_vector_style(&mut engine, id, &style_layers(&[0]));

    let nodes = asked_vector_tiles(&mut engine, id, (10.0, 70.0, 30.0)).1;
    let node = nodes[0];

    give_empty_tiles(&mut engine, id, &nodes[1..]);

    set_vector_tile(
        &mut engine,
        (id, node),
        &[0],
        (
            &fill.points,
            &fill.ring_start,
            &fill.polygon_start,
            &fill.feature,
            &[0, 2],
        ),
        (&[], &[0], &[], &[0, 0]),
        &[0, 0],
        1.0 / fill.unit,
    );
    set_vector_tile_styles(
        &mut engine,
        id,
        node,
        &vector_tile_styles(shapes.iter().map(|&(.., color)| vector_fill(color))).to_floats(),
        &[],
    );
    draw_loaded(&mut engine);

    let frame = engine.read_frame().expect("a headless frame read back");

    compare("vector-fills-over-relief", &frame);
}

/// A street of a vector style over the hill's relief, close to the ground and tilted (a view at the deepest zoom): one
/// piece 600 metres long through the center, north to south, passing under the camera. Its part in front of the eye is
/// drawn down to the bottom of the frame, not the whole piece left out because its southern end lies behind the eye
#[test]
fn vector_line_under_the_camera() {
    let mut engine = match WgpuMap::headless(Rc::new(|| {})) {
        Ok(engine) => engine,
        Err(error) => {
            no_adapter(&error);

            return;
        }
    };

    set_hill(&mut engine);

    let id = engine.add_vector_tiles();
    let center = mercator_center();
    let unit = squares(center, &[]).unit;
    let street = [center.x, center.y - 300.0 * unit, center.x, center.y + 300.0 * unit];
    let styles = vector_tile_styles([vector_line([1.0, 0.0, 0.0, 1.0], 24.0)]);

    // An opaque line sublayer, its one feature
    set_vector_style(&mut engine, id, &style_layers(&[1]));

    let nodes = asked_vector_tiles(&mut engine, id, (20.0, 60.0, 0.0)).1;
    let node = nodes[0];

    give_empty_tiles(&mut engine, id, &nodes[1..]);

    set_vector_tile(
        &mut engine,
        (id, node),
        &[1],
        (&[], &[0], &[0], &[], &[0, 0]),
        (&street, &[0, 2], &[0], &[0, 1]),
        &[0],
        1.0 / unit,
    );
    set_vector_tile_styles(&mut engine, id, node, &styles.to_floats(), &[]);
    draw_loaded(&mut engine);

    let frame = engine.read_frame().expect("a headless frame read back");
    let red = |y: u32| {
        let i = ((y * WIDTH + WIDTH / 2) * 4) as usize;
        let p = &frame.pixels()[i..i + 4];

        p[0] > 200 && p[1] < 60 && p[2] < 60
    };

    assert!(red(HEIGHT / 2), "the street at the center of the frame");
    assert!(
        red(HEIGHT - 4),
        "the street at the bottom of the frame, under the camera"
    );
}

/// A network's edge close to the ground and tilted, passing under the camera, over the plane and over the hill's relief:
/// its part in front of the eye is drawn down to the bottom of the frame, as a vector style's line
/// (`vector_line_under_the_camera`)
#[test]
fn network_edge_under_the_camera() {
    let mut engine = match WgpuMap::headless(Rc::new(|| {})) {
        Ok(engine) => engine,
        Err(error) => {
            no_adapter(&error);

            return;
        }
    };
    let center = mercator_center();
    let unit = squares(center, &[]).unit;
    let ends = [center.x, center.y - 300.0 * unit, center.x, center.y + 300.0 * unit];
    let network = engine.add_network_at(&ends, &[0, 1], None).expect("a network");
    let mut style = network_style(24.0, (0.0, 0.0), 720.0);

    style.unreached_color = "rgb(255, 0, 0)".to_owned();
    engine.style_network(network, &style);
    engine.set_network_values(network, Some(&[-1.0, -1.0]));

    for relief in [false, true] {
        if relief {
            set_hill(&mut engine);
        }
        set_camera(&mut engine, CENTER.0, CENTER.1, 20.0, 60.0, 0.0);
        draw_loaded(&mut engine);

        let frame = engine.read_frame().expect("a headless frame read back");

        for y in [HEIGHT / 2, HEIGHT - 4] {
            let i = ((y * WIDTH + WIDTH / 2) * 4) as usize;
            let p = &frame.pixels()[i..i + 4];

            assert!(
                p[0] > 200 && p[1] < 60 && p[2] < 60,
                "the edge at row {y}, relief {relief}: {p:?}"
            );
        }
    }
}

/// With a swipe, a pick finds a layer only on the side of the line it shows on: those drawn in the picking pass (its
/// columns), and a fill layer, found on the ground without a pass. The volumes and the fills show on the left of the
/// middle, the lines and circles on its right; what shows answers as without the swipe
#[test]
fn a_pick_finds_a_layer_only_on_its_side_of_the_swipe() {
    let mut engine = match WgpuMap::headless(Rc::new(|| {})) {
        Ok(engine) => engine,
        Err(error) => {
            no_adapter(&error);

            return;
        }
    };
    let ids = add_picked_layers(&mut engine);
    let middle = f64::from(WIDTH / 2);
    // Its line at the middle: a point beside it is left out, a pick's own pixel lying on one side or the other
    let side = |x: f64| (x - middle).abs() > 2.0;

    set_camera(&mut engine, CENTER.0, CENTER.1, 15.6, 55.0, 20.0);
    draw_loaded(&mut engine);

    let everywhere = pick_all(&mut engine, &ids, 0.0);

    engine.set_swipe(middle, false, &ids[..1], &ids[1..]);
    draw_loaded(&mut engine);

    let swiped = pick_all(&mut engine, &ids, 0.0);
    // Hidden layers that answered without the swipe, on the left and on the right
    let mut hidden = [0, 0];

    for (&((x, y), before), &(_, after)) in everywhere.iter().zip(&swiped) {
        let left = f64::from(x) < middle;
        let shows = |place: u32| (place == 0) == left;

        if !side(f64::from(x)) {
            continue;
        }
        if let Some((place, _)) = after {
            assert!(shows(place), "at {x}, {y}: layer {place} on the side it is hidden on");
        }
        match before {
            Some((place, _)) if shows(place) => assert_eq!(after, before, "at {x}, {y}"),
            Some(_) => hidden[usize::from(!left)] += 1,
            None => assert_eq!(after, None, "at {x}, {y}"),
        }
    }
    assert!(
        hidden.iter().all(|&count| count > 0),
        "layers hidden by the swipe on both sides: {hidden:?}"
    );

    // A square 2 km wide over the whole frame's ground, found by its rings under the point
    let center = mercator_center();
    let unit = squares(center, &[]).unit;
    let (points, ring_start, polygon_start) = fill_geometry(
        center,
        unit * 1000.0,
        &[&[&[(-20.0, -20.0), (20.0, -20.0), (20.0, 20.0), (-20.0, 20.0)]]],
    );
    let fills = engine
        .add_fills(&points, &ring_start, &polygon_start, &[0], 1)
        .expect("a fill layer");

    engine.set_feature_style(fills, &fill_style([0.95, 0.6, 0.1, 1.0]), None);
    engine.set_swipe(middle, false, &[fills], &ids);
    draw_loaded(&mut engine);

    let mut fill_at = |x: f64| {
        let id = engine.request_pick(x, f64::from(HEIGHT) - 20.0, Some(0.0), Some(Box::from([fills])));

        pick_answer(&mut engine, id).hit.map(|hit| hit.layer)
    };

    assert_eq!(fill_at(middle - 100.0), Some(fills));
    assert_eq!(fill_at(middle + 100.0), None);
}

/// A vector tile's feature picked names its tile and its index there, as the frame the picking pass was drawn with
/// numbered them: a tile ordered before it that arrives between the request and its answer (the layer numbering its
/// features tile after tile) shifts nothing. The page once numbered them again at the answer, and named another
/// feature
#[test]
fn a_vector_pick_keeps_its_tile_when_another_arrives_before_the_answer() {
    let mut engine = match WgpuMap::headless(Rc::new(|| {})) {
        Ok(engine) => engine,
        Err(error) => {
            no_adapter(&error);

            return;
        }
    };
    let id = engine.add_vector_tiles();
    let center = mercator_center();
    let unit = squares(center, &[]).unit;
    let street = [center.x, center.y - 300.0 * unit, center.x, center.y + 300.0 * unit];
    let far = [
        center.x + 5000.0 * unit,
        center.y,
        center.x + 5100.0 * unit,
        center.y,
        center.x + 5200.0 * unit,
        center.y,
        center.x + 5300.0 * unit,
        center.y,
    ];
    let red = vector_line([1.0, 0.0, 0.0, 1.0], 24.0);

    // The street alone, in tile 1
    set_vector_style(&mut engine, id, &style_layers(&[1]));

    let nodes = asked_vector_tiles(&mut engine, id, (17.0, 0.0, 0.0)).1;

    give_empty_tiles(&mut engine, id, &nodes[2..]);

    set_vector_tile(
        &mut engine,
        (id, nodes[1]),
        &[1],
        (&[], &[0], &[0], &[], &[0, 0]),
        (&street, &[0, 2], &[0], &[0, 1]),
        &[0],
        1.0 / unit,
    );
    set_vector_tile_styles(&mut engine, id, nodes[1], &vector_tile_styles([red]).to_floats(), &[]);
    // Tile 0 is still on its way: frames until tile 1 is drawn (its task runs on a thread, so the frame it lands in
    // depends on the machine), not until the layer is loaded
    let tile_1 = Some(Hit {
        layer: id,
        node: Some(nodes[1]),
        index: 0,
    });
    let start = std::time::Instant::now();
    let mut drawn = false;

    while !drawn && start.elapsed().as_secs_f64() < ANSWER_SECONDS {
        run_tasks();

        let probe = engine.request_pick(f64::from(WIDTH) / 2.0, f64::from(HEIGHT) / 2.0, Some(3.0), None);

        drawn = pick_answer(&mut engine, probe).hit == tile_1;
    }

    assert!(drawn, "tile 1 drawn");

    let pick = engine.request_pick(f64::from(WIDTH) / 2.0, f64::from(HEIGHT) / 2.0, Some(3.0), None);

    // Tile 0, ordered before it, arrives with two features before the answer
    set_vector_tile(
        &mut engine,
        (id, nodes[0]),
        &[1],
        (&[], &[0], &[0], &[], &[0, 0]),
        (&far, &[0, 2, 4], &[0, 1], &[0, 2]),
        &[0, 0],
        1.0 / unit,
    );
    set_vector_tile_styles(
        &mut engine,
        id,
        nodes[0],
        &vector_tile_styles([red, red]).to_floats(),
        &[],
    );

    let answer = pick_answer(&mut engine, pick);

    assert_eq!(answer.hit, tile_1);

    // A backdrop (the map's basemap, a vector archive) is not picked: neither its lines by the picking pass nor its
    // fills on the CPU
    engine.set_vector_layer_pickable(id, false);

    let pick = engine.request_pick(f64::from(WIDTH) / 2.0, f64::from(HEIGHT) / 2.0, Some(3.0), None);
    let answer = pick_answer(&mut engine, pick);

    assert_eq!(answer.hit, None);
}

/// A pick at a point with no radius answers what the frame draws there, no more: a street of a vector style 4 pixels
/// wide through the center, north to south, drawn into the ground's pages, picked across it pixel after pixel. The
/// picking pass once drew lines 8 pixels wider than the frame, and a point 4 pixels beside a thin river picked it
#[test]
fn a_vector_line_is_picked_where_it_is_drawn() {
    let mut engine = match WgpuMap::headless(Rc::new(|| {})) {
        Ok(engine) => engine,
        Err(error) => {
            no_adapter(&error);

            return;
        }
    };
    let id = engine.add_vector_tiles();
    let center = mercator_center();
    let unit = squares(center, &[]).unit;
    let street = [center.x, center.y - 300.0 * unit, center.x, center.y + 300.0 * unit];

    set_vector_style(&mut engine, id, &style_layers(&[1]));

    let nodes = asked_vector_tiles(&mut engine, id, (17.0, 0.0, 0.0)).1;

    give_empty_tiles(&mut engine, id, &nodes[1..]);
    set_vector_tile(
        &mut engine,
        (id, nodes[0]),
        &[1],
        (&[], &[0], &[0], &[], &[0, 0]),
        (&street, &[0, 2], &[0], &[0, 1]),
        &[0],
        1.0 / unit,
    );
    set_vector_tile_styles(
        &mut engine,
        id,
        nodes[0],
        &vector_tile_styles([vector_line([1.0, 0.0, 0.0, 1.0], 4.0)]).to_floats(),
        &[],
    );
    draw_loaded(&mut engine);

    let frame = engine.read_frame().expect("a headless frame read back");
    let (x0, y) = (WIDTH / 2, HEIGHT / 2);
    let pixel = |x: u32| {
        let i = ((y * WIDTH + x) * 4) as usize;

        [frame.pixels()[i], frame.pixels()[i + 1], frame.pixels()[i + 2]]
    };
    let background = pixel(x0 - 40);
    // Drawn at a pixel: half the line's red over the background at least (its antialiased edge's middle)
    let drawn = |x: u32| {
        let (red, under) = (f32::from(pixel(x)[0]), f32::from(background[0]));
        let (green, under_green) = (f32::from(pixel(x)[1]), f32::from(background[1]));

        red - under >= 0.4 * (255.0 - under) || under_green - green >= 0.4 * under_green
    };
    let picked: Vec<(u32, bool)> = (x0 - 12..=x0 + 12)
        .map(|x| {
            let pick = engine.request_pick(f64::from(x) + 0.5, f64::from(y) + 0.5, Some(0.0), None);
            let answer = pick_answer(&mut engine, pick);

            (x, answer.hit.is_some_and(|hit| hit.layer == id))
        })
        .collect();

    assert!(drawn(x0), "the street drawn at the center");
    assert!(
        picked.iter().any(|&(x, hit)| x == x0 && hit),
        "the street picked at the center"
    );
    for (x, hit) in picked {
        assert!(
            !hit || drawn(x),
            "picked {} pixels from the street's middle, where nothing is drawn",
            i64::from(x) - i64::from(x0)
        );
    }
}

/// The page's effects over the frame: `blocks_alone`'s blocks, greyed, then warmed by the scene's depth (`EFFECTS`):
/// the picture Metal draws from the scene's effects too
#[test]
fn blocks_with_effects() {
    let mut engine = match WgpuMap::headless(Rc::new(|| {})) {
        Ok(engine) => engine,
        Err(error) => {
            no_adapter(&error);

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
    set_camera(&mut engine, CENTER.0, CENTER.1, 15.6, 55.0, 20.0);
    draw_loaded(&mut engine);

    let frame = engine.read_frame().expect("a headless frame read back");

    compare("blocks-with-effects", &frame);
}

/// Images in the scene over `blocks_alone`'s blocks (`isard_graphic_engine::renderer::projections`): a photo laid on a
/// quad leaning back west of them, one thrown from a camera south of them (its depth of the blocks drawn from there),
/// a 360° panorama in a street between them, seen from above: the picture Metal draws the same lists to (its
/// test `projections`)
#[test]
fn projections() {
    let mut engine = match WgpuMap::headless(Rc::new(|| {})) {
        Ok(engine) => engine,
        Err(error) => {
            no_adapter(&error);

            return;
        }
    };
    let center = mercator_center();
    let [quad_picture, projector_picture, panorama_picture] =
        projections_pictures().map(|(width, height, pixels)| Image::new(width, height, pixels).expect("a picture"));

    add_blocks(&mut engine, center, &blocks_grid(), 30.0);
    add_blocks(&mut engine, center, &TOWER, 40.0);

    let quad = engine.add_scene_image().expect("an image in the scene");
    let corners: Vec<Vec<f64>> = projected_quad().iter().map(|corner| corner.to_vec()).collect();

    engine
        .set_scene_image_place(quad, NewPlace::quad(&corners))
        .expect("its quad");
    engine.set_scene_image_frame(quad, quad_picture.pixels(), quad_picture.dimensions());

    let projector = engine.add_scene_image().expect("an image in the scene");

    engine
        .set_scene_image_place(projector, NewPlace::Camera(Some(projector_camera())))
        .expect("its camera");
    engine.set_scene_image_frame(projector, projector_picture.pixels(), projector_picture.dimensions());

    let (place, calibration) = panorama_place();

    engine
        .add_panorama(
            (place, &PANORAMA_ROTATION),
            calibration,
            PANORAMA_RADIUS,
            &panorama_picture,
        )
        .expect("a panorama");
    set_camera(&mut engine, CENTER.0, CENTER.1, 15.6, 55.0, 20.0);
    draw_loaded(&mut engine);

    let frame = engine.read_frame().expect("a headless frame read back");

    compare("projections", &frame);
}

/// A viewshed over `blocks_alone`'s blocks (`isard_analysis::visibility::viewshed`): an observer above them looking
/// all around, the space it reaches drawn as a haze, another looking north-east within a cone, its edges drawn; what
/// they see tinted green, what the blocks hide from them red: the picture Metal draws the same passes to (its
/// test `viewshed`)
#[test]
fn viewshed() {
    let mut engine = match WgpuMap::headless(Rc::new(|| {})) {
        Ok(engine) => engine,
        Err(error) => {
            no_adapter(&error);

            return;
        }
    };
    let center = mercator_center();

    add_blocks(&mut engine, center, &blocks_grid(), 30.0);
    add_blocks(&mut engine, center, &TOWER, 40.0);
    engine
        .show_viewshed(Some(&viewshed_observers()))
        .expect("two observers");
    set_camera(&mut engine, CENTER.0, CENTER.1, 15.6, 55.0, 20.0);
    draw_loaded(&mut engine);

    let frame = engine.read_frame().expect("a headless frame read back");

    compare("viewshed", &frame);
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
fn squares(center: DVec2, squares: &[Square]) -> Squares {
    let lat = (std::f64::consts::PI * (1.0 - 2.0 * center.y)).sinh().atan();
    let unit = 1.0 / (WORLD_METRES * lat.cos());
    // A closed ring each
    let points = squares
        .iter()
        .flat_map(|&((east, north), side, _, _)| {
            let (x, y) = (center.x + east * unit, center.y - north * unit);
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
fn add_blocks(engine: &mut WgpuMap, center: DVec2, blocks: &[((f64, f64), f64, [f32; 4])], side: f64) -> u32 {
    let blocks: Vec<_> = blocks
        .iter()
        .map(|&(place, height, color)| (place, side, height, color))
        .collect();
    let squares = squares(center, &blocks);
    let id = engine.add_extrusions();

    engine
        .set_extrusion_batch(
            id,
            0,
            &squares.points,
            &squares.ring_start,
            &squares.polygon_start,
            &squares.feature,
            blocks.len(),
        )
        .expect("a batch of blocks");
    engine.set_feature_style(id, &squares.style, None);

    id
}

/// Sublayers of the vector style of `vector_blocks`: a fill, solid blocks, translucent blocks
const VECTOR_SUBLAYERS: [u8; 3] = [0, 2, 2];

/// Tile `key` of vector tile layer `id`: squares round `center` (Mercator) as `squares` takes them, each with its
/// sublayer (`VECTOR_SUBLAYERS`, in their order), raised into blocks in the extrusion sublayers
fn add_vector_tile(engine: &mut WgpuMap, (id, key): (u32, u32), center: DVec2, tile: &[(u16, Square)]) {
    let (sublayer, shapes): (Vec<u16>, Vec<_>) = tile.iter().copied().unzip();
    let squares = squares(center, &shapes);
    // The first polygon of each sublayer, and the end
    let fill_start: Vec<u32> = (0..=VECTOR_SUBLAYERS.len() as u16)
        .map(|s| sublayer.iter().filter(|&&of| of < s).count() as u32)
        .collect();
    let no_line = [0u32; VECTOR_SUBLAYERS.len() + 1];

    set_vector_tile(
        engine,
        (id, key),
        &VECTOR_SUBLAYERS,
        (
            &squares.points,
            &squares.ring_start,
            &squares.polygon_start,
            &squares.feature,
            &fill_start,
        ),
        (&[], &[0], &[], &no_line),
        &sublayer,
        1.0 / squares.unit,
    );

    // The fills of sublayer 0, the blocks of the others
    let styles = vector_tile_styles(tile.iter().map(|&(s, (_, _, height, color))| {
        if s == 0 {
            vector_fill(color)
        } else {
            vector_block(color, height as f32)
        }
    }));

    set_vector_tile_styles(engine, id, key, &styles.to_floats(), &[]);
}

/// A frame whose parts are timed on the GPU (`setGpuTiming`) is drawn in a pass a part and gives the picture of the
/// untimed frame (`blocks_alone`'s); its times name the backdrop, the scene's depth and each of the two layers
#[test]
fn a_timed_frame_draws_the_same_picture() {
    let mut engine = match WgpuMap::headless(Rc::new(|| {})) {
        Ok(engine) => engine,
        Err(error) => {
            no_adapter(&error);

            return;
        }
    };
    let center = mercator_center();

    add_blocks(&mut engine, center, &blocks_grid(), 30.0);
    add_blocks(&mut engine, center, &TOWER, 40.0);
    set_camera(&mut engine, CENTER.0, CENTER.1, 15.6, 55.0, 20.0);
    if !engine.backend.set_measured(true) {
        let _ = writeln!(std::io::stderr(), "skipped: the adapter takes no timestamps");

        return;
    }
    draw_loaded(&mut engine);

    let frame = engine.read_frame().expect("a headless frame read back");

    compare("blocks-alone", &frame);

    // The times come back a few frames later, more on a busy GPU: the last ones are kept, the first may be of a frame
    // that drew the depth apart, to copy what is under the screen's points after the camera moved
    let mut timings = Vec::new();

    for _ in 0..8 {
        engine.backend.finish().expect("the GPU");
        engine.render();

        let latest = engine.backend.measured();

        if !latest.is_empty() {
            timings = latest;
        }
    }

    // After the frame's number, three numbers a part: its kind (a small whole number), its layer's id or -1, its
    // milliseconds
    let kinds: Vec<u32> = timings.iter().skip(1).step_by(3).map(|&kind| kind as u32).collect();
    let count = |kind: u32| kinds.iter().filter(|&&of| of == kind).count();

    assert_eq!(
        (count(0), count(3), count(2)),
        (1, 0, 2),
        "the backdrop, two layers, and no depth apart as nothing reads it: {timings:?}"
    );
}

/// The blocks of `blocks_in_the_sun` alone: no ground, no sun. The picture Metal draws the same layer to (its
/// test `blocks`, from the scene's extrusion layer), compared with this one: two renderers, one scene
#[test]
fn blocks_alone() {
    let mut engine = match WgpuMap::headless(Rc::new(|| {})) {
        Ok(engine) => engine,
        Err(error) => {
            no_adapter(&error);

            return;
        }
    };
    let center = mercator_center();

    add_blocks(&mut engine, center, &blocks_grid(), 30.0);
    add_blocks(&mut engine, center, &TOWER, 40.0);
    set_camera(&mut engine, CENTER.0, CENTER.1, 15.6, 55.0, 20.0);
    draw_loaded(&mut engine);

    let frame = engine.read_frame().expect("a headless frame read back");

    compare("blocks-alone", &frame);

    // Cut by `CITY_CLIP`: the blocks within it cut above 12 metres, the faces it opens filled (`Material::clipped`)
    engine.clip_by(Some(clip_box(CITY_CLIP, Some(TILESET_SECTION))));
    draw_loaded(&mut engine);

    let frame = engine.read_frame().expect("a headless frame read back");

    compare("blocks_clipped", &frame);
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

#[test]
fn blocks_in_the_sun() {
    let mut engine = match WgpuMap::headless(Rc::new(|| {})) {
        Ok(engine) => engine,
        Err(error) => {
            no_adapter(&error);

            return;
        }
    };
    let center = mercator_center();
    serve(Rc::new(Server));
    engine.add_raster(TILES.to_owned(), Some(0), Some(19), 1.0, 1.0, None, None, None, None);

    let solid = add_blocks(&mut engine, center, &blocks_grid(), 30.0);

    add_blocks(&mut engine, center, &TOWER, 40.0);
    engine.set_sun(220.0, 35.0, 0.6, 0.0);
    set_camera(&mut engine, CENTER.0, CENTER.1, 15.6, 55.0, 20.0);
    draw_loaded(&mut engine);

    let frame = engine.read_frame().expect("a headless frame read back");

    compare("blocks-in-the-sun", &frame);

    // The block under the screen's center picked
    let pick = engine.request_pick(f64::from(WIDTH) / 2.0, f64::from(HEIGHT) / 2.0, None, None);
    let answer = pick_answer(&mut engine, pick);

    assert_eq!(answer.hit.map(|hit| hit.layer), Some(solid));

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
    let answer = pick_answer(&mut engine, pick);

    assert_ne!(answer.hit.map(|hit| hit.layer), Some(solid));
}

/// A layer of `vector_blocks`'s style, its two tiles, their walls' windows shown; its id
fn add_vector_blocks(engine: &mut WgpuMap) -> u32 {
    let id = engine.add_vector_tiles();

    set_vector_style(engine, id, &style_layers(&VECTOR_SUBLAYERS));

    let nodes = asked_vector_tiles(engine, id, (15.6, 55.0, 20.0)).1;

    for key in 0..2 {
        add_vector_tile(engine, (id, nodes[key as usize]), mercator_center(), &vector_tile(key));
    }
    give_empty_tiles(engine, id, &nodes[2..]);
    engine.set_facades(id, true);

    id
}

/// Vector tiles arrived together, more than a frame's upload budget installs: the frame asks for the next one, as the
/// page draws a frame only when asked (else the tiles past the budget wait until something else asks for a frame,
/// and the map stops half drawn)
#[test]
fn vector_tiles_past_the_upload_budget_ask_for_a_frame() {
    let asked = Rc::new(std::cell::Cell::new(false));
    let redraw = {
        let asked = asked.clone();

        Rc::new(move || asked.set(true))
    };
    let mut engine = match WgpuMap::headless(redraw) {
        Ok(engine) => engine,
        Err(error) => {
            no_adapter(&error);

            return;
        }
    };
    // No time for uploads: a frame installs its one tile per layer, whatever the machine's speed
    engine.set_loading(isard_graphic_engine::streaming::budgets::LoadingProfile {
        upload_budget_ms: 0.0,
        ..isard_graphic_engine::streaming::budgets::LoadingProfile::IMMEDIATE
    });
    let id = engine.add_vector_tiles();

    set_vector_style(&mut engine, id, &style_layers(&VECTOR_SUBLAYERS));

    let (tasks, nodes) = asked_vector_tiles(&mut engine, id, (15.6, 55.0, 20.0));

    // Each tile asked for answered with one of two full tiles, more of them than a frame installs
    for &node in &nodes {
        add_vector_tile(&mut engine, (id, node), mercator_center(), &vector_tile(node % 2));
    }

    // The page's frame loop: a frame only when one is asked for
    let mut frames = 0;
    let mut loading = true;

    while loading && frames < 1000 {
        asked.set(false);
        run_tasks();
        let started: Vec<u32> = tasks.started.borrow_mut().drain(..).map(|task| task.id).collect();
        for node in started {
            add_vector_tile(&mut engine, (id, node), mercator_center(), &vector_tile(node % 2));
        }
        loading = engine.render();
        frames += 1;
        if loading {
            assert!(asked.get(), "frame {frames}: tiles still waiting, no frame asked for");
        }
    }

    assert!(
        frames > 1,
        "every tile installed in one frame: the test needs more than one tile"
    );
    assert!(!loading, "still loading after {frames} frames");
}

/// The vector style's blocks and fills of `vector_blocks` alone: no ground, no sun. The picture Metal draws the
/// same layer to (its test `vector_blocks`, from the scene's vector layer), compared with this one
#[test]
fn vector_blocks_alone() {
    let mut engine = match WgpuMap::headless(Rc::new(|| {})) {
        Ok(engine) => engine,
        Err(error) => {
            no_adapter(&error);

            return;
        }
    };

    add_vector_blocks(&mut engine);
    set_camera(&mut engine, CENTER.0, CENTER.1, 15.6, 55.0, 20.0);
    draw_loaded(&mut engine);

    let frame = engine.read_frame().expect("a headless frame read back");

    compare("vector-blocks-alone", &frame);
}

#[test]
fn vector_blocks() {
    let mut engine = match WgpuMap::headless(Rc::new(|| {})) {
        Ok(engine) => engine,
        Err(error) => {
            no_adapter(&error);

            return;
        }
    };

    serve(Rc::new(Server));
    engine.add_raster(TILES.to_owned(), Some(0), Some(19), 1.0, 1.0, None, None, None, None);

    let id = add_vector_blocks(&mut engine);

    // In the sun: the sun's depth, the frame, the translucent sublayer's two steps
    engine.set_sun(220.0, 35.0, 0.6, 0.0);
    set_camera(&mut engine, CENTER.0, CENTER.1, 15.6, 55.0, 20.0);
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
    let answer = pick_answer(&mut engine, pick);

    assert_eq!(answer.hit.map(|hit| hit.layer), Some(id));
}

/// A Virtual Point Cloud of two files: the Lambert-93 cloud (`copc_lambert93_file`) over `CENTER`, its URL relative to
/// the VPC's, and a file a degree away (not served)
const FILES_VPC: &str = "https://points.test/survey.vpc";

/// `FILES_VPC`'s JSON (STAC: each item's box of six numbers, its asset `data`)
fn files_vpc() -> String {
    let (lon, lat) = CENTER;
    let item = |west: f64, south: f64, href: &str| {
        format!(
            r#"{{"type":"Feature","bbox":[{west},{south},0,{},{},40],"assets":{{"data":{{"href":"{href}"}}}}}}"#,
            west + 0.001,
            south + 0.001
        )
    };

    format!(
        r#"{{"type":"FeatureCollection","features":[{},{}]}}"#,
        item(lon - 0.0005, lat - 0.0005, "lambert93.copc.laz"),
        item(lon + 1.0, lat, "far.copc.laz")
    )
}

/// The vector tile of `LiDAR HD`'s tiles over Paris (`crates/domain/layers/data/lidar/lidar_hd_12_2074_1409.pbf`), where it is served
const LIDAR_HD_PARIS: &str = "https://data.geopf.fr/tms/1.0.0/IGNF_NUAGES-DE-POINTS-LIDAR-HD-produit/12/2074/1409.pbf";

/// Where `LiDAR HD`'s files are, each served as `COPC_LAMBERT93_URL`'s file
const LIDAR_HD_FILES: &str = "https://data.geopf.fr/telechargement/";

/// A headless engine on `Server`, a point cloud of no file in it, its files from `source` (the application's own asked
/// for each cell of `min_zoom`), the camera at `view`, drawn until loaded; None without an adapter
fn cut_in_files(
    source: FilesSource,
    min_zoom: u32,
    (lon, lat, zoom, pitch, bearing): (f64, f64, f64, f64, f64),
) -> Option<(WgpuMap, u32)> {
    let mut engine = match WgpuMap::headless(Rc::new(|| {})) {
        Ok(engine) => engine,
        Err(error) => {
            no_adapter(&error);

            return None;
        }
    };

    serve(Rc::new(Server));
    engine.set_point_cloud_tasks(Box::new(point_cloud_threads(PointsServer::default())));

    let id = engine
        .add_point_cloud(None, (own_or_built_in(None), PointCloudCrs::default()))
        .expect("the point cloud's palette and ramp");

    engine.set_point_cloud_files(id, source, min_zoom);
    set_camera(&mut engine, lon, lat, zoom, pitch, bearing);
    draw_loaded_within(&mut engine, 10.0);

    Some((engine, id))
}

/// A Virtual Point Cloud, as the page's `url: '….vpc'`: read once, its files in view whose footprint counts on screen
/// opened (the one there, not the one a degree away), its URL against the VPC's, the cloud drawn
#[test]
fn vpc_files_over_the_view() {
    let source = FilesSource::Vpc(FILES_VPC.to_owned());
    let Some((engine, id)) = cut_in_files(source, 0, (CENTER.0, CENTER.1, 17.0, 40.0, 20.0)) else {
        return;
    };

    assert_eq!(engine.point_cloud_files(id), [COPC_LAMBERT93_URL]);
    assert!(engine.point_cloud_info(id).is_some(), "its head read");
    assert!(
        engine.point_cloud_stats(id).is_some_and(|s| s.points > 0),
        "its points drawn"
    );
}

/// The IGN's `LiDAR HD` (`lidarHd()`): its index's vector tile over Paris read for the cells in view, the files in view
/// near Notre-Dame opened once their footprint counts on screen, the one under the center among them; none from afar.
/// The size on screen decides alone: the layer has no `maxFiles` and no `minZoom`
#[test]
fn lidar_hd_files_in_view() {
    let notre_dame = (2.3497, 48.8531);
    let Some((engine, id)) = cut_in_files(FilesSource::LidarHd, 14, (notre_dame.0, notre_dame.1, 16.0, 0.0, 0.0))
    else {
        return;
    };
    let files = engine.point_cloud_files(id);
    let parts = isard_layers::lidar::files::lidar_hd::read_index_tile(
        include_bytes!("../../../crates/domain/layers/data/lidar/lidar_hd_12_2074_1409.pbf"),
        (12, 2074, 1409),
    )
    .expect("the tile");
    let under = parts
        .iter()
        .find(|f| {
            let [w, s, e, n] = f.bbox;

            (w..e).contains(&notre_dame.0) && (s..n).contains(&notre_dame.1)
        })
        .expect("a file under Notre-Dame");

    assert!(!files.is_empty() && files.len() < parts.len(), "{files:?}");
    assert!(files.iter().all(|url| parts.iter().any(|f| &f.url == url)));
    assert!(files.contains(&under.url), "the file under the center: {files:?}");

    // From afar: the files' footprints too small on screen, none opened
    let Some((engine, id)) = cut_in_files(FilesSource::LidarHd, 14, (notre_dame.0, notre_dame.1, 11.0, 0.0, 0.0))
    else {
        return;
    };

    assert_eq!(engine.point_cloud_files(id), Vec::<String>::new());
}

/// `copc_file`'s points as an EPT, natively as in a browser: its `ept.json` read, its hierarchy file then its node's
/// whole file fetched (`isard_layers::lidar::points::laz_file_vertices`, the decoding threads), the CRS the application's
/// (`copc_inverse`, the EPT naming none): the cloud as the COPC file's, its frame `copc`'s
#[test]
fn ept() {
    let resolve = copc_own_crs();
    let Some((engine, id)) = copc_engine_of(
        PointsServer::default(),
        (EPT_URL, resolve, PointCloudCrs::default()),
        (None, None),
    ) else {
        return;
    };
    let info = engine.point_cloud_info(id).expect("its ept.json read");

    assert_eq!(info.format, None, "an EPT: its nodes say their format");
    assert_eq!(info.points, 2200);
    assert!(
        engine.point_cloud_stats(id).is_some_and(|s| s.points == 2200),
        "its points drawn"
    );

    let frame = engine.read_frame().expect("a headless frame read back");

    compare("copc", &frame);
}

/// `copc_file`'s points as a Potree 2.0, natively as in a browser: its `metadata.json` read, its hierarchy's chunk and
/// its node by ranges of `hierarchy.bin` and `octree.bin` (`isard_layers::lidar::points::potree_vertices`, the decoding threads), the
/// CRS the application's (`copc_inverse`): the cloud as the COPC file's, its frame `copc`'s
#[test]
fn potree() {
    let resolve = copc_own_crs();
    let Some((engine, id)) = copc_engine_of(
        PointsServer::default(),
        (POTREE_URL, resolve, PointCloudCrs::default()),
        (None, None),
    ) else {
        return;
    };

    assert_eq!(
        engine.point_cloud_info(id).map(|info| info.points),
        Some(2200),
        "its metadata.json read"
    );
    assert!(
        engine.point_cloud_stats(id).is_some_and(|s| s.points == 2200),
        "its points drawn"
    );

    let frame = engine.read_frame().expect("a headless frame read back");

    compare("copc", &frame);
}

/// `copc_file`'s points as a Potree 1.8, natively as in a browser: its `cloud.js` read, its root's `.hrc` then its
/// `.bin` fetched whole (`isard_layers::lidar::points::potree_vertices`, positions from the node's corner), the CRS the application's
/// (`copc_inverse`): the cloud as the COPC file's, its frame `copc`'s
#[test]
fn potree1() {
    let resolve = copc_own_crs();
    let Some((engine, id)) = copc_engine_of(
        PointsServer::default(),
        (POTREE1_URL, resolve, PointCloudCrs::default()),
        (None, None),
    ) else {
        return;
    };

    assert_eq!(
        engine.point_cloud_info(id).map(|info| info.points),
        Some(2200),
        "its cloud.js read"
    );
    assert!(
        engine.point_cloud_stats(id).is_some_and(|s| s.points == 2200),
        "its points drawn"
    );

    let frame = engine.read_frame().expect("a headless frame read back");

    compare("copc", &frame);
}

/// A custom layer (`isard_graphic_engine::renderer::custom`: an application's own WGSL, a native host's shader layer): a red
/// triangle standing over the hill, solid: the picture Metal draws the same layer to (its test
/// `custom_layer`)
#[test]
fn custom_layer() {
    let mut engine = match WgpuMap::headless(Rc::new(|| {})) {
        Ok(engine) => engine,
        Err(error) => {
            no_adapter(&error);

            return;
        }
    };
    let id = engine
        .add_wgsl_layer(custom_material(), glam::DVec3::new(CENTER.0, CENTER.1, 0.0))
        .expect("a material well described");
    let (layer, gpu) = engine.wgsl_layer_mut(id).expect("the custom layer added");

    layer.draws.set_attributes(gpu, &[&CUSTOM_TRIANGLE]);
    set_camera(&mut engine, CENTER.0, CENTER.1, 15.6, 55.0, 20.0);
    draw_loaded(&mut engine);

    let frame = engine.read_frame().expect("a headless frame read back");

    compare("custom-layer", &frame);
}

/// A custom layer reading its inputs: a uniform (`tint`) and a texture sampled nearest (`checker`), the graphic engine's
/// declarations (`isard_graphic_engine::shaders::inputs`) and wgpu's group of the material
#[test]
fn custom_layer_inputs() {
    let mut engine = match WgpuMap::headless(Rc::new(|| {})) {
        Ok(engine) => engine,
        Err(error) => {
            no_adapter(&error);

            return;
        }
    };
    let id = engine
        .add_wgsl_layer(custom_inputs_material(), glam::DVec3::new(CENTER.0, CENTER.1, 0.0))
        .expect("a material well described");
    let (layer, gpu) = engine.wgsl_layer_mut(id).expect("the custom layer added");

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
    set_camera(&mut engine, CENTER.0, CENTER.1, 15.6, 55.0, 20.0);
    draw_loaded(&mut engine);

    let frame = engine.read_frame().expect("a headless frame read back");

    compare("custom-layer-inputs", &frame);
}

/// A ground layer (the application's WGSL `ground(offset)` run over the ground's tiles) over a raster on the relief:
/// its uniforms and a texture read, inside its bounds only, lying on the hill as the raster does
#[test]
fn ground_layer_over_relief() {
    ground_layer(true, "ground-layer-over-relief");
}

/// The same on flat ground: drawn over everything there, no depth to test
#[test]
fn ground_layer_flat() {
    ground_layer(false, "ground-layer-flat");
}

/// A raster, over the hill when `relief`, and the ground layer of `GROUND_LAYER` over it, compared with picture `name`
fn ground_layer(relief: bool, name: &str) {
    let mut engine = match WgpuMap::headless(Rc::new(|| {})) {
        Ok(engine) => engine,
        Err(error) => {
            no_adapter(&error);

            return;
        }
    };

    serve(Rc::new(Server));
    if relief {
        set_hill(&mut engine);
    }
    engine.add_raster(TILES.to_owned(), Some(0), Some(19), 1.0, 1.0, None, None, None, None);

    let (center, half) = (mercator_center(), GROUND_LAYER_SPAN / 2.0);
    let layer = engine
        .add_ground(
            GROUND_LAYER,
            &[("tint", "vec4f"), ("span", "f32")],
            center,
            (center - half, center + half),
        )
        .expect("a ground layer well described");
    let (layer, gpu) = engine.ground_layer_mut(layer).expect("the ground layer added");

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
    set_camera(&mut engine, CENTER.0, CENTER.1, 10.0, 70.0, 30.0);
    draw_loaded(&mut engine);

    let frame = engine.read_frame().expect("a headless frame read back");

    compare(name, &frame);
}

/// The `Tasks` of a vector tile layer, faked: the tasks started kept for the test, which hands their results back
#[derive(Clone, Default)]
struct HeldTasks {
    started: Rc<std::cell::RefCell<Vec<isard_system::Task>>>,
    finished: Rc<std::cell::RefCell<Vec<(u32, isard_system::Output)>>>,
}

impl isard_system::Tasks for HeldTasks {
    fn broadcast(&mut self, _version: u32, _state: &[u8]) {}

    fn start(&mut self, task: isard_system::Task) {
        self.started.borrow_mut().push(task);
    }

    fn cancel(&mut self, _id: u32) {}

    fn forget(&mut self, _id: u32) {}

    fn finished(&mut self) -> Vec<(u32, isard_system::Output)> {
        std::mem::take(&mut self.finished.borrow_mut())
    }
}

/// A vector tile layer's tiles through its `Tasks`: started after the first frame, the engine saying they are on their
/// way while they are in flight (the application keeps drawing frames, `vector_tiles_loading`; natively the threads
/// also ask for one as each ends, `Threads`' own test); their results, given back by the tasks, installed from the next
/// frame on
#[test]
fn vector_tile_tasks() {
    use isard_layers::vector_tiles::layer::TaskStyle;
    use isard_layers::vector_tiles::task::{self, VectorTileTask};

    let mut engine = match WgpuMap::headless(Rc::new(|| {})) {
        Ok(engine) => engine,
        Err(error) => {
            no_adapter(&error);

            return;
        }
    };
    // A background alone: each tile drawn without a source tile
    let layers = r##"[{"id":"bg","type":"background","paint":{"background-color":"#336699"}}]"##;
    let roofs = isard_layers::city::RoofMode::Data;
    let tasks = HeldTasks::default();
    let id = engine.add_vector_tiles();

    let layer = VectorTileLayer::new(layers, &[], ("https://tiles.test/{z}/{x}/{y}.pbf", 14), roofs).expect("a style");

    engine.vector_tiles().0.set_tasks(id, Box::new(tasks.clone()));
    set_vector_tile_layer(&mut engine, id, layer).expect("its style");
    engine.set_vector_tile_loading(id, 14, f64::INFINITY);
    set_camera(&mut engine, CENTER.0, CENTER.1, 2.0, 0.0, 0.0);

    // The frames start the tasks of the tiles they want after their draw, once the streaming's pause has passed
    let start = std::time::Instant::now();

    while tasks.started.borrow().is_empty() && start.elapsed().as_secs_f64() < 5.0 {
        std::thread::sleep(std::time::Duration::from_millis(10));
        run_tasks();
        engine.render();
    }

    let started = std::mem::take(&mut *tasks.started.borrow_mut());

    assert!(!started.is_empty(), "the tiles in view asked of the tasks");
    assert!(vector_tiles_loading(&mut engine));
    assert_eq!(engine.vector_tiles_drawn(id), Vec::<u32>::new());

    // Their results, as a worker or a native thread makes them (`task::run`), given back by the tasks
    let style = TaskStyle::read(TaskStyle::to_json(layers, "https://tiles.test/{z}/{x}/{y}.pbf", 14, roofs).as_bytes())
        .expect("the style broadcast");
    let results = started.iter().map(|t| {
        let task = VectorTileTask::from_bytes(&t.input).expect("a vector tile task");
        let (packed, _) = task::run((&style, task.version), &task, &[], &[]).expect("a background tile");

        (t.id, Ok(packed.into_boxed_slice()))
    });

    tasks.finished.borrow_mut().extend(results);
    // The next frame installs them within its upload budget, one at least, the others on the frames after
    engine.render();
    assert!(
        !engine.vector_tiles_drawn(id).is_empty(),
        "a tile installed by the next frame"
    );
    for _ in &started {
        engine.render();
    }

    let mut drawn = engine.vector_tiles_drawn(id);
    let mut asked: Vec<u32> = started.iter().map(|t| t.id).collect();

    drawn.sort_unstable();
    asked.sort_unstable();
    assert_eq!(drawn, asked, "the tiles installed are those the tasks prepared");
    assert!(!vector_tiles_loading(&mut engine));
    assert_eq!(engine.vector_tile_keys(id).len(), 3 * drawn.len());

    // A visibility is the rules' alone: no task
    engine
        .set_vector_layout_property(id, "bg", "visibility", r#""none""#)
        .expect("a layout property");
    engine.render();
    assert!(tasks.started.borrow().is_empty(), "no task for a visibility");

    recolor_without_a_task(&mut engine, id, &tasks);

    // A color each feature may have restyles each tile drawn, by a task of its styles alone under the style's next version
    engine
        .set_vector_paint_property(
            id,
            "bg",
            "background-color",
            r##"["coalesce",["get","color"],"#ff0000"]"##,
        )
        .expect("a paint property");
    assert!(
        engine
            .set_vector_paint_property(id, "nowhere", "fill-color", "1")
            .is_err()
    );
    engine.render();

    let restyles = std::mem::take(&mut *tasks.started.borrow_mut());
    let mut ids: Vec<u32> = restyles.iter().map(|t| t.id).collect();

    ids.sort_unstable();
    assert_eq!(ids, drawn, "each tile drawn restyled");
    for t in &restyles {
        let task = VectorTileTask::from_bytes(&t.input).expect("a vector tile task");

        assert!(task.restyle && task.version == 2, "a restyle under the next version");

        let (packed, _) = task::run((&style, task.version), &task, &[], &[]).expect("its styles");

        assert!(
            engine
                .vector_tile_arrived(id, t.id, packed.into(), Vec::new())
                .expect("taken")
        );
    }
    engine.render();
    assert_eq!(
        engine.vector_tiles_drawn(id).len(),
        drawn.len(),
        "the tiles kept, restyled"
    );
}

/// Shows the background of vector tile layer `id` in green, the same for all its features: its tiles drawn so by the
/// next frame, no task started
fn recolor_without_a_task(engine: &mut WgpuMap, id: u32, tasks: &HeldTasks) {
    engine
        .set_vector_layout_property(id, "bg", "visibility", r#""visible""#)
        .expect("a layout property");
    engine
        .set_vector_paint_property(id, "bg", "background-color", r##""#00ff00""##)
        .expect("a paint property");
    engine.render();
    assert!(tasks.started.borrow().is_empty(), "no task for a color");

    let frame = engine.read_frame().expect("a headless frame read back");
    let middle = 4 * (HEIGHT / 2 * WIDTH + WIDTH / 2) as usize;

    assert_eq!(
        frame.pixels()[middle..middle + 3],
        [0, 255, 0],
        "the tiles in the new color"
    );
}

/// The labels of a vector tile layer's style come after it (their sprites loaded meanwhile), a tile drawn and others in
/// flight: none cut again, each asked its labels once, alone; other labels in their place cut every tile again
#[test]
fn a_vector_tile_layer_s_labels_come_after_its_tiles() {
    use isard_layers::vector_tiles::layer::TaskStyle;
    use isard_layers::vector_tiles::task::{self, VectorTileTask};

    let mut engine = match WgpuMap::headless(Rc::new(|| {})) {
        Ok(engine) => engine,
        Err(error) => {
            no_adapter(&error);

            return;
        }
    };
    let layers = r##"[{"id":"bg","type":"background","paint":{"background-color":"#336699"}}]"##;
    let source = ("https://tiles.test/{z}/{x}/{y}.pbf", 14);
    let roofs = isard_layers::city::RoofMode::Data;
    let labels = |roofs: bool| format!(r#"{{"glyphs":"","roofs":{roofs},"layers":[]}}"#);
    let style = TaskStyle::read(TaskStyle::to_json(layers, source.0, source.1, roofs).as_bytes()).expect("a style");
    let labelled = TaskStyle::with_labels(
        &TaskStyle::to_json(layers, source.0, source.1, roofs),
        r#"{"glyphs":"","roofs":false,"layers":[]}"#,
    );
    let labelled = TaskStyle::read(labelled.as_bytes()).expect("a style with labels");
    let result = |t: &isard_system::Task| {
        let task = VectorTileTask::from_bytes(&t.input).expect("a vector tile task");
        let style = if task.labels_alone { &labelled } else { &style };
        let (packed, _) = task::run((style, task.version), &task, &[], &[]).expect("a tile");

        (t.id, Ok(packed.into_boxed_slice()))
    };
    let tasks = HeldTasks::default();
    let id = engine.add_vector_tiles();
    let symbols = engine.add_symbols().expect("a symbol layer");
    let layer = VectorTileLayer::new(layers, &[], source, roofs).expect("a style");

    engine.vector_tiles().0.set_tasks(id, Box::new(tasks.clone()));
    set_vector_tile_layer(&mut engine, id, layer).expect("its style");
    engine.set_vector_tile_loading(id, 14, f64::INFINITY);
    set_camera(&mut engine, CENTER.0, CENTER.1, 2.0, 0.0, 0.0);

    let start = std::time::Instant::now();

    while tasks.started.borrow().is_empty() && start.elapsed().as_secs_f64() < 5.0 {
        std::thread::sleep(std::time::Duration::from_millis(10));
        run_tasks();
        engine.render();
    }

    let cuts = std::mem::take(&mut *tasks.started.borrow_mut());

    assert!(cuts.len() > 1, "several tiles in view asked of the tasks");

    // One tile drawn, the others in flight when the labels come
    tasks.finished.borrow_mut().push(result(&cuts[0]));
    engine.render();
    {
        let (vector_tiles, layers) = engine.vector_tiles();

        vector_tiles.set_label_style(layers, id, &labels(false));
    }
    engine.vector_tiles().0.set_labels(id, symbols, "s/");
    engine.render();
    tasks.finished.borrow_mut().extend(cuts[1..].iter().map(result));

    // Every task started from then on, its result given back at the next frame
    let mut asked = Vec::new();

    for _ in 0..4 * cuts.len() {
        engine.render();

        let started = std::mem::take(&mut *tasks.started.borrow_mut());

        tasks.finished.borrow_mut().extend(started.iter().map(result));
        asked.extend(started);
    }

    let mut tiles: Vec<u64> = asked
        .iter()
        .map(|t| {
            let task = VectorTileTask::from_bytes(&t.input).expect("a vector tile task");

            assert!(task.labels_alone, "no tile cut or restyled again for its labels");

            task.key
        })
        .collect();
    let count = tiles.len();

    tiles.sort_unstable();
    tiles.dedup();
    assert!(count > 0, "the labels asked");
    assert_eq!(tiles.len(), count, "each tile's labels asked once");
    assert_eq!(engine.vector_tiles_drawn(id).len(), cuts.len());
    assert!(!vector_tiles_loading(&mut engine));

    // Other labels: every tile cut again
    {
        let (vector_tiles, layers) = engine.vector_tiles();

        vector_tiles.set_label_style(layers, id, &labels(true));
    }
    for _ in 0..3 {
        engine.render();
    }

    let started = std::mem::take(&mut *tasks.started.borrow_mut());
    let cut_again = started
        .iter()
        .filter(|t| {
            !VectorTileTask::from_bytes(&t.input)
                .expect("a vector tile task")
                .labels_alone
        })
        .count();

    assert_eq!(cut_again, cuts.len(), "other labels cut the tiles again");
}

/// A vector tile in flight while the application restyles the layer: its result, cut under the style before, installed
/// as it comes, then restyled once by a task of its styles alone under the style's new version (`asked_under`)
#[test]
fn a_vector_tile_in_flight_during_a_restyle_is_restyled_on_arrival() {
    use isard_layers::vector_tiles::layer::TaskStyle;
    use isard_layers::vector_tiles::task::{self, VectorTileTask};

    let mut engine = match WgpuMap::headless(Rc::new(|| {})) {
        Ok(engine) => engine,
        Err(error) => {
            no_adapter(&error);

            return;
        }
    };
    let layers = r##"[{"id":"bg","type":"background","paint":{"background-color":"#336699"}}]"##;
    let source = ("https://tiles.test/{z}/{x}/{y}.pbf", 14);
    let roofs = isard_layers::city::RoofMode::Data;
    let tasks = HeldTasks::default();
    let id = engine.add_vector_tiles();
    let layer = VectorTileLayer::new(layers, &[], source, roofs).expect("a style");

    engine.vector_tiles().0.set_tasks(id, Box::new(tasks.clone()));
    set_vector_tile_layer(&mut engine, id, layer).expect("its style");
    engine.set_vector_tile_loading(id, 14, f64::INFINITY);
    set_camera(&mut engine, CENTER.0, CENTER.1, 2.0, 0.0, 0.0);

    let start = std::time::Instant::now();

    while tasks.started.borrow().is_empty() && start.elapsed().as_secs_f64() < 5.0 {
        std::thread::sleep(std::time::Duration::from_millis(10));
        run_tasks();
        engine.render();
    }

    let started = std::mem::take(&mut *tasks.started.borrow_mut());

    assert!(!started.is_empty(), "the tiles in view asked of the tasks");

    // The style changes while the tiles are in flight: none drawn or waiting yet, so no restyle task now
    engine
        .set_vector_paint_property(
            id,
            "bg",
            "background-color",
            r##"["coalesce",["get","color"],"#ff0000"]"##,
        )
        .expect("a paint property");
    engine.render();
    assert!(
        tasks.started.borrow().is_empty(),
        "nothing to restyle before the tiles come"
    );

    // Their results, cut under the style's first version, come: installed, then each restyled under the second
    let style =
        TaskStyle::read(TaskStyle::to_json(layers, source.0, source.1, roofs).as_bytes()).expect("the style broadcast");
    let results = started.iter().map(|t| {
        let task = VectorTileTask::from_bytes(&t.input).expect("a vector tile task");

        assert_eq!(task.version, 1, "asked under the first version");

        let (packed, _) = task::run((&style, task.version), &task, &[], &[]).expect("a background tile");

        (t.id, Ok(packed.into_boxed_slice()))
    });

    tasks.finished.borrow_mut().extend(results);
    for _ in 0..=started.len() {
        engine.render();
    }

    let restyles = std::mem::take(&mut *tasks.started.borrow_mut());
    let mut ids: Vec<u32> = restyles.iter().map(|t| t.id).collect();
    let mut asked: Vec<u32> = started.iter().map(|t| t.id).collect();

    ids.sort_unstable();
    asked.sort_unstable();
    assert_eq!(ids, asked, "each tile come under the former style restyled once");
    for t in &restyles {
        let task = VectorTileTask::from_bytes(&t.input).expect("a vector tile task");

        assert!(task.restyle && task.version == 2, "a restyle under the new version");
    }
}

/// A vector tile layer of fill sublayers (`style`: its style layers, `style_layers(&[0, 0])` for two plain fills) seen
/// from above at `zoom` and `bearing`, its one tile holding `tile`'s squares (each with its sublayer, in their order);
/// its id
fn add_vector_fills(engine: &mut WgpuMap, style: &str, (zoom, bearing): (f64, f64), tile: &[(u16, Square)]) -> u32 {
    let id = engine.add_vector_tiles();
    let sublayers = style.matches(r#""type":"fill""#).count();
    let kinds = vec![0u8; sublayers];
    let (sublayer, shapes): (Vec<u16>, Vec<_>) = tile.iter().copied().unzip();
    let fill = squares(mercator_center(), &shapes);
    let fill_start: Vec<u32> = (0..=sublayers as u16)
        .map(|s| sublayer.iter().filter(|&&of| of < s).count() as u32)
        .collect();

    set_vector_style(engine, id, style);

    let nodes = asked_vector_tiles(engine, id, (zoom, 0.0, bearing)).1;

    give_empty_tiles(engine, id, &nodes[1..]);
    set_vector_tile(
        engine,
        (id, nodes[0]),
        &kinds,
        (
            &fill.points,
            &fill.ring_start,
            &fill.polygon_start,
            &fill.feature,
            &fill_start,
        ),
        (&[], &[0], &[], &vec![0; sublayers + 1]),
        &sublayer,
        1.0 / fill.unit,
    );
    set_vector_tile_styles(
        engine,
        id,
        nodes[0],
        &vector_tile_styles(shapes.iter().map(|&(.., color)| vector_fill(color))).to_floats(),
        &[],
    );

    id
}

/// A style's `raster` layer between its background and its fills, as the application lays it: a raster layer of the
/// map under the vector layer (half opaque, its source stopping at level 8, three levels short of the view's), the
/// style's first sublayer drawn under it in the ground's pages (`setVectorLayerUnder`). The cream background shows
/// through the raster's tiles, the blue square is over them, and its edges are as sharp as the view's level draws
/// them: the pages are those of the ground's own tiles, not of the raster's enlarged ones
#[test]
fn vector_style_raster_between() {
    let mut engine = match WgpuMap::headless(Rc::new(|| {})) {
        Ok(engine) => engine,
        Err(error) => {
            no_adapter(&error);

            return;
        }
    };

    serve(Rc::new(Server));
    engine.add_raster(TILES.to_owned(), Some(0), Some(8), 0.5, 1.0, None, None, None, None);

    let id = add_vector_fills(
        &mut engine,
        &style_layers(&[0, 0]),
        (11.0, 0.0),
        &[
            (0, ((0.0, 0.0), 60000.0, 0.0, [0.95, 0.9, 0.7, 1.0])),
            (1, ((3000.0, -2000.0), 8000.0, 0.0, [0.1, 0.4, 0.9, 1.0])),
        ],
    );

    engine.set_vector_layer_under(id, 1);
    draw_loaded(&mut engine);

    let frame = engine.read_frame().expect("a headless frame read back");

    compare("vector-style-raster-between", &frame);
}

/// A raster layer cut by a vector tile layer's polygons (`set_raster_data_mask` naming that layer): shown in a square
/// and another over its corner, then outside them. The vector layer itself shows nothing. Metal draws the
/// same (its `raster_vector_mask`)
#[test]
fn raster_vector_mask() {
    let Some((mut engine, raster)) = engine_with_a_raster_on(true) else {
        return;
    };
    let mask = add_vector_fills(&mut engine, &style_layers(&[0, 0]), (11.0, 0.0), &TWO_SQUARES);

    for (outside, name) in [(false, "raster-vector-mask"), (true, "raster-vector-mask-outside")] {
        engine.set_raster_data_mask(raster, Some(mask), outside, None, false);
        draw_loaded(&mut engine);
        compare(name, &engine.read_frame().expect("a headless frame read back"));
    }
}

/// A headless engine with the tests' raster layer, opaque, under what a test adds; none without an adapter
fn engine_with_a_raster() -> Option<WgpuMap> {
    engine_with_a_raster_on(true).map(|(engine, _)| engine)
}

/// The same with the raster layer's id, the layer drawn on the ground or off it (`ground: false`: only on the 3D
/// layers it is draped on)
fn engine_with_a_raster_on(ground: bool) -> Option<(WgpuMap, u32)> {
    let mut engine = match WgpuMap::headless(Rc::new(|| {})) {
        Ok(engine) => engine,
        Err(error) => {
            no_adapter(&error);

            return None;
        }
    };

    serve(Rc::new(Server));

    let raster = add_test_raster(&mut engine, ground);

    Some((engine, raster))
}

/// Adds the tests' raster layer (served by `Server`), opaque, on the ground or off it: its id
fn add_test_raster(engine: &mut WgpuMap, ground: bool) -> u32 {
    engine.add_raster(
        TILES.to_owned(),
        Some(0),
        Some(19),
        1.0,
        1.0,
        None,
        None,
        Some(ground),
        None,
    )
}

/// A raster layer off the ground draped on `blocks_alone`'s blocks (`setDrape`): on their roofs, the walls keeping their
/// colors, then on every face, the raster stretched down the walls. Metal draws the same (its `blocks_draped`)
#[test]
fn blocks_draped() {
    let Some((mut engine, raster)) = engine_with_a_raster_on(false) else {
        return;
    };
    let center = mercator_center();
    let blocks = [
        add_blocks(&mut engine, center, &blocks_grid(), 30.0),
        add_blocks(&mut engine, center, &TOWER, 40.0),
    ];

    set_camera(&mut engine, CENTER.0, CENTER.1, 15.6, 55.0, 20.0);
    for (all_faces, name) in [(false, "blocks-draped-roofs"), (true, "blocks-draped")] {
        for id in blocks {
            engine.set_drape(id, Some(raster), all_faces, 1.0);
        }
        draw_loaded(&mut engine);
        compare(name, &engine.read_frame().expect("a headless frame read back"));
    }
}

/// `blocks_draped`'s raster cut by a mask of data, on every face of the blocks: draped where another raster layer's
/// altitudes are at sea level or above, the eastern five eighths of each tile, the blocks' own colors in the west
/// (`Ground::draw_cut`); none of it left outside the other layer's alpha, opaque everywhere. Metal draws the
/// same (its `blocks_draped_cut`)
#[test]
fn blocks_draped_cut() {
    let Some((mut engine, raster)) = engine_with_a_raster_on(false) else {
        return;
    };
    let relief = engine.add_raster(
        HEIGHTS.to_owned(),
        Some(0),
        Some(19),
        1.0,
        1.0,
        None,
        None,
        Some(false),
        None,
    );
    let center = mercator_center();
    let blocks = [
        add_blocks(&mut engine, center, &blocks_grid(), 30.0),
        add_blocks(&mut engine, center, &TOWER, 40.0),
    ];

    set_camera(&mut engine, CENTER.0, CENTER.1, 15.6, 55.0, 20.0);
    draw_loaded(&mut engine);

    let alone = engine.read_frame().expect("a headless frame read back");

    for id in blocks {
        engine.set_drape(id, Some(raster), true, 1.0);
    }
    engine.set_raster_data_mask(raster, Some(relief), false, Some(vec![0.0, 9000.0]), false);
    draw_loaded(&mut engine);
    compare(
        "blocks-draped-cut",
        &engine.read_frame().expect("a headless frame read back"),
    );

    engine.set_raster_data_mask(raster, Some(relief), true, None, false);
    draw_loaded(&mut engine);

    let cut_whole = engine.read_frame().expect("a headless frame read back");

    assert!(
        cut_whole.pixels() == alone.pixels(),
        "a raster outside an opaque mask is draped nowhere"
    );
}

/// Two squares of a vector style, an orange one then a blue one over it, as `add_vector_fills` takes them
const TWO_SQUARES: [(u16, Square); 2] = [
    (0, ((-3000.0, 2000.0), 16000.0, 0.0, [0.95, 0.6, 0.1, 1.0])),
    (1, ((5000.0, -4000.0), 14000.0, 0.0, [0.1, 0.4, 0.9, 1.0])),
];

/// A vector style on one side of a swipe (`setSwipe({ layers: [vectorLayer] })`), a raster layer under it on the whole
/// canvas: its fills, drawn into pages of its own, stop at the swipe's line (the middle of the canvas), the raster
/// alone right of it
#[test]
fn vector_style_swiped() {
    let Some(mut engine) = engine_with_a_raster() else {
        return;
    };
    let id = add_vector_fills(&mut engine, &style_layers(&[0, 0]), (10.0, 0.0), &TWO_SQUARES);

    engine.set_swipe(f64::from(WIDTH) / 2.0, false, &[id], &[]);
    draw_loaded(&mut engine);

    let frame = engine.read_frame().expect("a headless frame read back");

    compare("vector-style-swiped", &frame);
}

/// The stack [a raster layer, a fill layer drawn into the frame, a vector style]: the style's fills, in pages of their
/// own drawn after the fill layer, are over its green square, not under it with the raster's pages
#[test]
fn vector_style_over_a_layer_of_the_frame() {
    let Some(mut engine) = engine_with_a_raster() else {
        return;
    };
    let green = squares(
        mercator_center(),
        &[((2000.0, 6000.0), 12000.0, 0.0, [0.1, 0.7, 0.2, 1.0])],
    );
    let fills = engine
        .add_fills(&green.points, &green.ring_start, &green.polygon_start, &[0], 1)
        .expect("a fill layer");

    engine.set_feature_style(fills, &fill_style([0.1, 0.7, 0.2, 1.0]), None);
    add_vector_fills(&mut engine, &style_layers(&[0, 0]), (10.0, 0.0), &TWO_SQUARES);
    draw_loaded(&mut engine);

    let frame = engine.read_frame().expect("a headless frame read back");

    compare("vector-style-over-a-layer-of-the-frame", &frame);
}

/// A vector style at half its opacity as a whole (`setOpacity`) over a raster layer: the raster shows through its two
/// squares alike, and where the blue one covers the orange one the orange does not show through it (one image)
#[test]
fn vector_style_translucent() {
    let Some(mut engine) = engine_with_a_raster() else {
        return;
    };
    let id = add_vector_fills(&mut engine, &style_layers(&[0, 0]), (10.0, 0.0), &TWO_SQUARES);

    engine.set_vector_layer_opacity(id, 0.5);
    draw_loaded(&mut engine);

    let frame = engine.read_frame().expect("a headless frame read back");

    compare("vector-style-translucent", &frame);
}

/// A fill moved by pixels of the screen (`fill-translate-anchor: viewport`) after the camera turned by 40°: the blue
/// square, the orange one's twin moved 120 pixels to the right of the screen, is still right of it, level with it
/// (its pages drawn again at the new bearing); moved with the map it would be lower, along the turned east
#[test]
fn vector_fill_translated_on_the_screen_after_a_turn() {
    let Some(mut engine) = engine_with_a_raster() else {
        return;
    };
    let style = r#"[{"id":"0","type":"fill","paint":{"fill-color":["get","color"]}},{"id":"1","type":"fill","paint":{"fill-color":["get","color"],"fill-translate":[120,0],"fill-translate-anchor":"viewport"}}]"#;
    let square = ((0.0, 0.0), 8000.0, 0.0);

    add_vector_fills(
        &mut engine,
        style,
        (10.0, 0.0),
        &[
            (0, (square.0, square.1, square.2, [0.95, 0.6, 0.1, 1.0])),
            (1, (square.0, square.1, square.2, [0.1, 0.4, 0.9, 1.0])),
        ],
    );
    draw_loaded(&mut engine);
    set_camera(&mut engine, CENTER.0, CENTER.1, 10.0, 0.0, 40.0);
    draw_loaded(&mut engine);

    let frame = engine.read_frame().expect("a headless frame read back");

    compare("vector-fill-translated-on-the-screen-after-a-turn", &frame);
}

/// The style `layer` of vector tile layer `id` given to `engine`, its tiles cut under it from now on
fn set_vector_tile_layer(engine: &mut WgpuMap, id: u32, layer: VectorTileLayer) -> Result<(), String> {
    let (vector_tiles, layers) = engine.vector_tiles();

    vector_tiles.set_layer(layers, id, layer)
}

/// Whether vector tiles of `engine` are on their way
fn vector_tiles_loading(engine: &mut WgpuMap) -> bool {
    let (vector_tiles, layers) = engine.vector_tiles();

    vector_tiles.loading(layers)
}
