//! The application: its options, its window and event loop (winit), the map it opens (`map`), the engine driven as a
//! page drives it: a frame asked for when the engine or a gesture needs one (`redraw`), drawn at most once per display
//! refresh, the engine's tasks run as answers come in.

#[cfg(test)]
#[path = "../tests/scenes/comparison.rs"]
mod comparison;
mod controls;
mod imagery;
mod map;
#[cfg(target_vendor = "apple")]
mod metal;
mod military;
mod network;
mod picking;
mod placed;
mod profile;
#[cfg(target_os = "ios")]
mod scene;
mod tactical;
mod target;
mod vectors;
#[cfg(target_vendor = "apple")]
mod window;

use controls::Controls;
use isard_bindings_engine::Engine;
use isard_layers::xyz::native::{Images, set_images, set_network};
use isard_system::native::local::run_tasks;
use isard_system::native::{Network, cache_folder};
use map::{Basemap, Map, View};
use network::Wake;
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};
use winit::application::ApplicationHandler;
use winit::dpi::{LogicalSize, PhysicalSize};
use winit::event::{ElementState, KeyEvent, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop, EventLoopProxy};
use winit::keyboard::{KeyCode, PhysicalKey};
use winit::window::{Window, WindowId};

/// The tasks still waiting (a retry's delay) are run again this often while nothing else wakes the loop
const TASK_POLL: Duration = Duration::from_millis(50);
/// The window's size by default (CSS pixels), that of `bun run profile`'s page
const SIZE: (f64, f64) = (1280.0, 800.0);
/// Milliseconds the map loads before a profile's moves (`bun run profile`'s wait)
const PROFILE_WAIT_MS: f64 = 15_000.0;
/// A screenshot's frames with nothing loading, and how long it may load
const SCREENSHOT_QUIET: usize = 30;
const SCREENSHOT_TIMEOUT: Duration = Duration::from_secs(120);

const HELP: &str = "isard-native: the map drawn natively (Metal, Vulkan or DirectX 12 through wgpu)

