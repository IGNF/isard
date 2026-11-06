//! Custom layers: the page's own WebGPU drawing (raw WebGPU, three.js…) at its place among the layers. wgpu cannot hand
//! its render pass over to JavaScript: the page draws into targets of the layer instead, before the frame's pass, with
//! the engine's `GPUDevice`. The layer's color is cleared, its depth (`'3d'` mode) filled with the camera's depth of the
//! solid scene so that the relief and the 3D layers hide what the page draws; the page's callback encodes and submits
//! its passes into them; in the frame's pass, at the layer's place, what it drew is laid over the frame (premultiplied).
//! Meanwhile `Engine.customMatrix` turns a position into the model-view-projection matrix of a local east-north-up frame
//! in metres there (WebGPU's clip depth, 0 to 1), made in f64 relative to the camera: exact at any zoom.
//!
//! On the WebGL2 fallback there is no `GPUDevice`: the layer draws nothing (the page warns once).

use crate::engine::Engine;
use crate::js;
use crate::layer::{Encode, Frame, FramePass, Layer};
use geo::view::camera::View;
use std::cell::Cell;
use wasm_bindgen::prelude::*;

thread_local! {
    /// The view of the frame while a custom layer's callback runs, None otherwise (`Engine::custom_matrix`)
    static VIEW: Cell<Option<View>> = const { Cell::new(None) };
}

/// The format of what the page draws, and of its depth (copyable, unlike `depth24plus`: a library's own depth target
/// can be filled from it)
const COLOR: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;
const DEPTH: wgpu::TextureFormat = wgpu::TextureFormat::Depth32Float;

/// The layer's targets at the canvas's size: the color, the depth (`'3d'`), the groups filling the depth from the
/// scene's (and the scene's depth it reads) and laying the color over the frame
struct Targets {
    size: (u32, u32),
    color: wgpu::Texture,
    depth: Option<(wgpu::Texture, wgpu::TextureView)>,
    fill: Option<(wgpu::TextureView, wgpu::BindGroup)>,
    over: wgpu::BindGroup,
}

/// A layer drawn by the page
pub struct CustomLayer {
    /// `(target) => void`, which never throws (the package catches the page's errors)
    render: js_sys::Function,
    /// Draws with the depth of the solid scene (`'3d'`)
    depth: bool,
    layouts: (wgpu::BindGroupLayout, wgpu::BindGroupLayout),
    /// Filling the depth, laying the color over the frame
    pipelines: (wgpu::RenderPipeline, wgpu::RenderPipeline),
    targets: Option<Targets>,
}

/// A layout of one texture read with `textureLoad` at `binding`
fn texture_layout(device: &wgpu::Device, binding: u32) -> wgpu::BindGroupLayout {
    device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("custom layer"),
        entries: &[wgpu::BindGroupLayoutEntry {
            binding,
            visibility: wgpu::ShaderStages::FRAGMENT,
            ty: wgpu::BindingType::Texture {
                sample_type: wgpu::TextureSampleType::Float { filterable: false },
                view_dimension: wgpu::TextureViewDimension::D2,
                multisampled: false,
            },
            count: None,
        }],
    })
}

