//! Interactions: panning and zooming at a screen point (the grabbed ground staying under the cursor, also on the
//! globe), and settling the orbited point on finer relief without moving the eye.

use super::{Camera, MAX_LAT};
use glam::DVec2;
use isard_geodesy::crs::{lon_lat, mercator, wrap_degrees};

/// Times the height of the new center is taken again by `settle_elevation`: each divides the error by some tens
/// at least, up to the greatest pitch
const SLIDE_STEPS: usize = 3;

impl Camera {
    /// How many times the center is moved for a ground point to come under a screen point. On the globe, moving the
    /// center also turns the local frame; on the plane, the heights in pixels follow the latitude, a small change
    const fn corrections(&self) -> usize {
        if self.globe { 4 } else { 2 }
    }

    /// Moves the center so that the ground under `from` comes under `to` (screen points, CSS pixels)
    pub fn pan(&mut self, from: DVec2, to: DVec2) {
        self.pan_at(from, to, self.elevation);
    }

    /// `pan`, the grabbed point being at `altitude` (metres, exaggeration included): it stays under the cursor. The
    /// eye moves at a constant height: the point it orbits keeps its altitude, and `settle_elevation` brings it down
    /// to the ground afterwards without moving the eye (like Google Earth)
    pub fn pan_at(&mut self, from: DVec2, to: DVec2, altitude: f64) {
        let Some(grabbed) = self.ground_at(&self.view(), from.x, from.y, altitude) else {
            return;
        };

        // A few corrections keep the grabbed point under the cursor
        for _ in 0..self.corrections() {
            let Some(under) = self.ground_at(&self.view(), to.x, to.y, altitude) else {
                return;
            };

            self.shift_center(grabbed, under);
        }
    }

    /// Zooms by `delta` levels, keeping the ground under the screen point `at` in place
    pub fn zoom_at(&mut self, delta: f64, at: DVec2) {
        self.zoom_at_altitude(delta, at, self.elevation);
    }

    /// `zoom_at`, the ground under `at` being at `altitude` (metres, exaggeration included); as for `pan_at`, the
    /// orbited point keeps its altitude
    pub fn zoom_at_altitude(&mut self, delta: f64, at: DVec2, altitude: f64) {
        let Some(before) = self.ground_at(&self.view(), at.x, at.y, altitude) else {
            self.zoom += delta;
            self.clamp();

            return;
        };

        self.zoom += delta;
        self.clamp();

        for _ in 0..self.corrections() {
            let Some(after) = self.ground_at(&self.view(), at.x, at.y, altitude) else {
                return;
            };

            self.shift_center(before, after);
        }
    }

    /// Turns by `bearing` and tilts by `pitch` degrees around a point (Mercator, at `altitude` metres, exaggeration
    /// included) rather than the center: the eye and the center move round it together, so the point stays where it
    /// is on screen (a roof clicked, not the street under the center). A tilt takes the center off the ground, along
    /// its view axis: `settle_elevation` brings it back without moving the eye. On the globe's sphere (low zooms) the
    /// camera turns around its center
    pub fn rotate_around(&mut self, pivot: DVec2, altitude: f64, bearing: f64, pitch: f64) {
        let view = self.view();
        let before = (self.bearing, self.pitch);

        self.bearing += bearing;
        self.pitch += pitch;
        self.clamp();
        if view.globe.factor > 0.0 {
            return;
        }

        // The center from the pivot, in pixels of the local frame (the center its origin): east, north (its y runs
        // south), up. In a projection, the grid's east and north, which the bearing counts from
        let pivot_at = view.position(pivot, -(pivot.x - self.center.x).round());
        let pivot_height = altitude * view.pixels_per_metre_at(pivot);
        let (east, north, up) = (-pivot_at.x, pivot_at.y, self.elevation * view.vertical - pivot_height);
        // The tilt, in the vertical plane of the heading: along it and up, the part across it kept
        let (sin, cos) = before.0.to_radians().sin_cos();
        let (along, across) = (east * sin + north * cos, east * cos - north * sin);
        let (tilt_sin, tilt_cos) = (self.pitch - before.1).to_radians().sin_cos();
        let (along, up) = (along * tilt_cos - up * tilt_sin, along * tilt_sin + up * tilt_cos);
        let (east, north) = (along * sin + across * cos, along * cos - across * sin);
        // The turn, clockwise seen from above as the bearing grows
        let (turn_sin, turn_cos) = (self.bearing - before.0).to_radians().sin_cos();
        let (east, north) = (east * turn_cos + north * turn_sin, north * turn_cos - east * turn_sin);

        self.center = view.plane_mercator(DVec2::new(pivot_at.x + east, pivot_at.y - north));
        // By the scale at the new center, which the next view places it by
        self.elevation = (pivot_height + up) / view.pixels_per_metre_at(self.center);
        self.clamp();
    }

