//! What the user's controls ask of the camera, the same on the page and in the native app: the camera a key asks
//! for, the wheel's zoom eased over the next frames, a fling's pan kept going on release (inertia), the street-level
//! eye flown while its keys are held. The hosts read their own events (the DOM's, winit's) and hand over plain
//! values; `Controls::step` gives at each frame the moves to make, the host makes them (`Navigation::pan`, `zoom_at`).

use super::flight::Easing;
use super::requests::CameraRequest;
use super::{Movement, Navigation, Surfaces};
use crate::camera::{FirstPerson, PlaneFrame, Pose, TILE_SIZE};
use glam::{DVec2, DVec3};
use isard_geodesy::body::Body;
use isard_geodesy::crs::{lon_lat, mercator, wrap_degrees};
use isard_geodesy::projection::Projection;

/// Zoom levels per wheel pixel (a mouse notch is about 100 px: 1/3 of a level): isard's own (`MapLibre`'s: 1/450 for a
/// wheel, 1/100 for a trackpad)
pub const WHEEL_RATE: f64 = 1.0 / 300.0;
/// A scroll of fewer pixels than this is a trackpad's: followed at once, without easing. isard's own
pub const TRACKPAD_PIXELS: f64 = 40.0;
/// Time constant of the wheel zoom's easing (ms): the zoom still to make shrinks as `exp(-t / WHEEL_EASE_MS)`, about
/// 150 ms to settle whatever the frame rate. isard's own
pub const WHEEL_EASE_MS: f64 = 47.0;
/// The pan's speed kept on release decays with this time constant (ms): isard's own, as the inertia's other values
pub const INERTIA_DECAY: f64 = 280.0;
/// The drag's last moves the release speed is measured on (ms)
pub const INERTIA_WINDOW: f64 = 50.0;
/// The slowest pan a release keeps going (CSS pixels per ms). Slower than this, the pointer had stopped before it was
/// released: the map must not slide after it
const INERTIA_FROM: f64 = 0.1;
/// The speed under which the pan kept on release stops (CSS pixels per ms): a third of a pixel a frame at 60 Hz, no
/// longer seen moving, for frames no longer drawn
const INERTIA_UNTIL: f64 = 0.02;
/// The shortest time a release speed is measured over (ms, a frame at 60 Hz): two moves reported at the same time give
/// no speed
const INERTIA_SPAN: f64 = 16.0;
/// The wheel's zoom left under which it is made at once (levels: 0.14 % of the scale, a pixel at the edge of a 1400 px
/// view), so that the easing ends
const WHEEL_LAST: f64 = 0.002;
/// CSS pixels per arrow key press. `KEY_PAN`, `KEY_BEARING`, `KEY_PITCH` and `KEY_MS` are
/// `MapLibre`'s (`KeyboardHandler`)
pub const KEY_PAN: f64 = 100.0;
/// Degrees per Shift + left or right arrow
pub const KEY_BEARING: f64 = 15.0;
/// Degrees per Shift + up or down arrow
pub const KEY_PITCH: f64 = 10.0;
/// How long a key's move eases (ms)
pub const KEY_MS: f64 = 300.0;
/// Degrees the street-level eye turns per arrow key press
pub const EYE_TURN: f64 = 10.0;
/// Metres a second the street-level eye flies at 10 m above the ground; as fast as its height above that
pub const FLY_SPEED: f64 = 10.0;
/// The flying eye stays at least this high above the ground (metres)
pub const FLY_FLOOR: f64 = 0.5;
/// Degrees per CSS pixel a drag turns (across) and tilts (up and down) the camera: the right button, Ctrl or Shift.
/// isard's own
pub const ROTATE_RATE: f64 = 0.4;
/// Degrees of tilt per CSS pixel two fingers move up or down together (`MapLibre`'s rate)
pub const TOUCH_PITCH_RATE: f64 = 0.5;
/// CSS pixels a finger moves before a two-finger gesture is recognised, a tilt or a pinch: isard's own
/// (`MapLibre`'s for a two-finger tilt: 2)
pub const GESTURE_THRESHOLD: f64 = 6.0;
/// How many times as fast the street-level eye flies with Shift held
pub const SHIFT_FLY: f64 = 4.0;
/// CSS pixels of a browser's wheel line (`WheelEvent.deltaMode` 1: Firefox's mouse wheels, three lines a notch, so a
/// notch about the 100 px Chrome gives; `MapLibre` takes 40)
pub const LINE_PIXELS: f64 = 33.0;
/// Lines a mouse wheel's notch scrolls (winit's `LineDelta` counts notches; three lines is the systems' default)
pub const NOTCH_LINES: f64 = 3.0;
/// The street-level eye's field of view grows by `exp(pixels * EYE_ZOOM_RATE)` per wheel pixel
pub const EYE_ZOOM_RATE: f64 = 0.001;
/// A frame's time for a motion's first step (ms, 60 Hz), and the most one step covers (a stall jumps no further)
const FIRST_STEP_MS: f64 = 1000.0 / 60.0;
const LONGEST_STEP_MS: f64 = 64.0;

