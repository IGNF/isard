//! Space behind the globe: a deep blue to black sky, procedural stars fixed to the body's frame (they turn with the
//! globe, as in Google Earth) and an atmosphere halo around its silhouette (none around an airless body). One
//! full-screen triangle, no texture; drawn only in the globe projection, fading out with it.
//!
//! Over the plane, an optional `Atmosphere` (`MapLibre`'s sky): a gradient from the horizon up to the sky, and fog
//! below the horizon, where a tilted camera sees past the end of the ground; the ground itself fades into the fog
//! towards the far plane (`Atmosphere::fog`).

use crate::render::{self, BLEND, axis, matrix};
use isard_core::view::camera::{FOV, View};

const SCREEN: &str = include_str!("screen.wgsl");
const SPACE: &str = include_str!("space.wgsl");
const ATMOSPHERE: &str = include_str!("atmosphere.wgsl");

/// Sky, horizon and fog over the plane (`MapLibre`'s `setSky`)
#[derive(Clone, Copy, Debug)]
pub struct Atmosphere {
    /// Color high in the sky, RGB 0-1
    pub sky: [f32; 3],
    /// Color at the horizon, RGB 0-1
    pub horizon: [f32; 3],
    /// Color of the fog below the horizon and on the far ground, RGB 0-1
    pub fog: [f32; 3],
    /// Share of the field of view above the horizon over which the horizon turns into the sky, 0 to 1
    pub sky_horizon_blend: f32,
    /// Share of half the field of view below the horizon over which the horizon turns into the fog, 0 to 1
    pub horizon_fog_blend: f32,
    /// Share of the distance to the far plane over which the ground fades into the fog (0: no fog on the ground)
    pub fog_ground_blend: f32,
}

impl Atmosphere {
    /// Fog of the ground: its color and the distances (pixels of the local frame) where it starts and is full
    #[must_use]
    pub fn fog(&self, view: &View) -> ([f32; 3], [f32; 2]) {
        let far = view.far as f32;
        let blend = self.fog_ground_blend.clamp(0.0, 1.0);

        (self.fog, [far * (1.0 - blend), far])
    }
}

/// The Earth's halo, a light blue at full strength
const HALO: [f32; 4] = [0.42, 0.66, 1.0, 1.0];

/// A halo from the page (RGB 0-1 and its strength), clamped; none without its 4 numbers
#[must_use]
pub fn halo(settings: Option<&[f32]>) -> [f32; 4] {
    match settings {
        Some(&[r, g, b, a]) => [r, g, b, a].map(|v| if v.is_finite() { v.clamp(0.0, 1.0) } else { 0.0 }),
        _ => [0.0; 4],
    }
}

/// Uniforms of the space behind the globe, as `space.wgsl` reads them
#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct SpaceUniforms {
    inverse: [f32; 16],
    eye: [f32; 4],
    east: [f32; 4],
    north: [f32; 4],
    up: [f32; 4],
    halo: [f32; 4],
}

/// Uniforms of the sky over the plane, as `atmosphere.wgsl` reads them
#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct AtmosphereUniforms {
    inverse: [f32; 16],
    sky: [f32; 4],
    horizon: [f32; 4],
    fog: [f32; 4],
}

/// One pass of the sky: its pipeline, its uniforms
struct Pass {
    pipeline: wgpu::RenderPipeline,
    uniforms: wgpu::Buffer,
    group: wgpu::BindGroup,
}

impl Pass {
    /// A full-screen triangle drawn by `fragment` of `source` (after `screen.wgsl`), blended over the target
    fn new(
        device: &wgpu::Device,
        (format, samples): (wgpu::TextureFormat, u32),
        label: &str,
        source: &str,
        size: u64,
    ) -> Self {
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some(label),
            source: wgpu::ShaderSource::Wgsl(
                format!("{}\n{SCREEN}\n{source}", crate::render::shared::view::COMMON).into(),
            ),
        });
        let (uniforms, layout, group) = render::uniforms(device, label, size);
        let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some(label),
            bind_group_layouts: &[Some(&layout)],
            immediate_size: 0,
        });
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some(label),
            layout: Some(&layout),
            vertex: wgpu::VertexState {
                module: &module,
                entry_point: Some("screen"),
                compilation_options: wgpu::PipelineCompilationOptions::default(),
                buffers: &[],
            },
            fragment: Some(wgpu::FragmentState {
                module: &module,
                entry_point: None,
                compilation_options: wgpu::PipelineCompilationOptions::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format,
                    blend: Some(BLEND),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: Some(render::no_depth()),
            multisample: render::multisample(samples),
            multiview_mask: None,
            cache: None,
        });

        Self {
            pipeline,
            uniforms,
            group,
        }
    }

    fn draw(&self, pass: &mut wgpu::RenderPass<'_>) {
        pass.set_pipeline(&self.pipeline);
        pass.set_bind_group(0, &self.group, &[]);
        pass.draw(0..3, 0..1);
    }
}

