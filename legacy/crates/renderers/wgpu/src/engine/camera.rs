//! The camera and its interactions: set, moved by the user (drag, zoom, turn), cast on the ground and back, its
//! flight's destination loaded in advance; and the camera following the relief under its center.

use super::picking::surface::probes;
use super::{Engine, ground};
#[cfg(target_arch = "wasm32")]
use crate::js;
use glam::DVec2;
#[cfg(target_arch = "wasm32")]
use isard_map::camera;
use isard_map::camera::Camera;
use isard_map::navigation::Movement;
use isard_map::navigation::flight::Pose;
#[cfg(target_arch = "wasm32")]
use isard_map::navigation::flight::{Easing, FlyOptions};
use wasm_bindgen::prelude::*;

#[wasm_bindgen]
impl Engine {
    /// Whether the camera moved since the last call: asked once a frame is drawn, for the page's `move` events (the
    /// camera drawn, a flight's step included); true the first time
    #[wasm_bindgen(js_name = cameraMoved)]
    pub fn camera_moved(&mut self) -> bool {
        self.map.nav.camera_moved()
    }

    /// Stops the camera's flight where it is (`easeTo`, `flyTo`)
    #[wasm_bindgen(js_name = stopFlight)]
    pub fn stop_flight(&mut self) {
        self.map.nav.stop_flight();
    }

    /// Whether the camera flies (`easeTo`, `flyTo`): it moves in the next frames
    #[must_use]
    pub fn flying(&self) -> bool {
        self.map.nav.flight.is_some()
    }

    /// Lowest and highest zoom levels the camera accepts
    #[wasm_bindgen(js_name = setZoomRange)]
    pub fn set_zoom_range(&mut self, min: f64, max: f64) {
        self.map.nav.camera.set_zoom_range(min, max);
    }

    /// Keeps the eye `clearance` metres above the relief (`ground`, on by default) and above what stands round it
    /// (`buildings`: 3D Tiles, extrusions, models, off by default), 2 m by default: tilted towards a hill or a tower,
    /// or zoomed in close, the camera tilts up rather than go into it
    #[wasm_bindgen(js_name = setCollisions)]
    pub fn set_collisions(&mut self, ground: bool, buildings: bool, clearance: f64) {
        self.map.nav.set_collisions(ground, buildings, clearance);
    }

    /// Highest pitch the camera accepts, degrees (up to 85)
    #[wasm_bindgen(js_name = setMaxPitch)]
    pub fn set_max_pitch(&mut self, max: f64) {
        self.map.nav.camera.set_max_pitch(max);
    }

    /// Drags the ground from one screen point to another (CSS pixels); in relief, the ground point grabbed stays
    /// under the cursor
    pub fn pan(&mut self, x0: f64, y0: f64, x1: f64, y1: f64) {
        let (ground, probes) = (ground!(self), probes!(self, Some(&mut self.probe)));

        self.map
            .nav
            .pan((&ground, &probes), DVec2::new(x0, y0), DVec2::new(x1, y1));
    }

    /// Zooms by `delta` levels around a screen point (CSS pixels), which keeps the same ground point under it
    #[wasm_bindgen(js_name = zoomAt)]
    pub fn zoom_at(&mut self, delta: f64, x: f64, y: f64) {
        let (ground, probes) = (ground!(self), probes!(self, Some(&mut self.probe)));

        self.map.nav.zoom_at((&ground, &probes), delta, DVec2::new(x, y));
    }

    /// Turns and tilts, in degrees: around the pivot if one is set (`setPivot`), else around the screen center
    pub fn rotate(&mut self, bearing: f64, pitch: f64) {
        self.map.nav.rotate(bearing, pitch);
    }

    /// Sets the point the next turns and tilts go around (`rotate`): what is drawn under a screen point (CSS
    /// pixels). Returns whether something was drawn there; over nothing, the turns go around the center
    #[wasm_bindgen(js_name = setPivot)]
    pub fn set_pivot(&mut self, x: f64, y: f64) -> bool {
        let (ground, probes) = (ground!(self), probes!(self, Some(&mut self.probe)));

        self.map.nav.set_pivot((&ground, &probes), x, y)
    }

