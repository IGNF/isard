//! The map drawn on Metal without wgpu (`--backend metal`, #528): the map and what its layers share (`isard_layers::layered_map::LayeredMap`:
//! its camera, its raster layers over the relief, its frame prepared) drawn by `isard-rhi` from the frame's graph
//! (`isard_graphic_engine::renderer::frame::walk`) into the window's `CAMetalLayer`. What it shows so far: the basemap
//! over the relief, the sky and the globe, the buildings raised from OpenFreeMap's tiles (`vectors`, the same as on
//! wgpu: they feed the map through `MapTarget`), moved by the same controls as on wgpu and on the page
//! (`super::controls`: a drag pans with inertia, the wheel's zoom eased round the cursor, a right drag turns and tilts,
//! the keys ease the camera, W A S D E Q fly at street level), lit by the sun of a summer evening with its shadows
//! (`isard_graphic_engine::renderer::shadows`), with the labels of OpenFreeMap's tiles (`labels`, placed at once each frame); the night
//! (`--night`, N toggles it), the streets lit.

use super::Arrived;
use super::controls::{Controls, Gestures};
use super::map::{Basemap, View};
use super::network::{self, Shared, Wake};
use super::placed::PlacedThings;
use super::target::{MapTarget, Picked};
use super::vectors::{BUILDINGS, LABELS, SharedStyle, VectorLayer};
use isard_analysis::visibility::probe::{Probe, SIDE, Solid};
use isard_analysis::visibility::viewshed::{Reach, relief_tiles};
use isard_graphic_engine::renderer::depth_copy::{DepthCopy, Due};
use isard_graphic_engine::renderer::draw::Resources;
use isard_graphic_engine::renderer::frame::nodes::Renderer;
use isard_graphic_engine::renderer::frame::{Scene, SceneAnalyses, Targets, depth_node, walk};
use isard_graphic_engine::renderer::graph::{Layering, Listed};
use isard_graphic_engine::renderer::ground::{Grid, Look};
use isard_graphic_engine::renderer::meshes::UploadedMesh;
use isard_graphic_engine::renderer::pages::SourcePages;
use isard_graphic_engine::renderer::picking::{self, Block, Drawn, Requests};
use isard_graphic_engine::renderer::projections::projectors::SIDE as PROJECTOR_SIDE;
use isard_graphic_engine::renderer::shadows::{Shadows, Sun};
use isard_graphic_engine::scene::polylines::Polylines;
use isard_graphic_engine::scene::shapes::Polygons;
use isard_layers::backdrop::{self, Backdrop};
use isard_layers::city::models::layer::HeldModels;
use isard_layers::city::native::decode_images;
use isard_layers::city::placed::models::{BuiltInModel, TreeColors};
use isard_layers::city::tiles3d::layer::{Tiles3dHost, Tiles3dLayer, Tiles3dOptions};
use isard_layers::feature_layers::fills::FillLayer;
use isard_layers::feature_layers::lines::LineLayer;
use isard_layers::feature_layers::style::{FeatureStyle, StyledFeatures};
use isard_layers::feature_layers::tables::with_features;
use isard_layers::imagery::klv;
use isard_layers::imagery::layer::{ImageryFrame, NewPlace, PanoramaSet, SceneImage};
use isard_layers::labels::features::{FeatureLabels, Labelling, label_features};
use isard_layers::labels::glyphs;
use isard_layers::labels::layer::SymbolLayer;
use isard_layers::labels::placement::SymbolStyle;
use isard_layers::layered_map::host::LayersHost;
use isard_layers::layered_map::{LayeredMap, Layers};
use isard_layers::lidar::layer::PointCloudLayer;
use isard_layers::maplibre_style::json::Json;
use isard_layers::maplibre_style::sprites::Sprites;
use isard_layers::vector_tiles::loading::VectorTileLoading;
use isard_layers::vector_tiles::loading::labels::LabelImages;
use isard_layers::xyz::layer::{RasterLayer, RasterOptions, as_raster, as_raster_mut};
use isard_layers::xyz::native::{Images, Native, set_images, set_network};
use isard_map::camera::Pose;
use isard_map::camera::View as CameraView;
use isard_map::camera::sunlight;
use isard_map::camera::tiles::TileId;
use isard_map::ground::tiles::ground_view;
use isard_map::map::layer::Layer;
use isard_map::map::update::{FrameHooks, Step};
use isard_map::navigation::controls::{Finger, Key, Scroll};
use isard_map::navigation::{Movement, Navigation, Surfaces};
use isard_rhi::encode::Backend as _;
use isard_rhi::memory::{Gpu, Image, ImageSource, TargetFormat};
use isard_rhi::metal::frame::{Metal, Output as MetalOutput, WINDOW_COLOR};
use isard_system::native::local::run_tasks;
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
use winit::dpi::LogicalSize;
use winit::event::{ElementState, MouseButton, StartCause, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop, EventLoopProxy};
use winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};
use winit::window::{Window, WindowId};

/// A flight's frames (`--fly`: three seconds at 60 frames a second) and how far east it goes (degrees of longitude)
const FLIGHT_FRAMES: u32 = 180;
const FLIGHT_DEGREES: f64 = 6.0;
/// The frame's background where nothing is drawn: the application's (`map::BACKGROUND`)
const CLEAR: [f64; 4] = {
    let [r, g, b] = super::map::BACKGROUND;

    [r as f64, g as f64, b as f64, 1.0]
};
/// The source tiles kept in memory for the levels cut from them (the application's, as on wgpu)
const SOURCE_TILES: usize = 64;

/// The map's engine on Metal: its layers the map's as they are (`dyn Layer`), nothing of the backend's beside a raster's tiles
use isard_layers::fields::layer::FlowLayer;
use isard_layers::fields::street_wind::StreetWindLayer;

type MetalMap = LayeredMap<dyn Layer, Native>;

/// Its map alone (`isard_map::map::Map`), its relief a raster layer of the application
type GroundMap = isard_map::map::Map<dyn Layer, RasterLayer<Native>>;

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
    /// Point clouds over the map, by their files' URLs (`--pointcloud`)
    pub point_clouds: Vec<String>,
    /// Things placed in the basemap's tiles around the view (`--trees`, `--lamps`, `--furniture`)
    pub placed: Vec<super::placed::Things>,
    /// The wind of a model's file over the map (`--wind`)
    pub wind: Option<String>,
    /// The wind through the streets for a wind far away towards the east and the north, m/s (`--street-wind`)
    pub street_wind: Option<[f64; 2]>,
    /// Photos thrown onto the scene, `map.addProjectedImage`'s options as JSON (`--projected-image`)
    pub projected_images: Vec<String>,
    /// 360° photos as panoramas, `map.addPanoramas`' options as JSON (`--panoramas`)
    pub panoramas: Option<String>,
    /// Videos in the scene, `map.addVideo`'s options as JSON (`--video`)
    pub videos: Vec<String>,
    /// Military symbols, `addMilitarySymbols`' options as JSON (`--military`)
    pub military: Vec<String>,
    /// Tactical graphics, `addTacticalGraphics`' options and the graphics as JSON (`--tactical`)
    pub tactical: Vec<String>,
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

/// The map's ground (`isard_map::ground::relief_ground`) from a `Drawing`'s fields: the camera's state (`map.nav`)
/// stays free to move by it
macro_rules! relief {
    ($drawing:expr) => {
        isard_map::ground::relief_ground(&$drawing.map.map.terrain)
    };
}

/// What the camera asks of what was drawn (`isard_analysis::visibility::probe::CameraProbes`), borrowing only the fields it uses.
/// `probe`: `Some(&mut drawing.probe)` in a frame or a gesture, `None` for a question outside them, which reads the
/// depth copy alone
macro_rules! probes {
    ($drawing:expr, $probe:expr) => {
        isard_analysis::visibility::probe::CameraProbes {
            depth: (&$drawing.depth_copy, $drawing.metal.memory(), $drawing.ratio),
            probe: $probe,
            now: $drawing.now,
            redraw: &*$drawing.redraw,
            carries_ground: $drawing.map.map.layers.iter().any(|(_, slot)| slot.carries_ground()),
            tiles_loading: $drawing.map.map.tiles_loading,
        }
    };
}

/// The map in its window
struct Running {
    window: Arc<Window>,
    layer: Retained<CAMetalLayer>,
    drawing: Drawing,
    /// The mouse, the trackpad and the keys moving the camera (as on wgpu)
    controls: Controls,
    /// The fingers on the screen: where each is and how far it moved since the gesture began (CSS pixels)
    touches: Vec<Finger>,
    /// Each finger's touch id, in `touches`' order
    touch_ids: Vec<u64>,
    /// What is under the pointer, hovered and clicked (as on wgpu)
    picking: super::picking::Picking,
    /// The scripted moves profiled (`--profile`), as on wgpu
    profile: Option<super::profile::Profile>,
}

/// The screen-space error (CSS pixels) above which a 3D tile is refined, as the page's default
const TILES3D_ERROR: f64 = 16.0;

