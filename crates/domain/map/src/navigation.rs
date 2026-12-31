//! The camera's state, without a GPU: where it stands and who placed it last, what its eye does not go through, the
//! user's grab and pivot, the camera held off what is in the way, its last frames, a flight's destination preloaded,
//! the relief it follows. The map holds it (`Navigation`) and moves the camera through it; it asks the relief's
//! altitude of the map (`ReliefAltitude`) and what was drawn of the renderer (`Probes`).

use crate::camera::Pose;
use crate::camera::scale::ground_distance;
use crate::camera::tiles::{ReliefTops, TileId};
use crate::camera::{Camera, FirstPerson, MAX_LAT, View};
use crate::camera::{FitBox, Padding};
use crate::ground::ReliefAltitude;
use flight::{Easing, Flight, FlyOptions};
use glam::{DVec2, DVec3};
use std::collections::HashMap;

#[cfg(isard_api)]
pub mod api;
pub mod controls;
pub mod flight;
pub mod requests;

/// How the camera goes to a pose (`Navigation::move_to`)
#[derive(Clone, Debug, PartialEq)]
pub enum Movement {
    /// At once
    Jump,
    /// An ease (`easeTo`)
    Ease {
        /// How long it lasts (ms)
        duration: f64,
        /// Its progress over time
        easing: Easing,
    },
    /// A flight zooming out on its way (`flyTo`)
    Fly {
        /// The larger side of the view (CSS pixels): how far a screen is
        viewport: f64,
        /// Its curve, speed or duration, easing
        options: FlyOptions,
    },
}

/// The zoom of a street-level view: fine enough a local frame for an eye a few metres up
const STREET_ZOOM: f64 = 20.0;
/// The zoom and the pitch (degrees) of the camera leaving street level: the street and the buildings round it, seen
/// from above. isard's own
const LEAVE_STREET: (f64, f64) = (18.0, 60.0);

/// Least height of the eye above the relief and the buildings by default (metres, `setCollisions`)
pub const CLEARANCE: f64 = 2.0;

/// Who last placed the camera
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Control {
    /// Set by the application (`setCamera`, `setFirstPerson`): it keeps its center as the relief comes in
    App,
    /// Moved by the user (drag, zoom, turn): finer relief keeps the eye in place (`Camera::settle_elevation`)
    User {
        /// The camera as the user's last move left it (center, zoom, elevation): each settle onto finer relief starts
        /// from it, so that where the camera ends depends on the relief only, not on the order its tiles arrived in
        base: Option<(DVec2, f64, f64)>,
    },
}

/// What the camera's eye does not go through (`setCollisions`): the relief, the buildings (whatever is drawn: 3D
/// Tiles, extrusions, models), and its least height above them (metres)
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Collisions {
    /// The relief
    pub ground: bool,
    /// What is drawn standing (3D Tiles, extrusions, models)
    pub buildings: bool,
    /// The eye's least height above them (metres)
    pub clearance: f64,
}

impl Default for Collisions {
    fn default() -> Self {
        Self {
            ground: true,
            buildings: false,
            clearance: CLEARANCE,
        }
    }
}

/// The pitch and zoom the application asked for, while the collisions draw the frame with others
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AskedPose {
    /// Degrees from straight down
    pub pitch: f64,
    /// Zoom level
    pub zoom: f64,
}

/// The camera's state: what places it and what it remembers of the frames before
#[derive(Debug)]
pub struct Navigation {
    /// Where the camera stands
    pub camera: Camera,
    /// The camera's view for this frame, computed once when the frame applies its changes (`update_views`) and read
    /// by the frame's later steps (the tiles' selection, the drawing)
    pub view: View,
    /// The view of a flight's destination at the camera's size, with its preload's generation: computed with `view`
    pub preload_view: Option<(u64, View)>,
    /// View of the last frame: what is on screen
    pub drawn: Option<View>,
    /// Last drag or zoom point (CSS pixels) and the altitude of the ground grabbed there (metres, exaggeration
    /// included): the next move from that point keeps the same ground point under the cursor
    grabbed_ground: Option<(DVec2, f64)>,
    /// The point a drag turns the camera around (`setPivot`): Mercator, and its altitude (metres, exaggeration
    /// included); the center without one
    pivot: Option<(DVec2, f64)>,
    /// Who last placed the camera, which says how it follows finer relief (`follow_relief`)
    control: Control,
    /// What the camera's eye does not go through (`setCollisions`)
    pub collisions: Collisions,
    /// The pitch and zoom the application asked for, while the collisions draw the frame with others (the camera held
    /// off what is in the way): given back at the next frame and read by `pose`, so that a camera set at each frame
    /// (`follow`) is the same again once nothing is in the way
    asked: Option<AskedPose>,
    /// Camera of the last frame (None before the first): the first one seen is where the camera starts, not a move
    last_camera: Option<[u64; 5]>,
    /// When it last moved (ms): still until it first moves
    moved_at: f64,
    /// The flight under way (`fly`), advanced at each frame (`advance_flight`)
    flight: Option<Flight>,
    /// The user's controls' motions between frames: the wheel's eased zoom, the inertia, the street-level flight
    controls: controls::Controls,
    /// Destination of a camera flight, with a generation number: its tiles loaded during the flight
    preload: Option<(u64, Camera)>,
    /// The last preload's generation
    preload_generation: u64,
    /// The highest ground of the relief loaded per tile, what the tiles' traversal lifts them to
    pub relief_tops: ReliefTops,
    /// The relief's generation the camera last followed (`follow`), None without relief: finer relief arrived since
    /// asks a frame
    relief_followed: Option<u64>,
    /// The camera of the last `move` event of the host (`camera_moved`), None before the first one
    notified_camera: Option<[u64; 5]>,
}

