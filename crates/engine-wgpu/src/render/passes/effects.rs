//! Effects over the frame (`GeoMap.addEffect`): an application's passes in WGSL, each over the whole frame once it is
//! drawn, composed in their order. With one at least, the frame is drawn (or resolved) into a texture of its own; each
//! effect reads the last one's image (the frame's, for the first) and, if it asks, the scene's depth (the relief and
//! the solid layers, as the shadows and the labels read it), and draws the next, the last into the canvas. Their WGSL
//! goes through wgpu: the WebGL2 fallback runs them too.
//!
//! An effect defines `fn effect(p: vec2<f32>, uv: vec2<f32>) -> vec4<f32>`, the color of the device pixel `p`
//! (`uv` from 0 to 1 over the canvas), with `EFFECT_PRELUDE`'s helpers before it (`color_at`, `color`, `depth_at`,
//! `position_at`, `layer_at`, `feature_at`, `fx.values`). One that asks for the features' ids has the picking pass
//! drawn over the whole canvas each frame (`engine::pick`), each pixel's layer and feature read from it. One is drawn once its WGSL compiled; one that does not is reported in the console and
//! left out.

use std::cell::Cell;
use std::rc::Rc;

/// The helpers of an effect's WGSL, after `view.wgsl` (group 0): its uniforms and inputs (group 1), the fullscreen
/// triangle, the fragment entry calling the page's `effect`
const EFFECT_PRELUDE: &str = include_str!("effects.wgsl");

/// Numbers an effect gives its WGSL (`fx.values`), four a vec4
pub const VALUES: usize = 4 * 12;

/// An effect's uniforms, as `effects.wgsl` reads them
#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct EffectUniforms {
    /// Clip space (WebGL's) to the local frame: a pixel's place from its depth
    inverse: [f32; 16],
    /// The canvas (device pixels), the time (s), the device pixel ratio
    size: [f32; 4],
    /// Metres per unit of the local frame (its vertical scale at the center), whether the depth is bound
    frame: [f32; 4],
    values: [f32; VALUES],
}

/// One effect: its pipeline, its uniforms, its place in the order
struct Effect {
    id: u32,
    pipeline: wgpu::RenderPipeline,
    uniforms: wgpu::Buffer,
    values: [f32; VALUES],
    order: f64,
    depth: bool,
    ids: bool,
    enabled: bool,
    /// Its WGSL compiled (`push_error_scope`): drawn from then on; one that did not never is
    compiled: Rc<Cell<bool>>,
}

/// The frame's images the effects pass between them, and the features' ids when one reads them: the picking pass's
/// colors and depth
struct Targets {
    size: (u32, u32),
    views: [wgpu::TextureView; 2],
    ids: Option<(wgpu::TextureView, wgpu::TextureView)>,
}

/// Layers whose ids a pixel can tell (their ordinal in the picking pass's alpha)
const LAYERS: usize = 256;

/// The effects of a map, in their order
pub struct Effects {
    list: Vec<Effect>,
    next: u32,
    layout: wgpu::BindGroupLayout,
    sampler: wgpu::Sampler,
    /// The depth's and the ids' stand-in while none is drawn (a pixel, nothing there)
    no_depth: wgpu::TextureView,
    targets: Option<Targets>,
    /// The layers' ids by their ordinal in the picking pass (`layer_at`)
    layers: wgpu::Buffer,
}