    /// Sets the altitude of the ground under the center without moving the eye: when finer relief arrives under a
    /// still camera, the point it orbits slides along the view axis to the new ground and the zoom follows the new
    /// distance, so nothing moves on screen (through parallel rays the size does not depend on the distance: the zoom
    /// stays). The slide is the plane's: on the globe it holds for the small rises of
    /// finer relief, the ground under the center being tangent to the sphere (a tilted globe keeps its curve to zoom
    /// 10, where mountains show). If the new ground would come too close to the eye, the altitude is just set.
    pub fn settle_elevation(&mut self, elevation: f64) {
        // A street-level eye stands on the ground: it rises and sinks with it, where it is
        if self.first_person.is_some() {
            self.elevation = elevation;

            return;
        }

        let delta = elevation - self.elevation;

        if delta == 0.0 {
            return;
        }

        let view = self.view();
        let pitch = self.pitch.to_radians();
        // The eye stands back from the center along the horizontal direction of `eye`
        let back = DVec2::new(view.eye.x, view.eye.y).normalize_or_zero();
        let center_at = |rise: f64| view.plane_mercator(back * rise * pitch.tan());
        // How much higher the new center is (pixels of the local frame): its altitude by the scale at its own latitude,
        // which the slide changes a little, so taken again there
        let height = self.elevation * view.vertical;
        let rise = (0..SLIDE_STEPS).fold(delta * view.vertical, |rise, _| {
            elevation * view.pixels_per_metre_at(center_at(rise)) - height
        });
        let distance = view.center_distance;
        // Along the view axis, towards the eye for a rise
        let along = rise / pitch.cos();

        if !view.orthographic && distance - along < distance * 0.1 {
            self.elevation = elevation;

            return;
        }
        if back != DVec2::ZERO {
            self.center = center_at(rise);
        }
        if !view.orthographic {
            self.zoom += (distance / (distance - along)).log2();
        }
        self.elevation = elevation;
        self.clamp();
    }

    /// What the zoom changes by for the globe to keep its size on screen when the center goes from latitude `from` to
    /// latitude `to` (degrees; `MapLibre`'s `getZoomAdjustment`): 0 on a flat view, a share of it while the globe
    /// flattens
    pub(crate) fn globe_zoom_change(&self, from: f64, to: f64) -> f64 {
        self.globe().factor * (to.to_radians().cos() / from.to_radians().cos()).log2()
    }

