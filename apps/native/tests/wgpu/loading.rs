//! What loads over several frames, drawn as the event loop draws: a frame only when something asked for one (a
//! layer's `redraw`, a wake that is due, what the basemap waited for) and none otherwise, on both backends, from local
//! fixtures. A kind that stops asking before it is all drawn fails.

use super::*;
use isard_layers::city::tiles3d::layer::{Tiles3dHost, Tiles3dLayer, Tiles3dOptions};
use isard_layers::layered_map::host::LayersHost;
use isard_layers::lidar::layer::PointCloudLayer;
use isard_layers::vector_tiles::drawn::VectorLayer;
use isard_layers::xyz::native::Native;
use isard_native::NativeMap;
use std::cell::Cell;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError, mpsc};
use std::time::{Duration, Instant};

/// Nothing asked for a frame and no answer came in for this long, the last frame saying nothing loads: it is over
const SETTLED: Duration = Duration::from_millis(1000);
/// The same with the last frame saying something still loads: it stopped. Long, for a slow machine (a software GPU
/// in a debug build) and its threads
const STOPPED: Duration = Duration::from_secs(30);
/// The most a kind may take to load
const LIMIT: Duration = Duration::from_secs(120);

/// What the window gives the map: a frame asked for, and an answer that came in from a thread
struct Window {
    asked: Rc<Cell<bool>>,
    arrived: Arc<AtomicBool>,
}

impl Window {
    fn new() -> Self {
        Self {
            asked: Rc::new(Cell::new(true)),
            arrived: Arc::default(),
        }
    }

    /// What the layers call to ask for a frame (`Window::request_redraw`)
    fn redraw(&self) -> Rc<dyn Fn()> {
        let asked = self.asked.clone();

        Rc::new(move || asked.set(true))
    }

    /// What the threads call once an answer is in (the `EventLoopProxy`'s event)
    fn wake(&self) -> Wake {
        let arrived = self.arrived.clone();

        Arc::new(move || arrived.store(true, Ordering::Release))
    }
}

/// The tests' network and decoding threads, the threads waking `window`
fn serve_waking(window: &Window) {
    set_network(Some(Rc::new(Server)));
    set_images(Images::new(1, &window.wake()).expect("a decoding thread"));
}

/// A map without a window and its window; none without a GPU (in CI a failure)
fn map_of<B: isard_native::NativeBackend>() -> Option<(NativeMap<B>, Window)> {
    let backend = match B::headless((WIDTH, HEIGHT), true) {
        Ok(backend) => backend,
        Err(error) => {
            no_adapter(&error);

            return None;
        }
    };
    let window = Window::new();
    let map = NativeMap::new(backend, (WIDTH, HEIGHT), 1.0, window.redraw());

    serve_waking(&window);

    Some((map, window))
}

fn look_at<B: isard_native::NativeBackend>(map: &mut NativeMap<B>, (lon, lat): (f64, f64), zoom: f64, pitch: f64) {
    map.move_to(
        Pose {
            lon,
            lat,
            zoom,
            pitch,
            bearing: 20.0,
        },
        Movement::Jump,
    );
}

/// How a run of the loop ended
struct Run {
    frames: usize,
    /// What the last frame said still loads
    loading: bool,
}

/// The event loop's turns until nothing happens for `SETTLED` after a frame that loads nothing, or for `STOPPED` after
/// one that still loads: an answer in (`NativeMap::answered`), a wake that is due
/// (`NativeMap::woken`), a frame drawn if one was asked for, the tasks run. No frame is drawn for anything else
fn run<B: isard_native::NativeBackend>(map: &mut NativeMap<B>, window: &Window) -> Run {
    let start = Instant::now();
    let mut active = start;
    let mut done = Run {
        frames: 0,
        loading: false,
    };

    while active.elapsed() < if done.loading { STOPPED } else { SETTLED } {
        assert!(start.elapsed() < LIMIT, "frames still asked for after {LIMIT:?}");

        let now = Instant::now();

        if window.arrived.swap(false, Ordering::AcqRel) {
            map.answered();
        }
        map.woken(now);
        if window.asked.replace(false) {
            done.loading = map.draw_frame(None).expect("a frame");
            done.frames += 1;
            active = Instant::now();
        }
        // The tasks waiting for a delay (`about_to_wait`)
        run_tasks();
        if window.asked.get() {
            active = Instant::now();
        }
        std::thread::sleep(Duration::from_millis(1));
    }

    done
}

