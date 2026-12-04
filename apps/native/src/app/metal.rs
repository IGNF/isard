//! The map drawn on Metal without wgpu (`--backend metal`, #528): the engine without a GPU (`isard_engine::map::Map`:
//! its camera, its raster layers over the relief, its frame prepared) drawn by `isard-metal` from the frame's graph
//! (`isard_graphic_engine::renderer::frame::walk`) into the window's `CAMetalLayer`. What it shows so far: the basemap over the relief,
//! the sky and the globe, the buildings raised from OpenFreeMap's tiles (`buildings`, the same as on wgpu: they feed
//! the map through `MapTarget`), moved with the mouse (a drag pans, the wheel zooms round the cursor, a right drag
//! turns and tilts), lit by the sun of a summer evening with its shadows (`isard_scene::shadows`), with the labels of
//! OpenFreeMap's tiles (`labels`, placed at once each frame); the night (`--night`, N toggles it), the streets lit.

use super::buildings::{Buildings, Template};
use super::labels::Labels;
use super::map::{Basemap, View};
use super::network::{self, Shared, Wake};
use super::target::{MapTarget, Picked};
use super::{Arrived, images};
use isard_core::view::camera::{ReliefTops, View as CameraView};
use isard_data::style::TileStyles;
use isard_engine::host::native::{run_tasks, set_decoder, set_network};
use isard_engine::layer::SceneLayer;
use isard_engine::map::{FrameHooks, Layers, Map, Slot, Step};
use isard_engine::navigation::Ground;
use isard_engine::probe::{CameraProbes, Probe, SIDE, Solid};
use isard_engine::raster::{DrawContext, RasterOptions, RasterSource, terrain_geoid, terrain_levels};
use isard_graphic_engine::renderer::draw::Resources;
use isard_graphic_engine::renderer::frame::{Scene, Targets, depth_node, walk};
use isard_graphic_engine::renderer::graph::{Layering, Listed};
use isard_graphic_engine::renderer::picking::{self, Block, Drawn, Requests};
use isard_layers::vector_tiles::pick::PickedFeature;
use isard_metal::draw::Renderer;
use isard_metal::raster::HostImages;
use isard_rhi::memory::{Gpu, Image, TargetFormat};
use isard_scene::backdrop::Backdrop;
use isard_scene::depth_copy::{DepthCopy, Due};
use isard_scene::ground::{Grid, Look};
use isard_scene::shadows::{Shadows, Sun};
use isard_system::native::{Network, cache_folder};
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, ProtocolObject};
use objc2_quartz_core::{CAMetalDrawable, CAMetalLayer};
use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Instant;
use winit::application::ApplicationHandler;
use winit::dpi::{LogicalSize, PhysicalPosition};
use winit::event::{ElementState, MouseButton, MouseScrollDelta, StartCause, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop, EventLoopProxy};
use winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};
use winit::window::{Window, WindowId};

/// A flight's frames (`--fly`: three seconds at 60 frames a second) and how far east it goes (degrees of longitude)
const FLIGHT_FRAMES: u32 = 180;
const FLIGHT_DEGREES: f64 = 6.0;
/// The largest texture of Apple's GPUs (pixels): the glyph atlas's limit
const LARGEST_TEXTURE: u32 = 16_384;
/// The frame's background where nothing is drawn: the application's (`map::BACKGROUND`)
const CLEAR: [f64; 4] = {
    let [r, g, b] = super::map::BACKGROUND;

    [r as f64, g as f64, b as f64, 1.0]
};
/// The source tiles kept in memory for the levels cut from them (the application's, as on wgpu)
const SOURCE_TILES: usize = 64;
/// Degrees a right drag turns and tilts per CSS pixel
const TURN: f64 = 0.3;
/// Zoom levels a line of the wheel moves, and a pixel of a trackpad's scroll
const WHEEL_LINE: f64 = 0.25;
const WHEEL_PIXEL: f64 = 0.005;

/// The map's engine on Metal: its layers the scene's (`SceneLayer`), nothing of the backend's beside a raster's tiles
type MetalMap = Map<dyn SceneLayer, ()>;

/// The map's view, basemap and cache, as the command line asks
pub struct Options {
    pub view: View,
    pub basemap: Basemap,
    pub cache: bool,
    pub night: bool,
    pub fly: bool,
    /// With `screenshot`: what is at this point (CSS pixels) once loaded, printed (`--pick`)
    pub pick: Option<(f64, f64)>,
    /// The scripted moves profiled once the map has loaded this long (ms, `--profile`), then the application quits
    pub profile: Option<f64>,
    pub size: (f64, f64),
    /// No window: the map drawn once loaded, written to this path as a PNG (`--screenshot`), at this pixel ratio
    pub screenshot: Option<(String, f64)>,
    /// 3D Tiles layers over the map, by their tilesets' URLs (`--tiles3d`)
    pub tiles3d: Vec<String>,
}

/// Runs the map on Metal in a window until it is closed
///
/// # Errors
///
/// No Metal device, or the window's event loop could not run
pub fn run(options: Options) -> Result<(), String> {
    if let Some((path, ratio)) = &options.screenshot {
        return screenshot(&options, path, *ratio);
    }

    // iOS 27 stops an app without a scene: its scene's delegate, which the Info.plist names, registered first
    #[cfg(target_os = "ios")]
    super::scene::register();

    let event_loop = EventLoop::<Arrived>::with_user_event()
        .build()
        .map_err(|e| e.to_string())?;
    let mut app = App {
        options,
        proxy: event_loop.create_proxy(),
        woken: Arc::default(),
        running: None,
    };

    event_loop.run_app(&mut app).map_err(|e| e.to_string())
}

struct App {
    options: Options,
    proxy: EventLoopProxy<Arrived>,
    woken: Arc<AtomicBool>,
    running: Option<Running>,
}

/// The map's ground (`Relief`) from a `Drawing`'s fields: the camera's state (`map.nav`) stays free to move by it
macro_rules! relief {
    ($drawing:expr) => {
        Relief {
            terrain: &$drawing.map.terrain,
            copy: Some((&$drawing.depth_copy, $drawing.renderer.memory(), $drawing.ratio)),
        }
    };
}

/// The map in its window
struct Running {
    window: Arc<Window>,
    layer: Retained<CAMetalLayer>,
    drawing: Drawing,
    /// The cursor (CSS pixels), and the button held with where it was pressed
    cursor: (f64, f64),
    held: Option<(MouseButton, (f64, f64))>,
    /// The fingers on the screen (CSS pixels), by their id
    touches: Vec<(u64, glam::DVec2)>,
    /// What is under the pointer, hovered and clicked (as on wgpu)
    picking: super::picking::Picking,
    /// The scripted moves profiled (`--profile`), as on wgpu
    profile: Option<super::profile::Profile>,
}

/// The screen-space error (CSS pixels) above which a 3D tile is refined, as the page's default
const TILES3D_ERROR: f64 = 16.0;