/// A key that moves the camera, named as the DOM's `KeyboardEvent.key` (`Key::named`)
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Key {
    /// Left arrow: pans left, with Shift turns left
    Left,
    /// Right arrow: pans right, with Shift turns right
    Right,
    /// Up arrow: pans up, with Shift tilts towards the horizon
    Up,
    /// Down arrow: pans down, with Shift tilts towards the ground
    Down,
    /// + or =: a level closer, with Shift two
    ZoomIn,
    /// - or _: a level farther, with Shift two
    ZoomOut,
    /// Faces north and levels the view
    North,
}

impl Key {
    /// The key a `KeyboardEvent.key` names: the arrows, + and = zoom in, - and _ out
    /// (`MapLibre`'s keys), 0 faces north (isard's own)
    #[must_use]
    pub fn named(name: &str) -> Option<Self> {
        Some(match name {
            "ArrowLeft" => Self::Left,
            "ArrowRight" => Self::Right,
            "ArrowUp" => Self::Up,
            "ArrowDown" => Self::Down,
            "+" | "=" => Self::ZoomIn,
            "-" | "_" => Self::ZoomOut,
            "0" => Self::North,
            _ => return None,
        })
    }

    /// The camera this key asks for from `pose`: the arrows pan `KEY_PAN` CSS pixels on screen (with Shift they turn
    /// and tilt), the zoom keys a level (with Shift two), 0 faces north and levels the view. `plane`: the projection
    /// the view is drawn in, if it is not Web Mercator's (`Camera::plane`)
    #[must_use]
    pub fn camera(self, shift: bool, pose: Pose, plane: Option<Projection>) -> CameraRequest {
        let only = CameraRequest::default();
        let pan = |x: f64, y: f64| panned(pose, DVec2::new(x, y), plane);

        match (self, shift) {
            (Self::Left, false) => pan(-KEY_PAN, 0.0),
            (Self::Right, false) => pan(KEY_PAN, 0.0),
            (Self::Up, false) => pan(0.0, -KEY_PAN),
            (Self::Down, false) => pan(0.0, KEY_PAN),
            (Self::Left | Self::Right, true) => CameraRequest {
                bearing: Some(pose.bearing + if self == Self::Left { -KEY_BEARING } else { KEY_BEARING }),
                ..only
            },
            (Self::Up | Self::Down, true) => CameraRequest {
                pitch: Some((pose.pitch + if self == Self::Up { KEY_PITCH } else { -KEY_PITCH }).max(0.0)),
                ..only
            },
            (Self::ZoomIn | Self::ZoomOut, _) => {
                let step = if shift { 2.0 } else { 1.0 };

                CameraRequest {
                    zoom: Some(pose.zoom + if self == Self::ZoomIn { step } else { -step }),
                    ..only
                }
            }
            (Self::North, _) => CameraRequest {
                bearing: Some(0.0),
                pitch: Some(0.0),
                ..only
            },
        }
    }

    /// How the street-level eye turns for this key: degrees of bearing and of pitch; None for a key that does not
    #[must_use]
    pub fn eye_turn(self) -> Option<(f64, f64)> {
        match self {
            Self::Left => Some((-EYE_TURN, 0.0)),
            Self::Right => Some((EYE_TURN, 0.0)),
            Self::Up => Some((0.0, EYE_TURN)),
            Self::Down => Some((0.0, -EYE_TURN)),
            _ => None,
        }
    }
}