impl CustomLayer {
    fn new(engine: &Engine, render: js_sys::Function, depth: bool) -> Self {
        let device = &engine.gpu.device;
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("custom layer"),
            source: wgpu::ShaderSource::Wgsl(include_str!("custom.wgsl").into()),
        });
        let layouts = (texture_layout(device, 0), texture_layout(device, 1));
        let pipeline =
            |layout: &wgpu::BindGroupLayout,
             fragment: &str,
             target: wgpu::ColorTargetState,
             (depth_stencil, multisample): (Option<wgpu::DepthStencilState>, wgpu::MultisampleState)| {
                let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                    label: Some("custom layer"),
                    bind_group_layouts: &[Some(layout)],
                    immediate_size: 0,
                });

                device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                    label: Some("custom layer"),
                    layout: Some(&pipeline_layout),
                    vertex: wgpu::VertexState {
                        module: &module,
                        entry_point: Some("vertex"),
                        compilation_options: wgpu::PipelineCompilationOptions::default(),
                        buffers: &[],
                    },
                    fragment: Some(wgpu::FragmentState {
                        module: &module,
                        entry_point: Some(fragment),
                        compilation_options: wgpu::PipelineCompilationOptions::default(),
                        targets: &[Some(target)],
                    }),
                    primitive: wgpu::PrimitiveState::default(),
                    depth_stencil,
                    multisample,
                    multiview_mask: None,
                    cache: None,
                })
            };
        let fill = pipeline(
            &layouts.0,
            "fragment_fill",
            wgpu::ColorTargetState {
                format: COLOR,
                blend: None,
                write_mask: wgpu::ColorWrites::empty(),
            },
            (
                Some(wgpu::DepthStencilState {
                    format: DEPTH,
                    depth_write_enabled: Some(true),
                    depth_compare: Some(wgpu::CompareFunction::Always),
                    stencil: wgpu::StencilState::default(),
                    bias: wgpu::DepthBiasState::default(),
                }),
                wgpu::MultisampleState::default(),
            ),
        );
        let over = pipeline(
            &layouts.1,
            "fragment_over",
            wgpu::ColorTargetState {
                format: engine.gpu.config.format,
                blend: Some(wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING),
                write_mask: wgpu::ColorWrites::ALL,
            },
            (
                Some(crate::render::no_depth()),
                crate::render::multisample(engine.gpu.samples),
            ),
        );

        Self {
            render,
            depth,
            layouts,
            pipelines: (fill, over),
            targets: None,
        }
    }

    /// The targets at the canvas's `size`, made again when it changes
    fn targets(&mut self, device: &wgpu::Device, size: (u32, u32)) {
        if self.targets.as_ref().is_some_and(|t| t.size == size) {
            return;
        }

        let texture = |label, format| {
            device.create_texture(&wgpu::TextureDescriptor {
                label: Some(label),
                size: wgpu::Extent3d {
                    width: size.0,
                    height: size.1,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT
                    | wgpu::TextureUsages::TEXTURE_BINDING
                    | wgpu::TextureUsages::COPY_SRC
                    | wgpu::TextureUsages::COPY_DST,
                view_formats: &[],
            })
        };
        let color = texture("custom layer", COLOR);
        let over = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("custom layer"),
            layout: &self.layouts.1,
            entries: &[wgpu::BindGroupEntry {
                binding: 1,
                resource: wgpu::BindingResource::TextureView(
                    &color.create_view(&wgpu::TextureViewDescriptor::default()),
                ),
            }],
        });
        let depth = self.depth.then(|| {
            let depth = texture("custom layer depth", DEPTH);
            let view = depth.create_view(&wgpu::TextureViewDescriptor::default());

            (depth, view)
        });

        self.targets = Some(Targets {
            size,
            color,
            depth,
            fill: None,
            over,
        });
    }

    /// Clears the color, fills the depth from the scene's (`'3d'`)
    fn clear(&self, device: &wgpu::Device, queue: &wgpu::Queue, targets: &Targets) {
        let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("custom layer"),
        });

        {
            let color = targets.color.create_view(&wgpu::TextureViewDescriptor::default());
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("custom layer"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &color,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: targets.depth.as_ref().map(|(_, view)| {
                    wgpu::RenderPassDepthStencilAttachment {
                        view,
                        depth_ops: Some(wgpu::Operations {
                            load: wgpu::LoadOp::Clear(1.0),
                            store: wgpu::StoreOp::Store,
                        }),
                        stencil_ops: None,
                    }
                }),
                ..Default::default()
            });

            if let (Some(_), Some((_, group))) = (&targets.depth, &targets.fill) {
                pass.set_pipeline(&self.pipelines.0);
                pass.set_bind_group(0, group, &[]);
                pass.draw(0..3, 0..1);
            }
        }
        queue.submit([encoder.finish()]);
    }
}

