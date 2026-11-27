//! The view of a frame as the modules read it (`view.wgsl`, group 0 of the ground and the layers): its uniforms, made
//! here for every backend, written once a frame (and once per other view: the sun's, a pick's layer, a probe's).

use crate::view::camera::View;

/// The view's uniforms, as `view.wgsl` reads them
#[repr(C)]
#[derive(Clone, Copy, Debug, bytemuck::Pod, bytemuck::Zeroable)]
pub struct ViewUniforms {
    matrix: [f32; 16],
    eye: [f32; 4],
    east: [f32; 4],
    north: [f32; 4],
    up: [f32; 4],
    body: [f32; 4],
    /// The plane of a projected CRS (`PlaneFrame::uniforms`), zeros on Web Mercator's
    plane: [[f32; 4]; 4],
    clip: Clip,
}

/// The clipping volume as `view.wgsl` reads it: its center and mode, its three axes and half lengths, the color of
/// its sections, its shape, its polygon's vertices
pub type Clip = [[f32; 4]; 14];

/// No clipping volume: nothing cut
pub const NO_CLIP: Clip = [[0.0; 4]; 14];

impl ViewUniforms {
    /// The uniforms of `view`, `ordinal` the layer's in a picking pass (0: the frame), `off_camera`: another view than
    /// the camera's sharing its local frame (the sun's, a probe's, a viewshed's face: `off_camera()` in WGSL); `clip`
    /// the clipping box in that frame (`NO_CLIP` for what measures the scene as it stands: a probe, a viewshed)
    #[must_use]
    pub fn new(view: &View, (ordinal, off_camera): (u8, bool), clip: &Clip) -> Self {
        let globe = &view.globe;

        Self {
            matrix: clip_matrix(&view.view_proj),
            // w: the eye's distance to the center, standing at its altitude (local units): the scale of the center
            eye: axis(view.eye, view.center_distance),
            east: axis(globe.east, globe.factor),
            north: axis(globe.north, globe.radius),
            up: axis(globe.up, view.world_size),
            body: [
                view.body.circumference() as f32,
                view.body.radius as f32,
                f32::from(ordinal),
                if off_camera { 1.0 } else { 0.0 },
            ],
            plane: view.plane.map_or([[0.0; 4]; 4], |p| p.uniforms()),
            clip: *clip,
        }
    }
}

/// A 4 × 4 matrix as it is (`f32`): the inverse of the view as the backdrop reads it
#[must_use]
pub fn matrix(m: &glam::DMat4) -> [f32; 16] {
    m.as_mat4().to_cols_array()
}

/// A 4 × 4 matrix of the view (column-major, `f64`) as the modules take it: `f32`, its clip depth from WebGL's -1 to 1
/// moved to the 0 to 1 of WebGPU and Metal (`z' = (z + w) / 2`)
#[must_use]
pub fn clip_matrix(m: &glam::DMat4) -> [f32; 16] {
    let depth = glam::DMat4::from_cols_array(&[
        1.0, 0.0, 0.0, 0.0, //
        0.0, 1.0, 0.0, 0.0, //
        0.0, 0.0, 0.5, 0.0, //
        0.0, 0.0, 0.5, 1.0,
    ]);

    (depth * *m).as_mat4().to_cols_array()
}

/// A vector of the local frame (`f64`) and a fourth number as a module's `vec4<f32>`
#[must_use]
pub fn axis(v: glam::DVec3, w: f64) -> [f32; 4] {
    [v.x as f32, v.y as f32, v.z as f32, w as f32]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_uniforms_are_as_view_wgsl_lays_them() {
        // 16 + 5 × 4 + 16 + 14 × 4 floats
        assert_eq!(size_of::<ViewUniforms>(), (16 + 20 + 16 + 56) * 4);
    }

    #[test]
    fn the_eye_holds_the_depth_of_the_center_at_its_altitude() {
        // Close to the ground over the relief, tilted: the center 1500 m up, the eye a few tens of metres from it
        let mut camera = crate::view::camera::Camera::new(6.865, 45.832, 20.0);

        camera.set_view(6.865, 45.832, 20.0, 60.0, 0.0);
        camera.elevation = 1500.0;

        let view = camera.view();
        let uniforms = ViewUniforms::new(&view, (0, false), &NO_CLIP);
        let center = glam::Mat4::from_cols_array(&uniforms.matrix) * glam::Vec4::new(0.0, 0.0, view.lift as f32, 1.0);
        let sea_level = glam::Mat4::from_cols_array(&uniforms.matrix) * glam::Vec4::new(0.0, 0.0, 0.0, 1.0);

        // What draws at the center's scale (a street's width): its depth, not the sea level's under it, many times
        // farther
        assert!(
            (uniforms.eye[3] - center.w).abs() < 1e-3 * center.w,
            "{} {}",
            uniforms.eye[3],
            center.w
        );
        assert!(sea_level.w > 10.0 * center.w);
    }

    #[test]
    fn the_depth_is_taken_from_0_to_1() {
        let m = clip_matrix(&glam::DMat4::IDENTITY);
        let near = glam::Mat4::from_cols_array(&m) * glam::Vec4::new(0.0, 0.0, -1.0, 1.0);
        let far = glam::Mat4::from_cols_array(&m) * glam::Vec4::new(0.0, 0.0, 1.0, 1.0);

        assert_eq!((near.z, far.z), (0.0, 1.0));
    }
}
