//! The order of a tile's Gaussian splats: back to front along the view direction, so that they blend over each other.
//! Sorted again only when the view turns by more than a degree (a move along the same direction keeps their order).
//! On WebGPU, on the GPU (`sort.wgsl`: a counting sort of their depths, a single file's millions too); on the WebGL2
//! fallback, in a decoding worker (`TileLoaderLike.sortSplats`: the same `tiles3d::vertices::sort_splats`, each
//! tile's centers sent once and kept there), its order written to the tile's buffer as it comes back a frame or two
//! later, the order before it drawn meanwhile; without a worker pool, on this thread, `BUDGET` splats a frame at most,
//! the nearest tiles first, the others the frames after.
//!
//! On WebGPU and natively, the scene's (`isard_scene::city::splats`): a compute pass before the frame's sorts the tiles
//! the view turned from, then projects each splat once in the order drawn (`kernels`), into a buffer its quad's corners
//! read as an instance; the WebGL2 fallback, without compute, projects it at each corner. Here the fallback's sort, and
//! the target WebGPU draws them into when they are hidden by the scene's depth (`Alone`).

#[cfg(target_arch = "wasm32")]
use super::fetch::js_get;
use super::gpu::GpuSplats;
use crate::render::shaders::{self, Shader};
#[cfg(target_arch = "wasm32")]
use std::cell::Cell;
#[cfg(target_arch = "wasm32")]
use std::cell::RefCell;
#[cfg(target_arch = "wasm32")]
use std::collections::HashMap;
#[cfg(target_arch = "wasm32")]
use std::rc::Rc;
use tiles3d::vertices::{SplatSorting, sort_splats};
#[cfg(target_arch = "wasm32")]
use wasm_bindgen::{JsCast, JsValue};
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_futures::JsFuture;

/// The splats are projected by a compute pass (WebGPU), else at each corner of their quads (the WebGL2 fallback)
pub const PROJECTED: bool = !cfg!(feature = "webgl");

/// A projected splat, an instance of the quad drawn (`tiles3d.wgsl`'s `vertex_projected`)
pub const PROJECTED_VERTICES: wgpu::VertexBufferLayout<'static> = wgpu::VertexBufferLayout {
    array_stride: isard_scene::city::splats::PROJECTED_STRIDE as u64,
    step_mode: wgpu::VertexStepMode::Instance,
    attributes: &wgpu::vertex_attr_array![0 => Float32x4, 1 => Float16x2, 2 => Float16x2, 3 => Unorm8x4, 4 => Float32],
};

/// The view's turn (the cosine between the directions) under which a tile's order is kept: about a degree
const KEEP: f32 = 0.999_85;

/// Splats sorted a frame at most (a tile at least), on this thread
pub const BUDGET: usize = 500_000;

#[cfg(target_arch = "wasm32")]
thread_local! {
    /// The next key of a tile's splats in the workers
    static NEXT_KEY: Cell<u32> = const { Cell::new(1) };
}

/// The orders the workers sent back, by the key of their splats: the order (None: the worker had not their centers, or
/// failed) and the direction it was sorted for
#[cfg(target_arch = "wasm32")]
pub type SortInbox = Rc<RefCell<HashMap<u32, (Option<Vec<u32>>, [f32; 3])>>>;

/// A tile's splats sorted in a decoding worker: the pool, their key there, whether the worker holds their centers and
/// whether an order is on its way. Dropped with them: the worker forgets their centers, an order on its way is left
#[cfg(target_arch = "wasm32")]
pub struct WorkerSort {
    loader: JsValue,
    key: u32,
    sent: bool,
    waiting: bool,
    inbox: SortInbox,
}

#[cfg(target_arch = "wasm32")]
impl WorkerSort {
    /// Sorted in the workers of `loader` when it sorts (`sortSplats`); None otherwise
    pub fn new(loader: &JsValue, inbox: &SortInbox) -> Option<Self> {
        js_get(loader, "sortSplats").is_function().then(|| Self {
            loader: loader.clone(),
            key: NEXT_KEY.replace(NEXT_KEY.get().wrapping_add(1)),
            sent: false,
            waiting: false,
            inbox: inbox.clone(),
        })
    }
}

#[cfg(target_arch = "wasm32")]
impl Drop for WorkerSort {
    fn drop(&mut self) {
        self.inbox.borrow_mut().remove(&self.key);
        if self.sent
            && let Ok(forget) = js_get(&self.loader, "forgetSplats").dyn_into::<js_sys::Function>()
        {
            let _ = forget.call1(&self.loader, &JsValue::from(self.key));
        }
    }
}

