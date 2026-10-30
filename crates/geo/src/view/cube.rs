//! The views along the faces of a cube round a point (the viewshed's, a probe looking straight down), sharing the local
//! frame of the camera's view

use crate::view::camera::View;
use glam::DVec3;

/// The face of the cube looking straight down
pub const DOWN: u32 = 5;

/// The view from `eye` along one face of a cube (the faces in the order of `TEXTURE_CUBE_MAP_POSITIVE_X` + i, their
/// up vectors those of the cube map's layout), sharing the local frame of `view`
#[must_use]
pub fn face_view(view: &View, eye: DVec3, face: u32, near: f64, far: f64) -> View {
    let (look, up) = face_axes(face);
    let projection = glam::dcamera::rh::proj::opengl::perspective(std::f64::consts::FRAC_PI_2, 1.0, near, far);
    let mut face_view = view.clone();

    face_view.view_proj = projection * glam::dcamera::rh::view::look_to_mat4(eye, look, up);
    face_view.inverse = face_view.view_proj.inverse();
    face_view.eye = eye;
    face_view.near = near;
    face_view.far = far;

    face_view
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