impl Effects {
    #[must_use]
    pub fn new(device: &wgpu::Device) -> Self {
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
            list: Vec::new(),
            next: 1,
            layout,
            sampler,
            no_depth,
            targets: None,
            layers: device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("effect layers"),
                size: (LAYERS * 4) as u64,
                usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            }),
        }
    }

    /// Adds an effect of WGSL `source` (its `effect` function) at `order` among the others (the lower first; the same,
    /// in the order added), reading the scene's depth if `depth`, the features' ids if `ids`; its id
    pub fn add(
        &mut self,
        device: &wgpu::Device,
        (view_layout, format): (&wgpu::BindGroupLayout, wgpu::TextureFormat),
        source: &str,
        (order, depth, ids): (f64, bool, bool),
        redraw: &Rc<dyn Fn()>,
    ) -> u32 {
        let errors = device.push_error_scope(wgpu::ErrorFilter::Validation);
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("effect"),
            source: wgpu::ShaderSource::Wgsl(
                format!("{}{EFFECT_PRELUDE}{source}", crate::render::shared::view::WGSL).into(),
            ),
        });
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
                entry_point: Some("effect_vertex"),
                compilation_options: wgpu::PipelineCompilationOptions::default(),
                buffers: &[],
            },
            fragment: Some(wgpu::FragmentState {
                module: &module,
                entry_point: Some("effect_fragment"),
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

        wasm_bindgen_futures::spawn_local(async move {
            if let Some(error) = popped.await {
                web_sys::console::error_1(&format!("isard: an effect does not compile: {error}").into());
            } else {
                done.set(true);
                redraw();
            }
        });

        let id = self.next;

        self.next += 1;
        self.list.push(Effect {
            id,
            pipeline,
            uniforms: device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("effect"),
                size: size_of::<EffectUniforms>() as u64,
                usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            }),
            values: [0.0; VALUES],
            order,
            depth,
            ids,
            enabled: true,
            compiled,
        });
        // Stable: the same order in the order added
        self.list.sort_by(|a, b| a.order.total_cmp(&b.order));

        id
    }

    /// The numbers an effect's WGSL reads (`fx.values`), as many as given up to `VALUES`
    pub fn set_values(&mut self, id: u32, values: &[f32]) {
        if let Some(effect) = self.list.iter_mut().find(|e| e.id == id) {
            let n = values.len().min(VALUES);

            effect.values = [0.0; VALUES];
            effect.values[..n].copy_from_slice(&values[..n]);
        }
    }

    pub fn set_enabled(&mut self, id: u32, enabled: bool) {
        if let Some(effect) = self.list.iter_mut().find(|e| e.id == id) {
            effect.enabled = enabled;
        }
    }

    pub fn remove(&mut self, id: u32) {
        self.list.retain(|e| e.id != id);
    }

    /// Whether an effect draws this frame
    #[must_use]
    pub fn active(&self) -> bool {
        self.drawn().next().is_some()
    }

    /// Whether one of those drawn reads the scene's depth
    #[must_use]
    pub fn wants_depth(&self) -> bool {
        self.drawn().any(|e| e.depth)
    }

    /// Whether one of those drawn reads the features' ids
    #[must_use]
    pub fn wants_ids(&self) -> bool {
        self.drawn().any(|e| e.ids)
    }

    /// The layers' ids by their ordinal in the picking pass this frame (`layer_at`)
    pub fn set_layers(&self, queue: &wgpu::Queue, ids: &[u32]) {
        let mut table = [0u32; LAYERS];

        table[..ids.len().min(LAYERS)].copy_from_slice(&ids[..ids.len().min(LAYERS)]);
        queue.write_buffer(&self.layers, 0, bytemuck::cast_slice(&table));
    }

    fn drawn(&self) -> impl Iterator<Item = &Effect> {
        self.list.iter().filter(|e| e.enabled && e.compiled.get())
    }

    /// Makes the textures the frame is drawn (or resolved) into for the effects, of the canvas's `size` and `format`,
    /// while one draws; frees them otherwise
    pub fn prepare(&mut self, device: &wgpu::Device, size: (u32, u32), format: wgpu::TextureFormat) {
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
                (
                    view("effect ids", crate::render::PICK_FORMAT),
                    view("effect ids depth", crate::gpu::DEPTH),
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
        device: &wgpu::Device,
        effect: &Effect,
        input: &wgpu::TextureView,
        depth: Option<&wgpu::TextureView>,
        targets: &Targets,
    ) -> wgpu::BindGroup {
        device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("effect"),
            layout: &self.layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: effect.uniforms.as_entire_binding(),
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
                    resource: self.layers.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 5,
                    resource: wgpu::BindingResource::TextureView(
                        targets.ids.as_ref().map_or(&self.no_depth, |(color, _)| color),
                    ),
                },
            ],
        })
    }

    /// Draws the effects one after the other, from the frame's image (`frame_view`) to `canvas`; `depth`: the scene's
    /// depth in a color (`engine::scene`), `view` the frame's (group 0), `timestamps` the beginning of the first pass
    /// and the end of the last; `ids` draws the pickable layers into a picking pass first, while an effect reads them
    #[expect(
        clippy::too_many_arguments,
        reason = "a frame's passes: their inputs, target and timing"
    )]
    pub fn encode(
        &self,
        (device, queue): (&wgpu::Device, &wgpu::Queue),
        encoder: &mut wgpu::CommandEncoder,
        canvas: &wgpu::TextureView,
        (view, view_group): (&isard_core::view::camera::View, &wgpu::BindGroup),
        depth: Option<&wgpu::TextureView>,
        (time, pixel_ratio): (f64, f64),
        timestamps: Option<&wgpu::RenderPassTimestampWrites<'_>>,
        ids: impl FnOnce(&mut wgpu::RenderPass<'_>),
    ) {
        let Some(targets) = &self.targets else {
            return;
        };
        let effects: Vec<&Effect> = self.drawn().collect();
        let last = effects.len().saturating_sub(1);
        // The features' ids first, in the part's time
        let first = if let Some(target) = &targets.ids {
            encode_ids(encoder, target, timestamps, ids);
            None
        } else {
            Some(0)
        };

        for (k, effect) in effects.iter().enumerate() {
            let (input, output) = (
                &targets.views[k % 2],
                if k == last { canvas } else { &targets.views[(k + 1) % 2] },
            );

            queue.write_buffer(
                &effect.uniforms,
                0,
                bytemuck::bytes_of(&EffectUniforms {
                    inverse: crate::render::matrix(&view.inverse),
                    size: [
                        targets.size.0 as f32,
                        targets.size.1 as f32,
                        time as f32,
                        pixel_ratio as f32,
                    ],
                    frame: [
                        (1.0 / view.vertical) as f32,
                        if depth.is_some() && effect.depth { 1.0 } else { 0.0 },
                        if targets.ids.is_some() && effect.ids { 1.0 } else { 0.0 },
                        0.0,
                    ],
                    values: effect.values,
                }),
            );

            let group = self.group(device, effect, input, depth, targets);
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

            pass.set_pipeline(&effect.pipeline);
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
    (color, depth): &(wgpu::TextureView, wgpu::TextureView),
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
