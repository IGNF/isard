//! Perspective camera, with the same conventions as `MapLibre` (center, zoom, pitch, bearing), so camera settings move
//! from one engine to the other unchanged.
//!
//! Three families of views: Web Mercator (a plane), a projection's plane (`Camera::plane`: a country's conic grid, a
//! UTM zone, a polar grid) and the globe. The globe is a sphere at low zoom that blends into the
//! Mercator plane between zooms 5 and 7 (`GLOBE_FULL`, `GLOBE_NONE`), later under a tilted camera, which sees much
//! farther than its center (`globe_tilt`, up to `GLOBE_TILT_LEVELS`); above, the globe and Mercator views are the
//! same. The sphere radius makes one zoom level mean the same scale at the center in both projections.
//!
//! Everything is computed in f64. The GPU only receives coordinates relative to the camera center, in pixels at the
//! current zoom, which keeps f32 exact to the centimetre at any zoom.
//!
//! Frames of reference, from the page to the GPU:
//! - Geographic: longitude and latitude in degrees, heights in metres (`set_view`, `View::geodetic`).
//! - Mercator: x east and y south in [0, 1] over the world (`mercator`, `lon_lat`); the camera center and the tiles.
//! - Body: unit vectors from the body's center, x at lon 0 lat 0, y at lon 90° E, z the north pole (`unit`); ECEF in
//!   metres is the same axes scaled (`View::ecef`).
//! - Local frame of a view: pixels at the current zoom relative to the center, x east, y south, z up. The sphere
//!   touches the plane at the center, its own center at (0, 0, -radius); `Globe::east`, `north`, `up` turn body
//!   vectors into it. Altitudes are lifted by `View::vertical` pixels per metre.
//! - Eye space and clip space: `View::view_proj` (eye looking down -z, y up, OpenGL clip cube).
//! - Screen: CSS pixels from the top left of the viewport (`Camera::ray`, `ground`, `pan`, `zoom_at`).
//!
//! Submodules, one subject each:
//! - `frames`: Mercator and body coordinates, `View` and its frames of reference (local frame, ECEF, ENU).
//! - `plane`: the plane of a projected view (`PlaneFrame`), `conic` or `transverse` as its projection is.
//! - `globe`: the sphere of a view, its blend into the plane and how a tilt puts it off.
//! - `first_person`: the view from an eye standing above the center (a street-level view).
//! - `ground`: rays through screen points and where they meet the surface; the ground a point stands over.
//! - `interactions`: pan, zoom at a point, settling on finer relief.
//! - `fit`: the camera framing a box on the ground or in space.
//! - `scale`: the round length a scale bar or a grid's spacing takes.
//! - `sunlight`: the sun over the local frame, its view for the shadows.
//! - `clearance`: the eye kept above the ground.
//! - `eyes`: the view of an eye of an immersive session, of a controller's ray.
//! - `tiles`: how a view sees the Web Mercator tiles (`TileMeasure`), what the tiles' streaming traverses with.
//! - `volumes`: how a view sees the bounding volumes of a 3D Tiles tileset (`StreamedVolumes`), what its streaming
//!   traverses with.
//! - `pose`: where the camera is and looks, as the application gives it (`Pose`).
//! - `cube`: the six faces of a cube around a point, what an eye sees all around it.
//! - `observer`: an observer placed in the scene (`Observer`), what a viewshed sees from.
//! - `uniforms`: what the shaders read of a view.
//! - `visible`: what a layer over the ground reads of the view: its squares in view (`Visible`), its look, the horizon.

mod clearance;
mod conic;
pub mod cube;
pub mod eyes;
mod first_person;
mod fit;
mod frames;
mod globe;
mod ground;
mod interactions;
pub mod observer;
mod plane;
mod pose;
pub mod scale;
pub mod sunlight;
pub mod tiles;
mod transverse;
mod uniforms;
pub mod visible;
pub mod volumes;

pub use conic::ConicFrame;
pub use first_person::FirstPerson;
pub use fit::{FitBox, Padding};
pub use frames::View;
pub use globe::Globe;
pub use plane::{PlaneFrame, reaches};
pub use pose::Pose;
pub use transverse::TransverseFrame;

use glam::{DMat4, DVec2, DVec3};
use isard_geodesy::body::Body;
use isard_geodesy::crs::{lon_lat, mercator, mercator_latitude, wrap_degrees};
use isard_geodesy::projection::Projection;
use isard_graphic_engine::renderer::view::FOV;
use std::f64::consts::PI;

/// Size of the world in CSS pixels at zoom 0 (`MapLibre` convention)
pub const TILE_SIZE: f64 = 512.0;
/// How much further the far plane goes at least over relief, whose ground beside the center may lie a little lower
/// (under the sea's level too). High ground sends it further (`Camera::valley_reach`). isard's own
const VALLEY_MARGIN: f64 = 1.25;
/// Default pitch limit; `Camera::max_pitch` can raise it up to `PITCH_LIMIT`. isard's own
pub const MAX_PITCH: f64 = 70.0;
/// Highest pitch a camera accepts: above, the view is almost all horizon
pub const PITCH_LIMIT: f64 = 85.0;
/// Under a camera tilted past the horizon, the ground is drawn up to this many center distances away (where the
/// fog of `Atmosphere` hides the edge). isard's own
pub const FAR_LIMIT: f64 = 100.0;

/// Default lower zoom bound (`Camera::min_zoom`); on the globe the floor is lowered with the latitude (`clamp`)
pub const MIN_ZOOM: f64 = 0.0;
/// Default upper zoom bound (`Camera::max_zoom`)
pub const MAX_ZOOM: f64 = 22.0;
/// Globe projection: full sphere up to this zoom… (both zooms isard's own)
pub const GLOBE_FULL: f64 = 5.0;
/// …blending into the Mercator plane up to this one
pub const GLOBE_NONE: f64 = 7.0;
/// Levels the blend into the plane is put off by, at most, under a tilted camera: the sphere stays up to zoom 10 for a
/// view along the horizon (the f32 positions of the sphere are still exact to a tenth of a pixel there)
pub const GLOBE_TILT_LEVELS: f64 = 3.0;
/// Mercator latitude limit: Web Mercator's, `isard-geodesy`'s
pub const MAX_LAT: f64 = isard_geodesy::crs::WEB_MERCATOR_MAX_LATITUDE;

/// The map camera as the page sets it (`MapLibre` conventions): where it looks, how close and how tilted, the
/// viewport and the projection. `view` turns it into the matrices of a frame; `clamp` keeps it in its limits.
#[derive(Clone, Debug)]
pub struct Camera {
    /// Center in Mercator [0, 1]
    pub center: DVec2,
    /// Zoom level: the world is `TILE_SIZE * 2^zoom` CSS pixels wide
    pub zoom: f64,
    /// Degrees from the vertical
    pub pitch: f64,
    /// Degrees clockwise from the north: on a projected plane the grid's, up on screen at 0
    pub bearing: f64,
    /// Viewport in CSS pixels
    pub width: f64,
    /// Viewport height, CSS pixels
    pub height: f64,
    /// Lowest zoom `clamp` allows (lowered with the latitude on the globe)
    pub min_zoom: f64,
    /// Highest zoom `clamp` allows
    pub max_zoom: f64,
    /// Degrees, up to `PITCH_LIMIT`
    pub max_pitch: f64,
    /// Globe projection (else Web Mercator)
    pub globe: bool,
    /// Altitude of the center (metres): the camera turns around the ground of the relief, not sea level
    pub elevation: f64,
    /// How many times the relief's altitudes are exaggerated (1 without relief): `elevation` holds it already, the
    /// body's lowest and highest altitudes do not
    pub exaggeration: f64,
    /// The body the map is drawn on: its size turns zoom levels into metres
    pub body: Body,
    /// Seen from an eye standing above the center instead of around it (a street-level view): `pitch` then from
    /// straight down (0) to straight up (180)
    pub first_person: Option<FirstPerson>,
    /// Seen through parallel rays (an orthographic projection) on the plane, at the scale the perspective has at the
    /// center: a top view or a section without vanishing lines; not on the globe
    pub orthographic: bool,
    /// A flat view in a projected CRS (Lambert-93, a UTM zone…) in place of Web Mercator's plane; not on the globe
    pub plane: Option<Projection>,
}

