//! The camera and its interactions: set, moved by the user (drag, zoom, turn), cast on the ground and back, its
//! flight's destination loaded in advance; and the camera following the relief under its center.

use super::picking::surface::probes;
use super::{Engine, ground};
#[cfg(target_arch = "wasm32")]
use crate::js;
use glam::DVec2;
use isard_map::camera::Camera;
use isard_map::camera::Pose;
use isard_map::navigation::Movement;
use isard_map::navigation::controls::{Finger, Key, Scroll};
#[cfg(target_arch = "wasm32")]
use isard_map::navigation::flight::Easing;
#[cfg(target_arch = "wasm32")]
use isard_map::navigation::requests::{AnimationRequest, CameraRequest, FitRequest, PaddingRequest};
use wasm_bindgen::prelude::*;

#[wasm_bindgen]
impl Engine {
    /// Whether the camera moved since the last call: asked once a frame is drawn, for the page's `move` events (the
    /// camera drawn, a flight's step included); true the first time
    #[wasm_bindgen(js_name = cameraMoved)]
    pub fn camera_moved(&mut self) -> bool {
        self.map_view.layered.map.nav.camera_moved()
    }

    /// Stops the camera's flight where it is (`easeTo`, `flyTo`)
    #[wasm_bindgen(js_name = stopFlight)]
    pub fn stop_flight(&mut self) {
        self.map_view.layered.map.nav.stop_flight();
    }

    /// Whether the camera flies (`easeTo`, `flyTo`): it moves in the next frames
    #[must_use]
    pub fn flying(&self) -> bool {
        self.map_view.layered.map.nav.flying()
    }

    /// Lowest and highest zoom levels the camera accepts
    #[wasm_bindgen(js_name = setZoomRange)]
    pub fn set_zoom_range(&mut self, min: f64, max: f64) {
        self.map_view.layered.map.nav.camera.set_zoom_range(min, max);
    }

    /// Keeps the eye `clearance` metres above the relief (`ground`, on by default) and above what stands round it
    /// (`buildings`: 3D Tiles, extrusions, models, off by default), 2 m by default: tilted towards a hill or a tower,
    /// or zoomed in close, the camera tilts up rather than go into it
    #[wasm_bindgen(js_name = setCollisions)]
    pub fn set_collisions(&mut self, ground: bool, buildings: bool, clearance: f64) {
        self.map_view
            .layered
            .map
            .nav
            .set_collisions(ground, buildings, clearance);
    }

    /// Highest pitch the camera accepts, degrees (up to 85)
    #[wasm_bindgen(js_name = setMaxPitch)]
    pub fn set_max_pitch(&mut self, max: f64) {
        self.map_view.layered.map.nav.camera.set_max_pitch(max);
    }

    /// Drags the ground from one screen point to another (CSS pixels); in relief, the ground point grabbed stays
    /// under the cursor
    pub fn pan(&mut self, x0: f64, y0: f64, x1: f64, y1: f64) {
        let (ground, probes) = (ground!(self), probes!(self, Some(&mut self.map_view.probe)));

        self.map_view
            .layered
            .map
            .nav
            .pan((&ground, &probes), DVec2::new(x0, y0), DVec2::new(x1, y1));
    }

    /// Zooms by `delta` levels around a screen point (CSS pixels), which keeps the same ground point under it
    #[wasm_bindgen(js_name = zoomAt)]
    pub fn zoom_at(&mut self, delta: f64, x: f64, y: f64) {
        let (ground, probes) = (ground!(self), probes!(self, Some(&mut self.map_view.probe)));

        self.map_view
            .layered
            .map
            .nav
            .zoom_at((&ground, &probes), delta, DVec2::new(x, y));
    }

    /// Turns and tilts, in degrees: around the pivot if one is set (`setPivot`), else around the screen center
    pub fn rotate(&mut self, bearing: f64, pitch: f64) {
        self.map_view.layered.map.nav.rotate(bearing, pitch);
    }

