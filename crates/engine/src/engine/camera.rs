//! The camera and its interactions: set, moved by the user (drag, zoom, turn), cast on the ground and back, its
//! flight's destination loaded in advance; and the camera following the relief, or the surface, under its center.

use super::{Engine, Slot, ground_elevation};
use crate::js;
use geo::view::camera::{self, Camera, MAX_LAT, View};
use glam::DVec2;
use wasm_bindgen::prelude::*;

/// The camera counts as moving until this long after its last change (ms)
const MOVING_MS: f64 = 100.0;

#[wasm_bindgen]
impl Engine {
    /// Sets the camera (degrees, the conventions of `MapLibre`): leaves a street-level view, and the camera keeps this
    /// center as the relief comes in
    #[wasm_bindgen(js_name = setCamera)]
    pub fn set_camera(&mut self, lon: f64, lat: f64, zoom: f64, pitch: f64, bearing: f64) {
        self.camera.first_person = None;
        self.camera.set_view(lon, lat, zoom, pitch, bearing);
        self.handled = false;
        self.settle_base = None;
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
        self.camera.elevation = ground_elevation(self.terrain.as_ref(), self.camera.center).unwrap_or(0.0);
        self.camera.first_person = Some(camera::FirstPerson {
            height: finite(height, 1.7).max(0.0),
            fov: finite(fov, 75.0).clamp(10.0, 140.0).to_radians(),
        });
        self.handled = false;
        self.settle_base = None;
        (self.redraw)();
    }

    /// The camera as set or moved: center (degrees), zoom, pitch and bearing (degrees)
    #[must_use]
    #[wasm_bindgen(unchecked_return_type = "Camera")]
    pub fn camera(&self) -> JsValue {
        let c = camera::lon_lat(self.camera.center);

        js::object(&[
            ("center", js::pair(c.x, c.y)),
            ("zoom", self.camera.zoom.into()),
            ("pitch", self.camera.pitch.into()),
            ("bearing", self.camera.bearing.into()),
        ])
    }

    /// Lowest and highest zoom levels the camera accepts
    #[wasm_bindgen(js_name = setZoomRange)]
    pub fn set_zoom_range(&mut self, min: f64, max: f64) {
        self.camera.set_zoom_range(min, max);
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
        self.handled = true;
        self.settle_base = None;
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
            _ => match self.cpu_altitude(x, y) {
                Some(altitude) => altitude,
                None => self.grabbed(at),
            },
        };

