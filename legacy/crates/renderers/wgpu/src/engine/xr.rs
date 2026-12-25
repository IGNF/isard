//! Immersive sessions (`WebXR`, #185). Each eye's view is the frame's drawn as the camera's is (`Engine::render_view`),
//! into a texture of the eye's size, then laid at the eye's place in the session's target (`renderXrTexture`): the
//! texture of the session's projection layer (`XRGPUBinding`), a layer of its array an eye, wrapped as a wgpu texture.
//!
//! The map stands in the session's reference space (metres, y up, the viewer looking down -z) as `placement` sets it:
//! a point of the map (longitude, latitude, altitude) at the space's origin, `lift` metres above the floor, its north
//! turned by `heading`, `scale` map metres a metre of the room (1: the city round you; 1000: a kilometre on a table).

use crate::engine::Engine;
use crate::engine::frame::Placing;
use crate::render::shaders;
use glam::DMat4;
use isard_graphic_engine::shaders::Shader;
use isard_map::camera::eyes::{RAY_VERTEX, eye_view, ray_vertices};
use wasm_bindgen::prelude::*;
use wgpu::util::DeviceExt as _;

/// Numbers an eye takes in `renderXrTexture`: its viewport (x, y, width, height, device pixels of the
/// layer), its projection (OpenGL's depth, -1 to 1) and its view (the inverse of its transform), column major
const EYE_NUMBERS: usize = 4 + 16 + 16;
/// What an immersive session draws with: the pipeline laying an eye's texture into the layer's framebuffer, the eye's
/// texture (made again at another size), the layer's framebuffer as a texture (made again for another one)
pub struct Xr {
    layout: wgpu::BindGroupLayout,
    module: wgpu::ShaderModule,
    /// Laying an eye into a target of each format (the projection layer's)
    pipelines: Vec<(wgpu::TextureFormat, wgpu::RenderPipeline)>,
    /// Drawing the controllers' rays over an eye, into a target of each format
    ray_pipelines: Vec<(wgpu::TextureFormat, wgpu::RenderPipeline)>,
    sampler: wgpu::Sampler,
    eye: Option<((u32, u32), wgpu::TextureView)>,
}

