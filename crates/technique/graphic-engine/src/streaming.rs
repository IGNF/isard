//! Technique · streaming: which nodes of a `SpatialTree` a view wants, which are drawn while the others load, and
//! which contents are asked for, cancelled, kept and let go. It does not know what a tile, a level or a style is. The
//! adapter of each source does (`vector_tiles::source`, `isard_map::ground::pyramid`), and tells of a node only its
//! key, its children and its error on screen.
//!
//! One traversal serves every hierarchical source. It is generic over the source and the view, without a dynamic call
//! per node, and is modelled on cesium-native's `Tileset::updateView` and on 3DTilesRendererJS.
//!
//! The engine calls `Streaming::update` at each frame, with the frame's view. An update does this:
//!
//! 1. It selects the nodes the view wants (`selection`), then those drawn (`stand_ins`), if the view or the tree
//!    changed.
//! 2. It lets go of the contents past the budget (`letting_go`), after a traversal only.
//! 3. It cancels the requests no longer wanted (`requests`).
//! 4. It asks for the missing contents, the most wanted first (`requests`, `covers`). This is done at every update,
//!    since a request waiting for its turn may become due at a still view.
//!
//! The engine then takes what it has to do (`Streaming::take_work`, `work`), and tells back what happened
//! (`answers`). A content that was let go comes back in the work, for the engine to free once the frame no longer
//! draws it.
//!
//! What a source may ask besides the defaults is its `Policy`. What a change of source or of mask makes streaming
//! forget is in `letting_go` (`Streaming::invalidate`, `Streaming::release_all`).
//!
//! A node's children may come with its content rather than from its source (`spatial::CHILDREN_IN_CONTENT`), as for
//! the external tileset of a 3D Tiles tileset or a subtree of implicit tiling. The node is asked for as any other,
//! and its load gives its children (`Streaming::children_loaded`). It is then gone through whenever it is reached, as
//! cesium-native loads an external tileset as the content of its tile. Those children would have to be downloaded
//! again, so they stay until the source holds many nodes (`KEPT_READ_NODES`). The ones unseen for longest are then
//! let go.

mod answers;
pub mod budgets;
mod covers;
mod frustum;
mod kept;
mod keyed_slots;
mod letting_go;
mod next_update;
mod node_state;
mod pace;
mod policy;
pub mod quality;
mod region;
mod requests;
mod selection;
mod source;
mod stand_ins;
mod view;
mod work;

pub use frustum::{ALL_PLANES, Frustum, NO_FAR_PLANE};
pub use keyed_slots::KeyedSlots;
pub use next_update::NextUpdate;
pub use pace::{RETRY_FIRST_MS, THROTTLE_PAUSE_MS, retry_pause};
pub use policy::{COVER_LEVELS, Policy, REPLACING_LEVELS, SIBLINGS};
pub use source::Source;
pub use view::{Measure, Motion, View};
pub use work::{Load, Work};

use crate::spatial::{Node, SpatialTree};
use glam::DVec3;
use letting_go::{KEPT_READ_NODES, PRUNE_EVERY};
use node_state::NodeState;
use pace::{Throttle, TokenBucket};
use requests::{MAX_REQUESTS, earliest};
use selection::HYSTERESIS;