/// The center moved by `screen` CSS pixels on screen: turned with the bearing, a vertical move stretched by the tilt;
/// in the plane of the view's projection, whose north the bearing counts from; the longitude wrapped, the latitude kept
/// within Web Mercator's
fn panned(pose: Pose, screen: DVec2, plane: Option<Projection>) -> CameraRequest {
    let bearing = pose.bearing.to_radians();
    let tilted = DVec2::new(screen.x, screen.y / pose.pitch.to_radians().cos().max(0.25));
    let world = TILE_SIZE * 2f64.powf(pose.zoom);
    let moved = DVec2::new(
        tilted.x * bearing.cos() - tilted.y * bearing.sin(),
        tilted.x * bearing.sin() + tilted.y * bearing.cos(),
    );
    let from = mercator(pose.lon, pose.lat);
    let at = plane.map_or_else(
        || from + moved / world,
        |plane| PlaneFrame::new(plane, from, world).mercator(moved),
    );
    let center = lon_lat(DVec2::new(at.x, at.y.clamp(0.0, 1.0)));

    CameraRequest {
        lon: Some(wrap_degrees(center.x)),
        lat: Some(center.y),
        ..CameraRequest::default()
    }
}

/// Where the street-level flight's key moves the eye (`KeyboardEvent.code`, the key's place on any layout: W, A, S,
/// D, E, Q): forward, right, up
#[must_use]
pub fn fly_direction(code: &str) -> Option<DVec3> {
    Some(match code {
        "KeyW" => DVec3::X,
        "KeyS" => DVec3::NEG_X,
        "KeyA" => DVec3::NEG_Y,
        "KeyD" => DVec3::Y,
        "KeyE" => DVec3::Z,
        "KeyQ" => DVec3::NEG_Z,
        _ => return None,
    })
}

/// The zoom a wheel's scroll asks for: `pixels` as a browser's `deltaY` (positive scrolls down, zooms out), at
/// `speed` (`Gestures.zoomSpeed`), a level at most
#[must_use]
pub fn wheel_zoom(pixels: f64, speed: f64) -> f64 {
    (-pixels * WHEEL_RATE * speed).clamp(-1.0, 1.0)
}

/// A wheel's scroll as the host's event gives it, positive down (zooming out)
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Scroll {
    /// CSS pixels: a trackpad, Chrome's mouse wheel (`deltaMode` 0), winit's `PixelDelta`
    Pixels(f64),
    /// A browser's lines (`deltaMode` 1, `LINE_PIXELS` each)
    Lines(f64),
    /// A mouse wheel's notches (winit's `LineDelta`, `NOTCH_LINES` lines each)
    Notches(f64),
}

impl Scroll {
    /// A browser's `WheelEvent`: its `deltaY` in its `deltaMode` (0 pixels, else lines)
    #[must_use]
    pub fn of_dom(delta_y: f64, delta_mode: u32) -> Self {
        if delta_mode == 0 {
            Self::Pixels(delta_y)
        } else {
            Self::Lines(delta_y)
        }
    }

    /// The scroll in CSS pixels
    #[must_use]
    pub fn pixels(self) -> f64 {
        match self {
            Self::Pixels(pixels) => pixels,
            Self::Lines(lines) => lines * LINE_PIXELS,
            Self::Notches(notches) => notches * NOTCH_LINES * LINE_PIXELS,
        }
    }
}

/// A finger on the screen: where it is and how far it moved since the gesture began (CSS pixels)
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Finger {
    /// Where it is (CSS pixels)
    pub at: DVec2,
    /// How far it moved since the gesture began (CSS pixels)
    pub moved: DVec2,
}

/// What two fingers do
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TwoFingers {
    /// Side by side, both moving up or down together: the camera tilts
    Tilt,
    /// Anything else: zoom by their spread, turn by their angle, pan by their midpoint
    Pinch,
}

/// The gesture two fingers make, once both moved (or one far, alone): a tilt if they lie side by side and both move up
/// or down together (as `MapLibre` and Google Earth take it), else a pinch; none before. A touch screen sends the
/// fingers' moves one after the other: the first one alone does not say yet which gesture it is
#[must_use]
pub fn recognize_two_finger_gesture(a: Finger, b: Finger) -> Option<TwoFingers> {
    let (length_a, length_b) = (a.moved.length(), b.moved.length());
    let (most, least) = (length_a.max(length_b), length_a.min(length_b));

    if most < GESTURE_THRESHOLD || (least < GESTURE_THRESHOLD / 2.0 && most < 2.0 * GESTURE_THRESHOLD) {
        return None;
    }

    let side_by_side = (a.at.y - b.at.y).abs() < (a.at.x - b.at.x).abs();
    let vertical = |f: Finger| f.moved.y.abs() > 2.0 * f.moved.x.abs();
    // Both up or both down; a finger that has not moved up or down is ruled out by `both_moved`
    let same_way = a.moved.y.signum() == b.moved.y.signum();
    let both_moved = a.moved.y.abs().min(b.moved.y.abs()) >= GESTURE_THRESHOLD / 2.0;

    if side_by_side && vertical(a) && vertical(b) && same_way && both_moved {
        Some(TwoFingers::Tilt)
    } else {
        Some(TwoFingers::Pinch)
    }
}