/// The map on Metal: the GPU, the renderer, the engine's map, its sky and globe, the frame graph's targets
pub struct Drawing {
    metal: Metal,
    renderer: Renderer<Metal>,
    map: MetalMap,
    backdrop: Backdrop,
    targets: Targets,
    /// Asks for a frame (what the rasters call once their tiles are in)
    redraw: Rc<dyn Fn()>,
    started: Instant,
    /// The buildings raised from OpenFreeMap's tiles, fed once a frame (the application's, as on wgpu)
    buildings: Option<VectorLayer>,
    /// The sun of a summer evening and its shadows, or the night (the application's, as on wgpu)
    shadows: Shadows,
    /// It is night (N toggles it)
    night: bool,
    /// The labels of OpenFreeMap's tiles, fed once a frame (as on wgpu), and their placement (the page's)
    labels: Option<VectorLayer>,
    /// The trees, lamps and furniture asked for, given to the map once its style is loaded (as on wgpu)
    placed: Option<PlacedThings>,
    placement: isard_layers::labels::placing::Placement,
    /// The camera's depth copied small and read back (`isard_graphic_engine::renderer::depth_copy`): what is under the cursor, the
    /// camera's pivot and grab on the buildings as on the relief; read by the camera's moves (`Relief::depth_at`)
    depth_copy: RefCell<Option<DepthCopy<CameraView>>>,
    /// Device pixels per CSS pixel, and the frame's size (device pixels), the last frame's
    ratio: f64,
    size: (u32, u32),
    /// The frame's time (ms since the start) and whether the buildings wait for tiles, from its results to its draw
    now: f64,
    waiting: bool,
    /// A frame asked for at this time (the copy of the view the camera stops on, `Due::Later`)
    wake_at: Option<Instant>,
    /// What the map measures by drawing (`isard_analysis::visibility::probe`: the first surface on the camera's arm, the highest
    /// round its eye), and the target the probes are drawn into (their depth packed, and their depth)
    probe: Option<Probe>,
    probe_target: Option<(Image, Image)>,
    /// The picking requests in flight, and those whose pass the next frame draws (with its lists, as wgpu's pass draws
    /// the last frame's buffers)
    picks: Requests<Pick>,
    unpicked: Vec<u32>,
    /// The images in the scene the options ask for (`isard_layers::imagery::layer`, as the engine's layers on wgpu), and the
    /// depth the projectors' depths of the scene are drawn with in turn
    scene_images: Vec<SceneImage>,
    panoramas: Vec<PanoramaSet>,
    projector_depth: Option<Image>,
    /// The panorama shown once the relief under it is known (`--panoramas`)
    panorama: Option<super::imagery::ShownPanorama>,
    /// The videos playing in the scene, each with its place in `scene_images` (`--video`)
    videos: Vec<(usize, super::imagery::PlayedVideo)>,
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
        let metal = Metal::windowed((width as u32, height as u32)).ok_or("no Metal device")?;
        let layer = metal_layer(&window, &metal)?;
        let redraw: Rc<dyn Fn()> = {
            let window = window.clone();

            Rc::new(move || window.request_redraw())
        };
        let drawing = Drawing::open(metal, &self.options, (&self.wake(), redraw));

        self.running = Some(Running {
            window,
            layer,
            drawing,
            controls: Controls::default(),
            touches: Vec::new(),
            touch_ids: Vec::new(),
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
            WindowEvent::CursorMoved { position, .. } => {
                let ratio = running.window.scale_factor();
                let at = (position.x / ratio, position.y / ratio);

                running.picking.moved(&mut running.drawing, at);
                if running.controls.cursor(&mut running.drawing, at) {
                    running.window.request_redraw();
                }
            }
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
                if button == MouseButton::Left {
                    running
                        .picking
                        .button(&mut running.drawing, state == ElementState::Pressed);
                }
                running.controls.button(&mut running.drawing, button, state);
                running.window.request_redraw();
            }
            WindowEvent::ModifiersChanged(modifiers) => running.controls.modifiers(modifiers.state()),
            WindowEvent::MouseWheel { delta, .. } => {
                let scale = running.window.scale_factor();

                running.controls.wheel(&mut running.drawing, delta, scale);
                running.window.request_redraw();
            }
            WindowEvent::PinchGesture { delta, .. } => {
                running.controls.pinch(&mut running.drawing, delta);
                running.window.request_redraw();
            }
            WindowEvent::RotationGesture { delta, .. } => {
                Controls::rotation(&mut running.drawing, delta);
                running.window.request_redraw();
            }
            WindowEvent::KeyboardInput {
                event:
                    winit::event::KeyEvent {
                        physical_key: winit::keyboard::PhysicalKey::Code(code),
                        state,
                        ..
                    },
                ..
            } => {
                if running.controls.key(&mut running.drawing, code, state) {
                    running.window.request_redraw();
                }
            }
            WindowEvent::Focused(false) => Controls::unfocused(&mut running.drawing),
            _ => {}
        }
    }
}

impl Running {
    /// Touches as on the page (`isard_map::navigation::controls`): a finger pans the map, kept going on release; two
    /// tilt it moving up or down together, else zoom round their middle as they part and turn it as they turn
    fn touched(&mut self, touch: &winit::event::Touch) {
        use winit::event::TouchPhase;

        let ratio = self.window.scale_factor();
        let at = glam::DVec2::new(touch.location.x / ratio, touch.location.y / ratio);
        let now = self.drawing.clock();
        let drawing = &mut self.drawing;
        let (relief, probes) = (relief!(drawing), probes!(drawing, Some(&mut drawing.probe)));
        let surfaces = (
            &relief as &dyn isard_map::ground::Ground,
            &probes as &dyn isard_map::navigation::Probes,
        );
        let nav = &mut drawing.map.map.nav;

        match touch.phase {
            TouchPhase::Started => {
                // A new gesture: told again from here, what moved by itself stops
                self.touches.push(Finger {
                    at,
                    moved: glam::DVec2::ZERO,
                });
                self.touches.iter_mut().for_each(|f| f.moved = glam::DVec2::ZERO);
                self.touch_ids.push(touch.id);
                nav.grab();
                return;
            }
            TouchPhase::Ended | TouchPhase::Cancelled => {
                let lifted = self.touch_ids.iter().position(|id| *id == touch.id);

                if let Some(i) = lifted {
                    self.touch_ids.remove(i);
                    self.touches.remove(i);
                }
                if lifted.is_some() && self.touches.is_empty() && nav.release(now, at) {
                    self.window.request_redraw();
                }
                return;
            }
            TouchPhase::Moved => {}
        }

        let Some(i) = self.touch_ids.iter().position(|id| *id == touch.id) else {
            return;
        };
        let from = self.touches[i].at;

        self.touches[i].moved += at - from;
        match self.touches.as_slice() {
            [_] => nav.drag(surfaces, now, from, at),
            [a, b] => {
                let (finger, other) = if i == 0 { (*a, *b) } else { (*b, *a) };

                nav.two_fingers(surfaces, Finger { at: from, ..finger }, at, other, 1.0);
            }
            _ => {}
        }
        self.touches[i].at = at;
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
        self.now = self.clock();

        let mut buildings = self.buildings.take();

        self.waiting = buildings.as_mut().is_some_and(|b| b.update(self));

        let mut labels = self.labels.take();

        if let Some(labels) = &mut labels {
            self.waiting |= labels.update(self);
        }
        let mut placed = self.placed.take();

        if let Some(placed) = &mut placed {
            placed.update(self);
        }
        (self.buildings, self.labels, self.placed) = (buildings, labels, placed);
        // The vector tiles the threads finished
        let host = LayersHost::<Native>::new(self.redraw.clone());

        self.map
            .vector_tiles
            .take_results(&mut self.map.map.layers, self.now, &host);
        // The probe drawn after the last frame read back (Metal's memory waits for it), a frame asked for while it
        // changes the camera's answers
        if let Some(probe) = &mut self.probe
            && probe.poll(self.metal.memory(), self.now)
        {
            (self.redraw)();
        }
    }

    fn apply_changes(&mut self) {
        // The flight under way at the frame's time: a frame asked for while it goes on
        if self.map.map.nav.advance_flight(self.now) {
            (self.redraw)();
        }
        // The flow layers' particles stepped at the frame's time, another frame asked for while one plays
        if self.advance_flows() {
            (self.redraw)();
        }
        // A video playing shows its next frame at the map's next one
        if self.videos.iter().any(|(_, video)| video.plays()) {
            (self.redraw)();
        }
        // The user's controls that go on by themselves: the wheel's eased zoom, the inertia, the street-level flight
        let now = self.now;

        if self.navigate(|nav, surfaces| nav.step_controls(surfaces, now)) {
            (self.redraw)();
        }
        self.follow_camera();
        self.map.map.nav.update_views();
        self.map.map.frame += 1;
    }

    fn stream(&mut self) -> Option<f64> {
        let view = self.map.map.nav.view.clone();
        let moving = self.map.map.nav.moving(self.now);

        // The things placed around the view (`--trees`, `--lamps`, `--furniture`): the instances chosen again
        for (id, instances) in self.map.choose_placed() {
            if let Some(models) = self.map.map.layers.scene_layer_mut::<HeldModels>(id) {
                models.models.set_instances(instances);
            }
        }

        let map = &mut self.map;

        map.vector_tiles.stream(
            &mut map.map.layers,
            (&view, &map.map.nav.relief_tops),
            (map.map.frame, moving, self.now),
        )
    }

    fn now(&self) -> f64 {
        // The clock of the map's upload budget (`Map::start_uploads`)
        isard_system::platform::now()
    }

    fn start_uploads(&mut self) -> f64 {
        self.map.map.start_uploads(isard_system::platform::now());
        self.map.map.uploads_until
    }

    fn upload_next(&mut self) -> bool {
        let host = LayersHost::<Native>::new(self.redraw.clone());
        let map = &mut self.map;
        let mut images = LabelImages {
            sprites: &mut map.sprites,
            atlases: &mut map.map.atlases,
        };

        map.vector_tiles.upload_next(
            self.metal.memory(),
            &mut map.map.layers,
            map.map.frame,
            &mut images,
            &host,
        )
    }

