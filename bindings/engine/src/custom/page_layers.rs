//! Custom layers: the page's own WebGPU drawing (raw WebGPU, three.js…) at its place among the layers. wgpu cannot hand
//! its render pass over to JavaScript: the page draws into targets of the layer instead, before the frame's pass, with
//! the engine's `GPUDevice`. The layer's color is cleared, its depth (`'3d'` mode) filled with the camera's depth of the
//! solid scene so that the relief and the 3D layers hide what the page draws; the page's callback encodes and submits
//! its passes into them; in the frame's pass, at the layer's place, what it drew is laid over the frame (premultiplied).
//! Meanwhile `Engine.customMatrix` turns a position into the model-view-projection matrix of a local east-north-up frame
//! in metres there (WebGPU's clip depth, 0 to 1), made in f64 relative to the camera: exact at any zoom.
//!
//! A canvas layer (`CanvasLayer`) is drawn by the page with a context of its own instead (a WebGL2 library), its canvas
//! copied into the frame, its depth beside its color tested against the scene's.
//!
//! A layer the page can pick (`pickable`) draws into the picking pass where what it drew shows, at its depth: picked as
//! its feature 0 when it stands before the rest (`custom_pick.wgsl`), the page then asked what is there.

use crate::engine::Engine;
use crate::js;
use crate::layer::{Frame, OwnLayer};
use isard_graphic_engine::renderer::graph::Layering;
use isard_graphic_engine::shaders::Shader;
use isard_map::camera::Pose;
use isard_map::camera::View;
use isard_map::map::layer::FrameScene;
use isard_map::map::update::FrameLoading;
use std::cell::{Cell, RefCell};
use wasm_bindgen::JsCast;
use wasm_bindgen::prelude::*;

thread_local! {
    /// The view of the frame while a custom layer's callback runs, None otherwise (`Engine::custom_matrix`)
    static VIEW: Cell<Option<View>> = const { Cell::new(None) };
}

/// The format of what the page draws, and of its depth (copyable, unlike `depth24plus`: a library's own depth target
/// can be filled from it)
const COLOR: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;
const DEPTH: wgpu::TextureFormat = wgpu::TextureFormat::Depth32Float;

/// A texture of a layer the page draws, destroyed with it: in a browser a texture only dropped keeps its memory until the
/// garbage collector passes. It is let go between the submissions that name it: replaced while the frame is prepared or
/// the page's layers are drawn, or dropped with its layer between two frames
struct OwnTexture(wgpu::Texture);

impl std::ops::Deref for OwnTexture {
    type Target = wgpu::Texture;

    fn deref(&self) -> &wgpu::Texture {
        &self.0
    }
}

impl Drop for OwnTexture {
    fn drop(&mut self) {
        self.0.destroy();
    }
}

/// The layer's targets at the canvas's size: the color, the depth (`'3d'`), the groups filling the depth from the
/// scene's (and the scene's depth it reads) and laying the color over the frame
struct Targets {
    size: (u32, u32),
    color: OwnTexture,
    depth: Option<(OwnTexture, wgpu::TextureView)>,
    fill: Option<(wgpu::TextureView, wgpu::BindGroup)>,
    over: wgpu::BindGroup,
    /// The color and the depth for the picking pass (`'3d'`, a layer the page picks)
    pick: Option<wgpu::BindGroup>,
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
    /// Into the picking pass, and its group's layout (the color and the depth, `'3d'`): a layer the page picks
    pick: Option<(wgpu::RenderPipeline, wgpu::BindGroupLayout)>,
    targets: Option<Targets>,
    /// The camera of the frame being drawn, given to the page with its targets
    camera: Pose,
}

/// A layout of textures read with `textureLoad` at `bindings`
fn texture_layout(device: &wgpu::Device, bindings: &[u32]) -> wgpu::BindGroupLayout {
    let entries: Vec<_> = bindings
        .iter()
        .map(|&binding| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: wgpu::ShaderStages::FRAGMENT,
            ty: wgpu::BindingType::Texture {
                sample_type: wgpu::TextureSampleType::Float { filterable: false },
                view_dimension: wgpu::TextureViewDimension::D2,
                multisampled: false,
            },
            count: None,
        })
        .collect();

    device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("custom layer"),
        entries: &entries,
    })
}