/// A pinch of one finger moving `from` → `to` while the other stays at `other` (CSS pixels): the midpoint before and
/// after, the spread's ratio (after / before; 0 when the fingers touch) and the degrees the fingers turned clockwise
#[must_use]
pub fn pinched(from: DVec2, to: DVec2, other: DVec2) -> (DVec2, DVec2, f64, f64) {
    let (before, after) = (from - other, to - other);
    let spread = if before.length() > 0.0 && after.length() > 0.0 {
        after.length() / before.length()
    } else {
        0.0
    };
    let turned = (after.y.atan2(after.x) - before.y.atan2(before.x)).to_degrees();

    ((from + other) / 2.0, (to + other) / 2.0, spread, turned)
}

/// The street-level eye after a drag of `moved` CSS pixels on a view `height` pixels high: the scene follows the
/// pointer as if grabbed (its field of view `fov` degrees across the height)
#[must_use]
pub fn eye_dragged(at: Pose, fov: f64, moved: DVec2, height: f64) -> Pose {
    let degrees = fov / height.max(1.0);

    Pose {
        bearing: at.bearing - moved.x * degrees,
        pitch: at.pitch + moved.y * degrees,
        ..at
    }
}

/// The time of a step (ms) of a motion that goes on by itself: since the `last` one, at most `LONGEST_STEP_MS`;
/// `FIRST_STEP_MS` for the first
fn step_ms(last: Option<f64>, now: f64) -> f64 {
    last.map_or(FIRST_STEP_MS, |last| (now - last).clamp(0.0, LONGEST_STEP_MS))
}

/// The moves the controls make at a frame (`Controls::step`), for the host to make
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Moves {
    /// A zoom around a screen point (levels, CSS pixels)
    pub zoom: Option<(f64, DVec2)>,
    /// A pan from a screen point to another (CSS pixels)
    pub pan: Option<(DVec2, DVec2)>,
    /// The street-level eye's flight: forward, right and up together, and the step's seconds
    pub fly: Option<(DVec3, f64)>,
}

/// The controls' motions between frames: the drag's last moves, the pan kept on release, the wheel's zoom still to
/// make, the flight's keys held; each with the time of its last step
#[derive(Clone, Debug, Default)]
pub struct Controls {
    /// The drag's recent moves: time (ms), CSS pixels
    trail: Vec<(f64, DVec2)>,
    /// The pan kept going: its speed (CSS pixels per ms), where it is, its last step's time
    inertia: Option<(DVec2, DVec2, f64)>,
    /// The wheel's zoom still to make, around a point
    wheel: Option<(f64, DVec2)>,
    wheel_step: Option<f64>,
    /// What the two fingers on the map do, once recognised (`recognize_two_finger_gesture`)
    fingers: Option<TwoFingers>,
    /// The flight's keys held (`fly_direction`), and how fast (`FLY_SPEED` times)
    flying: Vec<(String, DVec3)>,
    fly_speed: f64,
    fly_step: Option<f64>,
}

impl Controls {
    /// A press starts a gesture: what moved by itself stops (the inertia, the wheel's zoom), and two fingers are to be
    /// recognised again
    pub fn start_gesture(&mut self) {
        self.fingers = None;
        self.trail.clear();
        self.inertia = None;
        self.wheel = None;
    }

    /// The drag panned by `moved` CSS pixels at `now` (ms)
    pub fn dragged(&mut self, now: f64, moved: DVec2) {
        // Only the last moves are read on release: a long drag does not keep the others
        self.trail.retain(|(t, _)| now - t < INERTIA_WINDOW);
        self.trail.push((now, moved));
    }

