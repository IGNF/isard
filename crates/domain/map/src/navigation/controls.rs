//! What the user's controls ask of the camera, the same on the page and in the native app: the camera a key asks
//! for, the wheel's zoom eased over the next frames, a fling's pan kept going on release (inertia), the street-level
//! eye flown while its keys are held. The hosts read their own events (the DOM's, winit's) and hand over plain
//! values; `Controls::step` tells at each frame what to move, the host moves it (`Navigation::pan`, `zoom_at`).

use super::flight::{Easing, Pose};
use super::requests::CameraRequest;
use super::{Movement, Navigation, Surfaces};
use crate::camera::FirstPerson;
use glam::{DVec2, DVec3};
use isard_geodesy::crs::{lon_lat, mercator};

/// Zoom levels per wheel pixel (a mouse notch is about 100 px: 1/3 of a level)
pub const WHEEL_RATE: f64 = 1.0 / 300.0;
/// A scroll of fewer pixels than this is a trackpad's: followed at once, without easing
pub const TRACKPAD_PIXELS: f64 = 40.0;
/// Time constant of the wheel zoom's easing (ms): the zoom still to make shrinks as `exp(-t / WHEEL_EASE_MS)`, about
/// 150 ms to settle whatever the frame rate
pub const WHEEL_EASE_MS: f64 = 47.0;
/// The pan's speed kept on release decays with this time constant (ms)
pub const INERTIA_DECAY: f64 = 280.0;
/// The drag's last moves the release speed is measured on (ms)
pub const INERTIA_WINDOW: f64 = 50.0;
/// CSS pixels per arrow key press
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
/// Metres of the ground per degree of latitude (the flight's steps, a few metres each)
const METRES_PER_DEGREE: f64 = 111_320.0;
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
    /// The key a `KeyboardEvent.key` names: the arrows, + and = zoom in, - and _ out, 0 faces north (`MapLibre`'s keys)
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
    /// and tilt), the zoom keys a level (with Shift two), 0 faces north and levels the view
    #[must_use]
    pub fn camera(self, shift: bool, pose: Pose) -> CameraRequest {
        let only = CameraRequest::default();
        let pan = |x: f64, y: f64| panned(pose, DVec2::new(x, y));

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
/// the longitude wrapped, the latitude kept within Web Mercator's
fn panned(pose: Pose, screen: DVec2) -> CameraRequest {
    let bearing = pose.bearing.to_radians();
    let tilted = DVec2::new(screen.x, screen.y / pose.pitch.to_radians().cos().max(0.25));
    // Web Mercator units (0 to 1 across the world, y down); the world is 512 CSS pixels at zoom 0
    let world = 512.0 * 2f64.powf(pose.zoom);
    let moved = DVec2::new(
        tilted.x * bearing.cos() - tilted.y * bearing.sin(),
        tilted.x * bearing.sin() + tilted.y * bearing.cos(),
    ) / world;
    let at = mercator(pose.lon, pose.lat) + moved;
    let center = lon_lat(DVec2::new(at.x, at.y.clamp(0.0, 1.0)));

    CameraRequest {
        lon: Some((center.x + 180.0).rem_euclid(360.0) - 180.0),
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

/// The step of a motion that goes on by itself, `dt` ms after its last one (none before its first)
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
    /// The flight's keys held (`fly_direction`), and how fast (`FLY_SPEED` times)
    flying: Vec<(String, DVec3)>,
    fly_speed: f64,
    fly_step: Option<f64>,
}

impl Controls {
    /// The map grabbed: what moved by itself stops (the inertia, the wheel's zoom)
    pub fn grab(&mut self) {
        self.trail.clear();
        self.inertia = None;
        self.wheel = None;
    }

    /// The drag panned by `moved` CSS pixels at `now` (ms)
    pub fn dragged(&mut self, now: f64, moved: DVec2) {
        self.trail.push((now, moved));
    }

    /// The drag released at `at` (CSS pixels) at `now` (ms): the pan kept going at the speed of its last moves, if
    /// fast enough (a tenth of a pixel a millisecond); whether it goes on
    pub fn release(&mut self, now: f64, at: DVec2) -> bool {
        let recent: Vec<_> = self.trail.iter().filter(|(t, _)| now - t < INERTIA_WINDOW).collect();

        self.inertia = match recent.as_slice() {
            [first, _, ..] => {
                let span = (now - first.0).max(16.0);
                let speed = recent.iter().map(|(_, moved)| *moved).sum::<DVec2>() / span;

                (speed.length() >= 0.1).then_some((speed, at, now))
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
            let last = pending.abs() < 0.002;
            let zoom = if last { pending } else { pending * share };

            self.wheel_step = Some(now);
            self.wheel = (!last).then_some((pending - zoom, at));
            moves.zoom = Some((zoom, at));
        }
        if let Some((speed, at, stepped)) = self.inertia {
            let dt = (now - stepped).min(LONGEST_STEP_MS);
            let to = at + speed * dt;
            let slower = speed * (-dt / INERTIA_DECAY).exp();

            self.inertia = (slower.length() > 0.02).then_some((slower, to, now));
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

/// The street-level eye after a flight's step: `direction` (forward, right, up, times the speed asked) for `seconds`,
/// at `FLY_SPEED` metres a second, as fast as its height above 10 m; no lower than `FLY_FLOOR`
#[must_use]
pub fn flown((at, eye): (Pose, FirstPerson), direction: DVec3, seconds: f64) -> (Pose, FirstPerson) {
    let speed = FLY_SPEED * (eye.height / 10.0).max(1.0) * seconds;
    let bearing = at.bearing.to_radians();
    // Metres east and north
    let east = (direction.x * bearing.sin() + direction.y * bearing.cos()) * speed;
    let north = (direction.x * bearing.cos() - direction.y * bearing.sin()) * speed;

    (
        Pose {
            lon: at.lon + east / (METRES_PER_DEGREE * at.lat.to_radians().cos()),
            lat: at.lat + north / METRES_PER_DEGREE,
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
    /// release
    pub fn drag(&mut self, surfaces: Surfaces, now: f64, from: DVec2, to: DVec2) {
        self.pan(surfaces, from, to);
        self.controls.dragged(now, to - from);
    }

    /// A wheel's scroll of `pixels` (a browser's `deltaY`) around a screen point, at `speed` (`Gestures.zoomSpeed`):
    /// a trackpad's small steps (`in_pixels`) followed at once, a mouse's notches eased over the next frames
    pub fn wheel(&mut self, surfaces: Surfaces, pixels: f64, in_pixels: bool, at: DVec2, speed: f64) {
        let zoom = wheel_zoom(pixels, speed);

        if in_pixels && pixels.abs() < TRACKPAD_PIXELS {
            self.controls.stop_inertia();
            self.zoom_at(surfaces, zoom, at);
        } else {
            self.controls.wheel(zoom, at);
        }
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

    /// A key pressed or released at the flight's `speed` (`Controls::fly_key`); whether it is one of the flight's and
    /// the camera at street level
    pub fn fly_key(&mut self, code: &str, down: bool, speed: f64) -> bool {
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
            let (at, eye) = flown(eye, direction, seconds);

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

        self.controls.stop_wheel();
        (key.camera(shift, pose).over(pose), movement)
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
        let east = Key::Right.camera(false, pose(179.0, 0.0));
        let up = |pitch| Key::Up.camera(false, pose(0.0, pitch)).lat.expect("a latitude");

        assert!(east.lon.expect("a longitude") < -100.0, "{east:?}");
        assert!(up(60.0) > up(0.0), "a tilted view pans farther up");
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
        controls.grab();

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