impl Camera {
    /// A camera over a longitude and latitude (degrees) at a zoom, looking straight down north up, on the Earth in Web
    /// Mercator; the viewport is 1 × 1 until the page sets it
    #[must_use]
    pub fn new(lon: f64, lat: f64, zoom: f64) -> Self {
        Self {
            center: mercator(lon, lat),
            zoom,
            pitch: 0.0,
            bearing: 0.0,
            width: 1.0,
            height: 1.0,
            min_zoom: MIN_ZOOM,
            max_zoom: MAX_ZOOM,
            max_pitch: MAX_PITCH,
            globe: false,
            elevation: 0.0,
            exaggeration: 1.0,
            body: Body::EARTH,
            first_person: None,
            orthographic: false,
            plane: None,
        }
    }

    /// Width of the world in CSS pixels at the current zoom
    #[must_use]
    pub fn world_size(&self) -> f64 {
        TILE_SIZE * self.zoom.exp2()
    }

    /// Center, zoom, pitch and bearing from the page: a value that is not a number leaves the camera's own (the
    /// center needs both coordinates), so a bad value never poisons the camera
    pub fn set_view(&mut self, lon: f64, lat: f64, zoom: f64, pitch: f64, bearing: f64) {
        if lon.is_finite() && lat.is_finite() {
            self.center = mercator(lon, lat);
        }
        for (field, value) in [
            (&mut self.zoom, zoom),
            (&mut self.pitch, pitch),
            (&mut self.bearing, bearing),
        ] {
            if value.is_finite() {
                *field = value;
            }
        }
        self.clamp();
    }

    /// Zoom range from the page: a bound that is not a number is left as it was, and the two are put in order
    pub fn set_zoom_range(&mut self, min: f64, max: f64) {
        let min = if min.is_finite() { min } else { self.min_zoom };
        let max = if max.is_finite() { max } else { self.max_zoom };

        (self.min_zoom, self.max_zoom) = (min.min(max), min.max(max));
        self.clamp();
    }

    /// Pitch limit from the page, degrees: up to `PITCH_LIMIT`, ignored if not a number
    pub fn set_max_pitch(&mut self, max: f64) {
        if max.is_finite() {
            self.max_pitch = max.clamp(0.0, PITCH_LIMIT);
        }
        self.clamp();
    }

    /// Brings the camera back into its limits. Never panics, whatever the fields hold: bounds out of order give way
    /// to the lower one, and a value that is not a number falls back to a limit (the zoom), 0 (pitch, bearing) or
    /// the middle of the world (center)
    #[expect(
        clippy::manual_clamp,
        reason = "`f64::clamp` panics on bounds out of order or not numbers"
    )]
    pub fn clamp(&mut self) {
        if !self.center.x.is_finite() {
            self.center.x = 0.5;
        }
        if !self.center.y.is_finite() {
            self.center.y = 0.5;
        }

        // On the globe, the zoom follows the latitude to keep the globe's size (`shift_center`): the floor is the
        // equator's, lowered by the same amount (`MapLibre`'s `getZoomAdjustment` from the equator), so the whole globe
        // can be seen from any latitude
        let floor = if let Some(plane) = &self.plane {
            self.min_zoom.max(plane::min_zoom(plane))
        } else if self.globe {
            self.min_zoom + lon_lat(self.center).y.to_radians().cos().max(1e-3).log2()
        } else {
            self.min_zoom
        };
        // `max` then `min` rather than `clamp`, which panics on bounds out of order or not numbers; the zoom stays
        // finite even then
        let zoom = self.zoom.max(floor).min(self.max_zoom);

        self.zoom = if zoom.is_finite() { zoom } else { MIN_ZOOM };
        // A street-level eye looks any way but straight down or up; the camera around a point to its highest pitch
        self.pitch = if self.first_person.is_some() {
            self.pitch.max(1.0).min(179.0)
        } else {
            self.pitch.max(0.0).min(self.max_pitch.max(0.0).min(PITCH_LIMIT))
        };
        if !self.bearing.is_finite() {
            self.bearing = 0.0;
        }
        self.bearing = wrap_degrees(self.bearing);
        self.center.x = self.center.x.rem_euclid(1.0);

        let lat_limit = mercator(0.0, MAX_LAT).y;

        self.center.y = self.center.y.clamp(lat_limit, 1.0 - lat_limit);
    }

    /// The matrices of a frame: around the center at `pitch` and `bearing`, the eye as far as gives the zoom's scale at
    /// the center (or from the first-person eye). Called whenever the camera moved
    #[must_use]
    pub fn view(&self) -> View {
        if let Some(eye) = self.first_person {
            return self.first_person_view(eye);
        }

        let pitch = self.pitch.to_radians();
        let center_distance = 0.5 * self.height / (FOV / 2.0).tan();
        let globe = self.globe();
        // The center stands at its altitude: the local frame goes down under the camera
        let plane = self.plane_frame();
        let vertical = self.vertical(&globe, plane.as_ref());
        let lift = self.elevation * vertical;
        // `MapLibre`'s near and far planes (`MercatorTransform`, `_calculateNearFarZ`), without its term for the
        // horizon. Far plane: just past the furthest ground point visible at the top
        // of the screen, by the law of sines…
        let top_angle = (PI / 2.0 - pitch - FOV / 2.0).max(0.01);
        let top_half = (FOV / 2.0).sin() * center_distance / top_angle.sin();
        // (past the horizon, at `FAR_LIMIT` center distances)
        let mut far = (((PI / 2.0 - pitch).cos() * top_half + center_distance) * 1.01).min(center_distance * FAR_LIMIT);

        // …or past the whole sphere
        if globe.factor > 0.0 {
            far = far.max(center_distance + 2.0 * globe.radius);
        }
        // The valleys of the relief lie below the center, seen past the plane at its altitude. A far plane further away
        // costs little depth precision: a step of the depth at a distance d is d² / (near × 2^24), whatever the far
        if self.elevation != 0.0 {
            let valleys = (far * self.valley_reach(center_distance, vertical)).min(center_distance * FAR_LIMIT);

            far = (far * VALLEY_MARGIN).max(valleys);
        }

        // Parallel rays on the plane, the viewport's pixels at the center's scale as in the perspective
        let orthographic = self.orthographic && globe.factor <= 0.0;
        // Parallel rays have no eye for things to stand behind: the near plane lies as far behind it as the far plane
        // before it, and as the body's highest ground stands. Nearer, it would cut the ground at the bottom of a tilted
        // screen and the top of a tower. The depth is even along the rays: a step of it is some millimetres at zoom 18,
        // around 10 cm at zoom 14 past 72° of pitch, where the far plane is at `FAR_LIMIT`
        let near = if orthographic {
            -(far + self.body.relief.1.max(0.0) * self.exaggeration * vertical)
        } else {
            self.height / 50.0
        };
        let proj = if orthographic {
            let (w, h) = (self.width / 2.0, self.height / 2.0);

            glam::dcamera::rh::proj::opengl::orthographic(-w, w, -h, h, near, far)
        } else {
            glam::dcamera::rh::proj::opengl::perspective(FOV, self.width / self.height, near, far)
        };
        // Local frame (y south, z up) to eye space (y up, looking down -z)
        let view = DMat4::from_translation(DVec3::new(0.0, 0.0, -center_distance))
            * DMat4::from_rotation_x(-pitch)
            * DMat4::from_rotation_z(self.bearing.to_radians())
            * DMat4::from_scale(DVec3::new(1.0, -1.0, 1.0))
            * DMat4::from_translation(DVec3::new(0.0, 0.0, -lift));
        let view_proj = proj * view;
        let eye = view.inverse().transform_point3(DVec3::ZERO);

        View {
            view_proj,
            inverse: view_proj.inverse(),
            eye,
            center_distance,
            near,
            far,
            lift,
            vertical,
            world_size: self.world_size(),
            center: self.center,
            globe,
            body: self.body,
            orthographic,
            plane,
        }
    }

    /// How many times further than the ground at the center's altitude the lowest ground is seen, on any ray: the eye
    /// stands higher over it. The lowest is the sea's level on the Earth, as `MapLibre` takes it, its body's lowest
    /// ground elsewhere, exaggerated as the center's altitude is; 1 for a center as low
    fn valley_reach(&self, center_distance: f64, vertical: f64) -> f64 {
        let lowest = if self.body.is_earth() { 0.0 } else { self.body.relief.0 };
        let drop = (self.elevation - lowest * self.exaggeration).max(0.0) * vertical;

        1.0 + drop / (center_distance * self.pitch.to_radians().cos())
    }

    /// The plane of its projection around its center, if it has one
    pub(super) fn plane_frame(&self) -> Option<PlaneFrame> {
        self.plane.map(|p| PlaneFrame::new(p, self.center, self.world_size()))
    }

    /// Pixels of the local frame per metre of altitude at the center (`View::vertical`)
    fn vertical(&self, globe: &Globe, plane: Option<&PlaneFrame>) -> f64 {
        let secant = 1.0 / mercator_latitude(self.center.y).cos().max(1e-6);

        frames::pixels_per_metre(plane, globe, &self.body, self.world_size(), secant)
    }
}

