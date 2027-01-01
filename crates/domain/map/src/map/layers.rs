//! The map's layers in their drawing order, the first at the bottom, each under the id the map gave it. From the top
//! down: the application's labels, the layers kept on top (a basemap's labels), then the others. The labels are
//! placed in this order too (the top first wins a collision): a basemap's road shield or street name never takes the
//! place of the application's own label. The layers themselves are the holder's (`T`: a renderer's layer, a native
//! host's, boxed when they are of several types: `Box<dyn Layer>` is a `Layer`); the map keeps their order, their
//! ranks and their ids.
//!
//! A hidden layer is set aside: what reads the layers in their order (a frame, a pick) sees the shown ones only and pays
//! nothing for the others. It keeps its place, its id and what it holds, and is still reached by its id.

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
    /// The layers shown, in their order
    entries: Vec<(u32, T)>,
    /// The layers hidden (`set_visible`, `set_group_visible`), in no order
    hidden: Vec<(u32, T)>,
    /// The ids of the layers hidden by themselves (`set_visible`)
    hidden_alone: Vec<u32>,
    /// The ids of the layers hidden with the group they are made by (`set_group_visible`)
    hidden_with_group: Vec<u32>,
    /// The ids of all of them, shown or hidden, bottom first
    order: Vec<u32>,
    /// The ranks of the layers kept on top and of the labels; every other layer is `Rank::Other`
    ranks: Vec<(u32, Rank)>,
    /// The id the next layer added gets
    next_id: u32,
}

impl<T> Default for Layers<T> {
    fn default() -> Self {
        Self {
            entries: Vec::new(),
            hidden: Vec::new(),
            hidden_alone: Vec::new(),
            hidden_with_group: Vec::new(),
            order: Vec::new(),
            ranks: Vec::new(),
            next_id: 1,
        }
    }
}

