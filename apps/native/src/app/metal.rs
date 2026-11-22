//! The map drawn on Metal without wgpu (`--backend metal`, #528): the engine without a GPU (`isard_engine::map::Map`:
//! its camera, its raster layers over the relief, its frame prepared) drawn by `isard-metal` from the frame's graph
//! (`isard_scene::graph::walk`) into the window's `CAMetalLayer`. What it shows so far: the basemap over the relief,
//! the sky and the globe, moved with the mouse (a drag pans, the wheel zooms round the cursor, a right drag turns and
//! tilts). The buildings, the labels, the sun and the night stay the wgpu backend's for now.

use super::map::{Basemap, View};
use super::network::{self, Wake};
use super::{Arrived, images};
use isard_core::draw::Resources;
use isard_core::draw::gpu::Gpu;
use isard_core::draw::graph::Listed;
use isard_core::view::camera::{ReliefTops, View as CameraView};
use isard_engine::host::native::{run_tasks, set_decoder, set_network};
use isard_engine::layer::SceneLayer;
use isard_engine::map::{FrameHooks, Layers, Map, Slot, Step};
use isard_engine::navigation::{Arm, EyeTop, Ground, Probes};
use isard_engine::raster::{DrawContext, RasterOptions, RasterSource, terrain_geoid, terrain_levels};
use isard_metal::draw::Renderer;
use isard_scene::backdrop::Backdrop;
use isard_scene::graph::{Scene, Targets, walk};
use isard_scene::ground::{Grid, Look};
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, ProtocolObject};
use objc2_quartz_core::{CAMetalDrawable, CAMetalLayer};
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Instant;
use winit::application::ApplicationHandler;
use winit::dpi::{LogicalSize, PhysicalPosition};
use winit::event::{ElementState, MouseButton, MouseScrollDelta, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop, EventLoopProxy};
use winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};
use winit::window::{Window, WindowId};

/// The frame's background where nothing is drawn (the space behind the globe draws over it)
const CLEAR: [f64; 4] = [0.02, 0.02, 0.05, 1.0];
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
    pub size: (f64, f64),
    /// No window: the map drawn once loaded, written to this path as a PNG (`--screenshot`), at this pixel ratio
    pub screenshot: Option<(String, f64)>,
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

/// The map in its window
struct Running {
    window: Arc<Window>,
    layer: Retained<CAMetalLayer>,
    drawing: Drawing,
    /// The cursor (CSS pixels), and the button held with where it was pressed
    cursor: (f64, f64),
    held: Option<(MouseButton, (f64, f64))>,
}

/// The map on Metal: the renderer, the engine's map, its sky and globe, the frame graph's targets
struct Drawing {
    renderer: Renderer,
    map: MetalMap,
    backdrop: Backdrop,
    targets: Targets,
    /// Asks for a frame (what the rasters call once their tiles are in)
    redraw: Rc<dyn Fn()>,
    started: Instant,
}

/// Where a frame goes: a window's drawable, presented; or read back (RGBA8, row after row)
enum Output<'a> {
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

        event_loop.set_control_flow(if waiting {
            ControlFlow::WaitUntil(Instant::now() + super::TASK_POLL)
        } else {
            ControlFlow::Wait
        });
    }

    fn window_event(&mut self, event_loop: &ActiveEventLoop, _: WindowId, event: WindowEvent) {
        let Some(running) = &mut self.running else {
            return;
        };

        match event {
            WindowEvent::CloseRequested => event_loop.exit(),
            WindowEvent::RedrawRequested => {
                if let Err(error) = running.frame() {
                    eprintln!("isard-native: {error}");
                    event_loop.exit();
                }
            }
            WindowEvent::Resized(_) => running.window.request_redraw(),
            WindowEvent::CursorMoved { position, .. } => running.cursor_moved(position),
            WindowEvent::MouseInput { state, button, .. } => {
                running.held = (state == ElementState::Pressed).then_some((button, running.cursor));
            }
            WindowEvent::MouseWheel { delta, .. } => {
                let delta = match delta {
                    MouseScrollDelta::LineDelta(_, lines) => f64::from(lines) * WHEEL_LINE,
                    MouseScrollDelta::PixelDelta(pixels) => pixels.y * WHEEL_PIXEL,
                };
                let at = glam::DVec2::new(running.cursor.0, running.cursor.1);
                let map = &mut running.drawing.map;
                let relief = Relief(&map.terrain);

                map.nav.zoom_at(&relief, delta, at);
                running.window.request_redraw();
            }
            _ => {}
        }
    }
}

