//! The sun's shadows and the night, without a GPU. The solid scene (the relief, buildings, trees and models, 3D Tiles:
//! the layers' `Pass::Depth`) is drawn from the sun into a depth map, an orthographic view along its rays over the
//! ground around the view's center (the map's, `isard_map::camera::sunlight`), then from the camera into a depth of its own, both before the
//! frame (`graph`'s "sun depth" and "scene depth"). Once the layers under the
//! labels are drawn, a pass over the screen (`Material::Shade`) puts each pixel back in the local frame from that depth
//! (the plane z = 0 where nothing was drawn, without relief) and darkens it where the sun's map holds something nearer
//! the sun: multiplied into the frame, the colors and the shading under the shadows stay (`scene.wgsl`).
//!
//! At night (the sun under the horizon, or as the page says) the same pass tints the whole frame, the sky included, in
//! the blue of the night, the shadows fading with the sun's light; then each layer adds its lights to it
//! (`Pass::Lights`), which the tint does not darken. Without the sun, its map is drawn from straight above: the heights
//! of what stands around each pixel, whose share of the sky lights it, the streets between the buildings darker than
//! their roofs. The labels are drawn over all of it.
//!
//! Technique level: the sun is a direction and two colors (`Sun`), the views numbers (`ShadowFrame`); the caller works
//! them out from its camera and from where the sun stands.

use super::draw::{Bindings, Draw, DrawList, Material, Mesh, Pass, Passes, Resources, Span};
use super::frame;
use super::view::{axis, clip_matrix, matrix};
use crate::shaders::SHADOW_MAP;
use glam::{DMat4, DVec3};
use isard_rhi::memory::{Buffer, Gpu, Group, Handle, Object};

/// How far around a pixel the night looks for the sky the buildings hide (metres): a street's width or two
const SKY_METRES: f64 = 25.0;

/// The sun the page set: toward it in the local frame (x east, y south, z up) if it casts shadows, their opacity, how
/// dark the night is (0 to 1), the colors of its light and of the sky's in the shadows
#[derive(Clone, Copy, Debug)]
pub struct Sun {
    /// Toward it, when it casts shadows
    pub toward: Option<DVec3>,
    /// Their opacity, 0 to 1
    pub opacity: f32,
    /// How dark the night is, 0 to 1
    pub night: f32,
    /// Its light on what it reaches, the sky's in the shadows (RGB 0-1)
    pub light: [[f32; 3]; 2],
}

/// What the darkening pass reads of a frame's views, in the camera's local frame
#[derive(Clone, Copy, Debug)]
pub struct ShadowFrame<'a> {
    /// The camera's clip space to its local frame
    pub inverse: &'a DMat4,
    /// The camera's position
    pub eye: DVec3,
    /// Units of the local frame per metre of altitude
    pub vertical: f64,
    /// The local frame to the sun's clip space
    pub sun: &'a DMat4,
    /// Half the width of the ground the sun's map covers
    pub sun_radius: f64,
    /// The depth the sun's view spans
    pub sun_depth: f64,
    /// The canvas (device pixels)
    pub size: (u32, u32),
    /// The ground is the plane z = 0 where nothing was drawn (no relief)
    pub flat: bool,
}

/// The darkening pass's uniforms (`scene.wgsl`'s `Shade`)
#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct ShadeUniforms {
    inverse: [f32; 16],
    light: [f32; 16],
    sun: [f32; 4],
    eye: [f32; 4],
    area: [f32; 4],
    params: [f32; 4],
    sun_light: [f32; 4],
    sky_light: [f32; 4],
    size: [f32; 4],
}

/// The sun, the darkening pass's uniforms and its draw, the depths it reads (the backend's targets)
pub struct Shadows {
    /// The sun the page set
    pub sun: Sun,
    uniforms: Buffer,
    list: DrawList,
    /// The camera's depth in a color and the sun's map's depth, as the pass reads them
    depths: Option<(Object, Object)>,
}

impl Shadows {
    /// Its uniforms in `gpu`'s memory
    pub fn new(gpu: &dyn Gpu, sun: Sun) -> Self {
        Self {
            sun,
            uniforms: gpu.uniforms(size_of::<ShadeUniforms>() as u64),
            list: DrawList::default(),
            depths: None,
        }
    }

