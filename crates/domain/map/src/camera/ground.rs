//! Ground queries: the ray through a screen point, where it meets the surface at an altitude (on the plane, the
//! sphere, or their blend by Newton's method), and the ground point a point of the local frame stands over.

use super::{Camera, MAX_LAT, View};
use glam::{DMat3, DVec2, DVec3, DVec4};
use isard_geodesy::crs::{lon_lat, longitude_near};
use isard_geodesy::projection::Projection;

/// Times at most the height of the surface at an altitude is taken again where a ray meets it, on the plane
/// (`Camera::ground_at`): two or three are enough for most rays, a ray grazing the ground needs more
const PLANE_STEPS: usize = 32;

/// Root of `f` (3 unknowns, 3 equations in pixels) from `start` by Newton's method, the Jacobian by finite steps of
/// `step` (about a pixel's worth of each unknown); None if it does not come within a thousandth of a pixel
fn newton(start: DVec3, step: DVec3, f: impl Fn(DVec3) -> DVec3) -> Option<DVec3> {
    let mut u = start;

    for _ in 0..8 {
        let e = f(u);

        if e.length() < 1e-3 {
            return Some(u);
        }

        let column = |axis: DVec3| (f(u + axis) - e) / axis.length();
        let jacobian = DMat3::from_cols(
            column(DVec3::X * step.x),
            column(DVec3::Y * step.y),
            column(DVec3::Z * step.z),
        );

        if jacobian.determinant().abs() < 1e-300 {
            return None;
        }
        u -= jacobian.inverse() * e;

        if !u.is_finite() {
            return None;
        }
    }

    (f(u).length() < 1e-3).then_some(u)
}

impl Camera {
    /// Ground point (Mercator) under a screen point (CSS pixels from the top left), None off the ground; the ground is
    /// taken at the altitude of the center
    #[must_use]
    pub fn ground(&self, view: &View, x: f64, y: f64) -> Option<DVec2> {
        self.ground_at(view, x, y, self.elevation)
    }

    /// Ray from the camera through a screen point (CSS pixels): its points on the near and far planes, local frame
    #[must_use]
    pub fn ray(&self, view: &View, x: f64, y: f64) -> (DVec3, DVec3) {
        let ndc = DVec2::new(2.0 * x / self.width - 1.0, 1.0 - 2.0 * y / self.height);
        let unproject = |z: f64| {
            let p = view.inverse * DVec4::new(ndc.x, ndc.y, z, 1.0);

            p.truncate() / p.w
        };

        (unproject(-1.0), unproject(1.0))
    }

    /// Point (Mercator) where the ray through a screen point meets the surface at `altitude` (metres, exaggeration
    /// included), None if it misses it
    #[must_use]
    pub fn ground_at(&self, view: &View, x: f64, y: f64, altitude: f64) -> Option<DVec2> {
        let (a, b) = self.ray(view, x, y);
        // The surface's height (pixels) at a point: on Web Mercator's plane, it grows with the latitude
        let height_at = |m: DVec2| altitude * view.pixels_per_metre_at(m);
        let at_center = altitude * view.vertical;
        let f = view.globe.factor;
        let sphere = || {
            let (d, c, r) = (b - a, view.sphere_center(), view.globe.radius + at_center);
            let (qa, qb, qc) = (d.dot(d), 2.0 * d.dot(a - c), (a - c).length_squared() - r * r);
            let disc = qb * qb - 4.0 * qa * qc;

            if disc < 0.0 {
                return None;
            }

            let t = (-qb - disc.sqrt()) / (2.0 * qa);

            (t >= 0.0).then(|| view.sphere_to_mercator(a + d * t))
        };
        let on_plane = |h: f64| {
            let t = (a.z - h) / (a.z - b.z);

            if !(0.0..=1.0).contains(&t) || b.z >= a.z {
                return None;
            }

            let p = a + (b - a) * t;

            Some(view.plane_mercator(DVec2::new(p.x, p.y)))
        };
        // The height taken at the center, then where the ray met it, and again until it no longer changes; None where it
        // never settles, in the last pixels under the horizon
        let plane = || {
            let mut h = at_center;

            for _ in 0..PLANE_STEPS {
                let m = on_plane(h)?;
                let there = height_at(m);

                if (there - h).abs() < 1e-4 {
                    return Some(m);
                }
                h = there;
            }

            None
        };

        if f >= 1.0 {
            return sphere();
        }
        if f <= 0.0 {
            return plane();
        }

        // While blending, the surface drawn lies between the two: from the hit on the nearer one, the point of the
        // blended surface on the ray (unknowns: the point and how far along the ray)
        let start = if f >= 0.5 {
            sphere().or_else(plane)
        } else {
            plane().or_else(sphere)
        }?;
        let d = b - a;
        let t = (view.surface(start, height_at(start)) - a).dot(d) / d.length_squared();
        let scale = DVec3::new(1.0 / view.world_size, 1.0 / view.world_size, 1.0 / d.length());
        let solved = newton(DVec3::new(start.x, start.y, t), scale, |u| {
            let m = DVec2::new(u.x, u.y);

            view.surface(m, height_at(m)) - (a + d * u.z)
        });

        if let Some(u) = solved.filter(|u| u.z >= 0.0) {
            return Some(DVec2::new(u.x, u.y));
        }

        // Not converged (the ray grazing the surface, or passing over it)
        Self::ground_by_steps(view, a, d, altitude)
    }

