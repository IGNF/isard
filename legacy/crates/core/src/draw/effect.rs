//! An effect over the frame (`GeoMap.addEffect`) by its interface, as every backend draws it: the page's WGSL after
//! `effects.wgsl`'s prelude (`Shader::Effect`), a triangle over the screen (`STEP`: `effect_vertex`, then
//! `effect_fragment`, its color written as it is, no depth), from the last effect's image (the frame's, for the first)
//! into the next (the canvas, for the last), single sampled. Its groups: the view at 0, its own at 1 (`EffectDraw::
//! group`): its uniforms (`EffectUniforms`), the image it reads, the scene's depth in a color, a sampler (the
//! backend's), the layers' ids by their ordinal in the picking pass, the features' ids over the canvas. Not a
//! `Material`: its module is the page's, one an effect.

use crate::view::camera::View;
use isard_graphic_engine::renderer::view::matrix;
use isard_rhi::memory::{Buffer, Group, Object};
use isard_rhi::pipeline::{Blend, Compare, Stencil, Step};

/// Numbers an effect gives its WGSL (`fx.values`), four a vec4
pub const VALUES: usize = 4 * 12;

/// Layers whose ids a pixel can tell (their ordinal in the picking pass's alpha)
pub const LAYERS: usize = 256;

/// An effect's step: over the screen, its color written as it is
pub const STEP: Step = Step {
    vertex: "effect_vertex",
    fragment: "effect_fragment",
    depth_write: false,
    compare: Compare::Always,
    stencil: Stencil::None,
    colors: true,
    blend: Blend::Replace,
};

/// An effect's uniforms, as `effects.wgsl` reads them
#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
pub struct EffectUniforms {
    /// Clip space (WebGL's) to the local frame: a pixel's place from its depth
    inverse: [f32; 16],
    /// The canvas (device pixels), the time (s), the device pixel ratio
    size: [f32; 4],
    /// Metres per unit of the local frame (its vertical scale at the center), whether the depth and the ids are bound
    frame: [f32; 4],
    values: [f32; VALUES],
}

impl EffectUniforms {
    /// Of a frame from `view` over a canvas of `size` (device pixels), at `time` (s) and `pixel_ratio`; whether it reads
    /// the scene's `depth` and the features' `ids`, its `values`
    #[must_use]
    pub fn new(
        view: &View,
        (size, time, pixel_ratio): ((u32, u32), f64, f64),
        (depth, ids): (bool, bool),
        values: [f32; VALUES],
    ) -> Self {
        Self {
            inverse: matrix(&view.inverse),
            size: [size.0 as f32, size.1 as f32, time as f32, pixel_ratio as f32],
            frame: [
                (1.0 / view.vertical) as f32,
                if depth { 1.0 } else { 0.0 },
                if ids { 1.0 } else { 0.0 },
                0.0,
            ],
            values,
        }
    }
}

/// An effect of a frame, as a backend draws it: its WGSL, its uniforms written, what it reads besides its input
#[derive(Clone, Copy, Debug)]
pub struct EffectDraw<'a> {
    /// Its number, its module's key
    pub id: u32,
    /// The page's WGSL (its `effect` function)
    pub source: &'a str,
    /// Its uniforms (`EffectUniforms`)
    pub uniforms: &'a Buffer,
    /// The layers' ids by their ordinal in the picking pass (`LAYERS` u32)
    pub layers: &'a Buffer,
    /// The scene's depth in a color, when it reads it (none: the backend's empty image)
    pub depth: Option<Object>,
    /// The features' ids over the canvas, when it reads them (none: the backend's empty image)
    pub ids: Option<Object>,
}

impl EffectDraw<'_> {
    /// Its group (1), reading `input` (the last effect's image, the frame's for the first)
    #[must_use]
    pub fn group(&self, input: Object) -> Group<'_> {
        Group::new(
            self.uniforms,
            &[Some(input), self.depth, None, Some(self.layers.object()), self.ids],
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_uniforms_are_as_effects_wgsl_lays_them() {
        // inverse, size, frame, then 12 vec4 of values
        assert_eq!(size_of::<EffectUniforms>(), 4 * (16 + 4 + 4 + VALUES));
    }
}