/// The map on Metal: the renderer, the engine's map, its sky and globe, the frame graph's targets
pub struct Drawing {
    renderer: Renderer,
    map: MetalMap,
    backdrop: Backdrop,
    targets: Targets,
    /// Asks for a frame (what the rasters call once their tiles are in)
    redraw: Rc<dyn Fn()>,
    started: Instant,
    /// The buildings raised from OpenFreeMap's tiles, fed once a frame (the application's, as on wgpu)
    buildings: Option<Buildings>,
    /// The sun of a summer evening and its shadows, or the night (the application's, as on wgpu)
    shadows: Shadows,
    /// It is night (N toggles it)
    night: bool,
    /// The labels of OpenFreeMap's tiles, fed once a frame, and their placement (the page's)
    labels: Option<Labels>,
    placement: isard_engine::symbols::Placement,
    /// The camera's depth copied small and read back (`isard_scene::depth_copy`): what is under the cursor, the
    /// camera's pivot and grab on the buildings as on the relief; read by the camera's moves (`Relief::depth_at`)
    depth_copy: RefCell<Option<DepthCopy>>,
    /// Device pixels per CSS pixel, and the frame's size (device pixels), the last frame's
    ratio: f64,
    size: (u32, u32),
    /// The frame's time (ms since the start) and whether the buildings wait for tiles, from its results to its draw
    now: f64,
    waiting: bool,
    /// A frame asked for at this time (the copy of the view the camera stops on, `Due::Later`)
    wake_at: Option<Instant>,
    /// What the map measures by drawing (`isard_engine::probe`: the first surface on the camera's arm, the highest
    /// round its eye), and the target the probes are drawn into (their depth packed, and their depth)
    probe: Option<Probe>,
    probe_target: Option<(Image, Image)>,
    /// The picking requests in flight, and those whose pass the next frame draws (with its lists, as wgpu's pass draws
    /// the last frame's buffers)
    picks: Requests<Pick>,
    unpicked: Vec<u32>,
}

/// A picking request: asked at a screen point (CSS pixels) within a radius, its pass drawn after the next frame; then
/// drawn (None: no layer to draw or off the window, answered from the ground alone) with the ground's position under
/// the point, its pixels read back a frame or two later
enum Pick {
    Asked {
        at: (f64, f64),
        radius: f64,
    },
    Drawn {
        drawn: Option<Drawn>,
        ground: Option<glam::DVec2>,
    },
}

/// Where a frame goes: a window's drawable, presented; or read back (RGBA8, row after row)
pub enum Output<'a> {
    Window(&'a CAMetalLayer),
    ReadBack(&'a mut Vec<u8>),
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
        let window = Arc::new(
            event_loop
                .create_window(
                    Window::default_attributes()
                        .with_title("isard on Metal")
                        .with_inner_size(LogicalSize::new(width, height)),
                )
                .map_err(|e| e.to_string())?,
        );
        let renderer = Renderer::new().ok_or("no Metal device")?;
        let layer = metal_layer(&window, &renderer)?;
        let redraw: Rc<dyn Fn()> = {
            let window = window.clone();

            Rc::new(move || window.request_redraw())
        };
        let drawing = Drawing::open(renderer, &self.options, (&self.wake(), redraw));

        self.running = Some(Running {
            window,
            layer,
            drawing,
            cursor: (0.0, 0.0),
            held: None,
            touches: Vec::new(),
            picking: super::picking::Picking::default(),
            profile: self.options.profile.map(|wait| super::profile::Profile::new(0.0, wait)),
        });

        Ok(())
    }
}

impl ApplicationHandler<Arrived> for App {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.running.is_some() {
            return;
        }
        if let Err(error) = self.start(event_loop) {
            eprintln!("isard-native: {error}");
            event_loop.exit();
        }
    }

    fn user_event(&mut self, _: &ActiveEventLoop, _: Arrived) {
        self.woken.store(false, Ordering::Release);
        run_tasks();
    }

    fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
        let waiting = run_tasks() > 0;
        // The picking's answers taken without drawing a frame, looked for again soon
        let picking = self
            .running
            .as_mut()
            .is_some_and(|running| running.picking.update(&mut running.drawing));
        // A frame asked for later (`Due::Later`): woken then
        let asked = self.running.as_ref().and_then(|running| running.drawing.wake_at);
        let polled = waiting.then(|| Instant::now() + super::TASK_POLL);
        let picked = picking.then(|| Instant::now() + super::picking::POLL);

        event_loop.set_control_flow(match polled.into_iter().chain(picked).chain(asked).min() {
            Some(at) => ControlFlow::WaitUntil(at),
            None => ControlFlow::Wait,
        });
    }

    fn new_events(&mut self, _: &ActiveEventLoop, cause: StartCause) {
        if let (StartCause::ResumeTimeReached { .. }, Some(running)) = (cause, &mut self.running)
            && running.drawing.wake_at.is_some_and(|at| at <= Instant::now())
        {
            running.drawing.wake_at = None;
            running.window.request_redraw();
        }
    }

    fn window_event(&mut self, event_loop: &ActiveEventLoop, _: WindowId, event: WindowEvent) {
        let Some(running) = &mut self.running else {
            return;
        };

        match event {
            WindowEvent::CloseRequested => event_loop.exit(),
            WindowEvent::RedrawRequested => match running.profiled_frame() {
                Ok(true) => {}
                Ok(false) => event_loop.exit(),
                Err(error) => {
                    eprintln!("isard-native: {error}");
                    event_loop.exit();
                }
            },
            WindowEvent::Resized(_) => running.window.request_redraw(),
            WindowEvent::CursorMoved { position, .. } => running.cursor_moved(position),
            WindowEvent::KeyboardInput {
                event:
                    winit::event::KeyEvent {
                        physical_key: winit::keyboard::PhysicalKey::Code(winit::keyboard::KeyCode::KeyN),
                        state: ElementState::Pressed,
                        ..
                    },
                ..
            } => {
                let drawing = &mut running.drawing;

                drawing.night = !drawing.night;
                drawing.shadows.sun = sun(drawing.night);
                running.window.request_redraw();
            }
            WindowEvent::Touch(touch) => running.touched(&touch),
            WindowEvent::MouseInput { state, button, .. } => {
                running.held = (state == ElementState::Pressed).then_some((button, running.cursor));
                if button == MouseButton::Left {
                    running
                        .picking
                        .button(&mut running.drawing, state == ElementState::Pressed);
                }
            }
            WindowEvent::MouseWheel { delta, .. } => {
                let delta = match delta {
                    MouseScrollDelta::LineDelta(_, lines) => f64::from(lines) * WHEEL_LINE,
                    MouseScrollDelta::PixelDelta(pixels) => pixels.y * WHEEL_PIXEL,
                };
                let at = glam::DVec2::new(running.cursor.0, running.cursor.1);
                let drawing = &mut running.drawing;
                let relief = relief!(drawing);

                drawing.map.nav.zoom_at(&relief, delta, at);
                running.window.request_redraw();
            }
            _ => {}
        }
    }
}