    fn draw(&mut self, output: Output<'_>) -> Result<bool, String> {
        // The glyphs and icons added since the last frame
        self.map.map.atlases.upload(self.metal.memory())?;
        // The vector tiles' labels, joined again when their tiles drawn changed
        // The style layers' zoom ranges are judged by the map's zoom, not by their tiles'
        let zoom = self.map.map.nav.camera.zoom;

        self.map.vector_tiles.show_labels(
            self.metal.memory(),
            &mut self.map.map.layers,
            (zoom, isard_system::platform::now()),
        )?;
        play_videos(self)?;
        self.draw_frame(output)
    }

    fn purge(&mut self) {
        self.metal.memory().release();
        // After the draw, the vector tiles' tasks started
        self.map.vector_tiles.dispatch_tasks(&self.map.map.layers);
    }
}

impl Drawing {
    /// The map's clock: ms since it opened (a frame's `now`, a gesture's time)
    fn clock(&self) -> f64 {
        self.started.elapsed().as_secs_f64() * 1000.0
    }

    /// Runs `f` on the camera's navigation with the map's surfaces (the relief, what was drawn)
    fn navigate<R>(&mut self, f: impl FnOnce(&mut Navigation, Surfaces) -> R) -> R {
        let (relief, probes) = (relief!(self), probes!(self, Some(&mut self.probe)));

        f(&mut self.map.map.nav, (&relief, &probes))
    }
}

/// The controls on Metal: the navigation's calls the engine makes on wgpu (`isard_wgpu::Engine`), with this map's
/// surfaces and its clock
impl Gestures for Drawing {
    fn grab(&mut self) {
        self.map.map.nav.grab();
    }

    fn drag(&mut self, x0: f64, y0: f64, x1: f64, y1: f64) {
        let now = self.clock();

        self.navigate(|nav, surfaces| nav.drag(surfaces, now, glam::DVec2::new(x0, y0), glam::DVec2::new(x1, y1)));
    }

    fn release(&mut self, x: f64, y: f64) -> bool {
        let going = self.map.map.nav.release(self.clock(), glam::DVec2::new(x, y));

        if going {
            (self.redraw)();
        }
        going
    }

    fn wheel(&mut self, scroll: Scroll, x: f64, y: f64, speed: f64) {
        self.navigate(|nav, surfaces| nav.wheel(surfaces, scroll, glam::DVec2::new(x, y), speed));
        (self.redraw)();
    }

    fn turn(&mut self, dx: f64, dy: f64, speed: f64) {
        self.navigate(|nav, surfaces| nav.turn(surfaces, glam::DVec2::new(dx, dy), speed));
    }

    fn zoom_at(&mut self, delta: f64, x: f64, y: f64) {
        self.navigate(|nav, surfaces| nav.zoom_at(surfaces, delta, glam::DVec2::new(x, y)));
    }

    fn rotate(&mut self, bearing: f64, pitch: f64) {
        self.map.map.nav.rotate(bearing, pitch);
    }

    fn set_pivot(&mut self, x: f64, y: f64) -> bool {
        self.navigate(|nav, surfaces| nav.set_pivot(surfaces, x, y))
    }

    fn clear_pivot(&mut self) {
        self.map.map.nav.clear_pivot();
    }

    fn key(&mut self, name: &str, shift: bool, reduced: bool) -> bool {
        let Some(key) = Key::named(name) else {
            return false;
        };
        let now = self.clock();

        self.navigate(|nav, surfaces| nav.key(surfaces, key, (shift, reduced), now));
        (self.redraw)();
        true
    }

    fn fly_key(&mut self, code: &str, down: bool, shift: bool, speed: f64) -> bool {
        if !self.map.map.nav.fly_key(code, down, shift, speed) {
            return false;
        }
        (self.redraw)();
        true
    }

    fn stop_flying(&mut self) {
        self.map.map.nav.stop_flying();
    }
}

/// The application's network (its files kept with `cache`) given to the engine's host, and its image decoder's threads
fn open_network(cache: bool, wake: &Wake) -> Network {
    let http = Network::new(
        network::USER_AGENT,
        if cache { cache_folder("isard-native") } else { None },
    );

    set_network(Some(Rc::new(network::Requests::new(&http, wake))));
    // Without threads of its own, the host makes its own at the first image
    if let Ok(images) = Images::new(super::available_threads() / 2, wake) {
        set_images(images);
    }

    http
}

impl Drawing {
    /// The map of `options` on `renderer`: the network and the image decoder of the application, the relief and the
    /// basemap, the camera where it is asked
    fn open(metal: Metal, options: &Options, (wake, redraw): (&Wake, Rc<dyn Fn()>)) -> Self {
        let gpu = metal.memory();
        let grid = Rc::new(Grid::new(gpu));
        let mut map = MetalMap {
            map: GroundMap {
                ground: isard_graphic_engine::renderer::ground::Ground::new(grid.clone()),
                ..Default::default()
            },
            ..MetalMap::default()
        };
        let mut backdrop = Backdrop::new(gpu, grid);
        let shadows = Shadows::new(gpu, sun(options.night));
        let view = &options.view;
        let http = open_network(options.cache, wake);

        // The application's Earth, globe, sky and colors, as on wgpu (`map::Map::open`)
        let (radius, flattening) = super::map::EARTH;

        map.map.nav.camera.body = isard_geodesy::body::Body {
            radius,
            flattening,
            relief: super::map::RELIEF,
        };
        map.map.nav.camera.globe = true;
        map.map.nav.camera.set_zoom_range(0.0, 22.0);
        map.map.nav.camera.set_max_pitch(70.0);
        map.map
            .nav
            .camera
            .set_view(view.center[0], view.center[1], view.zoom, view.pitch, view.bearing);
        backdrop.enabled = true;
        backdrop.halo = backdrop::halo(Some(&super::map::HALO));
        backdrop.color = options.basemap.sea();
        isard_layers::relief::layer::set_terrain(
            &mut map.map,
            gpu,
            Some(super::map::TERRAIN),
            Vec::new(),
            Vec::new(),
            redraw.clone(),
        )
        .unwrap_or_else(|e| unreachable!("the IGN relief's options: {e}"));
        let basemap = basemap(gpu, &map, options.basemap, redraw.clone());

        map.map.layers.add(Box::new(basemap));

        let mut drawing = Self {
            metal,
            renderer: Renderer::default(),
            map,
            backdrop,
            targets: Targets::default(),
            redraw,
            started: Instant::now(),
            buildings: None,
            shadows,
            night: options.night,
            labels: None,
            placed: None,
            placement: isard_layers::labels::placing::Placement::default(),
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
            scene_images: Vec::new(),
            panoramas: Vec::new(),
            projector_depth: None,
            panorama: None,
            videos: Vec::new(),
        };
        if let Err(error) = add_images(&mut drawing, options, &http) {
            eprintln!("isard-native: {error}");
        }
        add_point_clouds(&mut drawing, &options.point_clouds, http.clone(), wake);
        add_wind(&mut drawing, options.wind.as_deref());
        add_street_wind(&mut drawing, options.street_wind, http.clone(), wake);
        let glyphs = http.clone();
        let shared = Arc::new(Shared::new(http, SOURCE_TILES));
        let style = SharedStyle::default();

        match VectorLayer::new(&mut drawing, BUILDINGS, (&shared, &style), wake) {
            Ok(buildings) => drawing.buildings = Some(buildings),
            Err(error) => eprintln!("isard-native: the buildings: {error}"),
        }
        drawing.placed = Some(PlacedThings::new(&options.placed, &shared, &style, wake));
        match VectorLayer::new(&mut drawing, LABELS, (&shared, &style), wake) {
            Ok(labels) => drawing.labels = Some(labels),
            Err(error) => eprintln!("isard-native: the labels: {error}"),
        }
        add_military(&mut drawing, (&options.tactical, &options.military), &glyphs);
        add_tiles3d(&mut drawing, &options.tiles3d, glyphs, wake);
        drawing
    }

    /// The map's frame of `size` (device pixels) at `ratio` device pixels per CSS pixel, run by the renderer's frame
    /// function (`isard_graphic_engine::renderer::frame`) into `output`; whether tiles still load
    fn frame(&mut self, (size, ratio): ((u32, u32), f64), output: Output<'_>) -> Result<bool, String> {
        // The window's size: a change the host signals before the frame
        (self.size, self.ratio) = (size, ratio);
        self.metal.resize_frame(size);
        (self.map.map.nav.camera.width, self.map.map.nav.camera.height) =
            (f64::from(size.0) / ratio, f64::from(size.1) / ratio);

        let next = isard_graphic_engine::renderer::frame::frame(self, output)?;

        // A frame asked for when a request of the vector tiles is due
        if let Some(due) = next.wake_at {
            self.wake_later(due);
        }

        Ok(next.again)
    }

