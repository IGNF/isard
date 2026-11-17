//! Immersive sessions (`WebXR`, #185). Each eye's view is the frame's drawn as the camera's is (`Engine::render_view`),
//! into a texture of the eye's size, then laid at the eye's place in the session's target:
//!
//! - through WebGPU (`renderXrTexture`), the texture of the session's projection layer (`XRGPUBinding`), a layer of
//!   its array an eye, wrapped as a wgpu texture;
//! - on the WebGL2 fallback (`renderXr`), the session's layer (`XRWebGLLayer`): a framebuffer of the map's own WebGL2
//!   context, which wgpu draws into as an external framebuffer (the only color of a pass).
//!
//! The map stands in the session's reference space (metres, y up, the viewer looking down -z) as `placement` sets it:
//! a point of the map (longitude, latitude, altitude) at the space's origin, `lift` metres above the floor, its north
//! turned by `heading`, `scale` map metres a metre of the room (1: the city round you; 1000: a kilometre on a table).

use crate::engine::Engine;
use crate::engine::frame::Placing;
use glam::{DMat4, DVec3, DVec4};
use isard_core::view::camera::View;
use wasm_bindgen::prelude::*;
use wgpu::util::DeviceExt as _;

/// Numbers an eye takes in `renderXr` and `renderXrTexture`: its viewport (x, y, width, height, device pixels of the
/// layer), its projection (OpenGL's depth, -1 to 1) and its view (the inverse of its transform), column major
const EYE_NUMBERS: usize = 4 + 16 + 16;
/// Numbers a controller's ray takes in `renderXr`: its origin, its end (room metres), whether it ends on the map's ground
const RAY_NUMBERS: usize = 3 + 3 + 1;
/// A ray's width, metres of the room
const RAY_WIDTH: f64 = 0.004;
/// The half side of the square a ray marks the ground with, metres of the room
const MARK_HALF: f64 = 0.05;
/// A ray's color, its mark's (seen on a light ground and on a dark one)
const RAY_COLOR: [f32; 4] = [0.55, 0.8, 1.0, 1.0];
const MARK_COLOR: [f32; 4] = [0.15, 0.55, 1.0, 1.0];
/// Floats a ray's vertex takes: its clip position, its color
const RAY_VERTEX: usize = 8;

/// What an immersive session draws with: the pipeline laying an eye's texture into the layer's framebuffer, the eye's
/// texture (made again at another size), the layer's framebuffer as a texture (made again for another one)
pub struct Xr {
    layout: wgpu::BindGroupLayout,
    module: wgpu::ShaderModule,
    /// Laying an eye into a target of each format (the layer's framebuffer's, the canvas's)
    pipelines: Vec<(wgpu::TextureFormat, wgpu::RenderPipeline)>,
    /// Drawing the controllers' rays over an eye, into a target of each format
    ray_pipelines: Vec<(wgpu::TextureFormat, wgpu::RenderPipeline)>,
    sampler: wgpu::Sampler,
    eye: Option<((u32, u32), wgpu::TextureView)>,
    #[cfg(feature = "webgl")]
    layer: Option<(web_sys::WebGlFramebuffer, (u32, u32), wgpu::TextureView)>,
}

/// The layer's framebuffer's format, as WebGL's default framebuffers are
#[cfg(feature = "webgl")]
const LAYER_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;

const LAY: &str = r"
@group(0) @binding(0) var eye: texture_2d<f32>;
@group(0) @binding(1) var eye_sampler: sampler;

struct Out {
  @builtin(position) position: vec4<f32>,
  @location(0) uv: vec2<f32>,
}

@vertex
fn vertex(@builtin(vertex_index) i: u32) -> Out {
  let p = fullscreen(i);

  return Out(vec4<f32>(p, 0.0, 1.0), vec2<f32>(0.5 + 0.5 * p.x, 0.5 - 0.5 * p.y));
}

@fragment
fn fragment(in: Out) -> @location(0) vec4<f32> {
  return textureSampleLevel(eye, eye_sampler, in.uv, 0.0);
}

struct Ray {
  @builtin(position) position: vec4<f32>,
  @location(0) color: vec4<f32>,
}

@vertex
fn ray_vertex(@location(0) position: vec4<f32>, @location(1) color: vec4<f32>) -> Ray {
  return Ray(position, color);
}