/// The layers shown read in their order, bottom first; reordered only through `Layers`' methods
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
        let under = self.first_raised().unwrap_or(self.order.len());

        self.next_id += 1;
        self.order.insert(under, id);
        self.show((id, layer));

        id
    }

    /// The id the next layer added gets
    #[must_use]
    pub fn next_id(&self) -> u32 {
        self.next_id
    }

    /// Shows layer `id`, or hides it: hidden, it is out of the frame (not streamed, not drawn, not picked) and keeps
    /// what it holds; shown again, it is back at its place, unless its group is hidden. Whether what the frame shows
    /// changed
    pub fn set_visible(&mut self, id: u32, visible: bool) -> bool {
        note_hidden(&mut self.hidden_alone, id, visible);

        self.place_by_visibility(id)
    }

    /// Shows or hides layer `id` with the group it is made by (the layers of a style's vector tiles), whatever its own
    /// visibility, which is kept: it is in the frame when both show it. Whether what the frame shows changed
    pub fn set_group_visible(&mut self, id: u32, visible: bool) -> bool {
        note_hidden(&mut self.hidden_with_group, id, visible);

        self.place_by_visibility(id)
    }

    /// Puts layer `id` among those shown or those hidden, as it and its group say; whether it moved
    fn place_by_visibility(&mut self, id: u32) -> bool {
        let visible = !self.hidden_alone.contains(&id) && !self.hidden_with_group.contains(&id);
        let from = if visible { &mut self.hidden } else { &mut self.entries };
        let Some(index) = from.iter().position(|(i, _)| *i == id) else {
            return false;
        };
        let layer = from.remove(index);

        if visible {
            self.show(layer);
        } else {
            self.hidden.push(layer);
        }

        true
    }

    /// Puts a layer among those shown, at the place its id has in the order
    fn show(&mut self, layer: (u32, T)) {
        let mut place = 0;

        for id in self.order.iter().take_while(|id| **id != layer.0) {
            if self.entries.get(place).is_some_and(|(shown, _)| shown == id) {
                place += 1;
            }
        }
        self.entries.insert(place, layer);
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
        if !self.contains(id) {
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

                let label = self.order.iter().position(|i| self.rank(*i) == Rank::Labels);

                if let (Some(label), Some(place)) = (label, self.place_of(id))
                    && label < place
                {
                    self.move_layer(id, Some(self.order[label]));
                }
            }
        }
    }

    /// Moves layer `id` under layer `before`, or on top of all (over the labels too) without it or when `before` is
    /// not on the map; its rank stays
    pub fn move_layer(&mut self, id: u32, before: Option<u32>) {
        let Some(from) = self.place_of(id) else {
            return;
        };

        self.order.remove(from);

        let to = before.and_then(|b| self.place_of(b)).unwrap_or(self.order.len());

        self.order.insert(to, id);
        if let Some(index) = self.index_of(id) {
            let layer = self.entries.remove(index);

            self.show(layer);
        }
    }

    /// Moves layer `id` under all the others (a basemap, a hillshade)
    pub fn move_to_bottom(&mut self, id: u32) {
        let bottom = self.order.first().copied();

        if bottom != Some(id) {
            self.move_layer(id, bottom);
        }
    }

    /// Puts the layers in the order of `ids` (bottom first), the order a holder that is replaced keeps (the page's,
    /// its engine made again after a GPU loss); the layers not in `ids` go on top, in their order
    pub fn reorder(&mut self, ids: &[u32]) {
        // Most often already in this order (the page gives it after each change): nothing to sort
        if self.order.starts_with(ids) {
            return;
        }

        // Each id's first place in `ids`, found by a binary search instead of a walk through `ids` for each layer
        let mut places: Vec<(u32, usize)> = ids.iter().enumerate().map(|(place, &id)| (id, place)).collect();

        places.sort_unstable();

        let place_of = |id: u32| {
            let first = places.partition_point(|&(i, _)| i < id);

            places
                .get(first)
                .filter(|&&(i, _)| i == id)
                .map_or(usize::MAX, |&(_, place)| place)
        };

        // Both sorts keep the layers not in `ids` in their order: the shown ones stay in the order of all
        self.order.sort_by_cached_key(|&id| place_of(id));
        self.entries.sort_by_cached_key(|&(id, _)| place_of(id));
    }

    /// Whether layer `id` is on the map, shown or hidden
    #[must_use]
    pub fn contains(&self, id: u32) -> bool {
        self.order.contains(&id)
    }

    /// The place of layer `id` among all, hidden ones too
    fn place_of(&self, id: u32) -> Option<usize> {
        self.order.iter().position(|&i| i == id)
    }

    /// The index of layer `id` among those shown, in the drawing order; none for a hidden one
    #[must_use]
    pub fn index_of(&self, id: u32) -> Option<usize> {
        self.entries.iter().position(|(i, _)| *i == id)
    }

    /// The ids of all the layers, the hidden ones too, in drawing order, bottom first
    pub fn ids(&self) -> impl Iterator<Item = u32> + '_ {
        self.order.iter().copied()
    }

    /// All the layers, the shown ones first in their order, then the hidden ones: for what concerns a layer drawn or
    /// not (its memory, the map's time)
    pub fn all(&self) -> impl Iterator<Item = (u32, &T)> + '_ {
        self.entries.iter().chain(&self.hidden).map(|(id, layer)| (*id, layer))
    }

    /// All the layers to change, in the order of `all`
    pub fn all_mut(&mut self) -> impl Iterator<Item = (u32, &mut T)> + '_ {
        self.entries
            .iter_mut()
            .chain(&mut self.hidden)
            .map(|(id, layer)| (*id, layer))
    }

    /// Layer `id` to change, shown or hidden
    pub fn by_id_mut(&mut self, id: u32) -> Option<&mut T> {
        self.all_mut().find(|(i, _)| *i == id).map(|(_, layer)| layer)
    }

    /// The layers shown to change, each with its id, in drawing order; their ids stay the map's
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

    /// The place of the lowest layer kept on top or label, hidden or not: where a new layer goes
    fn first_raised(&self) -> Option<usize> {
        self.order.iter().position(|id| self.ranks.iter().any(|(i, _)| i == id))
    }
}

/// Notes in `hidden` whether layer `id` is hidden
fn note_hidden(hidden: &mut Vec<u32>, id: u32, visible: bool) {
    hidden.retain(|i| *i != id);
    if !visible {
        hidden.push(id);
    }
}

impl<T: Layer> Layers<T> {
    /// The layers shown, as those of `isard-layers` they are or wrap (`Layer::as_any_mut`) with their ids, in their
    /// drawing order, to change
    pub fn layers_as_any_mut(&mut self) -> impl DoubleEndedIterator<Item = (u32, &mut dyn std::any::Any)> {
        self.iter_mut()
            .filter_map(|(id, layer)| Some((id, layer.as_any_mut()?)))
    }