/// What the hosts read and ask of the navigation's bookkeeping
impl Navigation {
    /// Whether a flight is under way (`flyTo`, `easeTo`, a key's ease)
    #[must_use]
    pub fn flying(&self) -> bool {
        self.flight.is_some()
    }

    /// Whether a flight's destination has its tiles asked for (read by the tests)
    #[must_use]
    pub fn preloading(&self) -> bool {
        self.preload.is_some()
    }

    /// Whether the user's controls move the camera by themselves (the wheel's eased zoom, the inertia, the flight)
    #[must_use]
    pub fn controls_going(&self) -> bool {
        self.controls.going()
    }

    /// The pitch and the zoom the application asked for, while the camera is held off what is in the way
    #[must_use]
    pub fn asked(&self) -> Option<AskedPose> {
        self.asked
    }

    /// Whether the relief changed (its `generation`) since the camera last followed it: a frame to ask for
    #[must_use]
    pub fn relief_changed(&self, generation: u64) -> bool {
        generation != self.relief_followed.unwrap_or(0)
    }

    /// The turns go around the screen center again (`set_pivot`)
    pub fn clear_pivot(&mut self) {
        self.pivot = None;
    }

    /// A press starts a gesture: what moved by itself stops (`Controls::start_gesture`)
    pub fn start_gesture(&mut self) {
        self.controls.start_gesture();
    }

    /// The drag released at `at` (CSS pixels) at `now` (ms): the pan kept going (`Controls::release`); whether it goes
    /// on
    pub fn release(&mut self, now: f64, at: DVec2) -> bool {
        self.controls.release(now, at)
    }

    /// Zooms by `levels` around `at` (CSS pixels), eased over the next frames (a wheel's notch, a double click);
    /// nothing at street level, whose eye has no zoom
    pub fn zoom_by(&mut self, levels: f64, at: DVec2) {
        if self.camera.first_person.is_none() {
            self.controls.wheel(levels, at);
        }
    }

    /// The flight's keys all released (the map lost the focus)
    pub fn stop_flying(&mut self) {
        self.controls.stop_flying();
    }
}

impl Default for Navigation {
    /// Over Paris, at zoom 13, placed by the application, nothing drawn yet
    fn default() -> Self {
        let camera = Camera::new(2.424_573, 48.845_726, 13.0);

        Self {
            controls: controls::Controls::default(),
            view: camera.view(),
            camera,
            preload_view: None,
            drawn: None,
            grabbed_ground: None,
            pivot: None,
            control: Control::App,
            collisions: Collisions::default(),
            asked: None,
            last_camera: None,
            notified_camera: None,
            moved_at: f64::NEG_INFINITY,
            flight: None,
            preload: None,
            preload_generation: 0,
            relief_tops: ReliefTops::default(),
            relief_followed: None,
        }
    }
}

/// Where the view axis meets the relief (`relief_on_axis`): the altitudes taken again along it at most, the
/// difference (metres) at which one holds, and the halvings of the two it goes back and forth between
const AXIS_STEPS: usize = 8;
const AXIS_TOLERANCE: f64 = 0.01;
const AXIS_BISECTIONS: usize = 24;

impl Navigation {
    /// Places the camera as the application sets it (degrees, the conventions of `MapLibre`): a flight under way
    /// stops, a street-level view is left, and the camera keeps this center as the relief comes in
    pub fn set_camera(&mut self, pose: Pose) {
        self.stop_flight();
        self.place(pose);
    }

    /// The camera where the application or a flight puts it
    fn place(
        &mut self,
        Pose {
            lon,
            lat,
            zoom,
            pitch,
            bearing,
        }: Pose,
    ) {
        self.asked = None;
        self.camera.first_person = None;
        self.camera.set_view(lon, lat, zoom, pitch, bearing);
        self.control = Control::App;
    }

    /// The camera's pose as the application set it or the user moved it: longitude and latitude, zoom, pitch,
    /// bearing; its pitch and zoom those asked for while it is held off what is in the way (`asked`)
    #[must_use]
    pub fn pose(&self) -> Pose {
        let drawn = Pose::of(&self.camera);

        self.asked
            .map_or(drawn, |AskedPose { pitch, zoom }| Pose { zoom, pitch, ..drawn })
    }

    /// The street-level eye, if the camera is one: where it stands and looks (`Pose`'s center, bearing and pitch), its
    /// height above the ground and its field of view (degrees)
    #[must_use]
    pub fn first_person(&self) -> Option<(Pose, FirstPerson)> {
        self.camera.first_person.map(|eye| (Pose::of(&self.camera), eye))
    }

    /// Puts the camera at street level: an eye `eye.height` metres above the ground (at `elevation`) at `at`'s center,
    /// looking `at`'s bearing and pitch (0 straight down, 90 level, 180 straight up), its vertical field of view
    /// `eye.fov` degrees; what is not finite takes its default (1.7 m, level, 75°). `setCamera` leaves it
    pub fn set_first_person(&mut self, at: Pose, eye: FirstPerson, elevation: f64) {
        let finite = |v: f64, default: f64| if v.is_finite() { v } else { default };

        self.stop_flight();
        self.camera.center =
            isard_geodesy::crs::mercator(finite(at.lon, 0.0), finite(at.lat, 0.0).clamp(-MAX_LAT, MAX_LAT));
        self.camera.center.x = self.camera.center.x.rem_euclid(1.0);
        self.camera.zoom = STREET_ZOOM.min(self.camera.max_zoom);
        self.camera.bearing = finite(at.bearing, 0.0).rem_euclid(360.0);
        self.camera.pitch = finite(at.pitch, 90.0).clamp(1.0, 179.0);
        self.camera.elevation = elevation;
        self.camera.first_person = Some(FirstPerson {
            height: finite(eye.height, 1.7).max(0.0),
            fov: finite(eye.fov, 75.0).clamp(10.0, 140.0),
        });
        self.control = Control::App;
        self.asked = None;
    }