/// The sky: behind the globe (stars, halo) and, over the plane, the optional `Atmosphere`; one full-screen
/// triangle each
pub struct Sky {
    space: Pass,
    atmosphere_pass: Pass,
    /// The space behind the globe is drawn (off: none, and the atmosphere over the plane no longer fades out on the globe)
    pub enabled: bool,
    /// The atmosphere halo around the globe: RGB 0-1 and its strength, 0 for none (an airless body)
    pub halo: [f32; 4],
    /// The sky over the plane, None for none (the clear color shows)
    pub atmosphere: Option<Atmosphere>,
    /// What `prepare` set for this frame: the atmosphere drawn, the space drawn
    drawn: (bool, bool),
}

impl Sky {
    /// Both pipelines; enabled, the Earth's halo, no atmosphere
    pub fn new(device: &wgpu::Device, target: (wgpu::TextureFormat, u32)) -> Self {
        let atmosphere = format!(
            "const FOV: f32 = {FOV:?};\nconst HALF_FOV: f32 = {:?};\n{ATMOSPHERE}",
            FOV / 2.0
        );

        Self {
            space: Pass::new(device, target, "space", SPACE, size_of::<SpaceUniforms>() as u64),
            atmosphere_pass: Pass::new(
                device,
                target,
                "atmosphere",
                &atmosphere,
                size_of::<AtmosphereUniforms>() as u64,
            ),
            enabled: true,
            halo: HALO,
            atmosphere: None,
            drawn: (false, false),
        }
    }

    /// Writes the uniforms of the frame; `depth`: how far under the datum the lowest ground lies (pixels,
    /// `globe::depth`)
    pub fn prepare(&mut self, queue: &wgpu::Queue, view: &View, depth: f64) {
        let globe = &view.globe;
        let factor = if self.enabled { globe.factor } else { 0.0 };
        let atmosphere = self.atmosphere.filter(|_| factor < 1.0);

        if let Some(atmosphere) = &atmosphere {
            let [sr, sg, sb] = atmosphere.sky;
            let [hr, hg, hb] = atmosphere.horizon;
            let [fr, fg, fb] = atmosphere.fog;

            queue.write_buffer(
                &self.atmosphere_pass.uniforms,
                0,
                bytemuck::bytes_of(&AtmosphereUniforms {
                    inverse: matrix(&view.inverse),
                    sky: [sr, sg, sb, factor as f32],
                    horizon: [hr, hg, hb, atmosphere.sky_horizon_blend],
                    fog: [fr, fg, fb, atmosphere.horizon_fog_blend],
                }),
            );
        }

        let space = self.enabled && globe.factor > 0.0;

        if space {
            queue.write_buffer(
                &self.space.uniforms,
                0,
                bytemuck::bytes_of(&SpaceUniforms {
                    inverse: matrix(&view.inverse),
                    eye: axis(view.eye, globe.radius),
                    east: axis(globe.east, depth),
                    north: axis(globe.north, globe.factor),
                    up: axis(globe.up, 0.0),
                    halo: self.halo,
                }),
            );
        }
        self.drawn = (atmosphere.is_some(), space);
    }

    /// Draws what `prepare` set: the atmosphere over the plane, then space behind the globe
    pub fn draw(&self, pass: &mut wgpu::RenderPass<'_>) {
        if self.drawn.0 {
            self.atmosphere_pass.draw(pass);
        }
        if self.drawn.1 {
            self.space.draw(pass);
        }
    }
}