impl Running {
    /// A finger pans the map, two zoom round their middle as they part and turn it as they turn
    fn touched(&mut self, touch: &winit::event::Touch) {
        use winit::event::TouchPhase;

        let ratio = self.window.scale_factor();
        let at = glam::DVec2::new(touch.location.x / ratio, touch.location.y / ratio);
        let before = self.touches.clone();

        match touch.phase {
            TouchPhase::Started => self.touches.push((touch.id, at)),
            TouchPhase::Moved => {
                if let Some(finger) = self.touches.iter_mut().find(|(id, _)| *id == touch.id) {
                    finger.1 = at;
                }
            }
            TouchPhase::Ended | TouchPhase::Cancelled => self.touches.retain(|(id, _)| *id != touch.id),
        }
        if touch.phase != TouchPhase::Moved || before.len() != self.touches.len() {
            return;
        }

        let drawing = &mut self.drawing;
        let relief = relief!(drawing);
        let nav = &mut drawing.map.nav;

        match (before.as_slice(), self.touches.as_slice()) {
            ([(_, from)], [(_, to)]) => nav.pan(&relief, *from, *to),
            ([(_, a0), (_, b0)], [(_, a1), (_, b1)]) => {
                let (middle0, middle1) = ((*a0 + *b0) / 2.0, (*a1 + *b1) / 2.0);
                let (apart0, apart1) = (*b0 - *a0, *b1 - *a1);

                nav.pan(&relief, middle0, middle1);
                if apart0.length() > 0.0 && apart1.length() > 0.0 {
                    nav.zoom_at(&relief, (apart1.length() / apart0.length()).log2(), middle1);
                    nav.rotate(-apart1.angle_to(apart0).to_degrees(), 0.0);
                }
            }
            _ => return,
        }
        self.window.request_redraw();
    }

    /// A drag pans the map (the left button), turns and tilts it (the right one)
    fn cursor_moved(&mut self, position: PhysicalPosition<f64>) {
        let ratio = self.window.scale_factor();
        let cursor = (position.x / ratio, position.y / ratio);
        let from = std::mem::replace(&mut self.cursor, cursor);

        self.picking.moved(&mut self.drawing, cursor);

        match self.held {
            Some((MouseButton::Left, _)) => {
                let drawing = &mut self.drawing;
                let relief = relief!(drawing);

                drawing.map.nav.pan(
                    &relief,
                    glam::DVec2::new(from.0, from.1),
                    glam::DVec2::new(cursor.0, cursor.1),
                );
            }
            Some((MouseButton::Right, _)) => {
                self.drawing
                    .map
                    .nav
                    .rotate((cursor.0 - from.0) * TURN, (from.1 - cursor.1) * TURN);
            }
            _ => return,
        }
        self.window.request_redraw();
    }

    /// A frame, the scripted moves stepped before it and timed after it when profiled (`--profile`, the main thread's CPU
    /// time: in the frame's own work, and in the whole of it); false once the profile is printed (the application quits)
    fn profiled_frame(&mut self) -> Result<bool, String> {
        let Some(mut profile) = self.profile.take() else {
            return self.frame().map(|()| true);
        };
        let start = cpu_time::ThreadTime::now();
        let now = self.drawing.started.elapsed().as_secs_f64() * 1000.0;
        let camera = self.drawing.camera_as_moved();

        run_tasks();
        if !profile.step(&mut self.drawing, now, (camera.width, camera.height)) {
            print!(
                "{}",
                profile.report(&format!("isard-native ({})", self.drawing.backend()))
            );

            return Ok(false);
        }

        let drawn = cpu_time::ThreadTime::now();

        self.frame()?;

        let render = drawn.elapsed().as_secs_f64() * 1000.0;

        profile.frame(&self.drawing, now, render, start.elapsed().as_secs_f64() * 1000.0);
        self.profile = Some(profile);
        self.window.request_redraw();

        Ok(true)
    }

    /// The map's frame drawn into the window's layer, another asked for while tiles load
    fn frame(&mut self) -> Result<(), String> {
        let ratio = self.window.scale_factor();
        let size = window_size(&self.window, &self.layer, ratio);
        let loading = self.drawing.frame((size, ratio), Output::Window(&self.layer))?;

        if loading {
            self.window.request_redraw();
        }

        Ok(())
    }
}

/// The native app's frame in the renderer's order (`isard_graphic_engine::renderer::frame`), drawn on Metal
impl isard_graphic_engine::renderer::frame::FrameSource for Drawing {
    type Into<'a> = Output<'a>;

    fn take_results(&mut self) {
        self.now = self.started.elapsed().as_secs_f64() * 1000.0;

        let mut buildings = self.buildings.take();

        self.waiting = buildings.as_mut().is_some_and(|b| b.update(self));

        let mut labels = self.labels.take();

        if let Some(labels) = &mut labels {
            labels.update(self, self.now);
        }
        (self.buildings, self.labels) = (buildings, labels);
        // The probe drawn after the last frame read back (Metal's memory waits for it), a frame asked for while it
        // changes the camera's answers
        if let Some(probe) = &mut self.probe
            && probe.poll(self.renderer.memory(), self.now)
        {
            (self.redraw)();
        }
    }

    fn apply_changes(&mut self) {
        self.follow_camera(self.now);
        self.map.frame += 1;
    }

    fn stream(&mut self) -> Option<f64> {
        let view = self.map.nav.camera.view();
        let moving = self.map.nav.moving(self.now);

        self.map.stream_vector_tiles(&view, moving, self.now)
    }

    fn draw(&mut self, output: Output<'_>) -> Result<bool, String> {
        self.draw_frame(output)
    }

    fn purge(&mut self) {
        self.renderer.memory().release();
    }
}