    /// Leaves the street-level view: the camera turning around a point again, above where the eye stood, facing the
    /// same way; nothing if it is not one
    pub fn leave_first_person(&mut self) {
        if let Some((at, _)) = self.first_person() {
            self.set_camera(Pose {
                zoom: LEAVE_STREET.0,
                pitch: LEAVE_STREET.1,
                ..at
            });
        }
    }

    /// Starts `flight` in place of the one under way, its destination's tiles loaded meanwhile (as Cesium does)
    pub fn fly(&mut self, flight: Flight) {
        let Pose {
            lon,
            lat,
            zoom,
            pitch,
            bearing,
        } = flight.destination();
        let mut destination = self.camera.clone();

        destination.first_person = None;
        destination.set_view(lon, lat, zoom, pitch, bearing);
        self.preload_generation += 1;
        self.preload = Some((self.preload_generation, destination));
        self.flight = Some(flight);
    }

    /// Moves the camera to `pose` as `movement` says, from the frame's time `now` (ms)
    pub fn move_to(&mut self, pose: Pose, movement: Movement, now: f64) {
        // Its zoom and pitch within the camera's limits: a way computed past them would reach them early, and the
        // camera stand still for the rest of the time
        let mut end = self.camera.clone();

        end.first_person = None;
        end.set_view(pose.lon, pose.lat, pose.zoom, pose.pitch, pose.bearing);

        let pose = Pose {
            zoom: end.zoom,
            pitch: end.pitch,
            ..pose
        };

        match movement {
            Movement::Jump => self.set_camera(pose),
            Movement::Ease { duration, easing } => self.fly(Flight::ease(self.pose(), pose, now, duration, easing)),
            Movement::Fly { viewport, options } => self.fly(Flight::fly(self.pose(), pose, viewport, now, options)),
        }
    }

    /// The camera framing `fit` within the view less `padding` (CSS pixels: top, right, bottom, left), at `pitch` and
    /// `bearing` (degrees), at most at `max_zoom`; None for a box that is not one (west past east, south past north)
    #[must_use]
    pub fn framing(
        &self,
        ground: &dyn ReliefAltitude,
        fit: FitBox,
        padding: Padding,
        (pitch, bearing): (f64, f64),
        max_zoom: f64,
    ) -> Option<Pose> {
        // Turning around the ground under the box's middle, as the camera will once set there
        let middle = (isard_geodesy::crs::mercator(fit.west, fit.north)
            + isard_geodesy::crs::mercator(fit.east, fit.south))
            / 2.0;
        let fitted = self
            .camera
            .fitted(fit, padding, pitch, bearing, ground.relief_at(middle).unwrap_or(0.0))?;
        let lon_lat = isard_geodesy::crs::lon_lat(fitted.center);

        Some(Pose {
            lon: lon_lat.x,
            lat: lon_lat.y,
            zoom: fitted.zoom.min(max_zoom),
            pitch: fitted.pitch,
            bearing: fitted.bearing,
        })
    }

    /// Stops the flight under way where it is, and the loading of its destination
    pub fn stop_flight(&mut self) {
        self.flight = None;
        self.preload = None;
    }

    /// The camera where the flight under way is at the frame's time `now` (ms), the flight ended once there; whether
    /// one goes on (a frame to ask for)
    pub fn advance_flight(&mut self, now: f64) -> bool {
        let Some((pose, flying)) = self.flight.as_ref().map(|flight| flight.at(now)) else {
            return false;
        };

        self.place(pose);
        if !flying {
            self.stop_flight();
        }
        flying
    }

    /// Computes this frame's views once the camera has taken its changes: the camera's, and that of a flight's
    /// destination at the camera's size, its tiles loaded in advance
    pub fn update_views(&mut self) {
        self.view = self.camera.view();
        self.preload_view = self.preload.as_ref().map(|(generation, destination)| {
            let mut destination = destination.clone();

            destination.width = self.camera.width;
            destination.height = self.camera.height;

            (*generation, destination.view())
        });
    }

    /// What the last copy of the scene's depth holds under a screen point (CSS pixels): its Mercator position, its
    /// altitude and the relief's there (metres, exaggeration included); None where nothing was drawn
    pub fn surface_point(&self, (ground, probes): Surfaces, x: f64, y: f64) -> Option<(DVec2, f64, f64)> {
        let (depth, view) = probes.depth_at(x, y)?;
        let ndc = glam::DVec4::new(
            2.0 * x / self.camera.width - 1.0,
            1.0 - 2.0 * y / self.camera.height,
            2.0 * depth - 1.0,
            1.0,
        );
        let p = view.inverse * ndc;
        let (m, altitude) = Camera::stand(&view, p.truncate() / p.w);

        Some((m, altitude, ground.relief_at(m).unwrap_or(0.0)))
    }

    /// Altitude (metres, exaggeration included) of the relief under a screen point from the copy kept on the CPU,
    /// without the GPU: the ground point under the ray at an altitude, the altitude there, and again. None without
    /// relief tiles there
    pub fn cpu_altitude(&self, ground: &dyn ReliefAltitude, x: f64, y: f64) -> Option<f64> {
        let view = self.camera.view();

        (0..3).try_fold(self.camera.elevation, |altitude, _| {
            ground.relief_at(self.camera.ground_at(&view, x, y, altitude)?)
        })
    }

