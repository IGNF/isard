//! The anchor of a layer drawn over the ground, as the modules read it (`overlay.wgsl`'s `Anchor`, group 1 of the
//! layers over the ground): its coordinates relative to the camera, exact at any zoom (`view::anchor`), the globe's
//! horizon, its page table over the relief, the depth bias, its draped raster's. Made here for every backend, written
//! once a frame per layer.

use crate::view::anchor;
use glam::DVec2;
use isard_map::camera::View;
use isard_map::camera::tiles::TileId;
use isard_rhi::memory::Image;

/// What a layer over the ground reads of a raster source's tiles on the GPU (the relief under it, a raster draped on
/// it): which tile is in which slot of its pool, what changed, the pool itself. The source and its loading are the
/// backend's until #529's step 4; a layer reads them through this
pub trait TilePool {
    /// Changes whenever the pool's content changes (a tile entered it, maybe in the slot of one evicted)
    fn generation(&self) -> u64;

    /// Whether every tile that entered or left the pool since `generation` lies outside `extent` (Mercator); None when
    /// not all are known any more
    fn changed_outside(&self, generation: u64, extent: (DVec2, DVec2)) -> Option<bool>;

    /// The tiles in the pool and their slots
    fn loaded(&self) -> Box<dyn Iterator<Item = (TileId, u16)> + '_>;

    /// The deepest level it loads
    fn max_z(&self) -> u8;

    /// Its opacity and saturation, as a draped raster shows them
    fn strength(&self) -> [f32; 2];

    /// The pool
    fn pool(&self) -> &Image;

    /// The lowest and highest values (a relief's altitudes, metres) its loaded tiles give over a Mercator extent
    /// `min`..`max`
    fn height_range(&self, min: DVec2, max: DVec2) -> (f32, f32);

    /// The value at a Mercator point (a relief's altitude, metres, before exaggeration), from its finest tile loaded
    /// there; None without one
    fn altitude(&self, m: DVec2) -> Option<f64>;
}

/// A layer's anchor, past what the view says
#[derive(Clone, Copy, Debug, Default)]
pub struct Anchor {
    /// The layer's origin (Mercator)
    pub origin: DVec2,
    /// The viewport, device pixels
    pub viewport: (f64, f64),
    /// Its page table over the relief: the first cell and the level of its cells
    pub page: ((u32, u32), u8),
    /// The relief's vertical exaggeration, 0 when the layer lies on a flat ground
    pub exaggeration: f32,
    /// The first handle of its features in the picking pass
    pub pick_base: u32,
    /// The bottom and top of a vector tile's prisms (metres)
    pub heights: (f64, f64),
    /// Its draped raster's: its first cell's corner from the origin, cells per unit and level + 1; the first cell, on
    /// every face or not; the opacity and the saturation. Zeros without one
    pub raster: [[f32; 4]; 3],
}

/// The anchor's uniforms, as `overlay.wgsl` reads them
#[repr(C)]
#[derive(Clone, Copy, Debug, bytemuck::Pod, bytemuck::Zeroable)]
pub struct AnchorUniforms {
    origin: [f32; 2],
    camera_hi: [f32; 2],
    camera_lo: [f32; 2],
    viewport: [f32; 2],
    horizon: [f32; 4],
    page: [f32; 4],
    bias: [f32; 4],
    raster: [f32; 4],
    raster_first: [f32; 4],
    raster_style: [f32; 4],
}

impl AnchorUniforms {
    /// The uniforms of `anchor` in `view`
    #[must_use]
    pub fn new(view: &View, anchor: &Anchor) -> Self {
        let camera = anchor::camera_offset(view, anchor.origin);
        let ((xh, xl), (yh, yl)) = (anchor::split(camera.x), anchor::split(camera.y));
        let ((x, y), level) = anchor.page;
        // A shader's bias is its `DEPTH_BIAS` times this: WebGL's 2 × near × fraction, in a 0 to 1 clip depth (half
        // as deep)
        let bias = view.near;
        let [raster, raster_first, raster_style] = anchor.raster;

        Self {
            origin: [anchor.origin.x as f32, anchor.origin.y as f32],
            camera_hi: [xh, yh],
            camera_lo: [xl, yl],
            viewport: [(anchor.viewport.0 / 2.0) as f32, (anchor.viewport.1 / 2.0) as f32],
            horizon: anchor::horizon(view),
            page: [x as f32, y as f32, f64::from(1u32 << level) as f32, anchor.exaggeration],
            bias: [
                bias as f32,
                anchor.pick_base as f32,
                anchor.heights.0 as f32,
                anchor.heights.1 as f32,
            ],
            raster,
            raster_first,
            raster_style,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_uniforms_are_as_overlay_wgsl_lays_them() {
        // Four vec2, six vec4
        assert_eq!(size_of::<AnchorUniforms>(), (4 * 2 + 6 * 4) * 4);
    }
}