    /// Sets the point the next turns and tilts go around (`rotate`): what is drawn under a screen point (CSS
    /// pixels). Returns whether something was drawn there; over nothing, the turns go around the center
    #[wasm_bindgen(js_name = setPivot)]
    pub fn set_pivot(&mut self, x: f64, y: f64) -> bool {
        let (ground, probes) = (ground!(self), probes!(self, Some(&mut self.map_view.probe)));

        self.map_view.layered.map.nav.set_pivot((&ground, &probes), x, y)
    }

    /// The turns go around the screen center again
    #[wasm_bindgen(js_name = clearPivot)]
    pub fn clear_pivot(&mut self) {
        self.map_view.layered.map.nav.clear_pivot();
    }
}

/// The user's controls, read by the page's and the native app's events and moving the camera through the navigation
/// (`isard_map::navigation::controls`): the same rates, easings and inertia on both
#[wasm_bindgen]
impl Engine {
    /// The map grabbed (a press): what moved by itself stops (the inertia, the wheel's zoom)
    pub fn grab(&mut self) {
        self.map_view.layered.map.nav.grab();
    }

    /// The drag panned from a screen point to another (CSS pixels): the camera moved, the move kept for the speed on
    /// release
    pub fn drag(&mut self, x0: f64, y0: f64, x1: f64, y1: f64) {
        let (ground, probes) = (ground!(self), probes!(self, Some(&mut self.map_view.probe)));

        self.map_view.layered.map.nav.drag(
            (&ground, &probes),
            isard_system::platform::now(),
            DVec2::new(x0, y0),
            DVec2::new(x1, y1),
        );
    }

    /// The drag released at a screen point: the pan kept going at its last speed (inertia), slowing down at each
    /// frame; whether it goes on
    pub fn release(&mut self, x: f64, y: f64) -> bool {
        let going = self
            .map_view
            .layered
            .map
            .nav
            .release(isard_system::platform::now(), DVec2::new(x, y));

        if going {
            (self.redraw)();
        }
        going
    }

    /// A browser's wheel event around a screen point: its `deltaY` in its `deltaMode` (`Scroll::of_dom`), at `speed`
    /// (`Gestures.zoomSpeed`): a trackpad's small steps followed at once, a mouse's notches eased over the next
    /// frames; at street level a narrower or wider field of view
    pub fn wheel(&mut self, delta_y: f64, delta_mode: u32, x: f64, y: f64, speed: f64) {
        self.scroll(Scroll::of_dom(delta_y, delta_mode), x, y, speed);
    }

    /// A drag with the right button (or Ctrl, Shift) of `dx`, `dy` CSS pixels at `speed` (`Gestures.rotateSpeed`): the
    /// camera turns and tilts around the pivot; at street level the eye turns
    pub fn turn(&mut self, dx: f64, dy: f64, speed: f64) {
        let (ground, probes) = (ground!(self), probes!(self, Some(&mut self.map_view.probe)));

        self.map_view
            .layered
            .map
            .nav
            .turn((&ground, &probes), DVec2::new(dx, dy), speed);
    }

