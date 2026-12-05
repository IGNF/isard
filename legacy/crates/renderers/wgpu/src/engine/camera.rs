//! The camera and its interactions: set, moved by the user (drag, zoom, turn), cast on the ground and back, its
//! flight's destination loaded in advance; and the camera following the relief under its center.

use super::picking::surface::probes;
use super::{Engine, ground};
#[cfg(target_arch = "wasm32")]
use crate::js;
use glam::DVec2;
use isard_map::camera::{self, Camera, View};
use wasm_bindgen::prelude::*;

#[wasm_bindgen]
impl Engine {
    /// Sets the camera (degrees, the conventions of `MapLibre`): leaves a street-level view, and the camera keeps this
    /// center as the relief comes in
    #[wasm_bindgen(js_name = setCamera)]
    pub fn set_camera(&mut self, lon: f64, lat: f64, zoom: f64, pitch: f64, bearing: f64) {
        self.map.nav.held = None;
        self.map.nav.camera.first_person = None;
        self.map.nav.camera.set_view(lon, lat, zoom, pitch, bearing);
        self.map.nav.control = isard_engine::navigation::Control::App;
    }

    /// A street-level view: the eye `height` metres above the ground at `lon`, `lat` (degrees), looking `bearing`
    /// (degrees clockwise from north) and `pitch` (0 straight down, 90 level, 180 straight up), with a vertical field
    /// of view of `fov` degrees. A camera set with `setCamera` turns around a point again
    #[wasm_bindgen(js_name = setFirstPerson)]
    pub fn set_first_person(&mut self, lon: f64, lat: f64, height: f64, bearing: f64, pitch: f64, fov: f64) {
        let finite = |v: f64, default: f64| if v.is_finite() { v } else { default };

        self.map.nav.camera.center =
            isard_geodesy::crs::mercator(finite(lon, 0.0), finite(lat, 0.0).clamp(-85.0, 85.0));
        // Fine enough a local frame for an eye a few metres up
        self.map.nav.camera.zoom = 20.0_f64.min(self.map.nav.camera.max_zoom);
        self.map.nav.camera.bearing = finite(bearing, 0.0).rem_euclid(360.0);
        self.map.nav.camera.pitch = finite(pitch, 90.0).clamp(1.0, 179.0);
        self.map.nav.camera.elevation = self.relief_at(self.map.nav.camera.center).unwrap_or(0.0);
        self.map.nav.camera.first_person = Some(camera::FirstPerson {
            height: finite(height, 1.7).max(0.0),
            fov: finite(fov, 75.0).clamp(10.0, 140.0).to_radians(),
        });
        self.map.nav.control = isard_engine::navigation::Control::App;
        self.map.nav.held = None;
        (self.redraw)();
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

    /// Loads in advance the tiles of a camera flight's destination; `clearPreload` when the flight ends
    pub fn preload(&mut self, lon: f64, lat: f64, zoom: f64, pitch: f64, bearing: f64) {
        let mut camera = self.map.nav.camera.clone();

        camera.set_view(lon, lat, zoom, pitch, bearing);
        self.map.nav.preload_generation += 1;
        self.map.nav.preload = Some((self.map.nav.preload_generation, camera));
    }

    /// Stops loading the tiles of the flight's destination (`preload`)
    #[wasm_bindgen(js_name = clearPreload)]
    pub fn clear_preload(&mut self) {
        self.map.nav.preload = None;
    }

    /// Drags the ground from one screen point to another (CSS pixels); in relief, the ground point grabbed stays
    /// under the cursor
    pub fn pan(&mut self, x0: f64, y0: f64, x1: f64, y1: f64) {
        let ground = ground!(self);

        self.map.nav.pan(&ground, DVec2::new(x0, y0), DVec2::new(x1, y1));
    }

    /// Zooms by `delta` levels around a screen point (CSS pixels), which keeps the same ground point under it
    #[wasm_bindgen(js_name = zoomAt)]
    pub fn zoom_at(&mut self, delta: f64, x: f64, y: f64) {
        let ground = ground!(self);

        self.map.nav.zoom_at(&ground, delta, DVec2::new(x, y));
    }

    /// Turns and tilts, in degrees: around the pivot if one is set (`setPivot`), else around the screen center
    pub fn rotate(&mut self, bearing: f64, pitch: f64) {
        self.map.nav.rotate(bearing, pitch);
    }

    /// Sets the point the next turns and tilts go around (`rotate`): what is drawn under a screen point (CSS
    /// pixels). Returns whether something was drawn there; over nothing, the turns go around the center
    #[wasm_bindgen(js_name = setPivot)]
    pub fn set_pivot(&mut self, x: f64, y: f64) -> bool {
        let ground = ground!(self);

        self.map.nav.set_pivot(&ground, x, y)
    }

    /// The turns go around the screen center again
    #[wasm_bindgen(js_name = clearPivot)]
    pub fn clear_pivot(&mut self) {
        self.map.nav.pivot = None;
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
    pub(crate) fn view_bounds(&self) -> [f64; 4] {
        self.map.nav.camera.view_bounds()
    }

    /// The time of this frame (ms) and whether the camera changed less than `MOVING_MS` ago, for the foveated loading
    pub(super) fn camera_motion(&mut self) -> (f64, bool) {
        let now = crate::host::now();

        (now, self.map.nav.moving(now))
    }

    /// The view of a camera flight's destination at the canvas size, with its generation: its tiles load in advance
    pub(super) fn preload_view(&self) -> Option<(u64, View)> {
        self.map.nav.preload.as_ref().map(|(generation, camera)| {
            let mut camera = camera.clone();

            camera.width = self.map.nav.camera.width;
            camera.height = self.map.nav.camera.height;

            (*generation, camera.view())
        })
    }

    /// The camera onto the relief under its center; without relief, onto the meshes' floor there
    /// (`surface_under_center`), at sea level over nothing (and before the relief's tiles)
    pub(super) fn follow_relief(&mut self) {
        let generation = self.map.terrain.as_ref().map_or(0, |(source, _)| source.generation());

        // The relief's tops per tile, what the selection lifts the tiles to, made again as the relief changes
        if generation != self.map.nav.relief_followed
            || self.map.terrain.is_none() != self.map.nav.relief_tops.is_empty()
        {
            self.map.nav.relief_tops = isard_map::camera::tiles::ReliefTops::new(
                self.map
                    .terrain
                    .as_ref()
                    .map(|(source, exaggeration)| source.tops(*exaggeration))
                    .unwrap_or_default(),
            );
        }
        self.map.nav.relief_followed = generation;

        let relief = self.map.terrain.is_some();
        let (ground, mut probes) = (ground!(self), probes!(self));

        self.map.nav.follow_relief(&ground, &mut probes, relief);
    }

    /// The eye kept out of the relief and of the buildings (`setCollisions`), once the center has followed the
    /// relief: above the relief under it (`Camera::keep_eye_above`, the camera tilted up), then before the first layer's
    /// surface on its arm from the point it orbits (`hold_arm`)
    pub(super) fn keep_eye_clear(&mut self) {
        let relief = self.map.terrain.is_some();
        let (ground, mut probes) = (ground!(self), probes!(self));

        self.map.nav.keep_eye_clear(&ground, &mut probes, relief);
    }

    /// The pitch and zoom the application set given back before a frame (`held`), the collisions applied again
    pub(super) fn release_held(&mut self) {
        self.map.nav.release_held();
    }

    /// The Mercator position on the ground (the relief) under a screen point (CSS pixels), None above the horizon
    pub fn ground_mercator(&self, x: f64, y: f64) -> Option<glam::DVec2> {
        self.map.nav.ground_mercator(&self.ground_view(), x, y)
    }
}

/// A camera as JavaScript reads it (`Camera`): center (degrees), zoom, pitch and bearing (degrees)
#[cfg(target_arch = "wasm32")]
fn camera_object(camera: &Camera) -> JsValue {
    let center = isard_geodesy::crs::lon_lat(camera.center);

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
        let middle = (isard_geodesy::crs::mercator(west, north) + isard_geodesy::crs::mercator(east, south)) / 2.0;
        let ground = self.relief_at(middle).unwrap_or(0.0);

        self.map
            .nav
            .camera
            .fitted(fit, [pt, pr, pb, pl], pitch, bearing, ground)
            .map_or(JsValue::UNDEFINED, |fitted| camera_object(&fitted))
    }
}
