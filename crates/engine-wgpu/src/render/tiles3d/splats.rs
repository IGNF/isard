//! The order of a tile's Gaussian splats: back to front along the view direction, so that they blend over each other.
//! Sorted again only when the view turns by more than a degree (a move along the same direction keeps their order), by
//! `tiles3d::vertices::sort_splats`; a frame sorts `BUDGET` splats at most, the nearest tiles first, the others the
//! frames after.

use super::gpu::GpuSplats;
use tiles3d::vertices::{SplatSorting, sort_splats};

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
