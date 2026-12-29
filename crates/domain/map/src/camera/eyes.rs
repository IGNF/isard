//! The map seen in an immersive session (`WebXR`): the view of each eye, the view along a controller's ray, and the
//! rays drawn over an eye.
//!
//! The session's room is in metres, y up, the viewer looking down -z. `Placement` stands the map in it.

use super::View;
use glam::{DMat4, DVec3, DVec4};

/// Where the map stands in the room: the longitude, latitude (degrees) and altitude (metres) of the point of the map at
/// the room's origin, the map metres in a metre of the room (1: the city round you; 1000: a kilometre on a table), the
/// map's bearing towards -z (degrees), and the metres the point stands above the floor
pub type Placement = [f64; 6];

/// Numbers a controller's ray takes: its origin, its end (metres of the room), whether it ends on the map's ground
const RAY_NUMBERS: usize = 3 + 3 + 1;
/// Floats a vertex of a ray takes: its position in clip space, its color
pub const RAY_VERTEX: usize = 8;
/// A ray's width, metres of the room
const RAY_WIDTH: f64 = 0.004;
/// Half the side of the square a ray marks the ground with, metres of the room
const MARK_HALF: f64 = 0.05;
/// A ray's color
const RAY_COLOR: [f32; 4] = [0.55, 0.8, 1.0, 1.0];
/// Its mark's color, seen on a light ground and on a dark one
const MARK_COLOR: [f32; 4] = [0.15, 0.55, 1.0, 1.0];
/// The field of view of a controller's ray as the picking sees it (radians): its middle pixel a hair wide
const RAY_FOV: f64 = 0.02;
/// The near and far planes of that field of view (metres of the room): from the controller itself to past any ground
/// the map shows. isard's own
const RAY_NEAR: f64 = 0.05;
const RAY_FAR: f64 = 100_000.0;

/// The map's frame for an eye: `base` (the camera's) seen from the eye's `view` (its pose's inverse) through its
/// `projection` (OpenGL's depth, -1 to 1), the map standing in the room at `placement`, the eye `height` CSS pixels
/// high (the tiles' sizes on screen)
#[must_use]
pub fn eye_view(base: &View, (projection, view): (DMat4, DMat4), placement: Placement, height: f64) -> View {
    let [lon, lat, altitude, scale, heading, lift] = placement;
    // The room's axes to east, north, up: x east, -z north, y up, the north turned by the heading, metres scaled
    let axes = DMat4::from_cols(DVec4::X, DVec4::Z, DVec4::NEG_Y, DVec4::W);
    let room = base.enu_matrix(DVec3::new(lon, lat, altitude))
        * DMat4::from_rotation_z(-heading.to_radians())
        * DMat4::from_scale(DVec3::splat(scale))
        * axes
        * DMat4::from_translation(DVec3::new(0.0, -lift, 0.0));
    let view_proj = projection * view * room.inverse();
    let eye = room.transform_point3(view.inverse().transform_point3(DVec3::ZERO));
    // The projection's near and far planes (metres of the room), in the local frame
    let units = room.transform_vector3(DVec3::X).length();
    let (near, far) = (
        projection.w_axis.z / (projection.z_axis.z - 1.0),
        projection.w_axis.z / (projection.z_axis.z + 1.0),
    );

    View {
        view_proj,
        inverse: view_proj.inverse(),
        eye,
        // The focal length, CSS pixels: a tile's size on screen is its size over its distance times it
        center_distance: 0.5 * height * projection.y_axis.y,
        near: near.abs() * units,
        far: far.abs() * units,
        orthographic: false,
        ..base.clone()
    }
}

/// The map's frame seen along a controller's ray (`ray`: its origin and direction, metres of the room), the map
/// standing in the room at `placement`, through a narrow view of `size` CSS pixels whose middle pixel is the ray: what
/// the picking draws for it. None for a ray of no direction
#[must_use]
pub fn ray_view(base: &View, ray: [f64; 6], placement: Placement, size: (f64, f64)) -> Option<View> {
    let [ox, oy, oz, dx, dy, dz] = ray;
    let (origin, direction) = (DVec3::new(ox, oy, oz), DVec3::new(dx, dy, dz).try_normalize()?);
    // Up the room, or along its forward for a ray straight up or down
    let up = if direction.y.abs() > 0.99 {
        DVec3::NEG_Z
    } else {
        DVec3::Y
    };
    let view = glam::dcamera::rh::view::look_to_mat4(origin, direction, up);
    let projection = glam::dcamera::rh::proj::opengl::perspective(RAY_FOV, size.0 / size.1.max(1.0), RAY_NEAR, RAY_FAR);

    Some(eye_view(base, (projection, view), placement, size.1))
}

