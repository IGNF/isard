//! A ground layer: a fragment shader of the application's, run over the ground itself. The ground's tiles of the
//! frame are drawn once more with it, so it lies on the relief exactly as the basemap does, at any tilt, and costs one
//! fragment per pixel of ground where it shows. For fields the application computes and the GPU draws: water depth
//! from a terrain grid and levels per section, a heat map…
//!
//! The application gives a WGSL function `fn ground(offset: vec2f) -> vec4f`: the color (premultiplied alpha) of the
//! ground at `offset`, the Mercator offset of the pixel from the layer's anchor, in 32 bits (exact to
//! the millimetre within some 15 km of the anchor, to 3 cm at 500 km). Its uniforms are declared with
//! their types when the layer is made and read as `u.<name>`; its textures are globals by their names, sampled with
//! `isard_linear` or `isard_nearest` (or read with `textureLoad`); `isard.zoom`, `isard.pixel_ratio` and
//! `ISARD_CIRCUMFERENCE` come with them. Only the ground tiles that meet the layer's bounds are drawn.
//!
//! What it draws and its data on the GPU are the renderer's (`isard_graphic_engine::renderer::custom::ground`).

use crate::Frame;
use glam::DVec2;
use isard_graphic_engine::renderer::custom::ground::{GroundLayerDraws, GroundLayerView};
use isard_graphic_engine::renderer::frame::LayerFrame;
use isard_graphic_engine::renderer::graph::Layering;
use isard_graphic_engine::renderer::ground::Ground;
use isard_map::camera::View;
use isard_map::ground::kept::KeptAltitudes;
use isard_map::ground::tiles::ground_view;
use isard_map::map::layer::FrameScene;
use isard_map::map::layer::Layer;
use isard_map::map::update::FrameLoading;
use isard_rhi::memory::Gpu;
use std::any::Any;

/// A ground layer: what it draws, and where it shows
pub struct GroundLayer {
    /// What it draws: its uniforms and textures set there
    pub draws: GroundLayerDraws,
    /// The Mercator point its shader's offsets are taken from
    pub anchor: DVec2,
    /// The Mercator box it shows in: its least and greatest corners
    pub bounds: (DVec2, DVec2),
}

/// Where the camera is over the ground, as a ground layer's shader reads it
pub struct GroundCamera {
    /// The camera's center (Mercator)
    pub center: DVec2,
    /// Its zoom
    pub zoom: f64,
    /// The atmosphere's fog over the ground: its color and range; none without an atmosphere
    pub fog: Option<([f32; 3], [f32; 2])>,
}

impl GroundLayer {
    /// A layer running `code` with `uniforms` (each a name and its WGSL type) inside `bounds`, its offsets from
    /// `anchor`, on a body of `circumference` metres
    ///
    /// # Errors
    ///
    /// A uniform's name or type WGSL does not take
    pub fn new(
        gpu: &dyn Gpu,
        (code, uniforms): (&str, &[(String, String)]),
        circumference: f64,
        anchor: DVec2,
        bounds: (DVec2, DVec2),
    ) -> Result<Self, String> {
        Ok(Self {
            draws: GroundLayerDraws::new(gpu, code, uniforms, circumference)?,
            anchor,
            bounds,
        })
    }

    /// Writes its uniforms and lists its draws for the frame: the tiles of `ground` recorded so far (the map's, the
    /// layers under it prepared) that meet its bounds. Called by the map's view in place of `Layer::update`, which
    /// knows no ground
    pub fn prepare(&mut self, frame: &Frame<'_>, ground: &Ground, camera: &GroundCamera) {
        let (min, max) = self.bounds;
        let view = GroundLayerView {
            center: camera.center - self.anchor,
            bounds: (min - self.anchor, max - self.anchor),
            zoom: camera.zoom,
            pixel_ratio: frame.pixel_ratio,
            fog: camera.fog,
            curved: ground_view(frame.view).curved,
        };

        self.draws.prepare(frame.gpu, ground, &view, |tile_min, tile_max| {
            meets((min, max), (tile_min, tile_max))
        });
    }
}

/// Whether a tile (its corners in Mercator, x from 0 to 1) meets `bounds`, or their copy a world east or west: bounds
/// across the antimeridian go on past 0 or 1
fn meets((min, max): (DVec2, DVec2), (tile_min, tile_max): (DVec2, DVec2)) -> bool {
    tile_min.y <= max.y
        && tile_max.y >= min.y
        && [-1.0, 0.0, 1.0]
            .into_iter()
            .any(|world| tile_min.x <= max.x + world && tile_max.x >= min.x + world)
}

/// Its list is written by the frame's scene with the map's ground (`layered_map::frame_scene::Listing::OverGround`),
/// not by `lists`: its draws are the ground's tiles
impl Layer for GroundLayer {
    // Prepared with the map's ground (`prepare`)
    fn update(&mut self, _frame: &LayerFrame<'_, View, KeptAltitudes>, _loading: &FrameLoading<'_>) -> bool {
        false
    }

    fn lists<'a>(&'a self, _scene: &mut FrameScene<'a>, _layering: Layering) {}

    fn draws_on_ground(&self) -> bool {
        true
    }

    fn as_any(&self) -> Option<&dyn Any> {
        Some(self)
    }

    fn as_any_mut(&mut self) -> Option<&mut dyn Any> {
        Some(self)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bounds_across_the_antimeridian_meet_the_tiles_on_both_sides() {
        // From 170° to 190° of longitude, and tiles of zoom 6 (1/64 of the world)
        let bounds = (DVec2::new(350.0 / 360.0, 0.5), DVec2::new(370.0 / 360.0, 0.56));
        let tile = |x: f64| {
            (
                DVec2::new(x / 64.0, 0.5),
                DVec2::new((x + 1.0) / 64.0, 0.5 + 1.0 / 64.0),
            )
        };

        assert!(meets(bounds, tile(63.0)));
        assert!(meets(bounds, tile(0.0)));
        assert!(!meets(bounds, tile(3.0)));
        assert!(!meets(bounds, tile(60.0)));
    }
}