/// The tree of a layer's source, with the contents of its nodes (`C`) and what streaming remembers of them
#[derive(Clone, Debug)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "independent flags of the frame (view changed, flying, room for siblings)"
)]
pub struct Streaming<C> {
    tree: SpatialTree<C>,
    /// One per slot of the tree
    nodes: Vec<NodeState>,
    /// Geometric error on screen past which a node is refined (CSS pixels)
    pub max_error: f64,
    /// Bytes of the contents held but not drawn that are kept, so that a view coming back finds them. Past it, the least
    /// recently drawn are let go
    pub kept_bytes: usize,
    /// Nodes read from contents that the source may hold (`Source::read_nodes`) before those long out of view are let
    /// go (`KEPT_READ_NODES` by default)
    pub kept_read_nodes: usize,
    /// Requests in flight at most (`MAX_REQUESTS` by default)
    pub max_requests: usize,
    /// How much under `max_error` a node split by the last traversal must measure before it is whole again. It is
    /// `HYSTERESIS` by default, for the tiles. 1 is none, as Cesium and 3DTilesRendererJS refine 3D Tiles
    pub hysteresis: f64,
    /// The engine's memory has room for contents never drawn, so the siblings out of view may be asked for
    /// (`Policy::siblings`)
    pub siblings_room: bool,
    /// What the source asks besides the defaults
    pub policy: Policy,
    /// Contents held
    contents: usize,
    /// The bytes of the contents held
    bytes: usize,
    /// The nodes kept besides the view's (`keep`), wanted while they are
    kept: Vec<u32>,
    /// The coarse nodes asked for to stand in for others (`plan_covers`), wanted while they are
    covers: Vec<u32>,
    /// The nodes whose children `explore` reads, wanted while they are
    explored: Vec<u32>,
    /// The nodes whose children were read from their content, which may be let go (`forget_read`)
    read_from_content: Vec<u32>,
    /// The view flies to the nodes kept (`fly`)
    flying: bool,
    /// Some node was found missing since the last `invalidate`, so the covers are searched for it
    some_absent: bool,
    /// The requests in flight the server takes, halved at each `throttled` and one more at each content loaded, and until
    /// when it takes none
    throttle: Throttle,
    /// The requests the rate allows now (`Policy::requests_per_second`)
    tokens: TokenBucket,
    /// The nodes the last traversal selected, the most wanted first
    wanted: Vec<u32>,
    /// The nodes it refined whose content is asked for (`Policy::ask_refined`), the most wanted first
    refined: Vec<u32>,
    /// The nodes of `wanted` and `refined` merged by priority, the order they are asked for in. Empty when nothing was
    /// refined, the order then being that of `wanted`
    asks: Vec<u32>,
    /// The siblings out of view of the nodes it refined (`Policy::siblings`)
    siblings: Vec<u32>,
    /// The nodes drawn by the last update, namely the wanted ones loaded, and while some load, what stands in for them
    drawn: Vec<u32>,
    /// The nodes drawn inside a wanted node still loading, in its place, each after that node (`tiling`)
    inside: Vec<(u32, u32)>,
    /// The nodes the last traversal split
    split: Vec<u32>,
    /// Requests in flight
    in_flight: usize,
    /// The nodes asked for. Some requests may have been cancelled or answered since, which is checked when read
    asked: Vec<u32>,
    /// The tree or a content changed since the last traversal
    changed: bool,
    /// The last update stopped asking at the most requests in flight
    capped: bool,
    /// A node failed or has nothing there since the last update. The next one gives the time of its retry, or asks for its
    /// ancestor
    unanswered: bool,
    /// Traversals done
    traversals: u64,
    /// Times the nodes drawn were chosen
    updates: u64,
    /// What the engine is asked to do since the last `take_work`
    work: Work<C>,
}

impl<C> Streaming<C> {
    /// An empty tree anchored at `origin`, refined past `max_error`, keeping `kept_bytes` of contents not drawn
    #[must_use]
    pub fn new(origin: DVec3, max_error: f64, kept_bytes: usize) -> Self {
        Self {
            tree: SpatialTree::new(origin),
            nodes: Vec::new(),
            max_error,
            kept_bytes,
            kept_read_nodes: KEPT_READ_NODES,
            max_requests: MAX_REQUESTS,
            hysteresis: HYSTERESIS,
            siblings_room: true,
            policy: Policy::default(),
            contents: 0,
            bytes: 0,
            kept: Vec::new(),
            covers: Vec::new(),
            explored: Vec::new(),
            read_from_content: Vec::new(),
            flying: false,
            some_absent: false,
            throttle: Throttle {
                limit: usize::MAX,
                paused_until: f64::NEG_INFINITY,
            },
            tokens: TokenBucket {
                held: f64::INFINITY,
                at: f64::NEG_INFINITY,
            },
            wanted: Vec::new(),
            refined: Vec::new(),
            asks: Vec::new(),
            siblings: Vec::new(),
            drawn: Vec::new(),
            inside: Vec::new(),
            split: Vec::new(),
            in_flight: 0,
            asked: Vec::new(),
            changed: true,
            capped: false,
            unanswered: false,
            traversals: 0,
            updates: 0,
            work: Work::default(),
        }
    }

