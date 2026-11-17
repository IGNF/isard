//! Panoramas (`setPanorama`): the oriented images of a street-level panorama projected onto the scene. A pass over the
//! screen, once the layers are drawn, puts each pixel back in the local frame from the camera's depth of the solid
//! scene (`scene::SceneDepth`) and samples the cameras' images there (`panorama.wgsl`). The settings and the cameras'
//! matrices: `isard_core::media::panorama`. The images arrive one by one (`setPanoramaImage`), a layer each of a texture at the size
//! of the first; the engine takes them and closes them once the frame that copies them is submitted
//! (`Engine::copied_images`)

use crate::engine::Engine;
use crate::engine::analysis::viewshed::{texture_entry, uniform_entry};
use glam::DVec3;
use isard_core::media::panorama::{CAMERAS, REACH_FROM_ABOVE, Settings};
use isard_core::view::camera::View;
use wasm_bindgen::prelude::*;

/// The pass's uniforms (`panorama.wgsl`'s `Panorama`)
#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct PanoramaUniforms {
    inverse: [f32; 16],
    center: [f32; 4],
    reach: [f32; 4],
    size: [f32; 4],
    cameras: [[f32; 16]; CAMERAS],
    intrinsics: [[f32; 4]; CAMERAS],
    sizes: [[f32; 4]; CAMERAS],
    distortions: [[f32; 4]; CAMERAS],
    limits: [[f32; 4]; CAMERAS],
}

/// A panorama set by the page and its GPU side: the pass, the images
pub(in crate::engine) struct Panorama {
    settings: Settings,
    pipeline: wgpu::RenderPipeline,
    layout: wgpu::BindGroupLayout,
    uniforms: wgpu::Buffer,
    /// The cameras' images, a layer each, at the size of the first to arrive (the images of a panorama share one: a
    /// reduced set of them, smaller than their calibration, is read as well)
    images: Option<(wgpu::Texture, wgpu::TextureView)>,
    /// Images received, by camera
    loaded: Vec<bool>,
    /// The pass's group, and the camera's depth it reads
    group: Option<(wgpu::TextureView, wgpu::BindGroup)>,
}

