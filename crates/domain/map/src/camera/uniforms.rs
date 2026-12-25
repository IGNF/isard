//! The camera's view as the modules read it (`isard_graphic_engine::renderer::view::ViewUniforms`): its numbers taken
//! from the camera's view (`View`), which the renderer does not know.

use crate::camera::View;
use isard_graphic_engine::renderer::view::{Clip, Uniforms, ViewUniforms, axis, clip_matrix};

impl Uniforms for View {
    fn uniforms(&self, (ordinal, off_camera): (u8, bool), clip: &Clip) -> ViewUniforms {
        let globe = &self.globe;

        ViewUniforms {
            matrix: clip_matrix(&self.view_proj),
            // w: the eye's distance to the center, standing at its altitude (local units): the scale of the center
            eye: axis(self.eye, self.center_distance),
            east: axis(globe.east, globe.factor),
            north: axis(globe.north, globe.radius),
            up: axis(globe.up, self.world_size),
            body: [
                self.body.circumference() as f32,
                self.body.radius as f32,
                f32::from(ordinal),
                if off_camera { 1.0 } else { 0.0 },
            ],
            plane: self.plane.map_or([[0.0; 4]; 4], |p| p.uniforms()),
            clip: *clip,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use isard_graphic_engine::renderer::view::NO_CLIP;

    #[test]
    fn the_eye_holds_the_depth_of_the_center_at_its_altitude() {
        // Close to the ground over the relief, tilted: the center 1500 m up, the eye a few tens of metres from it
        let mut camera = crate::camera::Camera::new(6.865, 45.832, 20.0);

        camera.set_view(6.865, 45.832, 20.0, 60.0, 0.0);
        camera.elevation = 1500.0;

        let view = camera.view();
        let uniforms = view.uniforms((0, false), &NO_CLIP);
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
}
