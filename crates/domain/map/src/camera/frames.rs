//! Where a point is, in each frame of reference of the camera: Mercator and the body's unit vectors, then a `View`'s
//! local frame (pixels around the center), ECEF and east-north-up frames placed in it, and what the horizon hides.

use super::{Globe, PlaneFrame};
use glam::{DMat3, DMat4, DVec2, DVec3};
use isard_geodesy::body::{self as geodesy, Body};
use isard_geodesy::crs::{lon_lat, mercator, unit};
use std::f64::consts::PI;

/// The share of the sphere's radius squared past which a point counts as in front of the horizon (`View::faces_camera`,
/// the shaders' `visible::horizon`). At 1 the horizon would cut exactly; a little less keeps what stands just behind
/// it, whose top may show, and shows a little of what is hidden. The value was chosen by eye, not measured
pub(super) const HORIZON_SHARE: f64 = 0.98;

/// Matrices of one frame, derived from the camera
#[derive(Clone, Debug)]
pub struct View {
    /// Local frame to clip space
    pub view_proj: DMat4,
    /// Clip space back to the local frame (unprojecting screen points)
    pub inverse: DMat4,
    /// Camera position in the local frame
    pub eye: DVec3,
    /// Distance from the camera to the center, in pixels
    pub center_distance: f64,
    /// Near plane distance, in pixels; through parallel rays, negative: behind the eye
    pub near: f64,
    /// Far plane distance, in pixels
    pub far: f64,
    /// Altitude of the center in the local frame (pixels): the plane (or sphere) the camera turns around
    pub lift: f64,
    /// Pixels of the local frame per metre of altitude
    pub vertical: f64,
    /// Width of the world in pixels at the camera's zoom (`Camera::world_size`)
    pub world_size: f64,
    /// Camera center, Mercator: the origin of the local frame
    pub center: DVec2,
    /// The sphere and how far the view is blended into it
    pub globe: Globe,
    /// The body of the camera
    pub body: Body,
    /// Seen through parallel rays (`Camera::orthographic`): what stands far is as large as what stands near
    pub orthographic: bool,
    /// The plane of a projected CRS (Lambert-93, a UTM zone…) in place of Web Mercator's (`Camera::plane`)
    pub plane: Option<PlaneFrame>,
}

/// How far from the eye the view's ground counts for the copies of the world it draws, in center distances:
/// isard's own choice, past which a tilted view's ground is a few rows of pixels
const COPIES_REACH: f64 = 4.0;

/// Pixels of the local frame per metre of altitude at a latitude given by its secant (`View::pixels_per_metre`), from
/// what makes the scale: for the camera, which needs it at its center to make its view
pub(super) fn pixels_per_metre(
    plane: Option<&PlaneFrame>,
    globe: &Globe,
    body: &Body,
    world_size: f64,
    secant: f64,
) -> f64 {
    if let Some(plane) = plane {
        return plane.pixels_per_metre();
    }

    let plane = world_size * secant / (2.0 * PI * body.radius);

    plane + (globe.radius / body.radius - plane) * globe.factor
}

impl View {
    /// The volume the view sees, in its local frame (`streaming::Frustum`): what the traversals test bounding volumes
    /// against
    #[must_use]
    pub fn frustum(&self) -> isard_graphic_engine::streaming::Frustum {
        isard_graphic_engine::streaming::Frustum::of_matrix(&self.view_proj)
    }

    /// A perspective view in the local frame of this one (sharing its frame, its globe, its body): from `eye` along
    /// `forward` (`up` its up), `fov_y` radians up and down, `aspect` across over up, from `near` to `far`. The
    /// viewshed's faces, a projector's view, a line of sight's
    #[must_use]
    pub fn looking(
        &self,
        (eye, forward, up): (DVec3, DVec3, DVec3),
        (fov_y, aspect): (f64, f64),
        (near, far): (f64, f64),
    ) -> Self {
        let projection = glam::dcamera::rh::proj::opengl::perspective(fov_y, aspect, near, far);
        let mut looking = self.clone();

        looking.view_proj = projection * glam::dcamera::rh::view::look_to_mat4(eye, forward, up);
        looking.inverse = looking.view_proj.inverse();
        looking.eye = eye;
        looking.near = near;
        looking.far = far;
        looking.orthographic = false;

        looking
    }