    /// Altitude of the ground grabbed at a screen point: the one grabbed by the last move if it ended there, else
    /// what is drawn under the point, else the center's
    pub fn grabbed_altitude(&self, surfaces: Surfaces, at: DVec2) -> f64 {
        match self.grabbed_ground {
            Some((point, altitude)) if point == at => altitude,
            _ => self
                .surface_point(surfaces, at.x, at.y)
                .map_or(self.camera.elevation, |(_, altitude, _)| altitude),
        }
    }

    /// The Mercator position on the ground (the relief) under a screen point (CSS pixels), None above the horizon
    pub fn ground_mercator(&self, surfaces: Surfaces, x: f64, y: f64) -> Option<DVec2> {
        let altitude = self.altitude_under(surfaces, x, y);

        self.camera.ground_at(&self.camera.view(), x, y, altitude)
    }

    /// Altitude (metres, exaggeration included) of the ground under a screen point (CSS pixels), the center's where
    /// nothing tells
    fn altitude_under(&self, surfaces: Surfaces, x: f64, y: f64) -> f64 {
        self.cpu_altitude(surfaces.0, x, y)
            .or_else(|| self.surface_point(surfaces, x, y).map(|(_, altitude, _)| altitude))
            .unwrap_or(self.camera.elevation)
    }

    /// Metres a CSS pixel covers across the screen at a screen point, at the altitude of the ground there: two pixels
    /// side by side on a slope see points far from each other, which is no scale of the map. None above the horizon
    pub fn metres_per_pixel(&self, surfaces: Surfaces, x: f64, y: f64) -> Option<f64> {
        let altitude = self.altitude_under(surfaces, x, y);
        let view = self.camera.view();
        let at = |x| {
            Some(isard_geodesy::crs::lon_lat(
                self.camera.ground_at(&view, x, y, altitude)?,
            ))
        };

        Some(ground_distance(at(x - 0.5)?, at(x + 0.5)?, self.camera.body.radius))
    }

    /// The camera moved by the user: finer relief keeps its eye in place, and what the collisions made of the camera
    /// as drawn is the user's now
    fn moved_by_user(&mut self) {
        self.control = Control::User { base: None };
        self.asked = None;
    }

    /// Drags the ground from one screen point to another (CSS pixels); in relief, the ground point grabbed stays
    /// under the cursor
    pub fn pan(&mut self, surfaces: Surfaces, from: DVec2, to: DVec2) {
        if !from.is_finite() || !to.is_finite() {
            return;
        }
        self.stop_flight();

        let altitude = self.grabbed_altitude(surfaces, from);

        self.camera.pan_at(from, to, altitude);
        self.grabbed_ground = Some((to, altitude));
        self.moved_by_user();
    }

    /// Zooms by `delta` levels around a screen point (CSS pixels), which keeps the same ground point under it
    pub fn zoom_at(&mut self, surfaces: Surfaces, delta: f64, at: DVec2) {
        if !delta.is_finite() || !at.is_finite() {
            return;
        }
        self.stop_flight();

        // The relief kept on the CPU first: a wheel notch never waits for the GPU (a read back stalls it)
        let altitude = match self.grabbed_ground {
            Some((point, altitude)) if point == at => altitude,
            _ => self
                .cpu_altitude(surfaces.0, at.x, at.y)
                .unwrap_or_else(|| self.grabbed_altitude(surfaces, at)),
        };

        self.camera.zoom_at_altitude(delta, at, altitude);
        self.grabbed_ground = Some((at, altitude));
        self.moved_by_user();
    }

    /// Turns and tilts, in degrees: around the pivot if one is set (`set_pivot`), else around the screen center
    pub fn rotate(&mut self, bearing: f64, pitch: f64) {
        if !bearing.is_finite() || !pitch.is_finite() {
            return;
        }
        self.stop_flight();
        if let (Some((pivot, altitude)), None) = (self.pivot, &self.camera.first_person) {
            self.camera.rotate_around(pivot, altitude, bearing, pitch);
        } else {
            self.camera.bearing += bearing;
            self.camera.pitch += pitch;
            self.camera.clamp();
        }
        self.moved_by_user();
    }

    /// Sets the point the next turns and tilts go around (`rotate`): what is drawn under a screen point (CSS
    /// pixels). Returns whether something was drawn there; over nothing, the turns go around the center
    pub fn set_pivot(&mut self, surfaces: Surfaces, x: f64, y: f64) -> bool {
        self.pivot = self.surface_point(surfaces, x, y).map(|(m, altitude, _)| (m, altitude));

        self.pivot.is_some()
    }

    /// The altitude where the view axis of `camera` (its eye kept) meets the relief, looked for from `start`. Settled
    /// on an altitude (`Camera::settle_elevation`), the center slides along the axis, to where the relief differs on a
    /// slope: the altitude is taken again there, until it holds. On a steep slope this goes back and forth between two
    /// altitudes (a frame each when it was done once a frame: the camera shaking, the tiles in view with it); the axis
    /// meets the relief between them, and that point is bisected
    #[must_use]
    pub fn relief_on_axis(ground: &dyn ReliefAltitude, camera: &Camera, start: f64) -> f64 {
        let at = |h: f64| {
            let mut settled = camera.clone();

            settled.settle_elevation(h);
            ground.relief_at(settled.center)
        };
        let mut h = start;

        for _ in 0..AXIS_STEPS {
            let Some(next) = at(h) else {
                return h;
            };

            if (next - h).abs() < AXIS_TOLERANCE {
                return next;
            }

            let Some(after) = at(next) else {
                return next;
            };

            // The relief above the axis at one altitude, below it at the other: they bracket where it meets it
            let rise = next - h;

            if (after - next) * rise < 0.0 {
                let (mut from, mut to) = (h, next);

                for _ in 0..AXIS_BISECTIONS {
                    let middle = f64::midpoint(from, to);
                    let Some(g) = at(middle) else {
                        break;
                    };

                    if (g - middle) * rise > 0.0 {
                        from = middle;
                    } else {
                        to = middle;
                    }
                }

                return f64::midpoint(from, to);
            }

            h = next;
        }

        h
    }
}