    /// How dark the night is, 0 to 1
    #[must_use]
    pub fn night(&self) -> f32 {
        self.sun.night
    }

    /// Writes the uniforms of `frame` and lists the pass, reading `depths` (the camera's depth in a color, the sun's
    /// map's depth)
    pub fn prepare(&mut self, gpu: &dyn Gpu, frame: &ShadowFrame<'_>, depths: (Object, Object)) {
        let Sun {
            toward,
            opacity,
            night,
            light: [[sun_r, sun_g, sun_b], [sky_r, sky_g, sky_b]],
        } = self.sun;
        let direction = toward.unwrap_or(DVec3::Z).normalize();
        // The width of a texel of the sun's map (the local frame's units), and over the sun's depth range
        let texel = 2.0 * frame.sun_radius / f64::from(SHADOW_MAP);

        gpu.write(
            &self.uniforms,
            0,
            bytemuck::bytes_of(&ShadeUniforms {
                inverse: matrix(frame.inverse),
                light: clip_matrix(frame.sun),
                sun: axis(direction, if toward.is_some() { 1.0 } else { 0.0 }),
                eye: axis(frame.eye, f64::from(night)),
                area: [0.0, 0.0, texel as f32, frame.sun_radius as f32],
                params: [
                    (texel / frame.sun_depth.max(1e-9)) as f32,
                    opacity,
                    if frame.flat { 1.0 } else { 0.0 },
                    (SKY_METRES * frame.vertical) as f32,
                ],
                sun_light: [sun_r, sun_g, sun_b, 0.0],
                sky_light: [sky_r, sky_g, sky_b, 0.0],
                size: [frame.size.0 as f32, frame.size.1 as f32, 0.0, 0.0],
            }),
        );
        self.depths = Some(depths);
        self.list.clear(Passes::NONE.with(Pass::Color));
        self.list.push_spans(
            Material::Shade,
            (Handle(0), Handle(0)),
            [Span::instances((0, 1), (0, 3))],
        );
    }

    /// The pass over the screen (`prepare`)
    #[must_use]
    pub fn list(&self) -> &DrawList {
        &self.list
    }

    /// As the frame's walk draws them: their list, the night, from the `sun`'s view
    #[must_use]
    pub fn drawn<'a, View>(&'a self, sun: &'a View) -> frame::Shadows<'a, View> {
        frame::Shadows {
            list: (&self.list, self as &dyn Resources).into(),
            night: self.night(),
            sun,
        }
    }
}

/// The pass's triangle over the screen and its group: its uniforms, the camera's depth (its sampler the backend's), the
/// sun's map (its comparison sampler the backend's)
impl Resources for Shadows {
    fn mesh(&self, _: &Draw) -> Option<Mesh<'_>> {
        Some(Mesh {
            vertices: None,
            indices: None,
            instances: None,
            more: None,
            short: false,
        })
    }

    fn bindings(&self, _: &Draw) -> Option<Bindings<'_>> {
        let (camera, map) = self.depths?;

        Some(Bindings::Shade {
            shade: Group::new(&self.uniforms, &[Some(camera), None, Some(map), None]),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use isard_rhi::memory::Numbers;

    #[test]
    fn the_uniforms_are_as_scene_wgsl_lays_them() {
        // Two matrices, then 7 vec4
        assert_eq!(size_of::<ShadeUniforms>(), 4 * (16 * 2 + 4 * 7));
    }

    #[test]
    fn the_pass_is_one_triangle_over_the_screen_once_prepared() {
        let gpu = Numbers::default();
        let sun = Sun {
            toward: None,
            opacity: 0.0,
            night: 1.0,
            light: [[1.0; 3]; 2],
        };
        let mut shadows = Shadows::new(&gpu, sun);

        assert_eq!(shadows.list().draws().len(), 0);

        let depth = gpu.uniforms(16).object();

        shadows.prepare(
            &gpu,
            &ShadowFrame {
                inverse: &DMat4::IDENTITY,
                eye: DVec3::Z,
                vertical: 1.0,
                sun: &DMat4::IDENTITY,
                sun_radius: 10.0,
                sun_depth: 100.0,
                size: (4, 4),
                flat: true,
            },
            (depth, depth),
        );
        assert_eq!(shadows.list().draws().len(), 1);
    }
}
