//! What a picking answers on the map, whatever draws it: the layers a picking pass draws and how the last frame
//! numbered their features, the feature the pass's pixels show or, failing that, the one picked on the CPU on the
//! ground. Any backend's engine calls it on its map (wgpu's JavaScript API, the native application on Metal).

use crate::map::Map;
use glam::DVec2;
use isard_graphic_engine::renderer::picking::{Drawn, Hit, Nodes};
use isard_layers::xyz::host::RasterHost;
use isard_map::map::layer::Layer;

impl<L: Layer + ?Sized, H: RasterHost, C: 'static> Map<L, H, C> {
    /// The layers a picking pass draws (those of `only`, if given; with `ids`, those drawing the features' ids the
    /// effects read): their ids and places among the layers, in the frame's order; None without one or past 255 (their
    /// ordinal goes in the alpha channel)
    #[must_use]
    pub fn pick_slots(&self, only: Option<&[u32]>, ids: bool) -> Option<Vec<(u32, usize)>> {
        let slots: Vec<(u32, usize)> = self
            .layers
            .iter()
            .enumerate()
            .filter(|(_, (id, slot))| {
                only.is_none_or(|o| o.contains(id)) && if ids { slot.has_ids() } else { slot.pickable() }
            })
            .map(|(i, (id, _))| (*id, i))
            .collect();

        (!slots.is_empty() && slots.len() <= 255).then_some(slots)
    }

    /// The layers of `slots` (`pick_slots`') with how the last frame numbered their features: what a picking pass
    /// drawn keeps until its answer (`picking::Drawn::layers`)
    #[must_use]
    pub fn pick_numbering(&self, slots: &[(u32, usize)]) -> Vec<(u32, Option<Nodes>)> {
        slots
            .iter()
            .map(|&(id, slot)| {
                let nodes = self.layers.get(slot).and_then(|(_, layer)| layer.pick_nodes());

                (id, nodes)
            })
            .collect()
    }

    /// The feature a picking answers: the one `pixels` (the block of pass `drawn`, read back) show on a layer still
    /// there, else the one picked on the CPU on the ground at `ground` (Mercator: the fills), among `only` if given
    #[must_use]
    pub fn picked(&self, drawn: Option<(&Drawn, &[u8])>, ground: Option<DVec2>, only: Option<&[u32]>) -> Option<Hit> {
        drawn
            .filter(|(_, pixels)| !pixels.is_empty())
            .and_then(|(drawn, pixels)| drawn.hit(pixels))
            .filter(|hit| self.layers.iter().any(|(id, _)| *id == hit.layer))
            .or_else(|| self.picked_on_the_ground(ground?, only))
    }

    /// The feature picked on the CPU at Mercator `m` (the fills), the topmost layer's, among `only` if given
    fn picked_on_the_ground(&self, m: DVec2, only: Option<&[u32]>) -> Option<Hit> {
        let zoom = self.nav.camera.zoom;

        self.layers
            .iter()
            .rev()
            .filter(|(id, _)| only.is_none_or(|o| o.contains(id)))
            .find_map(|(id, layer)| {
                layer.pick_ground(m, zoom).map(|(node, index)| Hit {
                    layer: *id,
                    node,
                    index,
                })
            })
    }
}
