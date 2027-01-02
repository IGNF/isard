//! The page's effects over the frame (`GeoMap.addEffect`): each the page's WGSL (its `effect` function),
//! at its order among the others (the lower first; the same, in the order added), reading the scene's depth and the
//! features' ids if it asks, its numbers (`fx.values`), shown or hidden; its uniforms in the GPU's memory written each
//! frame (`prepare`). One is drawn once its backend compiled its module (`set_compiled`): one that does not is reported
//! and left out.
//!
//! Every backend draws one the same way (`EffectDraw`): the page's WGSL after `effects.wgsl`'s prelude
//! (`Shader::Effect`), a triangle over the screen (`STEP`: `effect_vertex`, then `effect_fragment`, its color written
//! as it is, no depth), from the last effect's image (the frame's, for the first) into the next (the canvas, for the
//! last), single sampled. Its groups: the view at 0, its own at 1 (`EffectDraw::group`): its uniforms, the image it
//! reads, the scene's depth in a color, a sampler (the backend's), the layers' ids by their ordinal in the picking
//! pass, the features' ids over the canvas. Not a `Material`: its module is the page's, one an effect.
//!
//! The renderer's part of it is here too: the pipelines made (`Renderer::make_effect`), the passes encoded after the
//! frame's (`Renderer::encode_effects`, called by `Renderer::draw_with`).

use super::frame::Renderer;
use super::graph::timed;
use super::view::matrix;
use crate::shaders::Shader;
use crate::shaders::reflected::VIEW_UNIFORMS;
use glam::DMat4;
use isard_rhi::encode::{Attachments, Backend, ColorFormat, Commands, PassInto, Pipelines, RenderPass, TimedPart};
use isard_rhi::memory::{Buffer, Gpu, Group, Image, Object};
use isard_rhi::pipeline::{Blend, Compare, Stencil, Step, Topology, Vertices, Winding};
use isard_rhi::reflect::{Binding, Dimension, Reflected, Sample, Sampling};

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

/// What an effect's module declares: the prelude's resources (`effects.wgsl`), all of them taken as read by the
/// fragments, the page's code not being read
#[must_use]
pub fn reflected() -> Reflected {
    let image = Binding::Texture(Sample::Float { filterable: true }, Dimension::D2);
    let resources = vec![
        (0, 0, Binding::Uniforms(VIEW_UNIFORMS)),
        (1, 0, Binding::Uniforms(size_of::<EffectUniforms>() as u64)),
        (1, 1, image),
        (1, 2, image),
        (1, 3, Binding::Sampler(Sampling::Linear)),
        (1, 4, Binding::Uniform),
        (1, 5, image),
    ];

    Reflected {
        uses: vec![
            (STEP.vertex.to_owned(), vec![false; resources.len()]),
            (STEP.fragment.to_owned(), vec![true; resources.len()]),
        ],
        resources,
    }
}

/// The pass of an effect into `image`, the next one's input
#[must_use]
pub const fn pass_into<'a>(image: &'a [&'a Image; 1]) -> PassInto<'a> {
    PassInto {
        colors: image,
        layer: 0,
        load: false,
        keep_colors: true,
        viewport: None,
        depth: None,
        mips: &[],
    }
}

/// An effect's uniforms, as `effects.wgsl` reads them
#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
pub struct EffectUniforms {
    /// The camera's clip space (z from -1 to 1) to the local frame: a pixel's place from its depth
    inverse: [f32; 16],
    /// The canvas (device pixels), the time (s), the device pixel ratio
    size: [f32; 4],
    /// Metres per unit of the local frame (its vertical scale at the center), whether the depth and the ids are bound
    frame: [f32; 4],
    values: [f32; VALUES],
}

/// What the effects read of a frame
#[derive(Clone, Copy, Debug)]
pub struct EffectFrame<'a> {
    /// The camera's clip space (z from -1 to 1) to the local frame
    pub inverse: &'a DMat4,
    /// Units of the local frame per metre of altitude, at the center
    pub vertical: f64,
    /// The canvas (device pixels)
    pub size: (u32, u32),
    /// The time (s)
    pub time: f64,
    /// Device pixels per CSS pixel
    pub pixel_ratio: f64,
}

