//! The application's window and its event loop (winit), the same on every backend: a frame asked for when the map or a
//! gesture needs one (`redraw`), drawn at most once per display refresh, the tasks run as answers come in

use super::Options;
use super::backend::NativeBackend;
use super::controls::{Controls, DOUBLE_TAP_TOLERANCE};
use super::native_map::{NativeMap, light};
use super::network::Wake;
use super::open::open;
use super::opening::Opening;
use super::picking::{self, CLICK_TOLERANCE, Picking};
use super::profile::Profile;
use isard_map::navigation::controls::Finger;
use isard_system::native::local::run_tasks;
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};
use winit::application::ApplicationHandler;
use winit::dpi::LogicalSize;
use winit::event::{ElementState, KeyEvent, MouseButton, StartCause, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop, EventLoopProxy};
use winit::keyboard::{Key, KeyCode, PhysicalKey};
use winit::window::{Window, WindowId};

/// While requests or delays are awaited, their tasks are run again this often if nothing else wakes the loop: the end
/// of a delay (a retry's) wakes nothing
const TASK_POLL: Duration = Duration::from_millis(50);

/// What wakes the event loop from the threads: an answer, an image, a tile is in
#[derive(Debug)]
struct Arrived;

/// Runs the map of `options` in a window on the backend `B` until it is closed
///
/// # Errors
///
/// When the window's event loop could not run, the map could not be opened or a frame could not be drawn
pub fn run<B: NativeBackend>(options: Options) -> Result<(), String> {
    // The scene's delegate, which the Info.plist names, is registered first (`scene`)
    #[cfg(target_os = "ios")]
    super::scene::register();

    let event_loop = EventLoop::<Arrived>::with_user_event()
        .build()
        .map_err(|e| e.to_string())?;
    let mut app = App::<B> {
        options,
        proxy: event_loop.create_proxy(),
        woken: Arc::default(),
        running: None,
        failed: None,
    };

    event_loop.run_app(&mut app).map_err(|e| e.to_string())?;

    app.failed.map_or(Ok(()), Err)
}

/// The application: its options, its window and map once the event loop runs
struct App<B: NativeBackend> {
    options: Options,
    proxy: EventLoopProxy<Arrived>,
    /// Set by the threads when they wake the loop, cleared when it handles it: one event for many answers
    woken: Arc<AtomicBool>,
    running: Option<Running<B>>,
    /// What stopped it, told once the event loop has ended (`run`)
    failed: Option<String>,
}

/// The map in its window
struct Running<B: NativeBackend> {
    window: Arc<Window>,
    /// What the window's frames go through
    surface: B::Surface,
    map: NativeMap<B>,
    /// The layers whose files are still read
    opening: Opening<B>,
    /// The window is hidden: no frame is drawn, one is asked for once it shows again
    hidden: bool,
    /// Device pixels per CSS pixel asked for (`--pixel-ratio`), else the screen's
    pixel_ratio: Option<f64>,
    night: bool,
    /// Where the map opened (longitude, latitude): its sun is the one there
    center: [f64; 2],
    /// The mouse, the trackpad and the keys moving the camera
    controls: Controls,
    /// The fingers on the screen: where each is and how far it moved since the gesture began (CSS pixels)
    touches: Vec<Finger>,
    /// Each finger's touch id, in `touches`' order
    touch_ids: Vec<u64>,
    /// What is under the pointer, hovered and clicked
    picking: Picking,
    /// The scripted moves profiled (`--profile`)
    profile: Option<Profile>,
}

impl<B: NativeBackend> App<B> {
    /// Stops the application on `error`
    fn fail(&mut self, event_loop: &ActiveEventLoop, error: String) {
        // On iOS the event loop never returns: told here
        #[cfg(target_os = "ios")]
        eprintln!("isard-native: {error}");
        self.failed = Some(error);
        event_loop.exit();
    }

    /// What the threads call once something is in
    fn wake(&self) -> Wake {
        let (proxy, woken) = (self.proxy.clone(), self.woken.clone());

        Arc::new(move || {
            if !woken.swap(true, Ordering::AcqRel) {
                // A loop that has ended has nothing left to wake
                let _ = proxy.send_event(Arrived);
            }
        })
    }

    fn start(&self, event_loop: &ActiveEventLoop) -> Result<Running<B>, String> {
        let options = &self.options;
        let attributes = Window::default_attributes()
            .with_title("isard")
            .with_inner_size(LogicalSize::new(options.size.0, options.size.1));
        let window = Arc::new(event_loop.create_window(attributes).map_err(|e| e.to_string())?);
        let (backend, surface) = B::windowed(&window, window.inner_size().into(), options.antialias)?;
        let ratio = options.pixel_ratio.unwrap_or_else(|| window.scale_factor());
        let size = B::window_size(&window, &surface, ratio);
        let asked = window.clone();
        let mut map = NativeMap::new(backend, size, ratio, Rc::new(move || asked.request_redraw()));

        let opening = open(&mut map, options, &self.wake())?;

        eprintln!(
            "isard-native: {} at {}×{} device pixels",
            map.backend.name(),
            size.0,
            size.1
        );
        window.request_redraw();

        Ok(Running {
            window,
            surface,
            map,
            opening,
            hidden: false,
            pixel_ratio: options.pixel_ratio,
            night: options.night,
            center: options.view.center,
            controls: Controls::default(),
            touches: Vec::new(),
            touch_ids: Vec::new(),
            picking: Picking::default(),
            profile: options
                .profile
                .map(|wait| Profile::new(isard_system::platform::now(), wait)),
        })
    }
}