/// The camera counts as moving until this long after its last change (ms)
const MOVING_MS: f64 = 100.0;
/// Metres off the point orbited the camera's arm is measured from (`hold_arm`)
const ARM_START: f64 = 1.0;
/// How far the eye may have moved since its arm was measured, in the arm's length, for the answer to hold
const ARM_DRIFT: f64 = 0.25;
/// Metres round the eye, past its clearance, within which what stands puts it among the buildings (`top_round_eye`)
const EYE_REACH: f64 = 3.0;
/// An eye less than this much of its arm over the tops round it is among them, its view filled with their roofs
const AMONG: f64 = 0.25;

/// The two ends of the camera's arm: longitude, latitude (degrees) and altitude (metres) of each
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ArmEnds {
    /// The point the camera orbits
    pub orbited: DVec3,
    /// Its eye
    pub eye: DVec3,
}

/// The camera's arm measured: its ends, its length (metres) and the fraction of it before the first layer's surface
/// (None: none)
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Arm {
    /// The point it orbits and its eye
    pub ends: ArmEnds,
    /// Its length (metres)
    pub metres: f64,
    /// The fraction of it before the first layer's surface; None: none on it
    pub first_surface_fraction: Option<f64>,
}

/// The top round the camera's eye measured: the altitude of the highest layer's surface within its reach (metres,
/// exaggeration included; None: nothing stands there)
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct EyeTop {
    /// The highest surface's altitude; None: nothing stands there
    pub top: Option<f64>,
}

/// What the navigation asks the renderer about what it drew, without waiting for the GPU: the copy of the scene's
/// depth from the last frames, and its probes (the scene drawn looking down or along a line, read back a frame or two
/// later). Each answer is the last measured, maybe for a camera of a frame or two before; asking again what changed
/// asks for a frame
pub trait Probes {
    /// The depth (0 to 1) the last copy of the scene's depth holds under a screen point (CSS pixels), and the view it
    /// was drawn from; None where nothing was drawn or before a copy
    fn depth_at(&self, x: f64, y: f64) -> Option<(f64, View)>;

    /// Without relief, the altitude of the meshes' floor under `center` (Mercator: the street between their roofs);
    /// None without a layer carrying its own ground (3D Tiles) or before a first answer
    fn under_center(&mut self, center: DVec2) -> Option<f64>;

    /// The first layer's surface on the camera's arm between `ends`; None before a first answer
    fn arm(&mut self, ends: ArmEnds) -> Option<Arm>;

    /// The highest layer's surface within `reach` metres of the camera's eye at `at` (degrees); None before a first
    /// answer
    fn top_round_eye(&mut self, at: DVec2, reach: f64) -> Option<EyeTop>;
}

/// What a gesture reads under a screen point: the relief's altitude (`ReliefAltitude`) and the depth drawn (`Probes`)
pub type Surfaces<'a> = (&'a dyn ReliefAltitude, &'a dyn Probes);

/// The relief a frame follows (`Navigation::follow`): its generation (a new one as finer tiles come in) and its
/// highest ground per tile, asked for only when the generation changed
pub type FollowedRelief<'a> = (u64, &'a dyn Fn() -> HashMap<TileId, f32>);

/// The camera's key: its center, zoom, pitch and bearing, bit for bit (a frame whose camera has not moved)
#[must_use]
pub fn key_of(c: &Camera) -> [u64; 5] {
    [c.center.x, c.center.y, c.zoom, c.pitch, c.bearing].map(f64::to_bits)
}

impl Navigation {
    /// Whether the camera moved since the host last asked (the page's `move` events, asked once a frame is drawn: the
    /// camera drawn, a flight's step included); true the first time
    pub fn camera_moved(&mut self) -> bool {
        let key = Some(key_of(&self.camera));
        let moved = key != self.notified_camera;

        self.notified_camera = key;
        moved
    }

    /// What the eye does not go through: the relief, the buildings, its least height above them (metres; the default
    /// one if not finite)
    pub fn set_collisions(&mut self, ground: bool, buildings: bool, clearance: f64) {
        self.collisions = Collisions {
            ground,
            buildings,
            clearance: if clearance.is_finite() {
                clearance.max(0.0)
            } else {
                CLEARANCE
            },
        };
    }

    /// Whether the camera changed less than `MOVING_MS` before `now` (ms), for the foveated loading; its change kept
    pub fn moving(&mut self, now: f64) -> bool {
        let key = key_of(&self.camera);

        if self.last_camera.is_some_and(|last| last != key) {
            self.moved_at = now;
        }
        self.last_camera = Some(key);

        now - self.moved_at < MOVING_MS
    }

    /// When (ms) a frame finds the camera no longer `moving` if it does not change again: a millisecond past the limit,
    /// so that no rounding of the clock finds it still moving
    #[must_use]
    pub const fn moving_until(&self) -> f64 {
        self.moved_at + MOVING_MS + 1.0
    }