impl Layer for CustomLayer {
    fn prepare(&mut self, frame: &Frame) -> bool {
        let size = (
            (frame.camera.width * frame.pixel_ratio).round().max(1.0) as u32,
            (frame.camera.height * frame.pixel_ratio).round().max(1.0) as u32,
        );

        self.targets(frame.device, size);

        let layout = &self.layouts.0;

        if let (Some(targets), Some(scene)) = (self.targets.as_mut().filter(|t| t.depth.is_some()), frame.scene_depth)
            && targets.fill.as_ref().is_none_or(|(bound, _)| bound != scene)
        {
            let group = frame.device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("custom layer"),
                layout,
                entries: &[wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(scene),
                }],
            });

            targets.fill = Some((scene.clone(), group));
        }

        false
    }

    fn wants_scene_depth(&self) -> bool {
        self.depth
    }

    fn draws_page(&self) -> bool {
        true
    }

    fn draw_page(&self, (device, queue): (&wgpu::Device, &wgpu::Queue), view: &View) {
        let (Some(targets), Some(gpu)) = (&self.targets, device.as_webgpu()) else {
            return;
        };

        self.clear(device, queue, targets);

        let texture = |t: &wgpu::Texture| t.as_webgpu().map_or(JsValue::UNDEFINED, |t| t.clone().into());
        let target = js::object(&[
            ("device", gpu.clone().into()),
            ("color", texture(&targets.color)),
            ("format", JsValue::from_str("rgba8unorm")),
            (
                "depth",
                targets.depth.as_ref().map_or(JsValue::UNDEFINED, |(d, _)| texture(d)),
            ),
            ("depthFormat", JsValue::from_str("depth32float")),
            ("width", targets.size.0.into()),
            ("height", targets.size.1.into()),
        ]);

        VIEW.set(Some(view.clone()));

        let _ = self.render.call1(&JsValue::NULL, &target);

        VIEW.set(None);
    }

    fn encode(&self, pass: &mut FramePass<'_>, _encode: &Encode) {
        let Some(targets) = &self.targets else {
            return;
        };
        let pass = pass.render();

        pass.set_pipeline(&self.pipelines.1);
        pass.set_bind_group(0, &targets.over, &[]);
        pass.draw(0..3, 0..1);
    }
}

/// A custom layer on the WebGL2 fallback: in its place among the layers, drawing nothing
struct Absent;

impl Layer for Absent {
    fn prepare(&mut self, _frame: &Frame) -> bool {
        false
    }

    fn encode(&self, _pass: &mut FramePass<'_>, _encode: &Encode) {}
}

#[wasm_bindgen]
impl Engine {
    /// Model-view-projection matrix (16 numbers, column-major, WebGPU's clip depth from 0 to 1) of the local frame at a
    /// longitude, latitude (degrees) and altitude (metres): x east, y north, z up, in metres. Undefined outside the
    /// callback of a custom layer. Static: the engine is borrowed while it draws
    #[wasm_bindgen(js_name = customMatrix)]
    #[must_use]
    pub fn custom_matrix(lon: f64, lat: f64, altitude: f64) -> Option<Vec<f32>> {
        // Taken out and put back: no borrow to track
        let view = VIEW.take();
        let matrix = view.as_ref().map(|view| {
            crate::render::clip_matrix(&(view.view_proj * view.enu_matrix(glam::DVec3::new(lon, lat, altitude))))
        });

        VIEW.set(view);

        Some(matrix?.to_vec())
    }

    /// The `GPUDevice` the engine draws with, for the custom layers' objects; undefined on the WebGL2 fallback
    #[wasm_bindgen(js_name = gpuDevice, unchecked_return_type = "GPUDevice | undefined")]
    #[must_use]
    pub fn gpu_device(&self) -> JsValue {
        self.gpu
            .device
            .as_webgpu()
            .map_or(JsValue::UNDEFINED, |d| d.clone().into())
    }

    /// A layer drawn by the page: `render(target)` is called before every frame's pass with its targets (the device,
    /// the color, the depth in `'3d'`: `customMatrix` gives the matrices of that frame meanwhile), what it drew laid over
    /// the frame at the layer's place; `depth`: with the depth of the solid scene (`'3d'` mode)
    #[wasm_bindgen(js_name = addCustomLayer)]
    pub fn add_custom_layer(
        &mut self,
        #[wasm_bindgen(unchecked_param_type = "(target: CustomTarget) => void")] render: js_sys::Function,
        depth: bool,
    ) -> u32 {
        // Nothing on the WebGL2 fallback: no device for the page (it warns)
        if self.gpu.device.as_webgpu().is_none() {
            return self.add_layer(Box::new(Absent));
        }

        let layer = CustomLayer::new(self, render, depth);

        self.add_layer(Box::new(layer))
    }
}

#[wasm_bindgen(typescript_custom_section)]
const TYPES: &str = r"
/** What a custom layer draws into before the frame's pass: the engine's device, the layer's color (cleared, at the
 * canvas's size; premultiplied alpha) and in the '3d' mode its depth (the solid scene's, to test against) */
export interface CustomTarget {
  device: GPUDevice;
  color: GPUTexture;
  format: 'rgba8unorm';
  depth?: GPUTexture;
  depthFormat: 'depth32float';
  width: number;
  height: number;
}
";