    /// The drag released at `at` (CSS pixels) at `now` (ms): the pan kept going at the speed of its last moves, if
    /// fast enough (`INERTIA_FROM`); whether it goes on
    pub fn release(&mut self, now: f64, at: DVec2) -> bool {
        let recent: Vec<_> = self.trail.iter().filter(|(t, _)| now - t < INERTIA_WINDOW).collect();

        self.inertia = match recent.as_slice() {
            [first, _, ..] => {
                let span = (now - first.0).max(INERTIA_SPAN);
                let speed = recent.iter().map(|(_, moved)| *moved).sum::<DVec2>() / span;

                (speed.length() >= INERTIA_FROM).then_some((speed, at, now))
            }
            _ => None,
        };
        self.trail.clear();
        self.inertia.is_some()
    }

    /// Stops the pan kept going (a pinch, a turn, the wheel)
    pub fn stop_inertia(&mut self) {
        self.inertia = None;
    }

    /// Stops the wheel's zoom still to make (a key's move)
    pub fn stop_wheel(&mut self) {
        self.wheel = None;
    }

    /// A wheel's notch: `zoom` levels more to make around `at` (CSS pixels), eased over the next frames; a notch
    /// before the end of the last one adds to it
    pub fn wheel(&mut self, zoom: f64, at: DVec2) {
        let pending = self.wheel.map_or_else(
            || {
                self.wheel_step = None;
                0.0
            },
            |(pending, _)| pending,
        );

        self.inertia = None;
        self.wheel = Some((pending + zoom, at));
    }

    /// A key pressed (`down`) or released at `speed` (`Gestures.flySpeed`, four times with Shift); whether it is one of
    /// the flight's (`fly_direction`). Every key sets the speed, Shift's own press and release included: Shift held
    /// mid-flight speeds it up at once
    pub fn fly_key(&mut self, code: &str, down: bool, speed: f64) -> bool {
        self.fly_speed = speed;

        let Some(direction) = fly_direction(code) else {
            return false;
        };

        if down && self.flying.is_empty() {
            self.fly_step = None;
        }
        self.flying.retain(|(held, _)| held != code);
        if down {
            self.flying.push((code.to_owned(), direction));
        }
        true
    }

    /// The flight's keys all released (the map lost the focus)
    pub fn stop_flying(&mut self) {
        self.flying.clear();
    }

    /// Whether something moves by itself (a frame to ask for)
    #[must_use]
    pub fn going(&self) -> bool {
        self.wheel.is_some() || self.inertia.is_some() || !self.flying.is_empty()
    }

    /// The moves to make at the frame's time `now` (ms): the wheel's share of the zoom still to make, the pan kept
    /// going, decaying, the flight's step
    pub fn step(&mut self, now: f64) -> Moves {
        let mut moves = Moves::default();

        if let Some((pending, at)) = self.wheel {
            let share = 1.0 - (-step_ms(self.wheel_step, now) / WHEEL_EASE_MS).exp();
            let last = pending.abs() < WHEEL_LAST;
            let zoom = if last { pending } else { pending * share };

            self.wheel_step = Some(now);
            self.wheel = (!last).then_some((pending - zoom, at));
            moves.zoom = Some((zoom, at));
        }
        if let Some((speed, at, stepped)) = self.inertia {
            let dt = step_ms(Some(stepped), now);
            let to = at + speed * dt;
            let slower = speed * (-dt / INERTIA_DECAY).exp();

            self.inertia = (slower.length() > INERTIA_UNTIL).then_some((slower, to, now));
            moves.pan = Some((at, to));
        }
        if !self.flying.is_empty() {
            let direction = self.flying.iter().map(|(_, d)| *d).sum::<DVec3>();

            moves.fly = Some((direction * self.fly_speed, step_ms(self.fly_step, now) / 1000.0));
            self.fly_step = Some(now);
        }
        moves
    }
}

/// The street-level eye after a flight's step over `body`: `direction` (forward, right, up, times the speed asked)
/// for `seconds`, at `FLY_SPEED` metres a second, as fast as its height above 10 m; no lower than `FLY_FLOOR`.
/// `convergence`: how far the north its bearing counts from is clockwise from the true one (`View::convergence`)
#[must_use]
pub fn flown(
    (at, eye): (Pose, FirstPerson),
    direction: DVec3,
    seconds: f64,
    body: &Body,
    convergence: f64,
) -> (Pose, FirstPerson) {
    let speed = FLY_SPEED * (eye.height / 10.0).max(1.0) * seconds;
    let bearing = at.bearing.to_radians() + convergence;
    // Metres east and north
    let east = (direction.x * bearing.sin() + direction.y * bearing.cos()) * speed;
    let north = (direction.x * bearing.cos() - direction.y * bearing.sin()) * speed;

    (
        Pose {
            lon: at.lon + east / (body.metres_per_degree() * at.lat.to_radians().cos()),
            lat: at.lat + north / body.metres_per_degree(),
            ..at
        },
        FirstPerson {
            height: (eye.height + direction.z * speed).max(FLY_FLOOR),
            ..eye
        },
    )
}