    /// A finger of two moving from (`x0`, `y0`) to (`x1`, `y1`) while the other stays at (`ox`, `oy`), each one's move
    /// since the gesture began (`mx`, `my`; `omx`, `omy`), at `speed` (`Gestures.rotateSpeed`): a tilt or a pinch once
    /// told (`Navigation::two_fingers`)
    #[wasm_bindgen(js_name = twoFingers)]
    #[expect(
        clippy::too_many_arguments,
        reason = "a wasm-bindgen export: its arguments are the JavaScript API"
    )]
    pub fn two_fingers(
        &mut self,
        x0: f64,
        y0: f64,
        x1: f64,
        y1: f64,
        ox: f64,
        oy: f64,
        mx: f64,
        my: f64,
        omx: f64,
        omy: f64,
        speed: f64,
    ) {
        let (ground, probes) = (ground!(self), probes!(self, Some(&mut self.map_view.probe)));
        let finger = Finger {
            at: DVec2::new(x0, y0),
            moved: DVec2::new(mx, my),
        };
        let other = Finger {
            at: DVec2::new(ox, oy),
            moved: DVec2::new(omx, omy),
        };

        self.map_view
            .layered
            .map
            .nav
            .two_fingers((&ground, &probes), finger, DVec2::new(x1, y1), other, speed);
    }

    /// Zooms by `levels` around a screen point, eased over the next frames (a wheel's notch, a double click): a zoom
    /// asked before the end of the last one adds to it
    #[wasm_bindgen(js_name = zoomBy)]
    pub fn zoom_by(&mut self, levels: f64, x: f64, y: f64) {
        self.map_view.layered.map.nav.zoom_by(levels, DVec2::new(x, y));
        (self.redraw)();
    }

    /// A key pressed (`KeyboardEvent.key`): the camera eased where it asks (`KEY_MS`, at once with `reduced` motion),
    /// the street-level eye turned by the arrows; whether the key is one of the map's
    pub fn key(&mut self, name: &str, shift: bool, reduced: bool) -> bool {
        let Some(key) = Key::named(name) else {
            return false;
        };
        let (ground, probes) = (ground!(self), probes!(self, Some(&mut self.map_view.probe)));

        self.map_view
            .layered
            .map
            .nav
            .key((&ground, &probes), key, (shift, reduced), isard_system::platform::now());
        (self.redraw)();
        true
    }

    /// A street-level flight's key (`KeyboardEvent.code`: W, A, S, D, E, Q) pressed or released, `speed` times as fast
    /// (`Gestures.flySpeed`), faster with `shift` (`SHIFT_FLY`); whether it is one and the camera at street level
    #[wasm_bindgen(js_name = flyKey)]
    pub fn fly_key(&mut self, code: &str, down: bool, shift: bool, speed: f64) -> bool {
        if !self.map_view.layered.map.nav.fly_key(code, down, shift, speed) {
            return false;
        }
        (self.redraw)();
        true
    }

    /// The flight's keys all released (the map lost the focus)
    #[wasm_bindgen(js_name = stopFlying)]
    pub fn stop_flying(&mut self) {
        self.map_view.layered.map.nav.stop_flying();
    }
}

impl Engine {
    /// A wheel's scroll around a screen point at `speed`, as the host's event gives it (`Navigation::wheel`)
    pub fn scroll(&mut self, scroll: Scroll, x: f64, y: f64, speed: f64) {
        let (ground, probes) = (ground!(self), probes!(self, Some(&mut self.map_view.probe)));

        self.map_view
            .layered
            .map
            .nav
            .wheel((&ground, &probes), scroll, DVec2::new(x, y), speed);
        (self.redraw)();
    }

    /// The camera as set or moved (`camera`): its pitch and zoom those the application set where the collisions drew
    /// the frame with others
    #[must_use]
    pub fn camera_as_moved(&self) -> Camera {
        let mut camera = self.map_view.layered.map.nav.camera.clone();

        if let Some((pitch, zoom)) = self.map_view.layered.map.nav.held() {
            (camera.pitch, camera.zoom) = (pitch, zoom);
        }

        camera
    }