    /// Position in the local frame of a Mercator point. `shift`: whole worlds added to x on the plane, to draw a
    /// tile on the copy of the world nearest to the center.
    #[must_use]
    pub fn position(&self, m: DVec2, shift: f64) -> DVec3 {
        if let Some(plane) = &self.plane {
            return plane.offset(m).extend(0.0);
        }

        let plane = DVec3::new(
            (m.x + shift - self.center.x) * self.world_size,
            (m.y - self.center.y) * self.world_size,
            0.0,
        );

        if self.globe.factor <= 0.0 {
            return plane;
        }

        plane.lerp(self.sphere(m), self.globe.factor)
    }

    /// The way up at a place, given the unit vector of its vertical (ECEF axes, asked for on the globe alone): the
    /// plane's vertical and the globe's, blended as the shaders do (`project_up`)
    fn up(&self, vertical: impl FnOnce() -> DVec3) -> DVec3 {
        if self.plane.is_some() || self.globe.factor <= 0.0 {
            return DVec3::Z;
        }

        DVec3::Z.lerp(self.globe.local(vertical()), self.globe.factor)
    }

    /// A Mercator point's position on the ground (`position`), and the way up there (`up`)
    pub(super) fn ground_and_up(&self, m: DVec2, shift: f64) -> (DVec3, DVec3) {
        let ground = self.position(m, shift);

        (ground, self.up(|| unit(m)))
    }

    /// The Mercator point of a place on the local frame's plane (pixels): `position`'s inverse off the globe
    #[must_use]
    pub fn plane_mercator(&self, p: DVec2) -> DVec2 {
        self.plane
            .as_ref()
            .map_or_else(|| self.center + p / self.world_size, |plane| plane.mercator(p))
    }

    /// The copies of the world drawn besides the one around the center (whole worlds added to x), on the plane: what
    /// is drawn is a world of tiles each on its copy nearest to the center (`position`), whole within a quarter of a
    /// world of it (a tile is half a world at most where the view reaches that far); past it, the view sees the next
    /// copies. Two at most each side; none on the globe
    #[must_use]
    pub fn copies(&self) -> Vec<f64> {
        if self.globe.factor > 0.0 || self.plane.is_some() {
            return Vec::new();
        }

        // Where the screen's edges and middle lines meet the plane (or reach the far plane, above the horizon), no
        // farther than `COPIES_REACH` center distances from the eye: past it, toward the horizon of a tilted view, the
        // ground is a few rows of pixels a copy would draw again whole
        let (mut low, mut high) = (0f64, 0f64);
        let reach = COPIES_REACH * self.center_distance;

        for (x, y) in (-1..=1).flat_map(|x| (-1..=1).map(move |y| (f64::from(x), f64::from(y)))) {
            let near = self.inverse.project_point3(DVec3::new(x, y, -1.0));
            let far = self.inverse.project_point3(DVec3::new(x, y, 1.0));
            let t = near.z / (near.z - far.z);
            let ground = if (0.0..=1.0).contains(&t) {
                near.lerp(far, t)
            } else {
                far
            };
            let p = if ground.distance(self.eye) > reach {
                self.eye + (ground - self.eye).normalize() * reach
            } else {
                ground
            };

            low = low.min(p.x / self.world_size);
            high = high.max(p.x / self.world_size);
        }

        (1..=2)
            .flat_map(|k| {
                let reach = f64::from(k) - 0.75;

                [
                    (low < -reach).then_some(-f64::from(k)),
                    (high > reach).then_some(f64::from(k)),
                ]
            })
            .flatten()
            .collect()
    }

    /// This view moved `shift` worlds west: what it draws shows `shift` worlds east, the next copy of the world
    /// (`copies`)
    #[must_use]
    pub fn copy(&self, shift: f64) -> Self {
        let offset = DVec3::new(shift * self.world_size, 0.0, 0.0);
        let mut copy = self.clone();

        copy.view_proj = self.view_proj * DMat4::from_translation(offset);
        copy.inverse = copy.view_proj.inverse();
        copy.eye = self.eye - offset;

        copy
    }