    /// Moves the center by the ground offset from `b` to `a` (Mercator points): on a projected plane, the offset in the
    /// projection, whose plane slides as it is.
    ///
    /// On the globe, the move is made in longitude and latitude (a turn of the globe: Mercator offsets stretch towards
    /// the poles), and the zoom follows the latitude so that the globe keeps its size on screen: its radius is
    /// 2^zoom / cos(latitude), to match the Mercator scale at the center. Without this, dragging the globe north or
    /// south would look like zooming.
    fn shift_center(&mut self, a: DVec2, b: DVec2) {
        if let Some(plane) = self.plane_frame() {
            self.center = plane.mercator(plane.offset(a) - plane.offset(b));
            self.clamp();

            return;
        }

        let factor = self.globe().factor;
        let before = lon_lat(self.center);

        if factor >= 0.5 {
            let mut d = lon_lat(a) - lon_lat(b);

            d.x = wrap_degrees(d.x);
            self.center = mercator(before.x + d.x, (before.y + d.y).clamp(-MAX_LAT, MAX_LAT));
        } else {
            let mut d = a - b;

            // Across the antimeridian, the short way
            d.x -= d.x.round();
            self.center += d;
        }
        self.clamp();

        if factor > 0.0 {
            let after = lon_lat(self.center);

            self.zoom += self.globe_zoom_change(before.y, after.y);
            self.clamp();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::View;
    use super::*;
    use isard_geodesy::projection::Projection;

    /// Cameras over Lille tilted and turned, on Web Mercator's plane, in Lambert-93 and in UTM 31 N
    fn cameras(zoom: f64) -> [Camera; 3] {
        [None, Some(2154), Some(32631)].map(|epsg| {
            let mut camera = Camera::new(3.06, 50.63, zoom);

            (camera.width, camera.height) = (1200.0, 800.0);
            (camera.pitch, camera.bearing, camera.elevation) = (55.0, 30.0, 800.0);
            camera.plane = epsg.and_then(Projection::from_epsg);
            camera
        })
    }

    /// Where a place at an altitude (metres) shows (CSS pixels)
    fn on_screen(camera: &Camera, view: &View, m: DVec2, altitude: f64) -> DVec2 {
        let clip = view.view_proj * view.surface(m, altitude * view.pixels_per_metre_at(m)).extend(1.0);

        DVec2::new(
            (1.0 + clip.x / clip.w) * camera.width,
            (1.0 - clip.y / clip.w) * camera.height,
        ) / 2.0
    }

    #[test]
    fn nothing_moves_on_screen_as_the_center_comes_down_to_finer_relief() {
        for mut camera in cameras(14.0) {
            // Places round the center at several altitudes: they all stay only if the eye does
            let places = [(3.06, 50.63, 1000.0), (3.075, 50.635, 300.0), (3.05, 50.64, 0.0)];
            let shown = |camera: &Camera| {
                let view = camera.view();

                places.map(|(lon, lat, altitude)| on_screen(camera, &view, mercator(lon, lat), altitude))
            };
            let before = shown(&camera);

            camera.settle_elevation(950.0);
            for (a, b) in before.iter().zip(shown(&camera)) {
                assert!((*a - b).length() < 1e-3, "{:?}: {a} {b}", camera.plane);
            }
        }
    }

    #[test]
    fn through_parallel_rays_the_map_keeps_its_size_as_the_relief_arrives() {
        for (pitch, elevation) in [(0.0, 1000.0), (55.0, 1000.0), (55.0, 9000.0)] {
            let mut camera = Camera::new(3.06, 50.63, 13.0);

            (camera.width, camera.height, camera.orthographic) = (1200.0, 800.0, true);
            (camera.pitch, camera.bearing) = (pitch, 30.0);

            let places = [(3.06, 50.63, 1000.0), (3.075, 50.635, 300.0)];
            let shown = |camera: &Camera| {
                let view = camera.view();

                places.map(|(lon, lat, altitude)| on_screen(camera, &view, mercator(lon, lat), altitude))
            };
            let before = shown(&camera);

            camera.settle_elevation(elevation);
            for (a, b) in before.iter().zip(shown(&camera)) {
                assert!((*a - b).length() < 1e-3, "pitch {pitch}, {elevation} m: {a} {b}");
            }
        }
    }

    #[test]
    fn a_turn_around_a_point_keeps_it_on_screen_in_any_plane() {
        for mut camera in cameras(14.0) {
            let (pivot, altitude) = (mercator(3.07, 50.64), 900.0);
            let before = on_screen(&camera, &camera.view(), pivot, altitude);

            camera.rotate_around(pivot, altitude, 40.0, -15.0);

            let after = on_screen(&camera, &camera.view(), pivot, altitude);

            assert!((before - after).length() < 1e-3, "{:?}: {before} {after}", camera.plane);
        }
    }

    #[test]
    fn mountains_far_from_the_center_stay_on_screen_as_the_camera_turns_or_settles() {
        // The whole Alps in view: some degrees of latitude, over which the scale of heights changes by several percent
        let mut camera = Camera::new(7.0, 44.0, 7.5);

        (camera.width, camera.height, camera.pitch) = (1200.0, 800.0, 40.0);
        camera.elevation = 3000.0;

        let (pivot, altitude) = (mercator(8.0, 46.5), 4500.0);
        let shown = |camera: &Camera| on_screen(camera, &camera.view(), pivot, altitude);
        let before = shown(&camera);

        camera.rotate_around(pivot, altitude, 120.0, 10.0);
        assert!(
            (shown(&camera) - before).length() < 1e-3,
            "turned: {before} {}",
            shown(&camera)
        );

        camera.settle_elevation(500.0);
        assert!(
            (shown(&camera) - before).length() < 1e-3,
            "settled: {before} {}",
            shown(&camera)
        );
    }

    #[test]
    fn a_turn_around_a_point_across_the_antimeridian_stays_beside_it() {
        let mut camera = Camera::new(179.99, 0.0, 14.0);

        (camera.width, camera.height) = (1200.0, 800.0);
        camera.rotate_around(mercator(-179.99, 0.0), 0.0, 90.0, 0.0);

        // 0.02° from the point still, now south or north of it
        let center = lon_lat(camera.center);

        assert!((center.x + 179.99).abs() < 1e-6, "{center}");
        assert!((center.y.abs() - 0.02).abs() < 1e-6, "{center}");
    }

    #[test]
    fn on_the_globe_the_point_grabbed_stays_under_the_pointer() {
        let mut camera = Camera::new(3.06, 50.63, 4.0);

        (camera.width, camera.height, camera.globe) = (1200.0, 800.0, true);
        (camera.pitch, camera.bearing) = (20.0, 30.0);

        let (from, to) = (DVec2::new(450.0, 450.0), DVec2::new(700.0, 350.0));
        let grabbed = camera.ground(&camera.view(), from.x, from.y).unwrap();

        camera.pan(from, to);

        let now = on_screen(&camera, &camera.view(), grabbed, 0.0);

        assert!((now - to).length() < 0.5, "panned: {now}");

        camera.zoom_at(0.5, to);

        let still = on_screen(&camera, &camera.view(), grabbed, 0.0);

        assert!((still - to).length() < 0.5, "zoomed: {still}");
    }

    #[test]
    fn the_point_grabbed_stays_under_the_pointer_far_from_the_center() {
        for mut camera in cameras(7.0) {
            let (from, to) = (DVec2::new(100.0, 700.0), DVec2::new(1000.0, 300.0));
            let grabbed = camera.ground(&camera.view(), from.x, from.y).unwrap();

            camera.pan(from, to);

            let now = camera.ground(&camera.view(), to.x, to.y).unwrap();

            assert!(
                (now - grabbed).length() * camera.world_size() < 1e-3,
                "{:?}: panned",
                camera.plane
            );

            let under = camera.ground(&camera.view(), from.x, from.y).unwrap();

            camera.zoom_at(1.3, from);

            let still = camera.ground(&camera.view(), from.x, from.y).unwrap();

            assert!(
                (still - under).length() * camera.world_size() < 1e-3,
                "{:?}: zoomed",
                camera.plane
            );
        }
    }
}