@fragment
fn ray_fragment(in: Ray) -> @location(0) vec4<f32> {
  return in.color;
}
";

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
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("xr eye"),
            source: wgpu::ShaderSource::Wgsl(format!("{}\n{LAY}", crate::render::shared::view::COMMON).into()),
        });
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
            #[cfg(feature = "webgl")]
            layer: None,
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

    /// The layer's framebuffer as a texture wgpu draws into
    #[cfg(feature = "webgl")]
    fn layer(
        &mut self,
        device: &wgpu::Device,
        framebuffer: &web_sys::WebGlFramebuffer,
        size: (u32, u32),
    ) -> wgpu::TextureView {
        if let Some((at, at_size, view)) = &self.layer
            && at == framebuffer
            && *at_size == size
        {
            return view.clone();
        }

        let desc = wgpu::TextureDescriptor {
            label: Some("xr layer"),
            size: wgpu::Extent3d {
                width: size.0,
                height: size.1,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: LAYER_FORMAT,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            view_formats: &[],
        };
        let hal_desc = wgpu::hal::TextureDescriptor {
            label: Some("xr layer"),
            size: desc.size,
            mip_level_count: 1,
            sample_count: 1,
            dimension: desc.dimension,
            format: desc.format,
            usage: wgpu::TextureUses::COLOR_TARGET,
            memory_flags: wgpu::hal::MemoryFlags::empty(),
            view_formats: Vec::new(),
        };
        // SAFETY: the framebuffer is the session layer's, of this device's WebGL2 context, of `size` and a color format
        let texture = unsafe {
            let hal = device
                .as_hal::<wgpu::hal::api::Gles>()
                .map(|device| device.texture_from_external_framebuffer(framebuffer.clone(), &hal_desc));

            hal.map(|t| {
                device.create_texture_from_hal::<wgpu::hal::api::Gles>(t, &desc, wgpu::TextureUses::UNINITIALIZED)
            })
        };
        let Some(texture) = texture else {
            return self
                .eye
                .as_ref()
                .map_or_else(|| unreachable_view(device), |(_, v)| v.clone());
        };
        let view = texture.create_view(&wgpu::TextureViewDescriptor::default());

        self.layer = Some((framebuffer.clone(), size, view.clone()));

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

/// The controllers' rays as seen by an eye (its `projection` and `view`, of the room): each a ribbon `RAY_WIDTH` wide
/// facing the eye, and a square on the ground where it ends on it; vertices in clip space (`RAY_VERTEX` floats each)
fn ray_vertices((projection, view): (DMat4, DMat4), rays: &[f64]) -> Vec<f32> {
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

/// A view no pass draws into, should the layer's framebuffer not be wrapped (never on the fallback)
#[cfg(feature = "webgl")]
fn unreachable_view(device: &wgpu::Device) -> wgpu::TextureView {
    device
        .create_texture(&wgpu::TextureDescriptor {
            label: Some("xr none"),
            size: wgpu::Extent3d {
                width: 1,
                height: 1,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: LAYER_FORMAT,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            view_formats: &[],
        })
        .create_view(&wgpu::TextureViewDescriptor::default())
}

/// The map's frame for an eye: `base` (the camera's) seen from the eye's `view` (its pose's inverse) through its
/// `projection`, the session's space placed by `placement` (longitude, latitude, altitude, scale, heading, lift), the eye
/// `height` CSS pixels high (the tiles' sizes on screen)
fn eye_view(base: &View, (projection, view): (DMat4, DMat4), placement: [f64; 6], height: f64) -> View {
    let [lon, lat, altitude, scale, heading, lift] = placement;
    // The room's axes to east, north, up: x east, -z north, y up, the north turned by the heading, metres scaled
    let axes = DMat4::from_cols(DVec4::X, DVec4::Z, DVec4::NEG_Y, DVec4::W);
    let room = base.enu_matrix(DVec3::new(lon, lat, altitude))
        * DMat4::from_rotation_z(-heading.to_radians())
        * DMat4::from_scale(DVec3::splat(scale))
        * axes
        * DMat4::from_translation(DVec3::new(0.0, -lift, 0.0));
    let to_room = room.inverse();
    let view_proj = projection * view * to_room;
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

/// The field of view of a controller's ray as the picking sees it (radians): its middle pixel a hair wide
const RAY_FOV: f64 = 0.02;

/// The map's frame seen along a controller's ray (`ray`: its origin and direction, metres of the room), the session's
/// space placed by `placement`, through a narrow view of `size` CSS pixels whose middle pixel is the ray: what the
/// picking draws for it. None for a ray of no direction
pub(in crate::engine) fn ray_view(base: &View, ray: [f64; 6], placement: [f64; 6], size: (f64, f64)) -> Option<View> {
    let [ox, oy, oz, dx, dy, dz] = ray;
    let (origin, direction) = (DVec3::new(ox, oy, oz), DVec3::new(dx, dy, dz).try_normalize()?);
    // Up the room, or along its forward for a ray straight up or down
    let up = if direction.y.abs() > 0.99 {
        DVec3::NEG_Z
    } else {
        DVec3::Y
    };
    let view = glam::dcamera::rh::view::look_to_mat4(origin, direction, up);
    let projection = glam::dcamera::rh::proj::opengl::perspective(RAY_FOV, size.0 / size.1.max(1.0), 0.05, 100_000.0);

    Some(eye_view(base, (projection, view), placement, size.1))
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
        let device = self.gpu.device.clone();
        let base = self.camera.view();
        let (css_width, css_height) = (self.camera.width, self.camera.height);
        let mut loading = false;

        for (k, eye) in eyes.as_chunks::<EYE_NUMBERS>().0.iter().enumerate() {
            let Some((target, [x, y, w, h])) = target(k, [eye[0], eye[1], eye[2], eye[3]]) else {
                continue;
            };
            let matrix = |at: usize| DMat4::from_cols_slice(&eye[at..at + 16]);
            let size = (w.max(1.0) as u32, h.max(1.0) as u32);
            let eye_texture = xr.eye(&device, size, self.gpu.config.format);
            let view = eye_view(&base, (matrix(4), matrix(20)), placement, h / self.pixel_ratio);
            let rays = ray_vertices((matrix(4), matrix(20)), rays);

            // The eye's size as the camera's while it is drawn (the labels placed, the tiles sized on it)
            (self.camera.width, self.camera.height) = (w / self.pixel_ratio, h / self.pixel_ratio);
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
            self.gpu.queue.submit([encoder.finish()]);
        }
        (self.camera.width, self.camera.height) = (css_width, css_height);

        loading
    }
}

#[wasm_bindgen]
impl Engine {
    /// Draws an immersive session's frame into the texture of its projection layer (`texture`, the `GPUTexture` an
    /// `XRGPUBinding` gives: `width` × `height` device pixels, `layers` layers, of `format`, e.g. `"rgba8unorm"`): each
    /// eye of `eyes` (`EYE_NUMBERS` each: its viewport from the top left, its projection with OpenGL's depth, its view)
    /// into the layer `eye_layers` gives it, the map placed by `placement` (longitude, latitude, altitude, scale,
    /// heading, lift; see `engine::xr`), the controllers' `rays` over it (`RAY_NUMBERS` each: origin, end, whether on
    /// the ground). Whether tiles are still loading. Through WebGPU only (its device the binding's)
    #[cfg(not(feature = "webgl"))]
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

        if self.gpu.device.as_webgpu().is_none() {
            return false;
        }

        // Of the binding's device, as WebXR made it: alive through the session's frame, whose commands are submitted
        // within it; never destroyed by wgpu
        let texture = self.gpu.device.create_texture_from_webgpu_handle(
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
        let device = self.gpu.device.clone();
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

    /// Draws an immersive session's frame into its layer's `framebuffer` (`width` × `height` device pixels): each eye
    /// of `eyes` (`EYE_NUMBERS` each: its viewport, its projection, its view), the map placed by `placement`
    /// (longitude, latitude, altitude, scale, heading, lift; see `engine::xr`), the controllers' `rays` over it
    /// (`RAY_NUMBERS` each: origin, end, whether on the ground); no framebuffer: the canvas's own (`WebXR`'s default
    /// framebuffer, a polyfill's). Whether tiles are still loading. On the WebGL2 fallback only (its context the layer's)
    #[cfg(feature = "webgl")]
    #[wasm_bindgen(js_name = renderXr)]
    #[expect(
        clippy::needless_pass_by_value,
        reason = "a wasm-bindgen export: JavaScript hands its framebuffer over"
    )]
    pub fn render_xr(
        &mut self,
        framebuffer: Option<web_sys::WebGlFramebuffer>,
        width: u32,
        height: u32,
        eyes: &[f64],
        placement: &[f64],
        rays: &[f64],
    ) -> bool {
        let Ok(placement) = <[f64; 6]>::try_from(placement) else {
            return false;
        };
        let device = self.gpu.device.clone();
        let mut xr = self.xr.take().unwrap_or_else(|| Xr::new(&device));
        // The layer's framebuffer, or the canvas at the layer's size, presented once both eyes are in it
        let canvas = framebuffer.is_none().then(|| {
            self.gpu.resize_surface((width, height));
            match self.gpu.surface.get_current_texture() {
                wgpu::CurrentSurfaceTexture::Success(frame) | wgpu::CurrentSurfaceTexture::Suboptimal(frame) => {
                    Some(frame)
                }
                _ => None,
            }
        });
        let (layer, format) = match (&framebuffer, &canvas) {
            (Some(framebuffer), _) => (xr.layer(&device, framebuffer, (width, height)), LAYER_FORMAT),
            (None, Some(Some(frame))) => (
                frame.texture.create_view(&wgpu::TextureViewDescriptor::default()),
                self.gpu.config.format,
            ),
            _ => {
                self.xr = Some(xr);

                return false;
            }
        };
        // WebXR's viewports from the layer's bottom, wgpu's from its top; both eyes in the layer, cleared once
        let target = |k: usize, [x, y, w, h]: [f64; 4]| {
            Some((
                Target {
                    view: layer.clone(),
                    format,
                    clear: k == 0,
                },
                [x, f64::from(height) - y - h, w, h],
            ))
        };
        let loading = self.draw_eyes(&mut xr, (eyes, placement, rays), target);

        self.xr = Some(xr);
        if let Some(Some(frame)) = canvas {
            self.gpu.queue.present(frame);
        }

        loading
    }
}