/// Asks the workers for a tile's order for `direction`, unless one is on its way: its centers sent the first time
/// (and again after the worker lost them); `redraw` once it is back
#[cfg(target_arch = "wasm32")]
pub fn sort_in_worker(splats: &mut GpuSplats, direction: [f32; 3], redraw: &Rc<dyn Fn()>) {
    let Some(worker) = &mut splats.worker else {
        return;
    };

    if worker.waiting {
        return;
    }

    let Ok(sort) = js_get(&worker.loader, "sortSplats").dyn_into::<js_sys::Function>() else {
        return;
    };
    let centers = if worker.sent {
        JsValue::UNDEFINED
    } else {
        js_sys::Float32Array::from(bytemuck::cast_slice::<[f32; 3], f32>(&splats.centers)).into()
    };
    let Ok(promise) = sort
        .call3(
            &worker.loader,
            &JsValue::from(worker.key),
            &centers,
            &js_sys::Float32Array::from(&direction[..]),
        )
        .and_then(JsCast::dyn_into::<js_sys::Promise>)
    else {
        return;
    };
    let (key, inbox, redraw) = (worker.key, worker.inbox.clone(), redraw.clone());

    (worker.sent, worker.waiting) = (true, true);
    wasm_bindgen_futures::spawn_local(async move {
        let order = JsFuture::from(promise)
            .await
            .ok()
            .and_then(|order| order.dyn_into::<js_sys::Uint32Array>().ok())
            .map(|order| order.to_vec());

        inbox.borrow_mut().insert(key, (order, direction));
        redraw();
    });
}

/// Writes the order the workers sent back for a tile's splats, if one came; one that did not (the worker without
/// their centers) asked for again with them
#[cfg(target_arch = "wasm32")]
pub fn receive(splats: &mut GpuSplats, queue: &wgpu::Queue) {
    let Some(worker) = &mut splats.worker else {
        return;
    };
    let Some((order, direction)) = worker.inbox.borrow_mut().remove(&worker.key) else {
        return;
    };

    worker.waiting = false;
    match order {
        Some(order) if order.len() == splats.count as usize => {
            queue.write_buffer(&splats.order, 0, bytemuck::cast_slice(&order));
            splats.sorted_for = Some(direction);
        }
        _ => worker.sent = false,
    }
}

/// Whether a tile's splats were sorted for a view turned from `direction` (the view's in the tile's frame, unit)
pub fn turned(splats: &GpuSplats, direction: [f32; 3]) -> bool {
    splats.sorted_for.is_none_or(|sorted| dot(sorted, direction) < KEEP)
}

/// The dot product of two vectors
fn dot(a: [f32; 3], b: [f32; 3]) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

/// Sorts a tile's splats for `direction`, writing their order to its buffer
pub fn resort(
    splats: &mut GpuSplats,
    direction: [f32; 3],
    queue: &wgpu::Queue,
    scratch: &mut (Vec<u32>, SplatSorting),
) {
    let (order, sorting) = scratch;

    sort_splats(&splats.centers, direction, order, sorting);
    queue.write_buffer(&splats.order, 0, bytemuck::cast_slice(order));
    splats.sorted_for = Some(direction);
}

/// The format of the splats' own target: the frame's (premultiplied, blended the same way)
fn alone_format(frame: wgpu::TextureFormat) -> wgpu::TextureFormat {
    frame
}

/// The splats drawn off the frame's pass (WebGPU): into a target of their own at the frame's size, single-sampled (in
/// the frame's pass, its four samples blended each of their pixels four times: three quarters of their cost), hidden
/// by the scene's depth; then laid over the frame in its pass. The pipelines, shared by the layers
pub struct AlonePipelines {
    draw: wgpu::RenderPipeline,
    compose: wgpu::RenderPipeline,
    depth_layout: wgpu::BindGroupLayout,
    compose_layout: wgpu::BindGroupLayout,
}

