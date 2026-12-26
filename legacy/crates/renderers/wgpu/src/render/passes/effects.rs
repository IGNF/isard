//! Effects over the frame (`GeoMap.addEffect`) on wgpu: the renderer's (`isard_graphic_engine::renderer::effects`: the
//! page's WGSL, their order, their numbers, their uniforms), each a pipeline of its module (`Shader::Effect`, its step
//! `effects::STEP`), compiled before it is drawn. With one at least, the frame is drawn (or resolved) into a texture of
//! its own; each effect reads the last one's image (the frame's, for the first) and, if it asks, the scene's depth (the
//! relief and the solid layers, as the shadows and the labels read it), and draws the next, the last into the canvas.
//!
//! An effect defines `fn effect(p: vec2<f32>, uv: vec2<f32>) -> vec4<f32>`, the color of the device pixel `p`
//! (`uv` from 0 to 1 over the canvas), with `effects.wgsl`'s helpers before it (`isard_graphic_engine::shaders`)
//! (`color_at`, `color`, `depth_at`, `position_at`, `layer_at`, `feature_at`, `fx.values`). One that asks for the
//! features' ids has the picking pass drawn over the whole canvas each frame (`engine::pick`), each pixel's layer and
//! feature read from it. One is drawn once its WGSL compiled; one that does not is reported in the console and left
//! out.

use crate::render::shaders;
use isard_graphic_engine::renderer::effects::{self, EffectDraw, EffectFrame, LAYERS, STEP};
use isard_graphic_engine::shaders::Shader;
use isard_rhi::memory::Image;
use isard_rhi::wgpu::memory::Memory;
use std::cell::Cell;
use std::rc::Rc;

/// An effect's pipeline, by its id, and whether its WGSL compiled (`push_error_scope`): drawn from then on
struct EffectPipeline {
    id: u32,
    pipeline: wgpu::RenderPipeline,
    compiled: Rc<Cell<bool>>,
}

/// The frame's images the effects pass between them, and the features' ids when one reads them: the picking pass's
/// colors (kept by the memory, as the effects' description names it) and depth
struct Targets {
    size: (u32, u32),
    views: [wgpu::TextureView; 2],
    ids: Option<(wgpu::TextureView, wgpu::TextureView, Image)>,
}

/// The effects of a map: the renderer's, their pipelines, the images they pass between them
pub struct Effects {
    scene: effects::Effects,
    pipelines: Vec<EffectPipeline>,
    layout: wgpu::BindGroupLayout,
    sampler: wgpu::Sampler,
    /// The depth's and the ids' stand-in while none is drawn (a pixel, nothing there)
    no_depth: wgpu::TextureView,
    targets: Option<Targets>,
}

const _: () = assert!(LAYERS == 256, "effects.wgsl's layers' table: 64 vec4<u32>");