        self.camera.zoom_at_altitude(delta, at, altitude);
        self.grab = Some((at, altitude));
        self.handled = true;
        self.settle_base = None;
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
        self.handled = true;
        self.settle_base = None;
    }

    /// Sets the point the next turns and tilts go around (`rotate`): what is drawn under a screen point (CSS
    /// pixels), a roof or a mesh as the relief. Read back from the last frame (a stall): once, where a drag starts.
    /// Returns whether something was drawn there; over nothing, the turns go around the center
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

    /// Position under a screen point (CSS pixels), undefined above the horizon; on the relief itself: from the copy of
    /// its tiles kept on the CPU, the drawn ground read back from the GPU only where none is there (a read back waits
    /// for the frame: called during a move, it stalls it)
    #[wasm_bindgen(unchecked_return_type = "[lon: number, lat: number] | undefined")]
    pub fn ground(&mut self, x: f64, y: f64) -> JsValue {
        let altitude = self
            .cpu_altitude(x, y)
            .or_else(|| self.pick_altitude(x, y))
            .unwrap_or(self.camera.elevation);

        self.camera
            .ground_at(&self.camera.view(), x, y, altitude)
            .map(camera::lon_lat)
            .map_or(JsValue::UNDEFINED, |p| js::pair(p.x, p.y))
    }

    /// Screen point (CSS pixels) of a ground position, or `height` metres above it, undefined behind the camera
    #[must_use]
    #[wasm_bindgen(unchecked_return_type = "[x: number, y: number] | undefined")]
    pub fn project(&self, lon: f64, lat: f64, height: Option<f64>) -> JsValue {
        let view = self.camera.view();
        let m = camera::mercator(lon, lat);
        // On the relief: its altitude there (from the coarse copy kept on the CPU)
        let altitude = self
            .terrain
            .as_ref()
            .and_then(|(terrain, exaggeration)| terrain.altitude(m).map(|h| h * f64::from(*exaggeration)))
            .unwrap_or(0.0)
            + height.filter(|h| h.is_finite()).unwrap_or(0.0);
        // On the plane or the sphere, on the copy of the world nearest to the center; past the horizon of the
        // globe, hidden by the body
        let shift = -(m.x - self.camera.center.x).round();
        let p = view.position(m, shift);

        if view.globe.factor > 0.0 && !view.faces_camera(p) {
            return JsValue::UNDEFINED;
        }

        let clip = view.view_proj * glam::DVec4::new(p.x, p.y, p.z + altitude * view.vertical, 1.0);

        if clip.w <= 0.0 {
            return JsValue::UNDEFINED;
        }

        let (x, y) = (clip.x / clip.w, clip.y / clip.w);

        js::pair(
            f64::midpoint(x, 1.0) * self.camera.width,
            f64::midpoint(-y, 1.0) * self.camera.height,
        )
    }

    /// The view of the camera now, and its center's Mercator x
    pub(crate) fn view_now(&self) -> View {
        self.camera.view()
    }

    pub(crate) fn center_x(&self) -> f64 {
        self.camera.center.x
    }

    /// The view's area, CSS pixels²
    pub(crate) fn css_area(&self) -> f64 {
        self.camera.width * self.camera.height
    }

    /// Metres a CSS pixel covers at the view's center
    pub(crate) fn metres_per_pixel(&self) -> f64 {
        let lat = camera::lon_lat(self.camera.center).y;

        self.camera.body.circumference() * lat.to_radians().cos() / self.camera.world_size()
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
    /// `bounds` with its longitudes on the copy of the world of the camera's center, past ±180° across the antimeridian
    /// (a view of more than the world: the whole world, -180° to 180°)
    pub(crate) fn view_bounds(&self) -> [f64; 4] {
        const STEPS: u32 = 8;
        let view = self.camera.view();
        let (w, h) = (self.camera.width, self.camera.height);
        let (mut lo, mut hi) = (DVec2::INFINITY, DVec2::NEG_INFINITY);

        for k in 0..=STEPS {
            let t = f64::from(k) / f64::from(STEPS);

            for (x, y) in [(t * w, 0.0), (t * w, h), (0.0, t * h), (w, t * h)] {
                let m = self
                    .camera
                    .ground_at(&view, x, y, self.camera.elevation)
                    .unwrap_or_else(|| {
                        let (_, far) = self.camera.ray(&view, x, y);

                        self.camera.center + DVec2::new(far.x, far.y) / view.world_size
                    });
                let p = camera::lon_lat(m);

                lo = lo.min(p);
                hi = hi.max(p);
            }
        }

        if hi.x - lo.x >= 360.0 {
            (lo.x, hi.x) = (-180.0, 180.0);
        }

        [lo.x, lo.y.max(-MAX_LAT), hi.x, hi.y.min(MAX_LAT)]
    }

    /// The time of this frame (ms) and whether the camera changed less than `MOVING_MS` ago, for the foveated loading
    pub(super) fn camera_motion(&mut self) -> (f64, bool) {
        let key = key_of(&self.camera);
        let now = js_sys::Date::now();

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

    /// The camera onto the relief under its center; without relief, onto what the last frame drew there (a mesh,
    /// buildings: `surface_under_center`), at sea level over nothing
    pub(super) fn follow_relief(&mut self) {
        self.relief_followed = self.terrain.as_ref().map_or(0, |(source, _)| source.generation());

        let ground = if self.terrain.is_some() {
            ground_elevation(self.terrain.as_ref(), self.camera.center)
        } else {
            self.surface_under_center()
        };

        if ground.is_none() && self.terrain.is_none() {
            self.camera.elevation = 0.0;
        } else if let Some(h) = ground {
            if self.handled {
                // Moved by the user (or finer relief under a camera they moved): the eye stays, the orbited point
                // comes down to the ground under the center, nothing moves on screen
                let still = key_of(&self.camera) == self.last_camera;
                let base =
                    *self
                        .settle_base
                        .get_or_insert((self.camera.center, self.camera.zoom, self.camera.elevation));

                (self.camera.center, self.camera.zoom, self.camera.elevation) = base;
                self.camera.settle_elevation(h);

                if still {
                    self.last_camera = key_of(&self.camera);
                }
            } else {
                // Set by the application: its center holds, the camera rises and sinks with the ground
                self.camera.elevation = h;
            }
        }
    }

    /// Without relief, the altitude of a mesh under the camera's center (the lowest around it: the street between its
    /// roofs, `surface_floor`), the ground the camera settles on: measured again when the center moved and at most
    /// every `SURFACE_PROBE_MS`, the last one kept over nothing; None without a layer carrying its own ground (3D
    /// Tiles) or before anything was found
    fn surface_under_center(&mut self) -> Option<f64> {
        const SURFACE_PROBE_MS: f64 = 250.0;

        if !self
            .layers
            .iter()
            .any(|(_, slot)| matches!(slot, Slot::Layer(layer) if layer.carries_ground()))
        {
            return None;
        }

        let now = crate::js::now();
        let last = self.surface_ground;

        if let Some((center, at, h)) = last
            && ((center - self.camera.center).length() < 1e-10 || now - at < SURFACE_PROBE_MS)
        {
            return Some(h);
        }

        let at = geo::view::camera::lon_lat(self.camera.center);
        let h = self.surface_floor(at.x, at.y).or(last.map(|(_, _, h)| h))?;

        self.surface_ground = Some((self.camera.center, now, h));

        Some(h)
    }

    /// Altitude of the ground grabbed at a screen point: the one grabbed by the last move if it ended there, else
    /// the relief under the point, else the center's
    fn grabbed(&mut self, at: DVec2) -> f64 {
        match self.grab {
            Some((point, altitude)) if point == at => altitude,
            _ => self.pick_altitude(at.x, at.y).unwrap_or(self.camera.elevation),
        }
    }

    /// Altitude (metres, exaggeration included) of the relief under a screen point from the copy kept on the CPU,
    /// without the GPU: the ground point under the ray at an altitude, the altitude there, and again. None without
    /// relief tiles there
    fn cpu_altitude(&self, x: f64, y: f64) -> Option<f64> {
        self.terrain.as_ref()?;

        let view = self.camera.view();
        let mut altitude = self.camera.elevation;

        for _ in 0..3 {
            let m = self.camera.ground_at(&view, x, y, altitude)?;

            altitude = ground_elevation(self.terrain.as_ref(), m)?;
        }

        Some(altitude)
    }
}

/// The camera's key: its center, zoom, pitch and bearing, bit for bit (a frame whose camera has not moved)
fn key_of(c: &Camera) -> [u64; 5] {
    [c.center.x, c.center.y, c.zoom, c.pitch, c.bearing].map(f64::to_bits)
}