    /// Screen point (CSS pixels) of a ground position, or `height` metres above it, None behind the camera
    #[must_use]
    pub fn screen_point(&self, lon: f64, lat: f64, height: Option<f64>) -> Option<[f64; 2]> {
        let view = self.map_view.layered.map.nav.camera.view();
        let m = isard_geodesy::crs::mercator(lon, lat);
        // On the relief: its altitude there (from the coarse copy kept on the CPU)
        let altitude = self.relief_at(m).unwrap_or(0.0) + height.filter(|h| h.is_finite()).unwrap_or(0.0);
        // On the plane or the sphere, on the copy of the world nearest to the center; past the horizon of the
        // globe, hidden by the body
        let shift = -(m.x - self.map_view.layered.map.nav.camera.center.x).round();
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
            f64::midpoint(x, 1.0) * self.map_view.layered.map.nav.camera.width,
            f64::midpoint(-y, 1.0) * self.map_view.layered.map.nav.camera.height,
        ])
    }

    /// The longitudes and latitudes the view covers (`Camera::view_bounds`)
    pub fn view_bounds(&self) -> [f64; 4] {
        self.map_view.layered.map.nav.camera.view_bounds()
    }

    /// The time of this frame (ms) and whether the camera changed less than `MOVING_MS` ago, for the foveated loading
    pub(super) fn camera_motion(&mut self) -> (f64, bool) {
        let now = isard_system::platform::now();

        (now, self.map_view.layered.map.nav.moving(now))
    }

    /// The camera before a frame (`Navigation::follow`): the application's pitch and zoom given back, the relief's
    /// tops made again as the relief changes, the center down to the ground, the eye kept clear
    pub(super) fn follow_camera(&mut self) {
        let mut probes = probes!(self, Some(&mut self.map_view.probe));

        isard_map::map::follow_camera(
            &mut self.map_view.layered.map.nav,
            &self.map_view.layered.map.terrain,
            &mut probes,
        );
    }

    /// The Mercator position on the ground (the relief) under a screen point (CSS pixels), None above the horizon
    pub fn ground_mercator(&self, x: f64, y: f64) -> Option<glam::DVec2> {
        self.map_view
            .layered
            .map
            .nav
            .ground_mercator((&self.ground_view(), &probes!(self, None)), x, y)
    }
}

/// The camera a JavaScript `Partial<Camera>` asks for: what it leaves out (or gives as no number) left out
#[cfg(target_arch = "wasm32")]
fn camera_request(camera: &JsValue) -> CameraRequest {
    let center = js::get(camera, "center");
    let coordinate = |i: u32| js_sys::Reflect::get_u32(&center, i).ok().and_then(|v| v.as_f64());
    let (lon, lat) = if center.is_object() {
        (coordinate(0), coordinate(1))
    } else {
        (None, None)
    };

    CameraRequest {
        lon,
        lat,
        zoom: js::number(camera, "zoom"),
        pitch: js::number(camera, "pitch"),
        bearing: js::number(camera, "bearing"),
    }
}

/// How the JavaScript options animate a move (`AnimationOptions`, `FlyToOptions`, or a number of milliseconds)
#[cfg(target_arch = "wasm32")]
fn animation_request(options: &JsValue) -> AnimationRequest {
    AnimationRequest {
        duration: options.as_f64().or_else(|| js::number(options, "duration")),
        easing: easing_of(options),
        curve: js::number(options, "curve"),
        speed: js::number(options, "speed"),
    }
}

/// The times an application's easing is sampled at, from 0 to 1, for the flights (followed straight between them)
#[cfg(target_arch = "wasm32")]
const EASING_SAMPLES: u32 = 129;

/// An application's easing (`AnimationOptions.easing`, a function of the time from 0 to 1) as the flights follow it,
/// sampled at even times; None where it gives none. A sample that is no number counts as done (1)
#[cfg(target_arch = "wasm32")]
fn easing_of(options: &JsValue) -> Option<Easing> {
    let easing = js::get(options, "easing").dyn_into::<js_sys::Function>().ok()?;
    let last = f64::from(EASING_SAMPLES - 1);
    let samples = (0..EASING_SAMPLES).map(|i| {
        easing
            .call1(&JsValue::NULL, &(f64::from(i) / last).into())
            .ok()
            .and_then(|v| v.as_f64())
            .unwrap_or(1.0)
    });

    Some(Easing::Sampled(samples.collect()))
}

/// The web adapter's exports returning JavaScript values
#[cfg(target_arch = "wasm32")]
#[wasm_bindgen]
impl Engine {
    /// The camera as set or moved: center (degrees), zoom, pitch and bearing (degrees)
    #[must_use]
    #[wasm_bindgen(unchecked_return_type = "Camera")]
    pub fn camera(&self) -> JsValue {
        js::camera(self.map_view.layered.map.nav.pose())
    }