impl Effects {
    #[must_use]
    pub fn new(memory: &Memory) -> Self {
        let device = memory.device();
        let texture = |binding| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: wgpu::ShaderStages::FRAGMENT,
            ty: wgpu::BindingType::Texture {
                sample_type: wgpu::TextureSampleType::Float { filterable: true },
                view_dimension: wgpu::TextureViewDimension::D2,
                multisampled: false,
            },
            count: None,
        };
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("effect"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
                texture(1),
                texture(2),
                wgpu::BindGroupLayoutEntry {
                    binding: 3,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 4,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
                texture(5),
            ],
        });
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("effect"),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        let no_depth = device
            .create_texture(&wgpu::TextureDescriptor {
                label: Some("effect, no depth"),
                size: wgpu::Extent3d {
                    width: 1,
                    height: 1,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: wgpu::TextureFormat::Rgba8Unorm,
                usage: wgpu::TextureUsages::TEXTURE_BINDING,
                view_formats: &[],
            })
            .create_view(&wgpu::TextureViewDescriptor::default());

        Self {
            scene: effects::Effects::new(memory),
            pipelines: Vec::new(),
            layout,
            sampler,
            no_depth,
            targets: None,
        }
    }

    /// Adds an effect of WGSL `source` (its `effect` function) at `order` among the others (the lower first; the same,
    /// in the order added), reading the scene's depth if `depth`, the features' ids if `ids`; its id
    pub fn add(
        &mut self,
        memory: &Memory,
        (view_layout, format): (&wgpu::BindGroupLayout, wgpu::TextureFormat),
        source: &str,
        (order, depth, ids): (f64, bool, bool),
        redraw: &Rc<dyn Fn()>,
    ) -> u32 {
        let device = memory.device();
        let errors = device.push_error_scope(wgpu::ErrorFilter::Validation);
        let module = shaders::module(device, &Shader::Effect(source));
        let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("effect"),
            bind_group_layouts: &[Some(view_layout), Some(&self.layout)],
            immediate_size: 0,
        });
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("effect"),
            layout: Some(&layout),
            vertex: wgpu::VertexState {
                module: &module,
                entry_point: Some(STEP.vertex),
                compilation_options: wgpu::PipelineCompilationOptions::default(),
                buffers: &[],
            },
            fragment: Some(wgpu::FragmentState {
                module: &module,
                entry_point: Some(STEP.fragment),
                compilation_options: wgpu::PipelineCompilationOptions::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format,
                    blend: None,
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            multiview_mask: None,
            cache: None,
        });
        let compiled = Rc::new(Cell::new(false));
        let (done, redraw) = (compiled.clone(), redraw.clone());
        // Popped now, its answer awaited: the scopes are a stack, another pushed before the task ran would be on top
        let popped = errors.pop();

        isard_system::platform::spawn(async move {
            if let Some(error) = popped.await {
                isard_system::platform::error(&format!("isard: an effect does not compile: {error}"));
            } else {
                done.set(true);
                redraw();
            }
        });

        let id = self.scene.add(memory, source, (order, depth, ids));

        self.pipelines.push(EffectPipeline { id, pipeline, compiled });

        id
    }

    /// The numbers an effect's WGSL reads (`fx.values`), as many as given up to `VALUES`
    pub fn set_values(&mut self, id: u32, values: &[f32]) {
        self.scene.set_values(id, values);
    }

    pub fn set_enabled(&mut self, id: u32, enabled: bool) {
        self.scene.set_enabled(id, enabled);
    }

    pub fn remove(&mut self, id: u32) {
        self.scene.remove(id);
        self.pipelines.retain(|p| p.id != id);
    }

    /// Whether an effect draws this frame
    #[must_use]
    pub fn active(&self) -> bool {
        self.scene.active()
    }

    /// Whether one of those drawn reads the scene's depth
    #[must_use]
    pub fn wants_depth(&self) -> bool {
        self.scene.wants_depth()
    }

    /// Whether one of those drawn reads the features' ids
    #[must_use]
    pub fn wants_ids(&self) -> bool {
        self.scene.wants_ids()
    }

    /// The layers' ids by their ordinal in the picking pass this frame (`layer_at`)
    pub fn set_layers(&self, memory: &Memory, ids: &[u32]) {
        self.scene.set_layers(memory, ids);
    }

    /// The effects compiled since the last frame drawn from now on; makes the textures the frame is drawn (or
    /// resolved) into for the effects, of the canvas's `size` and `format`, while one draws; frees them otherwise
    pub fn prepare(&mut self, memory: &Memory, size: (u32, u32), format: wgpu::TextureFormat) {
        for pipeline in self.pipelines.iter().filter(|p| p.compiled.get()) {
            self.scene.set_compiled(pipeline.id);
        }
        if !self.active() {
            self.targets = None;
            return;
        }
        let ids = self.wants_ids();

        if self
            .targets
            .as_ref()
            .is_some_and(|t| t.size == size && t.ids.is_some() == ids)
        {
            return;
        }

        let device = memory.device();
        let view = |label, format| {
            device
                .create_texture(&wgpu::TextureDescriptor {
                    label: Some(label),
                    size: wgpu::Extent3d {
                        width: size.0.max(1),
                        height: size.1.max(1),
                        depth_or_array_layers: 1,
                    },
                    mip_level_count: 1,
                    sample_count: 1,
                    dimension: wgpu::TextureDimension::D2,
                    format,
                    usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
                    view_formats: &[],
                })
                .create_view(&wgpu::TextureViewDescriptor::default())
        };

        self.targets = Some(Targets {
            size,
            views: [view("effect frame", format), view("effect frame", format)],
            ids: ids.then(|| {
                let color = view("effect ids", crate::render::PICK_FORMAT);

                (
                    color.clone(),
                    view("effect ids depth", isard_rhi::wgpu::device::DEPTH),
                    memory.keep_view(color),
                )
            }),
        });
    }

    /// The texture the frame is drawn into for the effects (`prepare`), none without one
    #[must_use]
    pub fn frame_view(&self) -> Option<&wgpu::TextureView> {
        self.targets.as_ref().filter(|_| self.active()).map(|t| &t.views[0])
    }

    /// The group of an effect drawn from `input`: its uniforms, the scene's depth, the features' ids
    fn group(
        &self,
        memory: &Memory,
        effect: &EffectDraw<'_>,
        input: &wgpu::TextureView,
        depth: Option<&wgpu::TextureView>,
        targets: &Targets,
    ) -> wgpu::BindGroup {
        let objects = memory.objects();

        memory.device().create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("effect"),
            layout: &self.layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: objects.buffer(effect.uniforms).as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(input),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::TextureView(depth.unwrap_or(&self.no_depth)),
                },
                wgpu::BindGroupEntry {
                    binding: 3,
                    resource: wgpu::BindingResource::Sampler(&self.sampler),
                },
                wgpu::BindGroupEntry {
                    binding: 4,
                    resource: objects.buffer(effect.layers).as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 5,
                    resource: wgpu::BindingResource::TextureView(
                        targets.ids.as_ref().map_or(&self.no_depth, |(color, ..)| color),
                    ),
                },
            ],
        })
    }

    /// Draws the effects one after the other, from the frame's image (`frame_view`) to `canvas`; `depth`: the scene's
    /// depth in a color (`engine::scene`, kept by the memory as `image`), `view` the frame's (group 0), `timestamps`
    /// the beginning of the first pass and the end of the last; `ids` draws the pickable layers into a picking pass
    /// first, while an effect reads them
    #[expect(
        clippy::too_many_arguments,
        reason = "a frame's passes: their inputs, target and timing"
    )]
    pub fn encode(
        &self,
        memory: &Memory,
        encoder: &mut wgpu::CommandEncoder,
        canvas: &wgpu::TextureView,
        (view, view_group): (&isard_map::camera::View, &wgpu::BindGroup),
        depth: Option<(&wgpu::TextureView, &Image)>,
        (time, pixel_ratio): (f64, f64),
        timestamps: Option<&wgpu::RenderPassTimestampWrites<'_>>,
        ids: impl FnOnce(&mut wgpu::RenderPass<'_>),
    ) {
        let Some(size) = self.targets.as_ref().map(|t| t.size) else {
            return;
        };
        let read = (
            depth.map(|(_, image)| image.object()),
            self.targets
                .as_ref()
                .and_then(|t| t.ids.as_ref())
                .map(|(.., image)| image.object()),
        );

        self.scene.prepare(
            memory,
            &EffectFrame {
                inverse: &view.inverse,
                vertical: view.vertical,
                size,
                time,
                pixel_ratio,
            },
            read,
        );

        let Some(targets) = &self.targets else {
            return;
        };
        let effects = self.scene.draws(read);
        let last = effects.len().saturating_sub(1);
        // The features' ids first, in the part's time
        let first = if let Some((color, depth, _)) = &targets.ids {
            encode_ids(encoder, (color, depth), timestamps, ids);
            None
        } else {
            Some(0)
        };

        for (k, effect) in effects.iter().enumerate() {
            let Some(pipeline) = self.pipelines.iter().find(|p| p.id == effect.id) else {
                continue;
            };
            let (input, output) = (
                &targets.views[k % 2],
                if k == last { canvas } else { &targets.views[(k + 1) % 2] },
            );
            let group = self.group(memory, effect, input, depth.map(|(view, _)| view), targets);
            // The frame's timestamps: its first pass begins the part, its last ends it
            // (none for the passes between: WebGPU takes no timestamps without one of the two)
            let timestamp_writes = timestamps
                .map(|t| wgpu::RenderPassTimestampWrites {
                    query_set: t.query_set,
                    beginning_of_pass_write_index: if first == Some(k) {
                        t.beginning_of_pass_write_index
                    } else {
                        None
                    },
                    end_of_pass_write_index: if k == last { t.end_of_pass_write_index } else { None },
                })
                .filter(|t| t.beginning_of_pass_write_index.is_some() || t.end_of_pass_write_index.is_some());
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("effect"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: output,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                timestamp_writes,
                ..Default::default()
            });

            pass.set_pipeline(&pipeline.pipeline);
            pass.set_bind_group(0, view_group, &[]);
            pass.set_bind_group(1, &group, &[]);
            pass.draw(0..3, 0..1);
        }
    }
}