/// The layout of a layer's color (1) and depth (2) read in the picking pass (`custom_pick.wgsl`)
fn deep_layout(device: &wgpu::Device) -> wgpu::BindGroupLayout {
    let texture = |binding, sample_type| wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::FRAGMENT,
        ty: wgpu::BindingType::Texture {
            sample_type,
            view_dimension: wgpu::TextureViewDimension::D2,
            multisampled: false,
        },
        count: None,
    };

    device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("custom layer picking"),
        entries: &[
            texture(1, wgpu::TextureSampleType::Float { filterable: false }),
            texture(2, wgpu::TextureSampleType::Depth),
        ],
    })
}

/// The picking pass's pipeline of a layer the page picks (`custom_pick.wgsl`'s `fragment`): the view's group (0), the
/// layer's textures (1, `layout`); its depth written, tested against the other layers'
fn pick_pipeline(engine: &Engine, layout: &wgpu::BindGroupLayout, fragment: &str) -> wgpu::RenderPipeline {
    let device = &engine.wgpu.device.device;
    let module = crate::engine::shared::page_module(device, &Shader::CustomPick);
    pipeline(
        (device, &module),
        &[&engine.shared.view_layout, layout],
        fragment,
        wgpu::ColorTargetState {
            format: crate::engine::shared::PICK_FORMAT,
            blend: None,
            write_mask: wgpu::ColorWrites::ALL,
        },
        (
            Some(wgpu::DepthStencilState {
                format: isard_rhi::wgpu::device::DEPTH,
                depth_write_enabled: Some(true),
                depth_compare: Some(wgpu::CompareFunction::LessEqual),
                stencil: wgpu::StencilState::default(),
                bias: wgpu::DepthBiasState::default(),
            }),
            wgpu::MultisampleState::default(),
        ),
    )
}

fn module(device: &wgpu::Device) -> wgpu::ShaderModule {
    crate::engine::shared::page_module(device, &Shader::Custom)
}

