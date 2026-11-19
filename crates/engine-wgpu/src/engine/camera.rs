//! The camera and its interactions: set, moved by the user (drag, zoom, turn), cast on the ground and back, its
//! flight's destination loaded in advance; and the camera following the relief under its center.

use super::{Control, Engine};
#[cfg(target_arch = "wasm32")]
use crate::js;
use glam::DVec2;
use isard_core::view::camera::{self, Camera, MAX_LAT, View};
use wasm_bindgen::prelude::*;

/// The camera counts as moving until this long after its last change (ms)
const MOVING_MS: f64 = 100.0;

/// Where the view axis meets the relief (`relief_on_axis`): the altitudes taken again along it at most, the
/// difference (metres) at which one holds, and the halvings of the two it goes back and forth between
const AXIS_STEPS: usize = 8;
const AXIS_TOLERANCE: f64 = 0.01;
const AXIS_BISECTIONS: usize = 24;
/// The eye's least height above the relief and the buildings by default (metres, `setCollisions`)
const CLEARANCE: f64 = 2.0;
/// Metres off the point orbited the camera's arm is measured from (`hold_arm`)
const ARM_START: f64 = 1.0;
/// How far the eye may have moved since its arm was measured, in the arm's length, for the answer to hold
const ARM_DRIFT: f64 = 0.25;
/// Metres round the eye, past its clearance, within which what stands puts it among the buildings (`top_round_eye`)
const EYE_REACH: f64 = 3.0;
/// An eye less than this much of its arm over the tops round it is among them, its view filled with their roofs
const AMONG: f64 = 0.25;