impl Panorama {
    fn new(engine: &Engine, settings: Settings) -> Self {
        let device = &engine.gpu.device;
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("panorama"),
            entries: &[
                uniform_entry(0, wgpu::ShaderStages::FRAGMENT, false),
                // The camera's depth, read as it is; the images, filtered
                texture_entry(
                    1,
                    wgpu::TextureSampleType::Float { filterable: false },
                    wgpu::TextureViewDimension::D2,
                ),
                texture_entry(
                    2,
                    wgpu::TextureSampleType::Float { filterable: true },
                    wgpu::TextureViewDimension::D2Array,
                ),
                wgpu::BindGroupLayoutEntry {
                    binding: 3,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
            ],
        });
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("panorama"),
            source: wgpu::ShaderSource::Wgsl(
                format!(
                    "const CAMERAS: i32 = {CAMERAS};\n{}\n{}",
                    crate::render::shared::view::COMMON,
                    include_str!("panorama.wgsl")
                )
                .into(),
            ),
        });
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("panorama"),
            bind_group_layouts: &[Some(&layout)],
            immediate_size: 0,
        });
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("panorama"),
            layout: Some(&pipeline_layout),
            vertex: wgpu::VertexState {
                module: &module,
                entry_point: Some("vertex"),
                compilation_options: wgpu::PipelineCompilationOptions::default(),
                buffers: &[],
            },
            fragment: Some(wgpu::FragmentState {
                module: &module,
                entry_point: Some("fragment"),
                compilation_options: wgpu::PipelineCompilationOptions::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format: engine.gpu.config.format,
                    blend: Some(wgpu::BlendState::ALPHA_BLENDING),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: Some(crate::render::no_depth()),
            multisample: crate::render::multisample(engine.gpu.samples),
            multiview_mask: None,
            cache: None,
        });
        let loaded = vec![false; settings.cameras.len()];

        Self {
            settings,
            pipeline,
            layout,
            uniforms: device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("panorama"),
                size: size_of::<PanoramaUniforms>() as u64,
                usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            }),
            images: None,
            loaded,
            group: None,
        }
    }

    /// The frame's uniforms, seen from `view` on a canvas of `size` (device pixels); `street`: the camera at street
    /// level (`setFirstPerson`), the images reaching the backdrop
    fn write(&self, queue: &wgpu::Queue, view: &View, size: (u32, u32), street: bool) {
        let settings = &self.settings;
        let per_metre = view.pixels_per_metre(settings.position.y);
        // The panorama's east-north-up frame (metres) in the local frame (pixels), and back
        let enu = view.enu_matrix(settings.position);
        let center = enu.transform_point3(DVec3::ZERO);
        // At street level the images reach the backdrop; from above, the street around the panorama only
        let (reach, backdrop) = if street {
            (settings.radius, 1.0)
        } else {
            (REACH_FROM_ABOVE, 0.0)
        };
        let mut uniforms = PanoramaUniforms {
            inverse: crate::render::matrix(&view.inverse),
            center: [
                center.x as f32,
                center.y as f32,
                center.z as f32,
                (settings.radius * per_metre) as f32,
            ],
            reach: [
                (reach * per_metre) as f32,
                backdrop,
                settings.cameras.len() as f32,
                settings.opacity,
            ],
            size: [size.0 as f32, size.1 as f32, 0.0, 0.0],
            ..bytemuck::Zeroable::zeroed()
        };
        let matrices = settings.camera_matrices(&enu.inverse());

        for (layer, (camera, matrix)) in settings.cameras.iter().zip(matrices).enumerate() {
            // A camera whose image has not arrived: its layer -1, left out
            let image = if self.loaded.get(layer).copied().unwrap_or(false) {
                layer as f32
            } else {
                -1.0
            };

            uniforms.cameras[layer] = crate::render::matrix(&matrix);
            uniforms.intrinsics[layer] = camera.intrinsics;
            uniforms.sizes[layer] = [camera.size[0], camera.size[1], camera.size[2], image];
            uniforms.distortions[layer] = camera.distortion;
            uniforms.limits[layer] = [camera.limits[0], camera.limits[1], 0.0, 0.0];
        }
        queue.write_buffer(&self.uniforms, 0, bytemuck::bytes_of(&uniforms));
    }

    /// The pass's group, made again when the camera's `depth` changes (once the images' texture is made: it stays)
    fn bind(&mut self, (device, shared): (&wgpu::Device, &crate::render::Shared), depth: &wgpu::TextureView) {
        let Some((_, images)) = &self.images else {
            return;
        };

        if self.group.as_ref().is_none_or(|(bound, _)| bound != depth) {
            let group = device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("panorama"),
                layout: &self.layout,
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: self.uniforms.as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: wgpu::BindingResource::TextureView(depth),
                    },
                    wgpu::BindGroupEntry {
                        binding: 2,
                        resource: wgpu::BindingResource::TextureView(images),
                    },
                    wgpu::BindGroupEntry {
                        binding: 3,
                        resource: wgpu::BindingResource::Sampler(&shared.linear),
                    },
                ],
            });

            self.group = Some((depth.clone(), group));
        }
    }
}

impl Engine {
    /// Whether a panorama is set with an image: the camera's depth of the solid scene is then drawn
    pub(in crate::engine) fn wants_panorama(&self) -> bool {
        self.panorama.as_ref().is_some_and(|p| p.loaded.contains(&true))
    }

    /// The panorama's frame: its uniforms seen from `view` and its group (`depth`: the camera's depth of the solid
    /// scene)
    pub(in crate::engine) fn prepare_panorama(&mut self, view: &View, size: (u32, u32), depth: &wgpu::TextureView) {
        let street = self.camera.first_person.is_some();

        if let Some(panorama) = &mut self.panorama {
            panorama.write(&self.gpu.queue, view, size, street);
            panorama.bind((&self.gpu.device, &self.shared), depth);
        }
    }