    /// Sets the camera (`GeoMap.setCamera`): what it leaves out kept; stops a flight, leaves a street-level view, and
    /// the camera keeps this center as the relief comes in
    #[wasm_bindgen(js_name = setCamera)]
    pub fn set_camera(&mut self, #[wasm_bindgen(unchecked_param_type = "Partial<Camera>")] camera: &JsValue) {
        let pose = camera_request(camera).over(self.map_view.layered.map.nav.pose());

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
        let pose = camera_request(camera).over(self.map_view.layered.map.nav.pose());

        self.move_to(pose, animation_request(options).ease());
    }

    /// Flies the camera to `camera` (`GeoMap.flyTo`), zooming out on its way and back in (`MapLibre`'s `flyTo`)
    #[wasm_bindgen(js_name = flyTo)]
    pub fn fly_to(
        &mut self,
        #[wasm_bindgen(unchecked_param_type = "Partial<Camera>")] camera: &JsValue,
        #[wasm_bindgen(unchecked_param_type = "FlyToOptions | undefined")] options: &JsValue,
    ) {
        let pose = camera_request(camera).over(self.map_view.layered.map.nav.pose());
        let movement = self
            .map_view
            .layered
            .map
            .nav
            .flight_movement(animation_request(options));

        self.move_to(pose, movement);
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
        let padding = match js::get(options, "padding") {
            room if room.is_undefined() => None,
            room => Some(match room.as_f64() {
                Some(all) => PaddingRequest::All(all),
                None => PaddingRequest::Sides(["top", "right", "bottom", "left"].map(|side| js::number(&room, side))),
            }),
        };
        let request = FitRequest {
            bounds: match [0, 1, 2, 3].map(corner) {
                [Some(west), Some(south), Some(east), Some(north)] => Some([west, south, east, north]),
                _ => None,
            },
            bottom: js::number(fit, "bottom"),
            top: js::number(fit, "top"),
            padding,
            pitch: js::number(options, "pitch"),
            bearing: js::number(options, "bearing"),
            max_zoom: js::number(options, "maxZoom"),
            fly: js::get(options, "fly").is_truthy(),
            animation: animation_request(options),
        };
        let Some((pose, movement)) = self.map_view.layered.map.nav.fit(&self.ground_view(), request) else {
            return Err(js::thrown(
                "isard: fitBounds needs a box, west not past east nor south past north",
            ));
        };

        self.move_to(pose, movement);
        Ok(())
    }

    /// The street-level eye (`GeoMap.getFirstPerson`), undefined if the camera is none
    #[must_use]
    #[wasm_bindgen(js_name = getFirstPerson, unchecked_return_type = "Required<FirstPersonView> | undefined")]
    pub fn get_first_person(&self) -> JsValue {
        self.map_view
            .layered
            .map
            .nav
            .first_person()
            .map_or(JsValue::UNDEFINED, |(at, eye)| {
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
            let eye = isard_map::camera::FirstPerson {
                height: number("height"),
                fov: number("fov"),
            };
            let (ground, probes) = (ground!(self), probes!(self, Some(&mut self.map_view.probe)));

            self.map_view.layered.map.nav.stand((&ground, &probes), at, eye);
            (self.redraw)();
        } else {
            self.map_view.layered.map.nav.leave_first_person();
            (self.redraw)();
        }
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
    /// The controls' moves at the frame's time `now` (ms): the wheel's eased zoom, the inertia, the street-level
    /// flight; a frame asked for while one goes on
    pub(super) fn step_controls(&mut self, now: f64) {
        let (ground, probes) = (ground!(self), probes!(self, Some(&mut self.map_view.probe)));

        if self.map_view.layered.map.nav.step_controls((&ground, &probes), now) {
            (self.redraw)();
        }
    }

    /// Moves the camera to `pose` as `movement` says, from now: at once, or a flight advanced at each frame
    pub fn move_to(&mut self, pose: Pose, movement: Movement) {
        self.map_view
            .layered
            .map
            .nav
            .move_to(pose, movement, isard_system::platform::now());
        (self.redraw)();
    }
}
