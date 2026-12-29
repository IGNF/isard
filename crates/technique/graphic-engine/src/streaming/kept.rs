//! Technique · streaming: the nodes kept besides the view's, such as a flight's destination loaded ahead. It does not
//! know where the camera goes.

use super::Streaming;
use super::source::Source;
use super::view::View;

impl<C> Streaming<C> {
    /// Keeps the `count` nodes that `view` wants most, besides the view's own. They are asked for after them, held,
    /// and never drawn. They are the destination of a flight, loaded ahead, or the relief round the observers of a
    /// viewshed. Without a view, or without `Policy::keep`, none is kept. It is called when they change, not at every
    /// frame
    pub fn keep<S: Source, V: View>(&mut self, source: &S, view: Option<&V>, count: usize) {
        for &node in &self.kept {
            let state = &mut self.nodes[node as usize];

            state.kept = false;
            if !state.wanted_by(self.traversals) {
                state.wanted_since = None;
            }
        }
        self.kept.clear();

        let Some(view) = view.filter(|_| self.policy.keep) else {
            return;
        };

        self.plant(source);

        let found = self.traverse(source, view, false);
        let mut selected = found.selected;

        // The most wanted first, as for the view's own (`select`), those refined on the way among them
        selected.extend(found.refined);
        selected.sort_by(|a, b| a.1.total_cmp(&b.1));
        selected.truncate(count);
        for (node, _) in selected {
            let state = &mut self.nodes[node as usize];

            state.kept = true;
            state.wanted_since.get_or_insert(f64::NEG_INFINITY);
            self.kept.push(node);
        }
    }

    /// Sets whether the view flies to the nodes kept, a camera flight going to its destination. With
    /// `Policy::skip_flown_levels`, the levels it flies through are not asked for
    pub fn fly(&mut self, flying: bool) {
        self.flying = flying;
    }

    /// The nodes kept besides the view's (`keep`)
    #[must_use]
    pub fn kept(&self) -> &[u32] {
        &self.kept
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::streaming::Motion;
    use crate::streaming::fixtures::{Quadtree, Wants, node_of, streaming, tile, tiles};
    use glam::DVec3;

    #[test]
    fn nodes_kept_besides_the_view_are_asked_after_it_held_and_never_drawn() {
        let mut s = Streaming::<()>::new(DVec3::ZERO, 1.0, 0);
        let source = Quadtree { deepest: 4 };
        let view = Wants(vec![(3, 0, 0)]);

        s.policy.keep = true;
        s.keep(&source, Some(&Wants(vec![(3, 7, 7)])), 48);
        s.update(&source, &view, Motion::ARRIVED, 0.0);
        assert_eq!(
            s.take_work()
                .load
                .iter()
                .map(|l| (tile(l.key), l.urgent))
                .collect::<Vec<_>>(),
            [((3, 0, 0), true), ((3, 7, 7), false)]
        );
        for &node in &[node_of(&s, (3, 0, 0)), node_of(&s, (3, 7, 7))] {
            assert!(s.loaded(node, (), 1).is_ok());
        }
        // Nothing kept off the view by the budget, but the kept node stays
        s.update(&source, &view, Motion::ARRIVED, 1.0);
        assert_eq!(tiles(&s, s.drawn()), [(3, 0, 0)]);
        assert!(s.holds(node_of(&s, (3, 7, 7))));
    }

    #[test]
    fn the_nodes_kept_are_the_most_wanted_of_their_view() {
        let mut s = streaming();
        let source = Quadtree { deepest: 4 };

        s.policy.keep = true;
        s.keep(&source, Some(&Wants(vec![(3, 0, 0), (3, 7, 7)])), 1);
        assert_eq!(tiles(&s, s.kept()), [(3, 0, 0)]);
        s.keep(&source, Some(&Wants(vec![(3, 7, 7), (3, 0, 0)])), 1);
        assert_eq!(tiles(&s, s.kept()), [(3, 7, 7)]);
    }
}