impl EffectUniforms {
    /// Of `frame`; whether the effect reads the scene's `depth` and the features' `ids`, its `values`
    fn new(frame: &EffectFrame<'_>, (depth, ids): (bool, bool), values: [f32; VALUES]) -> Self {
        Self {
            inverse: matrix(frame.inverse),
            size: [
                frame.size.0 as f32,
                frame.size.1 as f32,
                frame.time as f32,
                frame.pixel_ratio as f32,
            ],
            frame: [
                (1.0 / frame.vertical) as f32,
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
    /// Its number among the page's effects, never given twice: the renderer keeps its pipeline under it, made once and
    /// let go with the effect (`Renderer::{make_effect, forget_effect}`)
    pub id: u32,
    /// The page's WGSL (its `effect` function)
    pub source: &'a str,
    /// Its uniforms, written for the frame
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

/// One effect
struct Effect {
    id: u32,
    source: String,
    values: [f32; VALUES],
    order: f64,
    /// It reads the scene's depth, the features' ids
    reads: (bool, bool),
    enabled: bool,
    compiled: bool,
    uniforms: Buffer,
}

/// The effects of a map, in their order, and what they read besides the frame's image
pub struct Effects {
    list: Vec<Effect>,
    next: u32,
    /// The layers' ids by their ordinal in the picking pass this frame (`layer_at`)
    layers: Buffer,
}

impl Effects {
    /// None yet, their layers' table in `gpu`'s memory
    pub fn new(gpu: &dyn Gpu) -> Self {
        Self {
            list: Vec::new(),
            next: 1,
            layers: gpu.uniforms((LAYERS * 4) as u64),
        }
    }

    /// Adds an effect of WGSL `source` (its `effect` function) at `order` among the others, reading the scene's depth
    /// if `depth`, the features' ids if `ids`; its id. Drawn once compiled (`set_compiled`)
    pub fn add(&mut self, gpu: &dyn Gpu, source: &str, (order, depth, ids): (f64, bool, bool)) -> u32 {
        let id = self.next;

        self.next += 1;
        self.list.push(Effect {
            id,
            source: source.to_owned(),
            values: [0.0; VALUES],
            order,
            reads: (depth, ids),
            enabled: true,
            compiled: false,
            uniforms: gpu.uniforms(size_of::<EffectUniforms>() as u64),
        });
        // Stable: the same order in the order added
        self.list.sort_by(|a, b| a.order.total_cmp(&b.order));

        id
    }

    /// Its backend compiled effect `id`'s module: drawn from now on
    pub fn set_compiled(&mut self, id: u32) {
        if let Some(effect) = self.list.iter_mut().find(|e| e.id == id) {
            effect.compiled = true;
        }
    }

    /// The numbers an effect's WGSL reads (`fx.values`), as many as given up to `VALUES`
    pub fn set_values(&mut self, id: u32, values: &[f32]) {
        if let Some(effect) = self.list.iter_mut().find(|e| e.id == id) {
            let n = values.len().min(VALUES);

            effect.values = [0.0; VALUES];
            effect.values[..n].copy_from_slice(&values[..n]);
        }
    }

    /// Shows or hides an effect
    pub fn set_enabled(&mut self, id: u32, enabled: bool) {
        if let Some(effect) = self.list.iter_mut().find(|e| e.id == id) {
            effect.enabled = enabled;
        }
    }

    /// Removes an effect
    pub fn remove(&mut self, id: u32) {
        self.list.retain(|e| e.id != id);
    }

    /// Those drawn: shown and compiled, in their order
    fn drawn(&self) -> impl Iterator<Item = &Effect> {
        self.list.iter().filter(|e| e.enabled && e.compiled)
    }

    /// Whether an effect draws this frame
    #[must_use]
    pub fn active(&self) -> bool {
        self.drawn().next().is_some()
    }

    /// Whether one of those drawn reads the scene's depth
    #[must_use]
    pub fn wants_depth(&self) -> bool {
        self.drawn().any(|e| e.reads.0)
    }

    /// Whether one of those drawn reads the features' ids
    #[must_use]
    pub fn wants_ids(&self) -> bool {
        self.drawn().any(|e| e.reads.1)
    }

    /// The layers' ids by their ordinal in the picking pass this frame (`layer_at`)
    pub fn set_layers(&self, gpu: &dyn Gpu, ids: &[u32]) {
        let mut table = [0u32; LAYERS];
        let n = ids.len().min(LAYERS);

        table[..n].copy_from_slice(&ids[..n]);
        gpu.write(&self.layers, 0, bytemuck::cast_slice(&table));
    }

    /// Writes the uniforms of those drawn this `frame`, the scene's depth in a color and the features' ids they may
    /// read (`read`)
    pub fn prepare(&self, gpu: &dyn Gpu, frame: &EffectFrame<'_>, read: (Option<Object>, Option<Object>)) {
        for effect in self.drawn() {
            let reads = (effect.reads.0 && read.0.is_some(), effect.reads.1 && read.1.is_some());

            gpu.write(
                &effect.uniforms,
                0,
                bytemuck::bytes_of(&EffectUniforms::new(frame, reads, effect.values)),
            );
        }
    }

    /// Those drawn this frame, in their order, as a backend draws them, reading the scene's depth in a color and the
    /// features' ids (`read`, as `prepare` was given them)
    #[must_use]
    pub fn draws(&self, read: (Option<Object>, Option<Object>)) -> Vec<EffectDraw<'_>> {
        self.drawn()
            .map(|effect| EffectDraw {
                id: effect.id,
                source: &effect.source,
                uniforms: &effect.uniforms,
                layers: &self.layers,
                depth: read.0.filter(|_| effect.reads.0),
                ids: read.1.filter(|_| effect.reads.1),
            })
            .collect()
    }
}

/// An effect of the page (`Effects`' id of it), its module and its pipeline
pub(super) struct EffectPipeline<P: Pipelines> {
    id: u32,
    module: P::Module,
    pipeline: P::Pipeline,
}

impl<B: Backend> Renderer<B> {
    /// The pipelines of `effects`, each made the first time it is drawn, and the images they pass from one to the next
    pub(super) fn prepare_effects(&mut self, backend: &B, effects: &[EffectDraw<'_>]) -> Result<(), String> {
        let (size, images) = &mut self.effect_images;

        if *size != backend.size() {
            *size = backend.size();
            images.clear();
        }
        // Those of effects taken off let go
        images.truncate(effects.len().min(2));
        while images.len() < effects.len().min(2) {
            images.push(backend.frame_image());
        }
        for draw in effects {
            if !self.effects.iter().any(|effect| effect.id == draw.id) {
                self.make_effect(backend, draw.id, draw.source)?;
            }
        }

        Ok(())
    }

    /// Makes the pipeline of effect `id` from its WGSL `source`, once: when the effect is added, for a backend that
    /// reports then what does not compile, or else the first time it is drawn
    ///
    /// # Errors
    ///
    /// A name of the engine's declared again, a module or a pipeline the backend does not make
    pub fn make_effect(&mut self, backend: &B, id: u32, source: &str) -> Result<(), String> {
        Shader::Effect(source).check_names()?;

        let pipelines = backend.pipelines();
        let module = pipelines.module(&Shader::Effect(source).source(), &reflected(), &[])?;
        let screen = Vertices {
            buffers: &[],
            topology: Topology::Triangles,
            front: Winding::Counterclockwise,
            cull: false,
        };
        let attachments = Attachments {
            colors: &[ColorFormat::Frame],
            depth: None,
            samples: 1,
        };

        self.effects.push(EffectPipeline {
            id,
            pipeline: pipelines.pipeline(&module, screen, attachments, &STEP)?,
            module,
        });

        Ok(())
    }

    /// Lets go of the pipeline of effect `id`, removed from the page
    pub fn forget_effect(&mut self, id: u32) {
        self.effects.retain(|effect| effect.id != id);
    }

    /// The `effects` in turn: each from the last one's image (the frame's for the first) into the other, the last one
    /// into the frame's output; each pass counted to the effects when the frame's parts are `timed`
    pub(super) fn encode_effects<C: Commands<B::Pipelines>>(
        &self,
        commands: &mut C,
        effects: &[EffectDraw<'_>],
        (view, timed): (&Buffer, bool),
    ) -> Result<(), String> {
        let images = &self.effect_images.1;

        for (k, draw) in effects.iter().enumerate() {
            if timed {
                commands.time_next(TimedPart {
                    kind: timed::EFFECTS,
                    item: None,
                });
            }

            let effect = self
                .effects
                .iter()
                .find(|effect| effect.id == draw.id)
                .ok_or("an effect's pipeline not made")?;
            let input = images[k % 2].object();

            if k + 1 == effects.len() {
                commands.output_pass(|pass| encode_effect(pass, effect, (view, draw), input))?;
            } else {
                let target = [&images[(k + 1) % 2]];

                commands.pass(&pass_into(&target), |pass| {
                    encode_effect(pass, effect, (view, draw), input);
                })?;
            }
        }

        Ok(())
    }
}

/// One effect over the whole pass, reading `input`
fn encode_effect<P: Pipelines>(
    pass: &mut impl RenderPass<P>,
    effect: &EffectPipeline<P>,
    (view, draw): (&Buffer, &EffectDraw<'_>),
    input: Object,
) {
    pass.set_pipeline(&effect.pipeline);
    pass.bind(&effect.module, 0, &Group::new(view, &[]));
    pass.bind(&effect.module, 1, &draw.group(input));
    pass.draw((0, 3), 1);
}

#[cfg(test)]
mod tests {
    use super::*;
    use isard_rhi::memory::Numbers;

    #[test]
    fn the_uniforms_are_as_effects_wgsl_lays_them() {
        // inverse, size, frame, then 12 vec4 of values
        assert_eq!(size_of::<EffectUniforms>(), 4 * (16 + 4 + 4 + VALUES));
    }

    #[test]
    fn those_shown_and_compiled_are_drawn_in_their_order() {
        let gpu = Numbers::default();
        let mut effects = Effects::new(&gpu);
        let last = effects.add(&gpu, "last", (2.0, true, false));
        let first = effects.add(&gpu, "first", (1.0, false, false));
        let hidden = effects.add(&gpu, "hidden", (0.0, false, true));

        assert!(!effects.active());
        for id in [last, first, hidden] {
            effects.set_compiled(id);
        }
        effects.set_enabled(hidden, false);

        let drawn: Vec<u32> = effects.draws((None, None)).iter().map(|e| e.id).collect();

        assert_eq!(drawn, [first, last]);
        assert!(effects.wants_depth() && !effects.wants_ids());
    }
}