/// The controllers' `rays` as seen by an eye (its `projection` and `view`, of the room), as triangles: each a ribbon
/// facing the eye, and a square on the ground where it ends on it. `rays` holds seven numbers a ray: its origin, its
/// end (metres of the room), above 0 when it ends on the ground; `RAY_VERTEX` floats a vertex
#[must_use]
pub fn ray_vertices((projection, view): (DMat4, DMat4), rays: &[f64]) -> Vec<f32> {
    let clip = projection * view;
    let eye = view.inverse().transform_point3(DVec3::ZERO);
    let mut out = Vec::new();
    let mut quad = |corners: [DVec3; 4], color: [f32; 4]| {
        for k in [0, 1, 2, 0, 2, 3] {
            let p = clip * corners[k].extend(1.0);

            out.extend([p.x as f32, p.y as f32, p.z as f32, p.w as f32]);
            out.extend(color);
        }
    };

    for ray in rays.as_chunks::<RAY_NUMBERS>().0 {
        let (origin, end) = (DVec3::new(ray[0], ray[1], ray[2]), DVec3::new(ray[3], ray[4], ray[5]));
        // Across the ray, facing the eye
        let side = (end - origin).cross(eye - origin).normalize_or_zero() * (RAY_WIDTH / 2.0);

        quad([origin - side, end - side, end + side, origin + side], RAY_COLOR);
        if ray[6] > 0.0 {
            let (x, z) = (DVec3::X * MARK_HALF, DVec3::Z * MARK_HALF);

            quad([end - x - z, end + x - z, end + x + z, end - x + z], MARK_COLOR);
        }
    }

    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::camera::Camera;

    /// Paris at the room's origin, a kilometre of the map in a metre of the room, on a table 0.8 m high
    const ON_A_TABLE: Placement = [2.35, 48.85, 0.0, 1000.0, 0.0, 0.8];

    fn base() -> View {
        let mut camera = Camera::new(2.35, 48.85, 14.0);

        (camera.width, camera.height) = (800.0, 600.0);
        camera.view()
    }

    /// An eye's projection: 90° high, square, from 0.1 to 100 metres of the room
    fn projection() -> DMat4 {
        glam::dcamera::rh::proj::opengl::perspective(90_f64.to_radians(), 1.0, 0.1, 100.0)
    }

    /// Where a point of the map (metres east, north and up of the placed point) is drawn, -1 to 1
    fn drawn(view: &View, metres: DVec3) -> DVec3 {
        let frame = view.enu_matrix(DVec3::new(2.35, 48.85, 0.0));

        view.view_proj.project_point3(frame.transform_point3(metres))
    }

    #[test]
    fn an_eye_sees_the_placed_point_at_the_height_of_the_table() {
        let base = base();
        // The eye 1.8 m high, 1 m behind the table's middle, looking at -z: the table's top is 1 m under it, 1 m away
        let pose = DMat4::from_translation(DVec3::new(0.0, 1.8, 1.0));
        let view = eye_view(&base, (projection(), pose.inverse()), ON_A_TABLE, 600.0);
        let middle = drawn(&view, DVec3::ZERO);

        assert!(middle.x.abs() < 1e-6, "{middle}");
        assert!((middle.y + 1.0).abs() < 1e-6, "{middle}");
        // A kilometre to the north is a metre further, a kilometre to the east a metre to the right
        assert!((drawn(&view, DVec3::Y * 1000.0).y + 0.5).abs() < 1e-3);
        assert!((drawn(&view, DVec3::X * 1000.0).x - 1.0).abs() < 1e-3);
        // Its focal length and its planes, in the pixels of the map
        assert!((view.center_distance - 300.0).abs() < 1e-9);
        assert!((view.far / view.near - 1000.0).abs() < 1e-6);
        assert!((view.near - 0.1 * 1000.0 * base.pixels_per_metre(48.85)).abs() < 1e-6);
    }

    #[test]
    fn the_heading_is_the_bearing_in_front_of_the_viewer() {
        let mut placement = ON_A_TABLE;

        placement[4] = 90.0;

        let pose = DMat4::from_translation(DVec3::new(0.0, 1.8, 1.0));
        let view = eye_view(&base(), (projection(), pose.inverse()), placement, 600.0);
        let east = drawn(&view, DVec3::X * 1000.0);

        // The east straight ahead, a metre further than the placed point
        assert!(east.x.abs() < 1e-3 && (east.y + 0.5).abs() < 1e-3, "{east}");
    }

    #[test]
    fn a_ray_looks_at_what_it_points_at() {
        // From above the table, slanting to a point a kilometre north of the placed one
        let ray = [0.0, 1.8, 0.0, 0.0, -1.0, -1.0];
        let view = ray_view(&base(), ray, ON_A_TABLE, (100.0, 100.0)).unwrap();
        let pointed = drawn(&view, DVec3::Y * 1000.0);

        assert!(pointed.x.abs() < 1e-3 && pointed.y.abs() < 1e-3, "{pointed}");
        // Straight down
        let down = ray_view(&base(), [0.0, 1.8, 0.0, 0.0, -1.0, 0.0], ON_A_TABLE, (100.0, 100.0)).unwrap();

        assert!(drawn(&down, DVec3::ZERO).truncate().length() < 1e-3);
        assert!(ray_view(&base(), [0.0; 6], ON_A_TABLE, (100.0, 100.0)).is_none());
    }

    #[test]
    fn a_ray_ending_on_the_ground_marks_it() {
        let eye = (projection(), DMat4::IDENTITY);
        let ray = [0.2, -0.2, 0.0, 0.0, -0.5, -2.0, 0.0];
        let vertices = ray_vertices(eye, &ray);

        // A ribbon: two triangles
        assert_eq!(vertices.len(), 6 * RAY_VERTEX);
        assert_eq!(vertices[4..8], RAY_COLOR);
        // Its corners back in the room: along the ray, then across it
        let corner = |k: usize| {
            let clip = [0, 1, 2, 3].map(|i| f64::from(vertices[k * RAY_VERTEX + i]));

            (projection().inverse() * DVec4::from_array(clip)).truncate()
        };

        assert!((corner(0) - corner(1)).length() > 1.0);
        assert!((corner(1).distance(corner(2)) - RAY_WIDTH).abs() < 1e-5);

        let marked = ray_vertices(eye, &[ray[0], ray[1], ray[2], ray[3], ray[4], ray[5], 1.0]);

        assert_eq!(marked.len(), 2 * 6 * RAY_VERTEX);
        assert_eq!(marked[..6 * RAY_VERTEX], vertices);
        assert_eq!(marked[6 * RAY_VERTEX + 4..][..4], MARK_COLOR);
    }
}