impl AlonePipelines {
    /// `module` holding `fragment_splat_alone`, groups 1 and 3 the splats' (`layouts`); `frame` the frame pass's color
    /// target and its multisampling
    pub fn new(
        device: &wgpu::Device,
        module: &wgpu::ShaderModule,
        shared: &crate::render::Shared,
        (layer_layout, splat_layout): (&wgpu::BindGroupLayout, &wgpu::BindGroupLayout),
        frame: (&wgpu::ColorTargetState, wgpu::MultisampleState),
    ) -> Self {
        let texture = |binding| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: wgpu::ShaderStages::FRAGMENT,
            ty: wgpu::BindingType::Texture {
                sample_type: wgpu::TextureSampleType::Float { filterable: false },
                view_dimension: wgpu::TextureViewDimension::D2,
                multisampled: false,
            },
            count: None,
        };
        let depth_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("3d tiles splats scene depth"),
            entries: &[texture(9)],
        });
        let compose_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("3d tiles splats laid over"),
            entries: &[texture(0)],
        });
        let format = alone_format(frame.0.format);
        let blended = |format| wgpu::ColorTargetState {
            format,
            blend: Some(wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING),
            write_mask: wgpu::ColorWrites::ALL,
        };
        let draw_layout = shared.pipeline_layout(
            device,
            "3d tiles splats alone",
            &[layer_layout, &depth_layout, splat_layout],
        );
        let draw = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("3d tiles splats alone"),
            layout: Some(&draw_layout),
            vertex: wgpu::VertexState {
                module,
                entry_point: Some("vertex_projected"),
                compilation_options: wgpu::PipelineCompilationOptions::default(),
                buffers: &[Some(PROJECTED_VERTICES)],
            },
            fragment: Some(wgpu::FragmentState {
                module,
                entry_point: Some("fragment_splat_alone"),
                compilation_options: wgpu::PipelineCompilationOptions::default(),
                targets: &[Some(blended(format))],
            }),
            primitive: wgpu::PrimitiveState {
                topology: wgpu::PrimitiveTopology::TriangleStrip,
                ..Default::default()
            },
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            multiview_mask: None,
            cache: None,
        });
        let compose_module = shaders::module(device, &Shader::SplatsCompose);
        let compose_pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("3d tiles splats laid over"),
            bind_group_layouts: &[Some(&compose_layout)],
            immediate_size: 0,
        });
        let compose = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("3d tiles splats laid over"),
            layout: Some(&compose_pipeline_layout),
            vertex: wgpu::VertexState {
                module: &compose_module,
                entry_point: Some("vertex"),
                compilation_options: wgpu::PipelineCompilationOptions::default(),
                buffers: &[],
            },
            fragment: Some(wgpu::FragmentState {
                module: &compose_module,
                entry_point: Some("fragment"),
                compilation_options: wgpu::PipelineCompilationOptions::default(),
                targets: &[Some(blended(frame.0.format))],
            }),
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: Some(crate::render::no_depth()),
            multisample: frame.1,
            multiview_mask: None,
            cache: None,
        });

        Self {
            draw,
            compose,
            depth_layout,
            compose_layout,
        }
    }
}

/// A layer's splats drawn off the frame: its target at the frame's size, the groups binding the scene's depth and the
/// target to lay over
pub struct Alone {
    view: wgpu::TextureView,
    size: (u32, u32),
    depth_group: wgpu::BindGroup,
    compose_group: wgpu::BindGroup,
}

impl Alone {
    /// The target of `previous` if of the scene depth's size, else a new one; its groups for this frame's `scene_depth`
    pub fn of(
        device: &wgpu::Device,
        pipelines: &AlonePipelines,
        previous: Option<Self>,
        (scene_depth, size): (&wgpu::TextureView, (u32, u32)),
        format: wgpu::TextureFormat,
    ) -> Self {
        let view = previous.filter(|a| a.size == size).map_or_else(
            || {
                device
                    .create_texture(&wgpu::TextureDescriptor {
                        label: Some("3d tiles splats alone"),
                        size: wgpu::Extent3d {
                            width: size.0.max(1),
                            height: size.1.max(1),
                            depth_or_array_layers: 1,
                        },
                        mip_level_count: 1,
                        sample_count: 1,
                        dimension: wgpu::TextureDimension::D2,
                        format: alone_format(format),
                        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
                        view_formats: &[],
                    })
                    .create_view(&wgpu::TextureViewDescriptor::default())
            },
            |a| a.view,
        );
        let group = |layout, binding, resource: &wgpu::TextureView| {
            device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("3d tiles splats alone"),
                layout,
                entries: &[wgpu::BindGroupEntry {
                    binding,
                    resource: wgpu::BindingResource::TextureView(resource),
                }],
            })
        };

        Self {
            depth_group: group(&pipelines.depth_layout, 9, scene_depth),
            compose_group: group(&pipelines.compose_layout, 0, &view),
            view,
            size,
        }
    }

    /// Begins the pass drawing into the target, cleared; its pipeline and the scene's depth set (groups 0 and 1 to set)
    pub fn begin<'a>(
        &self,
        encoder: &'a mut wgpu::CommandEncoder,
        pipelines: &AlonePipelines,
        timestamp_writes: Option<wgpu::RenderPassTimestampWrites<'_>>,
    ) -> wgpu::RenderPass<'a> {
        let mut pass = encoder
            .begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("3d tiles splats alone"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &self.view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                timestamp_writes,
                occlusion_query_set: None,
                multiview_mask: None,
            })
            .forget_lifetime();

        pass.set_pipeline(&pipelines.draw);
        pass.set_bind_group(2, &self.depth_group, &[]);

        pass
    }

    /// Lays the target over the frame, in its pass (the layers after it set their own groups)
    pub fn compose(&self, pass: &mut wgpu::RenderPass<'_>, pipelines: &AlonePipelines) {
        pass.set_pipeline(&pipelines.compose);
        pass.set_bind_group(0, &self.compose_group, &[]);
        pass.draw(0..3, 0..1);
    }
}
