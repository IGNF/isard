//! The effects a host draws over a map's frame (`isard_graphic_engine::renderer::effects`): their uniforms written for
//! the frame's view and, for those reading the features' ids, the layers numbered as the picking pass numbers them

use super::view::MapView;
use super::view_host::FrameNodes;
use crate::xyz::host::RasterHost;
use isard_graphic_engine::renderer::effects::{EffectDraw, EffectFrame, Effects};
use isard_graphic_engine::renderer::frame::numbered_in_ids;
use isard_graphic_engine::renderer::graph::Counted;
use isard_graphic_engine::renderer::picking::LAYERS_PICKED;
use isard_rhi::encode::Backend;
use std::cell::Cell;

impl<B: Backend, H: RasterHost> MapView<B, H> {
    /// The `effects` drawn over `frame`. Past the ordinals the ids have, the frame has no ids and the effects are drawn
    /// without them, which is told once (`told`)
    pub fn effect_draws<'e>(
        &self,
        effects: &'e Effects,
        backend: &B,
        frame: &FrameNodes<'_, '_>,
        told: &Cell<bool>,
    ) -> Vec<EffectDraw<'e>> {
        let memory = backend.memory();
        let numbered = effects.wants_ids().then(|| numbered_in_ids(frame.layers)).flatten();

        if effects.wants_ids() && numbered.is_none() && !told.replace(true) {
            isard_system::platform::warn(&format!(
                "isard: more than {LAYERS_PICKED} layers have features' ids: the effects are drawn without them"
            ));
        }
        if let Some(numbered) = &numbered {
            let ids: Vec<u32> = numbered
                .iter()
                // A layer's list and the placeholder of one its host draws itself are counted to their layer
                .filter_map(|listed| match listed.layering.counted {
                    Counted::Layer(id) => Some(id),
                    Counted::Backdrop | Counted::Ground => None,
                })
                .collect();

            effects.set_layers(memory, &ids);
        }

        let read = (
            self.targets.camera_depth(),
            self.targets.ids().filter(|_| numbered.is_some()),
        );

        effects.prepare(
            memory,
            &EffectFrame {
                inverse: &frame.view.inverse,
                vertical: frame.view.vertical,
                size: backend.size(),
                time: frame.now / 1000.0,
                pixel_ratio: self.pixel_ratio,
            },
            read,
        );

        effects.draws(read)
    }
}