/// The user's gestures on the camera, the same for every host (the page's engine, the native app on wgpu or on
/// Metal): the host reads its events and gives its surfaces (`Surfaces`) and its clock's time (`now`, ms)
impl Navigation {
    /// The drag panned from a screen point to another (CSS pixels): the camera moved, the move kept for the speed on
    /// release; at street level the eye turns, the scene following the pointer
    pub fn drag(&mut self, surfaces: Surfaces, now: f64, from: DVec2, to: DVec2) {
        if self.turn_eye(surfaces, to - from) {
            return;
        }
        self.pan(surfaces, from, to);
        self.controls.dragged(now, to - from);
    }

    /// A drag with the right button (or Ctrl, Shift) of `moved` CSS pixels at `speed` (`Gestures.rotateSpeed`): the
    /// camera turns and tilts (`ROTATE_RATE`); at street level the eye turns, the scene following the pointer
    pub fn turn(&mut self, surfaces: Surfaces, moved: DVec2, speed: f64) {
        if !self.turn_eye(surfaces, moved) {
            self.rotate(-moved.x * ROTATE_RATE * speed, -moved.y * ROTATE_RATE * speed);
        }
    }

    /// A finger of two moving from `finger.at` to `to` while `other` stays (their moves since the gesture began),
    /// at `speed` (`Gestures.rotateSpeed`): once recognised
    /// (`recognize_two_finger_gesture`), a tilt (`TOUCH_PITCH_RATE`) or a pinch; at street level the eye turns
    pub fn two_fingers(&mut self, surfaces: Surfaces, finger: Finger, to: DVec2, other: Finger, speed: f64) {
        if self.turn_eye(surfaces, to - finger.at) {
            return;
        }
        if self.controls.fingers.is_none() {
            self.controls.fingers = recognize_two_finger_gesture(finger, other);
        }
        match self.controls.fingers {
            // Both fingers up or down: the midpoint moves by half of this one's move
            Some(TwoFingers::Tilt) => self.rotate(0.0, -(to.y - finger.at.y) / 2.0 * TOUCH_PITCH_RATE * speed),
            Some(TwoFingers::Pinch) => {
                let (from_mid, to_mid, spread, turned) = pinched(finger.at, to, other.at);

                self.pinch(surfaces, (from_mid, to_mid), spread, turned);
            }
            // Not recognised yet: these few pixels move nothing
            None => {}
        }
    }

    /// A pinch: the ground under the fingers' midpoint follows it from `from_mid` to `to_mid` (CSS pixels), the camera
    /// zooms by the change of their spread (`spread`, after / before; none at 0) and turns with them (`turned`, degrees
    /// clockwise on the screen)
    pub fn pinch(&mut self, surfaces: Surfaces, (from_mid, to_mid): (DVec2, DVec2), spread: f64, turned: f64) {
        self.pan(surfaces, from_mid, to_mid);
        if spread > 0.0 {
            self.zoom_at(surfaces, spread.log2(), to_mid);
        }
        self.rotate(-turned, 0.0);
    }

    /// A wheel's scroll around a screen point, at `speed` (`Gestures.zoomSpeed`): a trackpad's small steps (pixels)
    /// followed at once, a mouse's notches eased over the next frames; at street level a narrower or wider field of
    /// view
    pub fn wheel(&mut self, surfaces: Surfaces, scroll: Scroll, at: DVec2, speed: f64) {
        let pixels = scroll.pixels();

        if let Some((pose, eye)) = self.first_person() {
            let fov = eye.fov * (pixels * EYE_ZOOM_RATE).exp();

            self.stand(surfaces, pose, FirstPerson { fov, ..eye });
            return;
        }

        let zoom = wheel_zoom(pixels, speed);

        if matches!(scroll, Scroll::Pixels(_)) && pixels.abs() < TRACKPAD_PIXELS {
            self.controls.stop_inertia();
            self.zoom_at(surfaces, zoom, at);
        } else {
            self.controls.wheel(zoom, at);
        }
    }