    /// Prepares the map's frame (`Map::update`), walks its graph and draws it on Metal into `output`; whether
    /// tiles still load
    #[expect(
        clippy::too_many_lines,
        reason = "the frame's steps in their order: prepared, images, walked, drawn"
    )]
    fn draw_frame(&mut self, output: Output<'_>) -> Result<bool, String> {
        show_panorama(self)?;

        let (now, size, ratio, waiting) = (self.now, self.size, self.ratio, self.waiting);
        let map = &mut self.map;
        let moving = map.map.nav.moving(now);
        let view = map.map.nav.view.clone();

        // The vector tiles left past the frame's upload step (`FrameSource::upload_next`)
        let tiles_waiting = map.vector_tiles.waiting();

        let (preload, relief_tops) = (map.map.nav.preload_view.clone(), map.map.nav.relief_tops.clone());
        let flight = preload
            .as_ref()
            .map(|(generation, destination)| (*generation, destination));
        let loading = map.map.frame_loading(moving, flight, &relief_tops);
        let gpu = self.metal.memory();
        // The frame the relief and the raster layers update in
        let inputs = isard_map::map::update::FrameInputs {
            frame: &isard_graphic_engine::renderer::frame::LayerFrame::of_view(gpu, &view, now),
            loading: &loading,
        };
        let sun_view = sunlight::sun_view(&view, &self.shadows.sun);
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
            redraw: &*self.redraw,
        };
        // The relief round the projectors and the viewshed's observers loaded, off the view too
        let (around, heights) = observed_relief(map, &self.scene_images, &view);
        let (steps, loading) = map.map.update(&inputs, (&around, heights), &mut hooks);
        let loading = loading || hooks.placing;

        // Within the map's budgets: the tiles least recently drawn past them given back
        map.map.keep_to_budgets();

        dispatch((&self.metal, &mut self.renderer), map, &view)?;
        draw_raster_slots((&self.metal, &mut self.renderer), map, &view)?;
        let loading = loading || waiting || tiles_waiting;

        map.map.ground.upload(gpu);
        self.backdrop.prepare(
            gpu,
            &view,
            backdrop::depth(&view, map.map.terrain.as_ref().map(|(_, e)| *e)),
        );
        // The sun's map and the camera's depth: the shadows read them, and the copy of what is under the cursor
        self.targets.prepare(gpu, size, (true, true, false))?;
        if let Some(depth) = self.targets.camera_depth()
            && let Some(ms) = prepare_copy(&mut self.depth_copy, gpu, (depth, size), (&view, ratio), (now, moving))?
        {
            self.wake_at = Some(Instant::now() + std::time::Duration::from_secs_f64(ms / 1000.0));
        }
        if let (Some(depth), Some(map_of_sun)) = (self.targets.camera_depth(), self.targets.sun_map()) {
            let flat = map.map.terrain.is_none() && view.globe.factor <= 0.0;

            self.shadows.prepare(
                gpu,
                &sunlight::shadow_frame(&view, &sun_view, size, flat),
                (depth, map_of_sun),
            );
        }

        // The images in the scene: their frame, read on the camera's depth of the solid scene
        let images = (
            &mut self.scene_images[..],
            &mut self.panoramas[..],
            &mut self.projector_depth,
        );

        prepare_images(images, (gpu, map), (&view, size, self.targets.camera_depth()))?;

        // The lines of sight drawn, each from the probes' last measure of it
        if !map.sights.lines().is_empty() {
            let relief = isard_map::ground::relief_ground(&map.map.terrain);
            let probe = self.probe.get_or_insert_with(Default::default);

            map.sights.prepare(
                gpu,
                (&view, size, ratio as f32),
                probe,
                (&relief, map.map.terrain.is_some(), now),
            );
        }

        // The viewshed's passes: each observer's eye on the relief as drawn under it
        if map.viewshed.wanted() {
            let relief = isard_map::ground::relief_ground(&map.map.terrain);
            let terrain = map.map.terrain.is_some();
            let probe = self.probe.get_or_insert_with(Default::default);
            let ground = |lon, lat| probe.relief_drawn((lon, lat), (&relief, terrain), now).0;
            let exaggeration = map.map.terrain.as_ref().map(|(_, e)| f64::from(*e));

            map.viewshed.prepare(
                gpu,
                (&view, size, ratio as f32),
                self.targets.camera_depth(),
                (ground, exaggeration),
            );
        }

        // The ground's groups and the layers in their order, each layer laid as its state says
        let ground = ground_lists(map, &steps, &view);
        let layers = scene_lists(map, &steps, &ground);
        let depth_copy = self.depth_copy.borrow();
        let observing = map.viewshed.wanted() || self.scene_images.iter().any(|image| image.observer().is_some());
        let observed_relief = map.map.observed_relief(observing);
        let scene = Scene {
            view: &view,
            backdrop: Some(self.backdrop.draws.listed()),
            layers,
            copies: &[],
            ground: Vec::new(),
            shadows: Some(self.shadows.drawn(&sun_view)),
            // The viewshed's passes; the lines of sight's outlines, then the viewshed's cones'
            analyses: SceneAnalyses {
                observer_depths: map.viewshed.observer_depths(),
                comparisons: map.viewshed.comparisons(),
                outlines: [map.sights.lists(), map.viewshed.outlines()].concat(),
                tints: map.viewshed.tints(),
            },
            depth_copy: depth_copy.as_ref().map(DepthCopy::listed),
            clip: map.clip_in(&view),
            images: images_of(
                (&self.scene_images, &self.panoramas, self.projector_depth.as_ref()),
                map,
                observed_relief.as_ref(),
            ),
        };
        let nodes = walk(&scene, &self.targets);

        let drawn = match output {
            Output::Window(layer) => {
                fit_layer(layer, size, ratio);
                layer.setDrawableSize(objc2_core_foundation::CGSize::new(f64::from(size.0), f64::from(size.1)));

                let drawable = layer.nextDrawable().ok_or("no drawable from the window's layer")?;
                let into = MetalOutput::Drawable(&drawable.texture(), ProtocolObject::from_ref(&*drawable));

                self.renderer.draw(&self.metal, (&nodes, &[]), CLEAR, into).map(|_| ())
            }
            Output::ReadBack(pixels) => self
                .renderer
                .draw(&self.metal, (&nodes, &[]), CLEAR, MetalOutput::Target)
                .and_then(|_| self.metal.read_target())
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

        // The floor under the center not settled (asked, on its way back, measured while tiles loaded): the map not
        // loaded until it is, a frame asked for once the tiles are all there
        let floor_settled = self.probe.as_ref().is_none_or(Probe::floor_settled);

        if !floor_settled && !loading {
            (self.redraw)();
        }

        Ok(loading || !floor_settled)
    }
}

/// The map drawn on Metal without a window once loaded, its frame written to `path` as a PNG (`--screenshot`)
fn screenshot(options: &Options, path: &str, ratio: f64) -> Result<(), String> {
    let size = (
        (options.size.0 * ratio).round() as u32,
        (options.size.1 * ratio).round() as u32,
    );
    let metal = Metal::headless(size).ok_or("no Metal device")?;
    let mut drawing = Drawing::open(metal, options, (&(Arc::new(|| {}) as Wake), Rc::new(|| {})));
    let mut pixels = Vec::new();

    // A fast flight first (`--fly`): the camera east and back over the view's width at each frame, as a hand flinging
    // the map; then the time until everything in view has loaded
    if options.fly {
        let camera = drawing.map.map.nav.camera.clone();

        for k in 0..FLIGHT_FRAMES {
            let lon = isard_geodesy::crs::lon_lat(camera.center).x
                + FLIGHT_DEGREES * (f64::from(k) / f64::from(FLIGHT_FRAMES)).sin();

            drawing.map.map.nav.camera.set_view(
                lon,
                isard_geodesy::crs::lon_lat(camera.center).y,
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

/// The lists of the frame's `steps` in their order: the ground's groups (`ground`, listed for each step drawing one)
/// and each layer's stages and list, laid as its state says
fn scene_lists<'a>(
    map: &'a MetalMap,
    steps: &[Step],
    ground: &'a [Option<isard_graphic_engine::renderer::draw::DrawList>],
) -> Vec<Listed<'a>> {
    let mut layers = Vec::new();

    for (step, ground) in steps.iter().zip(ground) {
        match (step, ground) {
            // A draw of the ground: its pages composed off the frame first
            (Step::Rasters(k), Some(list)) => {
                layers.extend(map.map.ground.compositions(*k).into_iter().map(Listed::from));
                layers.push(Listed::from((list, &map.map.ground as &dyn Resources)));
            }
            (Step::Layer(i), _) => {
                let Some((id, layer)) = map.map.layers.get(*i) else {
                    continue;
                };
                let layering = Layering {
                    repeats: layer.repeats(),
                    above_shadows: layer.above_shadows(),
                    columns: None,
                    counted: isard_graphic_engine::renderer::graph::Counted::Layer(*id),
                };

                layers.extend(
                    layer
                        .stages()
                        .into_iter()
                        .chain(layer.list())
                        .map(|(list, resources)| Listed {
                            list,
                            resources,
                            layering,
                        }),
                );
            }
            _ => {}
        }
    }

    layers
}

/// The camera's `depth` copied this frame when due (`isard_graphic_engine::renderer::depth_copy`, made on first use): the time after which
/// a frame is wanted (ms), the camera maybe stopped
fn prepare_copy(
    copy: &mut RefCell<Option<DepthCopy<CameraView>>>,
    gpu: &dyn Gpu,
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

/// What the frame's walk draws of the images in the scene: theirs, the projectors' depth, the relief round them
/// (`Map::observed_relief`'s), its handles the map's ground's
fn images_of<'a>(
    (images, panoramas, depth): (&'a [SceneImage], &'a [PanoramaSet], Option<&'a Image>),
    map: &'a MetalMap,
    observed_relief: Option<&'a isard_graphic_engine::renderer::draw::DrawList>,
) -> isard_graphic_engine::renderer::frame::SceneImages<'a, CameraView> {
    isard_layers::imagery::layer::scene_images(
        &images.iter().collect::<Vec<_>>(),
        &panoramas.iter().collect::<Vec<_>>(),
        (
            depth,
            observed_relief.map(|list| (list, &map.map.ground as &dyn Resources).into()),
        ),
    )
}

/// The relief round the projectors throwing an image and the viewshed's observers within their ranges
/// (`relief_tiles`, as the web engine's `observed_relief`): its mesh's tiles and the elevation tiles they take their
/// heights from; none on flat ground
fn observed_relief(map: &MetalMap, images: &[SceneImage], view: &CameraView) -> (Vec<TileId>, Vec<TileId>) {
    let Some((terrain, _)) = &map.map.terrain else {
        return (Vec::new(), Vec::new());
    };
    let projectors = images.iter().filter_map(SceneImage::observer).map(Reach::from);

    relief_tiles(
        map.viewshed.reaches().chain(projectors),
        view.body.circumference(),
        terrain.options.max_z,
    )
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
            Step::Rasters(draw) => Some(map.map.ground.list(*draw, &ground_view(view))),
            Step::Layer(_) => None,
        })
        .collect()
}