/// Tests of the camera: projections, picking, interactions and the frames of reference.
#[cfg(test)]
mod tests {
    use super::*;
    use glam::{DMat4, DVec4};
    use isard_geodesy::body as geodesy;

    fn camera() -> Camera {
        let mut c = Camera::new(2.424_573, 48.845_726, 14.0);

        c.width = 1200.0;
        c.height = 800.0;

        c
    }

    fn globe(zoom: f64) -> Camera {
        let mut c = camera();

        c.globe = true;
        c.zoom = zoom;

        c
    }

    #[test]
    fn a_street_level_eye_stays_where_it_stands() {
        let mut c = Camera::new(2.3348, 48.8506, 20.0);

        c.width = 1000.0;
        c.height = 650.0;
        c.first_person = Some(FirstPerson { height: 2.5, fov: 75.0 });
        c.pitch = 120.0;

        let center = c.center;

        // Finer relief arriving under it: the eye rises with the ground, neither slides nor zooms nor tilts
        c.settle_elevation(80.0);
        assert_eq!((c.center, c.zoom, c.pitch, c.elevation), (center, 20.0, 120.0, 80.0));
        c.clamp();
        assert!((c.pitch - 120.0).abs() < 1e-12, "{}", c.pitch);

        // Looking up: the eye 2.5 m above the ground, under the far plane's sky
        let view = c.view();
        let k = view.vertical;

        assert!((view.eye.z - (80.0 + 2.5) * k).abs() < 1e-6 * k, "{}", view.eye.z / k);
    }

    #[test]
    fn mercator_round_trip() {
        let m = mercator(2.424_573, 48.845_726);
        let back = lon_lat(m);

        assert!((back.x - 2.424_573).abs() < 1e-9 && (back.y - 48.845_726).abs() < 1e-9);
    }

    #[test]
    fn screen_center_is_camera_center() {
        for (pitch, bearing) in [(0.0, 0.0), (60.0, 0.0), (45.0, -17.0), (70.0, 120.0)] {
            for mut c in [camera(), globe(3.0)] {
                c.pitch = pitch;
                c.bearing = bearing;

                let g = c.ground(&c.view(), 600.0, 400.0).unwrap();

                assert!(
                    (g - c.center).length() < 1e-12,
                    "pitch {pitch} bearing {bearing} globe {}",
                    c.globe
                );
            }
        }
    }

    #[test]
    fn north_is_up_and_east_is_right() {
        let c = camera();
        let v = c.view();
        let top = c.ground(&v, 600.0, 0.0).unwrap();
        let right = c.ground(&v, 1200.0, 400.0).unwrap();

        assert!(top.y < c.center.y && (top.x - c.center.x).abs() < 1e-12);
        assert!(right.x > c.center.x && (right.y - c.center.y).abs() < 1e-12);
    }

    #[test]
    fn bearing_turns_the_map_clockwise() {
        // Bearing 90: the east is at the top of the screen
        let mut c = camera();

        c.bearing = 90.0;

        let top = c.ground(&c.view(), 600.0, 0.0).unwrap();

        assert!(top.x > c.center.x && (top.y - c.center.y).abs() < 1e-12);
    }

    #[test]
    fn pitch_pushes_the_top_of_the_screen_further() {
        let mut c = camera();
        let flat = c.center.y - c.ground(&c.view(), 600.0, 0.0).unwrap().y;

        c.pitch = 60.0;

        let tilted = c.center.y - c.ground(&c.view(), 600.0, 0.0).unwrap().y;

        assert!(tilted > 2.0 * flat);
    }

    #[test]
    fn zoom_keeps_the_point_under_the_cursor() {
        for mut c in [camera(), globe(3.0)] {
            c.pitch = 30.0;

            let at = DVec2::new(800.0, 300.0);
            let before = c.ground(&c.view(), at.x, at.y).unwrap();

            c.zoom_at(0.3, at);

            let after = c.ground(&c.view(), at.x, at.y).unwrap();
            let pixels = (before - after).length() * c.view().world_size;

            assert!(pixels < 0.01, "globe {}: {pixels} pixels", c.globe);
        }
    }

    #[test]
    fn pan_moves_the_grabbed_point() {
        let mut c = camera();

        c.pitch = 45.0;

        let (from, to) = (DVec2::new(300.0, 500.0), DVec2::new(700.0, 350.0));
        let grabbed = c.ground(&c.view(), from.x, from.y).unwrap();

        c.pan(from, to);

        let now = c.ground(&c.view(), to.x, to.y).unwrap();

        assert!((grabbed - now).length() < 1e-11);
    }

    #[test]
    fn sphere_touches_the_plane_at_the_center() {
        let v = globe(3.0).view();

        assert!(v.sphere(v.center).length() < 1e-6);

        // One pixel east on the plane is one pixel east on the sphere
        let m = v.center + DVec2::new(1.0 / v.world_size, 0.0);
        let s = v.sphere(m);

        assert!((s.x - 1.0).abs() < 1e-3 && s.y.abs() < 1e-3, "{s}");
        assert!((v.sphere_to_mercator(s) - m).length() < 1e-12);
    }

    #[test]
    fn ground_at_an_altitude() {
        // A point 900 m up seen from a tilted camera standing over a 1000 m relief: back to it through its screen point
        for globe_on in [false, true] {
            let mut c = camera();

            c.globe = globe_on;
            c.zoom = if globe_on { 4.0 } else { 14.0 };
            c.pitch = 55.0;
            c.elevation = 1000.0;

            let view = c.view();
            let m = c.center + DVec2::new(0.6, -0.4) / view.world_size * 300.0;
            let base = view.position(m, 0.0);
            let up = if view.globe.factor >= 0.5 {
                (base - view.sphere_center()).normalize()
            } else {
                DVec3::Z
            };
            let p = base + up * 900.0 * view.pixels_per_metre_at(m);
            let clip = view.view_proj * p.extend(1.0);
            let (x, y) = (
                f64::midpoint(clip.x / clip.w, 1.0) * c.width,
                (1.0 - clip.y / clip.w) / 2.0 * c.height,
            );
            let found = c.ground_at(&view, x, y, 900.0).expect("on the ground");

            assert!((found - m).length() * view.world_size < 0.01, "{globe_on}: {found} {m}");
            assert!((Camera::altitude_of(&view, p) - 900.0).abs() < 0.01);

            // At the center's altitude instead, the ray meets the ground elsewhere (100 m off: visible at zoom 14)
            if !globe_on {
                let wrong = c.ground(&view, x, y).expect("on the ground");

                assert!((wrong - m).length() * view.world_size > 1.0);
            }
        }
    }

    #[test]
    fn grabbed_relief_stays_under_the_cursor() {
        // A slope rising 2000 m per 0.001 of Mercator y towards the north, the camera tilted over it
        let slope = |m: DVec2| Some(1000.0 + (0.3384 - m.y) * 2e6);
        let mut c = camera();

        c.pitch = 65.0;
        c.zoom = 13.5;
        c.elevation = slope(c.center).unwrap();

        let (from, to) = (DVec2::new(900.0, 250.0), DVec2::new(700.0, 330.0));
        // The relief under `from`: search the altitude where the ray meets the slope
        let view = c.view();
        let mut altitude = c.elevation;

        for _ in 0..50 {
            altitude = slope(c.ground_at(&view, from.x, from.y, altitude).unwrap()).unwrap();
        }

        let grabbed = c.ground_at(&view, from.x, from.y, altitude).unwrap();

        for k in 1..=10 {
            let a = from + (to - from) * f64::from(k - 1) / 10.0;
            let b = from + (to - from) * f64::from(k) / 10.0;

            c.pan_at(a, b, altitude);
            // Each frame brings the orbited point down to the ground under the new center, the eye staying
            c.settle_elevation(slope(c.center).unwrap());
        }

        let under = c.ground_at(&c.view(), to.x, to.y, altitude).unwrap();
        let error = (under - grabbed).length() * c.view().world_size;

        assert!(error < 0.05, "{error} px");
        // The settled center moves too: the next frames converge on the ground, still without moving the grabbed point
        for _ in 0..20 {
            c.settle_elevation(slope(c.center).unwrap());
        }
        assert!((c.elevation - slope(c.center).unwrap()).abs() < 0.01);

        let under = c.ground_at(&c.view(), to.x, to.y, altitude).unwrap();

        assert!((under - grabbed).length() * c.view().world_size < 0.05);
    }