    /// The camera before a frame, once the probes' answers are in: the pitch and zoom the application set given back
    /// (`restore_asked`), the relief's tops made again if the relief changed (`relief`: its generation and its tops
    /// per tile; None without relief), the center down to the ground (`follow_relief`), the eye kept clear
    /// (`keep_eye_clear`)
    pub fn follow(&mut self, ground: &dyn ReliefAltitude, probes: &mut dyn Probes, relief: Option<FollowedRelief>) {
        self.restore_asked();

        let generation = relief.map(|(generation, _)| generation);

        // Tops made again are another value to the traversals that keep theirs for the same ones: not while the first
        // tiles of the relief are waited for, its tops still empty
        if generation != self.relief_followed {
            self.relief_tops = ReliefTops::new(relief.map(|(_, tops)| tops()).unwrap_or_default());
        }
        self.relief_followed = generation;
        self.follow_relief(ground, probes, relief.is_some());
        self.keep_eye_clear(ground, probes, relief.is_some());
    }

    /// The pitch and zoom the application set given back before a frame (`asked`), the collisions applied again
    pub fn restore_asked(&mut self) {
        if let Some(AskedPose { pitch, zoom }) = self.asked.take() {
            (self.camera.pitch, self.camera.zoom) = (pitch, zoom);
            // The application may have set narrower limits since
            self.camera.clamp();
        }
    }

    /// The camera's center down to the ground under it, before a frame: the relief (`relief`: there is some), else the
    /// meshes' floor the probes measured. Moved by the user, the eye stays and nothing moves on screen; set by the
    /// application, its center holds and the camera rises and sinks with the ground
    pub fn follow_relief(&mut self, ground: &dyn ReliefAltitude, probes: &mut dyn Probes, relief: bool) {
        let under = if relief {
            ground.relief_at(self.camera.center)
        } else {
            probes.under_center(self.camera.center)
        };
        let Some(h) = under else {
            if !relief {
                self.camera.elevation = 0.0;
            }

            return;
        };

        if let Control::User { base } = &mut self.control {
            // Moved by the user (or finer relief under a camera they moved): the eye stays, the orbited point comes
            // down to the ground under the center, nothing moves on screen
            let still = self.last_camera == Some(key_of(&self.camera));
            let base = base.get_or_insert((self.camera.center, self.camera.zoom, self.camera.elevation));

            (self.camera.center, self.camera.zoom, self.camera.elevation) = *base;
            // The application may have set narrower limits since: kept, so that wider ones later do not bring it back
            self.camera.clamp();
            base.1 = self.camera.zoom;

            // Over relief, where the view axis meets it: the ground under the center the camera ends on
            let h = if relief {
                let start = ground.relief_at(self.camera.center).unwrap_or(h);

                Self::relief_on_axis(ground, &self.camera, start)
            } else {
                h
            };

            self.camera.settle_elevation(h);

            if still {
                self.last_camera = Some(key_of(&self.camera));
            }
        } else {
            // Set by the application: its center holds, the camera rises and sinks with the ground
            self.camera.elevation = h;
        }
    }

    /// The eye kept out of the relief and of the buildings (`collisions`), once the center has followed the relief:
    /// above the relief under it if there is some (`relief`; `Camera::keep_eye_above`: its pitch is lowered, towards
    /// looking straight down), then before the first layer's surface on its arm from the point it orbits (`hold_arm`)
    pub fn keep_eye_clear(&mut self, ground: &dyn ReliefAltitude, probes: &mut dyn Probes, relief: bool) {
        let Collisions {
            ground: above_ground,
            buildings,
            clearance,
        } = self.collisions;

        if self.camera.first_person.is_some() {
            return;
        }

        let asked = AskedPose {
            pitch: self.camera.pitch,
            zoom: self.camera.zoom,
        };

        if above_ground && relief {
            self.camera.keep_eye_above(clearance, |m| ground.relief_at(m));
        }
        if buildings {
            self.hold_arm(probes, clearance);
        }
        let moved = (self.camera.pitch, self.camera.zoom) != (asked.pitch, asked.zoom);

        if moved && matches!(self.control, Control::App) {
            self.asked = Some(asked);
        }
    }