/// What the raster layers draw into their pools' slots this frame, before anything reads them, off the frame
/// (`isard_graphic_engine::renderer::pages::slots`): their tiles of another grid drawn from their mosaics, their masks, as the wgpu
/// backend's `encode_masks`
fn draw_raster_slots(
    (metal, renderer): (&Metal, &mut Renderer<Metal>),
    map: &mut MetalMap,
    view: &CameraView,
) -> Result<(), String> {
    let gpu = metal.memory();

    for (_, slot) in map.map.layers.iter_mut() {
        if let Some(source) = as_raster_mut::<dyn Layer, Native>(&mut **slot) {
            source.prepare_mask(gpu);
        }
    }

    let maskings: Vec<_> = map
        .map
        .layers
        .iter()
        .filter_map(|(_, layer)| Some(as_raster::<dyn Layer, Native>(&**layer)?.masking()))
        .collect();
    let nodes: Vec<_> = maskings
        .iter()
        .flat_map(|masking| {
            masking.jobs.stages().filter_map(move |list| {
                Some(isard_graphic_engine::renderer::graph::Drawn {
                    view,
                    off_camera: false,
                    clip: isard_graphic_engine::renderer::view::NO_CLIP,
                    target: Some(Resources::offscreen(masking, list)?),
                    parts: vec![isard_graphic_engine::renderer::graph::Part {
                        node: "raster slots",
                        pass: isard_graphic_engine::renderer::draw::Pass::Offscreen,
                        lists: vec![(list, masking as &dyn Resources).into()],
                        copies: &[],
                    }],
                })
            })
        })
        .collect();

    if nodes.is_empty() {
        return Ok(());
    }

    renderer.draw_off_frame(metal, &nodes)
}

/// The layers' computations before their draws (the 3D Tiles' splats sorted and projected), by `renderer`
fn dispatch(
    (metal, renderer): (&Metal, &mut Renderer<Metal>),
    map: &MetalMap,
    view: &CameraView,
) -> Result<(), String> {
    let dispatches: Vec<_> = map
        .map
        .layers
        .iter()
        .filter_map(|(_, layer)| layer.dispatches())
        .collect();

    renderer.dispatch(metal, (view, &map.clip_in(view)), &dispatches)
}

/// The images in the scene the options ask for, their photos read now: as the engine's calls make them on wgpu
/// (`super::open`)
/// The images in the scene's frame from `view` on a canvas of `canvas` (device pixels) with the camera's depth, each on the relief under it, and the projectors' shared depth made
/// once one throws an image
fn prepare_images(
    (images, panoramas, projector_depth): (&mut [SceneImage], &mut [PanoramaSet], &mut Option<Image>),
    (gpu, map): (&dyn Gpu, &MetalMap),
    (view, canvas, camera_depth): (&CameraView, (u32, u32), Option<isard_rhi::memory::Object>),
) -> Result<(), String> {
    let imagery = &ImageryFrame {
        view,
        canvas,
        flat: map.map.terrain.is_none() && view.globe.factor <= 0.0,
        street: map.map.nav.camera.first_person.is_some(),
        camera_depth,
    };

    for set in panoramas {
        set.prepare(gpu, imagery);
    }
    for image in images.iter_mut() {
        let at = image.position();

        image.prepare(gpu, imagery, map.map.elevation_at(at.x, at.y));
    }
    if projector_depth.is_none() && images.iter().any(SceneImage::throws) {
        *projector_depth = Some(gpu.target(TargetFormat::Depth, (PROJECTOR_SIDE, PROJECTOR_SIDE))?);
    }

    Ok(())
}

/// The panorama asked for shown, once the relief under it is known (as on wgpu: `super::map::Map::update`)
fn show_panorama(drawing: &mut Drawing) -> Result<(), String> {
    let gpu = drawing.metal.memory();
    let map = &drawing.map;
    let Some(shown) = drawing.panorama.take_if(|shown| {
        shown
            .ground(map.map.elevation_at(shown.lon_lat[0], shown.lon_lat[1]))
            .is_some()
    }) else {
        return Ok(());
    };
    let [lon, lat] = shown.lon_lat;
    let height = shown.ground(map.map.elevation_at(lon, lat)).unwrap_or(shown.height);
    let mut set = PanoramaSet::default();

    set.set_opacity(shown.opacity);
    set.show(
        gpu,
        (lon, lat, height),
        &super::imagery::IDENTITY,
        &[shown.camera],
        shown.radius,
    )?;
    set.set_image(
        gpu,
        0,
        ImageSource::Rgba(shown.image.pixels()),
        shown.image.dimensions(),
    )?;
    drawing.panoramas.push(set);

    Ok(())
}

/// The videos' frames at the frame's time copied to their images in the scene, each thrown from the camera its
/// metadata gives at its frame's time, aimed on the relief loaded by now
fn play_videos(drawing: &mut Drawing) -> Result<(), String> {
    let gpu = drawing.metal.memory();
    let map = &drawing.map;
    let ground = |[lon, lat]: [f64; 2]| map.map.elevation_at(lon, lat);

    for (index, video) in &mut drawing.videos {
        let image = &mut drawing.scene_images[*index];

        if let Some(frame) = video.frame_at(drawing.now) {
            image.copy(gpu, ImageSource::Rgba(frame.rgba), frame.size)?;
        }
        image.set_time(video.time());
        if let Some(camera) = image.camera(&ground) {
            image.aim(&camera);
        }
    }

    Ok(())
}

fn add_images(drawing: &mut Drawing, options: &Options, http: &Network) -> Result<(), String> {
    let gpu = drawing.metal.memory();

    for json in &options.projected_images {
        let (projected, photo) = super::imagery::projected_image(json, http)?;
        let mut image = SceneImage::new(gpu)?;

        image.set_place(gpu, NewPlace::Camera(Some(projected.camera)))?;
        image.set_opacity(projected.opacity.unwrap_or(1.0));
        image.copy(gpu, ImageSource::Rgba(photo.pixels()), photo.dimensions())?;
        image.aim(&projected.camera);
        drawing.scene_images.push(image);
    }
    for json in &options.videos {
        let video = super::imagery::video(json, http, options.screenshot.is_some())?;
        let mut image = SceneImage::new(gpu)?;
        let place = match &video.options.corners {
            Some(corners) => NewPlace::quad(corners),
            None => NewPlace::Camera(video.options.camera),
        };

        image.set_place(gpu, place)?;
        image.set_opacity(video.options.opacity.unwrap_or(1.0));
        image.set_klv(klv::parse(&video.klv));
        drawing.videos.push((drawing.scene_images.len(), video));
        drawing.scene_images.push(image);
    }
    // Shown once the relief under it is known (`show_panorama`)
    if let Some(json) = &options.panoramas {
        drawing.panorama = Some(super::imagery::panorama(json, http)?);
    }

    Ok(())
}

/// The application's sun (`map::sun`) by day; at night under the horizon: no shadows, the night's tint, the lights
fn sun(night: bool) -> Sun {
    let (azimuth, altitude, opacity, dusk) = super::map::sun();
    let sun = if night {
        sunlight::sunlight(f64::NAN, f64::NAN, 0.0, 1.0)
    } else {
        sunlight::sunlight(azimuth, altitude, opacity, dusk)
    };

    sun.unwrap_or_else(|| unreachable!("the application's sun and night"))
}

impl Drawing {
    /// After the frame: the tiles the rasters and the relief no longer draw let go; whether tiles still load kept
    /// (`loading`: what the probes read, a floor measured while tiles load measured again once all are there)
    fn release_tiles(&mut self, loading: bool) {
        let map = &mut self.map;

        for (_, slot) in map.map.layers.iter_mut() {
            if let Some(source) = as_raster_mut::<dyn Layer, Native>(&mut **slot) {
                source.frame_drawn();
            }
        }
        if let Some((terrain, _)) = &mut map.map.terrain {
            terrain.frame_drawn();
        }
        map.map.tiles_loading = loading;
    }

