//! The order of a tile's Gaussian splats: back to front along the view direction, so that they blend over each other.
//! Sorted again only when the view turns (a move along the same direction keeps their order), by
//! `tiles3d::vertices::sort_splats`.

use super::gpu::GpuSplats;
use tiles3d::vertices::sort_splats;

/// The view's turn (the cosine between the directions) under which a tile's order is kept
const KEEP: f32 = 0.999_99;

/// Sorts a tile's splats again if the view turned since (`direction`: the view's in the tile's frame, unit), writing
/// their order to its buffer; true if it did
pub fn resort(
    splats: &mut GpuSplats,
    direction: [f32; 3],
    queue: &wgpu::Queue,
    scratch: &mut (Vec<u32>, Vec<u32>),
) -> bool {
    let turned = splats
        .sorted_for
        .is_none_or(|d| d[0] * direction[0] + d[1] * direction[1] + d[2] * direction[2] < KEEP);

    if !turned {
        return false;
    }

    let (order, counts) = scratch;

    sort_splats(&splats.centers, direction, order, counts);
    queue.write_buffer(&splats.order, 0, bytemuck::cast_slice(order));
    splats.sorted_for = Some(direction);

    true
}