    #[test]
    fn finer_relief_does_not_move_the_view() {
        let mut c = camera();

        c.pitch = 60.0;
        c.bearing = 30.0;
        c.zoom = 14.0;
        c.elevation = 800.0;

        let before = c.view();
        // A ground point 1000 m up, off the center: where it shows before and after the center's altitude changes
        let place = c.center + DVec2::new(150.0, -90.0) / before.world_size;
        let screen = |c: &Camera, view: &View| {
            let (at, _) = view
                .screen_point(place, 1000.0, 0.0, (c.width, c.height))
                .expect("in front of the camera");

            at
        };
        let a = screen(&c, &before);

        c.settle_elevation(950.0);

        let after = c.view();
        let b = screen(&c, &after);

        assert!((a - b).length() < 0.01, "{a} {b}");
        assert!((c.elevation - 950.0).abs() < 1e-9);
    }

    #[test]
    fn picking_meets_the_blended_globe_as_drawn() {
        // Halfway between the sphere and the plane, looking down or tilted: a screen point, the ground found under
        // it, and where that ground is drawn again; the altitude of a point above it found back
        for (zoom, pitch) in [(6.0, 0.0), (7.5, 55.0), (8.0, 64.0), (9.0, 70.0)] {
            let mut c = globe(zoom);

            c.max_pitch = PITCH_LIMIT;
            c.width = 1600.0;
            c.height = 900.0;
            c.center = mercator(2.0, 45.0);
            c.pitch = pitch;
            c.bearing = 30.0;

            let view = c.view();
            let f = view.globe.factor;

            assert!(f > 0.05 && f < 0.95, "zoom {zoom} pitch {pitch}: {f}");

            for altitude in [0.0, 2000.0] {
                for (x, y) in [
                    (800.0, 450.0),
                    (20.0, 880.0),
                    (1580.0, 20.0),
                    (800.0, 60.0),
                    (300.0, 300.0),
                ] {
                    let Some(m) = c.ground_at(&view, x, y, altitude) else {
                        // Over the horizon: the ray stays above the surface
                        let (a, b) = c.ray(&view, x, y);
                        let lowest = (0..=1000)
                            .map(|k| Camera::altitude_of(&view, a + (b - a) * f64::from(k) / 1000.0))
                            .fold(f64::INFINITY, f64::min);

                        assert!(lowest > altitude, "zoom {zoom} pitch {pitch} at ({x}, {y}): missed");
                        continue;
                    };
                    let per_metre = view.pixels_per_metre_at(m);
                    let p = view.surface(m, altitude * per_metre);
                    let clip = view.view_proj * p.extend(1.0);
                    let screen = DVec2::new(
                        (clip.x / clip.w + 1.0) * c.width / 2.0,
                        (1.0 - clip.y / clip.w) * c.height / 2.0,
                    );
                    let error = (screen - DVec2::new(x, y)).length();

                    assert!(error < 0.05, "zoom {zoom} pitch {pitch} at ({x}, {y}): {error} px");

                    let found = Camera::altitude_of(&view, view.surface(m, (altitude + 500.0) * per_metre));

                    // Within a hundredth of a pixel
                    assert!((found - altitude - 500.0).abs() * per_metre < 0.01, "{found} m");
                }
            }
        }
    }

    #[test]
    fn finer_relief_does_not_move_a_tilted_globe() {
        // Over the Alps at zoom 8.5, pitch 70: still partly a sphere, the relief tens of pixels tall
        for (zoom, pitch) in [(8.5, 70.0), (6.0, 50.0), (4.0, 0.0)] {
            let mut c = globe(zoom);

            c.max_pitch = PITCH_LIMIT;
            c.center = mercator(7.0, 46.0);
            c.pitch = pitch;
            c.bearing = 20.0;
            c.elevation = 1500.0;
            assert!(c.view().globe.factor > 0.0);

            // Ground points on the datum, near the center and towards the top of the view
            let points: Vec<DVec2> = [(0.0, 0.0), (120.0, -60.0), (-80.0, -300.0)]
                .iter()
                .map(|&(x, y)| c.center + DVec2::new(x, y) / c.view().world_size)
                .collect();
            let screen = |c: &Camera| -> Vec<DVec2> {
                let view = c.view();

                points
                    .iter()
                    .map(|&m| {
                        let clip = view.view_proj * view.position(m, 0.0).extend(1.0);

                        DVec2::new(clip.x / clip.w, clip.y / clip.w) * c.width
                    })
                    .collect()
            };
            let a = screen(&c);

            c.settle_elevation(1800.0);

            let b = screen(&c);
            let moved = a.iter().zip(&b).map(|(a, b)| (*a - *b).length()).fold(0.0, f64::max);

            assert!(moved < 0.5, "zoom {zoom} pitch {pitch}: {moved} px");
            assert!((c.elevation - 1800.0).abs() < 1e-9);
        }
    }

    #[test]
    fn far_side_of_the_globe_is_hidden() {
        let v = globe(1.0).view();
        let antipode = DVec2::new((v.center.x + 0.5).rem_euclid(1.0), 1.0 - v.center.y);

        assert!(v.faces_camera(v.sphere(v.center)));
        assert!(!v.faces_camera(v.sphere(antipode)));

        // Spheres: the antipode hidden, the center and a huge sphere around the antipode not
        let k = v.globe.radius / v.body.radius;

        assert!(v.behind_horizon(v.sphere(antipode), 1000.0 * k));
        assert!(!v.behind_horizon(v.sphere(v.center), 1000.0 * k));
        assert!(!v.behind_horizon(v.sphere(antipode), 8e6 * k));

        // The ECEF position without the matrix is the matrix's origin
        let p = geodesy::to_ecef(3.06, 50.63, 120.0);

        assert!((v.ecef(p) - v.ecef_matrix(p).w_axis.truncate()).length() < 1e-9);
    }

    #[test]
    fn deep_ground_of_the_body_is_not_hidden() {
        // A point 5 km under the sphere, where its horizon passes: inside the globe shrunk by 1 km, hidden; Mars's
        // ground goes 8 km deep (Hellas), its globe is shrunk by as much and the point shows
        let mut c = globe(1.5);

        c.body = Body::MARS;

        let deep = |c: &Camera| {
            let v = c.view();
            let (center, r) = (v.sphere_center(), v.globe.radius);
            let to_eye = v.eye - center;
            let d = to_eye.length();
            let u = to_eye / d;
            let w = u.cross(DVec3::X).normalize();
            let a = (r / d).acos();
            let p = center + (u * a.cos() + w * a.sin()) * r * (1.0 - 5e3 / v.body.radius);

            v.behind_horizon(p, 1e-6)
        };

        assert!(!deep(&c));
        c.body.relief.0 = -200.0;
        assert!(deep(&c));
    }

    #[test]
    fn globe_blends_into_the_plane() {
        assert!((globe(4.0).view().globe.factor - 1.0).abs() < 1e-12);
        assert!(globe(7.5).view().globe.factor.abs() < 1e-12);
        assert!(camera().view().globe.factor.abs() < 1e-12);
    }

    #[test]
    fn a_tilted_globe_stays_a_sphere_longer() {
        let tilted = |zoom: f64, pitch: f64| {
            let mut c = globe(zoom);

            c.max_pitch = PITCH_LIMIT;
            c.pitch = pitch;

            c.view().globe.factor
        };

        // Looking down, as before; Olympus Mons from the south at zoom 6.3, pitch 66: a sphere to its horizon
        assert!((tilted(6.0, 0.0) - 0.5).abs() < 1e-12);
        assert!((tilted(6.3, 66.0) - 1.0).abs() < 1e-12);
        // Never past zoom 10, whatever the tilt
        assert!(tilted(10.0, 85.0).abs() < 1e-12);
        assert!(tilted(9.5, 85.0) > 0.0);

        // The blend grows with the tilt
        let factors: Vec<f64> = (0..=85).step_by(5).map(|p| tilted(8.0, f64::from(p))).collect();

        assert!(factors.windows(2).all(|w| w[0] <= w[1]), "{factors:?}");
        assert!(tilted(7.0, 30.0) < tilted(7.0, 50.0));

        // In fine steps, through the top edge reaching the horizon: no jump, no NaN
        let fine: Vec<f64> = (0..=1700).map(|p| tilted(8.0, f64::from(p) * 0.05)).collect();

        assert!(fine.iter().all(|f| f.is_finite()));
        assert!(fine.windows(2).all(|w| w[0] <= w[1] && w[1] - w[0] < 0.05), "{fine:?}");
    }