    /// Draws the panorama's images over the frame
    pub(in crate::engine) fn draw_panorama(&self, pass: &mut wgpu::RenderPass<'_>) {
        if let Some(Panorama {
            pipeline,
            group: Some((_, group)),
            ..
        }) = &self.panorama
        {
            pass.set_pipeline(pipeline);
            pass.set_bind_group(0, group, &[]);
            pass.draw(0..3, 0..1);
        }
    }
}

#[wasm_bindgen]
impl Engine {
    /// Shows a panorama: at `lon`, `lat` (degrees) and `height` (metres above the ellipsoid), turned by `rotation`
    /// (9 numbers, row-major: its frame to east, north, up), its `cameras` (25 numbers each: rotation from the panorama
    /// frame, row-major, 9; position in it, 3; focal x, y; center x, y; skew; image width, height; principal point of
    /// the distortion x, y; its coefficients r³, r⁵, r⁷; its limit, pixels), a backdrop sphere of `radius` metres, at
    /// `opacity`. Its images come after (`setPanoramaImage`)
    ///
    /// # Errors
    ///
    /// Throws (to JavaScript) when `rotation` holds fewer than 9 numbers
    #[wasm_bindgen(js_name = setPanorama)]
    #[expect(
        clippy::too_many_arguments,
        reason = "a wasm-bindgen export: its arguments are the JavaScript API"
    )]
    pub fn set_panorama(
        &mut self,
        lon: f64,
        lat: f64,
        height: f64,
        rotation: &[f64],
        cameras: &[f64],
        radius: f64,
        opacity: f32,
    ) -> Result<(), JsValue> {
        let settings = Settings::new((lon, lat, height), rotation, cameras, radius, opacity)?;

        self.panorama = Some(Panorama::new(self, settings));
        (self.redraw)();

        Ok(())
    }

    /// The image of camera `index` of the panorama (the images sharing the size of the first), which the engine takes
    /// (closes once copied)
    #[wasm_bindgen(js_name = setPanoramaImage)]
    pub fn set_panorama_image(&mut self, index: usize, image: web_sys::ImageBitmap) {
        let Some(panorama) = self.panorama.as_mut().filter(|p| index < p.loaded.len()) else {
            image.close();
            return;
        };
        let (width, height) = (image.width(), image.height());
        let (texture, _) = panorama.images.get_or_insert_with(|| {
            let texture = self.gpu.device.create_texture(&wgpu::TextureDescriptor {
                label: Some("panorama"),
                size: wgpu::Extent3d {
                    width: width.max(1),
                    height: height.max(1),
                    depth_or_array_layers: crate::render::array_layers(panorama.loaded.len() as u32),
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: wgpu::TextureFormat::Rgba8Unorm,
                usage: wgpu::TextureUsages::TEXTURE_BINDING
                    | wgpu::TextureUsages::COPY_DST
                    | wgpu::TextureUsages::RENDER_ATTACHMENT,
                view_formats: &[],
            });
            let view = texture.create_view(&wgpu::TextureViewDescriptor {
                dimension: Some(wgpu::TextureViewDimension::D2Array),
                ..Default::default()
            });

            (texture, view)
        });

        self.gpu.queue.copy_external_image_to_texture(
            &wgpu::CopyExternalImageSourceInfo {
                source: wgpu::ExternalImageSource::ImageBitmap(image.clone()),
                origin: wgpu::Origin2d::ZERO,
                flip_y: false,
            },
            wgpu::CopyExternalImageDestInfo {
                texture,
                mip_level: 0,
                origin: wgpu::Origin3d {
                    x: 0,
                    y: 0,
                    z: index as u32,
                },
                aspect: wgpu::TextureAspect::All,
                color_space: wgpu::PredefinedColorSpace::Srgb,
                premultiplied_alpha: false,
            },
            wgpu::Extent3d {
                width: width.min(texture.width()),
                height: height.min(texture.height()),
                depth_or_array_layers: 1,
            },
        );
        panorama.loaded[index] = true;
        self.copied_images.push(image);
        (self.redraw)();
    }

    /// Removes the panorama
    #[wasm_bindgen(js_name = clearPanorama)]
    pub fn clear_panorama(&mut self) {
        if self.panorama.take().is_some() {
            (self.redraw)();
        }
    }
}