    /// The tree
    #[must_use]
    pub fn tree(&self) -> &SpatialTree<C> {
        &self.tree
    }

    /// The content held for `node`, None while none is loaded
    #[must_use]
    pub fn content(&self, node: u32) -> Option<&C> {
        self.tree.content(node)
    }

    /// The content held for `node`, to change
    pub fn content_mut(&mut self, node: u32) -> Option<&mut C> {
        self.tree.content_mut(node)
    }

    /// The nodes the last traversal selected, the most wanted first
    #[must_use]
    pub fn wanted(&self) -> &[u32] {
        &self.wanted
    }

    /// Whether the last traversal selected `node` (it is among `wanted`)
    #[must_use]
    pub fn is_wanted(&self, node: u32) -> bool {
        self.state(node).is_some_and(|s| s.selected == self.traversals)
    }

    /// The nodes the last traversal refined whose content is asked (`Policy::ask_refined`), the most wanted first
    #[must_use]
    pub fn refined(&self) -> &[u32] {
        &self.refined
    }

    /// The siblings out of view of the nodes the last traversal refined (`Policy::siblings`)
    #[must_use]
    pub fn siblings(&self) -> &[u32] {
        &self.siblings
    }

    /// The nodes to draw. They are the wanted ones loaded, and while some load, the nodes drawn before over their
    /// ground or their nearest loaded ancestor
    #[must_use]
    pub fn drawn(&self) -> &[u32] {
        &self.drawn
    }

    /// The contents held, each with its node, in the order of the nodes
    pub fn contents(&self) -> impl Iterator<Item = (u32, &C)> {
        self.tree.contents()
    }

    /// The contents held, each with its node, in the order of the nodes, to change
    pub fn contents_mut(&mut self) -> impl Iterator<Item = (u32, &mut C)> {
        self.tree.contents_mut()
    }

    /// The bytes of the contents held (`loaded`)
    #[must_use]
    pub fn held_bytes(&self) -> usize {
        self.bytes
    }

    /// Whether the content of `node` failed to load before (the last time it was asked)
    #[must_use]
    pub fn failed_before(&self, node: u32) -> bool {
        self.state(node).is_some_and(|s| s.failures > 0)
    }

    /// Requests in flight
    #[must_use]
    pub fn in_flight(&self) -> usize {
        self.in_flight
    }

    /// Whether the tree holds a content for `node`
    #[must_use]
    pub fn holds(&self, node: u32) -> bool {
        self.tree.content(node).is_some()
    }

    /// Whether the content of `node` is out of date (`invalidate`): it stays until its new one is there
    #[must_use]
    pub fn is_out_of_date(&self, node: u32) -> bool {
        self.state(node).is_some_and(|s| s.stale)
    }

    /// Whether a request for `node` is in flight. Its content will then be kept once there (`loaded`)
    #[must_use]
    pub fn awaits(&self, node: u32) -> bool {
        self.state(node).is_some_and(|s| s.requested.is_some())
    }

    /// Whether the content of `node` may still come. It is not held, and its source did not say it has none
    /// (`missing`)
    #[must_use]
    pub fn may_come(&self, node: u32) -> bool {
        !self.holds(node) && self.state(node).is_some_and(|s| !s.absent)
    }

    /// Takes what the engine is asked to do since the last time
    pub fn take_work(&mut self) -> Work<C> {
        std::mem::take(&mut self.work)
    }

