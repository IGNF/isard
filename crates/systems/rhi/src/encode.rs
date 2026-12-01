//! A render pass as the renderer records it, on any backend: the pipelines a module's steps make (`Pipelines`), and the
//! commands of a pass (`RenderPass`): a pipeline set, a group bound, vertex buffers, draws, the stencil's reference and
//! its clearing, the scissor of a layer's columns. The renderer (`isard-graphic-engine::renderer::encode`: `encode_list`,
//! `encode_node`) walks the lists and calls these; each backend (`wgpu::encode`, `metal::encode`) turns them into its
//! API's commands.
//!
//! Systems level: it knows no layer, no material and no frame of the map, only modules (WGSL), descriptions of
//! pipelines (`pipeline`) and the GPU's memory by handle (`memory`).

use crate::memory::{Buffer, Group, TargetFormat};
use crate::pipeline::{Step, Vertices};

/// A color attachment's format: the frame's (the backend's own: a canvas's, a window's), or a target's of the memory
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ColorFormat {
    /// The frame's colors (a canvas's, a window's)
    Frame,
    /// Four channels of 8 bits, normalized (the renderer's picking pass writes a feature's number and its layer's
    /// ordinal in them)
    Rgba8,
    /// A target's (`Gpu::target`)
    Target(TargetFormat),
}

/// What a pass does with its depth (and stencil): kept from the pass before or cleared, kept after it or let go
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct DepthOps {
    /// Kept from the pass before (a vector layer's ground points, then each of its sublayers), else cleared
    pub load: bool,
    /// Kept after its pass, for a pass after to read or load
    pub keep: bool,
}

/// What a pipeline draws into: its colors in order, a depth (and stencil) or none, the samples of a pixel
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Attachments<'a> {
    /// The formats of its color attachments, in order
    pub colors: &'a [ColorFormat],
    /// Its depth attachment's format, if any: the frame's and the scenes' depths `TargetFormat::Depth` (a depth and its
    /// stencil), a layer's own off the frame its own (`TargetFormat::DepthAlone`)
    pub depth: Option<TargetFormat>,
    /// Samples a pixel: the frame's (4), a target's (1)
    pub samples: u32,
}

/// The pipelines of a backend: a module made from its WGSL and its overrides, a step's pipeline from its description
pub trait Pipelines {
    /// A module as the backend keeps it (translated, compiled, its groups' layouts)
    type Module;
    /// A step's pipeline: its state, depth and stencil
    type Pipeline;

    /// The module of `wgsl`, its resources `reflected` (what its WGSL declares, `crate::reflect`), its overrides set to
    /// `constants`
    ///
    /// # Errors
    ///
    /// A module the backend does not take
    fn module(
        &self,
        wgsl: &str,
        reflected: &crate::reflect::Reflected,
        constants: &[(&str, f64)],
    ) -> Result<Self::Module, String>;

    /// The pipeline of `step` from `module`, its `vertices`, into `attachments`
    ///
    /// # Errors
    ///
    /// An entry point the module does not have, or a state the backend refuses
    fn pipeline(
        &self,
        module: &Self::Module,
        vertices: Vertices,
        attachments: Attachments<'_>,
        step: &Step,
    ) -> Result<Self::Pipeline, String>;
}

/// The commands of a render pass being recorded
pub trait RenderPass<P: Pipelines> {
    /// Draws with `pipeline` from now on (its state, its depth and stencil, its faces)
    fn set_pipeline(&mut self, pipeline: &P::Pipeline);

    /// Binds `group` as group `index` of `module` (its uniforms at its offset, its objects at their bindings, the
    /// backend's samplers and empty objects where the group leaves a binding empty)
    fn bind(&mut self, module: &P::Module, index: u32, group: &Group<'_>);

    /// Binds `buffer` from `offset` (bytes) as the pipeline's vertex buffer `slot`
    fn vertex_buffer(&mut self, slot: u32, buffer: &Buffer, offset: u64);

    /// Draws the indices `range` (first, end) of `indices` and whether they are 16 bits, `instances` (first, count)
    fn draw_indexed(&mut self, indices: (&Buffer, bool), range: (u32, u32), instances: (u32, u32));

    /// Draws the vertices `range` (first, end), `count` instances from the first bound
    fn draw(&mut self, range: (u32, u32), count: u32);

    /// The stencil's reference of the next draws
    fn stencil_reference(&mut self, reference: u32);

    /// The stencil cleared, the colors and depth drawn so far kept (a pass ended, another begun on them)
    ///
    /// # Errors
    ///
    /// A pass the backend cannot begin again
    fn clear_stencil(&mut self) -> Result<(), String>;

    /// Draws only within `columns` of the pass's target (device pixels from the left, from and to); None, all of it
    fn scissor(&mut self, columns: Option<[f32; 2]>);
}