    #[test]
    fn dragging_the_globe_keeps_its_size() {
        // From France towards the north pole and back: the globe turns, its radius on screen stays the same
        let mut c = globe(2.5);
        let radius = c.view().globe.radius;

        for _ in 0..10 {
            c.pan(DVec2::new(600.0, 300.0), DVec2::new(600.0, 420.0));
        }
        assert!(lon_lat(c.center).y > 60.0, "{}", lon_lat(c.center).y);
        assert!((c.view().globe.radius / radius - 1.0).abs() < 1e-9);
        for _ in 0..20 {
            c.pan(DVec2::new(600.0, 420.0), DVec2::new(600.0, 300.0));
        }
        assert!(lon_lat(c.center).y < 30.0, "{}", lon_lat(c.center).y);
        assert!((c.view().globe.radius / radius - 1.0).abs() < 1e-9);
    }

    #[test]
    fn dragging_the_globe_follows_the_cursor() {
        let mut c = globe(2.5);
        let (from, to) = (DVec2::new(600.0, 300.0), DVec2::new(640.0, 360.0));
        let grabbed = lon_lat(c.ground(&c.view(), from.x, from.y).unwrap());

        c.pan(from, to);

        let now = lon_lat(c.ground(&c.view(), to.x, to.y).unwrap());

        assert!((grabbed - now).length() < 1e-6, "{grabbed} → {now}");
    }

    #[test]
    fn ecef_points_land_where_the_basemap_puts_them() {
        // A ground point 300 m east of the center, through the ECEF map, lands where the Mercator plane has it
        for body in [Body::EARTH, Body::MOON, Body::MARS] {
            for globe_zoom in [None, Some(3.0), Some(6.0)] {
                let mut c = camera();

                c.body = body;
                if let Some(z) = globe_zoom {
                    c.globe = true;
                    c.zoom = z;
                }

                let v = c.view();
                let center = lon_lat(c.center);
                let anchor = body.to_ecef(center.x, center.y, 0.0);

                assert!(v.ecef(anchor).length() < 1e-6, "anchor at the center");

                // Degrees of longitude for 300 m along the parallel
                let lon = center.x + 300.0 / (body.circumference() / 360.0 * center.y.to_radians().cos());
                let east = body.to_ecef(lon, center.y, 0.0);
                let through_matrix = v.ecef_matrix(anchor).transform_point3(east - anchor);
                let direct = v.position(mercator(lon, center.y), 0.0);
                let scale = v.pixels_per_metre(center.y) * 300.0;

                assert!(
                    (through_matrix - direct).length() < 0.02 * scale + 0.01,
                    "{body:?} {globe_zoom:?}: {through_matrix} vs {direct}"
                );

                // Up is up, scaled like the ground
                let high = v.ecef(body.to_ecef(center.x, center.y, 100.0));

                assert!(
                    (high.z - 100.0 * v.pixels_per_metre(center.y)).abs() < 1e-3 * high.z.abs().max(1.0),
                    "{body:?}: {high}"
                );
            }
        }
    }

    #[test]
    fn a_model_in_a_polar_grid_is_as_large_as_the_ground_under_it() {
        // `proj -S EPSG:3413` at 45° W 60° N: a scale factor of 1.03943 both ways, 2 349 829 m from the pole on each
        // axis at 0° E
        for lon in [-45.0, 0.0] {
            let mut c = Camera::new(lon, 60.0, 12.0);

            (c.width, c.height) = (1200.0, 800.0);
            c.plane = Projection::from_epsg(3413);

            let view = c.view();
            let frame = view.enu_matrix(DVec3::new(lon, 60.0, 0.0));

            for axis in [frame.x_axis, frame.y_axis] {
                let stretch = axis.truncate().length() / view.pixels_per_metre(60.0);

                assert!((stretch - 1.039_43).abs() < 1e-5, "{stretch}");
            }
        }
    }

    #[test]
    fn enu_frames_on_the_plane() {
        // At the center, on the ground: the origin of the local frame, east right, north up the screen (y south), the
        // scale of Web Mercator at that latitude
        let v = camera().view();
        let (lon, lat) = (2.424_573, 48.845_726);
        let m = v.enu_matrix(DVec3::new(lon, lat, 0.0));
        let k = 512.0 * 2f64.powi(14) / (2.0 * PI * 6_378_137.0 * lat.to_radians().cos());
        let expected = DMat4::from_cols(
            DVec4::new(k, 0.0, 0.0, 0.0),
            DVec4::new(0.0, -k, 0.0, 0.0),
            DVec4::new(0.0, 0.0, k, 0.0),
            DVec4::W,
        );

        assert!(m.abs_diff_eq(expected, 1e-9), "{m}");
        assert!((k - 0.317_9).abs() < 1e-3, "{k}");

        // 1 km north and 50 m up: where the Mercator plane puts that point, within the change of scale over 1 km
        let north = lat + 1000.0 / 111_210.0;
        let through = v
            .enu_matrix(DVec3::new(lon, lat, 50.0))
            .transform_point3(DVec3::new(0.0, 1000.0, 0.0));
        let direct = v.position(mercator(lon, north), 0.0) + DVec3::Z * 50.0 * k;

        assert!(
            (through - direct).length() < 0.002 * 1000.0 * k,
            "{through} vs {direct}"
        );

        // A point of another copy of the world is drawn on the one nearest to the center
        let wrapped = v.enu_matrix(DVec3::new(lon + 360.0, lat, 0.0));

        assert!(wrapped.w_axis.truncate().length() < 1e-6);
    }

    #[test]
    fn enu_frames_on_the_globe() {
        let v = globe(3.0).view();
        let k = v.globe.radius / v.body.radius;

        for (lon, lat) in [(2.424_573, 48.845_726), (30.0, 10.0), (-20.0, 60.0)] {
            let m = v.enu_matrix(DVec3::new(lon, lat, 500.0));
            let (e, n, u) = (m.x_axis.truncate(), m.y_axis.truncate(), m.z_axis.truncate());

            // A rigid frame scaled to the sphere: orthogonal axes of k pixels per metre, east × north = up once the
            // local frame's y (south) is flipped back, as the view does
            for axis in [e, n, u] {
                assert!((axis.length() / k - 1.0).abs() < 1e-9);
            }
            assert!(e.dot(n).abs() < 1e-9 * k * k && e.dot(u).abs() < 1e-9 * k * k);
            assert!((e.cross(n) / k + u).length() < 1e-9 * k);

            // Up is the sphere's radius there, the origin 500 m above the ground point
            let ground = v.sphere(mercator(lon, lat));
            let radial = (ground - v.sphere_center()).normalize();

            assert!((u / k - radial).length() < 1e-9, "{lon} {lat}");
            assert!((m.w_axis.truncate() - (ground + radial * 500.0 * k)).length() < 1e-6);

            // North points to the pole: towards +z of the body
            let pole = v.sphere(mercator(lon, 85.0));

            assert!(n.dot(pole - ground) > 0.0);
            // The origin is `geodetic`'s
            assert!((m.w_axis.truncate() - v.geodetic(DVec3::new(lon, lat, 500.0))).length() < 1e-6);
        }
    }

    #[test]
    fn enu_frames_stay_exact_in_f32() {
        // At zoom 22, the model-view-projection of a point 10 m east of the center, made in f64 and handed over in
        // f32 (as the custom layers get it), puts the point where f64 does, to a hundredth of a pixel
        let mut c = camera();

        c.zoom = 22.0;
        c.pitch = 60.0;

        let v = c.view();
        let at = DVec3::new(2.424_573 + 0.000_1, 48.845_726, 2.0);
        let mvp = v.view_proj * v.enu_matrix(at);
        let f32_mvp = mvp.as_mat4();
        let local = DVec3::new(3.0, -2.0, 1.5);
        let exact = mvp.project_point3(local);
        let rounded = f32_mvp.project_point3(local.as_vec3()).as_dvec3();
        let pixels = (exact - rounded).truncate() * DVec2::new(c.width, c.height) / 2.0;

        assert!(pixels.length() < 0.01, "{pixels}");
    }