Usage: isard-native [options]

  --basemap ortho|plan|plan-lambert93   the Géoplateforme's orthophotos (default), PLAN IGN, or PLAN IGN in
                           Lambert-93 reprojected by the engine
  --center LON,LAT         where the camera looks (default 5.7245,45.1850: Grenoble)
  --zoom Z --pitch P --bearing B   (default 14.8, 70, -20)
  --night                  the night (N toggles it)
  --size WxH               the window's size, CSS pixels (default 1280x800)
  --pixel-ratio R          device pixels per CSS pixel (default: the screen's)
  --no-cache               every request to the network (the cache: the platform's cache folder, isard-native)
  --profile[=WAIT_S]       once loaded (15 s by default), the moves of `bun run profile`, their frame times
                           printed, then quits
  --screenshot PATH        no window: the map drawn headless once loaded, written to PATH as a PNG
  --pick X,Y               with --screenshot: what is at this point (CSS pixels) once loaded, printed
  --fly                    with --screenshot on Metal: a fast flight across France first, then how long until it
                           has all loaded (the network's and the uploads' pace)
  --backend wgpu|metal     drawn through wgpu (default) or on Metal without it (macOS)
  --tiles3d URL            a 3D Tiles layer over the map (a tileset.json; again for more), on either backend
  --nitf URL|PATH          a NITF file's images over the basemap, each placed by its corners (again for more),
                           on either backend
  --pointcloud URL         a point cloud over the map (a COPC file, an EPT's ept.json, a Potree's metadata.json or
                           cloud.js; again for more), its CRS the one its file names, on either backend
  --wind PATH              the wind of a GRIB2 or classic NetCDF file (a model's east and north components) as
                           particles over the map, at its first hour, on either backend
  --street-wind U,V        the wind through the streets around the view for a wind far away of U m/s towards the east
                           and V towards the north, between OpenFreeMap's buildings, on either backend
  --model URL|PATH         a glTF binary model (.glb) standing at the view's center on the relief (again for more),
                           through wgpu
  --projected-image JSON   a photo thrown onto the scene from the camera that took it, map.addProjectedImage's options
                           ({\"image\": URL or path, \"camera\": {...}, \"opacity\": 0.8}; again for more), on either backend
  --panoramas JSON         360° photos as panoramas, map.addPanoramas' options ({\"photos\": [{\"url\", \"lonLat\",
                           \"heading\"}], \"backgroundDistance\"}), the first shown, on either backend
  --video JSON             a video in the scene, map.addVideo's options ({\"video\": URL or path, \"klv\": URL or path}
                           for a drone's video thrown from its metadata's cameras, or with a \"camera\" or \"corners\";
                           again for more), playing on the map's clock and looping, its first frame in a
                           screenshot, on either backend (macOS)
  --military JSON          points drawn as their military symbols, addMilitarySymbols' options ({\"data\": a
                           GeoJSON feature collection or a file's path, \"sidc\": [\"get\", \"sidc\"], \"symbol\":
                           {\"uniqueDesignation\": [\"get\", \"name\"]}, \"size\": 28}; again for more), isard's own
                           symbols, on either backend
  --tactical JSON          a plan's tactical graphics, addTacticalGraphics' options with the graphics the page gives
                           tacticalGraphic ({\"graphics\": [{\"sidc\", \"points\": [[lon, lat], …], \"options\":
                           {\"name\", \"width\"}}] or a file's path, \"width\": 2.5, \"fillOpacity\": 0.35,
                           \"textSize\": 13}; again for more), on either backend
  --trees --lamps --furniture   the trees, the street lamps, the street furniture placed in the basemap's tiles
                           around the view, as the SDK's `trees()`, `lamps()`, `furniture()`, on either backend

Drag to pan, right-drag (or Ctrl or Shift and drag) to turn and tilt, scroll or pinch to zoom, rotate two fingers to
turn; the arrows pan, Shift and the arrows turn and tilt; Escape quits.";

/// What draws the map
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Backend {
    /// The engine through wgpu (Metal, Vulkan or DirectX 12)
    Wgpu,
    /// Metal without wgpu (`app::metal`, Apple's systems; the only one on iOS)
    Metal,
}

/// What the command line asks for
struct Options {
    view: View,
    basemap: Basemap,
    night: bool,
    size: (f64, f64),
    pixel_ratio: Option<f64>,
    cache: bool,
    profile: Option<f64>,
    screenshot: Option<String>,
    /// What draws the map (`--backend`)
    backend: Backend,
    /// With `--screenshot`: what is at this point (CSS pixels) once loaded, printed (`--pick`)
    pick: Option<(f64, f64)>,
    /// With `--screenshot` on Metal: a fast flight first, then the time until it has loaded (`--fly`)
    fly: bool,
    /// 3D Tiles layers over the map, by their tilesets' URLs (`--tiles3d`)
    tiles3d: Vec<String>,
    /// NITF files, by their URLs (`--nitf`, a path made a `file://` URL): each image a raster layer over the basemap
    nitf: Vec<String>,
    /// Point clouds over the map, by their files' URLs (`--pointcloud`)
    point_clouds: Vec<String>,
    /// Things placed in the basemap's tiles around the view (`--trees`, `--lamps`, `--furniture`)
    placed: Vec<placed::Things>,
    /// The wind of a model's file over the map (`--wind`)
    wind: Option<String>,
    /// The wind through the streets for a wind far away towards the east and the north, m/s (`--street-wind`)
    street_wind: Option<[f64; 2]>,
    /// Model layers, by their files' URLs (`--model`, a path made a `file://` URL)
    models: Vec<String>,
    /// Photos thrown onto the scene, `map.addProjectedImage`'s options as JSON (`--projected-image`)
    projected_images: Vec<String>,
    /// 360° photos as panoramas, `map.addPanoramas`' options as JSON (`--panoramas`)
    panoramas: Option<String>,
    /// Videos in the scene, `map.addVideo`'s options as JSON (`--video`)
    videos: Vec<String>,
    /// Military symbols, `addMilitarySymbols`' options as JSON (`--military`)
    military: Vec<String>,
    /// Tactical graphics, `addTacticalGraphics`' options and the graphics as JSON (`--tactical`)
    tactical: Vec<String>,
}

impl Options {
    #[expect(clippy::too_many_lines, reason = "one arm per option, read in turn")]
    fn parse(mut args: impl Iterator<Item = String>) -> Result<Self, String> {
        let mut options = Self {
            view: View::default(),
            basemap: Basemap::Ortho,
            night: false,
            size: SIZE,
            pixel_ratio: None,
            cache: true,
            profile: None,
            screenshot: None,
            backend: Backend::Wgpu,
            pick: None,
            fly: false,
            tiles3d: Vec::new(),
            nitf: Vec::new(),
            point_clouds: Vec::new(),
            placed: Vec::new(),
            wind: None,
            street_wind: None,
            models: Vec::new(),
            projected_images: Vec::new(),
            panoramas: None,
            videos: Vec::new(),
            military: Vec::new(),
            tactical: Vec::new(),
        };
        let number = |value: Option<String>, name: &str| {
            value
                .and_then(|v| v.parse::<f64>().ok())
                .filter(|v| v.is_finite())
                .ok_or(format!("{name}: a number"))
        };

        while let Some(arg) = args.next() {
            match arg.as_str() {
                "--basemap" => {
                    options.basemap = match args.next().as_deref() {
                        Some("ortho") => Basemap::Ortho,
                        Some("plan") => Basemap::Plan,
                        Some("plan-lambert93") => Basemap::PlanLambert93,
                        _ => return Err("--basemap: ortho, plan or plan-lambert93".into()),
                    };
                }
                "--center" => {
                    let value = args.next().unwrap_or_default();
                    let (lon, lat) = value.split_once(',').ok_or("--center: LON,LAT")?;

                    options.view.center = [
                        number(Some(lon.to_owned()), "--center")?,
                        number(Some(lat.to_owned()), "--center")?,
                    ];
                }
                "--zoom" => options.view.zoom = number(args.next(), "--zoom")?,
                "--pitch" => options.view.pitch = number(args.next(), "--pitch")?,
                "--bearing" => options.view.bearing = number(args.next(), "--bearing")?,
                "--night" => options.night = true,
                "--size" => {
                    let value = args.next().unwrap_or_default();
                    let (w, h) = value.split_once('x').ok_or("--size: WxH")?;

                    options.size = (
                        number(Some(w.to_owned()), "--size")?,
                        number(Some(h.to_owned()), "--size")?,
                    );
                }
                "--pixel-ratio" => options.pixel_ratio = Some(number(args.next(), "--pixel-ratio")?),
                "--no-cache" => options.cache = false,
                "--backend" => match args.next().as_deref() {
                    Some("wgpu") => options.backend = Backend::Wgpu,
                    Some("metal") if cfg!(target_vendor = "apple") => options.backend = Backend::Metal,
                    _ => return Err("--backend: wgpu, or metal on Apple's systems".into()),
                },
                "--screenshot" => options.screenshot = Some(args.next().ok_or("--screenshot: a path")?),
                "--pick" => {
                    let value = args.next().unwrap_or_default();
                    let (x, y) = value.split_once(',').ok_or("--pick: X,Y")?;

                    options.pick = Some((
                        number(Some(x.to_owned()), "--pick")?,
                        number(Some(y.to_owned()), "--pick")?,
                    ));
                }
                "--fly" => options.fly = true,
                "--trees" => options.placed.push(placed::Things::Trees),
                "--lamps" => options.placed.push(placed::Things::Lamps),
                "--furniture" => options.placed.push(placed::Things::Furniture),
                "--tiles3d" => options.tiles3d.push(args.next().ok_or("--tiles3d: a tileset's URL")?),
                "--nitf" => options
                    .nitf
                    .push(model_url(args.next().ok_or("--nitf: a NITF file's URL or path")?)?),
                "--pointcloud" => options
                    .point_clouds
                    .push(args.next().ok_or("--pointcloud: a point cloud's URL")?),
                "--wind" => options.wind = Some(args.next().ok_or("--wind: a GRIB2 or NetCDF file's path")?),
                "--street-wind" => {
                    let value = args.next().unwrap_or_default();
                    let (u, v) = value.split_once(',').ok_or("--street-wind: U,V")?;

                    options.street_wind = Some([
                        number(Some(u.to_owned()), "--street-wind")?,
                        number(Some(v.to_owned()), "--street-wind")?,
                    ]);
                }
                "--model" => options
                    .models
                    .push(model_url(args.next().ok_or("--model: a model's URL or path")?)?),
                "--projected-image" => options
                    .projected_images
                    .push(args.next().ok_or("--projected-image: its options as JSON")?),
                "--panoramas" => options.panoramas = Some(args.next().ok_or("--panoramas: their options as JSON")?),
                "--video" => options.videos.push(args.next().ok_or("--video: its options as JSON")?),
                "--military" => options
                    .military
                    .push(args.next().ok_or("--military: its options as JSON")?),
                "--tactical" => options
                    .tactical
                    .push(args.next().ok_or("--tactical: its options as JSON")?),
                "--profile" => options.profile = Some(PROFILE_WAIT_MS),
                "--help" | "-h" => return Err(HELP.into()),
                other => match other.strip_prefix("--profile=") {
                    Some(seconds) => options.profile = Some(number(Some(seconds.to_owned()), "--profile")? * 1000.0),
                    None => return Err(format!("{other}: unknown\n\n{HELP}")),
                },
            }
        }

        Ok(options)
    }
}

/// What wakes the event loop from the threads: an answer, an image, a tile is in
#[derive(Debug)]
struct Arrived;

/// The application: its options, its window and map once the event loop runs
struct App {
    options: Options,
    proxy: EventLoopProxy<Arrived>,
    /// Set by the threads when they wake the loop, cleared when it handles it: one event for many answers
    woken: Arc<AtomicBool>,
    window: Option<Arc<Window>>,
    running: Option<Running>,
}

/// The map in its window
struct Running {
    engine: Engine,
    map: Map,
    controls: Controls,
    picking: picking::Picking,
    profile: Option<profile::Profile>,
    started: Instant,
}

impl Running {
    /// Milliseconds since the start
    fn now(&self) -> f64 {
        self.started.elapsed().as_secs_f64() * 1000.0
    }
}

impl App {
    /// What the threads call once something is in
    fn wake(&self) -> Wake {
        let (proxy, woken) = (self.proxy.clone(), self.woken.clone());

        Arc::new(move || {
            if !woken.swap(true, Ordering::AcqRel) {
                let _ = proxy.send_event(Arrived);
            }
        })
    }

    fn start(&mut self, event_loop: &ActiveEventLoop) -> Result<(), String> {
        let (width, height) = self.options.size;
        let attributes = Window::default_attributes()
            .with_title("isard")
            .with_inner_size(LogicalSize::new(width, height));
        let window = Arc::new(event_loop.create_window(attributes).map_err(|e| e.to_string())?);
        let PhysicalSize { width: pw, height: ph } = window.inner_size();
        let asked = window.clone();
        let mut engine = Engine::windowed(window.clone(), (pw, ph), true, Rc::new(move || asked.request_redraw()))?;
        let ratio = self.options.pixel_ratio.unwrap_or_else(|| window.scale_factor());

        engine.resize(f64::from(pw) / ratio, f64::from(ph) / ratio, ratio);

        let map = open(&mut engine, &self.options, &self.wake())?;
        let started = Instant::now();

        eprintln!("isard-native: {} at {pw}×{ph} device pixels", engine.backend());
        self.running = Some(Running {
            engine,
            map,
            controls: Controls::default(),
            picking: picking::Picking::default(),
            profile: self.options.profile.map(|wait| profile::Profile::new(0.0, wait)),
            started,
        });
        window.request_redraw();
        self.window = Some(window);

        Ok(())
    }

    /// A frame: the engine's tasks, the moves going on, the tiles ready uploaded, the map drawn
    fn frame(&mut self, event_loop: &ActiveEventLoop) {
        let (Some(window), Some(running)) = (&self.window, &mut self.running) else {
            return;
        };
        let start = cpu_time::ThreadTime::now();
        let now = running.now();
        let size = running.engine.camera_as_moved();
        let size = (size.width, size.height);

        run_tasks();

        let mut again = false;

        if let Some(profile) = &mut running.profile {
            if profile.step(&mut running.engine, now, size) {
                again = true;
            } else {
                print!(
                    "{}",
                    profile.report(&format!(
                        "isard-native ({})",
                        target::MapTarget::backend(&running.engine)
                    ))
                );
                event_loop.exit();

                return;
            }
        }
        running.map.update(&mut running.engine, now);
        // A video playing shows its next frame at the map's next one
        again |= running.map.plays();

        let drawn = cpu_time::ThreadTime::now();

        running.engine.render();

        let render = drawn.elapsed().as_secs_f64() * 1000.0;

        running.engine.poll_device();
        if let Some(profile) = &mut running.profile {
            profile.frame(&running.engine, now, render, start.elapsed().as_secs_f64() * 1000.0);
        }
        if again {
            window.request_redraw();
        }
    }
}

impl ApplicationHandler<Arrived> for App {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.window.is_some() {
            return;
        }
        if let Err(error) = self.start(event_loop) {
            eprintln!("isard-native: {error}");
            event_loop.exit();
        }
    }

    fn user_event(&mut self, _: &ActiveEventLoop, _: Arrived) {
        self.woken.store(false, Ordering::Release);
        // The tasks whose answers came in go on: those done ask for a frame (the engine's `redraw`)
        run_tasks();
        // The buildings' tiles: uploaded at the next frame
        if let (Some(window), Some(running)) = (&self.window, &self.running)
            && running.map.waiting()
        {
            window.request_redraw();
        }
    }

    fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
        // A task waiting for a delay (a retry) wakes nothing: the loop looks again a little later
        let waiting = run_tasks() > 0;
        // The picking's answers taken without drawing a frame (as the page polls them), looked for again soon
        let picking = self
            .running
            .as_mut()
            .is_some_and(|running| running.picking.update(&mut running.engine));

        event_loop.set_control_flow(if picking {
            ControlFlow::WaitUntil(Instant::now() + picking::POLL)
        } else if waiting {
            ControlFlow::WaitUntil(Instant::now() + TASK_POLL)
        } else {
            ControlFlow::Wait
        });
    }

    fn window_event(&mut self, event_loop: &ActiveEventLoop, _: WindowId, event: WindowEvent) {
        let Some(window) = self.window.clone() else {
            return;
        };

        if let WindowEvent::RedrawRequested = event {
            self.frame(event_loop);

            return;
        }

        let Some(running) = &mut self.running else {
            return;
        };
        let scale = window.scale_factor();
        let ratio = self.options.pixel_ratio.unwrap_or(scale);
        let engine = &mut running.engine;
        let moved = match event {
            WindowEvent::CloseRequested
            | WindowEvent::KeyboardInput {
                event:
                    KeyEvent {
                        physical_key: PhysicalKey::Code(KeyCode::Escape),
                        state: ElementState::Pressed,
                        ..
                    },
                ..
            } => {
                event_loop.exit();
                false
            }
            WindowEvent::Resized(size) => {
                engine.resize(f64::from(size.width) / ratio, f64::from(size.height) / ratio, ratio);
                true
            }
            WindowEvent::ModifiersChanged(modifiers) => {
                running.controls.modifiers(modifiers.state());
                false
            }
            WindowEvent::CursorMoved { position, .. } => {
                let at = (position.x / ratio, position.y / ratio);

                running.picking.moved(engine, at);
                running.controls.cursor(engine, at)
            }
            WindowEvent::MouseInput { state, button, .. } => {
                if button == winit::event::MouseButton::Left {
                    running.picking.button(engine, state == ElementState::Pressed);
                }
                running.controls.button(engine, button, state);
                true
            }
            WindowEvent::MouseWheel { delta, .. } => {
                running.controls.wheel(engine, delta, scale);
                true
            }
            WindowEvent::PinchGesture { delta, .. } => {
                running.controls.pinch(engine, delta);
                true
            }
            WindowEvent::RotationGesture { delta, .. } => {
                Controls::rotation(engine, delta);
                true
            }
            WindowEvent::KeyboardInput {
                event:
                    KeyEvent {
                        physical_key: PhysicalKey::Code(code),
                        state,
                        repeat,
                        ..
                    },
                ..
            } => {
                if code == KeyCode::KeyN {
                    if state == ElementState::Pressed && !repeat {
                        running.map.toggle_night(engine);
                    }
                    state == ElementState::Pressed
                } else {
                    running.controls.key(engine, code, state)
                }
            }
            WindowEvent::Focused(false) => {
                Controls::unfocused(engine);
                false
            }
            _ => false,
        };

        if moved {
            window.request_redraw();
        }
    }
}

/// The threads the machine runs at once
fn available_threads() -> usize {
    std::thread::available_parallelism().map_or(4, std::num::NonZero::get)
}

/// The map of `options` on `engine`: its network and image decoder, its layers
fn open(engine: &mut Engine, options: &Options, wake: &Wake) -> Result<Map, String> {
    let http = Network::new(
        network::USER_AGENT,
        if options.cache {
            cache_folder("isard-native")
        } else {
            None
        },
    );

    set_network(Some(Rc::new(network::Requests::new(&http, wake))));
    set_images(Images::new(available_threads() / 2, wake).map_err(|e| e.to_string())?);

    let models = http.clone();
    let images = http.clone();
    let mut map = Map::open(
        engine,
        (&options.view, options.basemap, options.night),
        &options.placed,
        http,
        wake,
    )?;

    // The 3D Tiles layers asked for, over the map, their contents loaded on threads as the page's decoding workers load
    // them
    if !options.tiles3d.is_empty() {
        engine.set_tiles3d_tasks(Box::new(tiles3d_threads(models.clone(), wake)?));
    }
    for url in &options.tiles3d {
        engine.add_tiles3d(url.clone(), 16.0, None, None, None)?;
    }
    // The NITF files asked for: each image a raster layer in the grid of its corners, as the SDK's `addNitf` adds them
    for url in &options.nitf {
        add_nitf(engine, &DiskOrNetwork(models.clone()), url)?;
    }
    // The point clouds asked for, their contents loaded on threads as the page's decoding workers load them
    if !options.point_clouds.is_empty() {
        engine.set_point_cloud_tasks(Box::new(point_cloud_threads(models.clone(), wake)?));
    }
    for url in &options.point_clouds {
        let crs = (
            isard_bindings_engine::own_or_built_in(None),
            isard_bindings_engine::PointCloudCrs::default(),
        );

        engine.add_point_cloud(Some(url.clone()), crs)?;
    }
    // The wind asked for, its particles moving
    if let Some(path) = &options.wind {
        let fields = wind_fields(path)?;
        let id = engine.add_flow(None, None)?;

        if let Some(flow) = engine.flow_mut(id) {
            flow.set_fields(fields);
            flow.set_playing(true);
        }
    }
    // The street wind asked for, its squares solved on threads as the page's decoding workers solve them
    if let Some(wind) = options.street_wind {
        engine.set_street_wind_tasks(Box::new(street_wind_threads(models.clone(), wake)?));

        let id = engine.add_street_wind(None, None)?;

        engine.set_street_wind_streets(id, street_wind_streets());
        engine.set_street_wind(id, wind);
        if let Some(flow) = engine.flow_mut(id) {
            flow.set_style(&street_wind_style());
            flow.set_playing(true);
        }
    }
    // The model layers asked for, their files loaded on threads as the page's decoding workers load them, each model
    // standing at the view's center on the relief; a `.dae` read as COLLADA
    if !options.models.is_empty() {
        engine.set_model_tasks(Box::new(model_threads(models.clone(), wake)?));
    }
    for url in &options.models {
        let format = url.to_ascii_lowercase().ends_with(".dae").then(|| "collada".to_owned());
        let id = engine.add_models(url.clone(), None, format, None, None);
        let [lon, lat] = options.view.center;

        engine.set_model_instances(id, Some(vec![lon, lat, 0.0, 0.0, 0.0, 0.0, 1.0]));
    }
    // The images in the scene asked for, through the engine's calls as the page makes them
    for json in &options.projected_images {
        let (projected, image) = imagery::projected_image(json, &images)?;
        let id = engine.add_scene_image()?;
        let place = serde_json::json!({ "camera": projected.camera }).to_string();

        engine.set_scene_image_place(id, &place)?;
        engine.set_scene_image_opacity(id, projected.opacity.unwrap_or(1.0));
        engine.set_scene_image_frame(id, image.pixels(), image.dimensions());
    }
    // Shown once the relief under it is known (`Map::update`)
    if let Some(json) = &options.panoramas {
        let shown = imagery::panorama(json, &images)?;
        let id = engine.add_panoramas();

        engine.set_panorama_opacity(id, shown.opacity);
        map.panorama = Some((id, shown));
    }
    for json in &options.videos {
        let video = imagery::video(json, &images, options.screenshot.is_some())?;
        let id = engine.add_scene_image()?;
        let place = match &video.options.corners {
            Some(corners) => serde_json::json!({ "corners": corners }),
            None => serde_json::json!({ "camera": video.options.camera }),
        };

        engine.set_scene_image_place(id, &place.to_string())?;
        engine.set_scene_image_opacity(id, video.options.opacity.unwrap_or(1.0));
        if !video.klv.is_empty() {
            engine.set_scene_image_klv(id, &video.klv);
        }
        map.videos.push((id, video));
    }
    // The tactical graphics asked for, under the units as on the page
    for json in &options.tactical {
        tactical::add_tactical_graphics(engine, json, &mut tactical::glyphs_from(&models))?;
    }
    // The military symbols asked for, drawn by isard's own symbols
    for json in &options.military {
        military::add_military_symbols(engine, json)?;
    }

    Ok(map)
}

/// The threads loading the model layers' files (`isard_layers::city::models::file`) through `http`, or from the disk
/// for a `--model` path
fn model_threads(http: Network, wake: &Wake) -> Result<isard_system::native::threads::Threads<()>, String> {
    let files = DiskOrNetwork(http);

    isard_system::native::threads::Threads::new(
        2,
        "isard models",
        |_| Ok(()),
        move |input, ()| {
            isard_system::native::block_on(isard_layers::city::models::file::download_and_decode(&files, input))
        },
        wake,
    )
    .map_err(|e| e.to_string())
}

/// The threads loading the 3D Tiles layers' contents (`isard_layers::city::tiles3d::task`) through `http`, or from the
/// disk for a `file://` URL: a quarter of the machine's threads, at least two
pub(crate) fn tiles3d_threads(
    http: Network,
    wake: &Wake,
) -> Result<isard_system::native::threads::Threads<()>, String> {
    let files = DiskOrNetwork(http);

    isard_system::native::threads::Threads::new(
        (available_threads() / 4).max(2),
        "isard 3d tiles",
        |_| Ok(()),
        move |input, ()| {
            isard_system::native::block_on(isard_layers::city::tiles3d::task::download_and_decode(&files, input))
        },
        wake,
    )
    .map_err(|e| e.to_string())
}

/// The threads loading the point clouds' contents (`isard_layers::lidar::task`: heads, hierarchy pages, nodes decoded
/// into vertices) through `http`, or from the disk for a `file://` URL: a quarter of the machine's threads, at least two
pub(crate) fn point_cloud_threads(
    http: Network,
    wake: &Wake,
) -> Result<isard_system::native::threads::Threads<()>, String> {
    let files = DiskOrNetwork(http);

    isard_system::native::threads::Threads::new(
        (available_threads() / 4).max(2),
        "isard point clouds",
        |_| Ok(()),
        move |input, ()| isard_system::native::block_on(isard_layers::lidar::task::download_and_decode(&files, input)),
        wake,
    )
    .map_err(|e| e.to_string())
}

/// The threads solving the street wind layers' squares (`isard_layers::fields::street_wind`), their tiles downloaded
/// through `http`
pub(crate) fn street_wind_threads(
    http: Network,
    wake: &Wake,
) -> Result<isard_system::native::threads::Threads<()>, String> {
    isard_system::native::threads::Threads::new(
        2,
        "isard street wind",
        |_| Ok(()),
        move |input, ()| {
            isard_system::native::block_on(isard_layers::fields::street_wind::download_and_solve(&http, input))
        },
        wake,
    )
    .map_err(|e| e.to_string())
}

/// The streets of `--street-wind`: the buildings of OpenFreeMap's Liberty style, as the web's example reads them
pub(crate) fn street_wind_streets() -> isard_layers::fields::street_wind::Streets {
    isard_layers::fields::street_wind::Streets {
        style: "https://tiles.openfreemap.org/styles/liberty".to_owned(),
        ..Default::default()
    }
}

/// The look of `--street-wind`'s trails, the web example's (`examples/wind-streets`): colored from calm to a gale at
/// street level, wide, many and fast enough to read the streets' flow at a glance, 3 m over the ground. The flow
/// layers' default (speeds up to 40 m/s, thin, slow) leaves a city's few m/s as short dark dots
pub(crate) fn street_wind_style() -> isard_layers::fields::layer::FlowStyle {
    let colors = [
        (0.0, "#1d4e89"),
        (2.0, "#2a9d8f"),
        (4.0, "#e9c46a"),
        (7.0, "#e76f51"),
        (10.0, "#9b2226"),
    ];

    isard_layers::fields::layer::FlowStyle {
        colors: colors.iter().map(|&(speed, color)| (speed, color.to_owned())).collect(),
        width: 2.5,
        height: 3.0,
        speed: 120.0,
        density: 90.0,
        ..Default::default()
    }
}

/// A NITF file's images over the map (`--nitf`), each a raster layer whose grid is placed by the image's corners
/// (`isard_layers::xyz::nitf`). The file is read whole here, once; the engine then makes its tiles from it
fn add_nitf(engine: &mut Engine, files: &DiskOrNetwork, url: &str) -> Result<(), String> {
    let layers = isard_system::native::block_on(isard_layers::xyz::nitf::layers(files, url))
        .map_err(|error| format!("--nitf {url}: {error}"))?;

    for layer in layers.into_iter().flatten() {
        let corners = isard_layers::xyz::nitf::Corners::from(layer.corners);
        let grid = isard_layers::xyz::grid::Grid::new(
            layer.grid.matrices.iter().map(Into::into).collect(),
            layer.grid.bounds,
            Box::new(corners),
        );

        // Its zooms those of its grid, its colors as they are
        engine.add_raster(
            layer.url,
            None,
            None,
            None,
            1.0,
            1.0,
            None,
            None,
            None,
            Some(isard_layers::xyz::grid::GridSource::Known(std::rc::Rc::new(grid))),
            None,
        );
    }

    Ok(())
}

/// A model's URL as `--model` gives it: a URL as it is, a path made a `file://` URL of its absolute path
fn model_url(given: String) -> Result<String, String> {
    if given.contains("://") {
        return Ok(given);
    }

    let path = std::path::absolute(&given).map_err(|e| format!("--model {given}: {e}"))?;

    Ok(format!("file://{}", path.display()))
}

/// The model files' and 3D Tiles contents' `Fetch`: a `file://` URL (a `--model` path) read from the disk by the
/// application, the crates opening no files; any other URL through the network
struct DiskOrNetwork(Network);

impl isard_system::Fetch for DiskOrNetwork {
    type Body = Vec<u8>;

    fn fetch(
        &self,
        request: &isard_system::Request,
    ) -> impl Future<Output = Result<Option<Vec<u8>>, isard_system::FetchError>> {
        let answer = match request.url.strip_prefix("file://") {
            Some(path) => match std::fs::read(path) {
                Ok(bytes) => Ok(Some(bytes)),
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
                Err(error) => Err(isard_system::FetchError::Network(format!("{path}: {error}"))),
            },
            None => self.0.get_blocking(request),
        };

        std::future::ready(answer)
    }
}

/// The map drawn headless once loaded, its frame written to `path` as a PNG (`--screenshot`)
fn screenshot(options: &Options, path: &str) -> Result<(), String> {
    let ratio = options.pixel_ratio.unwrap_or(1.0);
    let (width, height) = (
        (options.size.0 * ratio).round() as u32,
        (options.size.1 * ratio).round() as u32,
    );
    let mut engine = Engine::headless(width, height, true, Rc::new(|| {}))?;

    engine.resize(options.size.0, options.size.1, ratio);

    let mut map = open(&mut engine, options, &(Arc::new(|| {}) as Wake))?;
    let started = Instant::now();
    let mut quiet = 0;

    while quiet < SCREENSHOT_QUIET {
        if started.elapsed() > SCREENSHOT_TIMEOUT {
            return Err(format!("still loading after {} s", SCREENSHOT_TIMEOUT.as_secs()));
        }
        run_tasks();
        map.update(&mut engine, 0.0);

        let loading = engine.render();

        engine.poll_device();
        quiet = if loading || map.waiting() { 0 } else { quiet + 1 };
        std::thread::sleep(Duration::from_millis(16));
    }

    if let Some(at) = options.pick {
        let picked = picking::pick_once(&mut engine, at, |engine| {
            engine.render();
            engine.poll_device();

            Ok(())
        })?;

        println!("picked at {},{}: {picked}", at.0, at.1);
    }

    let frame = engine.read_frame().ok_or("no frame read back")?;

    image::save_buffer(path, frame.pixels(), width, height, image::ColorType::Rgba8).map_err(|e| e.to_string())
}

/// Runs the application with the command line's arguments
pub fn main() {
    let options = match Options::parse(std::env::args().skip(1)) {
        Ok(options) => options,
        Err(message) => {
            eprintln!("{message}");
            std::process::exit(2);
        }
    };
    #[cfg(target_vendor = "apple")]
    if options.backend == Backend::Metal || cfg!(target_os = "ios") {
        let metal = metal::Options {
            view: options.view,
            basemap: options.basemap,
            cache: options.cache,
            night: options.night,
            fly: options.fly,
            pick: options.pick,
            profile: options.profile,
            size: options.size,
            screenshot: options
                .screenshot
                .clone()
                .map(|path| (path, options.pixel_ratio.unwrap_or(1.0))),
            tiles3d: options.tiles3d.clone(),
            point_clouds: options.point_clouds.clone(),
            placed: options.placed.clone(),
            wind: options.wind.clone(),
            street_wind: options.street_wind,
            projected_images: options.projected_images.clone(),
            panoramas: options.panoramas.clone(),
            videos: options.videos.clone(),
            military: options.military.clone(),
            tactical: options.tactical.clone(),
        };

        if let Err(error) = metal::run(metal) {
            eprintln!("isard-native: {error}");
            std::process::exit(1);
        }

        return;
    }
    if let Some(path) = &options.screenshot {
        if let Err(error) = screenshot(&options, path) {
            eprintln!("isard-native: {error}");
            std::process::exit(1);
        }

        return;
    }

    let event_loop = match EventLoop::<Arrived>::with_user_event().build() {
        Ok(event_loop) => event_loop,
        Err(error) => {
            eprintln!("isard-native: {error}");
            std::process::exit(1);
        }
    };
    let mut app = App {
        options,
        proxy: event_loop.create_proxy(),
        woken: Arc::default(),
        window: None,
        running: None,
    };

    if let Err(error) = event_loop.run_app(&mut app) {
        eprintln!("isard-native: {error}");
        std::process::exit(1);
    }
}

/// The wind of a model's file (`--wind`): read into grids, its east and north components paired by time
///
/// # Errors
///
/// The file cannot be read, or is neither GRIB2 nor classic NetCDF
fn wind_fields(path: &str) -> Result<Vec<isard_layers::fields::wind::TimedField>, String> {
    let bytes = std::fs::read(path).map_err(|e| format!("--wind {path}: {e}"))?;
    let grids = isard_layers::fields::read(&bytes)?;

    Ok(isard_layers::fields::wind::wind_fields(
        &grids,
        &isard_layers::fields::wind::WindComponents::default(),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(args: &[&str]) -> Result<Options, String> {
        Options::parse(args.iter().map(|&a| a.to_owned()))
    }

    #[test]
    fn options_read_the_view_and_the_switches() {
        let options = parse(&[
            "--basemap",
            "plan",
            "--center",
            "2.33,48.87",
            "--zoom",
            "16.8",
            "--no-cache",
        ])
        .expect("valid");

        assert_eq!(options.basemap, Basemap::Plan);
        assert_eq!((options.view.center, options.view.zoom), ([2.33, 48.87], 16.8));
        assert!(!options.cache && options.profile.is_none());
        assert_eq!(parse(&["--profile=20"]).expect("valid").profile, Some(20_000.0));
        assert_eq!(parse(&["--size", "800x600"]).expect("valid").size, (800.0, 600.0));
    }

    #[test]
    fn options_refuse_what_they_do_not_know() {
        assert!(parse(&["--zoom", "near"]).is_err());
        assert!(parse(&["--basemap", "satellite"]).is_err());
        assert!(parse(&["--center", "2.33"]).is_err());
        assert!(parse(&["--frobnicate"]).is_err_and(|e| e.contains(HELP)));
    }
}