impl Drawing {
    /// The map of `options` on `renderer`: the network and the image decoder of the application, the relief and the
    /// basemap, the camera where it is asked
    fn open(renderer: Renderer, options: &Options, (wake, redraw): (&Wake, Rc<dyn Fn()>)) -> Self {
        let gpu = renderer.memory();
        let grid = Rc::new(Grid::new(gpu));
        let mut map = MetalMap {
            ground: isard_scene::ground::Ground::new(grid.clone()),
            ..MetalMap::default()
        };
        let mut backdrop = Backdrop::new(gpu, grid);
        let shadows = Shadows::new(gpu, sun(options.night));
        let view = &options.view;
        let http = Network::new(
            network::USER_AGENT,
            if options.cache {
                cache_folder("isard-native")
            } else {
                None
            },
        );

        set_network(Some(Rc::new(network::Requests::new(&http, wake))));
        set_decoder(Some(Rc::new(images::Images::new(super::available_threads() / 2, wake))));

        // The application's Earth, globe, sky and colors, as on wgpu (`map::Map::open`)
        let (radius, flattening) = super::map::EARTH;

        map.nav.camera.body = isard_geodesy::body::Body {
            radius,
            flattening,
            relief: super::map::RELIEF,
        };
        map.nav.camera.globe = true;
        map.nav.camera.set_zoom_range(0.0, 22.0);
        map.nav.camera.set_max_pitch(70.0);
        map.nav
            .camera
            .set_view(view.center[0], view.center[1], view.zoom, view.pitch, view.bearing);
        backdrop.enabled = true;
        backdrop.halo = isard_scene::backdrop::halo(Some(&super::map::HALO));
        backdrop.color = super::map::GLOBE;
        map.terrain = Some((terrain(gpu, &map), 1.0));
        map.layers
            .add(Slot::Raster(Box::new(basemap(gpu, &map, options.basemap))));

        let mut drawing = Self {
            renderer,
            map,
            backdrop,
            targets: Targets::default(),
            redraw,
            started: Instant::now(),
            buildings: None,
            shadows,
            night: options.night,
            labels: None,
            placement: isard_engine::symbols::Placement::default(),
            depth_copy: RefCell::default(),
            ratio: 1.0,
            size: (1, 1),
            now: 0.0,
            waiting: false,
            wake_at: None,
            probe: None,
            probe_target: None,
            picks: Requests::default(),
            unpicked: Vec::new(),
        };
        let shared = Arc::new(Shared::new(http, SOURCE_TILES));

        let template = Template::default();

        match Buildings::new(&mut drawing, &shared, &template, wake) {
            Ok(buildings) => drawing.buildings = Some(buildings),
            Err(error) => eprintln!("isard-native: the buildings: {error}"),
        }
        match Labels::new(&mut drawing, &shared, &template, wake) {
            Ok(labels) => drawing.labels = Some(labels),
            Err(error) => eprintln!("isard-native: the labels: {error}"),
        }
        // The 3D Tiles layers asked for, the engine's (`isard_engine::tiles3d`), through the GPU's memory
        for url in &options.tiles3d {
            let layer = isard_engine::tiles3d::Tiles3dLayer::new(
                isard_engine::tiles3d::MemoryBackend,
                url.clone(),
                TILES3D_ERROR,
                &drawing.redraw,
            );

            drawing.map.layers.add(Slot::Layer(Box::new(layer)));
        }

        drawing
    }

    /// The map's frame of `size` (device pixels) at `ratio` device pixels per CSS pixel, run by the renderer's frame
    /// function (`isard_graphic_engine::renderer::frame`) into `output`; whether tiles still load
    fn frame(&mut self, (size, ratio): ((u32, u32), f64), output: Output<'_>) -> Result<bool, String> {
        // The window's size: a change the host signals before the frame
        (self.size, self.ratio) = (size, ratio);
        (self.map.nav.camera.width, self.map.nav.camera.height) =
            (f64::from(size.0) / ratio, f64::from(size.1) / ratio);

        let next = isard_graphic_engine::renderer::frame::frame(self, output)?;

        // A frame asked for when a request of the vector tiles is due
        if let Some(due) = next.wake_at {
            let at = Instant::now() + std::time::Duration::from_secs_f64((due - self.now).max(0.0) / 1000.0);

            self.wake_at = Some(self.wake_at.map_or(at, |w| w.min(at)));
        }

        Ok(next.again)
    }

    /// Prepares the map's frame (`Map::prepare_slots`), walks its graph and draws it on Metal into `output`; whether
    /// tiles still load
    fn draw_frame(&mut self, output: Output<'_>) -> Result<bool, String> {
        let (now, size, ratio, waiting) = (self.now, self.size, self.ratio, self.waiting);
        let map = &mut self.map;
        let moving = map.nav.moving(now);
        let view = map.nav.camera.view();

        // One budget for every layer's uploads this frame
        map.start_uploads();

        let ctx = DrawContext {
            view: &view,
            frame: map.frame,
            redraw: &self.redraw,
            moving,
            preload: None,
            loading: map.loading,
            now,
            uploads_until: map.uploads_until,
            relief_tops: map.nav.relief_tops.clone(),
        };
        let gpu = self.renderer.memory();
        let sun_view = self.shadows.sun_view(&view);
        let mut hooks = Hooks {
            night: self.shadows.night(),
            placement: &mut self.placement,
            placing: false,
            gpu,
            view: &view,
            sun: &sun_view,
            pixel_ratio: ratio,
            canvas: size,
            now,
            moving,
        };
        let (steps, loading) = map.prepare_slots(&HostImages(gpu), &ctx, (&[], Vec::new()), &mut hooks);
        let loading = loading || hooks.placing;

        // Within the map's budgets: the tiles least recently drawn past them given back
        map.keep_to_budgets();

        dispatch(&self.renderer, map, &view)?;
        let loading = loading || waiting;

        map.ground.upload(gpu);
        self.backdrop.prepare(
            gpu,
            &view,
            isard_scene::backdrop::depth(&view, map.terrain.as_ref().map(|(_, e)| *e)),
        );
        // The sun's map and the camera's depth: the shadows read them, and the copy of what is under the cursor
        self.targets.prepare(gpu, size, (true, true, false))?;
        if let Some(depth) = self.targets.camera_depth()
            && let Some(ms) = prepare_copy(&mut self.depth_copy, gpu, (depth, size), (&view, ratio), (now, moving))?
        {
            self.wake_at = Some(Instant::now() + std::time::Duration::from_secs_f64(ms / 1000.0));
        }
        if let (Some(depth), Some(map_of_sun)) = (self.targets.camera_depth(), self.targets.sun_map()) {
            let flat = map.terrain.is_none() && view.globe.factor <= 0.0;

            self.shadows
                .prepare(gpu, (&view, &sun_view), (size, flat), (depth, map_of_sun));
        }

        // The ground's stacks and the layers in their order, each layer laid as its state says
        let ground = ground_lists(map, &steps, &view);
        let layers = scene_lists(map, &steps, &ground);
        let depth_copy = self.depth_copy.borrow();
        let scene = Scene {
            view: &view,
            backdrop: Some(self.backdrop.listed()),
            layers,
            copies: &[],
            ground: Vec::new(),
            shadows: Some(self.shadows.drawn(&sun_view)),
            depth_copy: depth_copy.as_ref().map(DepthCopy::listed),
            clip: isard_graphic_engine::renderer::view::NO_CLIP,
        };
        let nodes = walk(&scene, &self.targets);

        let drawn = match output {
            Output::Window(layer) => {
                fit_layer(layer, size, ratio);
                layer.setDrawableSize(objc2_core_foundation::CGSize::new(f64::from(size.0), f64::from(size.1)));

                let drawable = layer.nextDrawable().ok_or("no drawable from the window's layer")?;
                let texture = drawable.texture();

                self.renderer
                    .present(&nodes, (CLEAR, size), (&texture, ProtocolObject::from_ref(&*drawable)))
            }
            Output::ReadBack(pixels) => self
                .renderer
                .draw_nodes(&nodes, &[], CLEAR, size)
                .map(|drawn| *pixels = drawn),
        };

        drop(nodes);
        drop(scene);
        drop(depth_copy);
        drawn?;
        // The next probe the camera or the application asked for, drawn after the frame
        self.run_probe((&steps, &view), now)?;
        self.draw_picks((&steps, &view));

        self.release_tiles(loading);

        Ok(loading)
    }
}