    #[test]
    fn metres_follow_the_body() {
        // A zoom level is the same Web Mercator pyramid on any body: its pixels hold fewer metres of a smaller one
        for globe_on in [false, true] {
            let mut earth = camera();

            earth.globe = globe_on;
            earth.zoom = if globe_on { 3.0 } else { 14.0 };

            let mut moon = earth.clone();

            moon.body = Body::MOON;

            let (e, m) = (earth.view(), moon.view());
            let lat = lon_lat(earth.center).y;
            // The Earth's scale as before: Web Mercator's on the plane, the sphere's on the globe
            let expected = if globe_on {
                e.globe.radius / 6_378_137.0
            } else {
                e.world_size / (2.0 * PI * 6_378_137.0 * lat.to_radians().cos())
            };

            assert!((e.pixels_per_metre(lat) / expected - 1.0).abs() < 1e-12);
            assert!((e.vertical / expected - 1.0).abs() < 1e-12);

            // The Moon's, its radius over the Earth's larger; the globe itself the same size on screen
            let ratio = 6_378_137.0 / 1_737_400.0;

            assert!((m.pixels_per_metre(lat) / e.pixels_per_metre(lat) / ratio - 1.0).abs() < 1e-12);
            assert!((m.vertical / e.vertical / ratio - 1.0).abs() < 1e-12);
            assert!((m.globe.radius - e.globe.radius).abs() < 1e-9);
            assert_eq!(m.view_proj, e.view_proj);
        }

        // A camera over the relief stands the same number of metres higher: more pixels on the Moon
        let mut c = camera();

        c.elevation = 1000.0;

        let earth = c.view().lift;

        c.body = Body::MOON;
        assert!((c.view().lift / earth - 6_378_137.0 / 1_737_400.0).abs() < 1e-9);
    }

    #[test]
    fn whole_globe_fits_at_zoom_zero() {
        // Above the globe, the ground is missing
        let c = globe(0.0);
        let v = c.view();

        assert!(c.ground(&v, 600.0, 400.0).is_some());
        assert!(c.ground(&v, 5.0, 5.0).is_none());
    }

    #[test]
    fn pitch_past_the_horizon_keeps_a_finite_far_plane() {
        let mut c = camera();

        c.pitch = 80.0;
        c.clamp();
        assert_eq!(c.pitch, MAX_PITCH, "the default limit holds");
        c.max_pitch = 90.0;
        c.pitch = 89.0;
        c.clamp();
        assert_eq!(c.pitch, PITCH_LIMIT, "never past the hard limit");

        let view = c.view();

        assert!(view.far.is_finite() && view.far <= view.center_distance * FAR_LIMIT * 1.0001);
        // The top of the screen looks above the horizon: no ground there
        assert!(c.ground(&view, 600.0, 0.0).is_none());
        assert!(c.ground(&view, 600.0, 799.0).is_some());
    }

    #[test]
    fn limits_from_the_page_never_panic() {
        let mut c = camera();

        // A minimum above the maximum: put in order
        c.set_zoom_range(15.0, 14.0);
        assert_eq!((c.min_zoom, c.max_zoom), (14.0, 15.0));
        assert!((14.0..=15.0).contains(&c.zoom));
        // A bound that is not a number is left as it was
        c.set_zoom_range(3.0, f64::NAN);
        assert_eq!((c.min_zoom, c.max_zoom), (3.0, 15.0));
        c.set_zoom_range(f64::NEG_INFINITY, 18.0);
        assert_eq!((c.min_zoom, c.max_zoom), (3.0, 18.0));
        c.set_max_pitch(f64::NAN);
        assert_eq!(c.max_pitch, MAX_PITCH);
        c.set_max_pitch(200.0);
        assert_eq!(c.max_pitch, PITCH_LIMIT);
        c.set_max_pitch(-5.0);
        assert_eq!(c.max_pitch, 0.0);
        // Fields set directly, out of order or not numbers: clamp still holds
        c.min_zoom = 10.0;
        c.max_zoom = 2.0;
        c.max_pitch = f64::NAN;
        c.zoom = f64::NAN;
        c.pitch = f64::INFINITY;
        c.bearing = f64::NAN;
        c.center = DVec2::new(f64::NAN, f64::INFINITY);
        c.clamp();
        assert!(c.zoom.is_finite() && c.pitch.is_finite() && c.bearing.is_finite());
        assert!(c.center.is_finite());
        c.globe = true;
        c.min_zoom = f64::NAN;
        c.clamp();
        assert!(c.zoom.is_finite());
    }

    #[test]
    fn a_view_not_a_number_keeps_the_camera() {
        let mut c = camera();
        let before = c.clone();

        c.set_view(f64::NAN, 10.0, f64::NAN, f64::INFINITY, f64::NAN);
        assert_eq!(c.center, before.center);
        assert_eq!(
            (c.zoom, c.pitch, c.bearing),
            (before.zoom, before.pitch, before.bearing)
        );
        c.set_view(10.0, 20.0, 5.0, 30.0, 90.0);
        assert!((lon_lat(c.center) - DVec2::new(10.0, 20.0)).length() < 1e-9);
        assert_eq!((c.zoom, c.pitch, c.bearing), (5.0, 30.0, 90.0));
        assert!(c.view().view_proj.is_finite());
    }

    #[test]
    fn turning_around_a_point_keeps_it_on_screen() {
        // A roof 60 m up, off the center of a tilted camera over ground at 35 m: turned and tilted around, it stays put
        let screen = |c: &Camera, m: DVec2, altitude: f64| {
            let (at, _) = c
                .view()
                .screen_point(m, altitude, 0.0, (c.width, c.height))
                .expect("in front of the camera");

            at
        };
        let mut c = camera();

        c.zoom = 17.0;
        c.pitch = 50.0;
        c.bearing = 20.0;
        c.elevation = 35.0;

        let roof = c.ground_at(&c.view(), 820.0, 300.0, 95.0).expect("on the ground");
        let before = screen(&c, roof, 95.0);

        for (bearing, pitch) in [(15.0, 0.0), (0.0, 10.0), (-40.0, -25.0), (7.0, 4.0)] {
            c.rotate_around(roof, 95.0, bearing, pitch);
            assert!((screen(&c, roof, 95.0) - before).length() < 0.01, "{bearing} {pitch}");
        }
        assert!((c.bearing - 2.0).abs() < 1e-9 && (c.pitch - 39.0).abs() < 1e-9);
        // The center brought back to the ground (the eye staying): the roof still where it was
        for _ in 0..20 {
            c.settle_elevation(35.0);
        }
        assert!((c.elevation - 35.0).abs() < 1e-9);
        assert!((screen(&c, roof, 95.0) - before).length() < 0.01);
    }

    /// The screen points (CSS pixels) of a box's corners seen by a camera, None for one out of sight
    fn corners_on_screen(c: &Camera, fit: FitBox) -> Vec<Option<DVec2>> {
        let view = c.view();
        let (min, max) = (mercator(fit.west, fit.north), mercator(fit.east, fit.south));

        [min.x, max.x]
            .into_iter()
            .flat_map(|x| [min.y, max.y].map(|y| DVec2::new(x, y)))
            .flat_map(|m| [fit.bottom, fit.top].map(|h| (m, h)))
            .map(|(m, h)| view.screen_point(m, h, 0.0, (c.width, c.height)).map(|(at, _)| at))
            .collect()
    }

    #[test]
    fn a_tall_box_over_a_whole_country_is_framed_with_its_top() {
        // France under 200 km of air: the top of its north, by the scale there, still within the padding
        let fit = FitBox {
            west: -5.0,
            south: 42.0,
            east: 8.0,
            north: 51.0,
            bottom: 0.0,
            top: 200_000.0,
        };
        let mut c = Camera::new(2.0, 46.0, 5.0);

        (c.width, c.height) = (1200.0, 800.0);

        let framed = c.fitted(fit, [20.0; 4], 0.0, 0.0, 0.0).expect("a box");
        // How far the nearest corner is from the padding: none past it, one on it
        let nearest = corners_on_screen(&framed, fit)
            .into_iter()
            .map(|at| at.expect("in front of the camera"))
            .flat_map(|at| [at.x - 20.0, 1180.0 - at.x, at.y - 20.0, 780.0 - at.y])
            .fold(f64::INFINITY, f64::min);

        assert!((0.0..0.1).contains(&nearest), "{nearest} px");
    }