    /// The first point (Mercator) of the ray `a + d * t`, `t` in 0..1 (local frame), under the surface at `altitude`
    /// (metres): found by steps, then halved; None if the ray never goes under. The fallback of `ground_at` when
    /// Newton's method does not converge on the blended surface
    fn ground_by_steps(view: &View, a: DVec3, d: DVec3, altitude: f64) -> Option<DVec2> {
        let under = |t: f64| Self::stand(view, a + d * t).1 <= altitude;
        // Closer together near the eye, where the ground is seen
        let steps = 64;
        let along = |step: i32| (f64::from(step) / f64::from(steps)).powi(2);
        let first_under = (1..=steps).find(|&step| under(along(step)))?;
        let (mut near, mut far) = (along(first_under - 1), along(first_under));

        for _ in 0..50 {
            let mid = f64::midpoint(near, far);

            if under(mid) {
                far = mid;
            } else {
                near = mid;
            }
        }

        Some(Self::stand(view, a + d * far).0)
    }

    /// Altitude (metres, exaggeration included) of a point of the local frame
    #[must_use]
    pub fn altitude_of(view: &View, p: DVec3) -> f64 {
        Self::stand(view, p).1
    }

    /// The ground point (Mercator) a point of the local frame stands over, and its altitude above it (metres,
    /// exaggeration included): up the sphere's normal, the plane's vertical, or while blending their blend; by the
    /// scale at that ground point's latitude, as the shaders place heights
    #[must_use]
    pub fn stand(view: &View, p: DVec3) -> (DVec2, f64) {
        let (under, height) = Self::stand_in_pixels(view, p);

        (under, height / view.pixels_per_metre_at(under))
    }

    /// `stand`, the height in pixels of the local frame
    fn stand_in_pixels(view: &View, p: DVec3) -> (DVec2, f64) {
        let f = view.globe.factor;
        let sphere = || {
            (
                view.sphere_to_mercator(p),
                p.distance(view.sphere_center()) - view.globe.radius,
            )
        };
        let plane = || (view.plane_mercator(DVec2::new(p.x, p.y)), p.z);

        if f >= 1.0 {
            return sphere();
        }
        if f <= 0.0 {
            return plane();
        }

        // While blending, from the nearer one (unknowns: the ground point and the height)
        let (start, height) = if f >= 0.5 { sphere() } else { plane() };
        let scale = DVec3::new(1.0 / view.world_size, 1.0 / view.world_size, 1.0);

        newton(DVec3::new(start.x, start.y, height), scale, |u| {
            view.surface(DVec2::new(u.x, u.y), u.z) - p
        })
        .map_or((start, height), |u| (DVec2::new(u.x, u.y), u.z))
    }