    /// The turns go around the screen center again
    #[wasm_bindgen(js_name = clearPivot)]
    pub fn clear_pivot(&mut self) {
        self.map.nav.pivot = None;
    }
}

impl Engine {
    /// The camera as set or moved (`camera`): its pitch and zoom those the application set where the collisions drew
    /// the frame with others
    #[must_use]
    pub fn camera_as_moved(&self) -> Camera {
        let mut camera = self.map.nav.camera.clone();

        if let Some((pitch, zoom)) = self.map.nav.held {
            (camera.pitch, camera.zoom) = (pitch, zoom);
        }

        camera
    }

    /// Screen point (CSS pixels) of a ground position, or `height` metres above it, None behind the camera
    #[must_use]
    pub fn screen_point(&self, lon: f64, lat: f64, height: Option<f64>) -> Option<[f64; 2]> {
        let view = self.map.nav.camera.view();
        let m = isard_geodesy::crs::mercator(lon, lat);
        // On the relief: its altitude there (from the coarse copy kept on the CPU)
        let altitude = self.relief_at(m).unwrap_or(0.0) + height.filter(|h| h.is_finite()).unwrap_or(0.0);
        // On the plane or the sphere, on the copy of the world nearest to the center; past the horizon of the
        // globe, hidden by the body
        let shift = -(m.x - self.map.nav.camera.center.x).round();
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
            f64::midpoint(x, 1.0) * self.map.nav.camera.width,
            f64::midpoint(-y, 1.0) * self.map.nav.camera.height,
        ])
    }

    /// The longitudes and latitudes the view covers (`Camera::view_bounds`)
    pub fn view_bounds(&self) -> [f64; 4] {
        self.map.nav.camera.view_bounds()
    }

    /// The time of this frame (ms) and whether the camera changed less than `MOVING_MS` ago, for the foveated loading
    pub(super) fn camera_motion(&mut self) -> (f64, bool) {
        let now = crate::host::now();

        (now, self.map.nav.moving(now))
    }

    /// The camera before a frame (`Navigation::follow`): the application's pitch and zoom given back, the relief's
    /// tops made again as the relief changes, the center down to the ground, the eye kept clear
    pub(super) fn follow_camera(&mut self) {
        let terrain = &self.map.terrain;
        let tops = || {
            terrain
                .as_ref()
                .map(|(source, exaggeration)| source.tops(*exaggeration))
                .unwrap_or_default()
        };
        let relief = terrain
            .as_ref()
            .map(|(source, _)| (source.generation(), &tops as &dyn Fn() -> _));
        let (ground, mut probes) = (ground!(self), probes!(self, Some(&mut self.probe)));

        self.map.nav.follow(&ground, &mut probes, relief);
    }

    /// The Mercator position on the ground (the relief) under a screen point (CSS pixels), None above the horizon
    pub fn ground_mercator(&self, x: f64, y: f64) -> Option<glam::DVec2> {
        self.map
            .nav
            .ground_mercator((&self.ground_view(), &probes!(self, None)), x, y)
    }
}

/// The pose a JavaScript `Partial<Camera>` gives: what it leaves out (or gives as no number) taken from `current`
#[cfg(target_arch = "wasm32")]
fn pose_of(camera: &JsValue, current: Pose) -> Pose {
    let center = js::get(camera, "center");
    let coordinate = |i: u32, current: f64| {
        js_sys::Reflect::get_u32(&center, i)
            .ok()
            .and_then(|v| v.as_f64())
            .unwrap_or(current)
    };
    let (lon, lat) = if center.is_object() {
        (coordinate(0, current.lon), coordinate(1, current.lat))
    } else {
        (current.lon, current.lat)
    };
    let number = |key: &str, current: f64| js::number(camera, key).unwrap_or(current);

    Pose {
        lon,
        lat,
        zoom: number("zoom", current.zoom),
        pitch: number("pitch", current.pitch),
        bearing: number("bearing", current.bearing),
    }
}

/// The times an application's easing is sampled at, from 0 to 1, for the flights (followed straight between them)
#[cfg(target_arch = "wasm32")]
const EASING_SAMPLES: u32 = 129;