/// The map drawn on Metal without a window once loaded, its frame written to `path` as a PNG (`--screenshot`)
fn screenshot(options: &Options, path: &str, ratio: f64) -> Result<(), String> {
    let size = (
        (options.size.0 * ratio).round() as u32,
        (options.size.1 * ratio).round() as u32,
    );
    let renderer = Renderer::new().ok_or("no Metal device")?;
    let mut drawing = Drawing::open(renderer, options, (&(Arc::new(|| {}) as Wake), Rc::new(|| {})));
    let mut pixels = Vec::new();

    // A fast flight first (`--fly`): the camera east and back over the view's width at each frame, as a hand flinging
    // the map; then the time until everything in view has loaded
    if options.fly {
        let camera = drawing.map.nav.camera.clone();

        for k in 0..FLIGHT_FRAMES {
            let lon = isard_core::view::camera::lon_lat(camera.center).x
                + FLIGHT_DEGREES * (f64::from(k) / f64::from(FLIGHT_FRAMES)).sin();

            drawing.map.nav.camera.set_view(
                lon,
                isard_core::view::camera::lon_lat(camera.center).y,
                camera.zoom,
                camera.pitch,
                camera.bearing,
            );
            run_tasks();
            drawing.frame((size, ratio), Output::ReadBack(&mut pixels))?;
        }
    }

    let started = Instant::now();
    let mut quiet = 0;

    while quiet < super::SCREENSHOT_QUIET {
        if started.elapsed() > super::SCREENSHOT_TIMEOUT {
            return Err(format!("still loading after {} s", super::SCREENSHOT_TIMEOUT.as_secs()));
        }
        run_tasks();

        let loading = drawing.frame((size, ratio), Output::ReadBack(&mut pixels))?;

        quiet = if loading { 0 } else { quiet + 1 };
        std::thread::sleep(std::time::Duration::from_millis(16));
    }

    if options.fly {
        // The quiet frames counted out: when the last tile came in
        let loaded = started.elapsed().as_secs_f64() - f64::from(super::SCREENSHOT_QUIET as u32) * 0.016;

        println!("loaded {loaded:.2} s after the flight");
    }
    if let Some(at) = options.pick {
        let picked = super::picking::pick_once(&mut drawing, at, |drawing| {
            drawing.frame((size, ratio), Output::ReadBack(&mut pixels)).map(|_| ())
        })?;

        println!("picked at {},{}: {picked}", at.0, at.1);
    }

    image::save_buffer(path, &pixels, size.0, size.1, image::ColorType::Rgba8).map_err(|e| e.to_string())
}

/// The lists of the frame's `steps` in their order: the ground's stacks (`ground`, listed for each step drawing one)
/// and each layer's stages and list, laid as its state says
fn scene_lists<'a>(
    map: &'a MetalMap,
    steps: &[Step],
    ground: &'a [Option<isard_graphic_engine::renderer::draw::DrawList>],
) -> Vec<Listed<'a>> {
    let mut layers = Vec::new();

    for (step, ground) in steps.iter().zip(ground) {
        match (step, ground) {
            (Step::Rasters(_), Some(list)) => layers.push(Listed::from((list, &map.ground as &dyn Resources))),
            (Step::Layer(i), _) => {
                let Some((_, Slot::Layer(layer))) = map.layers.get(*i) else {
                    continue;
                };
                let layering = Layering {
                    repeats: layer.repeats(),
                    above_shadows: layer.above_shadows(),
                    columns: None,
                };

                layers.extend(layer.stages().into_iter().chain(std::iter::once(layer.list())).map(
                    |(list, resources)| Listed {
                        list,
                        resources,
                        layering,
                    },
                ));
            }
            _ => {}
        }
    }

    layers
}

/// The camera's `depth` copied this frame when due (`isard_scene::depth_copy`, made on first use): the time after which
/// a frame is wanted (ms), the camera maybe stopped
fn prepare_copy(
    copy: &mut RefCell<Option<DepthCopy>>,
    gpu: &isard_rhi::metal::memory::Memory,
    depth: (isard_rhi::memory::Object, (u32, u32)),
    view: (&CameraView, f64),
    motion: (f64, bool),
) -> Result<Option<f64>, String> {
    let copy = copy.get_mut().get_or_insert_with(|| DepthCopy::new(gpu));

    Ok(match copy.prepare(gpu, depth, view, motion)? {
        Due::Later(ms) => Some(ms),
        Due::Copy | Due::No => None,
    })
}

/// The ground's list of each stack of rasters among `steps` (none for a layer's), from `view`
fn ground_lists(
    map: &MetalMap,
    steps: &[Step],
    view: &CameraView,
) -> Vec<Option<isard_graphic_engine::renderer::draw::DrawList>> {
    steps
        .iter()
        .map(|step| match step {
            Step::Rasters(draw) => Some(map.ground.list(*draw, view)),
            Step::Layer(_) => None,
        })
        .collect()
}

/// The layers' computations before their draws (the 3D Tiles' splats sorted and projected), by `renderer`
fn dispatch(renderer: &Renderer, map: &MetalMap, view: &CameraView) -> Result<(), String> {
    let dispatches: Vec<_> = map
        .layers
        .iter()
        .filter_map(|(_, slot)| match slot {
            Slot::Layer(layer) => layer.dispatches(),
            Slot::Raster(_) => None,
        })
        .collect();

    renderer.dispatch((view, &isard_graphic_engine::renderer::view::NO_CLIP), &dispatches)
}

/// The application's sun (`map::SUN`) by day; at night under the horizon: no shadows, the night's tint, the lights
fn sun(night: bool) -> Sun {
    let (azimuth, altitude, opacity) = super::map::SUN;
    let sun = if night {
        Sun::new(f64::NAN, f64::NAN, 0.0, 1.0)
    } else {
        Sun::new(azimuth, altitude, opacity, 0.0)
    };

    sun.unwrap_or_else(|| unreachable!("the application's sun and night"))
}

impl Drawing {
    /// After the frame: the tiles the rasters and the relief no longer draw let go; whether tiles still load kept
    /// (`loading`: what the probes read, a floor measured while tiles load measured again once all are there)
    fn release_tiles(&mut self, loading: bool) {
        let map = &mut self.map;

        for (_, slot) in &mut map.layers {
            if let Slot::Raster(source) = slot {
                source.release();
            }
        }
        if let Some((terrain, _)) = &mut map.terrain {
            terrain.release();
        }
        map.tiles_loading = loading;
    }

    /// The camera before the frame: the probe drawn after the last frame read back (Metal's memory waits for it), a
    /// frame asked for while it changes the camera's answers; its center down to the relief, its eye kept clear of the
    /// relief and the buildings (`follow_relief`), the probes asked for what it measures
    fn follow_camera(&mut self, now: f64) {
        let mut probes = CameraProbes {
            probe: &mut self.probe,
            now,
            redraw: &*self.redraw,
            carries_ground: self
                .map
                .layers
                .iter()
                .any(|(_, slot)| matches!(slot, Slot::Layer(layer) if layer.carries_ground())),
            tiles_loading: self.map.tiles_loading,
        };

        follow_relief(&mut self.map, &mut probes);
    }

