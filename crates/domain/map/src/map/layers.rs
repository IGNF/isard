//! The map's layers in their drawing order, the first at the bottom, each under the id the map gave it. From the top
//! down: the application's labels, the layers kept on top (a basemap's labels), then the others. The labels are
//! placed in this order too (the top first wins a collision): a basemap's road shield or street name never takes the
//! place of the application's own label. The layers themselves are the holder's (`T`: a renderer's layer, a native
//! host's, boxed when they are of several types: `Box<dyn Layer>` is a `Layer`); the map keeps their order, their
//! ranks and their ids.

use super::layer::Layer;

/// Where a layer stays when others are added after it
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Rank {
    /// Under the layers kept on top: a layer added later goes over it
    #[default]
    Other,
    /// Over the layers added after it, under the application's labels (a basemap's labels)
    KeptOnTop,
    /// The application's labels, over all the others
    Labels,
}

/// The map's layers in their drawing order (the first at the bottom), each with its id, and their ranks
pub struct Layers<T> {
    entries: Vec<(u32, T)>,
    /// The ranks of the layers kept on top and of the labels; every other layer is `Rank::Other`
    ranks: Vec<(u32, Rank)>,
    /// The id the next layer added gets
    next_id: u32,
}

impl<T> Default for Layers<T> {
    fn default() -> Self {
        Self {
            entries: Vec::new(),
            ranks: Vec::new(),
            next_id: 1,
        }
    }
}

/// The layers read in their order, bottom first; reordered only through `Layers`' methods
impl<T> std::ops::Deref for Layers<T> {
    type Target = [(u32, T)];

    fn deref(&self) -> &Self::Target {
        &self.entries
    }
}

impl<'a, T> IntoIterator for &'a Layers<T> {
    type Item = &'a (u32, T);
    type IntoIter = std::slice::Iter<'a, (u32, T)>;

    fn into_iter(self) -> Self::IntoIter {
        self.entries.iter()
    }
}

impl<T> Layers<T> {
    /// Adds a layer under the layers kept on top and the labels (on top when there are none); its new id
    pub fn add(&mut self, layer: T) -> u32 {
        let id = self.next_id;
        let under = self.first_raised().unwrap_or(self.entries.len());

        self.next_id += 1;
        self.entries.insert(under, (id, layer));

        id
    }

    /// The rank of layer `id` (`Rank::Other` for an id not on the map)
    #[must_use]
    pub fn rank(&self, id: u32) -> Rank {
        self.ranks
            .iter()
            .find(|(i, _)| *i == id)
            .map(|(_, rank)| *rank)
            .unwrap_or_default()
    }

    /// Sets the rank of layer `id`: one of the application's labels goes on top of all; one kept on top goes under the
    /// first of the application's labels if it was over it; back to the others, it stays where it is
    pub fn set_rank(&mut self, id: u32, rank: Rank) {
        if self.index_of(id).is_none() {
            return;
        }
        self.ranks.retain(|(i, _)| *i != id);
        match rank {
            Rank::Other => {}
            Rank::Labels => {
                self.ranks.push((id, rank));
                self.move_layer(id, None);
            }
            Rank::KeptOnTop => {
                self.ranks.push((id, rank));

                let label = self.entries.iter().position(|(i, _)| self.rank(*i) == Rank::Labels);

                if let (Some(label), Some(index)) = (label, self.index_of(id))
                    && label < index
                {
                    let before = self.entries[label].0;

                    self.move_layer(id, Some(before));
                }
            }
        }
    }

    /// Moves layer `id` under layer `before`, or on top of all (over the labels too) without it or when `before` is
    /// not on the map; its rank stays
    pub fn move_layer(&mut self, id: u32, before: Option<u32>) {
        let Some(from) = self.index_of(id) else {
            return;
        };
        let layer = self.entries.remove(from);
        let to = before.and_then(|b| self.index_of(b)).unwrap_or(self.entries.len());

        self.entries.insert(to, layer);
    }

    /// Moves layer `id` under all the others (a basemap, a hillshade)
    pub fn move_to_bottom(&mut self, id: u32) {
        let bottom = self.entries.first().map(|(first, _)| *first);

        if bottom != Some(id) {
            self.move_layer(id, bottom);
        }
    }

    /// Puts the layers in the order of `ids` (bottom first), the order a holder that is replaced keeps (the page's,
    /// its engine made again after a GPU loss); the layers not in `ids` go on top, in their order
    pub fn reorder(&mut self, ids: &[u32]) {
        // Most often already in this order (the page gives it after each change): nothing to sort
        if self.entries.len() >= ids.len() && self.entries.iter().zip(ids).all(|((id, _), i)| id == i) {
            return;
        }

        // Each id's first place in `ids`, found by a binary search instead of a walk through `ids` for each layer
        let mut places: Vec<(u32, usize)> = ids.iter().enumerate().map(|(place, &id)| (id, place)).collect();

        places.sort_unstable();
        self.entries.sort_by_cached_key(|(id, _)| {
            let first = places.partition_point(|(i, _)| i < id);

            places
                .get(first)
                .filter(|(i, _)| i == id)
                .map_or(usize::MAX, |(_, place)| *place)
        });
    }

    /// The index of layer `id` in the drawing order
    #[must_use]
    pub fn index_of(&self, id: u32) -> Option<usize> {
        self.entries.iter().position(|(i, _)| *i == id)
    }