/// An application's easing (`AnimationOptions.easing`, a function of the time from 0 to 1) as the flights follow it,
/// sampled at even times; `default` where it gives none. A sample that is no number counts as done (1)
#[cfg(target_arch = "wasm32")]
fn easing_of(options: &JsValue, default: Easing) -> Easing {
    let Ok(easing) = js::get(options, "easing").dyn_into::<js_sys::Function>() else {
        return default;
    };
    let last = f64::from(EASING_SAMPLES - 1);
    let samples = (0..EASING_SAMPLES).map(|i| {
        easing
            .call1(&JsValue::NULL, &(f64::from(i) / last).into())
            .ok()
            .and_then(|v| v.as_f64())
            .unwrap_or(1.0)
    });

    Easing::Sampled(samples.collect())
}

/// What the page's camera methods take (their documentation is `GeoMap`'s, declared in `isard_map::navigation::api`)
#[wasm_bindgen(typescript_custom_section)]
const TYPES: &str = r"
/** Animation of a camera move */
export interface AnimationOptions {
  /** Milliseconds */
  duration?: number;
  /** Progress over time, both 0 to 1 */
  easing?: (t: number) => number;
}

export interface FlyToOptions extends AnimationOptions {
  /** How far the flight zooms out on its way, as MapLibre's `curve` (default 1.42) */
  curve?: number;
  /** Average speed in screens per second when `duration` is not given (default 1.2) */
  speed?: number;
}

/** A box to frame (`GeoMap.fitBounds`): on the ground, or in space from a bottom to a top altitude */
export interface FitBox {
  bounds: [west: number, south: number, east: number, north: number];
  /** Metres above the ellipsoid (default 0) */
  bottom?: number;
  /** Metres above the ellipsoid (default `bottom`): a building's roof, a pipe's top */
  top?: number;
}

/** An eye standing at street level (`GeoMap.setFirstPerson`) */
export interface FirstPersonView {
  /** Where it stands */
  lonLat: [lon: number, lat: number];
  /** Metres above the ground (default 1.7) */
  height?: number;
  /** Degrees clockwise from north it looks to */
  bearing: number;
  /** Degrees from straight down: 90 level (the default), 180 straight up; 1 to 179 */
  pitch?: number;
  /** Vertical field of view, degrees (default 75; 10 to 140) */
  fov?: number;
}

export interface FitBoundsOptions extends FlyToOptions {
  /** Room left around the box, CSS pixels: one for all sides, or each (default 40) */
  padding?: number | { top?: number; right?: number; bottom?: number; left?: number };
  /** The camera's pitch and bearing there, degrees (default the current ones) */
  pitch?: number;
  bearing?: number;
  /** The closest zoom, for a small box (default the map's) */
  maxZoom?: number;
  /** A flight zooming out on its way (`flyTo`, a far box), else an ease (`easeTo`); `duration: 0` jumps */
  fly?: boolean;
}
";

/// The web adapter's exports returning JavaScript values
#[cfg(target_arch = "wasm32")]
#[wasm_bindgen]
impl Engine {
    /// The camera as set or moved: center (degrees), zoom, pitch and bearing (degrees)
    #[must_use]
    #[wasm_bindgen(unchecked_return_type = "Camera")]
    pub fn camera(&self) -> JsValue {
        js::camera(self.map.nav.pose())
    }

    /// Sets the camera (`GeoMap.setCamera`): what it leaves out kept; stops a flight, leaves a street-level view, and
    /// the camera keeps this center as the relief comes in
    #[wasm_bindgen(js_name = setCamera)]
    pub fn set_camera(&mut self, #[wasm_bindgen(unchecked_param_type = "Partial<Camera>")] camera: &JsValue) {
        let pose = pose_of(camera, self.map.nav.pose());

        self.move_to(pose, Movement::Jump);
    }