    /// The longitudes and latitudes the view covers (west, south, east, north, degrees): its edges' ground points at
    /// the camera's altitude, or where they go off it, on the copy of the world of the camera's center, past ±180°
    /// across the antimeridian (a view of more than the world, or with a pole in it: every longitude, -180° to 180°).
    /// Where a flow's particles are born (`isard_graphic_engine::scene::flow::Spawn`)
    #[must_use]
    pub fn view_bounds(&self) -> [f64; 4] {
        const STEPS: u32 = 8;
        let view = self.view();
        let (w, h) = (self.width, self.height);
        let center = lon_lat(self.center).x;
        let (lo, hi) = (0..=STEPS)
            .flat_map(|k| {
                let t = f64::from(k) / f64::from(STEPS);

                [(t * w, 0.0), (t * w, h), (0.0, t * h), (w, t * h)]
            })
            .map(|(x, y)| {
                let hit = self.ground_at(&view, x, y, self.elevation);
                // The globe and a projection give longitudes within ±180°; Web Mercator's plane, on their own copy
                let wrapped = view.plane.is_some() || (hit.is_some() && view.globe.factor > 0.0);
                let place = lon_lat(hit.unwrap_or_else(|| {
                    let (_, far) = self.ray(&view, x, y);

                    view.plane_mercator(DVec2::new(far.x, far.y))
                }));

                if wrapped {
                    DVec2::new(longitude_near(place.x, center), place.y)
                } else {
                    place
                }
            })
            .fold((DVec2::INFINITY, DVec2::NEG_INFINITY), |(lo, hi), p| {
                (lo.min(p), hi.max(p))
            });
        // A pole inside the screen: its edges go round it, across every longitude, and none of them is as near it
        let (north_pole, south_pole) = (sees_pole(&view, 90.0), sees_pole(&view, -90.0));
        let (west, east) = if north_pole || south_pole || hi.x - lo.x >= 360.0 {
            (-180.0, 180.0)
        } else {
            (lo.x, hi.x)
        };
        let south = if south_pole { -MAX_LAT } else { lo.y.max(-MAX_LAT) };
        let north = if north_pole { MAX_LAT } else { hi.y.min(MAX_LAT) };

        [west, south, east, north]
    }
}

/// Whether the pole at `lat` (90 or -90) is on the screen: in front of the globe's horizon, or on the plane of a polar
/// grid; never on Web Mercator's plane nor a country's grid, which do not draw it
fn sees_pole(view: &View, lat: f64) -> bool {
    let pole = match view.plane.map(|plane| (plane, plane.plane())) {
        Some((plane, Projection::Conic(conic))) if conic.is_polar() => {
            let from_center = (conic.forward(0.0, lat) - plane.center()) * plane.pixels_per_metre();

            DVec3::new(from_center.x, -from_center.y, view.lift)
        }
        None if view.globe.factor >= 0.5 => {
            let pole = view.sphere_center() + view.globe.local(DVec3::Z * lat.signum()) * view.globe.radius;

            if !view.faces_camera(pole) {
                return false;
            }
            pole
        }
        _ => return false,
    };
    let clip = view.view_proj * pole.extend(1.0);

    clip.w > 0.0 && clip.x.abs() <= clip.w && clip.y.abs() <= clip.w
}

#[cfg(test)]
mod tests {
    use super::*;

    fn camera(lon: f64, lat: f64, zoom: f64) -> Camera {
        let mut camera = Camera::new(lon, lat, zoom);

        (camera.width, camera.height) = (1200.0, 800.0);
        camera
    }

    #[test]
    fn the_bounds_go_past_the_antimeridian_with_the_view() {
        for globe in [false, true] {
            let bounds = |lon: f64| {
                let mut camera = camera(lon, 0.0, 5.0);

                camera.globe = globe;
                camera.view_bounds()
            };
            let [west, _, east, _] = bounds(0.0);

            // On the plane, 1200 of the world's 16 384 pixels at zoom 5, a little more on the globe, which leans away
            assert!((east - 13.18).abs() < if globe { 2.0 } else { 0.01 }, "{east}");
            for lon in [179.5, -179.5] {
                let [moved_west, _, moved_east, _] = bounds(lon);

                assert!(
                    (moved_west - (lon + west)).abs() < 1e-6,
                    "globe {globe}: {moved_west} for {lon}"
                );
                assert!(
                    (moved_east - (lon + east)).abs() < 1e-6,
                    "globe {globe}: {moved_east} for {lon}"
                );
            }
        }
    }

    #[test]
    fn a_pole_in_view_gives_every_longitude_up_to_it() {
        let mut globe = camera(30.0, 80.0, 2.0);

        globe.globe = true;

        let mut grid = camera(30.0, 80.0, 2.0);

        grid.plane = Projection::from_epsg(3413);

        for camera in [globe, grid] {
            let [west, south, east, north] = camera.view_bounds();

            assert_eq!([west, east, north], [-180.0, 180.0, MAX_LAT]);
            assert!(south < 80.0 && south > 0.0, "{south}");
        }

        // Lille's plane at the same zoom: no pole in it
        let mut lambert = camera(3.06, 50.63, 6.0);

        lambert.plane = Projection::from_epsg(2154);

        let [west, _, east, north] = lambert.view_bounds();

        assert!(west > -40.0 && east < 50.0 && north < 70.0, "{west} {east} {north}");
    }
}