impl<B: NativeBackend> ApplicationHandler<Arrived> for App<B> {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.running.is_some() {
            return;
        }
        match self.start(event_loop) {
            Ok(running) => self.running = Some(running),
            Err(error) => self.fail(event_loop, error),
        }
    }

    fn user_event(&mut self, _: &ActiveEventLoop, _: Arrived) {
        self.woken.store(false, Ordering::Release);
        if let Some(running) = &self.running {
            running.map.answered();
        }
    }

    fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
        // A task waiting for a delay (a retry) wakes nothing: the loop looks again a little later
        let polled = (run_tasks() > 0).then(|| Instant::now() + TASK_POLL);
        // The picking's answers are taken without drawing a frame, looked for again soon
        let picked = self
            .running
            .as_mut()
            .is_some_and(|running| running.picking.update(&mut running.map))
            .then(|| Instant::now() + picking::POLL);
        let due = self.running.as_ref().and_then(|running| running.map.due());

        event_loop.set_control_flow(match polled.into_iter().chain(picked).chain(due).min() {
            Some(at) => ControlFlow::WaitUntil(at),
            None => ControlFlow::Wait,
        });
    }

    fn new_events(&mut self, _: &ActiveEventLoop, cause: StartCause) {
        if let (StartCause::ResumeTimeReached { .. }, Some(running)) = (cause, &mut self.running) {
            running.map.woken(Instant::now());
        }
    }

    /// The map let go here: on macOS, Cmd+Q ends the process once this returns, without dropping anything, and the
    /// videos' temporary copies would stay
    fn exiting(&mut self, _: &ActiveEventLoop) {
        self.running = None;
    }

    fn window_event(&mut self, event_loop: &ActiveEventLoop, _: WindowId, event: WindowEvent) {
        let Some(running) = &mut self.running else {
            return;
        };

        match event {
            WindowEvent::CloseRequested
            | WindowEvent::KeyboardInput {
                event:
                    KeyEvent {
                        physical_key: PhysicalKey::Code(KeyCode::Escape),
                        state: ElementState::Pressed,
                        ..
                    },
                ..
            } => event_loop.exit(),
            WindowEvent::RedrawRequested if running.hidden => {}
            WindowEvent::RedrawRequested => match running.profiled_frame() {
                Ok(true) => {}
                Ok(false) => event_loop.exit(),
                Err(error) => self.fail(event_loop, error),
            },
            event => {
                if running.moved(&event) {
                    running.window.request_redraw();
                }
            }
        }
    }
}

impl<B: NativeBackend> Running<B> {
    /// Device pixels per CSS pixel
    fn ratio(&self) -> f64 {
        self.pixel_ratio.unwrap_or_else(|| self.window.scale_factor())
    }

    /// An event of the window, the mouse, the trackpad, the fingers or the keys; whether a frame is needed
    fn moved(&mut self, event: &WindowEvent) -> bool {
        let map = &mut self.map;

        match event {
            WindowEvent::Resized(_) => true,
            WindowEvent::Occluded(hidden) => {
                self.hidden = *hidden;
                !hidden
            }
            WindowEvent::ModifiersChanged(modifiers) => {
                self.controls.modifiers(modifiers.state());
                false
            }
            WindowEvent::CursorMoved { position, .. } => {
                let ratio = map.pixel_ratio();
                let at = (position.x / ratio, position.y / ratio);

                if self.controls.is_dragging(None) {
                    self.picking.follow(at);
                } else {
                    self.picking.hover(map, at);
                }
                self.controls.cursor(map, at)
            }
            WindowEvent::CursorLeft { .. } => {
                self.picking.leave();
                false
            }
            WindowEvent::MouseInput { state, button, .. } => {
                self.pressed(*button, *state);
                true
            }
            WindowEvent::MouseWheel { delta, .. } => {
                self.controls.wheel(map, *delta, self.window.scale_factor());
                true
            }
            WindowEvent::PinchGesture { delta, .. } => {
                self.controls.pinch(map, *delta);
                true
            }
            WindowEvent::RotationGesture { delta, .. } => {
                Controls::rotation(map, *delta);
                true
            }
            WindowEvent::Touch(touch) => {
                self.touched(touch);
                false
            }
            WindowEvent::KeyboardInput {
                event:
                    KeyEvent {
                        logical_key: Key::Character(written),
                        state,
                        repeat,
                        ..
                    },
                ..
            } if written.eq_ignore_ascii_case("n") && !self.controls.is_shortcut() => {
                if *state == ElementState::Pressed && !repeat {
                    self.night = !self.night;
                    map.set_sun(light(self.night, self.center));
                }
                false
            }
            WindowEvent::KeyboardInput {
                event:
                    KeyEvent {
                        physical_key: PhysicalKey::Code(code),
                        logical_key,
                        state,
                        ..
                    },
                ..
            } => self.controls.key(map, (*code, logical_key), *state),
            WindowEvent::Focused(false) => {
                Controls::unfocused(map);
                false
            }
            _ => false,
        }
    }

