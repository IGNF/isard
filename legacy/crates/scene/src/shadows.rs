//! The sun's shadows and the night, without a GPU. The solid scene (the relief, buildings, trees and models, 3D Tiles:
//! the layers' `Pass::Depth`) is drawn from the sun into a depth map, an orthographic view along its rays over the
//! ground around the view's center (`Shadows::sun_view`), then from the camera into a depth of its own, both before the
//! frame (the backend's targets, `isard_graphic_engine::renderer::graph`'s "sun depth" and "scene depth"). Once the layers under the
//! labels are drawn, a pass over the screen (`Material::Shade`) puts each pixel back in the local frame from that depth
//! (the plane z = 0 where nothing was drawn, without relief) and darkens it where the sun's map holds something nearer
//! the sun: multiplied into the frame, the colors and the shading under the shadows stay (`scene.wgsl`).
//!
//! At night (the sun under the horizon, or as the page says) the same pass tints the whole frame, the sky included, in
//! the blue of the night, the shadows fading with the sun's light; then each layer adds its lights to it
//! (`Pass::Lights`), which the tint does not darken. Without the sun, its map is drawn from straight above: the heights
//! of what stands around each pixel, whose share of the sky lights it, the streets between the buildings darker than
//! their roofs. The labels are drawn over all of it.

use glam::DVec3;
use isard_core::view::camera::View;
use isard_core::view::sun::{sun_light, sun_view, toward_sun};
use isard_graphic_engine::renderer::draw::{Bindings, Draw, DrawList, Material, Mesh, Pass, Passes, Resources, Span};
use isard_graphic_engine::renderer::view::{clip_matrix, matrix};
use isard_graphic_engine::shaders::SHADOW_MAP;
use isard_rhi::memory::{Buffer, Gpu, Object};
use isard_rhi::memory::{Group, Handle};

/// Radius of the ground the sun's map covers around the view's center, in distances from the camera to the center
const REACH: f64 = 1.6;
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

impl Sun {
    /// At `azimuth` (degrees clockwise from north) and `altitude` (degrees above the horizon), the shadows' `opacity`
    /// (0 to 1; none under the horizon or not a number), how dark the `night` is (0 to 1); None: neither shadows nor
    /// night, nothing drawn
    #[must_use]
    pub fn new(azimuth: f64, altitude: f64, opacity: f32, night: f32) -> Option<Self> {
        let shadows = azimuth.is_finite() && altitude.is_finite() && altitude > 0.0 && opacity > 0.0;
        let night = if night.is_finite() { night.clamp(0.0, 1.0) } else { 0.0 };

        (shadows || night > 0.0).then(|| Self {
            toward: shadows.then(|| toward_sun(azimuth, altitude.min(90.0))),
            opacity: opacity.min(1.0),
            night,
            light: sun_light(altitude),
        })
    }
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

/// The side of the sun's map (texels)
pub const MAP: u32 = SHADOW_MAP;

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

    /// The view of the sun over the ground around `view`'s center (from straight above without its shadows)
    #[must_use]
    pub fn sun_view(&self, view: &View) -> View {
        let center = DVec3::new(0.0, 0.0, view.lift);
        // The tallest things around: a tower's 1000 metres
        let height = 1000.0 * view.vertical;

        sun_view(
            view,
            self.sun.toward.unwrap_or(DVec3::Z),
            center,
            view.center_distance * REACH,
            height,
        )
    }

    /// Writes the frame's uniforms and lists the pass: from `view` and the sun's (`sun_view`), over a canvas of `size`
    /// (device pixels), reading `depths` (the camera's depth in a color, the sun's map's depth); `flat`: the ground the
    /// plane z = 0 where nothing was drawn
    pub fn prepare(
        &mut self,
        gpu: &dyn Gpu,
        (view, sun): (&View, &View),
        (size, flat): ((u32, u32), bool),
        depths: (Object, Object),
    ) {
        let Sun {
            toward,
            opacity,
            night,
            light: [[sun_r, sun_g, sun_b], [sky_r, sky_g, sky_b]],
        } = self.sun;
        let direction = toward.unwrap_or(DVec3::Z).normalize();
        // The width of a texel of the sun's map (the local frame's units), and over the sun's depth range
        let radius = view.center_distance * REACH;
        let texel = 2.0 * radius / f64::from(MAP);

        gpu.write(
            &self.uniforms,
            0,
            bytemuck::bytes_of(&ShadeUniforms {
                inverse: matrix(&view.inverse),
                light: clip_matrix(&sun.view_proj),
                sun: [
                    direction.x as f32,
                    direction.y as f32,
                    direction.z as f32,
                    if toward.is_some() { 1.0 } else { 0.0 },
                ],
                eye: [view.eye.x as f32, view.eye.y as f32, view.eye.z as f32, night],
                area: [0.0, 0.0, texel as f32, radius as f32],
                params: [
                    (texel / sun.far.max(1e-9)) as f32,
                    opacity,
                    if flat { 1.0 } else { 0.0 },
                    (SKY_METRES * view.vertical) as f32,
                ],
                sun_light: [sun_r, sun_g, sun_b, 0.0],
                sky_light: [sky_r, sky_g, sky_b, 0.0],
                size: [size.0 as f32, size.1 as f32, 0.0, 0.0],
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
    pub fn drawn<'a, View>(&'a self, sun: &'a View) -> isard_graphic_engine::renderer::frame::Shadows<'a, View> {
        isard_graphic_engine::renderer::frame::Shadows {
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