    /// Eases the camera to `camera` (`GeoMap.easeTo`): over `options` ms or its `duration` (default 600), ease-out
    /// unless its `easing`, the bearing turning the shortest way round
    #[wasm_bindgen(js_name = easeTo)]
    pub fn ease_to(
        &mut self,
        #[wasm_bindgen(unchecked_param_type = "Partial<Camera>")] camera: &JsValue,
        #[wasm_bindgen(unchecked_param_type = "number | AnimationOptions | undefined")] options: &JsValue,
    ) {
        let pose = pose_of(camera, self.map.nav.pose());
        let duration = options.as_f64().or_else(|| js::number(options, "duration"));

        self.move_to(
            pose,
            Movement::Ease {
                duration: duration.unwrap_or(600.0),
                easing: easing_of(options, Easing::EaseOut),
            },
        );
    }

    /// Flies the camera to `camera` (`GeoMap.flyTo`), zooming out on its way and back in (`MapLibre`'s `flyTo`)
    #[wasm_bindgen(js_name = flyTo)]
    pub fn fly_to(
        &mut self,
        #[wasm_bindgen(unchecked_param_type = "Partial<Camera>")] camera: &JsValue,
        #[wasm_bindgen(unchecked_param_type = "FlyToOptions | undefined")] options: &JsValue,
    ) {
        let pose = pose_of(camera, self.map.nav.pose());

        self.fly(pose, options);
    }

    /// Moves the camera to frame a box (`GeoMap.fitBounds`): a jump with `duration: 0`, a flight with `fly`, else an
    /// ease
    ///
    /// # Errors
    ///
    /// Throws (to JavaScript) for a box that is not one (west past east, south past north)
    #[wasm_bindgen(js_name = fitBounds)]
    pub fn fit_bounds(
        &mut self,
        #[wasm_bindgen(unchecked_param_type = "FitBox | FitBox['bounds']")] fit: &JsValue,
        #[wasm_bindgen(unchecked_param_type = "FitBoundsOptions | undefined")] options: &JsValue,
    ) -> Result<(), JsValue> {
        let bounds = if js_sys::Array::is_array(fit) {
            fit.clone()
        } else {
            js::get(fit, "bounds")
        };
        let corner = |i: u32| js_sys::Reflect::get_u32(&bounds, i).ok().and_then(|v| v.as_f64());
        let bottom = js::number(fit, "bottom").unwrap_or(0.0);
        let current = self.map.nav.pose();
        let padding = match js::get(options, "padding") {
            room if room.is_undefined() => [40.0; 4],
            room => match room.as_f64() {
                Some(all) => [all; 4],
                None => ["top", "right", "bottom", "left"].map(|side| js::number(&room, side).unwrap_or(0.0)),
            },
        };
        let to = match [0, 1, 2, 3].map(corner) {
            [Some(west), Some(south), Some(east), Some(north)] => self.map.nav.framing(
                &self.ground_view(),
                camera::FitBox {
                    west,
                    south,
                    east,
                    north,
                    bottom,
                    top: js::number(fit, "top").unwrap_or(bottom),
                },
                padding,
                (
                    js::number(options, "pitch").unwrap_or(current.pitch),
                    js::number(options, "bearing").unwrap_or(current.bearing),
                ),
                js::number(options, "maxZoom").unwrap_or(f64::INFINITY),
            ),
            _ => None,
        };
        let Some(to) = to else {
            return Err(js::thrown(
                "isard: fitBounds needs a box, west not past east nor south past north",
            ));
        };
        let duration = js::number(options, "duration");

        if duration == Some(0.0) {
            self.move_to(to, Movement::Jump);
        } else if js::get(options, "fly").is_truthy() {
            self.fly(to, options);
        } else {
            self.move_to(
                to,
                Movement::Ease {
                    duration: duration.unwrap_or(600.0),
                    easing: easing_of(options, Easing::EaseOut),
                },
            );
        }

        Ok(())
    }

    /// The street-level eye (`GeoMap.getFirstPerson`), undefined if the camera is none
    #[must_use]
    #[wasm_bindgen(js_name = getFirstPerson, unchecked_return_type = "Required<FirstPersonView> | undefined")]
    pub fn get_first_person(&self) -> JsValue {
        self.map.nav.first_person().map_or(JsValue::UNDEFINED, |(at, eye)| {
            js::object(&[
                ("lonLat", js::pair(at.lon, at.lat)),
                ("height", eye.height.into()),
                ("bearing", at.bearing.into()),
                ("pitch", at.pitch.into()),
                ("fov", eye.fov.into()),
            ])
        })
    }

