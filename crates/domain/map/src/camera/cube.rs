//! The views along the faces of a cube round a point (the viewshed's, a probe looking straight down), sharing the local
//! frame of the camera's view

use super::View;
use glam::DVec3;

/// The face of the cube looking straight down
pub const DOWN: u32 = 5;

/// The view from `eye` along one face of a cube (the faces in the order of `TEXTURE_CUBE_MAP_POSITIVE_X` + i, their
/// up vectors those of the cube map's layout), sharing the local frame of `view`
#[must_use]
pub fn face_view(view: &View, eye: DVec3, face: u32, near: f64, far: f64) -> View {
    let (look, up) = face_axes(face);

    view.looking((eye, look, up), (std::f64::consts::FRAC_PI_2, 1.0), (near, far))
}

/// The axis a face of the cube looks along and its up vector
fn face_axes(face: u32) -> (DVec3, DVec3) {
    match face {
        0 => (DVec3::X, DVec3::NEG_Y),
        1 => (DVec3::NEG_X, DVec3::NEG_Y),
        2 => (DVec3::Y, DVec3::Z),
        3 => (DVec3::NEG_Y, DVec3::NEG_Z),
        4 => (DVec3::Z, DVec3::NEG_Y),
        _ => (DVec3::NEG_Z, DVec3::NEG_Y),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::camera::Camera;

    #[test]
    fn each_face_shows_a_direction_where_a_cube_map_is_sampled_for_it() {
        // OpenGL ES 3.0, table 3.21: the face a direction r falls on, and its s and t from -1 to 1 (sc / |ma|, tc /
        // |ma|)
        let (a, b) = (0.3, -0.6);
        let sampled = [
            (DVec3::new(1.0, a, b), -b, -a),
            (DVec3::new(-1.0, a, b), b, -a),
            (DVec3::new(a, 1.0, b), a, b),
            (DVec3::new(a, -1.0, b), a, -b),
            (DVec3::new(a, b, 1.0), a, -b),
            (DVec3::new(a, b, -1.0), -a, -b),
        ];
        let view = Camera::new(2.35, 48.85, 15.0).view();
        let eye = DVec3::new(10.0, -20.0, 30.0);

        for (face, (direction, s, t)) in (0..).zip(sampled) {
            let clip = face_view(&view, eye, face, 0.1, 100.0).view_proj * (eye + direction * 5.0).extend(1.0);

            assert!((clip.x / clip.w - s).abs() < 1e-9, "face {face}: {clip}");
            assert!((clip.y / clip.w - t).abs() < 1e-9, "face {face}: {clip}");
        }
    }
}