    /// A mouse's button pressed or released at the cursor. The left one released where it was pressed is a click,
    /// unless another button held the map
    fn pressed(&mut self, button: MouseButton, state: ElementState) {
        let map = &mut self.map;
        let at = self.controls.cursor_at();
        let holds_left = |controls: &Controls| controls.is_dragging(Some(MouseButton::Left));

        if state == ElementState::Released
            && button == MouseButton::Left
            && holds_left(&self.controls)
            && self.picking.release(map, at)
        {
            self.controls
                .click(map, at, isard_system::platform::now(), CLICK_TOLERANCE);

            return;
        }

        let held = holds_left(&self.controls);

        self.controls.button(map, button, state);
        if !held && holds_left(&self.controls) {
            self.picking.press(at, true);
        }
    }

    /// Touches as on the page (`isard_map::navigation::controls`): a finger pans the map, kept going on release, and
    /// its tap is a click; two tilt it moving up or down together, else zoom round their middle as they part and turn
    /// it as they turn
    fn touched(&mut self, touch: &winit::event::Touch) {
        use winit::event::TouchPhase;

        let ratio = self.map.pixel_ratio();
        let at = glam::DVec2::new(touch.location.x / ratio, touch.location.y / ratio);

        match touch.phase {
            TouchPhase::Started => {
                // A new gesture: told again from here, what moved by itself stops
                self.touches.push(Finger {
                    at,
                    moved: glam::DVec2::ZERO,
                });
                self.touches.iter_mut().for_each(|f| f.moved = glam::DVec2::ZERO);
                self.touch_ids.push(touch.id);
                self.picking.press((at.x, at.y), self.touches.len() == 1);
                self.map.grab();
                return;
            }
            TouchPhase::Ended | TouchPhase::Cancelled => {
                let lifted = self.touch_ids.iter().position(|id| *id == touch.id);

                if let Some(i) = lifted {
                    self.touch_ids.remove(i);
                    self.touches.remove(i);
                }
                if lifted.is_none() || !self.touches.is_empty() {
                    return;
                }
                if touch.phase == TouchPhase::Cancelled {
                    // The system took the gesture back: neither a click nor a pan that goes on
                    self.picking.cancel();
                    self.map.grab();

                    return;
                }
                if self.picking.release(&mut self.map, (at.x, at.y)) {
                    self.controls.click(
                        &mut self.map,
                        (at.x, at.y),
                        isard_system::platform::now(),
                        DOUBLE_TAP_TOLERANCE,
                    );
                } else if self.map.release(at.x, at.y) {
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
        self.picking.follow((at.x, at.y));
        match self.touches.as_slice() {
            [_] => self.map.drag(from.x, from.y, at.x, at.y),
            [a, b] => {
                let (finger, other) = if i == 0 { (*a, *b) } else { (*b, *a) };

                self.map.two_fingers(Finger { at: from, ..finger }, at, other);
            }
            _ => {}
        }
        self.touches[i].at = at;
        self.window.request_redraw();
    }

    /// A frame, the scripted moves stepped before it and timed after it when profiled (`--profile`, the main thread's CPU
    /// time: in the frame's own work, and in the whole of it); false once the profile is printed (the application quits)
    fn profiled_frame(&mut self) -> Result<bool, String> {
        let start = cpu_time::ThreadTime::now();

        run_tasks();

        let Some(mut profile) = self.profile.take() else {
            return self.frame().map(|()| true);
        };
        let now = isard_system::platform::now();
        let camera = self.map.camera_as_moved();

        if !profile.step(&mut self.map, now, (camera.width, camera.height)) {
            print!(
                "{}",
                profile.report(&format!("isard-native ({})", self.map.backend.name()))
            );

            return Ok(false);
        }

        let drawn = cpu_time::ThreadTime::now();

        self.frame()?;

        let render = drawn.elapsed().as_secs_f64() * 1000.0;

        profile.frame(&self.map, now, render, start.elapsed().as_secs_f64() * 1000.0);
        self.profile = Some(profile);
        self.window.request_redraw();

        Ok(true)
    }

    /// The map's frame drawn into the window at its size. No other is asked for because something loads: what arrives
    /// asks for its own
    fn frame(&mut self) -> Result<(), String> {
        let ratio = self.ratio();

        self.map
            .resize(B::window_size(&self.window, &self.surface, ratio), ratio);
        self.opening.add_read(&mut self.map)?;
        self.map.draw_frame(Some(&self.surface))?;

        Ok(())
    }
}
