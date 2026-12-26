//! What loads over several frames, drawn as the event loop draws: a frame only when something asked for one (a
//! layer's `redraw`, a wake that is due, what the basemap waited for) and none otherwise, on both backends, from local
//! fixtures. A kind that stops asking before it is all drawn fails.

use super::*;
use isard_layers::city::tiles3d::layer::{Tiles3dHost, Tiles3dLayer, Tiles3dOptions};
use isard_layers::layered_map::host::LayersHost;
use isard_layers::lidar::layer::PointCloudLayer;
use isard_layers::xyz::native::Native;
use isard_native::NativeMap;
use std::cell::Cell;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

/// Nothing asked for a frame and no answer came in for this long, the last frame saying nothing loads: it is over
const SETTLED: Duration = Duration::from_millis(1000);
/// The same with the last frame saying something still loads: it stopped. Long, for a slow machine (a software GPU
/// in a debug build) and its threads
const STOPPED: Duration = Duration::from_secs(30);
/// The most a kind may take to load
const LIMIT: Duration = Duration::from_secs(120);
/// The event loop looks again at the tasks waiting for a delay this often (`TASK_POLL`)
const POLL: Duration = Duration::from_millis(50);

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

/// A map without a window and its window; none without a GPU
fn map_of<B: isard_native::NativeBackend>() -> Option<(NativeMap<B>, Window)> {
    let backend = match B::headless((WIDTH, HEIGHT)) {
        Ok(backend) => backend,
        Err(error) => {
            let _ = writeln!(std::io::stderr(), "skipped: nothing to draw natively with ({error})");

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
/// one that still loads: an answer in (`user_event`), the tasks run, a wake that
/// is due (`new_events`), a frame drawn if one was asked for. No frame is drawn for anything else
fn run<B: isard_native::NativeBackend>(map: &mut NativeMap<B>, window: &Window) -> Run {
    let start = Instant::now();
    let mut active = start;
    let mut next_poll: Option<Instant> = None;
    let mut done = Run {
        frames: 0,
        loading: false,
    };

    while active.elapsed() < if done.loading { STOPPED } else { SETTLED } {
        assert!(start.elapsed() < LIMIT, "frames still asked for after {LIMIT:?}");

        let now = Instant::now();

        if window.arrived.swap(false, Ordering::AcqRel) {
            active = now;
            run_tasks();
            window.asked.set(true);
        }
        if map.wake_due(now) {
            active = now;
            window.asked.set(true);
        }
        if next_poll.is_some_and(|at| at <= now) {
            next_poll = None;
        }
        if window.asked.replace(false) {
            done.loading = map.draw_frame(None).expect("a frame");
            done.frames += 1;
            active = Instant::now();
        }
        // `about_to_wait`: the tasks waiting for a delay are looked at again soon
        if run_tasks() > 0 {
            next_poll = Some(next_poll.unwrap_or(now + POLL));
        }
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
        ran.frames > 1,
        "{kind}: {} frame(s) drawn, nothing came of its loading",
        ran.frames
    );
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

/// The map's picture before anything is added
fn emptied<B: isard_native::NativeBackend>(map: &mut NativeMap<B>, window: &Window) -> Vec<u8> {
    forced(map, window)
}

fn raster<B: isard_native::NativeBackend>() {
    use isard_graphic_engine::renderer::ground::Look;
    use isard_layers::xyz::layer::{RasterOptions, UNCLIPPED};

    let Some((mut map, window)) = map_of::<B>() else {
        return;
    };
    let empty = emptied(&mut map, &window);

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
    let empty = emptied(&mut map, &window);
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
    let empty = emptied(&mut map, &window);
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
    let empty = emptied(&mut map, &window);

    map.map_view
        .layered
        .model_files
        .set_host(Box::new(model_threads_waking(&window.wake())));
    map.add_model_file(
        MODEL_URL,
        ModelFormat::Glb,
        (Instance::parse(&model_instances()), false),
    );
    look_at(&mut map, CENTER, 15.6, 55.0);
    loads("models", &mut map, &window, &empty);
}

/// A server of the basemap's files on this machine: the building tile and the glyphs of the labels, by URL path
fn serve_basemap() -> u16 {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("a local port");
    let port = listener.local_addr().expect("its address").port();
    let tile = std::fs::read(
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../crates/domain/layers/data/fields/openfreemap_buildings_14_8298_5636.pbf"),
    )
    .expect("the building tile");
    let glyphs = std::fs::read(PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("data/noto-sans-regular-0-255.pbf"))
        .expect("the glyphs");

    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let (tile, glyphs) = (tile.clone(), glyphs.clone());

            std::thread::spawn(move || answer(stream, &tile, &glyphs));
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

/// The basemap's buildings raised and their labels, the application's own layers (`add_vectors`) on a style of the
/// building tile that this machine serves
fn vector_tiles<B: isard_native::NativeBackend>() {
    use isard_layers::maplibre_style::load::{NoArchives, StyleInput, load_style};
    use isard_system::native::{Network, block_on};

    let Some((mut map, window)) = map_of::<B>() else {
        return;
    };
    let empty = emptied(&mut map, &window);
    let port = serve_basemap();
    let style = format!(
        r##"{{"version":8,"glyphs":"http://127.0.0.1:{port}/fonts/{{fontstack}}/{{range}}.pbf",
        "sources":{{"openmaptiles":{{"type":"vector","tiles":["http://127.0.0.1:{port}/{{z}}/{{x}}/{{y}}.pbf"],"minzoom":0,"maxzoom":14}}}},
        "layers":[
          {{"id":"building","type":"fill-extrusion","source":"openmaptiles","source-layer":"building",
            "paint":{{"fill-extrusion-height":["coalesce",["get","render_height"],10],"fill-extrusion-color":"#d0c8c0"}}}},
          {{"id":"name","type":"symbol","source":"openmaptiles","source-layer":"building",
            "layout":{{"text-field":"Isard","text-font":["Noto Sans Regular"],"text-size":16}}}}]}}"##
    );
    let shared = Arc::new(isard_native::Shared::new(Network::new("isard-native tests", None), 64));
    let loaded = block_on(load_style(&*shared, &NoArchives, StyleInput::Text(&style))).expect("the style");
    let given = isard_native::SharedStyle::default();

    assert!(given.set(Some(loaded)).is_ok(), "the style given once");
    isard_native::add_vectors(&mut map, (&shared, &given), &[], &window.wake()).expect("the vector layers");

    // The middle of the tile 14/8298/5636
    let tiles = f64::from(1u32 << 14);
    let lon = (8298.5 / tiles).mul_add(360.0, -180.0);
    let lat = (std::f64::consts::PI * (1.0 - 2.0 * 5636.5 / tiles))
        .sinh()
        .atan()
        .to_degrees();

    look_at(&mut map, (lon, lat), 16.0, 50.0);
    loads("vector tiles with their labels", &mut map, &window, &empty);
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