    /// Brings the tree to `view` at the time `now` (ms). It selects the nodes the view wants and those drawn, only if
    /// the view or the tree changed, then plans the requests to make or cancel and the contents to let go
    /// (`take_work`).
    ///
    /// Returns when the next update is needed though nothing changes, because a request becomes due, a node is to be
    /// tried again or a request is to be cancelled. None if none is
    pub fn update<S: Source, V: View>(&mut self, source: &S, view: &V, motion: Motion, now: f64) -> Option<f64> {
        self.plant(source);
        self.capped = false;
        self.unanswered = false;
        // The nodes wanted and drawn change only with the view or the tree, so a still view only plans its requests
        if motion.changed || self.changed {
            self.changed = false;
            self.traversals += 1;
            self.updates += 1;
            self.select(source, view, now);
            if self.traversals.is_multiple_of(PRUNE_EVERY) {
                self.prune(source);
            }
            self.choose_drawn();
            self.keep_to_budget();
        }

        let wake = self.cancel_unwanted(now);

        earliest(wake, self.plan_requests(motion.moving, now))
    }

    /// Whether the answers that came since the last update call for another one, because it held back requests that
    /// may be asked for now, or because a node failed. A host that takes its answers after the update then asks for a
    /// frame, as no other answer may come to bring one
    #[must_use]
    pub fn needs_update(&self) -> bool {
        self.unanswered || (self.capped && self.in_flight < self.max_requests.min(self.throttle.limit))
    }

    /// Draws at once the contents loaded since the last update, among the nodes it wanted. The traversal waits for
    /// the next update. A host that uploads its contents after the update thus draws each in the frame that uploads
    /// it
    pub fn show_loaded(&mut self) {
        if self.changed {
            self.updates += 1;
            self.choose_drawn();
        }
    }

    /// Counts the nodes of the tree at `now` (ms), for diagnostics, in one pass over them
    #[must_use]
    pub fn counts(&self, now: f64) -> Counts {
        let mut counts = Counts {
            held: self.contents,
            in_flight: self.in_flight,
            ..Counts::default()
        };

        for state in &self.nodes {
            counts.absent += usize::from(state.absent);
            counts.backing_off += usize::from(state.retry_at > now && state.requested.is_none());
        }

        counts
    }

    /// Gives the tree its roots from `source`, the first time
    fn plant<S: Source>(&mut self, source: &S) {
        if self.tree.is_empty() {
            let mut roots = Vec::new();

            source.roots(&mut roots);
            self.tree.set_roots(&roots);
            self.nodes.resize(self.tree.len(), NodeState::default());
            for root in self.tree.roots() {
                self.nodes[root as usize].weight = source.weight(self.tree.key(root));
            }
        }
    }

    /// Adds the children of `node` that its source computed, each weighed by it (`Source::weight`)
    fn add_children<S: Source>(&mut self, source: &S, node: u32, children: &[Node]) {
        self.tree.add_children(node, children);
        self.weigh_children(source, node);
    }

    /// Weighs the children just added to `node` by their source (`Source::weight`)
    fn weigh_children<S: Source>(&mut self, source: &S, node: u32) {
        self.nodes.resize(self.tree.len(), NodeState::default());
        for child in self.tree.children(node) {
            self.nodes[child as usize].weight = source.weight(self.tree.key(child));
        }
    }

    fn state(&self, node: u32) -> Option<&NodeState> {
        self.nodes.get(node as usize)
    }
}

/// Counts of a tree's nodes (`Streaming::counts`)
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Counts {
    /// Contents held
    pub held: usize,
    /// Requests in flight
    pub in_flight: usize,
    /// Nodes waiting before they are asked again after a failure
    pub backing_off: usize,
    /// Nodes with nothing there (`missing`)
    pub absent: usize,
}

/// A quadtree and the views of it that the modules' tests share
#[cfg(test)]
mod fixtures {
    use super::{Measure, Source, Streaming, View};
    use crate::spatial::{HAS_CONTENT, Node, SpatialTree};
    use glam::DVec3;

    /// A quadtree of square tiles down to level `deepest`, keyed by level, column and row
    pub(super) struct Quadtree {
        pub(super) deepest: u32,
    }

    pub(super) fn key(z: u32, x: u32, y: u32) -> u64 {
        (u64::from(z) << 58) | (u64::from(x) << 29) | u64::from(y)
    }

    pub(super) fn tile(key: u64) -> (u32, u32, u32) {
        (
            (key >> 58) as u32,
            ((key >> 29) & 0x1fff_ffff) as u32,
            (key & 0x1fff_ffff) as u32,
        )
    }