    /// At street level, the eye turned by a drag of `moved` CSS pixels (`eye_dragged`); whether it is one
    fn turn_eye(&mut self, surfaces: Surfaces, moved: DVec2) -> bool {
        let Some((pose, eye)) = self.first_person() else {
            return false;
        };

        self.stand(surfaces, eye_dragged(pose, eye.fov, moved, self.camera.height), eye);
        true
    }

    /// A key pressed: the camera eased where it asks (`KEY_MS`, at once with `reduced` motion), the street-level eye
    /// turned by the arrows
    pub fn key(&mut self, surfaces: Surfaces, key: Key, (shift, reduced): (bool, bool), now: f64) {
        if let Some((at, eye)) = self.first_person() {
            if let Some((bearing, pitch)) = key.eye_turn() {
                let turned = Pose {
                    bearing: at.bearing + bearing,
                    pitch: at.pitch + pitch,
                    ..at
                };

                self.stand(surfaces, turned, eye);
            }
            return;
        }

        let (pose, movement) = self.key_move(key, shift, reduced);

        self.move_to(pose, movement, now);
    }

    /// A key pressed or released at the flight's `speed` (`Gestures.flySpeed`), `SHIFT_FLY` times with Shift
    /// (`Controls::fly_key`); whether it is one of the flight's and the camera at street level
    pub fn fly_key(&mut self, code: &str, down: bool, shift: bool, speed: f64) -> bool {
        let speed = if shift { speed * SHIFT_FLY } else { speed };

        self.first_person().is_some() && self.controls.fly_key(code, down, speed)
    }

    /// The controls' moves at the frame's time `now` (ms): the wheel's eased zoom, the inertia, the street-level
    /// flight; whether one goes on (a frame to ask for)
    pub fn step_controls(&mut self, surfaces: Surfaces, now: f64) -> bool {
        let moves = self.controls.step(now);

        if let Some((zoom, at)) = moves.zoom {
            self.zoom_at(surfaces, zoom, at);
        }
        if let Some((from, to)) = moves.pan {
            self.pan(surfaces, from, to);
        }
        if let (Some((direction, seconds)), Some(eye)) = (moves.fly, self.first_person()) {
            let convergence = self.camera.view().convergence(self.camera.center);
            let (at, eye) = flown(eye, direction, seconds, &self.camera.body, convergence);

            self.stand(surfaces, at, eye);
        }
        self.controls.going()
    }

    /// Puts the eye at street level at `at`, `eye.height` metres above the relief there
    pub fn stand(&mut self, (ground, _): Surfaces, at: Pose, eye: FirstPerson) {
        let elevation = ground.relief_at(mercator(at.lon, at.lat)).unwrap_or(0.0);

        self.set_first_person(at, eye, elevation);
    }