/// A pass over the screen of the module's `fragment` into `target`
fn pipeline(
    (device, module): (&wgpu::Device, &wgpu::ShaderModule),
    groups: &[&wgpu::BindGroupLayout],
    fragment: &str,
    target: wgpu::ColorTargetState,
    (depth_stencil, multisample): (Option<wgpu::DepthStencilState>, wgpu::MultisampleState),
) -> wgpu::RenderPipeline {
    let groups: Vec<_> = groups.iter().copied().map(Some).collect();
    let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
        label: Some("custom layer"),
        bind_group_layouts: &groups,
        immediate_size: 0,
    });

    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("custom layer"),
        layout: Some(&pipeline_layout),
        vertex: wgpu::VertexState {
            module,
            entry_point: Some("vertex"),
            compilation_options: wgpu::PipelineCompilationOptions::default(),
            buffers: &[],
        },
        fragment: Some(wgpu::FragmentState {
            module,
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
}

/// What the page drew laid over the frame (premultiplied), in its pass
fn over(
    engine: &Engine,
) -> (
    wgpu::ColorTargetState,
    (Option<wgpu::DepthStencilState>, wgpu::MultisampleState),
) {
    (
        wgpu::ColorTargetState {
            format: engine.wgpu.device.config.format,
            blend: Some(wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING),
            write_mask: wgpu::ColorWrites::ALL,
        },
        (
            Some(crate::engine::shared::no_depth()),
            crate::engine::shared::multisample(engine.wgpu.device.samples),
        ),
    )
}

impl CustomLayer {
    fn new(engine: &Engine, render: js_sys::Function, (depth, pickable): (bool, bool)) -> Self {
        let device = &engine.wgpu.device.device;
        let module = module(device);
        let layouts = (texture_layout(device, &[0]), texture_layout(device, &[1]));
        let pipeline =
            |layout, fragment, target, depth| pipeline((device, &module), &[layout], fragment, target, depth);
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
        let (target, depth_ms) = over(engine);
        let over = pipeline(&layouts.1, "fragment_over", target, depth_ms);

        // Its color alone over the frame, or its depth too ('3d')
        let pick = pickable.then(|| {
            let layout = if depth {
                deep_layout(device)
            } else {
                texture_layout(device, &[1])
            };
            let fragment = if depth {
                "fragment_pick_deep"
            } else {
                "fragment_pick_over"
            };

            (pick_pipeline(engine, &layout, fragment), layout)
        });

        Self {
            render,
            depth,
            layouts,
            pipelines: (fill, over),
            pick,
            targets: None,
            camera: Pose::of(&engine.map_view.layered.map.nav.camera),
        }
    }

    /// The targets at the canvas's `size`, made again when it changes
    fn targets(&mut self, device: &wgpu::Device, size: (u32, u32)) {
        if self.targets.as_ref().is_some_and(|t| t.size == size) {
            return;
        }

        let texture = |label, format| {
            OwnTexture(device.create_texture(&wgpu::TextureDescriptor {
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
            }))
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
        let view = |t: &wgpu::Texture| t.create_view(&wgpu::TextureViewDescriptor::default());
        let pick = self.pick.as_ref().map(|(_, layout)| {
            let mut entries = vec![(1, view(&color))];

            entries.extend(depth.as_ref().map(|(d, _)| (2, view(d))));
            device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("custom layer picking"),
                layout,
                entries: &entries
                    .iter()
                    .map(|(binding, view)| wgpu::BindGroupEntry {
                        binding: *binding,
                        resource: wgpu::BindingResource::TextureView(view),
                    })
                    .collect::<Vec<_>>(),
            })
        });

        self.targets = Some(Targets {
            size,
            color,
            depth,
            fill: None,
            over,
            pick,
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

/// The canvas's size in device pixels
fn frame_size(frame: &Frame) -> (u32, u32) {
    (
        (frame.camera.width * frame.pixel_ratio).round().max(1.0) as u32,
        (frame.camera.height * frame.pixel_ratio).round().max(1.0) as u32,
    )
}

impl isard_map::map::layer::Layer for CustomLayer {
    // Prepared and drawn by the engine, on the device itself (`OwnLayer`)
    fn update(&mut self, _frame: &isard_layers::Frame<'_>, _loading: &FrameLoading<'_>) -> bool {
        false
    }

    fn lists<'a>(&'a self, _scene: &mut FrameScene<'a>, _layering: Layering) {}

    fn pickable(&self) -> bool {
        self.pick.is_some()
    }

    fn wants_scene_depth(&self) -> bool {
        self.depth
    }

    fn repeats_on_world_copies(&self) -> bool {
        false
    }

    fn drawn_by_application(&self) -> bool {
        true
    }

    fn as_any(&self) -> Option<&dyn std::any::Any> {
        Some(self)
    }

    fn as_any_mut(&mut self) -> Option<&mut dyn std::any::Any> {
        Some(self)
    }
}

impl OwnLayer for CustomLayer {
    fn prepare(&mut self, frame: &Frame) -> bool {
        self.targets(frame.device, frame_size(frame));
        self.camera = Pose::of(frame.camera);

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
            ("camera", js::camera(self.camera)),
        ]);

        VIEW.set(Some(view.clone()));

        let _ = self.render.call1(&JsValue::NULL, &target);

        VIEW.set(None);
    }

    fn encode(&self, pass: &mut wgpu::RenderPass<'_>, _view_group: &wgpu::BindGroup) {
        let Some(targets) = &self.targets else {
            return;
        };

        pass.set_pipeline(&self.pipelines.1);
        pass.set_bind_group(0, &targets.over, &[]);
        pass.draw(0..3, 0..1);
    }

    fn encode_pick(&self, pass: &mut wgpu::RenderPass<'_>, view_group: &wgpu::BindGroup) {
        let (Some((pipeline, _)), Some(group)) = (&self.pick, self.targets.as_ref().and_then(|t| t.pick.as_ref()))
        else {
            return;
        };

        pass.set_pipeline(pipeline);
        pass.set_bind_group(0, view_group, &[]);
        pass.set_bind_group(1, group, &[]);
        pass.draw(0..3, 0..1);
    }
}

/// The page's last image in a canvas layer, and the group reading it (with the scene's depth it was bound with)
struct Drawn {
    texture: OwnTexture,
    group: wgpu::BindGroup,
    scene: Option<wgpu::TextureView>,
}

/// A layer the page draws with a context of its own (a WebGL2 library: three.js's `WebGLRenderer`…) into a canvas the
/// engine copies before the frame's pass. In the `'3d'` mode the canvas
/// is twice as wide: the color on the left, on the right each pixel's depth packed as the scene's (24 bits, the low
/// byte in red, alpha 1 where drawn), laid over the frame only where the scene does not hide it
pub struct CanvasLayer {
    /// `(target) => canvas | undefined`, which never throws (the package catches the page's errors)
    render: js_sys::Function,
    depth: bool,
    layout: wgpu::BindGroupLayout,
    pipeline: wgpu::RenderPipeline,
    /// Into the picking pass, reading the same group: a layer the page picks
    pick: Option<wgpu::RenderPipeline>,
    /// The canvas's size in this frame (device pixels), the scene's depth (`'3d'`), and what the page drew
    size: (u32, u32),
    scene: Option<wgpu::TextureView>,
    drawn: RefCell<Option<Drawn>>,
    /// The camera of the frame being drawn, given to the page with its size
    camera: Pose,
    /// Said that its canvas passes the GPU's largest texture
    told_too_large: Cell<bool>,
}

impl CanvasLayer {
    fn new(engine: &Engine, render: js_sys::Function, (depth, pickable): (bool, bool)) -> Self {
        let device = &engine.wgpu.device.device;
        let module = module(device);
        let layout = texture_layout(device, if depth { &[0, 1] } else { &[1] });
        let (target, depth_ms) = over(engine);
        let fragment = if depth { "fragment_canvas" } else { "fragment_over" };
        let pipeline = pipeline((device, &module), &[&layout], fragment, target, depth_ms);
        let pick = pickable.then(|| {
            pick_pipeline(
                engine,
                &layout,
                if depth {
                    "fragment_pick_canvas"
                } else {
                    "fragment_pick_over"
                },
            )
        });

        Self {
            render,
            depth,
            layout,
            pipeline,
            pick,
            size: (1, 1),
            scene: None,
            drawn: RefCell::new(None),
            camera: Pose::of(&engine.map_view.layered.map.nav.camera),
            told_too_large: Cell::new(false),
        }
    }

    /// The page's canvas copied into the layer's texture, made again at a new size (or the group, at a new scene depth)
    fn copy(&self, device: &wgpu::Device, queue: &wgpu::Queue, canvas: &JsValue) {
        let (source, width, height) = if let Some(c) = canvas.dyn_ref::<web_sys::HtmlCanvasElement>() {
            (
                wgpu::ExternalImageSource::HTMLCanvasElement(c.clone()),
                c.width(),
                c.height(),
            )
        } else if let Some(c) = canvas.dyn_ref::<web_sys::OffscreenCanvas>() {
            (
                wgpu::ExternalImageSource::OffscreenCanvas(c.clone()),
                c.width(),
                c.height(),
            )
        } else {
            return;
        };
        let most = device.limits().max_texture_dimension_2d;

        // Not cut to it: in `'3d'` mode the depth is the canvas's right half
        if width.max(height) > most {
            if !self.told_too_large.replace(true) {
                isard_system::platform::error(&format!(
                    "a custom layer's canvas of {width} × {height} pixels passes this GPU's largest texture ({most}): not drawn"
                ));
            }
            *self.drawn.borrow_mut() = None;
            return;
        }
        if width == 0 || height == 0 {
            return;
        }

        let size = wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        };

        let mut drawn = self.drawn.borrow_mut();

        if drawn
            .as_ref()
            .is_none_or(|d| d.texture.size() != size || d.scene != self.scene)
        {
            let texture = match drawn.take() {
                Some(d) if d.texture.size() == size => d.texture,
                _ => OwnTexture(device.create_texture(&wgpu::TextureDescriptor {
                    label: Some("canvas layer"),
                    size,
                    mip_level_count: 1,
                    sample_count: 1,
                    dimension: wgpu::TextureDimension::D2,
                    format: COLOR,
                    usage: wgpu::TextureUsages::TEXTURE_BINDING
                        | wgpu::TextureUsages::COPY_DST
                        | wgpu::TextureUsages::RENDER_ATTACHMENT,
                    view_formats: &[],
                })),
            };
            let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
            let mut entries = vec![wgpu::BindGroupEntry {
                binding: 1,
                resource: wgpu::BindingResource::TextureView(&view),
            }];

            // Without the scene's depth yet (a first frame), nothing laid over: the group waits for it
            if self.depth {
                let Some(scene) = &self.scene else {
                    return;
                };

                entries.push(wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(scene),
                });
            }

            let group = device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("canvas layer"),
                layout: &self.layout,
                entries: &entries,
            });

            *drawn = Some(Drawn {
                texture,
                group,
                scene: self.scene.clone(),
            });
        }

        if let Some(d) = drawn.as_ref() {
            // A WebGL canvas's alpha is premultiplied: copied as it is
            queue.copy_external_image_to_texture(
                &wgpu::CopyExternalImageSourceInfo {
                    source,
                    origin: wgpu::Origin2d::ZERO,
                    flip_y: false,
                },
                wgpu::CopyExternalImageDestInfo {
                    texture: &d.texture,
                    mip_level: 0,
                    origin: wgpu::Origin3d::ZERO,
                    aspect: wgpu::TextureAspect::All,
                    color_space: wgpu::PredefinedColorSpace::Srgb,
                    premultiplied_alpha: true,
                },
                size,
            );
        }
    }
}