impl Running {
    /// A drag pans the map (the left button), turns and tilts it (the right one)
    fn cursor_moved(&mut self, position: PhysicalPosition<f64>) {
        let ratio = self.window.scale_factor();
        let cursor = (position.x / ratio, position.y / ratio);
        let from = std::mem::replace(&mut self.cursor, cursor);

        match self.held {
            Some((MouseButton::Left, _)) => {
                let map = &mut self.drawing.map;
                let relief = Relief(&map.terrain);

                map.nav.pan(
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

    /// The map's frame drawn into the window's layer, another asked for while tiles load
    fn frame(&mut self) -> Result<(), String> {
        let size = self.window.inner_size();
        let loading = self.drawing.frame(
            ((size.width, size.height), self.window.scale_factor()),
            Output::Window(&self.layer),
        )?;

        if loading {
            self.window.request_redraw();
        }

        Ok(())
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
        let view = &options.view;
        let http = network::Http::new(if options.cache { network::cache_folder() } else { None });

        set_network(Some(Rc::new(network::Requests::new(&http, wake))));
        set_decoder(Some(Rc::new(images::Images::new(super::available_threads() / 2, wake))));

        backdrop.enabled = true;
        map.nav
            .camera
            .set_view(view.center[0], view.center[1], view.zoom, view.pitch, view.bearing);
        map.nav.camera.set_max_pitch(70.0);
        map.terrain = Some((terrain(gpu, &map), 1.0));
        map.layers
            .add(Slot::Raster(Box::new(basemap(gpu, &map, options.basemap))));

        Self {
            renderer,
            map,
            backdrop,
            targets: Targets::default(),
            redraw,
            started: Instant::now(),
        }
    }

    /// Prepares the map's frame of `size` (device pixels) at `ratio` device pixels per CSS pixel
    /// (`Map::prepare_slots`), walks its graph and draws it on Metal into `output`; whether tiles still load
    fn frame(&mut self, (size, ratio): ((u32, u32), f64), output: Output<'_>) -> Result<bool, String> {
        let map = &mut self.map;

        (map.nav.camera.width, map.nav.camera.height) = (f64::from(size.0) / ratio, f64::from(size.1) / ratio);
        map.frame += 1;
        follow_relief(map);

        let now = self.started.elapsed().as_secs_f64() * 1000.0;
        let moving = map.nav.moving(now);
        let view = map.nav.camera.view();
        let ctx = DrawContext {
            view: &view,
            frame: map.frame,
            redraw: &self.redraw,
            moving,
            preload: None,
            loading: map.loading,
            now,
            relief_tops: map.nav.relief_tops.clone(),
        };
        let gpu = self.renderer.memory();

        gpu.release();

        let (steps, loading) = map.prepare_slots(gpu, &ctx, (&[], Vec::new()), &mut Hooks);

        map.ground.upload(gpu);
        self.backdrop.prepare(
            gpu,
            &view,
            isard_scene::backdrop::depth(&view, map.terrain.as_ref().map(|(_, e)| *e)),
        );
        self.targets.prepare(gpu, size, (false, false, false))?;

        // The ground's stacks in their order (no layer over them yet)
        let lists: Vec<_> = steps
            .iter()
            .filter_map(|step| match step {
                Step::Rasters(draw) => Some(map.ground.list(*draw, &view)),
                Step::Layer(_) => None,
            })
            .collect();
        let scene = Scene {
            view: &view,
            backdrop: Some(&self.backdrop),
            layers: lists
                .iter()
                .map(|list| Listed::from((list, &map.ground as &dyn Resources)))
                .collect(),
            copies: &[],
            ground: Vec::new(),
            shadows: None,
            clip: isard_core::draw::view::NO_CLIP,
        };
        let nodes = walk(&scene, &self.targets);

        match output {
            Output::Window(layer) => {
                layer.setDrawableSize(objc2_core_foundation::CGSize::new(f64::from(size.0), f64::from(size.1)));

                let drawable = layer.nextDrawable().ok_or("no drawable from the window's layer")?;
                let texture = drawable.texture();

                self.renderer
                    .present(&nodes, (CLEAR, size), (&texture, ProtocolObject::from_ref(&*drawable)))?;
            }
            Output::ReadBack(pixels) => *pixels = self.renderer.draw_nodes(&nodes, &[], CLEAR, size)?,
        }
        for (_, slot) in &mut map.layers {
            if let Slot::Raster(source) = slot {
                source.release();
            }
        }
        if let Some((terrain, _)) = &mut map.terrain {
            terrain.release();
        }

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
    let started = Instant::now();
    let mut quiet = 0;
    let mut pixels = Vec::new();

    while quiet < super::SCREENSHOT_QUIET {
        if started.elapsed() > super::SCREENSHOT_TIMEOUT {
            return Err(format!("still loading after {} s", super::SCREENSHOT_TIMEOUT.as_secs()));
        }
        run_tasks();

        let loading = drawing.frame((size, ratio), Output::ReadBack(&mut pixels))?;

        quiet = if loading { 0 } else { quiet + 1 };
        std::thread::sleep(std::time::Duration::from_millis(16));
    }

    image::save_buffer(path, &pixels, size.0, size.1, image::ColorType::Rgba8).map_err(|e| e.to_string())
}

/// The camera's center down to the relief under it, the relief's tops made again as finer relief comes in (what the
/// tiles' selection lifts them to)
fn follow_relief(map: &mut MetalMap) {
    if let Some((terrain, exaggeration)) = &map.terrain
        && terrain.generation() != map.nav.relief_followed
    {
        map.nav.relief_tops = ReliefTops::new(terrain.tops(*exaggeration));
        map.nav.relief_followed = terrain.generation();
    }

    let relief = Relief(&map.terrain);

    map.nav.follow_relief(&relief, &mut NoProbes, map.terrain.is_some());
    map.nav.keep_eye_clear(&relief, &mut NoProbes, map.terrain.is_some());
}

/// The relief as the camera asks it (`navigation::Ground`): its tiles kept on the CPU; no depth read back yet
struct Relief<'a>(&'a Option<(RasterSource<()>, f32)>);

impl Ground for Relief<'_> {
    fn relief_at(&self, m: glam::DVec2) -> Option<f64> {
        let (source, exaggeration) = self.0.as_ref()?;

        source.altitude(m).map(|h| h * f64::from(*exaggeration))
    }

    fn depth_at(&self, _: f64, _: f64) -> Option<(f64, CameraView)> {
        None
    }
}

/// No probe drawn yet: the camera settles on the relief alone
struct NoProbes;

impl Probes for NoProbes {
    fn under_center(&mut self, _: glam::DVec2) -> Option<f64> {
        None
    }

    fn arm(&mut self, _: [f64; 6]) -> Option<Arm> {
        None
    }

    fn top_round_eye(&mut self, _: glam::DVec2, _: f64) -> Option<EyeTop> {
        None
    }
}

/// What the map's preparation asks of the engine on Metal: its layers the scene's, prepared from the frame alone
struct Hooks;

impl FrameHooks<dyn SceneLayer, ()> for Hooks {
    fn place_labels(&mut self, _: &MetalMap, _: &mut Layers<dyn SceneLayer, ()>) {}

    fn prepare_layer(
        &mut self,
        _: &MetalMap,
        _: &mut (dyn SceneLayer + 'static),
        _: Option<&RasterSource<()>>,
    ) -> bool {
        false
    }
}

/// The IGN relief, raised by the geoid height (heights above the ellipsoid), on the camera's body
fn terrain(gpu: &isard_metal::memory::Memory, map: &MetalMap) -> RasterSource<()> {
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

/// The Géoplateforme's basemap (orthophotos or PLAN IGN) from its WMTS, its blank tiles counted as none
fn basemap(gpu: &isard_metal::memory::Memory, map: &MetalMap, basemap: Basemap) -> RasterSource<()> {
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
            blank: super::map::BLANK_TILES
                .as_chunks::<3>()
                .0
                .iter()
                .map(|&[bytes, high, low]| (bytes, u64::from(high) << 32 | u64::from(low)))
                .collect(),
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
    let RawWindowHandle::AppKit(appkit) = handle.as_raw() else {
        return Err("not an AppKit window".into());
    };
    let layer = CAMetalLayer::new();

    layer.setDevice(Some(renderer.device()));
    layer.setPixelFormat(objc2_metal::MTLPixelFormat::BGRA8Unorm);
    layer.setFramebufferOnly(true);
    layer.setContentsScale(window.scale_factor());

    // SAFETY: the window's view (an NSView, alive as long as the window), given the layer it draws through
    unsafe {
        let view: &AnyObject = appkit.ns_view.cast().as_ref();
        let _: () = objc2::msg_send![view, setWantsLayer: true];
        let _: () = objc2::msg_send![view, setLayer: &*layer];
    }

    Ok(layer)
}