    /// The picking passes asked for since the last frame, drawn after this one from its `steps` and `view`
    fn draw_picks(&mut self, (steps, view): (&[Step], &CameraView)) {
        for id in std::mem::take(&mut self.unpicked) {
            // Given up meanwhile (past the requests in flight)
            let Some(Pick::Asked { at, radius }) = self.picks.take(id) else {
                continue;
            };
            // A pass not drawn is told, the request then answered from the ground alone (as on wgpu)
            let drawn = self
                .draw_pick((steps, view), at, radius)
                .inspect_err(|e| isard_engine::host::warn(&format!("isard-native: the picking pass: {e}")))
                .ok()
                .flatten();
            let ground = self.map.nav.ground_mercator(&relief!(self), at.0, at.1);

            self.picks.put_back(id, Pick::Drawn { drawn, ground });
        }
    }

    /// The pickable layers drawn into a picking pass around `(x, y)` (CSS pixels) within `radius`, over the relief's
    /// depth (the hills hide what lies behind them), from the frame's `steps` and `view`; None with no layer to draw or
    /// off the window
    fn draw_pick(
        &self,
        (steps, view): (&[Step], &CameraView),
        (x, y): (f64, f64),
        radius: f64,
    ) -> Result<Option<Drawn>, String> {
        let map = &self.map;
        let Some(slots) = map.pick_slots(None, false) else {
            return Ok(None);
        };
        let size = (self.size.0 as i32, self.size.1 as i32);
        let cursor = ((x * self.ratio) as i32, (y * self.ratio) as i32);

        if !x.is_finite() || !y.is_finite() || cursor.0 < 0 || cursor.1 < 0 || cursor.0 >= size.0 || cursor.1 >= size.1
        {
            return Ok(None);
        }

        let block = Block::around(cursor, radius * self.ratio, size);
        // The relief's tiles as the frame's first stack of rasters drew them
        let relief = steps.iter().find_map(|step| match step {
            Step::Rasters(draw) if map.terrain.is_some() => Some(map.ground.list(*draw, view)),
            _ => None,
        });
        // `pick_slots` names layers only
        let layers: Vec<_> = slots
            .iter()
            .filter_map(|&(_, slot)| match map.layers.get(slot) {
                Some((_, Slot::Layer(layer))) => Some(layer.list()),
                _ => None,
            })
            .collect();
        let ground = relief.as_ref().map(|list| (list, &map.ground as &dyn Resources));
        let read = self.renderer.pick(view, (ground, &layers), self.size, &block)?;

        Ok(Some(Drawn {
            layers: map.pick_numbering(&slots),
            block,
            read,
        }))
    }

    /// The next probe asked for (`Probe::next`), drawn after the frame of `view` from its `steps`: what of the solid
    /// scene it measures seen from it, into its target, a block round its middle read back (`Look::block`)
    fn run_probe(&mut self, (steps, view): (&[Step], &CameraView), now: f64) -> Result<(), String> {
        let relief = Relief {
            terrain: &self.map.terrain,
            copy: None,
        };
        let center = self.map.nav.camera.center;
        let Some(look) = self
            .probe
            .as_mut()
            .and_then(|probe| probe.next((view, center), &relief, now))
        else {
            return Ok(());
        };
        let gpu = self.renderer.memory();

        if self.probe_target.is_none() {
            self.probe_target = Some((
                gpu.target(TargetFormat::Packed, (SIDE, SIDE))?,
                gpu.target(TargetFormat::Depth, (SIDE, SIDE))?,
            ));
        }

        let (relief_drawn, layers_drawn) = match look.solid {
            Solid::All | Solid::Observed => (true, true),
            Solid::Relief => (true, false),
            Solid::Layers | Solid::Floor => (false, true),
        };
        let map = &self.map;
        let ground: Vec<Option<isard_graphic_engine::renderer::draw::DrawList>> = steps
            .iter()
            .map(|step| match step {
                Step::Rasters(draw) if relief_drawn && map.terrain.is_some() => {
                    Some(map.ground.list(*draw, &look.view))
                }
                _ => None,
            })
            .collect();
        let layers: Vec<Listed<'_>> = scene_lists(map, steps, &ground)
            .into_iter()
            .filter(|listed| {
                let of_ground = std::ptr::addr_eq(listed.resources, &map.ground as &dyn Resources);

                if of_ground {
                    relief_drawn
                } else {
                    // The floor: the layers carrying their own ground alone (none natively yet)
                    layers_drawn && (look.solid != Solid::Floor)
                }
            })
            .collect();
        let (color, depth) = self
            .probe_target
            .as_ref()
            .unwrap_or_else(|| unreachable!("the probe's target made above"));
        // Asked before it is drawn: the commands drawing it copy it once done (`Memory::encode_reads`)
        let read = gpu.read(color, isard_engine::probe::Look::block());

        self.renderer
            .draw_off_frame(&[depth_node(&look.view, (color, depth), layers, "probe")])?;

        if let Some(probe) = &mut self.probe {
            probe.sent(look, view.clone(), read);
        }

        Ok(())
    }
}

/// The camera's center down to the relief under it, the relief's tops made again as finer relief comes in (what the
/// tiles' selection lifts them to)
fn follow_relief(map: &mut MetalMap, probes: &mut CameraProbes<'_>) {
    if let Some((terrain, exaggeration)) = &map.terrain
        && terrain.generation() != map.nav.relief_followed
    {
        map.nav.relief_tops = ReliefTops::new(terrain.tops(*exaggeration));
        map.nav.relief_followed = terrain.generation();
    }

    let relief = Relief {
        terrain: &map.terrain,
        copy: None,
    };

    map.nav.follow_relief(&relief, probes, map.terrain.is_some());
    map.nav.keep_eye_clear(&relief, probes, map.terrain.is_some());
}

/// What the camera asks of the map about what it drew (`navigation::Ground`): the relief's tiles kept on the CPU, the
/// last copy of the camera's depth (with the GPU's memory it is read back from, and the device pixels per CSS pixel)
struct Relief<'a> {
    terrain: &'a Option<(RasterSource<()>, f32)>,
    copy: Option<(
        &'a RefCell<Option<DepthCopy>>,
        &'a isard_rhi::metal::memory::Memory,
        f64,
    )>,
}

impl Ground for Relief<'_> {
    fn relief_at(&self, m: glam::DVec2) -> Option<f64> {
        let (source, exaggeration) = self.terrain.as_ref()?;

        source.altitude(m).map(|h| h * f64::from(*exaggeration))
    }

    fn depth_at(&self, x: f64, y: f64) -> Option<(f64, CameraView)> {
        let (copy, gpu, ratio) = self.copy?;
        let mut copy = copy.borrow_mut();
        let copy = copy.as_mut()?;

        // The copies read back since the last frame first (the frame that stopped the camera)
        copy.poll(gpu);

        let (depth, view) = copy.depth_at((x * ratio, y * ratio))?;

        Some((depth, view.clone()))
    }
}

/// What the map's preparation asks of the engine on Metal: its layers the scene's, prepared from the frame alone
struct Hooks<'a> {
    night: f32,
    placement: &'a mut isard_engine::symbols::Placement,
    /// The labels' placement goes on over the next frames, or a layer waits for what it places: another frame
    placing: bool,
    gpu: &'a isard_rhi::metal::memory::Memory,
    view: &'a CameraView,
    sun: &'a CameraView,
    pixel_ratio: f64,
    canvas: (u32, u32),
    now: f64,
    /// The camera moved during the last frames (the 3D Tiles coarser meanwhile)
    moving: bool,
}