    /// The camera before the frame (`Navigation::follow`): the application's pitch and zoom given back, the relief's
    /// tops made again as finer relief comes in, its center down to the relief, its eye kept clear of the relief and
    /// the buildings, the probes asked for what it measures
    fn follow_camera(&mut self) {
        let mut probes = probes!(self, Some(&mut self.probe));

        isard_map::map::follow_camera(&mut self.map.map.nav, &self.map.map.terrain, &mut probes);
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
                .inspect_err(|e| isard_system::platform::warn(&format!("isard-native: the picking pass: {e}")))
                .ok()
                .flatten();
            let ground = self
                .map
                .map
                .nav
                .ground_mercator((&relief!(self), &probes!(self, None)), at.0, at.1);

            self.picks.put_back(id, Pick::Drawn { drawn, ground });
        }
    }

    /// The pickable layers drawn into a picking pass around `(x, y)` (CSS pixels) within `radius`, over the relief's
    /// depth (the hills hide what lies behind them), from the frame's `steps` and `view`; None with no layer to draw or
    /// off the window
    fn draw_pick(
        &mut self,
        (steps, view): (&[Step], &CameraView),
        (x, y): (f64, f64),
        radius: f64,
    ) -> Result<Option<Drawn>, String> {
        let map = &self.map;
        let Some(slots) = map.map.pick_slots(None, false) else {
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
            Step::Rasters(draw) if map.map.terrain.is_some() => Some(map.map.ground.list(*draw, &ground_view(view))),
            _ => None,
        });
        // `pick_slots` names layers only
        let layers: Vec<_> = slots
            .iter()
            .filter_map(|&(_, slot)| match map.map.layers.get(slot) {
                Some((_, layer)) => layer.list(),
                _ => None,
            })
            .collect();
        let ground = relief.as_ref().map(|list| (list, &map.map.ground as &dyn Resources));
        let read = self
            .renderer
            .pick(&self.metal, view, (ground, &layers), (self.size, &block))?;

        Ok(Some(Drawn {
            layers: map.map.pick_numbering(&slots),
            block,
            read,
        }))
    }

    /// The next probe asked for (`Probe::next`), drawn after the frame of `view` from its `steps`: what of the solid
    /// scene it measures seen from it, into its target, a block round its middle read back (`Look::block`)
    fn run_probe(&mut self, (steps, view): (&[Step], &CameraView), now: f64) -> Result<(), String> {
        let relief = relief!(self);
        let center = self.map.map.nav.camera.center;
        let Some(look) = self
            .probe
            .as_mut()
            .and_then(|probe| probe.next((view, center), &relief, now))
        else {
            return Ok(());
        };
        let gpu = self.metal.memory();

        if self.probe_target.is_none() {
            self.probe_target = Some((
                gpu.target(TargetFormat::Packed, (SIDE, SIDE))?,
                gpu.target(TargetFormat::Depth, (SIDE, SIDE))?,
            ));
        }

        let (relief_drawn, layers_drawn) = match look.solid {
            Solid::All => (true, true),
            Solid::Relief => (true, false),
            Solid::Layers | Solid::Floor => (false, true),
        };
        let map = &self.map;
        let ground: Vec<Option<isard_graphic_engine::renderer::draw::DrawList>> = steps
            .iter()
            .map(|step| match step {
                Step::Rasters(draw) if relief_drawn && map.map.terrain.is_some() => {
                    Some(map.map.ground.list(*draw, &ground_view(&look.view)))
                }
                _ => None,
            })
            .collect();
        let layers: Vec<Listed<'_>> = scene_lists(map, steps, &ground)
            .into_iter()
            .filter(|listed| {
                let of_ground = std::ptr::addr_eq(listed.resources, &map.map.ground as &dyn Resources);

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
        let read = gpu.read(color, isard_analysis::visibility::probe::Look::block());

        self.renderer
            .draw_off_frame(&self.metal, &[depth_node(&look.view, (color, depth), layers, "probe")])?;

        if let Some(probe) = &mut self.probe {
            probe.sent(look, view.clone(), read);
        }

        Ok(())
    }
}

/// What the map's preparation asks of the engine on Metal: its layers the scene's, prepared from the frame alone
struct Hooks<'a> {
    night: f32,
    placement: &'a mut isard_layers::labels::placing::Placement,
    /// The labels' placement goes on over the next frames, or a layer waits for what it places: another frame
    placing: bool,
    gpu: &'a dyn Gpu,
    view: &'a CameraView,
    sun: &'a CameraView,
    pixel_ratio: f64,
    canvas: (u32, u32),
    now: f64,
    /// The camera moved during the last frames (the 3D Tiles coarser meanwhile)
    moving: bool,
    /// Asks the window for a frame
    redraw: &'a dyn Fn(),
}

impl FrameHooks<dyn Layer, RasterLayer<Native>> for Hooks<'_> {
    fn redraw(&self) {
        (self.redraw)();
    }

    fn place_labels(&mut self, map: &GroundMap, layers: &mut Layers<dyn Layer>) {
        let relief = map
            .terrain
            .as_ref()
            .and_then(|(source, e)| isard_map::ground::frame_relief(source, *e));

        self.placing = self.placement.place(
            &mut isard_layers::labels::layer::symbol_layers_mut(layers),
            (&map.nav.camera, self.view),
            relief,
            (self.now, self.moving),
            isard_layers::labels::placing::Placing::Camera,
            &isard_system::platform::now,
        );
    }

    fn prepare_layer(
        &mut self,
        map: &GroundMap,
        layer: &mut (dyn Layer + 'static),
        drape: Option<SourcePages<'_>>,
    ) -> bool {
        let frame = isard_layers::Frame {
            gpu: self.gpu,
            camera: isard_map::camera::visible::layer_camera(&map.nav.camera, self.view),
            view: self.view,
            sun: Some(self.sun),
            pixel_ratio: self.pixel_ratio,
            relief: map
                .terrain
                .as_ref()
                .and_then(|(source, e)| isard_map::ground::frame_relief(source, *e)),
            drape,
            night: self.night,
            canvas: self.canvas,
            effect_ids: false,
            images: isard_graphic_engine::renderer::frame::FrameImages {
                glyphs: map.atlases.glyphs.bound(),
                icons: map.atlases.icons.bound(),
                ..isard_graphic_engine::renderer::frame::FrameImages::default()
            },
            now: self.now,
            float_targets: true,
        };

        // What a layer loading its own tiles reads besides (the 3D Tiles): the map's budgets
        let flight = map
            .nav
            .preload_view
            .as_ref()
            .map(|(generation, destination)| (*generation, destination));

        layer.update(&frame, &map.frame_loading(self.moving, flight, &map.nav.relief_tops))
    }
}

/// The Géoplateforme's basemap (orthophotos or PLAN IGN) from its WMTS, its blank tiles (known to the engine) counted
/// as none
fn basemap(gpu: &dyn Gpu, map: &MetalMap, basemap: Basemap, redraw: Rc<dyn Fn()>) -> RasterLayer<Native> {
    let (url, grid) = basemap.source();
    let (min_z, max_z) = basemap.zooms(grid.as_deref());
    let basemap = basemap.preset();

    RasterLayer::new(
        gpu,
        RasterOptions {
            url,
            min_z,
            max_z,
            ground: true,
            relief: None,
            body: map.map.nav.camera.body,
            geoid: false,
            size: 256,
            loader: None,
            grid,
            cog: None,
            blank: std::rc::Rc::from([]),
        },
        Look {
            opacity: 1.0,
            saturation: basemap.saturation,
            clip: isard_layers::xyz::layer::UNCLIPPED,
        },
        redraw,
    )
}