/// A frame drawn without asking, the picture it gives
fn forced<B: isard_native::NativeBackend>(map: &mut NativeMap<B>, window: &Window) -> Vec<u8> {
    window.asked.set(true);
    run(map, window);

    map.read_frame().expect("a frame read back").pixels().to_vec()
}

/// Loads `map` as the event loop does, then draws once more though nobody asked: the picture must be the same, and
/// show something other than `empty`. Fails with `kind` when the loading stopped before everything was drawn
fn loads<B: isard_native::NativeBackend>(kind: &str, map: &mut NativeMap<B>, window: &Window, empty: &[u8]) {
    let ran = run(map, window);
    let shown = map.read_frame().expect("a frame read back").pixels().to_vec();

    assert!(
        !ran.loading,
        "{kind}: still loading after {} frames, nothing asked for another for {STOPPED:?} (a wake due: {:?})",
        ran.frames,
        map.due()
    );
    assert!(
        differing(&shown, empty) > 0.001,
        "{kind}: nothing drawn after {} frames",
        ran.frames
    );

    let more = forced(map, window);

    assert!(
        differing(&more, &shown) < 0.001,
        "{kind}: a frame drawn by hand shows more ({:.4} of the pixels) than the {} the loading asked for",
        differing(&more, &shown),
        ran.frames
    );
}

fn raster<B: isard_native::NativeBackend>() {
    use isard_graphic_engine::renderer::ground::Look;
    use isard_layers::xyz::layer::{RasterOptions, UNCLIPPED};

    let Some((mut map, window)) = map_of::<B>() else {
        return;
    };
    let empty = forced(&mut map, &window);

    map.add_raster(
        RasterOptions {
            url: TILES.to_owned(),
            min_z: 0,
            max_z: 19,
            ground: true,
            relief: None,
            body: isard_geodesy::body::Body::default(),
            size: 256,
            loader: None,
            grid: None,
            cog: None,
            blank: Rc::from([]),
        },
        Look {
            opacity: 1.0,
            saturation: 1.0,
            clip: UNCLIPPED,
        },
    );
    look_at(&mut map, CENTER, 10.0, 60.0);
    loads("raster", &mut map, &window, &empty);
}

fn tiles3d<B: isard_native::NativeBackend>() {
    let Some((mut map, window)) = map_of::<B>() else {
        return;
    };
    let empty = forced(&mut map, &window);
    let tasks = map.map_view.layered.tiles3d_tasks.clone();

    tasks
        .borrow_mut()
        .set_host(Box::new(tiles3d_threads_waking(1, &window.wake())));

    let host = Tiles3dHost {
        tasks,
        decode_images: Some(Rc::new(isard_layers::city::native::decode_images)),
        host: Rc::new(LayersHost::<Native>::new(map.map_view.redraw.clone())),
    };
    let options = Tiles3dOptions {
        url: TILESET_URL.to_owned(),
        max_error: 16.0,
        geoid: false,
        compress_textures: true,
        splats: None,
    };

    map.add_layer(Tiles3dLayer::new(options, host));
    look_at(&mut map, TILESET_VIEW, TILESET_ZOOM, 55.0);
    loads("3D Tiles", &mut map, &window, &empty);
}

fn point_cloud<B: isard_native::NativeBackend>() {
    let Some((mut map, window)) = map_of::<B>() else {
        return;
    };
    let empty = forced(&mut map, &window);
    let tasks = map.map_view.layered.point_cloud_tasks.clone();

    tasks.borrow_mut().set_host(Box::new(point_cloud_threads_waking(
        PointsServer::default(),
        &window.wake(),
    )));

    let host = Rc::new(LayersHost::<Native>::new(map.map_view.redraw.clone()));
    let layer = PointCloudLayer::new(
        map.gpu(),
        Some(COPC_URL.to_owned()),
        (copc_own_crs(), PointCloudCrs::default()),
        tasks,
        host,
    )
    .expect("a point cloud layer");

    map.map_view.layered.map.layers.add(Box::from(layer));
    look_at(&mut map, (COPC_VIEW.0, COPC_VIEW.1), COPC_VIEW.2, COPC_VIEW.3);
    loads("COPC point cloud", &mut map, &window, &empty);
}

fn models<B: isard_native::NativeBackend>() {
    let Some((mut map, window)) = map_of::<B>() else {
        return;
    };
    let empty = forced(&mut map, &window);

    map.map_view
        .layered
        .model_files
        .set_host(Box::new(model_threads_waking(&window.wake())));
    map.add_model_file(
        MODEL_URL,
        ModelFormat::Glb,
        (
            Instance::parse(&model_instances()),
            isard_map::ground::AltitudeReference::Ellipsoid,
        ),
    );
    look_at(&mut map, CENTER, 15.6, 55.0);
    loads("models", &mut map, &window, &empty);
}