    /// Position in the local frame of a Mercator point `h` pixels above the ground, on the world's copy nearest to
    /// the center: up the plane's vertical and the sphere's normal, blended as the shaders do (`project_up`)
    #[must_use]
    pub fn surface(&self, m: DVec2, h: f64) -> DVec3 {
        if let Some(plane) = &self.plane {
            return plane.offset(m).extend(h);
        }

        let shift = -(m.x - self.center.x).round();
        let flat = DVec3::new(
            (m.x + shift - self.center.x) * self.world_size,
            (m.y - self.center.y) * self.world_size,
            h,
        );

        if self.globe.factor <= 0.0 {
            return flat;
        }

        let sphere = self.sphere(m);
        let normal = sphere / self.globe.radius + DVec3::Z;

        flat.lerp(sphere + normal * h, self.globe.factor)
    }

    /// Position on the sphere (local frame, pixels) of a Mercator point, whatever the blend: the body vector turned
    /// into the local axes, scaled by the radius, the center at the origin
    #[must_use]
    pub fn sphere(&self, m: DVec2) -> DVec3 {
        let (g, n) = (&self.globe, unit(m));

        g.radius * DVec3::new(n.dot(g.east), -n.dot(g.north), n.dot(g.up) - 1.0)
    }

    /// Center of the sphere in the local frame
    #[must_use]
    pub fn sphere_center(&self) -> DVec3 {
        DVec3::new(0.0, 0.0, -self.globe.radius)
    }

    /// Mercator point of a position on the sphere, or above or under it (local frame)
    #[must_use]
    pub fn sphere_to_mercator(&self, p: DVec3) -> DVec2 {
        let g = &self.globe;
        let local = (p - self.sphere_center()).normalize_or_zero();
        let n = g.east * local.x - g.north * local.y + g.up * local.z;

        mercator(n.y.atan2(n.x).to_degrees(), n.z.clamp(-1.0, 1.0).asin().to_degrees())
    }

    /// What a clip depth (0 to 1) moves by for a thing to come nearer by its whole distance from the eye (through
    /// parallel rays, by the center's): the layers pull what they draw towards the camera by a fraction of it
    #[must_use]
    pub fn depth_bias(&self) -> f64 {
        if self.orthographic {
            self.center_distance / (self.far - self.near)
        } else {
            self.near
        }
    }

    /// How much larger than at the center (`center_distance` from the eye) a thing shows at `distance` from the eye
    /// (pixels): through parallel rays, as large far as near
    #[must_use]
    pub fn scale_at(&self, distance: f64) -> f64 {
        if self.orthographic {
            1.0
        } else {
            self.center_distance / distance
        }
    }

    /// Pixels per metre at a latitude (degrees): on the plane, as Web Mercator scales it; on the sphere, its radius
    /// over the body's; on a projected plane, the projection's own, without its scale factor there (`enu_matrix` has
    /// it): under 1 % off in the national grids and the UTM zones, 4 % on a polar grid at 60° of latitude
    #[must_use]
    pub fn pixels_per_metre(&self, lat: f64) -> f64 {
        self.pixels_per_metre_secant(1.0 / lat.to_radians().cos().max(1e-6))
    }

    /// `pixels_per_metre` at a latitude given by its secant (one over its cosine): without trigonometry, for many
    /// points tested at every frame (the model blocks' spheres, `isard_layers::city::models::blocks`)
    #[must_use]
    pub fn pixels_per_metre_secant(&self, secant: f64) -> f64 {
        pixels_per_metre(self.plane.as_ref(), &self.globe, &self.body, self.world_size, secant)
    }

    /// `pixels_per_metre` at a Mercator point: what the shaders place heights by (`project_up`), the scale at the
    /// point's own latitude. `vertical` is the one at the view's center
    #[must_use]
    pub fn pixels_per_metre_at(&self, m: DVec2) -> f64 {
        // One over the cosine of the latitude, from the Mercator y
        self.pixels_per_metre_secant((PI * (1.0 - 2.0 * m.y.clamp(0.0, 1.0))).cosh())
    }