impl isard_map::map::layer::Layer for CanvasLayer {
    // Prepared and drawn by the engine, on the device itself (`OwnLayer`)
    fn update(&mut self, _frame: &isard_layers::Frame<'_>, _loading: &FrameLoading<'_>) -> bool {
        false
    }

    fn lists<'a>(&'a self, _scene: &mut FrameScene<'a>, _layering: Layering) {}

    fn pickable(&self) -> bool {
        self.pick.is_some()
    }

    fn wants_scene_depth(&self) -> bool {
        self.depth
    }

    fn repeats_on_world_copies(&self) -> bool {
        false
    }

    fn drawn_by_application(&self) -> bool {
        true
    }

    fn as_any(&self) -> Option<&dyn std::any::Any> {
        Some(self)
    }

    fn as_any_mut(&mut self) -> Option<&mut dyn std::any::Any> {
        Some(self)
    }
}

impl OwnLayer for CanvasLayer {
    fn prepare(&mut self, frame: &Frame) -> bool {
        self.size = frame_size(frame);
        self.scene = if self.depth { frame.scene_depth.cloned() } else { None };
        self.camera = Pose::of(frame.camera);

        false
    }

    fn draw_page(&self, (device, queue): (&wgpu::Device, &wgpu::Queue), view: &View) {
        let target = js::object(&[
            ("width", self.size.0.into()),
            ("height", self.size.1.into()),
            ("camera", js::camera(self.camera)),
        ]);

        VIEW.set(Some(view.clone()));

        let canvas = self.render.call1(&JsValue::NULL, &target);

        VIEW.set(None);
        // Nothing drawn this frame: the last image left out
        match canvas {
            Ok(canvas) if !canvas.is_undefined() => self.copy(device, queue, &canvas),
            _ => *self.drawn.borrow_mut() = None,
        }
    }