    #[test]
    fn a_box_framed_fills_the_viewport_less_its_padding() {
        // A block of Paris, framed from above then tilted and turned
        let fit = FitBox {
            west: 2.33,
            south: 48.85,
            east: 2.34,
            north: 48.855,
            bottom: 30.0,
            top: 30.0,
        };
        let c = camera();
        let padding = [40.0; 4];

        for (pitch, bearing) in [(0.0, 0.0), (60.0, 0.0), (45.0, 120.0)] {
            let fitted = c.fitted(fit, padding, pitch, bearing, 30.0).expect("a box");
            let points: Vec<DVec2> = corners_on_screen(&fitted, fit)
                .into_iter()
                .map(|p| p.expect("in sight"))
                .collect();
            let (lo, hi) = points
                .iter()
                .fold((DVec2::INFINITY, DVec2::NEG_INFINITY), |(lo, hi), p| {
                    (lo.min(*p), hi.max(*p))
                });

            assert!((fitted.pitch - pitch).abs() < 1e-9 && (fitted.bearing - bearing).abs() < 1e-9);
            // All inside, and one side touching the padding (as close as it fits)
            assert!(
                lo.x >= 39.9 && lo.y >= 39.9 && hi.x <= c.width - 39.9 && hi.y <= c.height - 39.9,
                "{lo} {hi}"
            );
            let margins = [lo.x - 40.0, lo.y - 40.0, c.width - 40.0 - hi.x, c.height - 40.0 - hi.y];

            assert!(margins.iter().any(|m| *m < 2.0), "{margins:?} at pitch {pitch}");
        }
    }

    #[test]
    fn a_box_in_space_is_framed_from_farther_than_its_footprint() {
        let ground = FitBox {
            west: 2.33,
            south: 48.85,
            east: 2.331,
            north: 48.8505,
            bottom: 0.0,
            top: 0.0,
        };
        // A tower on the same footprint, 300 m high, seen tilted
        let tower = FitBox { top: 300.0, ..ground };
        let c = camera();
        let flat = c.fitted(ground, [20.0; 4], 60.0, 0.0, 0.0).expect("a box");
        let tall = c.fitted(tower, [20.0; 4], 60.0, 0.0, 0.0).expect("a box");

        assert!(tall.zoom < flat.zoom - 0.5, "{} {}", tall.zoom, flat.zoom);
        // Turned around the ground under it, as it will be once set
        assert!(tall.elevation.abs() < 1e-9);

        // Its eight corners inside the viewport less the padding, one of them against it (as close as it fits)
        let margins: Vec<f64> = corners_on_screen(&tall, tower)
            .into_iter()
            .map(|p| p.expect("in sight"))
            .map(|p| p.x.min(p.y).min(c.width - p.x).min(c.height - p.y))
            .collect();
        let nearest = margins.iter().copied().fold(f64::INFINITY, f64::min);

        assert_eq!(margins.len(), 8);
        assert!((nearest - 20.0).abs() < 0.1, "{margins:?}");
    }

    #[test]
    fn not_a_box_is_not_framed() {
        let c = camera();
        let fit = FitBox {
            west: 3.0,
            south: 48.0,
            east: 2.0,
            north: 49.0,
            bottom: 0.0,
            top: 0.0,
        };

        assert!(c.fitted(fit, [0.0; 4], 0.0, 0.0, 0.0).is_none());
        assert!(
            c.fitted(FitBox { west: f64::NAN, ..fit }, [0.0; 4], 0.0, 0.0, 0.0)
                .is_none()
        );
    }

    #[test]
    fn the_plane_draws_the_next_worlds_where_the_view_reaches_them() {
        // Zoomed in: the world around the center alone
        assert_eq!(camera().view().copies(), Vec::<f64>::new());

        // The whole world narrower than the screen (2400 px across, the world 512): a copy each side, and the next ones
        let mut c = Camera::new(-170.0, 0.0, 0.0);

        c.width = 2400.0;
        c.height = 800.0;

        let view = c.view();

        assert_eq!(view.copies(), [-1.0, 1.0, -2.0, 2.0]);

        // A copy draws what the view draws a world east: the point at the center shows a world to its right
        let copy = view.copy(1.0);
        let at = |v: &View, p: DVec3| {
            let clip = v.view_proj * DVec4::new(p.x, p.y, p.z, 1.0);

            f64::midpoint(clip.x / clip.w, 1.0) * c.width
        };

        assert!((at(&copy, DVec3::ZERO) - at(&view, DVec3::ZERO) - view.world_size).abs() < 1e-6);
        assert!((copy.eye.x - (view.eye.x - view.world_size)).abs() < 1e-6);

        // On the globe, none
        assert_eq!(globe(0.5).view().copies(), Vec::<f64>::new());

        // Tilted to the horizon a few levels in, none: the ground past a quarter of a world is a few rows of pixels
        // there, and each copy draws the ground and the layers again
        let mut tilted = Camera::new(2.35, 48.85, 6.0);

        tilted.width = 1280.0;
        tilted.height = 800.0;
        tilted.max_pitch = 85.0;
        tilted.pitch = 85.0;
        assert_eq!(tilted.view().copies(), Vec::<f64>::new());
    }

    #[test]
    fn an_orthographic_view_keeps_the_scale_of_the_center_everywhere() {
        let mut c = camera();

        c.pitch = 60.0;
        c.bearing = 30.0;

        let perspective = c.view();

        c.orthographic = true;

        let view = c.view();

        assert!(view.orthographic && !perspective.orthographic);
        // The center's scale: a point beside the center as far on screen in both
        let screen = |v: &View, p: DVec3| {
            let clip = v.view_proj * DVec4::new(p.x, p.y, p.z, 1.0);

            DVec2::new(clip.x / clip.w, clip.y / clip.w) * DVec2::new(c.width, c.height) / 2.0
        };
        let beside = DVec3::new(1.0, 0.0, 0.0);

        assert!((screen(&view, beside).length() - screen(&perspective, beside).length()).abs() < 1e-3);
        // Parallel rays: the same direction through any screen point, unlike the perspective's
        let direction = |v: &View, x: f64, y: f64| {
            let (a, b) = c.ray(v, x, y);

            (b - a).normalize()
        };

        assert!(direction(&view, 0.0, 0.0).distance(direction(&view, c.width, c.height)) < 1e-9);
        assert!(direction(&perspective, 0.0, 0.0).distance(direction(&perspective, c.width, c.height)) > 0.1);
        // The ground under a screen point still found
        assert!(c.ground_at(&view, 100.0, 700.0, 0.0).is_some());

        // On the globe, the perspective
        let mut g = globe(3.0);

        g.orthographic = true;
        assert!(!g.view().orthographic);
    }

    #[test]
    fn a_conic_view_places_the_ground_and_finds_it_again() {
        let mut c = Camera::new(2.35, 48.85, 15.0);

        c.width = 1024.0;
        c.height = 640.0;
        c.globe = true;
        c.plane = Projection::from_epsg(2154);
        c.clamp();

        let view = c.view();

        // Flat, whatever the globe asked
        assert!(view.globe.factor <= 0.0);
        assert_eq!(view.copies(), Vec::<f64>::new());
        // The center at the origin, a point and back
        assert!(view.position(c.center, 0.0).length() < 1e-6);

        let m = mercator(2.36, 48.86);
        let p = view.position(m, 0.0);

        assert!((view.plane_mercator(DVec2::new(p.x, p.y)) - m).length() < 1e-12);
        // The ground under the screen's center is the center, and under another pixel the point placed there
        let under = c.ground(&view, 512.0, 320.0).unwrap();

        assert!((under - c.center).length() < 1e-9, "{under}");
        // A zoom level the metres per pixel of Web Mercator at 46.5°, wherever the view goes
        let k = view.pixels_per_metre(48.85);

        c.center = mercator(5.0, 44.0);
        assert!((c.view().pixels_per_metre(44.0) - k).abs() < 1e-12);
        // Not past the cone's zoom floor
        c.zoom = 0.0;
        c.clamp();
        assert!(c.zoom >= 3.0);
    }