impl Xr {
    fn new(device: &wgpu::Device) -> Self {
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("xr eye"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
            ],
        });
        let module = shaders::module(device, &Shader::XrEye);
        Self {
            layout,
            module,
            pipelines: Vec::new(),
            ray_pipelines: Vec::new(),
            sampler: device.create_sampler(&wgpu::SamplerDescriptor {
                label: Some("xr eye"),
                mag_filter: wgpu::FilterMode::Linear,
                min_filter: wgpu::FilterMode::Linear,
                ..Default::default()
            }),
            eye: None,
        }
    }

    /// The pipeline laying an eye into a target of `format`
    fn pipeline(&mut self, device: &wgpu::Device, format: wgpu::TextureFormat) -> wgpu::RenderPipeline {
        if let Some((_, pipeline)) = self.pipelines.iter().find(|(f, _)| *f == format) {
            return pipeline.clone();
        }

        let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("xr eye"),
            bind_group_layouts: &[Some(&self.layout)],
            immediate_size: 0,
        });
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("xr eye"),
            layout: Some(&layout),
            vertex: wgpu::VertexState {
                module: &self.module,
                entry_point: Some("vertex"),
                compilation_options: wgpu::PipelineCompilationOptions::default(),
                buffers: &[],
            },
            fragment: Some(wgpu::FragmentState {
                module: &self.module,
                entry_point: Some("fragment"),
                compilation_options: wgpu::PipelineCompilationOptions::default(),
                targets: &[Some(format.into())],
            }),
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            multiview_mask: None,
            cache: None,
        });

        self.pipelines.push((format, pipeline.clone()));

        pipeline
    }

    /// The pipeline drawing the rays (their vertices in clip space, colored) into a target of `format`
    fn ray_pipeline(&mut self, device: &wgpu::Device, format: wgpu::TextureFormat) -> wgpu::RenderPipeline {
        if let Some((_, pipeline)) = self.ray_pipelines.iter().find(|(f, _)| *f == format) {
            return pipeline.clone();
        }

        let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("xr rays"),
            bind_group_layouts: &[],
            immediate_size: 0,
        });
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("xr rays"),
            layout: Some(&layout),
            vertex: wgpu::VertexState {
                module: &self.module,
                entry_point: Some("ray_vertex"),
                compilation_options: wgpu::PipelineCompilationOptions::default(),
                buffers: &[Some(wgpu::VertexBufferLayout {
                    array_stride: (RAY_VERTEX * 4) as u64,
                    step_mode: wgpu::VertexStepMode::Vertex,
                    attributes: &wgpu::vertex_attr_array![0 => Float32x4, 1 => Float32x4],
                })],
            },
            fragment: Some(wgpu::FragmentState {
                module: &self.module,
                entry_point: Some("ray_fragment"),
                compilation_options: wgpu::PipelineCompilationOptions::default(),
                targets: &[Some(format.into())],
            }),
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            multiview_mask: None,
            cache: None,
        });

        self.ray_pipelines.push((format, pipeline.clone()));

        pipeline
    }

    /// The eye's texture at `size`, in the canvas's format (the frame's pipelines draw into it)
    fn eye(&mut self, device: &wgpu::Device, size: (u32, u32), format: wgpu::TextureFormat) -> wgpu::TextureView {
        if let Some((at, view)) = &self.eye
            && *at == size
        {
            return view.clone();
        }

        let view = device
            .create_texture(&wgpu::TextureDescriptor {
                label: Some("xr eye"),
                size: wgpu::Extent3d {
                    width: size.0,
                    height: size.1,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
                view_formats: &[],
            })
            .create_view(&wgpu::TextureViewDescriptor::default());

        self.eye = Some((size, view.clone()));

        view
    }

    /// Lays the eye's texture at `viewport` (x, y from the target's top left, width, height) of the target, cleared
    /// first with `clear`
    fn lay(
        &mut self,
        (device, encoder): (&wgpu::Device, &mut wgpu::CommandEncoder),
        (eye, target): (&wgpu::TextureView, &Target),
        [x, y, w, h]: [f32; 4],
        rays: &[f32],
    ) {
        let (layer, format) = (&target.view, target.format);
        let pipeline = self.pipeline(device, format);
        let rays = (!rays.is_empty()).then(|| {
            let buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("xr rays"),
                contents: bytemuck::cast_slice(rays),
                usage: wgpu::BufferUsages::VERTEX,
            });

            (
                self.ray_pipeline(device, format),
                buffer,
                (rays.len() / RAY_VERTEX) as u32,
            )
        });
        let group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("xr eye"),
            layout: &self.layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(eye),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::Sampler(&self.sampler),
                },
            ],
        });
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("xr layer"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: layer,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: if target.clear {
                        wgpu::LoadOp::Clear(wgpu::Color::BLACK)
                    } else {
                        wgpu::LoadOp::Load
                    },
                    store: wgpu::StoreOp::Store,
                },
            })],
            ..Default::default()
        });

        pass.set_viewport(x, y, w, h, 0.0, 1.0);
        pass.set_pipeline(&pipeline);
        pass.set_bind_group(0, &group, &[]);
        pass.draw(0..3, 0..1);
        // The rays over the eye's map, with no depth: always seen, as a pointer is
        if let Some((pipeline, buffer, count)) = &rays {
            pass.set_pipeline(pipeline);
            pass.set_vertex_buffer(0, buffer.slice(..));
            pass.draw(0..*count, 0..1);
        }
    }
}

/// Where an eye is laid: a view of the session's target, its format, whether the pass clears it first
struct Target {
    view: wgpu::TextureView,
    format: wgpu::TextureFormat,
    clear: bool,
}