/// A server of the basemap's files on this machine: the building tile and the glyphs of the labels, by URL path; none
/// answered while `held` is locked
fn serve_basemap(held: &Arc<Mutex<()>>) -> u16 {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("a local port");
    let port = listener.local_addr().expect("its address").port();
    let tile = std::fs::read(
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../crates/domain/layers/data/fields/openfreemap_buildings_14_8298_5636.pbf"),
    )
    .expect("the building tile");
    let held = held.clone();
    let glyphs = std::fs::read(PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("data/noto-sans-regular-0-255.pbf"))
        .expect("the glyphs");

    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let (tile, glyphs, held) = (tile.clone(), glyphs.clone(), held.clone());

            std::thread::spawn(move || {
                drop(held.lock().unwrap_or_else(PoisonError::into_inner));
                answer(stream, &tile, &glyphs);
            });
        }
    });

    port
}

/// One request answered: the tile for any tile of the building tile's level, the glyphs of the first 256 characters
fn answer(mut stream: std::net::TcpStream, tile: &[u8], glyphs: &[u8]) {
    use std::io::Read;

    let mut head = Vec::new();
    let mut byte = [0u8; 1];

    while !head.ends_with(b"\r\n\r\n") && stream.read(&mut byte).is_ok_and(|n| n == 1) {
        head.push(byte[0]);
    }

    let head = String::from_utf8_lossy(&head);
    let path = head.split_whitespace().nth(1).unwrap_or_default();
    let body = if path.ends_with("/0-255.pbf") {
        Some(glyphs)
    } else if path == "/14/8298/5636.pbf" {
        Some(tile)
    } else {
        None
    };
    let _ = match body {
        Some(body) => {
            let _ = write!(
                stream,
                "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                body.len()
            );
            stream.write_all(body)
        }
        None => write!(
            stream,
            "HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
        ),
    };
}

/// The style layer of the basemap's buildings raised
const BUILDING_LAYER: &str = r##"{"id":"building","type":"fill-extrusion","source":"openmaptiles","source-layer":"building",
    "paint":{"fill-extrusion-height":["coalesce",["get","render_height"],10],"fill-extrusion-color":"#d0c8c0"}}"##;

/// The basemap's buildings raised and their labels, the application's own layers (`add_vectors`) on a style of the
/// building tile that this machine serves; then the labels alone: beside the buildings, none would be missed
fn vector_tiles<B: isard_native::NativeBackend>() {
    let labels = r#"{"id":"name","type":"symbol","source":"openmaptiles","source-layer":"building",
        "layout":{"text-field":"Isard","text-font":["Noto Sans Regular"],"text-size":16}}"#;

    styled_vector_tiles::<B>("vector tiles with their labels", &format!("{BUILDING_LAYER},{labels}"));
    styled_vector_tiles::<B>("vector tiles' labels alone", labels);
}

/// The building tile drawn by the style layers `layers` (JSON, comma-separated)
fn styled_vector_tiles<B: isard_native::NativeBackend>(kind: &str, layers: &str) {
    let Some((mut map, window)) = map_of::<B>() else {
        return;
    };
    let empty = forced(&mut map, &window);

    show_building_tile(&mut map, layers, serve_basemap(&Arc::default()), &window.wake());
    loads(kind, &mut map, &window, &empty);
}

/// The application's vector layers added to `map` on a style of the style layers `layers` (JSON, comma-separated), its
/// files served on this machine's `port`, the camera over the building tile
fn show_building_tile<B: isard_native::NativeBackend>(map: &mut NativeMap<B>, layers: &str, port: u16, wake: &Wake) {
    use isard_layers::maplibre_style::load::{NoArchives, StyleInput, load_style};
    use isard_system::native::{Network, block_on};

    let style = format!(
        r#"{{"version":8,"glyphs":"http://127.0.0.1:{port}/fonts/{{fontstack}}/{{range}}.pbf",
        "sources":{{"openmaptiles":{{"type":"vector","tiles":["http://127.0.0.1:{port}/{{z}}/{{x}}/{{y}}.pbf"],"minzoom":0,"maxzoom":14}}}},
        "layers":[{layers}]}}"#
    );
    let shared = Arc::new(isard_native::Shared::new(Network::new("isard-native tests", None), 64));
    let loaded = block_on(load_style(&*shared, &NoArchives, StyleInput::Text(&style))).expect("the style");
    let given = isard_native::SharedStyle::default();

    assert!(given.set(Some(loaded)).is_ok(), "the style given once");
    isard_native::add_vectors(map, (&shared, &given), &[], wake).expect("the vector layers");

    // The middle of the tile 14/8298/5636
    let tiles = f64::from(1u32 << 14);
    let lon = (8298.5 / tiles).mul_add(360.0, -180.0);
    let lat = (std::f64::consts::PI * (1.0 - 2.0 * 5636.5 / tiles))
        .sinh()
        .atan()
        .to_degrees();

    look_at(map, (lon, lat), 16.0, 50.0);
}