    /// The camera a key asks for and how it goes there (`KEY_MS` eased, at once when the user asks for reduced
    /// motion); the wheel's zoom still to make stops
    pub fn key_move(&mut self, key: Key, shift: bool, reduced: bool) -> (Pose, Movement) {
        let pose = self.pose();
        let movement = if reduced {
            Movement::Jump
        } else {
            Movement::Ease {
                duration: KEY_MS,
                easing: Easing::EaseOut,
            }
        };

        let mut asked = key.camera(shift, pose, self.camera.plane).over(pose);

        // The globe keeps its size as an arrow takes it north or south, as a drag does
        asked.zoom += self.camera.globe_zoom_change(pose.lat, asked.lat);
        self.controls.stop_wheel();
        (asked, movement)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn named_keys_as_maplibre() {
        assert_eq!(Key::named("ArrowLeft"), Some(Key::Left));
        assert_eq!(Key::named("="), Some(Key::ZoomIn));
        assert_eq!(Key::named("_"), Some(Key::ZoomOut));
        assert_eq!(Key::named("x"), None);
    }

    #[test]
    fn a_pan_past_the_antimeridian_wraps_and_the_tilt_stretches_it() {
        let pose = |lon: f64, pitch: f64| Pose {
            lon,
            lat: 0.0,
            zoom: 0.0,
            pitch,
            bearing: 0.0,
        };
        let east = Key::Right.camera(false, pose(179.0, 0.0), None);
        let up = |pitch| Key::Up.camera(false, pose(0.0, pitch), None).lat.expect("a latitude");

        assert!(east.lon.expect("a longitude") < -100.0, "{east:?}");
        assert!(up(60.0) > up(0.0), "a tilted view pans farther up");
    }

    #[test]
    fn an_arrow_brings_what_it_points_at_to_the_center_of_a_projected_view() {
        // A polar grid whose north is the south at 135° E, sideways at 45° E, and Lambert-93 over Brest
        for (epsg, lon, lat) in [(3413, 135.0, 75.0), (3413, 45.0, 75.0), (2154, -4.5, 48.4)] {
            let mut nav = Navigation::default();

            (nav.camera.width, nav.camera.height) = (800.0, 600.0);
            nav.camera.plane = Projection::from_epsg(epsg);
            nav.camera.set_view(lon, lat, 6.0, 0.0, 0.0);

            for (key, x, y) in [(Key::Up, 400.0, 200.0), (Key::Right, 500.0, 300.0)] {
                let pointed = lon_lat(nav.camera.ground(&nav.camera.view(), x, y).expect("the ground"));
                let (to, _) = nav.key_move(key, false, false);

                assert!(
                    (to.lon - pointed.x).abs() < 1e-6 && (to.lat - pointed.y).abs() < 1e-6,
                    "EPSG:{epsg} at {lon}: {to:?} for {pointed}"
                );
            }
        }
    }

    #[test]
    fn a_street_level_eye_flies_where_it_looks_in_a_projected_view() {
        // At 135° E of the polar grid its north is the south; in Brittany, Lambert-93's is 5° off the true one
        for (code, lon, lat) in [(3413, 135.0, 75.0), (2154, -4.5, 48.4)] {
            let mut nav = Navigation::default();

            (nav.camera.width, nav.camera.height) = (800.0, 600.0);
            nav.camera.plane = Projection::from_epsg(code);

            let at = Pose {
                lon,
                lat,
                zoom: 0.0,
                pitch: 90.0,
                bearing: 0.0,
            };

            nav.set_first_person(at, FirstPerson { height: 2.0, fov: 75.0 }, 0.0);

            let view = nav.camera.view();
            let (moved, _) = flown(
                (at, FirstPerson { height: 2.0, fov: 75.0 }),
                DVec3::X,
                1.0,
                &Body::EARTH,
                view.convergence(nav.camera.center),
            );
            let on_plane = view.position(mercator(moved.lon, moved.lat), 0.0);

            // Up on the plane (its y south), where a bearing of 0 looks: the grid's north
            assert!(
                on_plane.y < 0.0 && on_plane.x.abs() < 1e-3 * on_plane.y.abs(),
                "{code}: {on_plane}"
            );
        }
    }

    #[test]
    fn an_arrow_north_keeps_the_globe_s_size() {
        let mut nav = Navigation::default();

        nav.camera.width = 800.0;
        nav.camera.height = 800.0;
        nav.camera.globe = true;
        nav.camera.center = mercator(0.0, 60.0);
        nav.camera.zoom = 2.0;

        let (to, _) = nav.key_move(Key::Up, false, false);
        let radius = |pose: Pose| 2f64.powf(pose.zoom) / pose.lat.to_radians().cos();
        let from = nav.pose();

        assert!(to.lat > from.lat + 1.0, "{to:?}");
        assert!((radius(to) / radius(from) - 1.0).abs() < 1e-9, "{to:?}");

        // A flat view: the zoom as it was
        nav.camera.globe = false;
        assert_eq!(nav.key_move(Key::Up, false, false).0.zoom, 2.0);
    }

    #[test]
    fn a_slow_release_keeps_nothing() {
        let mut controls = Controls::default();

        controls.dragged(990.0, DVec2::new(0.5, 0.0));
        controls.dragged(995.0, DVec2::new(0.5, 0.0));

        assert!(!controls.release(1000.0, DVec2::ZERO));
        assert!(!controls.going());
    }

    #[test]
    fn grabbing_stops_what_moves_by_itself() {
        let mut controls = Controls::default();

        controls.wheel(-0.3, DVec2::ZERO);
        controls.start_gesture();

        assert_eq!(controls.step(0.0), Moves::default());
    }

    #[test]
    fn the_flight_keys_held_add_up_and_a_release_drops_its_own() {
        let mut controls = Controls::default();

        controls.fly_key("KeyW", true, 1.0);
        controls.fly_key("KeyD", true, 1.0);
        controls.fly_key("KeyW", false, 1.0);

        assert!(!controls.fly_key("KeyX", true, 1.0));
        assert_eq!(controls.step(0.0).fly.map(|(d, _)| d), Some(DVec3::Y));
    }
}