    /// Removes layer `id`; the others let go of what they held of it (`Layer::forget`)
    pub fn remove(&mut self, id: u32) {
        self.entries.retain(|(i, _)| *i != id);
        self.hidden.retain(|(i, _)| *i != id);
        self.hidden_alone.retain(|i| *i != id);
        self.hidden_with_group.retain(|i| *i != id);
        self.order.retain(|i| *i != id);
        self.ranks.retain(|(i, _)| *i != id);
        for (_, layer) in self.all_mut() {
            layer.forget(id);
        }
    }

    /// The layer of this id, shown or hidden, if what it holds is a `S` (`Layer::as_any`: the layer itself, or what a
    /// renderer's layer wraps)
    #[must_use]
    pub fn layer_of<S: 'static>(&self, id: u32) -> Option<&S> {
        let (_, layer) = self.all().find(|(i, _)| *i == id)?;

        layer.as_any()?.downcast_ref()
    }

    /// The layer of this id if what it holds is a `S`, to change
    pub fn layer_of_mut<S: 'static>(&mut self, id: u32) -> Option<&mut S> {
        self.by_id_mut(id)?.as_any_mut()?.downcast_mut()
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

    /// The ids of the layers a frame sees
    fn shown(layers: &Layers<Linked>) -> Vec<u32> {
        layers.iter().map(|(id, _)| *id).collect()
    }

    #[test]
    fn a_hidden_layer_is_out_of_the_frame_and_comes_back_at_its_place() {
        let mut layers = Layers::default();
        let [bottom, middle, top] = [(); 3].map(|()| layers.add(Linked::default()));

        assert!(layers.set_visible(middle, false));
        assert!(!layers.set_visible(middle, false), "already hidden");
        assert_eq!(shown(&layers), vec![bottom, top]);
        assert_eq!(layers.index_of(middle), None);
        assert_eq!(layers.ids().collect::<Vec<_>>(), vec![bottom, middle, top]);
        assert!(layers.by_id_mut(middle).is_some(), "still reached by its id");

        layers.set_visible(middle, true);
        assert_eq!(shown(&layers), vec![bottom, middle, top]);
    }

    #[test]
    fn a_layer_is_in_the_frame_when_it_and_its_group_are_shown() {
        let mut layers = Layers::default();
        let [alone, grouped] = [(); 2].map(|()| layers.add(Linked::default()));

        layers.set_visible(grouped, false);
        assert!(!layers.set_group_visible(grouped, false), "hidden already");
        assert!(!layers.set_visible(grouped, true), "its group is hidden still");
        assert_eq!(shown(&layers), vec![alone]);

        layers.set_visible(grouped, false);
        assert!(!layers.set_group_visible(grouped, true), "hidden by itself still");
        layers.set_visible(grouped, true);
        assert_eq!(shown(&layers), vec![alone, grouped]);
    }

    #[test]
    fn layers_moved_around_a_hidden_one_keep_its_place() {
        let mut layers = Layers::default();
        let [a, b, c] = [(); 3].map(|()| layers.add(Linked::default()));

        layers.set_visible(b, false);
        layers.move_layer(c, Some(b));
        layers.set_visible(b, true);
        assert_eq!(shown(&layers), vec![a, c, b]);

        layers.set_visible(b, false);
        layers.reorder(&[b, c, a]);
        assert_eq!(shown(&layers), vec![c, a]);
        layers.set_visible(b, true);
        assert_eq!(shown(&layers), vec![b, c, a]);
    }

    #[test]
    fn a_hidden_layer_forgets_a_layer_removed_and_may_be_removed_itself() {
        let mut layers = Layers::default();
        let [hidden, gone] = [(); 2].map(|()| layers.add(Linked::default()));

        layers.set_visible(hidden, false);
        layers.remove(gone);
        assert_eq!(
            layers.by_id_mut(hidden).map(|layer| layer.forgotten.clone()),
            Some(vec![gone])
        );

        layers.remove(hidden);
        assert!(!layers.contains(hidden));
        assert!(!layers.set_visible(hidden, true));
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