impl FrameHooks<dyn SceneLayer, ()> for Hooks<'_> {
    fn place_labels(&mut self, map: &MetalMap, layers: &mut Layers<dyn SceneLayer, ()>) {
        use isard_core::draw::overlay::TilePool;

        let relief = map.terrain.as_ref().map(|(source, e)| (source as &dyn TilePool, *e));

        self.placing = self.placement.place(
            layers,
            (&map.nav.camera, self.view),
            relief,
            (self.now, self.moving),
            isard_engine::symbols::Placing::Camera,
        );
    }

    fn prepare_layer(
        &mut self,
        map: &MetalMap,
        layer: &mut (dyn SceneLayer + 'static),
        drape: Option<&RasterSource<()>>,
    ) -> bool {
        use isard_core::draw::overlay::TilePool;

        let frame = isard_scene::Frame {
            gpu: self.gpu,
            camera: &map.nav.camera,
            view: self.view,
            sun: Some(self.sun),
            pixel_ratio: self.pixel_ratio,
            relief: map.terrain.as_ref().map(|(source, e)| (source as &dyn TilePool, *e)),
            drape: drape.map(|source| source as &dyn TilePool),
            night: self.night,
            canvas: self.canvas,
            effect_ids: false,
            images: isard_scene::Images {
                glyphs: map.glyphs.as_ref().map(isard_engine::symbols::GlyphAtlas::bound),
                icons: map.icons.as_ref().map(isard_engine::symbols::IconAtlas::bound),
                ..isard_scene::Images::default()
            },
            now: self.now,
            float_targets: true,
        };

        // What a layer loading its own tiles reads besides (the 3D Tiles): the map's budgets
        layer.prepare_loading(&frame, &map.frame_loading(self.moving))
    }
}

/// The IGN relief, raised by the geoid height (heights above the ellipsoid), on the camera's body
fn terrain(gpu: &isard_rhi::metal::memory::Memory, map: &MetalMap) -> RasterSource<()> {
    let body = map.nav.camera.body;
    let (min_z, max_z) = terrain_levels(&body, Some(super::map::TERRAIN_MAX_ZOOM));

    RasterSource::new(
        gpu,
        RasterOptions {
            url: super::map::TERRAIN.to_owned(),
            min_z,
            max_z,
            ground: true,
            elevation: true,
            body,
            geoid: terrain_geoid(Some(true), &body),
            size: 256,
            loader: None,
            blank: Rc::from([]),
        },
        Look {
            opacity: 1.0,
            saturation: 1.0,
            clip: isard_engine::raster::UNCLIPPED,
        },
    )
}

/// The Géoplateforme's basemap (orthophotos or PLAN IGN) from its WMTS, its blank tiles (known to the engine) counted
/// as none
fn basemap(gpu: &isard_rhi::metal::memory::Memory, map: &MetalMap, basemap: Basemap) -> RasterSource<()> {
    let (layer, format) = basemap.layer();

    RasterSource::new(
        gpu,
        RasterOptions {
            url: format!("{}&LAYER={layer}&FORMAT={format}", super::map::WMTS),
            min_z: 0,
            max_z: 19,
            ground: true,
            elevation: false,
            body: map.nav.camera.body,
            geoid: false,
            size: 256,
            loader: None,
            blank: std::rc::Rc::from([]),
        },
        Look {
            opacity: 1.0,
            saturation: 1.0,
            clip: isard_engine::raster::UNCLIPPED,
        },
    )
}

/// The window's view given a `CAMetalLayer` on the renderer's device, BGRA8 (what `Renderer::present` copies into)
fn metal_layer(window: &Window, renderer: &Renderer) -> Result<Retained<CAMetalLayer>, String> {
    let handle = window.window_handle().map_err(|e| e.to_string())?;
    let layer = CAMetalLayer::new();

    layer.setDevice(Some(renderer.device()));
    layer.setPixelFormat(objc2_metal::MTLPixelFormat::BGRA8Unorm);
    layer.setFramebufferOnly(true);
    layer.setContentsScale(window.scale_factor());

    match handle.as_raw() {
        // SAFETY: the window's view (an NSView, alive as long as the window), given the layer it draws through
        RawWindowHandle::AppKit(appkit) => unsafe {
            let view: &AnyObject = appkit.ns_view.cast().as_ref();
            let _: () = objc2::msg_send![view, setWantsLayer: true];
            let _: () = objc2::msg_send![view, setLayer: &*layer];
        },
        // SAFETY: the window's view (a UIView, alive as long as the window): its own layer stays, the Metal layer
        // over it, made the view's size at each frame (`fit_layer`)
        RawWindowHandle::UiKit(uikit) => unsafe {
            let view: &AnyObject = uikit.ui_view.cast().as_ref();
            let own: *mut AnyObject = objc2::msg_send![view, layer];
            let _: () = objc2::msg_send![own, addSublayer: &*layer];

            #[cfg(target_os = "ios")]
            super::scene::window_opened(view);
        },
        _ => return Err("neither an AppKit nor a UIKit window".into()),
    }

    Ok(layer)
}

/// The frame's size (device pixels): on iOS the view's whole layer, under the safe areas too (winit's sizes leave them
/// out), else the window's inner size
fn window_size(window: &Window, layer: &CAMetalLayer, ratio: f64) -> (u32, u32) {
    let size = window.inner_size();

    if !cfg!(target_os = "ios") {
        return (size.width, size.height);
    }

    // The topmost layer over the Metal layer: the window's, the whole screen (winit's view stops at the safe areas)
    let top = std::iter::successors(layer.superlayer(), |above| above.superlayer()).last();
    let bounds = top.map(|top| top.bounds());

    bounds.map_or((size.width, size.height), |b| {
        (
            (b.size.width * ratio).round() as u32,
            (b.size.height * ratio).round() as u32,
        )
    })
}

/// The Metal layer made the window's size (`size` device pixels at `ratio`): over a `UIKit` view, a sublayer laid by
/// hand; an `AppKit` view's own layer follows the view
fn fit_layer(layer: &CAMetalLayer, size: (u32, u32), ratio: f64) {
    use objc2_core_foundation::{CGPoint, CGRect, CGSize};

    if cfg!(target_os = "ios") {
        layer.setFrame(CGRect::new(
            CGPoint::new(0.0, 0.0),
            CGSize::new(f64::from(size.0) / ratio, f64::from(size.1) / ratio),
        ));
    }
}

/// The map on Metal as the application's layers feed it (the buildings), through `isard-engine`'s API
impl MapTarget for Drawing {
    fn add_vector_tiles(&mut self) -> Result<u32, String> {
        let layer = isard_scene::cartography::vectors::VectorLayer::new(self.renderer.memory());

        Ok(self.map.layers.add(Slot::Layer(Box::new(layer))))
    }

