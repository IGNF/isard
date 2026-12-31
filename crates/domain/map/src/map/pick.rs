//! Picking, on the map's side: the layers a picking pass draws, how each numbered its features, and the feature its
//! answer names. The pass itself and its read back are the renderer's (`isard_graphic_engine::renderer::picking`).

use super::Map;
use super::layer::Layer;
use glam::DVec2;
use isard_graphic_engine::renderer::picking::{Drawn, Hit, LAYERS_PICKED, Nodes};

impl<L: Layer + ?Sized, R> Map<L, R> {
    /// The layers a picking pass draws (those of `only`, if given): their ids and places among the layers, in the
    /// frame's order; None without one or past those the pass tells apart (`LAYERS_PICKED`)
    #[must_use]
    pub fn pick_layers(&self, only: Option<&[u32]>) -> Option<Vec<(u32, usize)>> {
        let picked: Vec<(u32, usize)> = self
            .layers
            .iter()
            .enumerate()
            .filter(|(_, (id, layer))| only.is_none_or(|o| o.contains(id)) && layer.pickable())
            .map(|(i, (id, _))| (*id, i))
            .collect();

        (!picked.is_empty() && picked.len() <= LAYERS_PICKED).then_some(picked)
    }

    /// The layers of `picked` (`pick_layers`') with how the last frame numbered their features: what a picking pass
    /// drawn keeps until its answer (`picking::Drawn::layers`)
    #[must_use]
    pub fn pick_numbering(&self, picked: &[(u32, usize)]) -> Vec<(u32, Option<Nodes>)> {
        picked
            .iter()
            .map(|&(id, place)| {
                let nodes = self.layers.get(place).and_then(|(_, layer)| layer.pick_nodes());

                (id, nodes)
            })
            .collect()
    }

    /// The feature a picking answers: the one `pixels` (the block of pass `drawn`, read back) show, else the one picked
    /// on the CPU on the ground at `ground` (Mercator: the fills), among `only` if given. Its layer is the one drawn, which
    /// may be removed since, or made again under another id: who asked knows the layers by the ids they had then
    #[must_use]
    pub fn picked(&self, drawn: Option<(&Drawn, &[u8])>, ground: Option<DVec2>, only: Option<&[u32]>) -> Option<Hit> {
        drawn
            .filter(|(_, pixels)| !pixels.is_empty())
            .and_then(|(drawn, pixels)| drawn.hit(pixels))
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
