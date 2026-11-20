//! The order of a tile's Gaussian splats: back to front along the view direction, so that they blend over each other.
//! Sorted again only when the view turns by more than a degree (a move along the same direction keeps their order).
//! On WebGPU, on the GPU (`sort.wgsl`: a counting sort of their depths, a single file's millions too); on the WebGL2
//! fallback, in a decoding worker (`TileLoaderLike.sortSplats`: the same `tiles3d::vertices::sort_splats`, each
//! tile's centers sent once and kept there), its order written to the tile's buffer as it comes back a frame or two
//! later, the order before it drawn meanwhile; without a worker pool, on this thread, `BUDGET` splats a frame at most,
//! the nearest tiles first, the others the frames after.
//!
//! On WebGPU, a compute pass before the frame's sorts the tiles the view turned from, then projects each splat once
//! (`splats.wgsl`), in the order drawn, into a buffer its quad's corners read as an instance; the WebGL2 fallback,
//! without compute, projects it at each corner.

#[cfg(target_arch = "wasm32")]
use super::fetch::js_get;
use super::gpu::GpuSplats;
use crate::render::shaders::{self, Shader};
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

/// Bytes of a projected splat (`splats.wgsl`): its center (clip), its axes (two half floats each), its color and
/// opacity (RGBA8), its extent
const PROJECTED_STRIDE: u64 = 32;

/// Splats a workgroup of the projection and of the sort handles (`splats.wgsl`, `sort.wgsl`)
const WORKGROUP: u32 = 256;
/// Workgroups a row of a dispatch, the most a dimension takes
const ROW: u32 = 65_535;
/// The sort's bins (`sort.wgsl`)
const BINS: u64 = 65_536;

/// The workgroups for `count` splats: in rows of `ROW` past that many (the shaders' index `x + y × ROW × WORKGROUP`)
fn grid(count: u32) -> (u32, u32) {
    let groups = count.div_ceil(WORKGROUP);

    (groups.min(ROW), groups.div_ceil(ROW))
}

/// A projected splat, an instance of the quad drawn (`tiles3d.wgsl`'s `vertex_projected`)
pub const PROJECTED_VERTICES: wgpu::VertexBufferLayout<'static> = wgpu::VertexBufferLayout {
    array_stride: PROJECTED_STRIDE,
    step_mode: wgpu::VertexStepMode::Instance,
    attributes: &wgpu::vertex_attr_array![0 => Float32x4, 1 => Float16x2, 2 => Float16x2, 3 => Unorm8x4, 4 => Float32],
};

/// A tile's splats projected for the frame: their buffer, and the projection's group (2) binding it with their order
pub struct Projection {
    pub buffer: wgpu::Buffer,
    group: wgpu::BindGroup,
}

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

/// The sort's uniforms (`sort.wgsl`'s `Sort`)
#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct SortUniforms {
    direction: [f32; 4],
    span: f32,
    count: u32,
    pad: [u32; 2],
}

/// The sort on the GPU (WebGPU): its four dispatches' pipelines, its group's layout, and the bins every tile's sort
/// counts in, one tile after the other
pub struct GpuSort {
    clear: wgpu::ComputePipeline,
    count: wgpu::ComputePipeline,
    scan: wgpu::ComputePipeline,
    place: wgpu::ComputePipeline,
    layout: wgpu::BindGroupLayout,
    bins: wgpu::Buffer,
}

impl GpuSort {
    /// The pipelines of `module` (`sort.wgsl` in it), groups 0 and 1 the projection's (`layouts`), 3 the splats' data
    pub fn new(
        device: &wgpu::Device,
        module: &wgpu::ShaderModule,
        shared: &crate::render::Shared,
        (layer_layout, splat_layout): (&wgpu::BindGroupLayout, &wgpu::BindGroupLayout),
    ) -> Self {
        let entry = |binding, ty| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: wgpu::ShaderStages::COMPUTE,
            ty: wgpu::BindingType::Buffer {
                ty,
                has_dynamic_offset: false,
                min_binding_size: None,
            },
            count: None,
        };
        let storage = wgpu::BufferBindingType::Storage { read_only: false };
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("3d tiles splats sort"),
            entries: &[
                entry(4, wgpu::BufferBindingType::Uniform),
                entry(5, storage),
                entry(6, storage),
                entry(7, storage),
            ],
        });
        let pipeline_layout =
            shared.pipeline_layout(device, "3d tiles splats sort", &[layer_layout, &layout, splat_layout]);
        let pipeline = |entry_point| {
            device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
                label: Some("3d tiles splats sort"),
                layout: Some(&pipeline_layout),
                module,
                entry_point: Some(entry_point),
                compilation_options: wgpu::PipelineCompilationOptions::default(),
                cache: None,
            })
        };

        Self {
            clear: pipeline("clear"),
            count: pipeline("count"),
            scan: pipeline("scan"),
            place: pipeline("place"),
            bins: device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("3d tiles splats bins"),
                size: BINS * 4,
                usage: wgpu::BufferUsages::STORAGE,
                mapped_at_creation: false,
            }),
            layout,
        }
    }
}

/// A tile's sort on the GPU: its uniforms, its splats' bins, its group; `due` once the view turned, until the next
/// projection sorts them
pub struct TileSort {
    uniforms: wgpu::Buffer,
    _keys: wgpu::Buffer,
    group: wgpu::BindGroup,
    due: Cell<bool>,
}