    #[test]
    fn a_transverse_view_places_the_ground_and_finds_it_again() {
        // Guadeloupe in the Antilles' grid (UTM 20 N)
        let mut c = Camera::new(-61.53, 16.24, 15.0);

        c.width = 1024.0;
        c.height = 640.0;
        c.globe = true;
        c.plane = Projection::from_epsg(5490);
        c.clamp();

        let view = c.view();

        assert!(view.globe.factor <= 0.0);
        assert!(view.position(c.center, 0.0).length() < 1e-6);

        let m = mercator(-61.52, 16.25);
        let p = view.position(m, 0.0);

        assert!((view.plane_mercator(DVec2::new(p.x, p.y)) - m).length() < 1e-12);

        let under = c.ground(&view, 512.0, 320.0).unwrap();

        assert!((under - c.center).length() < 1e-9, "{under}");
        // A zoom level the metres per pixel of Web Mercator at the equator, wherever the view goes
        let k = view.pixels_per_metre(16.24);

        c.center = mercator(-61.0, 14.6);
        assert!((c.view().pixels_per_metre(14.6) - k).abs() < 1e-12);
        // Not past the series' zoom floor
        c.zoom = 0.0;
        c.clamp();
        assert!(c.zoom >= 5.0);
    }

    /// Whether the ground point `m` at `altitude` (metres) lies between the planes of `view`
    fn between_the_planes(view: &View, m: DVec2, altitude: f64) -> bool {
        let clip = view.view_proj * (view.position(m, 0.0) + DVec3::Z * altitude * view.vertical).extend(1.0);

        -clip.w <= clip.z && clip.z <= clip.w
    }

    #[test]
    fn the_valley_under_a_summit_is_not_cut_by_the_far_plane() {
        // The Aiguille du Midi (3842 m), the valley 2 km away at 1100 m
        for pitch in [0.0, 45.0, 70.0] {
            let mut c = Camera::new(6.887, 45.879, 14.0);

            (c.width, c.height) = (1600.0, 900.0);
            (c.pitch, c.elevation) = (pitch, 3842.0);

            let view = c.view();
            let valley = c.center - DVec2::new(0.0, 2000.0 * view.vertical / view.world_size);

            assert!(between_the_planes(&view, valley, 1100.0), "pitch {pitch}");
            // The near plane where it was: the depth's precision with it
            assert!((view.near - 18.0).abs() < 1e-9);
            assert!(view.far <= view.center_distance * FAR_LIMIT * VALLEY_MARGIN);
        }
    }

    #[test]
    fn low_ground_keeps_its_far_plane() {
        // Paris: the sea's level some tens of metres under the center changes nothing
        let mut c = camera();
        let flat = c.view().far;

        c.elevation = 35.0;
        assert!((c.view().far / flat - VALLEY_MARGIN).abs() < 1e-9);
    }

    #[test]
    fn a_basin_of_another_body_is_not_cut_by_the_far_plane() {
        // Mars has ground 8 km under its datum: a center at 1000 m does not take the datum for the lowest
        let mut c = Camera::new(70.0, -30.0, 12.0);

        (c.width, c.height) = (1200.0, 800.0);
        (c.body, c.elevation) = (Body::MARS, 1000.0);
        assert!(between_the_planes(&c.view(), c.center, -8000.0));
    }

    #[test]
    fn exaggerated_relief_is_cut_neither_by_the_far_plane_nor_by_that_of_parallel_rays() {
        // A canyon of Mars twice as deep: its rim at 4000 m, its floor at -5000 m
        let mut c = Camera::new(-70.0, -10.0, 12.0);

        (c.width, c.height, c.body) = (1200.0, 800.0, Body::MARS);
        (c.elevation, c.exaggeration) = (2.0 * 4000.0, 2.0);
        assert!(between_the_planes(&c.view(), c.center, 2.0 * -5000.0));

        // The body's highest ground, seen close through parallel rays
        c.orthographic = true;
        (c.zoom, c.elevation) = (15.0, 0.0);
        assert!(between_the_planes(&c.view(), c.center, 2.0 * 21_000.0));
    }

    #[test]
    fn parallel_rays_cut_neither_the_bottom_of_the_screen_nor_a_tower() {
        for pitch in [0.0, 60.0, 80.0] {
            let mut c = camera();

            c.orthographic = true;
            c.max_pitch = PITCH_LIMIT;
            (c.pitch, c.zoom) = (pitch, 20.0);

            let view = c.view();

            for (x, y) in [(0.0, 800.0), (1200.0, 800.0), (600.0, 400.0), (0.0, 0.0), (1200.0, 0.0)] {
                let ground = c.ground(&view, x, y).expect("parallel rays meet the plane");

                assert!(between_the_planes(&view, ground, 0.0), "pitch {pitch} at ({x}, {y})");
            }
            assert!(between_the_planes(&view, c.center, 300.0), "a tower at pitch {pitch}");
            // What is pulled towards the eye is pulled by the same share of the center's distance as in perspective
            let pulled = view.depth_bias() * (view.far - view.near);

            assert!((pulled / view.center_distance - 1.0).abs() < 1e-9);
        }
    }

    /// The eye's ground point and altitude (metres)
    fn eye_of(c: &Camera) -> (DVec2, f64) {
        let view = c.view();

        Camera::stand(&view, view.eye)
    }

    /// The least height of the eye above the ground for a clearance of `clearance` metres: never under the near plane
    fn margin_of(c: &Camera, clearance: f64) -> f64 {
        let view = c.view();

        clearance.max(view.near / view.vertical)
    }

    #[test]
    fn an_eye_above_the_ground_is_left_alone() {
        let mut c = camera();

        c.pitch = 60.0;

        let before = c.clone();

        assert!(!c.keep_eye_above(2.0, |_| Some(0.0)));
        assert!(!c.keep_eye_above(2.0, |_| None));
        assert_eq!((c.pitch, c.zoom, c.center), (before.pitch, before.zoom, before.center));
    }

    #[test]
    fn a_hill_behind_the_center_lowers_the_pitch() {
        let mut c = camera();

        c.zoom = 17.0;
        c.pitch = 80.0;
        c.bearing = 30.0;

        let (eye, altitude) = eye_of(&c);
        let center = c.center;
        // A hill rising towards the eye, its top above it: the ground at a point, by its distance from the center
        let reach = (eye - center).length();
        let top = altitude + 50.0;
        let ground = move |m: DVec2| Some(top * ((m - center).length() / reach).min(1.0));
        let (zoom, bearing) = (c.zoom, c.bearing);

        assert!(c.keep_eye_above(2.0, ground));
        assert!(c.pitch < 80.0 && c.pitch > 0.0, "pitch {}", c.pitch);
        assert_eq!((c.center, c.zoom, c.bearing), (center, zoom, bearing));

        let margin = margin_of(&c, 2.0);
        let (under, altitude) = eye_of(&c);

        assert!(altitude >= ground(under).unwrap() + margin - 1e-3);
        // As tilted as it can be: a little more and the eye is under the hill
        c.pitch += 0.01;

        let (under, altitude) = eye_of(&c);

        assert!(altitude < ground(under).unwrap() + margin);
    }

    #[test]
    fn ground_over_the_eye_straight_down_zooms_out() {
        let mut c = camera();

        c.zoom = 20.0;
        c.pitch = 45.0;

        let (_, altitude) = eye_of(&c);
        let ground = move |_| Some(altitude + 30.0);

        assert!(c.keep_eye_above(2.0, ground));
        assert!(c.pitch.abs() < 1e-9 && c.zoom < 20.0);

        let (_, altitude) = eye_of(&c);

        assert!(altitude >= ground(DVec2::ZERO).unwrap() + margin_of(&c, 2.0) - 1e-3);
    }

    #[test]
    fn a_street_level_eye_is_not_moved() {
        let mut c = camera();

        c.first_person = Some(FirstPerson { height: 1.7, fov: 70.0 });

        assert!(!c.keep_eye_above(2.0, |_| Some(1000.0)));
    }

    #[test]
    fn a_height_on_the_globe_is_shown_above_its_own_ground_not_along_the_view_s_vertical() {
        let mut camera = Camera::new(0.0, 0.0, 2.0);

        (camera.width, camera.height) = (800.0, 800.0);

        let view = camera.view();
        // A satellite 420 km up, 40° to the east
        let (at, _) = view
            .screen_point(mercator(40.0, 0.0), 420_000.0, 0.0, (800.0, 800.0))
            .expect("in front of the horizon");
        let clip = view.view_proj * view.geodetic(DVec3::new(40.0, 0.0, 420_000.0)).extend(1.0);
        let expected = f64::midpoint(clip.x / clip.w, 1.0) * 800.0;

        assert!((at.x - expected).abs() < 0.1, "{} {expected}", at.x);
    }
}