/// What the camera's eye does not go through (`setCollisions`): the relief, the buildings (whatever is drawn: 3D
/// Tiles, extrusions, models), and its least height above them (metres)
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Collisions {
    ground: bool,
    buildings: bool,
    clearance: f64,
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

#[wasm_bindgen]
impl Engine {
    /// Sets the camera (degrees, the conventions of `MapLibre`): leaves a street-level view, and the camera keeps this
    /// center as the relief comes in
    #[wasm_bindgen(js_name = setCamera)]
    pub fn set_camera(&mut self, lon: f64, lat: f64, zoom: f64, pitch: f64, bearing: f64) {
        self.held = None;
        self.camera.first_person = None;
        self.camera.set_view(lon, lat, zoom, pitch, bearing);
        self.control = Control::App;
    }

    /// A street-level view: the eye `height` metres above the ground at `lon`, `lat` (degrees), looking `bearing`
    /// (degrees clockwise from north) and `pitch` (0 straight down, 90 level, 180 straight up), with a vertical field
    /// of view of `fov` degrees. A camera set with `setCamera` turns around a point again
    #[wasm_bindgen(js_name = setFirstPerson)]
    pub fn set_first_person(&mut self, lon: f64, lat: f64, height: f64, bearing: f64, pitch: f64, fov: f64) {
        let finite = |v: f64, default: f64| if v.is_finite() { v } else { default };

        self.camera.center = camera::mercator(finite(lon, 0.0), finite(lat, 0.0).clamp(-85.0, 85.0));
        // Fine enough a local frame for an eye a few metres up
        self.camera.zoom = 20.0_f64.min(self.camera.max_zoom);
        self.camera.bearing = finite(bearing, 0.0).rem_euclid(360.0);
        self.camera.pitch = finite(pitch, 90.0).clamp(1.0, 179.0);
        self.camera.elevation = self.relief_at(self.camera.center).unwrap_or(0.0);
        self.camera.first_person = Some(camera::FirstPerson {
            height: finite(height, 1.7).max(0.0),
            fov: finite(fov, 75.0).clamp(10.0, 140.0).to_radians(),
        });
        self.control = Control::App;
        self.held = None;
        (self.redraw)();
    }

    /// Lowest and highest zoom levels the camera accepts
    #[wasm_bindgen(js_name = setZoomRange)]
    pub fn set_zoom_range(&mut self, min: f64, max: f64) {
        self.camera.set_zoom_range(min, max);
    }

    /// Keeps the eye `clearance` metres above the relief (`ground`, on by default) and above what stands round it
    /// (`buildings`: 3D Tiles, extrusions, models, off by default), 2 m by default: tilted towards a hill or a tower,
    /// or zoomed in close, the camera tilts up rather than go into it
    #[wasm_bindgen(js_name = setCollisions)]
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

    /// Highest pitch the camera accepts, degrees (up to 85)
    #[wasm_bindgen(js_name = setMaxPitch)]
    pub fn set_max_pitch(&mut self, max: f64) {
        self.camera.set_max_pitch(max);
    }

    /// Loads in advance the tiles of a camera flight's destination; `clearPreload` when the flight ends
    pub fn preload(&mut self, lon: f64, lat: f64, zoom: f64, pitch: f64, bearing: f64) {
        let mut camera = self.camera.clone();

        camera.set_view(lon, lat, zoom, pitch, bearing);
        self.preload_generation += 1;
        self.preload = Some((self.preload_generation, camera));
    }

    /// Stops loading the tiles of the flight's destination (`preload`)
    #[wasm_bindgen(js_name = clearPreload)]
    pub fn clear_preload(&mut self) {
        self.preload = None;
    }

    /// Drags the ground from one screen point to another (CSS pixels); in relief, the ground point grabbed stays
    /// under the cursor
    pub fn pan(&mut self, x0: f64, y0: f64, x1: f64, y1: f64) {
        if ![x0, y0, x1, y1].iter().all(|v| v.is_finite()) {
            return;
        }

        let (from, to) = (DVec2::new(x0, y0), DVec2::new(x1, y1));
        let altitude = self.grabbed(from);

        self.camera.pan_at(from, to, altitude);
        self.grab = Some((to, altitude));
        self.control = Control::User { base: None };
        // Moved from the camera as drawn: what the collisions made of it is the user's now
        self.held = None;
    }

    /// Zooms by `delta` levels around a screen point (CSS pixels), which keeps the same ground point under it
    #[wasm_bindgen(js_name = zoomAt)]
    pub fn zoom_at(&mut self, delta: f64, x: f64, y: f64) {
        if ![delta, x, y].iter().all(|v| v.is_finite()) {
            return;
        }

        let at = DVec2::new(x, y);
        // The relief kept on the CPU first: a wheel notch never waits for the GPU (a read back stalls it)
        let altitude = match self.grab {
            Some((point, altitude)) if point == at => altitude,
            _ => self.cpu_altitude(x, y).unwrap_or_else(|| self.grabbed(at)),
        };

        self.camera.zoom_at_altitude(delta, at, altitude);
        self.grab = Some((at, altitude));
        self.control = Control::User { base: None };
        // Moved from the camera as drawn: what the collisions made of it is the user's now
        self.held = None;
    }

    /// Turns and tilts, in degrees: around the pivot if one is set (`setPivot`), else around the screen center
    pub fn rotate(&mut self, bearing: f64, pitch: f64) {
        if !bearing.is_finite() || !pitch.is_finite() {
            return;
        }
        if let (Some((pivot, altitude)), None) = (self.pivot, &self.camera.first_person) {
            self.camera.rotate_around(pivot, altitude, bearing, pitch);
        } else {
            self.camera.bearing += bearing;
            self.camera.pitch += pitch;
            self.camera.clamp();
        }
        self.control = Control::User { base: None };
        // Moved from the camera as drawn: what the collisions made of it is the user's now
        self.held = None;
    }

    /// Sets the point the next turns and tilts go around (`rotate`): what is drawn under a screen point (CSS
    /// pixels). Returns whether something was drawn there; over nothing, the turns go around the center
    #[wasm_bindgen(js_name = setPivot)]
    pub fn set_pivot(&mut self, x: f64, y: f64) -> bool {
        self.pivot = self.surface_point(x, y).map(|(m, altitude, _)| (m, altitude));

        self.pivot.is_some()
    }

    /// The turns go around the screen center again
    #[wasm_bindgen(js_name = clearPivot)]
    pub fn clear_pivot(&mut self) {
        self.pivot = None;
    }

    /// Longitudes and latitudes the view covers on the ground, `[west, south, east, north]` (degrees): the screen's
    /// border cast on the ground, or on the far plane where it passes the horizon
    #[must_use]
    pub fn bounds(&self) -> Box<[f64]> {
        let [west, south, east, north] = self.view_bounds();

        Box::new([west.max(-180.0), south, east.min(180.0), north])
    }
}

impl Engine {
    /// The camera as set or moved (`camera`): its pitch and zoom those the application set where the collisions drew
    /// the frame with others
    #[must_use]
    pub fn camera_as_moved(&self) -> Camera {
        let mut camera = self.camera.clone();

        if let Some((pitch, zoom)) = self.held {
            (camera.pitch, camera.zoom) = (pitch, zoom);
        }

        camera
    }

    /// Screen point (CSS pixels) of a ground position, or `height` metres above it, None behind the camera
    #[must_use]
    pub fn screen_point(&self, lon: f64, lat: f64, height: Option<f64>) -> Option<[f64; 2]> {
        let view = self.camera.view();
        let m = camera::mercator(lon, lat);
        // On the relief: its altitude there (from the coarse copy kept on the CPU)
        let altitude = self.relief_at(m).unwrap_or(0.0) + height.filter(|h| h.is_finite()).unwrap_or(0.0);
        // On the plane or the sphere, on the copy of the world nearest to the center; past the horizon of the
        // globe, hidden by the body
        let shift = -(m.x - self.camera.center.x).round();
        let p = view.position(m, shift);

        if view.globe.factor > 0.0 && !view.faces_camera(p) {
            return None;
        }

        let clip = view.view_proj * glam::DVec4::new(p.x, p.y, p.z + altitude * view.vertical, 1.0);

        if clip.w <= 0.0 {
            return None;
        }

        let (x, y) = (clip.x / clip.w, clip.y / clip.w);

        Some([
            f64::midpoint(x, 1.0) * self.camera.width,
            f64::midpoint(-y, 1.0) * self.camera.height,
        ])
    }

    /// `bounds` with its longitudes on the copy of the world of the camera's center, past ±180° across the antimeridian
    /// (a view of more than the world: the whole world, -180° to 180°)
    pub(crate) fn view_bounds(&self) -> [f64; 4] {
        const STEPS: u32 = 8;
        let view = self.camera.view();
        let (w, h) = (self.camera.width, self.camera.height);
        let (lo, hi) = (0..=STEPS)
            .flat_map(|k| {
                let t = f64::from(k) / f64::from(STEPS);

                [(t * w, 0.0), (t * w, h), (0.0, t * h), (w, t * h)]
            })
            .map(|(x, y)| {
                let m = self
                    .camera
                    .ground_at(&view, x, y, self.camera.elevation)
                    .unwrap_or_else(|| {
                        let (_, far) = self.camera.ray(&view, x, y);

                        view.plane_mercator(DVec2::new(far.x, far.y))
                    });

                camera::lon_lat(m)
            })
            .fold((DVec2::INFINITY, DVec2::NEG_INFINITY), |(lo, hi), p| {
                (lo.min(p), hi.max(p))
            });
        let (west, east) = if hi.x - lo.x >= 360.0 {
            (-180.0, 180.0)
        } else {
            (lo.x, hi.x)
        };

        [west, lo.y.max(-MAX_LAT), east, hi.y.min(MAX_LAT)]
    }

    /// The time of this frame (ms) and whether the camera changed less than `MOVING_MS` ago, for the foveated loading
    pub(super) fn camera_motion(&mut self) -> (f64, bool) {
        let key = key_of(&self.camera);
        let now = crate::host::now();

        if key != self.last_camera {
            self.last_camera = key;
            self.moved_at = now;
        }

        (now, now - self.moved_at < MOVING_MS)
    }

    /// The view of a camera flight's destination at the canvas size, with its generation: its tiles load in advance
    pub(super) fn preload_view(&self) -> Option<(u64, View)> {
        self.preload.as_ref().map(|(generation, camera)| {
            let mut camera = camera.clone();

            camera.width = self.camera.width;
            camera.height = self.camera.height;

            (*generation, camera.view())
        })
    }

    /// The camera onto the relief under its center; without relief, onto the meshes' floor there
    /// (`surface_under_center`), at sea level over nothing (and before the relief's tiles)
    pub(super) fn follow_relief(&mut self) {
        let generation = self.terrain.as_ref().map_or(0, |(source, _)| source.generation());

        // The relief's tops per tile, what the selection lifts the tiles to, made again as the relief changes
        if generation != self.relief_followed || self.terrain.is_none() != self.relief_tops.is_empty() {
            self.relief_tops = isard_core::view::camera::ReliefTops::new(
                self.terrain
                    .as_ref()
                    .map(|(source, exaggeration)| source.tops(*exaggeration))
                    .unwrap_or_default(),
            );
        }
        self.relief_followed = generation;

        let ground = if self.terrain.is_some() {
            self.relief_at(self.camera.center)
        } else {
            self.surface_under_center()
        };
        let Some(h) = ground else {
            if self.terrain.is_none() {
                self.camera.elevation = 0.0;
            }

            return;
        };

        if let Control::User { base } = &mut self.control {
            // Moved by the user (or finer relief under a camera they moved): the eye stays, the orbited point comes
            // down to the ground under the center, nothing moves on screen
            let still = key_of(&self.camera) == self.last_camera;
            let base = *base.get_or_insert((self.camera.center, self.camera.zoom, self.camera.elevation));

            (self.camera.center, self.camera.zoom, self.camera.elevation) = base;

            // Over relief, where the view axis meets it: the ground under the center the camera ends on
            let h = if self.terrain.is_some() {
                let start = self.relief_at(self.camera.center).unwrap_or(h);

                self.relief_on_axis(&self.camera, start)
            } else {
                h
            };

            self.camera.settle_elevation(h);

            if still {
                self.last_camera = key_of(&self.camera);
            }
        } else {
            // Set by the application: its center holds, the camera rises and sinks with the ground
            self.camera.elevation = h;
        }
    }

    /// The eye kept out of the relief and of the buildings (`setCollisions`), once the center has followed the
    /// relief: above the relief under it (`Camera::keep_eye_above`, the camera tilted up), then before the first layer's
    /// surface on its arm from the point it orbits (`hold_arm`)
    pub(super) fn keep_eye_clear(&mut self) {
        let Collisions {
            ground,
            buildings,
            clearance,
        } = self.collisions;

        if self.camera.first_person.is_some() {
            return;
        }

        let set = (self.camera.pitch, self.camera.zoom);

        if ground && let Some((source, exaggeration)) = &self.terrain {
            let exaggeration = f64::from(*exaggeration);

            self.camera
                .keep_eye_above(clearance, |m| source.altitude(m).map(|h| h * exaggeration));
        }
        if buildings {
            self.hold_arm(clearance);
        }
        if matches!(self.control, Control::App) && (self.camera.pitch, self.camera.zoom) != set {
            self.held = Some(set);
        }
    }

    /// The pitch and zoom the application set given back before a frame (`held`), the collisions applied again
    pub(super) fn release_held(&mut self) {
        if let Some((pitch, zoom)) = self.held.take() {
            (self.camera.pitch, self.camera.zoom) = (pitch, zoom);
        }
    }

    /// The eye among the buildings (under the highest of what stands round it, `top_round_eye`) brought in along its
    /// arm to `clearance` metres before the first layer's surface on it, from the point it orbits (a wall between
    /// them: following a vehicle down a street, the camera stays in the street), its pitch and bearing kept. Measured by a probe a frame or two late (`arm_hit`): an answer is taken while the eye
    /// is still near where it was measured from
    fn hold_arm(&mut self, clearance: f64) {
        let view = self.camera.view();
        let center = glam::DVec3::new(0.0, 0.0, view.lift);
        let metres = (view.eye - center).length() / view.vertical;
        // From a little off the point orbited, on a facade or a roof itself when zoomed in on one
        let start = ARM_START.min(metres / 2.0);
        let from = center + (view.eye - center) * (start / metres);
        let end = |p: glam::DVec3| {
            let (m, altitude) = Camera::stand(&view, p);
            let at = camera::lon_lat(m);

            [at.x, at.y, altitude]
        };
        let ([a, b, c], [d, e, f]) = (end(from), end(view.eye));
        let margin = clearance.max(view.near / view.vertical);
        // Only an eye among the buildings, under what stands round it or just over its roofs: one high in the air
        // over them stays, whatever hides the point it orbits (a vault over it, a roof)
        let top = self.top_round_eye(glam::DVec2::new(d, e), margin + EYE_REACH);

        if top
            .and_then(|t| t.top)
            .is_none_or(|top| f >= top + margin.max(metres * AMONG))
        {
            return;
        }

        let Some(arm) = self.arm_hit([a, b, c, d, e, f]) else {
            return;
        };
        let Some(before) = arm.before else {
            return;
        };
        // The answer measured from an eye near this one only (a few frames of a move at most)
        let [.., lon, lat, altitude] = arm.ends;
        let measured = view.geodetic(glam::DVec3::new(lon, lat, altitude));

        if (measured - view.eye).length() / view.vertical > metres * ARM_DRIFT {
            return;
        }

        let hit = start + before * arm.metres;
        let held = (hit - margin).max(start);

        if held < metres {
            self.camera.zoom += (metres / held).log2();
            self.camera.clamp();
        }
    }

    /// The altitude where the view axis of `camera` (its eye kept) meets the relief, looked for from `start`. Settled on
    /// an altitude (`Camera::settle_elevation`), the center slides along the axis, to where the relief differs on a
    /// slope: the altitude is taken again there, until it holds. On a steep slope this goes back and forth between
    /// two altitudes (a frame each when it was done once a frame: the camera shaking, the tiles in view with it); the
    /// axis meets the relief between them, and that point is bisected
    fn relief_on_axis(&self, camera: &Camera, start: f64) -> f64 {
        let ground = |h: f64| {
            let mut settled = camera.clone();

            settled.settle_elevation(h);
            self.relief_at(settled.center)
        };
        let mut h = start;

        for _ in 0..AXIS_STEPS {
            let Some(next) = ground(h) else {
                return h;
            };

            if (next - h).abs() < AXIS_TOLERANCE {
                return next;
            }

            let Some(after) = ground(next) else {
                return next;
            };

            // The relief above the axis at one altitude, below it at the other: they bracket where it meets it
            let rise = next - h;

            if (after - next) * rise < 0.0 {
                let (mut from, mut to) = (h, next);

                for _ in 0..AXIS_BISECTIONS {
                    let middle = f64::midpoint(from, to);
                    let Some(g) = ground(middle) else {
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

    /// Altitude of the ground grabbed at a screen point: the one grabbed by the last move if it ended there, else
    /// what is drawn under the point, else the center's
    fn grabbed(&self, at: DVec2) -> f64 {
        match self.grab {
            Some((point, altitude)) if point == at => altitude,
            _ => self
                .surface_point(at.x, at.y)
                .map_or(self.camera.elevation, |(_, altitude, _)| altitude),
        }
    }

    /// The Mercator position on the ground (the relief) under a screen point (CSS pixels), None above the horizon
    pub fn ground_mercator(&mut self, x: f64, y: f64) -> Option<glam::DVec2> {
        let altitude = self
            .cpu_altitude(x, y)
            .or_else(|| self.surface_point(x, y).map(|(_, altitude, _)| altitude))
            .unwrap_or(self.camera.elevation);

        self.camera.ground_at(&self.camera.view(), x, y, altitude)
    }

    /// Altitude (metres, exaggeration included) of the relief under a screen point from the copy kept on the CPU,
    /// without the GPU: the ground point under the ray at an altitude, the altitude there, and again. None without
    /// relief tiles there
    fn cpu_altitude(&self, x: f64, y: f64) -> Option<f64> {
        let view = self.camera.view();

        (0..3).try_fold(self.camera.elevation, |altitude, _| {
            self.relief_at(self.camera.ground_at(&view, x, y, altitude)?)
        })
    }
}

/// The camera's key: its center, zoom, pitch and bearing, bit for bit (a frame whose camera has not moved)
fn key_of(c: &Camera) -> [u64; 5] {
    [c.center.x, c.center.y, c.zoom, c.pitch, c.bearing].map(f64::to_bits)
}

/// A camera as JavaScript reads it (`Camera`): center (degrees), zoom, pitch and bearing (degrees)
#[cfg(target_arch = "wasm32")]
fn camera_object(camera: &Camera) -> JsValue {
    let center = camera::lon_lat(camera.center);

    js::object(&[
        ("center", js::pair(center.x, center.y)),
        ("zoom", camera.zoom.into()),
        ("pitch", camera.pitch.into()),
        ("bearing", camera.bearing.into()),
    ])
}

/// The web adapter's exports returning JavaScript values
#[cfg(target_arch = "wasm32")]
#[wasm_bindgen]
impl Engine {
    /// The camera as set or moved: center (degrees), zoom, pitch and bearing (degrees)
    #[must_use]
    #[wasm_bindgen(unchecked_return_type = "Camera")]
    pub fn camera(&self) -> JsValue {
        camera_object(&self.camera_as_moved())
    }

    /// Position under a screen point (CSS pixels), undefined above the horizon
    #[wasm_bindgen(unchecked_return_type = "[lon: number, lat: number] | undefined")]
    pub fn ground(&mut self, x: f64, y: f64) -> JsValue {
        self.ground_mercator(x, y)
            .map(camera::lon_lat)
            .map_or(JsValue::UNDEFINED, |p| js::pair(p.x, p.y))
    }

    /// Screen point (CSS pixels) of a ground position, or `height` metres above it, undefined behind the camera
    #[must_use]
    #[wasm_bindgen(unchecked_return_type = "[x: number, y: number] | undefined")]
    pub fn project(&self, lon: f64, lat: f64, height: Option<f64>) -> JsValue {
        self.screen_point(lon, lat, height)
            .map_or(JsValue::UNDEFINED, |[x, y]| js::pair(x, y))
    }

    /// The camera framing a box (the camera unmoved): `bounds` west, south, east, north (degrees), from `bottom` to
    /// `top` (metres; the same for a box on the ground), `padding` top, right, bottom, left (CSS pixels), at `pitch`
    /// and `bearing` (degrees); undefined for a box that is not one
    #[must_use]
    #[wasm_bindgen(js_name = fitCamera, unchecked_return_type = "Camera | undefined")]
    pub fn fit_camera(
        &self,
        bounds: &[f64],
        bottom: f64,
        top: f64,
        padding: &[f64],
        pitch: f64,
        bearing: f64,
    ) -> JsValue {
        let (&[west, south, east, north], &[pt, pr, pb, pl]) = (bounds, padding) else {
            return JsValue::UNDEFINED;
        };
        let fit = camera::FitBox {
            west,
            south,
            east,
            north,
            bottom,
            top,
        };
        // Turning around the ground under the box's middle, as the camera will once set there
        let middle = (camera::mercator(west, north) + camera::mercator(east, south)) / 2.0;
        let ground = self.relief_at(middle).unwrap_or(0.0);

        self.camera
            .fitted(fit, [pt, pr, pb, pl], pitch, bearing, ground)
            .map_or(JsValue::UNDEFINED, |fitted| camera_object(&fitted))
    }
}