/// No answer comes after the last tile's: a frame that says then that something still loads would leave the map loading,
/// no other coming to say the contrary. The application's layers hidden, their tiles loading all the same: the
/// ground's pages drawn again under them and the labels fading in ask for frames of their own, which would hide it
#[test]
fn once_the_last_vector_tile_is_uploaded_the_last_frame_says_nothing_loads() {
    let Some((mut map, window)) = map_of::<isard_rhi::wgpu::frame::Wgpu>() else {
        return;
    };
    let served = Arc::new(Mutex::new(()));
    let tiles_held = served.lock().expect("the tiles held");
    let (wake, woken) = mpsc::channel();
    let wake: Wake = Arc::new(move || {
        // The threads left at the end of the test have nobody to wake
        let _ = wake.send(());
    });
    let answer = || woken.recv_timeout(LIMIT).expect("an answer");
    // Whether the frame says that something loads, and whether vector tiles are left to come or to upload after it
    let draw = |map: &mut NativeMap<_>| {
        window.asked.set(false);

        let said = map.draw_frame(None).expect("a frame");
        let (vector_tiles, layers) = map.vector_tiles();

        (said, vector_tiles.loading(layers))
    };

    show_building_tile(&mut map, BUILDING_LAYER, serve_basemap(&served), &wake);
    for (_, layer) in map.vector_tiles().1.iter_mut() {
        if let Some(tiles) = layer.as_any_mut().and_then(|layer| layer.downcast_mut::<VectorLayer>()) {
            tiles.shown = false;
        }
    }

    // The style of each of the two layers, then the labels' sprites (this style has none), asked for by the first frame
    draw(&mut map);
    (0..3).for_each(|_| answer());
    assert_eq!(draw(&mut map), (true, true), "the tiles are on their way");

    let start = Instant::now();
    let in_time = || assert!(start.elapsed() < LIMIT, "frames still asked for after {LIMIT:?}");

    // The ground's first pages, drawn over several frames
    while window.asked.get() {
        in_time();
        draw(&mut map);
    }
    drop(tiles_held);

    // The frames asked for, else one for the next answer
    let mut left = true;
    let mut said = true;

    while left || window.asked.get() {
        in_time();
        if !window.asked.get() {
            answer();
        }
        (said, left) = draw(&mut map);
    }

    assert!(
        !said,
        "every tile is uploaded, the last frame says that something still loads and asks for no other"
    );
}

#[test]
fn a_raster_loads_by_the_frames_asked_for_on_wgpu() {
    raster::<isard_rhi::wgpu::frame::Wgpu>();
}

#[test]
fn tiles3d_load_by_the_frames_asked_for_on_wgpu() {
    tiles3d::<isard_rhi::wgpu::frame::Wgpu>();
}

#[test]
fn a_point_cloud_loads_by_the_frames_asked_for_on_wgpu() {
    point_cloud::<isard_rhi::wgpu::frame::Wgpu>();
}

#[test]
fn vector_tiles_load_by_the_frames_asked_for_on_wgpu() {
    vector_tiles::<isard_rhi::wgpu::frame::Wgpu>();
}

#[test]
fn models_load_by_the_frames_asked_for_on_wgpu() {
    models::<isard_rhi::wgpu::frame::Wgpu>();
}

#[cfg(target_vendor = "apple")]
mod on_metal {
    use super::*;

    type Metal = isard_rhi::metal::frame::Metal;

    #[test]
    fn a_raster_loads_by_the_frames_asked_for_on_metal() {
        raster::<Metal>();
    }

    #[test]
    fn tiles3d_load_by_the_frames_asked_for_on_metal() {
        tiles3d::<Metal>();
    }

    #[test]
    fn a_point_cloud_loads_by_the_frames_asked_for_on_metal() {
        point_cloud::<Metal>();
    }

    #[test]
    fn vector_tiles_load_by_the_frames_asked_for_on_metal() {
        vector_tiles::<Metal>();
    }

    #[test]
    fn models_load_by_the_frames_asked_for_on_metal() {
        models::<Metal>();
    }
}