    pub(super) fn quad(z: u32, x: u32, y: u32) -> Node {
        Node {
            key: key(z, x, y),
            bounds: [0.0; 4],
            error: 1.0,
            flags: HAS_CONTENT,
        }
    }

    impl Source for Quadtree {
        fn roots(&self, out: &mut Vec<Node>) {
            out.push(quad(0, 0, 0));
        }

        fn children(&self, key: u64, out: &mut Vec<Node>) {
            let (z, x, y) = tile(key);

            if z < self.deepest {
                for (dx, dy) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
                    out.push(quad(z + 1, 2 * x + dx, 2 * y + dy));
                }
            }
        }
    }

    /// A view wanting exactly these tiles, the first the most wanted
    pub(super) struct Wants(pub(super) Vec<(u32, u32, u32)>);

    impl View for Wants {
        fn measure<C>(&self, tree: &SpatialTree<C>, node: u32) -> Option<Measure> {
            let (z, x, y) = tile(tree.key(node));
            let holds = |&(wz, wx, wy): &(u32, u32, u32)| wz > z && wx >> (wz - z) == x && wy >> (wz - z) == y;

            if let Some(rank) = self.0.iter().position(|&t| t == (z, x, y)) {
                return Some(Measure {
                    error: 0.0,
                    priority: rank as f64,
                });
            }

            self.0.iter().any(holds).then_some(Measure {
                error: f64::INFINITY,
                priority: 0.0,
            })
        }
    }

    pub(super) fn tiles(streaming: &Streaming<()>, nodes: &[u32]) -> Vec<(u32, u32, u32)> {
        nodes.iter().map(|&n| tile(streaming.tree().key(n))).collect()
    }

    /// The tiles asked since the last work taken
    pub(super) fn asked(streaming: &mut Streaming<()>) -> Vec<(u32, u32, u32)> {
        streaming.take_work().load.iter().map(|load| tile(load.key)).collect()
    }

    pub(super) fn node_of(streaming: &Streaming<()>, wanted: (u32, u32, u32)) -> u32 {
        (0..streaming.tree().len() as u32)
            .find(|&n| streaming.tree().is_live(n) && tile(streaming.tree().key(n)) == wanted)
            .expect("the tile is in the tree")
    }

    pub(super) fn streaming() -> Streaming<()> {
        Streaming::new(DVec3::ZERO, 1.0, usize::MAX)
    }

    /// Loads every content asked by the last update, `bytes` each; their nodes
    pub(super) fn load_all(s: &mut Streaming<()>, bytes: usize) -> Vec<u32> {
        let loads = s.take_work().load;

        for load in &loads {
            assert!(s.loaded(load.node, (), bytes).is_ok());
        }

        loads.iter().map(|l| l.node).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::fixtures::{Quadtree, Wants, streaming, tile, tiles};
    use super::*;

    #[test]
    fn a_view_gets_its_tiles_asked_for_the_most_wanted_first_and_drawn_once_loaded() {
        let mut s = streaming();
        let source = Quadtree { deepest: 4 };
        let view = Wants(vec![(2, 1, 1), (2, 2, 1), (2, 1, 2)]);

        s.update(&source, &view, Motion::ARRIVED, 0.0);

        let work = s.take_work();

        assert_eq!(tiles(&s, s.wanted()), view.0);
        // Asked at once at a still view, the first ones urgent
        assert_eq!(work.load.iter().map(|l| tile(l.key)).collect::<Vec<_>>(), view.0);
        assert!(work.load.iter().all(|l| l.urgent));
        assert_eq!(s.in_flight(), 3);
        assert_eq!(s.drawn(), [0u32; 0]);

        assert!(s.loaded(work.load[0].node, (), 10).is_ok());
        // Drawn at once by the frame that uploads it, without waiting for the next update
        s.show_loaded();
        assert_eq!(tiles(&s, s.drawn()), [(2, 1, 1)]);
        s.update(&source, &view, Motion::STILL, 1.0);
        assert_eq!(tiles(&s, s.drawn()), [(2, 1, 1)]);
        // Nothing asked twice
        assert_eq!(s.take_work().load, []);
    }
}