    fn set_vector_sublayers(
        &mut self,
        id: u32,
        kinds: &[u8],
        zooms: &[f64],
        visible: &[u8],
        dashes: &[f32],
        opacities: &[f32],
        caps: &[u8],
        lit: &[u8],
        joins: &[f32],
        translates: &[f32],
        patterned: &[u8],
    ) {
        self.map.set_vector_sublayers(
            id,
            &isard_core::cartography::vector_layer::SublayerArrays {
                kinds,
                zooms,
                visible,
                dashes,
                opacities,
                caps,
                lit,
                joins,
                translates,
                patterned,
            },
        );
    }

    fn camera_as_moved(&self) -> isard_core::view::camera::Camera {
        let mut camera = self.map.nav.camera.clone();

        if let Some((pitch, zoom)) = self.map.nav.held {
            (camera.pitch, camera.zoom) = (pitch, zoom);
        }

        camera
    }

    fn set_vector_tile_loading(&mut self, id: u32, first_level: u8, deepest: u8, reach: f64) {
        let source = isard_layers::vector_tiles::source::VectorTileSource { first_level, deepest };

        self.map.set_vector_tile_loading(id, source, reach);
    }

    fn take_vector_tile_work(&mut self, id: u32) -> isard_graphic_engine::streaming::Work {
        self.map.take_vector_tile_work(id)
    }

    fn vector_tile_failed(&mut self, id: u32, key: u32) {
        let now = self.started.elapsed().as_secs_f64() * 1000.0;

        self.map.vector_tile_failed(id, key, now);
    }

    fn set_vector_tile_mesh(
        &mut self,
        id: u32,
        key: u32,
        points: &[f64],
        ring_start: &[u32],
        polygon_start: &[u32],
        polygon_feature: &[u32],
        fill_start: &[u32],
        vertices: &[u8],
        indices: &[u32],
        fill_ranges: &[u32],
        prism: bool,
        pieces: &[u8],
        line_table: &[f32],
        line_ranges: &[u32],
        blocks: &[u8],
        block_indices: &[u32],
        block_ranges: &[u32],
        bounds: &[f64],
        feature_sublayer: &[u16],
    ) -> Result<bool, String> {
        self.map.set_vector_tile_mesh(
            self.renderer.memory(),
            (id, key),
            &isard_engine::api::TileMesh {
                points,
                ring_start,
                polygon_start,
                polygon_feature,
                fill_start,
                vertices,
                indices,
                fill_ranges,
                prism,
                pieces,
                line_table,
                line_ranges,
                blocks,
                block_indices,
                block_ranges,
                bounds,
                feature_sublayer,
            },
        )
    }

    fn set_vector_tile_styles(&mut self, id: u32, key: u32, styles: &TileStyles) {
        let texels = isard_graphic_engine::renderer::feature_texels(styles, &[]);

        self.map
            .set_vector_tile_texels(self.renderer.memory(), (id, key), &texels);
    }

    fn add_symbols(&mut self) -> Result<u32, String> {
        let layer = isard_scene::cartography::symbols::SymbolLayer::new(self.renderer.memory())?;

        Ok(self.map.layers.add(Slot::Layer(Box::new(layer))))
    }

    fn set_glyph_pages(&mut self, width: i32, height: i32, pages: i32) -> Result<(), String> {
        self.map
            .set_glyph_pages(self.renderer.memory(), (width, height, pages), LARGEST_TEXTURE)
    }

    fn update_glyph_page(&mut self, page: i32, x: i32, y: i32, width: i32, height: i32, data: &[u8]) {
        self.map
            .update_glyph_page(self.renderer.memory(), page, (x, y, width, height), data);
    }

    fn set_symbol_layer(
        &mut self,
        id: u32,
        size: &[f32],
        opacity: &[f32],
        min_zoom: f64,
        max_zoom: f64,
        visible: bool,
        occluded: bool,
    ) {
        self.map
            .set_symbol_layer(id, (size, opacity), (min_zoom, max_zoom), (visible, occluded));
    }

    fn set_symbols(
        &mut self,
        id: u32,
        anchors: &[f64],
        boxes: &[f32],
        styles: &[f32],
        quads: &[f32],
        paths: &[f64],
    ) -> Result<(), String> {
        self.map
            .set_symbols(self.renderer.memory(), id, (anchors, boxes, styles), (quads, paths))
    }

    fn bounds(&self) -> Box<[f64]> {
        Box::new(self.map.bounds())
    }

    fn set_camera(&mut self, lon: f64, lat: f64, zoom: f64, pitch: f64, bearing: f64) {
        let nav = &mut self.map.nav;

        nav.held = None;
        nav.camera.first_person = None;
        nav.camera.set_view(lon, lat, zoom, pitch, bearing);
        nav.control = isard_engine::navigation::Control::App;
    }

    fn ground_mercator(&self, x: f64, y: f64) -> Option<glam::DVec2> {
        self.map.nav.ground_mercator(&relief!(self), x, y)
    }

    // The frame's whole GPU time, from its commands' own times (no part apart, unlike wgpu's timestamps)
    fn set_gpu_timing(&mut self, on: bool) -> bool {
        self.renderer.set_timing(on)
    }

    // The last frame measured: its number, then one part, the frame's whole (code 8)
    fn gpu_timings(&self) -> Vec<f64> {
        self.renderer
            .gpu_time()
            .map(|(frame, ms)| vec![frame as f64, 8.0, -1.0, ms])
            .unwrap_or_default()
    }

    fn backend(&self) -> String {
        "Metal (isard-metal)".to_owned()
    }

    fn has_vector_tile_source(&mut self, id: u32, source_tile: [u32; 3]) -> bool {
        self.map.has_vector_tile_source(id, source_tile)
    }

    fn set_vector_tile_features(
        &mut self,
        tile: (u32, u32),
        (source_tile, source): ([u32; 3], Option<Box<[u8]>>),
        layer_names: Vec<String>,
        features: &[u32],
    ) -> bool {
        self.map
            .set_vector_tile_features(tile, (source_tile, source.map(Arc::from)), layer_names, features)
    }

    // Drawn after the next frame, with its lists
    fn request_pick(&mut self, x: f64, y: f64, radius: f64) -> u32 {
        let id = self.picks.push(Pick::Asked { at: (x, y), radius });

        self.unpicked.push(id);
        (self.redraw)();

        id
    }

    fn take_pick(&mut self, id: u32) -> Picked {
        let Some(pick) = self.picks.take(id) else {
            return Picked::OnItsWay;
        };
        let Pick::Drawn { drawn, ground } = &pick else {
            self.picks.put_back(id, pick);

            return Picked::OnItsWay;
        };
        let Some(pixels) = picking::pixels(self.renderer.memory(), drawn.as_ref()) else {
            self.picks.put_back(id, pick);

            return Picked::OnItsWay;
        };
        let drawn = drawn.as_ref().map(|drawn| (drawn, pixels.as_slice()));

        Picked::Answered(self.map.picked(drawn, *ground, None))
    }

    fn vector_feature(&mut self, id: u32, feature: (u32, u32)) -> Result<Option<(usize, PickedFeature)>, String> {
        self.map.vector_feature(id, feature).map_err(|error| error.to_string())
    }
}