    /// Puts the camera at street level (`GeoMap.setFirstPerson`), or leaves it with undefined
    #[wasm_bindgen(js_name = setFirstPerson)]
    pub fn set_first_person(
        &mut self,
        #[wasm_bindgen(unchecked_param_type = "FirstPersonView | undefined")] view: &JsValue,
    ) {
        if view.is_object() {
            let lon_lat = js::get(view, "lonLat");
            let coordinate = |i: u32| {
                js_sys::Reflect::get_u32(&lon_lat, i)
                    .ok()
                    .and_then(|v| v.as_f64())
                    .unwrap_or(f64::NAN)
            };
            let number = |key: &str| js::number(view, key).unwrap_or(f64::NAN);
            let at = Pose {
                lon: coordinate(0),
                lat: coordinate(1),
                zoom: 20.0,
                pitch: number("pitch"),
                bearing: number("bearing"),
            };
            let eye = camera::FirstPerson {
                height: number("height"),
                fov: number("fov"),
            };
            let elevation = self
                .relief_at(isard_geodesy::crs::mercator(at.lon, at.lat))
                .unwrap_or(0.0);

            self.map.nav.set_first_person(at, eye, elevation);
        } else {
            self.map.nav.leave_first_person();
        }
        (self.redraw)();
    }

    /// Longitudes and latitudes the view covers on the ground, `[west, south, east, north]` (degrees): the screen's
    /// border cast on the ground, or on the far plane where it passes the horizon
    #[must_use]
    #[wasm_bindgen(unchecked_return_type = "[west: number, south: number, east: number, north: number]")]
    pub fn bounds(&self) -> JsValue {
        let [west, south, east, north] = self.view_bounds();

        [west.max(-180.0), south, east.min(180.0), north]
            .into_iter()
            .map(JsValue::from)
            .collect::<js_sys::Array>()
            .into()
    }

    /// Position under a screen point (CSS pixels), undefined above the horizon
    #[wasm_bindgen(unchecked_return_type = "[lon: number, lat: number] | undefined")]
    pub fn ground(&mut self, x: f64, y: f64) -> JsValue {
        self.ground_mercator(x, y)
            .map(isard_geodesy::crs::lon_lat)
            .map_or(JsValue::UNDEFINED, |p| js::pair(p.x, p.y))
    }

    /// Screen point (CSS pixels) of a ground position, or `height` metres above it, undefined behind the camera
    #[must_use]
    #[wasm_bindgen(unchecked_return_type = "[x: number, y: number] | undefined")]
    pub fn project(&self, lon: f64, lat: f64, height: Option<f64>) -> JsValue {
        self.screen_point(lon, lat, height)
            .map_or(JsValue::UNDEFINED, |[x, y]| js::pair(x, y))
    }
}

impl Engine {
    /// Moves the camera to `pose` as `movement` says, from now: at once, or a flight advanced at each frame
    pub fn move_to(&mut self, pose: Pose, movement: Movement) {
        self.map.nav.move_to(pose, movement, crate::host::now());
        (self.redraw)();
    }

    /// Flies the camera to `pose` as `flyTo`'s `options` say (`FlyToOptions`): `curve` 1.42, `speed` 1.2 screens a
    /// second unless `duration` (ms), `MapLibre`'s easing unless `easing`; over the larger side of the canvas
    #[cfg(target_arch = "wasm32")]
    fn fly(&mut self, pose: Pose, options: &JsValue) {
        let viewport = self.map.nav.camera.width.max(self.map.nav.camera.height);
        let options = FlyOptions {
            curve: js::number(options, "curve").unwrap_or(1.42),
            speed: js::number(options, "speed").unwrap_or(1.2),
            duration: js::number(options, "duration"),
            easing: easing_of(options, Easing::Bezier),
        };

        self.move_to(pose, Movement::Fly { viewport, options });
    }
}
