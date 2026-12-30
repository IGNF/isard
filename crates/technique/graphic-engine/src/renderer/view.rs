//! The view of a frame as the modules read it (`view.wgsl`, group 0 of the ground and the layers): its uniforms, laid
//! out here for every backend, written once a frame (and once per other view: the sun's, a pick's layer, a probe's),
//! and the clipping volume they carry.
//!
//! Technique level: it knows no camera. The camera gives its matrices, its eye and its frame's axes as numbers
//! (`ViewUniforms`' fields); the caller makes them from its own view.

/// The vertical field of view every perspective view is drawn with (`MapLibre`'s default: 0.6435 rad, about 36.87°):
/// the camera's projection and the atmosphere's rays (`shaders::Shader::Atmosphere`) alike
pub const FOV: f64 = 0.643_501_108_793_284_4;

/// The view's uniforms, as `view.wgsl` reads them
#[repr(C)]
#[derive(Clone, Copy, Debug, bytemuck::Pod, bytemuck::Zeroable)]
pub struct ViewUniforms {
    /// The view and projection, the clip depth from 0 to 1 (`clip_matrix`)
    pub matrix: [f32; 16],
    /// The eye in the local frame; w: its distance to the center, standing at its altitude (local units)
    pub eye: [f32; 4],
    /// The local frame's east; w: how far the globe is from the plane it blends into (0 the plane, 1 the globe)
    pub east: [f32; 4],
    /// Its north; w: the globe's radius (local units)
    pub north: [f32; 4],
    /// Its up, the world's size in w
    pub up: [f32; 4],
    /// The body's circumference and radius (metres), the layer's ordinal in a picking pass (0: the frame), 1 for a
    /// view other than the camera's (`off_camera()` in WGSL)
    pub body: [f32; 4],
    /// The plane of a projected CRS, zeros on Web Mercator's
    pub plane: [[f32; 4]; 4],
    /// The clipping volume in the view's local frame
    pub clip: Clip,
}

/// The clipping volume as `view.wgsl` reads it: its center and mode, its three axes and half lengths, the color of
/// its sections, its shape, its polygon's vertices
pub type Clip = [[f32; 4]; 14];

/// No clipping volume: nothing cut
pub const NO_CLIP: Clip = [[0.0; 4]; 14];

/// Whether `clip` cuts anything (a volume's mode in its first slot: `NO_CLIP` none): the materials reading it are then
/// drawn with their pipelines cut (`Material::clipped`)
#[must_use]
pub fn cuts(clip: &Clip) -> bool {
    clip[0][3] != 0.0
}

/// A 4 × 4 matrix as it is (`f32`): the inverse of the view as the backdrop reads it
#[must_use]
pub fn matrix(m: &glam::DMat4) -> [f32; 16] {
    m.as_mat4().to_cols_array()
}

/// A 4 × 4 matrix of the view (column-major, `f64`) as the modules take it: `f32`, its clip depth from WebGL's -1 to 1
/// moved to the 0 to 1 of WebGPU and Metal (`z' = (z + w) / 2`). Not reversed: the far plane is bounded, and what lies
/// on the ground is drawn into its pages (`ground_pages`), not against its depth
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

/// A camera's view, as the renderer writes it for the modules: what it is in the uniforms is the camera's own
pub trait Uniforms {
    /// The view's uniforms: `ordinal`, the layer's in a picking pass (0: the frame); `off_camera`, another view than
    /// the camera's sharing its local frame (the sun's, a probe's, a viewshed's face: `off_camera()` in WGSL); `clip`,
    /// the clipping volume in that frame (`NO_CLIP` for what measures the scene as it stands: a probe, a viewshed)
    fn uniforms(&self, ordinal: (u8, bool), clip: &Clip) -> ViewUniforms;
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
    fn nothing_is_cut_without_a_volume() {
        assert!(!cuts(&NO_CLIP));

        let mut clip = NO_CLIP;

        clip[0][3] = 1.0;
        assert!(cuts(&clip));
    }

    #[test]
    fn the_uniforms_are_as_view_wgsl_lays_them() {
        // 16 + 5 × 4 + 16 + 14 × 4 floats
        assert_eq!(size_of::<ViewUniforms>(), (16 + 20 + 16 + 56) * 4);
    }

    #[test]
    fn the_depth_is_taken_from_0_to_1() {
        let m = clip_matrix(&glam::DMat4::IDENTITY);
        let near = glam::Mat4::from_cols_array(&m) * glam::Vec4::new(0.0, 0.0, -1.0, 1.0);
        let far = glam::Mat4::from_cols_array(&m) * glam::Vec4::new(0.0, 0.0, 1.0, 1.0);

        assert_eq!((near.z, far.z), (0.0, 1.0));
    }
}
