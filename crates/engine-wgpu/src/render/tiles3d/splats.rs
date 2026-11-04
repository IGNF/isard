//! The order of a tile's Gaussian splats: back to front along the view direction, so that they blend over each other.
//! Sorted again only when the view turns by more than a degree (a move along the same direction keeps their order), by
//! `tiles3d::vertices::sort_splats`; a frame sorts `BUDGET` splats at most, the nearest tiles first, the others the
//! frames after.
//!
//! On WebGPU, a compute pass before the frame's projects each splat once (`splats.wgsl`), in the order drawn, into a
//! buffer its quad's corners read as an instance; the WebGL2 fallback, without compute, projects it at each corner.

use super::gpu::GpuSplats;
use tiles3d::vertices::{SplatSorting, sort_splats};

/// The splats are projected by a compute pass (WebGPU), else at each corner of their quads (the WebGL2 fallback)
pub const PROJECTED: bool = !cfg!(feature = "webgl");

/// Bytes of a projected splat (`splats.wgsl`): its center (clip), its axes (two half floats each), its color and
/// opacity (RGBA8), its extent
const PROJECTED_STRIDE: u64 = 32;

/// Splats a workgroup of the projection projects (`splats.wgsl`)
const WORKGROUP: u32 = 256;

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

/// Splats sorted a frame at most (a tile at least)
pub const BUDGET: usize = 500_000;

/// Whether a tile's splats were sorted for a view turned from `direction` (the view's in the tile's frame, unit)
pub fn turned(splats: &GpuSplats, direction: [f32; 3]) -> bool {
    splats
        .sorted_for
        .is_none_or(|d| d[0] * direction[0] + d[1] * direction[1] + d[2] * direction[2] < KEEP)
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
        entries: &[storage(2, true), storage(3, false)],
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
                binding: 2,
                resource: splats.order.as_entire_binding(),
            },
            wgpu::BindGroupEntry {
                binding: 3,
                resource: buffer.as_entire_binding(),
            },
        ],
    });

    splats.projection = Some(Projection { buffer, group });

    bytes as usize
}

/// Records the projection of a tile's splats (the pass's pipeline and groups 0 and 1 set)
pub fn dispatch(pass: &mut wgpu::ComputePass<'_>, splats: &GpuSplats) {
    let Some(projection) = &splats.projection else {
        return;
    };

    pass.set_bind_group(2, &projection.group, &[]);
    pass.set_bind_group(3, &splats.group, &[]);
    pass.dispatch_workgroups(splats.count.div_ceil(WORKGROUP), 1, 1);
}
