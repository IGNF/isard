//! The page's effects over the frame (`GeoMap.addEffect`), without a GPU: each the page's WGSL (its `effect` function),
//! at its order among the others (the lower first; the same, in the order added), reading the scene's depth and the
//! features' ids if it asks, its numbers (`fx.values`), shown or hidden; its uniforms in the GPU's memory written each
//! frame (`prepare`), as a backend draws it (`isard_core::draw::effect`). One is drawn once its backend compiled its
//! module (`set_compiled`): one that does not is reported and left out.

use isard_core::draw::{effect::EffectDraw, effect::EffectUniforms, effect::LAYERS, effect::VALUES};
use isard_core::view::camera::View;
use isard_rhi::memory::{Buffer, Gpu, Object};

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

    /// Writes the uniforms of those drawn this frame: from `view` over a canvas of `size` (device pixels), at `time`
    /// (s) and `pixel_ratio`, the scene's depth in a color and the features' ids they may read (`read`)
    pub fn prepare(
        &self,
        gpu: &dyn Gpu,
        view: &View,
        frame: ((u32, u32), f64, f64),
        read: (Option<Object>, Option<Object>),
    ) {
        for effect in self.drawn() {
            let reads = (effect.reads.0 && read.0.is_some(), effect.reads.1 && read.1.is_some());

            gpu.write(
                &effect.uniforms,
                0,
                bytemuck::bytes_of(&EffectUniforms::new(view, frame, reads, effect.values)),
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