impl Engine {
    /// Draws each eye of `eyes` (`EYE_NUMBERS` each) into a texture of its size, then lays it into its target
    /// (`target`: of the eye's index, its viewport from the top left, and the eye's numbers), the controllers' `rays`
    /// over it. Whether tiles are still loading
    fn draw_eyes(
        &mut self,
        xr: &mut Xr,
        (eyes, placement, rays): (&[f64], [f64; 6], &[f64]),
        target: impl Fn(usize, [f64; 4]) -> Option<(Target, [f64; 4])>,
    ) -> bool {
        self.release_freed();

        let device = self.wgpu.device.device.clone();
        self.map.map.nav.update_views();
        let base = self.map.map.nav.view.clone();
        let (css_width, css_height) = (self.map.map.nav.camera.width, self.map.map.nav.camera.height);
        let mut loading = false;

        // The vector tiles the native threads finished, uploaded by each eye's frame within its own budget
        let host = self.layer_host();

        self.map
            .vector_tiles
            .take_results(&mut self.map.map.layers, isard_system::platform::now(), &host);
        for (k, eye) in eyes.as_chunks::<EYE_NUMBERS>().0.iter().enumerate() {
            let Some((target, [x, y, w, h])) = target(k, [eye[0], eye[1], eye[2], eye[3]]) else {
                continue;
            };
            let matrix = |at: usize| DMat4::from_cols_slice(&eye[at..at + 16]);
            let size = (w.max(1.0) as u32, h.max(1.0) as u32);
            let eye_texture = xr.eye(&device, size, self.wgpu.device.config.format);
            let view = eye_view(&base, (matrix(4), matrix(20)), placement, h / self.pixel_ratio);
            let rays = ray_vertices((matrix(4), matrix(20)), rays);

            // The eye's size as the camera's while it is drawn (the labels placed, the tiles sized on it)
            (self.map.map.nav.camera.width, self.map.map.nav.camera.height) =
                (w / self.pixel_ratio, h / self.pixel_ratio);
            isard_graphic_engine::renderer::frame::upload(self);
            loading |= self.render_view(
                &view,
                size,
                Some(&eye_texture),
                if k == 0 { Placing::Eye } else { Placing::Kept },
            );

            let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor::default());

            xr.lay(
                (&device, &mut encoder),
                (&eye_texture, &target),
                [x as f32, y as f32, w as f32, h as f32],
                &rays,
            );
            self.wgpu.device.queue.submit([encoder.finish()]);
        }
        (self.map.map.nav.camera.width, self.map.map.nav.camera.height) = (css_width, css_height);

        loading
    }
}

#[wasm_bindgen]
impl Engine {
    /// Draws an immersive session's frame into the texture of its projection layer (`texture`, the `GPUTexture` an
    /// `XRGPUBinding` gives: `width` × `height` device pixels, `layers` layers, of `format`, e.g. `"rgba8unorm"`): each
    /// eye of `eyes` (`EYE_NUMBERS` each: its viewport from the top left, its projection with OpenGL's depth, its view)
    /// into the layer `eye_layers` gives it, the map placed by `placement` (longitude, latitude, altitude, scale,
    /// heading, lift; see `engine::xr`), the controllers' `rays` over it (`isard_map::camera::eyes::ray_vertices`:
    /// origin, end, whether on the ground). Whether tiles are still loading. Through WebGPU only (its device the binding's)
    #[wasm_bindgen(js_name = renderXrTexture)]
    #[expect(
        clippy::too_many_arguments,
        reason = "a wasm-bindgen export: the layer's texture as WebXR gives it"
    )]
    pub fn render_xr_texture(
        &mut self,
        texture: wgpu::webgpu::GpuTexture,
        format: &str,
        width: u32,
        height: u32,
        layers: u32,
        eyes: &[f64],
        eye_layers: &[u32],
        placement: &[f64],
        rays: &[f64],
    ) -> bool {
        let Ok(placement) = <[f64; 6]>::try_from(placement) else {
            return false;
        };
        // The color formats a projection layer may have
        let format = match format {
            "rgba8unorm" => wgpu::TextureFormat::Rgba8Unorm,
            "bgra8unorm" => wgpu::TextureFormat::Bgra8Unorm,
            "rgba16float" => wgpu::TextureFormat::Rgba16Float,
            _ => return false,
        };

        if self.wgpu.device.device.as_webgpu().is_none() {
            return false;
        }

        // Of the binding's device, as WebXR made it: alive through the session's frame, whose commands are submitted
        // within it; never destroyed by wgpu
        let texture = self.wgpu.device.device.create_texture_from_webgpu_handle(
            texture,
            &wgpu::TextureDescriptor {
                label: Some("xr layer"),
                size: wgpu::Extent3d {
                    width,
                    height,
                    depth_or_array_layers: layers.max(1),
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
                view_formats: &[],
            },
            None,
        );
        let device = self.wgpu.device.device.clone();
        let mut xr = self.xr.take().unwrap_or_else(|| Xr::new(&device));
        // Each eye into its layer, cleared by the first eye laid in it
        let target = |k: usize, viewport: [f64; 4]| {
            let layer = *eye_layers.get(k)?;
            let view = texture.create_view(&wgpu::TextureViewDescriptor {
                label: Some("xr eye layer"),
                dimension: Some(wgpu::TextureViewDimension::D2),
                base_array_layer: layer,
                array_layer_count: Some(1),
                ..Default::default()
            });

            Some((
                Target {
                    view,
                    format,
                    clear: !eye_layers[..k].contains(&layer),
                },
                viewport,
            ))
        };
        let loading = self.draw_eyes(&mut xr, (eyes, placement, rays), target);

        self.xr = Some(xr);

        loading
    }
}