    /// The ids in drawing order, bottom first
    pub fn ids(&self) -> impl Iterator<Item = u32> + '_ {
        self.entries.iter().map(|(id, _)| *id)
    }

    /// The layers to change, each with its id, in drawing order; their ids stay the map's
    pub fn iter_mut(&mut self) -> impl DoubleEndedIterator<Item = (u32, &mut T)> + ExactSizeIterator + '_ {
        self.entries.iter_mut().map(|(id, layer)| (*id, layer))
    }

    /// The layer at `index` in the drawing order, to change
    pub fn get_mut(&mut self, index: usize) -> Option<&mut T> {
        self.entries.get_mut(index).map(|(_, layer)| layer)
    }

    /// The layer at `index` to change, and the others to read meanwhile, each with its id (a layer reading another:
    /// the raster draped on it)
    pub fn split_mut(&mut self, index: usize) -> Option<(&mut T, impl Iterator<Item = (u32, &T)> + '_)> {
        let (before, rest) = self.entries.split_at_mut(index);
        let ((_, layer), after) = rest.split_first_mut()?;
        let others = before.iter().chain(after.iter()).map(|(id, other)| (*id, other));

        Some((layer, others))
    }

    /// The index of the lowest layer kept on top or label: where a new layer goes
    fn first_raised(&self) -> Option<usize> {
        self.entries
            .iter()
            .position(|(id, _)| self.ranks.iter().any(|(i, _)| i == id))
    }
}

impl<T: Layer> Layers<T> {
    /// The layers of `isard-layers` these are or wrap (`Layer::as_any_mut`) with their ids, in their drawing order, to
    /// change
    pub fn layers_as_any_mut(&mut self) -> impl DoubleEndedIterator<Item = (u32, &mut dyn std::any::Any)> {
        self.iter_mut()
            .filter_map(|(id, layer)| Some((id, layer.as_any_mut()?)))
    }

    /// Removes layer `id`; the others let go of what they held of it (`Layer::forget`)
    pub fn remove(&mut self, id: u32) {
        self.entries.retain(|(i, _)| *i != id);
        self.ranks.retain(|(i, _)| *i != id);
        for (_, layer) in &mut self.entries {
            layer.forget(id);
        }
    }

    /// The layer of this id if what it holds is a `S` (`Layer::as_any`: the layer itself, or what a renderer's layer
    /// wraps)
    #[must_use]
    pub fn layer_of<S: 'static>(&self, id: u32) -> Option<&S> {
        let (_, layer) = self.entries.iter().find(|(i, _)| *i == id)?;

        layer.as_any()?.downcast_ref()
    }

    /// The layer of this id if what it holds is a `S`, to change
    pub fn layer_of_mut<S: 'static>(&mut self, id: u32) -> Option<&mut S> {
        let (_, layer) = self.entries.iter_mut().find(|(i, _)| *i == id)?;

        layer.as_any_mut()?.downcast_mut()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::camera::View;
    use crate::ground::kept::KeptAltitudes;
    use crate::map::layer::FrameScene;
    use crate::map::update::FrameLoading;
    use isard_graphic_engine::renderer::frame::LayerFrame;
    use isard_graphic_engine::renderer::graph::Layering;

    /// A layer recording the ids it was asked to forget
    #[derive(Default)]
    struct Linked {
        forgotten: Vec<u32>,
    }

    impl Layer for Linked {
        fn update(&mut self, _frame: &LayerFrame<'_, View, KeptAltitudes>, _loading: &FrameLoading<'_>) -> bool {
            false
        }

        fn lists<'a>(&'a self, _scene: &mut FrameScene<'a>, _layering: Layering) {}

        fn forget(&mut self, id: u32) {
            self.forgotten.push(id);
        }
    }

    #[test]
    fn a_layer_removed_is_forgotten_by_the_others() {
        let mut layers = Layers::default();
        let kept = layers.add(Linked::default());
        let gone = layers.add(Linked::default());

        layers.remove(gone);

        assert_eq!(layers.ids().collect::<Vec<_>>(), vec![kept]);
        assert_eq!(layers[0].1.forgotten, vec![gone]);
    }

    #[test]
    fn reordered_as_the_holder_keeps_them_the_others_on_top() {
        let mut layers = Layers::default();
        let ids: Vec<u32> = (0..4).map(|_| layers.add(Linked::default())).collect();

        layers.reorder(&[ids[2], ids[0]]);

        assert_eq!(layers.ids().collect::<Vec<_>>(), vec![ids[2], ids[0], ids[1], ids[3]]);
    }

    #[test]
    fn reordered_each_at_its_first_place_ids_not_on_the_map_left_out() {
        let mut layers = Layers::default();
        let ids: Vec<u32> = (0..3).map(|_| layers.add(Linked::default())).collect();

        layers.reorder(&[ids[2], 99, ids[1], ids[2], ids[0]]);
        assert_eq!(layers.ids().collect::<Vec<_>>(), vec![ids[2], ids[1], ids[0]]);
        // Already in this order: kept as it is
        layers.reorder(&[ids[2], ids[1]]);
        assert_eq!(layers.ids().collect::<Vec<_>>(), vec![ids[2], ids[1], ids[0]]);
    }
}