    fn encode(&self, pass: &mut wgpu::RenderPass<'_>, _view_group: &wgpu::BindGroup) {
        let drawn = self.drawn.borrow();
        let Some(drawn) = drawn.as_ref() else {
            return;
        };

        pass.set_pipeline(&self.pipeline);
        pass.set_bind_group(0, &drawn.group, &[]);
        pass.draw(0..3, 0..1);
    }

    fn encode_pick(&self, pass: &mut wgpu::RenderPass<'_>, view_group: &wgpu::BindGroup) {
        let (Some(pipeline), Some(drawn)) = (&self.pick, self.drawn.borrow().as_ref().map(|d| d.group.clone())) else {
            return;
        };

        pass.set_pipeline(pipeline);
        pass.set_bind_group(0, view_group, &[]);
        pass.set_bind_group(1, &drawn, &[]);
        pass.draw(0..3, 0..1);
    }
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
            isard_graphic_engine::renderer::view::clip_matrix(
                &(view.view_proj * view.enu_matrix(glam::DVec3::new(lon, lat, altitude))),
            )
        });

        VIEW.set(view);

        Some(matrix?.to_vec())
    }

    /// The `GPUDevice` the engine draws with, for the custom layers' objects
    #[wasm_bindgen(js_name = gpuDevice, unchecked_return_type = "GPUDevice | undefined")]
    #[must_use]
    pub fn gpu_device(&self) -> JsValue {
        self.wgpu
            .device
            .device
            .as_webgpu()
            .map_or(JsValue::UNDEFINED, |d| d.clone().into())
    }

    /// A layer drawn by the page: `render(target)` is called before every frame's pass with its targets (the device,
    /// the color, the depth in `'3d'`: `customMatrix` gives the matrices of that frame meanwhile), what it drew laid over
    /// the frame at the layer's place; `depth`: with the depth of the solid scene (`'3d'` mode); `pickable`: drawn into
    /// the picking pass where it drew (its feature 0)
    #[wasm_bindgen(js_name = addCustomLayer)]
    pub fn add_custom_layer(
        &mut self,
        #[wasm_bindgen(unchecked_param_type = "(target: CustomTarget) => void")] render: js_sys::Function,
        depth: bool,
        pickable: bool,
    ) -> u32 {
        let layer = CustomLayer::new(self, render, (depth, pickable));

        self.add_layer(Box::new(layer))
    }

    /// A layer the page draws with a context of its own into a canvas: `render(target)` is called
    /// before every frame's pass with the size to draw at (`customMatrix` gives the matrices of that frame meanwhile)
    /// and returns the canvas (twice as wide in the '3d' mode: the color on the left, the depth packed on the right) or
    /// undefined for nothing; `depth`: hidden by the solid scene (`'3d'` mode); `pickable`: drawn into the picking pass
    /// where it drew (its feature 0)
    #[wasm_bindgen(js_name = addCanvasLayer)]
    pub fn add_canvas_layer(
        &mut self,
        #[wasm_bindgen(
            unchecked_param_type = "(target: CanvasTarget) => HTMLCanvasElement | OffscreenCanvas | undefined"
        )]
        render: js_sys::Function,
        depth: bool,
        pickable: bool,
    ) -> u32 {
        let layer = CanvasLayer::new(self, render, (depth, pickable));

        self.add_layer(Box::new(layer))
    }
}

#[wasm_bindgen(typescript_custom_section)]
const TYPES: &str = r"
/** What a custom layer draws into before the frame's pass: the engine's device, the layer's color (cleared, at the
 * canvas's size; premultiplied alpha) and in the '3d' mode its depth (the solid scene's, to test against). The textures
 * of this frame: made again, the former destroyed, when the canvas changes size */
export interface CustomTarget {
  device: GPUDevice;
  color: GPUTexture;
  format: 'rgba8unorm';
  depth?: GPUTexture;
  depthFormat: 'depth32float';
  width: number;
  height: number;
  /** The camera of the frame */
  camera: Camera;
}

/** The size a canvas layer draws at, in device pixels: its canvas twice as wide in the '3d' mode; the camera of the
 * frame */
export interface CanvasTarget {
  width: number;
  height: number;
  camera: Camera;
}
";