    /// The eye among the buildings (under the highest of what stands round it, `top_round_eye`) brought in along its
    /// arm to `clearance` metres before the first layer's surface on it, from the point it orbits (a wall between
    /// them: following a vehicle down a street, the camera stays in the street), its pitch and bearing kept. Measured
    /// by a probe a frame or two late (`Probes::arm`): an answer is taken while the eye is still near where it was
    /// measured from
    fn hold_arm(&mut self, probes: &mut dyn Probes, clearance: f64) {
        let view = self.camera.view();
        let center = DVec3::new(0.0, 0.0, view.lift);
        let metres = (view.eye - center).length() / view.vertical;
        // From a little off the point orbited, on a facade or a roof itself when zoomed in on one
        let start = ARM_START.min(metres / 2.0);
        let from = center + (view.eye - center) * (start / metres);
        let end = |p: DVec3| {
            let (m, altitude) = Camera::stand(&view, p);
            let at = isard_geodesy::crs::lon_lat(m);

            DVec3::new(at.x, at.y, altitude)
        };
        let ends = ArmEnds {
            orbited: end(from),
            eye: end(view.eye),
        };
        let margin = clearance.max(view.near / view.vertical);
        // Only an eye among the buildings, under what stands round it or just over its roofs: one high in the air
        // over them stays, whatever hides the point it orbits (a vault over it, a roof)
        let top = probes.top_round_eye(ends.eye.truncate(), margin + EYE_REACH);

        if top
            .and_then(|t| t.top)
            .is_none_or(|top| ends.eye.z >= top + margin.max(metres * AMONG))
        {
            return;
        }

        let Some(arm) = probes.arm(ends) else {
            return;
        };
        let Some(before) = arm.first_surface_fraction else {
            return;
        };
        // The answer measured from an eye near this one only (a few frames of a move at most)
        let measured = view.geodetic(arm.ends.eye);

        if (measured - view.eye).length() / view.vertical > metres * ARM_DRIFT {
            return;
        }

        let hit = start + before * arm.metres;
        let kept = (hit - margin).max(start);

        if kept < metres {
            self.camera.zoom += (metres / kept).log2();
            self.camera.clamp();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Relief flat at 100 m, nothing drawn
    struct Flat;

    impl ReliefAltitude for Flat {
        fn relief_at(&self, _: DVec2) -> Option<f64> {
            Some(100.0)
        }
    }

    /// The meshes' floor at 30 m under any center, nothing on the arm nor round the eye
    struct Floor;

    impl Probes for Floor {
        fn depth_at(&self, _: f64, _: f64) -> Option<(f64, View)> {
            None
        }

        fn under_center(&mut self, _: DVec2) -> Option<f64> {
            Some(30.0)
        }

        fn arm(&mut self, _: ArmEnds) -> Option<Arm> {
            None
        }

        fn top_round_eye(&mut self, _: DVec2, _: f64) -> Option<EyeTop> {
            None
        }
    }

    /// A summit drawn under every screen point: its depth, from the view it is seen in
    struct Summit(f64, View);

    impl Probes for Summit {
        fn depth_at(&self, _: f64, _: f64) -> Option<(f64, View)> {
            Some((self.0, self.1.clone()))
        }

        fn under_center(&mut self, _: DVec2) -> Option<f64> {
            None
        }

        fn arm(&mut self, _: ArmEnds) -> Option<Arm> {
            None
        }

        fn top_round_eye(&mut self, _: DVec2, _: f64) -> Option<EyeTop> {
            None
        }
    }

    #[test]
    fn a_summit_as_high_as_the_eye_or_higher_is_found_where_it_is_drawn() {
        let mut nav = navigation();

        (nav.camera.zoom, nav.camera.pitch) = (13.0, 80.0);

        let view = nav.camera.view();
        let eye = Camera::altitude_of(&view, view.eye);
        let (width, height) = (nav.camera.width, nav.camera.height);
        // Some 20 km to the north
        let summit = nav.camera.center - DVec2::new(0.0, 7.5e-4);

        for altitude in [eye - 10.0, eye, eye + 300.0] {
            let (at, _) = view
                .screen_point(summit, altitude, 0.0, (width, height))
                .expect("in front of the camera");
            let placed = view.surface(summit, altitude * view.pixels_per_metre_at(summit));
            let clip = view.view_proj * placed.extend(1.0);
            let drawn = Summit(f64::midpoint(clip.z / clip.w, 1.0), view.clone());
            let (m, found, _) = nav.surface_point((&Flat, &drawn), at.x, at.y).expect("the summit");

            assert!(
                (m - summit).length() * view.world_size < 0.01,
                "{altitude}: {m} {summit}"
            );
            assert!((found - altitude).abs() < 0.1, "{altitude}: {found}");
        }
    }

    fn navigation() -> Navigation {
        let mut nav = Navigation::default();

        (
            nav.camera.width,
            nav.camera.height,
            nav.camera.pitch,
            nav.camera.elevation,
        ) = (800.0, 600.0, 50.0, 100.0);
        nav
    }

    #[test]
    fn a_pixel_covers_the_same_length_whatever_the_slope_it_shows() {
        /// Ridges running north, 40 pixels apart at the camera's zoom, some 200 m high
        struct Ridges(f64);

        impl ReliefAltitude for Ridges {
            fn relief_at(&self, m: DVec2) -> Option<f64> {
                Some(100.0 + 200.0 * (m.x * self.0 / 40.0).fract())
            }
        }

        let nav = navigation();
        let ridges = Ridges(nav.camera.world_size());
        let flat = nav.metres_per_pixel((&Flat, &Floor), 400.0, 300.0).unwrap();

        for x in 380..420 {
            let there = nav.metres_per_pixel((&ridges, &Floor), f64::from(x), 300.0).unwrap();

            // Nearer the camera on a ridge, not stretched by it
            assert!(there <= flat * 1.01 && there > flat * 0.5, "{x}: {there} for {flat}");
        }
    }

    #[test]
    fn zoom_keeps_the_ground_under_the_cursor() {
        let mut nav = navigation();
        let at = DVec2::new(600.0, 400.0);
        let before = nav.ground_mercator((&Flat, &Floor), at.x, at.y).unwrap();

        nav.zoom_at((&Flat, &Floor), 1.5, at);

        let after = nav.ground_mercator((&Flat, &Floor), at.x, at.y).unwrap();

        assert!((after - before).length() < 1e-9, "{before} {after}");
        assert_eq!(nav.control, Control::User { base: None });
    }

    #[test]
    fn pan_moves_the_grabbed_ground_to_the_cursor() {
        let mut nav = navigation();
        let (from, to) = (DVec2::new(300.0, 350.0), DVec2::new(500.0, 250.0));
        let grabbed = nav.ground_mercator((&Flat, &Floor), from.x, from.y).unwrap();

        nav.pan((&Flat, &Floor), from, to);

        let under = nav.ground_mercator((&Flat, &Floor), to.x, to.y).unwrap();

        assert!((under - grabbed).length() < 1e-9, "{grabbed} {under}");
    }

    #[test]
    fn the_axis_meets_flat_relief_at_its_altitude() {
        let nav = navigation();

        assert!((Navigation::relief_on_axis(&Flat, &nav.camera, 0.0) - 100.0).abs() < AXIS_TOLERANCE);
    }

    #[test]
    fn limits_set_after_a_gesture_hold_at_the_next_frames() {
        let mut nav = navigation();

        nav.zoom_at((&Flat, &Floor), 5.0, DVec2::new(400.0, 300.0));
        nav.follow_relief(&Flat, &mut Floor, true);
        assert!((nav.camera.zoom - 18.0).abs() < 1e-9);

        nav.camera.set_zoom_range(0.0, 16.0);
        nav.follow_relief(&Flat, &mut Floor, true);
        assert!((nav.camera.zoom - 16.0).abs() < 1e-9, "{}", nav.camera.zoom);

        // Wider limits later do not bring the old zoom back
        nav.camera.set_zoom_range(0.0, 22.0);
        nav.follow_relief(&Flat, &mut Floor, true);
        assert!((nav.camera.zoom - 16.0).abs() < 1e-9, "{}", nav.camera.zoom);
    }

    #[test]
    fn a_highest_pitch_set_while_the_eye_is_held_off_a_hill_holds_once_it_is_free() {
        let mut nav = navigation();

        nav.asked = Some(AskedPose {
            pitch: 70.0,
            zoom: 13.0,
        });
        nav.camera.set_max_pitch(45.0);
        nav.restore_asked();
        assert!((nav.camera.pitch - 45.0).abs() < 1e-9, "{}", nav.camera.pitch);
    }

    #[test]
    fn an_ease_past_the_highest_zoom_ends_with_its_time() {
        let mut nav = navigation();

        nav.camera.max_zoom = 16.0;
        nav.move_to(
            Pose {
                zoom: 22.0,
                ..nav.pose()
            },
            Movement::Ease {
                duration: 300.0,
                easing: flight::Easing::Sampled([0.0, 1.0].into()),
            },
            0.0,
        );
        assert!(nav.advance_flight(100.0));
        // A third of the way from 13 to 16, not to 22
        assert!((nav.camera.zoom - 14.0).abs() < 1e-9, "{}", nav.camera.zoom);
    }

    #[test]
    fn a_camera_set_by_the_app_follows_the_ground() {
        let mut nav = navigation();

        nav.follow_relief(&Flat, &mut Floor, true);
        assert!((nav.camera.elevation - 100.0).abs() < 1e-12);

        nav.follow_relief(&Flat, &mut Floor, false);
        assert!((nav.camera.elevation - 30.0).abs() < 1e-12);
    }

    const STREET: Pose = Pose {
        lon: 2.35,
        lat: 48.85,
        zoom: 0.0,
        pitch: 90.0,
        bearing: 0.0,
    };
    const EYE: FirstPerson = FirstPerson { height: 1.7, fov: 75.0 };

    #[test]
    fn a_flight_from_street_level_loads_the_view_from_above() {
        let mut nav = navigation();
        let above = Pose {
            zoom: 14.0,
            pitch: 0.0,
            ..STREET
        };

        nav.set_first_person(STREET, EYE, 0.0);
        nav.move_to(
            above,
            Movement::Ease {
                duration: 500.0,
                easing: flight::Easing::EaseOut,
            },
            0.0,
        );
        nav.update_views();

        let loaded = nav.preload_view.as_ref().map(|(_, view)| view.eye);

        nav.set_camera(above);
        // Looking straight down from its distance, not from an eye 1.7 m up; the elevation is the camera's own
        nav.camera.elevation = 0.0;
        assert_eq!(loaded, Some(nav.camera.view().eye));
    }

    #[test]
    fn a_street_level_eye_stands_as_far_north_as_the_map_and_on_the_world() {
        let mut nav = navigation();

        nav.set_first_person(Pose { lat: 89.0, ..STREET }, EYE, 0.0);
        assert!((nav.pose().lat - MAX_LAT).abs() < 1e-9, "{}", nav.pose().lat);

        nav.set_first_person(Pose { lon: 182.35, ..STREET }, EYE, 0.0);
        assert!((nav.pose().lon + 177.65).abs() < 1e-9, "{}", nav.pose().lon);
        assert_eq!(nav.first_person().map(|(_, eye)| eye), Some(EYE));
    }

    #[test]
    fn a_double_click_at_street_level_zooms_nothing() {
        let mut nav = navigation();

        nav.zoom_by(1.0, DVec2::ZERO);
        assert!(nav.controls_going());

        nav.start_gesture();
        nav.set_first_person(STREET, EYE, 0.0);
        nav.zoom_by(1.0, DVec2::ZERO);
        assert!(!nav.controls_going());
    }

    #[test]
    fn the_tops_are_not_made_again_while_the_first_relief_is_waited_for() {
        let mut nav = navigation();
        let made = std::cell::Cell::new(0);
        let tops = || {
            made.set(made.get() + 1);
            std::collections::HashMap::new()
        };

        for _ in 0..3 {
            nav.follow(&Flat, &mut Floor, Some((0, &tops)));
        }
        assert_eq!(made.get(), 1);
        assert!(!nav.relief_changed(0) && nav.relief_changed(1));

        nav.follow(&Flat, &mut Floor, Some((1, &tops)));
        assert_eq!(made.get(), 2);
    }

    #[test]
    fn the_camera_it_starts_with_is_not_a_move() {
        let mut nav = navigation();

        // A clock that does not go on (a frozen page) must not keep the camera moving from its first frame
        assert!(!nav.moving(5.0));
        assert!(!nav.moving(5.0));

        nav.camera.bearing = 30.0;

        assert!(nav.moving(6.0));
        assert!(nav.moving(6.0 + MOVING_MS - 1.0));
        assert!(!nav.moving(6.0 + MOVING_MS));
        assert!(!nav.moving(nav.moving_until().floor()));
    }
}