/// The pickable layers drawn by `ids` into the features' ids' `target` (a picking pass over the whole canvas), with the
/// part's beginning timestamp
fn encode_ids(
    encoder: &mut wgpu::CommandEncoder,
    (color, depth): (&wgpu::TextureView, &wgpu::TextureView),
    timestamps: Option<&wgpu::RenderPassTimestampWrites<'_>>,
    ids: impl FnOnce(&mut wgpu::RenderPass<'_>),
) {
    let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
        label: Some("effect ids"),
        color_attachments: &[Some(wgpu::RenderPassColorAttachment {
            view: color,
            depth_slice: None,
            resolve_target: None,
            ops: wgpu::Operations {
                load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                store: wgpu::StoreOp::Store,
            },
        })],
        depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
            view: depth,
            depth_ops: Some(wgpu::Operations {
                load: wgpu::LoadOp::Clear(1.0),
                store: wgpu::StoreOp::Discard,
            }),
            stencil_ops: Some(wgpu::Operations {
                load: wgpu::LoadOp::Clear(0),
                store: wgpu::StoreOp::Discard,
            }),
        }),
        timestamp_writes: timestamps.map(|t| wgpu::RenderPassTimestampWrites {
            query_set: t.query_set,
            beginning_of_pass_write_index: t.beginning_of_pass_write_index,
            end_of_pass_write_index: None,
        }),
        ..Default::default()
    });

    ids(&mut pass);
}