    /// Affine map from ECEF offsets around `anchor` (metres) to the local frame (pixels), linearized at the anchor:
    /// the anchor is placed like a ground point at its height, the offsets go through its east-north-up axes. Exact
    /// at the anchor, a tile-sized neighbourhood stays well under a pixel.
    #[must_use]
    pub fn ecef_matrix(&self, anchor: DVec3) -> DMat4 {
        let g = self.body.from_ecef(anchor);
        // ECEF offsets to east, north, up (rows), then `enu_matrix`
        let [east, north, up] = geodesy::enu(g.x, g.y);

        self.enu_matrix(g) * DMat4::from_mat3(DMat3::from_cols(east, north, up).transpose())
    }

    /// Affine map from a local east-north-up frame in metres at a longitude, latitude (degrees) and height (metres)
    /// to the local frame (pixels): the origin placed like a ground point at its height, its axes blended between the
    /// plane's and the sphere's like `position`. The frame of the models and of the page's own drawings (custom
    /// layers): exact at the origin, a few kilometres around it stay well under a pixel.
    #[must_use]
    pub fn enu_matrix(&self, g: DVec3) -> DMat4 {
        let m = mercator(g.x, g.y);
        let k = self.pixels_per_metre(g.y);
        let shift = -(m.x - self.center.x).round();
        // Where the origin goes, and where its east, north and up axes point
        let mut origin = self.position(m, shift);
        let (mut e, mut n, mut u) = (DVec3::X, DVec3::NEG_Y, DVec3::Z);

        // On a projected plane, the meridians converge: the east and the north turned, and stretched as the ground is
        // by the projection's scale factor
        if let Some(plane) = &self.plane {
            let (east, north, ground_scale) = plane.axes(m);
            let stretch = ground_scale / k;

            (e, n) = ((east * stretch).extend(0.0), (north * stretch).extend(0.0));
        }
        if self.globe.factor > 0.0 {
            let [east, north, up] = geodesy::enu(g.x, g.y);
            let factor = self.globe.factor;

            e = e.lerp(self.globe.local(east), factor);
            n = n.lerp(self.globe.local(north), factor);
            u = u.lerp(self.globe.local(up), factor);
        }
        origin += u * (g.z * k);

        DMat4::from_cols(
            (e * k).extend(0.0),
            (n * k).extend(0.0),
            (u * k).extend(0.0),
            origin.extend(1.0),
        )
    }

    /// The meridians' convergence at a Mercator point (radians): how far the view's north, the projection's grid's, is
    /// clockwise from the true one there. 0 but on a projected plane
    #[must_use]
    pub fn convergence(&self, m: DVec2) -> f64 {
        self.plane.map_or(0.0, |plane| {
            let g = lon_lat(m);

            plane.plane().convergence_and_scale(g.x, g.y).0
        })
    }

    /// Position in the local frame of an ECEF point
    #[must_use]
    pub fn ecef(&self, p: DVec3) -> DVec3 {
        self.geodetic(self.body.from_ecef(p))
    }

    /// Position in the local frame of a longitude, latitude (degrees) and ellipsoidal height (m): the origin of
    /// `ecef_matrix`, without the rest of the matrix
    #[must_use]
    pub fn geodetic(&self, g: DVec3) -> DVec3 {
        let m = mercator(g.x, g.y);
        let k = self.pixels_per_metre(g.y);
        let shift = -(m.x - self.center.x).round();
        let up = self.up(|| geodesy::enu(g.x, g.y)[2]);

        self.position(m, shift) + up * (g.z * k)
    }