impl TileSort {
    /// The sort of `count` splats drawn in `order`, its group bound to the bins of `sort`
    fn new(device: &wgpu::Device, sort: &GpuSort, order: &wgpu::Buffer, count: u32) -> Self {
        let uniforms = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("3d tiles splats sort"),
            size: size_of::<SortUniforms>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let keys = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("3d tiles splats bins of each"),
            size: u64::from(count.max(1)) * 4,
            usage: wgpu::BufferUsages::STORAGE,
            mapped_at_creation: false,
        });
        let group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("3d tiles splats sort"),
            layout: &sort.layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 4,
                    resource: uniforms.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 5,
                    resource: sort.bins.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 6,
                    resource: keys.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 7,
                    resource: order.as_entire_binding(),
                },
            ],
        });

        Self {
            uniforms,
            _keys: keys,
            group,
            due: Cell::new(false),
        }
    }
}

/// Sorts a tile's splats on the GPU for `direction` (WebGPU): its uniforms written, the sort due in the next projection;
/// the bytes its first sort held
pub fn resort_on_gpu(
    splats: &mut GpuSplats,
    direction: [f32; 3],
    (device, queue): (&wgpu::Device, &wgpu::Queue),
    sort: &GpuSort,
) -> usize {
    let mut held = 0;

    if splats.sort.is_none() {
        held = splats.count as usize * 4;
        splats.sort = Some(TileSort::new(device, sort, &splats.order, splats.count));
    }

    let Some(made) = &splats.sort else {
        return held;
    };
    // The depths of the box's corners along the view: the farthest and the nearest
    let [lo, hi] = splats.bounds;
    let depths = (0..8).map(|k| {
        let corner = [0, 1, 2].map(|axis| if k >> axis & 1 == 0 { lo[axis] } else { hi[axis] });

        dot(corner, direction)
    });
    let (near, far) = depths.fold((f32::INFINITY, f32::NEG_INFINITY), |(n, f), d| (n.min(d), f.max(d)));
    let uniforms = SortUniforms {
        direction: [direction[0], direction[1], direction[2], far],
        span: (near - far).min(-1e-6),
        count: splats.count,
        pad: [0; 2],
    };

    queue.write_buffer(&made.uniforms, 0, bytemuck::bytes_of(&uniforms));
    made.due.set(true);
    splats.sorted_for = Some(direction);

    held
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

/// The layout of the projection's group (2): a tile's order of its splats, and those projected
pub fn projection_layout(device: &wgpu::Device) -> wgpu::BindGroupLayout {
    let storage = |binding, read_only| wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::COMPUTE,
        ty: wgpu::BindingType::Buffer {
            ty: wgpu::BufferBindingType::Storage { read_only },
            has_dynamic_offset: false,
            min_binding_size: None,
        },
        count: None,
    };

    device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("3d tiles splats projection"),
        entries: &[storage(9, true), storage(10, false)],
    })
}

/// A tile's splats' projection, made the first time they are drawn: the bytes it holds
pub fn project(splats: &mut GpuSplats, device: &wgpu::Device, layout: &wgpu::BindGroupLayout) -> usize {
    if splats.projection.is_some() {
        return 0;
    }

    let bytes = u64::from(splats.count) * PROJECTED_STRIDE;
    let buffer = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("3d tiles splats projected"),
        size: bytes,
        usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::VERTEX,
        mapped_at_creation: false,
    });
    let group = device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("3d tiles splats projection"),
        layout,
        entries: &[
            wgpu::BindGroupEntry {
                binding: 9,
                resource: splats.order.as_entire_binding(),
            },
            wgpu::BindGroupEntry {
                binding: 10,
                resource: buffer.as_entire_binding(),
            },
        ],
    });

    splats.projection = Some(Projection { buffer, group });

    bytes as usize
}

/// Records the sort of a tile's splats if due, then their projection by `project` (groups 0 and 1 set)
pub fn dispatch(
    pass: &mut wgpu::ComputePass<'_>,
    splats: &GpuSplats,
    (project, sort): (&wgpu::ComputePipeline, Option<&GpuSort>),
) {
    let Some(projection) = &splats.projection else {
        return;
    };
    let (x, y) = grid(splats.count);

    pass.set_bind_group(3, &splats.group, &[]);
    if let (Some(sort), Some(tile)) = (sort, &splats.sort)
        && tile.due.replace(false)
    {
        pass.set_bind_group(2, &tile.group, &[]);
        pass.set_pipeline(&sort.clear);
        pass.dispatch_workgroups((BINS / u64::from(WORKGROUP)) as u32, 1, 1);
        pass.set_pipeline(&sort.count);
        pass.dispatch_workgroups(x, y, 1);
        pass.set_pipeline(&sort.scan);
        pass.dispatch_workgroups(1, 1, 1);
        pass.set_pipeline(&sort.place);
        pass.dispatch_workgroups(x, y, 1);
        pass.set_pipeline(project);
    }
    pass.set_bind_group(2, &projection.group, &[]);
    pass.dispatch_workgroups(x, y, 1);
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
            entries: &[texture(8)],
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
            depth_group: group(&pipelines.depth_layout, 8, scene_depth),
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