/// The window's view given a `CAMetalLayer` on the renderer's device, BGRA8 (`WINDOW_COLOR`)
fn metal_layer(window: &Window, metal: &Metal) -> Result<Retained<CAMetalLayer>, String> {
    let handle = window.window_handle().map_err(|e| e.to_string())?;
    let layer = CAMetalLayer::new();

    layer.setDevice(Some(metal.device().metal()));
    layer.setPixelFormat(WINDOW_COLOR);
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

/// The map on Metal as the application's layers feed it (the buildings), through the map's and the layers' API
impl MapTarget for Drawing {
    type Layer = Box<dyn Layer>;

    fn add_vector_tiles(&mut self) -> Result<u32, String> {
        let layer = isard_layers::vector_tiles::drawn::VectorLayer::new(self.metal.memory());

        let id = self.map.map.layers.add(Box::new(layer));

        self.map.vector_tiles.add(id);

        Ok(id)
    }

    fn vector_tiles(&mut self) -> (&mut VectorTileLoading, &mut Layers<dyn Layer>) {
        (&mut self.map.vector_tiles, &mut self.map.map.layers)
    }

    fn sprites(&mut self) -> &mut Sprites {
        &mut self.map.sprites
    }

    fn camera_as_moved(&self) -> isard_map::camera::Camera {
        let mut camera = self.map.map.nav.camera.clone();

        if let Some((pitch, zoom)) = self.map.map.nav.held() {
            (camera.pitch, camera.zoom) = (pitch, zoom);
        }

        camera
    }

    fn pixel_ratio(&self) -> f64 {
        self.ratio
    }

    fn add_symbols(&mut self) -> Result<u32, String> {
        let layer = SymbolLayer::new(self.metal.memory())?;

        Ok(self.map.map.layers.add(Box::new(layer)))
    }

    fn add_icon(&mut self, width: u32, height: u32, rgba: &[u8]) -> Option<(u32, u32)> {
        self.map.map.atlases.icons.add((width, height), rgba)
    }

    fn label_features(&mut self, features: &str, images: &str) -> Result<Labelling, String> {
        let read = |json: &str| Json::parse(json).map_err(|e| format!("labels: JSON malformed at {}", e.at));
        let (features, images) = (read(features)?, read(images)?);
        let map = &mut self.map;

        Ok(label_features(
            &features,
            &images,
            &map.fonts,
            &mut map.map.atlases.glyphs,
        ))
    }

    fn add_glyph_range(&mut self, font: &str, start: u32, bytes: Option<&[u8]>) {
        // A malformed file counts as an empty one, as on wgpu: its characters stay blank, it is not asked for again
        let read = bytes.map_or_else(Vec::new, |bytes| glyphs::read(bytes).unwrap_or_default());

        self.map.fonts.add((font.to_owned(), start), read);
    }

    fn add_lines(&mut self, lines: &Polylines, feature_count: usize) -> Result<u32, String> {
        let layer = LineLayer::new(self.metal.memory(), lines, (&[], false), feature_count)?;

        Ok(self.map.map.layers.add(Box::new(layer)))
    }

    fn set_line_dash(&mut self, id: u32, dash: f32, gap: f32) {
        if let Some(layer) = self.map.map.layers.scene_layer_mut::<LineLayer>(id) {
            layer.dash = [dash.max(0.0), gap.max(0.0), 0.0, 0.0];
        }
    }

    fn add_fills(
        &mut self,
        points: &[f64],
        (ring_start, polygon_start): (&[u32], &[u32]),
        feature: &[u32],
        feature_count: usize,
    ) -> Result<u32, String> {
        let points = isard_graphic_engine::scene::points(points);
        let polygons = Polygons {
            points: &points,
            ring_start,
            polygon_start,
        };
        let layer = FillLayer::new(self.metal.memory(), &polygons, feature, feature_count)?;

        Ok(self.map.map.layers.add(Box::new(layer)))
    }

    // As wgpu's engine styles them (`Engine::style_features`): evaluated feature by feature, then the layer's tables
    fn style_features(&mut self, id: u32, kind: &str, style: &str) -> Result<(), String> {
        let style = FeatureStyle::parse(kind, style)?;
        let (ramp, layer) = (style.ramp.clone(), style.layer);
        let gpu = self.metal.memory();
        let mut style = Some(style);

        with_features(&mut self.map.map.layers, id, None, |features| {
            let Some(style) = style.take() else { return };
            let mut styled = StyledFeatures::new(features.count);
            let (floats, mask) = styled.set_style(style, 0.0);

            features.set_style(gpu, &floats);
            features.set_mask(gpu, mask);
            features.set_ramp(gpu, ramp.as_ref().map(|r| (r.rgba.as_slice(), r.min, r.max)));
            features.layer = layer;
        });

        Ok(())
    }

    fn set_symbols(&mut self, id: u32, labels: &FeatureLabels) -> Result<(), String> {
        let memory = self.metal.memory();

        match self.map.map.layers.scene_layer_mut::<SymbolLayer>(id) {
            Some(layer) => layer.set_labels(
                memory,
                (&labels.anchors, &labels.boxes, &labels.styles),
                &labels.quads,
                &labels.paths,
            ),
            None => Ok(()),
        }
    }

    fn keep_layer_on_top(&mut self, id: u32) {
        self.map
            .map
            .layers
            .set_rank(id, isard_map::map::layers::Rank::KeptOnTop);
    }

    fn set_symbol_style(&mut self, id: u32, style: &SymbolStyle) {
        if let Some(layer) = self.map.map.layers.scene_layer_mut::<SymbolLayer>(id) {
            layer.set_style(
                (style.size.as_flattened(), style.opacity.as_flattened()),
                (style.min_zoom, style.max_zoom),
                (style.visible, style.occluded),
            );
        }
    }

    fn move_to(&mut self, pose: Pose, movement: Movement) {
        self.map.map.nav.move_to(pose, movement, self.now);
        (self.redraw)();
    }

    fn ground_mercator(&self, x: f64, y: f64) -> Option<glam::DVec2> {
        self.map
            .map
            .nav
            .ground_mercator((&relief!(self), &probes!(self, None)), x, y)
    }

    // The frame's whole GPU time, from its commands' own times (no part apart, unlike wgpu's timestamps)
    fn set_gpu_timing(&mut self, on: bool) -> bool {
        self.metal.set_timed(on);

        true
    }

    // The last frame measured: its number, then one part, the frame's whole (code 8)
    fn gpu_timings(&self) -> Vec<f64> {
        self.metal
            .time()
            .map(|(frame, ms)| vec![frame as f64, 8.0, -1.0, ms])
            .unwrap_or_default()
    }

    fn backend(&self) -> String {
        "Metal (isard-rhi)".to_owned()
    }

    // The engine's model layer (`isard_layers::city::models::layer`), its mesh made here and put in the GPU's memory at once
    fn add_built_in_models(&mut self, name: &str, glow: Option<isard_layers::city::models::Glow>) -> u32 {
        let gpu = self.metal.memory();
        let mut models = HeldModels::new(gpu, isard_layers::city::models::ModelLayer::new(Vec::new(), true));

        models.models.glow = glow;
        match BuiltInModel::of(name) {
            Some(model) => {
                let mesh = model.mesh(TreeColors::default());
                let positions = mesh
                    .primitives
                    .iter()
                    .flat_map(|p| p.positions.as_chunks::<3>().0.iter().copied());
                let reach = isard_layers::city::models::reach(mesh.anchor, positions);
                let uploaded =
                    UploadedMesh::of_primitives(gpu, (mesh.anchor, &mesh.primitives), Vec::new(), mesh.listed_features);

                models.set_mesh(gpu, uploaded, None, reach);
            }
            None => eprintln!("isard-native: no built-in model {name}"),
        }
        let id = self.map.map.layers.add(Box::new(models));

        (self.redraw)();
        id
    }

    fn add_placed(
        &mut self,
        models: Vec<u32>,
        options: &str,
        host: Box<dyn isard_system::Tasks>,
    ) -> Result<(), String> {
        self.map.add_placed(models, options, host)?;
        (self.redraw)();
        Ok(())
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
        let Some(pixels) = picking::pixels(self.metal.memory(), drawn.as_ref()) else {
            self.picks.put_back(id, pick);

            return Picked::OnItsWay;
        };
        let drawn = drawn.as_ref().map(|drawn| (drawn, pixels.as_slice()));

        Picked::Answered(self.map.map.picked(drawn, *ground, None))
    }
}

/// The wind of a model's file over the map (`--wind`), as with wgpu: a flow layer, its particles moving
fn add_wind(drawing: &mut Drawing, path: Option<&str>) {
    let Some(path) = path else {
        return;
    };
    let layer = FlowLayer::new(drawing.metal.memory(), 16384, 24).and_then(|mut layer| {
        layer.set_fields(super::wind_fields(path)?);
        layer.set_playing(true);

        Ok(layer)
    });

    match layer {
        Ok(layer) => _ = drawing.map.map.layers.add(Box::new(layer)),
        Err(error) => eprintln!("isard-native: the wind: {error}"),
    }
}

/// The wind through the streets around the view (`--street-wind`), as with wgpu: a street wind layer, its particles
/// moving, its squares solved on threads through `http`
fn add_street_wind(drawing: &mut Drawing, wind: Option<[f64; 2]>, http: isard_system::native::Network, wake: &Wake) {
    let Some([u, v]) = wind else {
        return;
    };
    let threads = match super::street_wind_threads(http, wake) {
        Ok(threads) => threads,
        Err(error) => return eprintln!("isard-native: the street wind's threads: {error}"),
    };
    let flow = match FlowLayer::new(drawing.metal.memory(), 16384, 24) {
        Ok(flow) => flow,
        Err(error) => return eprintln!("isard-native: the street wind: {error}"),
    };
    let mut layer = StreetWindLayer::new(flow);

    drawing.map.street_wind_tasks.set_host(Box::new(threads));
    layer.set_streets(super::street_wind_streets(), &mut drawing.map.street_wind_tasks);
    layer.set_wind(u, v);
    layer.flow.set_style(&super::street_wind_style());
    layer.flow.set_playing(true);
    _ = drawing.map.map.layers.add(Box::new(layer));
}

impl Drawing {
    /// The flow layers' step at the frame's time (`isard_layers::fields::step`); whether one plays or a street wind layer's
    /// square changed. A frame asked for when a square that failed is asked for again
    fn advance_flows(&mut self) -> bool {
        let step = isard_layers::fields::step::advance(
            self.map.map.layers.scene_layers_mut().map(|(_, layer)| layer),
            &mut self.map.street_wind_tasks,
            (self.metal.memory(), &self.map.map.nav.camera, self.now),
        );

        for error in &step.errors {
            eprintln!("isard-native: {error}");
        }
        if let Some(due) = step.wake_at {
            self.wake_later(due);
        }

        step.again
    }

    /// A frame asked for at `due` (ms, the frame's clock) unless one is asked for sooner
    fn wake_later(&mut self, due: f64) {
        let at = Instant::now() + std::time::Duration::from_secs_f64((due - self.now).max(0.0) / 1000.0);

        self.wake_at = Some(self.wake_at.map_or(at, |w| w.min(at)));
    }
}

/// The 3D Tiles layers of `urls` over the map (`isard_layers::city::tiles3d::layer`), through the GPU's memory, their
/// contents loaded on threads through `http` as with wgpu
fn add_tiles3d(drawing: &mut Drawing, urls: &[String], http: Network, wake: &Wake) {
    if urls.is_empty() {
        return;
    }
    match super::tiles3d_threads(http, wake) {
        Ok(threads) => drawing.map.tiles3d_tasks.borrow_mut().set_host(Box::new(threads)),
        Err(error) => eprintln!("isard-native: the 3D Tiles' threads: {error}"),
    }
    for url in urls {
        let layer = Tiles3dLayer::new(
            Tiles3dOptions {
                url: url.clone(),
                max_error: TILES3D_ERROR,
                geoid: false,
                compress_textures: true,
                splats: None,
            },
            Tiles3dHost {
                tasks: drawing.map.tiles3d_tasks.clone(),
                decode_images: Some(Rc::new(decode_images)),
                host: Rc::new(LayersHost::<Native>::new(drawing.redraw.clone())),
            },
        );

        drawing.map.map.layers.add(Box::new(layer));
    }
}

/// The point clouds of `urls` over the map (`isard_layers::lidar::layer`), through the GPU's memory, their contents
/// loaded on threads through `http` as with wgpu
fn add_point_clouds(drawing: &mut Drawing, urls: &[String], http: isard_system::native::Network, wake: &Wake) {
    if urls.is_empty() {
        return;
    }
    match super::point_cloud_threads(http, wake) {
        Ok(threads) => drawing.map.point_cloud_tasks.borrow_mut().set_host(Box::new(threads)),
        Err(error) => eprintln!("isard-native: the point clouds' threads: {error}"),
    }
    for url in urls {
        let crs = (
            isard_layers::lidar::layer::own_or_built_in(None),
            isard_layers::lidar::layer::PointCloudCrs::default(),
        );
        let gpu = drawing.metal.memory();

        let host = Rc::new(LayersHost::<Native>::new(drawing.redraw.clone()));
        let tasks = drawing.map.point_cloud_tasks.clone();

        match PointCloudLayer::new(gpu, Some(url.clone()), crs, tasks, host) {
            Ok(layer) => {
                drawing.map.map.layers.add(Box::new(layer));
            }
            Err(error) => eprintln!("isard-native: the point cloud {url}: {error}"),
        }
    }
}

/// The tactical graphics then the military symbols asked for (`--tactical`, `--military`), each layer's error printed;
/// the graphics' glyphs fetched through `http`
fn add_military(drawing: &mut Drawing, (tactical, military): (&[String], &[String]), http: &Network) {
    for json in tactical {
        if let Err(error) =
            super::tactical::add_tactical_graphics(drawing, json, &mut super::tactical::glyphs_from(http))
        {
            eprintln!("isard-native: {error}");
        }
    }
    for json in military {
        if let Err(error) = super::military::add_military_symbols(drawing, json) {
            eprintln!("isard-native: {error}");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use isard_graphic_engine::renderer::frame::FrameSource;
    use std::time::Duration;
    use winit::event::MouseScrollDelta;
    use winit::keyboard::KeyCode;

    /// The map on Metal with nothing on it: no layer, no network, the camera alone
    fn bare(metal: Metal) -> Drawing {
        let gpu = metal.memory();
        let grid = Rc::new(Grid::new(gpu));
        let map = MetalMap {
            map: GroundMap {
                ground: isard_graphic_engine::renderer::ground::Ground::new(grid.clone()),
                ..Default::default()
            },
            ..MetalMap::default()
        };
        let backdrop = Backdrop::new(gpu, grid);
        let shadows = Shadows::new(gpu, sun(false));

        Drawing {
            metal,
            renderer: Renderer::default(),
            map,
            backdrop,
            targets: Targets::default(),
            redraw: Rc::new(|| {}),
            started: Instant::now(),
            buildings: None,
            shadows,
            night: false,
            labels: None,
            placed: None,
            placement: isard_layers::labels::placing::Placement::default(),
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
            scene_images: Vec::new(),
            panoramas: Vec::new(),
            projector_depth: None,
            panorama: None,
            videos: Vec::new(),
        }
    }

    /// The frames' steps on both maps (the flight, the controls' motions) until neither moves any more
    fn settle(engine: &mut isard_wgpu::Engine, drawing: &mut Drawing) {
        for _ in 0..200 {
            FrameSource::apply_changes(engine);
            drawing.now = drawing.clock();
            FrameSource::apply_changes(drawing);
            if !engine.flying() && !drawing.map.map.nav.flying() && !drawing.map.map.nav.controls_going() {
                return;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        panic!(
            "still moving: wgpu flying {}, Metal flying {}, Metal controls {}",
            engine.flying(),
            drawing.map.map.nav.flying(),
            drawing.map.map.nav.controls_going()
        );
    }

    fn same_camera(engine: &isard_wgpu::Engine, drawing: &Drawing, step: &str) {
        let (wgpu, metal) = (engine.camera_as_moved(), &drawing.map.map.nav.camera);
        let pairs = [
            (wgpu.center.x, metal.center.x, "x"),
            (wgpu.center.y, metal.center.y, "y"),
            (wgpu.zoom, metal.zoom, "zoom"),
            (wgpu.pitch, metal.pitch, "pitch"),
            (wgpu.bearing, metal.bearing, "bearing"),
        ];

        for (a, b, what) in pairs {
            assert!(
                (a - b).abs() <= 1e-9 * b.abs().max(1.0),
                "{step}, {what}: wgpu {a}, Metal {b}"
            );
        }
    }

    /// The military symbols on Metal as the application adds them (`--military`), drawn to the picture wgpu draws
    /// (`military::tests`, `data/military.png`)
    #[test]
    fn military_symbols_as_on_wgpu() {
        use super::super::military::{add_military_symbols, tests as military};
        use crate::app::comparison::{HEIGHT, WIDTH};

        let Some(metal) = Metal::headless((1, 1)) else {
            return eprintln!("no Metal device: skipped");
        };
        let mut drawing = bare(metal);
        let mut pixels = Vec::new();

        add_military_symbols(&mut drawing, &military::options()).expect("the symbols");
        drawing.move_to(military::VIEW, Movement::Jump);

        let start = Instant::now();

        while start.elapsed() < military::DRAWN {
            drawing
                .frame(((WIDTH, HEIGHT), 1.0), Output::ReadBack(&mut pixels))
                .expect("a frame");
        }
        military::compare(&pixels, "Metal");
    }

    /// The tactical graphics on Metal as the application adds them (`--tactical`), drawn to the picture wgpu draws
    /// (`tactical::tests`, `data/tactical.png`)
    #[test]
    fn tactical_graphics_as_on_wgpu() {
        use super::super::military::tests::{DRAWN, compare_with};
        use super::super::tactical::{add_tactical_graphics, tests as tactical};
        use crate::app::comparison::{HEIGHT, WIDTH};

        let Some(metal) = Metal::headless((1, 1)) else {
            return eprintln!("no Metal device: skipped");
        };
        let mut drawing = bare(metal);
        let mut pixels = Vec::new();

        add_tactical_graphics(&mut drawing, &tactical::options(), &mut tactical::recorded_glyphs)
            .expect("the graphics");
        drawing.move_to(tactical::VIEW, Movement::Jump);

        let start = Instant::now();

        while start.elapsed() < DRAWN {
            drawing
                .frame(((WIDTH, HEIGHT), 1.0), Output::ReadBack(&mut pixels))
                .expect("a frame");
        }
        compare_with(
            &pixels,
            "tactical.png",
            "Metal",
            super::super::tactical::tests::TACTICAL_MAX_DIFF,
        );
    }

    /// The same events through the same controls (`super::controls`) move the camera on Metal as on wgpu: a drag, a
    /// right drag turning round what it grabbed, a key's eased move, a wheel's eased notch, a trackpad's scroll
    #[test]
    fn the_controls_move_the_camera_as_on_wgpu() {
        let mut engine = match isard_wgpu::Engine::headless(800, 600, false, Rc::new(|| {})) {
            Ok(engine) => engine,
            Err(error) => return eprintln!("no wgpu adapter ({error}): skipped"),
        };
        let Some(metal) = Metal::headless((1, 1)) else {
            return eprintln!("no Metal device: skipped");
        };
        let mut drawing = bare(metal);

        engine.move_to(
            Pose {
                lon: 2.35,
                lat: 48.85,
                zoom: 14.0,
                pitch: 40.0,
                bearing: 10.0,
            },
            Movement::Jump,
        );
        drawing.map.map.nav.camera = engine.camera_as_moved();

        let start = engine.camera_as_moved();

        let (mut on_wgpu, mut on_metal) = (Controls::default(), Controls::default());

        macro_rules! both {
            ($controls:ident . $method:ident ($($arg:expr),*)) => {{
                on_wgpu.$method(&mut engine, $($arg),*);
                on_metal.$method(&mut drawing, $($arg),*);
            }};
        }

        // A drag, held still before its release (no fling: the inertia's speed is the clock's)
        both!(controls.cursor((400.0, 300.0)));
        both!(controls.button(MouseButton::Left, ElementState::Pressed));
        both!(controls.cursor((450.0, 320.0)));
        both!(controls.cursor((500.0, 340.0)));
        std::thread::sleep(Duration::from_millis(60));
        both!(controls.button(MouseButton::Left, ElementState::Released));
        // A right drag turns and tilts
        both!(controls.button(MouseButton::Right, ElementState::Pressed));
        both!(controls.cursor((530.0, 330.0)));
        both!(controls.button(MouseButton::Right, ElementState::Released));
        settle(&mut engine, &mut drawing);
        same_camera(&engine, &drawing, "drags");
        let moved = &drawing.map.map.nav.camera;

        assert!(
            moved.center.distance(start.center) > 1e-6 && (moved.bearing - start.bearing).abs() > 1.0,
            "the drags moved and turned the camera"
        );

        both!(controls.key(KeyCode::ArrowLeft, ElementState::Pressed));
        both!(controls.key(KeyCode::ArrowLeft, ElementState::Released));
        settle(&mut engine, &mut drawing);
        same_camera(&engine, &drawing, "key");

        let zoom = drawing.map.map.nav.camera.zoom;

        both!(controls.wheel(MouseScrollDelta::LineDelta(0.0, 1.0), 2.0));
        settle(&mut engine, &mut drawing);
        let notch = Scroll::Notches(1.0).pixels() * isard_map::navigation::controls::WHEEL_RATE;

        assert!(
            (drawing.map.map.nav.camera.zoom - zoom - notch).abs() < 1e-6,
            "a notch zooms about a third of a level"
        );
        same_camera(&engine, &drawing, "wheel");

        both!(controls.wheel(MouseScrollDelta::PixelDelta((0.0, -12.0).into()), 2.0));
        settle(&mut engine, &mut drawing);
        same_camera(&engine, &drawing, "trackpad");
    }
}