    /// Whether a sphere (local frame, radius in pixels) lies wholly behind the globe as the camera sees it: inside the
    /// cone of the globe's shadow, beyond its horizon. Only on the sphere (`globe.factor` near 1), false otherwise.
    /// The occluder is the globe shrunk by 1 km, or by the depth of the body's lowest ground, for ground below the
    /// ellipsoid.
    #[must_use]
    pub fn behind_horizon(&self, center: DVec3, radius: f64) -> bool {
        if self.globe.factor < 0.999 {
            return false;
        }

        let occluder = self.globe.radius * (1.0 - (-self.body.relief.0).max(1e3) / self.body.radius);
        let to_globe = self.sphere_center() - self.eye;
        let globe_distance = to_globe.length();
        let to_center = center - self.eye;
        let distance = to_center.length();

        if !(globe_distance > occluder && distance > radius && radius.is_finite()) {
            return false;
        }

        // The rays from the eye that touch the occluder make a cone, and touch it along the horizon circle. Seen from
        // the globe's center, that circle's plane is at occluder² / globe_distance towards the eye (similar triangles)
        let horizon_plane = occluder * occluder / globe_distance;
        let beyond_horizon = (center - self.sphere_center()).dot(-to_globe / globe_distance) + radius < horizon_plane;
        // The whole sphere within the cone: the angle to its center plus the half angle it spans
        let cone = (occluder / globe_distance).asin();
        let angle = (to_center.dot(to_globe) / (distance * globe_distance))
            .clamp(-1.0, 1.0)
            .acos();

        beyond_horizon && angle + (radius / distance).asin() <= cone
    }

    /// Screen point (CSS pixels, on a canvas of `width` × `height`) of a Mercator point at `altitude` (metres) on the
    /// copy of the world `shift` worlds east, and its depth along the view's axis (pixels of the local frame; 1 for
    /// every point through parallel rays); None past the horizon of the globe, hidden by the body, or behind the camera
    #[must_use]
    pub fn screen_point(
        &self,
        m: DVec2,
        altitude: f64,
        shift: f64,
        (width, height): (f64, f64),
    ) -> Option<(DVec2, f64)> {
        let (ground, up) = self.ground_and_up(m, shift);

        if self.globe.factor > 0.0 && !self.faces_camera(ground) {
            return None;
        }

        let p = ground + up * altitude * self.pixels_per_metre_at(m);
        let clip = self.view_proj * p.extend(1.0);
        let at = || {
            DVec2::new(
                f64::midpoint(clip.x / clip.w, 1.0) * width,
                f64::midpoint(-clip.y / clip.w, 1.0) * height,
            )
        };

        (clip.w > 0.0).then(|| (at(), clip.w))
    }

    /// Whether a position on the sphere faces the camera (in front of the horizon)
    #[must_use]
    pub fn faces_camera(&self, p: DVec3) -> bool {
        let c = self.sphere_center();

        (p - c).dot(self.eye - c) > HORIZON_SHARE * self.globe.radius * self.globe.radius
    }
}

#[cfg(test)]
mod tests {
    use super::super::Camera;
    use super::*;

    #[test]
    fn a_height_far_from_the_center_is_the_same_placed_and_read_back() {
        // Over Paris, on the plane and on the globe; a mountain hut in the south of Spain and one in Norway
        for globe in [false, true] {
            let mut camera = Camera::new(2.35, 48.85, 4.0);

            (camera.width, camera.height, camera.pitch) = (1200.0, 800.0, 30.0);
            camera.globe = globe;

            let view = camera.view();

            for (lon, lat) in [(-3.4, 37.05), (2.35, 48.85), (8.3, 61.6)] {
                let place = mercator(lon, lat);
                let hut = view.geodetic(DVec3::new(lon, lat, 2500.0));
                let clip = view.view_proj * hut.extend(1.0);
                let on_screen = DVec2::new(
                    (1.0 + clip.x / clip.w) * camera.width / 2.0,
                    (1.0 - clip.y / clip.w) * camera.height / 2.0,
                );

                // Its altitude, its point on screen, and the ground under that point at its altitude
                assert!((Camera::altitude_of(&view, hut) - 2500.0).abs() < 1e-3, "{globe} {lat}");

                let (shown, _) = view
                    .screen_point(place, 2500.0, 0.0, (camera.width, camera.height))
                    .expect("in front of the camera");

                assert!(
                    (shown - on_screen).length() < 1e-6,
                    "{globe} {lat}: {shown} {on_screen}"
                );

                let found = camera
                    .ground_at(&view, on_screen.x, on_screen.y, 2500.0)
                    .unwrap_or_else(|| panic!("{globe} {lat}: off the ground, {on_screen} {}", view.globe.factor));

                assert!(
                    (found - place).length() * view.world_size < 1e-3,
                    "{globe} {lat}: {found} {place}"
                );
            }
        }
    }
}
