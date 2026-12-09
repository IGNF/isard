//! Streaming: which nodes of a `SpatialTree` a view wants, which are drawn while the others load, which contents are
//! asked for, cancelled, kept and let go. One traversal for every hierarchical source, generic over the source and the
//! view (monomorphized: no dynamic call per node), modelled on cesium-native's `Tileset::updateView` and on
//! 3DTilesRendererJS.
//!
//! Each frame, the engine calls `Streaming::update` with the frame's view. The traversal runs only when the view or
//! the tree changed since the last one; the requests are planned every time, since a request waiting for its turn may
//! become due at a still view. The engine then takes what to do (`take_work`): contents to load, requests to cancel,
//! contents to let go. It tells back what happened: `loaded` (the content given to the tree, `SpatialTree::content`),
//! `failed`, `unload` (the engine's own memory budget). A content let go comes back in the work (`Work::released`), for
//! the engine to free once the frame no longer draws it.
//!
//! What streaming knows of a node is only what the tree and the view say: its key (opaque), its children, its error on
//! screen. It never knows what a tile, a level or a style is: the source's adapter does (`vector_tiles::source`).

use crate::spatial::{HAS_CONTENT, NO_NODE, Node, REFINE_ADD, SpatialTree};
use glam::{DMat4, DVec3, DVec4};

/// How much under the refinement threshold a node split by the last traversal must measure before it is whole again
/// (its children go back to it under `max_error / HYSTERESIS`): a camera resting near the size where a node splits does
/// not make its level go back and forth from frame to frame. The value of the former tile selection
/// (`legacy/crates/core/src/view/tiles.rs`)
pub const HYSTERESIS: f64 = 1.15;
/// Most nodes a traversal selects: past it, the nodes left are drawn as they are, not refined (a tilted view over the
/// horizon). The value of the former tile selection
pub const MAX_SELECTED: usize = 400;
/// While the view moves, a node is asked for once it has been wanted this long (ms): the tiles a pan or a flight only
/// passes over are never downloaded. Cesium's foveated time delay (`Cesium3DTileset.foveatedTimeDelay`, 0.2 s). At a
/// still view, a node is asked for at once
pub const REQUEST_AFTER_MS: f64 = 200.0;
/// A request no longer wanted is cancelled once it has stayed unwanted this long (ms): a node at the edge of the view,
/// wanted and unwanted from frame to frame, keeps its download. The pace of the former updates of the vector tiles
/// (`VECTOR_MOVE_REFRESH_MS`), which dropped the requests out of view at each one
pub const CANCEL_AFTER_MS: f64 = 250.0;
/// Requests in flight at most: the others wait for a turn, in the order of the view's wants. Cesium's
/// `RequestScheduler.maximumRequests` (50); 64 keeps a tilted city view's first tiles all asked at once
pub const MAX_REQUESTS: usize = 64;
/// The first requests in the view's order are urgent (the screen center's): the host asks for them first. The former
/// `NEAR_TILES` of the vector tiles
pub const URGENT_REQUESTS: usize = 4;
/// The pause before a node that failed is asked again (ms), doubled at each failure in a row up to `RETRY_MAX_MS`: the
/// former backoff of the vector tiles' page (`requests.ts`), now per node. A vector tile's download already asks an
/// error status again twice (`isard-layers`' `xyz::download`) before the tile fails
pub const RETRY_FIRST_MS: f64 = 1_000.0;
/// The longest pause before a node that failed is asked again (ms)
pub const RETRY_MAX_MS: f64 = 30_000.0;
/// Traversals between two prunings of the tree (each a pass over all its nodes)
const PRUNE_EVERY: u64 = 30;
/// Traversals a node may go unvisited before its children, with nothing loaded or asked under them, are removed from
/// the tree (two seconds at 60 frames a second): the tree of a long flight does not grow without end
pub const PRUNE_AFTER_TRAVERSALS: u64 = 120;

/// What a source tells of its tree: its roots, and the children of a node it computes (a vector tile's four, the eight
/// of an octree's cell). A source whose children come from a loaded page (COPC's hierarchy, a 3D Tiles' external
/// tileset) adds that with its first user
pub trait Source {
    /// The roots of the tree, into `out`
    fn roots(&self, out: &mut Vec<Node>);

    /// The children of node `key`, into `out`; none for a leaf
    fn children(&self, key: u64, out: &mut Vec<Node>);
}

/// How a view sees the nodes of a tree
pub trait View {
    /// How node `node` of `tree` appears in the view; None when it is out of view
    fn measure<C>(&self, tree: &SpatialTree<C>, node: u32) -> Option<Measure>;
}

/// The six planes of the frustum as bits (`Frustum::cover`): left, right, bottom, top, near, far
pub const ALL_PLANES: u8 = 0b11_1111;
/// The frustum's planes but the far one
pub const NO_FAR_PLANE: u8 = 0b01_1111;

/// The volume a view sees: its six planes, built from the caller's view matrix, what the traversals of the 3D Tiles,
/// the point clouds and the models test their bounding volumes against; and the same planes tested on points in the
/// clip cube of that matrix (`cover`, `reaches_points`: the tiles in view, the relief's blocks)
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Frustum {
    /// Left, right, bottom, top, near, far, normalized, inside when `dot(n, p) + w >= 0`
    pub planes: [DVec4; 6],
}

impl Frustum {
    /// The frustum of `view_proj`, a view's matrix (OpenGL's clip cube), in the frame its points are in
    #[must_use]
    pub fn of_matrix(view_proj: &DMat4) -> Self {
        let m = view_proj.transpose();
        let (r0, r1, r2, r3) = (m.x_axis, m.y_axis, m.z_axis, m.w_axis);

        Self {
            planes: [r3 + r0, r3 - r0, r3 + r1, r3 - r1, r3 + r2, r3 - r2].map(|p| p / p.truncate().length()),
        }
    }

    /// Whether some of the sphere at `center` of `radius` is inside: not wholly behind one of the planes
    #[must_use]
    pub fn reaches_sphere(&self, center: DVec3, radius: f64) -> bool {
        !self.planes.iter().any(|p| p.truncate().dot(center) + p.w < -radius)
    }

    /// The planes of `planes` (one bit each, `ALL_PLANES`) a point is beyond, in `view_proj`'s clip cube
    #[inline]
    fn beyond(view_proj: &DMat4, point: DVec3, planes: u8) -> u8 {
        let c = *view_proj * point.extend(1.0);

        (u8::from(c.x < -c.w)
            | u8::from(c.x > c.w) << 1
            | u8::from(c.y < -c.w) << 2
            | u8::from(c.y > c.w) << 3
            | u8::from(c.z < -c.w) << 4
            | u8::from(c.z > c.w) << 5)
            & planes
    }

    /// Conservative test of sample points against some of the planes of `view_proj`'s frustum (`ALL_PLANES`): out
    /// only if all are beyond the same plane
    #[inline]
    #[must_use]
    pub fn reaches_points(view_proj: &DMat4, points: &[DVec3], planes: u8) -> bool {
        // One bit per plane, kept while every point is beyond it
        let mut outside = planes;

        for p in points {
            outside &= Self::beyond(view_proj, *p, planes);
            if outside == 0 {
                return true;
            }
        }

        false
    }

    /// `reaches_points`, and whether every point is inside all of `planes`: a block of a quadtree whose points are
    /// all inside is in view whole, nothing in it to test again
    #[inline]
    #[must_use]
    pub fn cover(view_proj: &DMat4, points: &[DVec3], planes: u8) -> (bool, bool) {
        // One bit per plane, kept while every point is beyond it; and the planes some point is beyond
        let mut outside = planes;
        let mut crossed = 0;

        for p in points {
            let bits = Self::beyond(view_proj, *p, planes);

            outside &= bits;
            crossed |= bits;
        }

        (outside == 0, crossed == 0)
    }
}

/// A node as a view sees it
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Measure {
    /// Its geometric error on screen (CSS pixels): refined past `Streaming::max_error`
    pub error: f64,
    /// The order its content is wanted in, the lowest first (the screen center's, the nearest)
    pub priority: f64,
}

/// What the engine is asked to do after an update, `C` the contents of the nodes
#[derive(Clone, Debug, PartialEq)]
pub struct Work<C> {
    /// Contents to load, the most wanted first
    pub load: Vec<Load>,
    /// Requests to cancel (by node): no longer wanted
    pub cancel: Vec<u32>,
    /// Contents let go (by node): kept past the budget, or out of date; the source's caches of them may go too
    pub unload: Vec<u32>,
    /// The contents let go (those of `unload`, and those replaced by a new one), to free once the frame no longer
    /// draws them
    pub released: Vec<C>,
}

impl<C> Default for Work<C> {
    fn default() -> Self {
        Self {
            load: Vec::new(),
            cancel: Vec::new(),
            unload: Vec::new(),
            released: Vec::new(),
        }
    }
}

/// A content to load
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Load {
    /// The node: the engine gives it back with `loaded` or `failed`
    pub node: u32,
    /// The source's key of the node
    pub key: u64,
    /// One of the first `URGENT_REQUESTS` of the view (its center): asked for first
    pub urgent: bool,
}

/// Where a node's content is, as streaming follows it
#[derive(Clone, Copy, Debug)]
struct NodeState {
    /// The bytes of its content (on the GPU), while the tree holds one
    bytes: usize,
    /// What it holds is out of date (`invalidate`): still drawn, asked for again
    stale: bool,
    /// When it was asked for (ms), None when no request is in flight
    requested: Option<f64>,
    /// Failures in a row, and when it may be asked again (ms)
    failures: u32,
    retry_at: f64,
    /// Since when the view wants it (ms), None when the last traversal did not
    wanted_since: Option<f64>,
    /// Since when it is unwanted while asked for (ms)
    unwanted_since: Option<f64>,
    /// The last traversal split it (an ancestor of a node it selected): `HYSTERESIS` holds it split
    split: bool,
    /// The last traversal that found it in view, and the last that selected it
    visited: u64,
    selected: u64,
    /// The last update that drew it
    drawn: u64,
    /// The last update where it was wanted but not ready, and where something drawn before inside it stood in
    waiting: u64,
    covered: u64,
}

impl Default for NodeState {
    fn default() -> Self {
        Self {
            bytes: 0,
            stale: false,
            requested: None,
            failures: 0,
            retry_at: f64::NEG_INFINITY,
            wanted_since: None,
            unwanted_since: None,
            split: false,
            visited: 0,
            selected: 0,
            drawn: 0,
            waiting: 0,
            covered: 0,
        }
    }
}

/// The tree of a layer's source, its nodes' contents (`C`) and their state
#[derive(Clone, Debug)]
pub struct Streaming<C> {
    tree: SpatialTree<C>,
    /// One per slot of the tree
    nodes: Vec<NodeState>,
    /// Geometric error on screen past which a node is refined (CSS pixels)
    pub max_error: f64,
    /// Bytes of the contents held but not drawn that are kept (a view coming back finds them), the least recently
    /// drawn let go past it
    pub kept_bytes: usize,
    /// The nodes the last traversal selected, the most wanted first
    wanted: Vec<u32>,
    /// The nodes drawn by the last update: the wanted ones loaded, and while some load, what stands in for them
    drawn: Vec<u32>,
    /// The nodes the last traversal split
    split: Vec<u32>,
    /// Requests in flight, and their nodes (some cancelled or answered since: checked when read)
    in_flight: usize,
    asked: Vec<u32>,
    /// The tree or a content changed since the last traversal
    changed: bool,
    /// Traversals and updates done
    traversals: u64,
    updates: u64,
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
            wanted: Vec::new(),
            drawn: Vec::new(),
            split: Vec::new(),
            in_flight: 0,
            asked: Vec::new(),
            changed: true,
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

    /// The nodes to draw: the wanted ones loaded, and while some load, the nodes drawn before over their ground, or
    /// their nearest loaded ancestor
    #[must_use]
    pub fn drawn(&self) -> &[u32] {
        &self.drawn
    }

    /// The contents held, each with its node, in the order of the nodes, to change
    pub fn contents_mut(&mut self) -> impl Iterator<Item = (u32, &mut C)> {
        self.tree.contents_mut()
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

    /// Whether a request for `node` is in flight: its content, once there, is kept (`loaded`)
    #[must_use]
    pub fn awaits(&self, node: u32) -> bool {
        self.state(node).is_some_and(|s| s.requested.is_some())
    }

    /// Takes what the engine is asked to do since the last time
    pub fn take_work(&mut self) -> Work<C> {
        std::mem::take(&mut self.work)
    }

    /// Brings the tree to `view`: selects the nodes it wants (only if the view or the tree changed: `view_changed`),
    /// the nodes drawn, the requests to make or cancel and the contents to let go (`take_work`). `moving`: the view
    /// moves, a node is asked for only once wanted for `REQUEST_AFTER_MS`. `now`: the time (ms). The time of the next
    /// update needed though nothing changes (a request becoming due, a retry, a cancel), None if none
    pub fn update<S: Source, V: View>(
        &mut self,
        source: &S,
        view: &V,
        (view_changed, moving): (bool, bool),
        now: f64,
    ) -> Option<f64> {
        if self.tree.is_empty() {
            let mut roots = Vec::new();

            source.roots(&mut roots);
            self.tree.set_roots(&roots);
            self.nodes.resize(self.tree.len(), NodeState::default());
        }
        // The nodes wanted and drawn change only with the view or the tree: a still view only plans its requests
        if view_changed || self.changed {
            self.changed = false;
            self.traversals += 1;
            self.updates += 1;
            self.select(source, view, now);
            if self.traversals.is_multiple_of(PRUNE_EVERY) {
                self.prune();
            }
            self.choose_drawn();
            self.keep_to_budget();
        }

        let wake = self.cancel_unwanted(now);

        earliest(wake, self.plan_requests(moving, now))
    }

    /// The content of `node` arrived, holding `bytes`: kept in the tree if it is still wanted (asked for and not
    /// cancelled), the content it replaces released (`Work::released`)
    ///
    /// # Errors
    ///
    /// The content given back when no request waits for it (cancelled meanwhile), for the engine to free
    pub fn loaded(&mut self, node: u32, content: C, bytes: usize) -> Result<(), C> {
        let Some(state) = self.nodes.get_mut(node as usize) else {
            return Err(content);
        };

        if state.requested.take().is_none() {
            return Err(content);
        }

        state.bytes = bytes;
        state.stale = false;
        state.failures = 0;
        self.in_flight -= 1;
        self.changed = true;
        if let Some(old) = self.tree.set_content(node, content) {
            self.work.released.push(old);
        }

        Ok(())
    }

    /// Draws at once the contents loaded since the last update, among the nodes it wanted (the traversal waits for the
    /// next update): a host uploading its contents after the update draws each in the frame that uploads it
    pub fn show_loaded(&mut self) {
        if self.changed {
            self.updates += 1;
            self.choose_drawn();
        }
    }

    /// The content of `node` failed to load at `now` (ms): asked again after a pause, doubled at each failure in a
    /// row (`RETRY_FIRST_MS` to `RETRY_MAX_MS`); its loaded ancestor stands in meanwhile
    pub fn failed(&mut self, node: u32, now: f64) {
        let Some(state) = self.nodes.get_mut(node as usize) else {
            return;
        };

        if state.requested.take().is_none() {
            return;
        }

        let pause = RETRY_FIRST_MS * 2f64.powi(state.failures.min(16) as i32);

        state.failures += 1;
        state.retry_at = now + pause.min(RETRY_MAX_MS);
        self.in_flight -= 1;
        self.changed = true;
    }

    /// Lets go of the content of `node` for the engine's own memory budget: asked again when wanted
    pub fn unload(&mut self, node: u32) {
        if let Some(content) = self.tree.take_content(node) {
            self.nodes[node as usize].stale = false;
            self.release(node, content);
            self.changed = true;
        }
    }

    /// Every content is out of date (a source changed: the tiles cut again): those drawn stay until their new content
    /// is there, those kept not drawn are let go, the requests in flight cancelled and made again
    pub fn invalidate(&mut self) {
        self.unload_kept();
        for node in 0..self.nodes.len() as u32 {
            let state = &mut self.nodes[node as usize];

            if self.tree.content(node).is_some() {
                state.stale = true;
            }
            if state.requested.take().is_some() {
                self.in_flight -= 1;
                self.work.cancel.push(node);
            }
        }
        self.changed = true;
    }

    /// Lets go of everything (the tree replaced by another one): every request cancelled, every content let go
    pub fn release_all(&mut self) {
        for node in 0..self.nodes.len() as u32 {
            let state = &mut self.nodes[node as usize];

            if state.requested.take().is_some() {
                self.work.cancel.push(node);
            }
            if let Some(content) = self.tree.take_content(node) {
                self.work.unload.push(node);
                self.work.released.push(content);
            }
        }
        self.in_flight = 0;
        self.asked.clear();
        self.drawn.clear();
    }

    /// Lets go of the contents held but not drawn (a style changed: they would come back with the old one)
    pub fn unload_kept(&mut self) {
        for node in 0..self.nodes.len() as u32 {
            let state = &mut self.nodes[node as usize];

            if state.drawn < self.updates
                && let Some(content) = self.tree.take_content(node)
            {
                state.stale = false;
                self.release(node, content);
            }
        }
        self.changed = true;
    }

    /// Tells the engine to let go of `node`'s content, taken from the tree
    fn release(&mut self, node: u32, content: C) {
        self.work.unload.push(node);
        self.work.released.push(content);
    }

    fn state(&self, node: u32) -> Option<&NodeState> {
        self.nodes.get(node as usize)
    }

    /// Whether `node` can be drawn as it is: its content held, or it has none to load
    fn ready(&self, node: u32) -> bool {
        !self.tree.has(node, HAS_CONTENT) || self.tree.content(node).is_some()
    }

    /// Selects the nodes `view` wants, depth first from the roots: a node is refined while its error on screen is past
    /// `max_error` (past `max_error / HYSTERESIS` if the last traversal split it) and it has children, its children
    /// created by `source` the first time; the others are selected, by priority. Marks the nodes split for the next
    /// traversal and when each selected node became wanted
    fn select<S: Source, V: View>(&mut self, source: &S, view: &V, now: f64) {
        let mut selected: Vec<(u32, f64)> = Vec::with_capacity(self.wanted.len());
        let mut stack: Vec<u32> = self.tree.roots().collect();
        let mut children = Vec::new();

        while let Some(node) = stack.pop() {
            let Some(measure) = view.measure(&self.tree, node) else {
                continue;
            };

            self.nodes[node as usize].visited = self.traversals;
            let margin = if self.nodes[node as usize].split {
                1.0 / HYSTERESIS
            } else {
                1.0
            };
            let coarse = measure.error > self.max_error * margin;

            if coarse && self.tree.has(node, crate::spatial::CHILDREN_UNKNOWN) {
                children.clear();
                source.children(self.tree.key(node), &mut children);
                self.tree.add_children(node, &children);
                self.nodes.resize(self.tree.len(), NodeState::default());
            }

            let refine = coarse && !self.tree.children(node).is_empty();

            if refine && selected.len() + stack.len() < MAX_SELECTED {
                // Its own content drawn with its children's
                if self.tree.has(node, REFINE_ADD) {
                    selected.push((node, measure.priority));
                }
                stack.extend(self.tree.children(node));
            } else {
                selected.push((node, measure.priority));
            }
        }
        selected.sort_by(|a, b| a.1.total_cmp(&b.1));

        let before = std::mem::take(&mut self.wanted);

        self.wanted.extend(selected.iter().map(|&(node, _)| node));
        for &node in &self.wanted {
            let state = &mut self.nodes[node as usize];

            state.selected = self.traversals;
            state.wanted_since.get_or_insert(now);
            state.unwanted_since = None;
        }
        // Those that left the selection are no longer wanted
        for node in before {
            let state = &mut self.nodes[node as usize];

            if state.selected != self.traversals {
                state.wanted_since = None;
            }
        }
        self.mark_split();
    }

    /// Marks the ancestors of the nodes wanted as split, those of the last traversal no longer
    fn mark_split(&mut self) {
        for &node in &self.split {
            self.nodes[node as usize].split = false;
        }

        self.split.clear();
        for &node in &self.wanted {
            let mut ancestor = self.tree.parent(node);

            // Up to an ancestor already marked: its own are too
            while ancestor != NO_NODE && !self.nodes[ancestor as usize].split {
                self.nodes[ancestor as usize].split = true;
                self.split.push(ancestor);
                ancestor = self.tree.parent(ancestor);
            }
        }
    }

    /// The nodes to draw: each wanted node ready; for one still loading, the nodes drawn before inside it (a zoom
    /// out keeps the finer ones until it is there), else its nearest ancestor ready (a zoom in keeps the coarser one).
    /// Where the finer ones drawn before cover only part of a node still loading, the rest stays empty until it comes,
    /// as with the former page
    fn choose_drawn(&mut self) {
        let update = self.updates;
        let before = std::mem::take(&mut self.drawn);
        let mut waiting = Vec::new();

        for i in 0..self.wanted.len() {
            let node = self.wanted[i];

            if !self.ready(node) {
                self.nodes[node as usize].waiting = update;
                waiting.push(node);
            } else if self.tree.has(node, HAS_CONTENT) {
                self.draw(node, update);
            }
        }

        // The nodes drawn before inside a node still loading stay
        for old in before {
            if !self.tree.is_live(old) || self.tree.content(old).is_none() {
                continue;
            }

            let mut ancestor = self.tree.parent(old);

            while ancestor != NO_NODE {
                if self.nodes[ancestor as usize].waiting == update {
                    self.nodes[ancestor as usize].covered = update;
                    self.draw(old, update);
                    break;
                }
                ancestor = self.tree.parent(ancestor);
            }
        }

        // Elsewhere, the nearest ancestor with its content
        for node in waiting {
            if self.nodes[node as usize].covered == update {
                continue;
            }

            let mut ancestor = self.tree.parent(node);

            while ancestor != NO_NODE {
                if self.tree.has(ancestor, HAS_CONTENT) && self.tree.content(ancestor).is_some() {
                    self.draw(ancestor, update);
                    break;
                }
                ancestor = self.tree.parent(ancestor);
            }
        }
    }

    /// Draws `node` in update `update`, once
    fn draw(&mut self, node: u32, update: u64) {
        let state = &mut self.nodes[node as usize];

        if state.drawn != update {
            state.drawn = update;
            self.drawn.push(node);
        }
    }

    /// Cancels the requests unwanted for `CANCEL_AFTER_MS` at `now`; the time the next one is due
    fn cancel_unwanted(&mut self, now: f64) -> Option<f64> {
        let mut wake = None;
        let mut asked = std::mem::take(&mut self.asked);

        // Those no longer asked for (answered, failed, cancelled) leave the list
        asked.retain(|&node| {
            let state = &mut self.nodes[node as usize];

            if state.requested.is_none() {
                return false;
            }
            if state.wanted_since.is_some() {
                return true;
            }

            let since = *state.unwanted_since.get_or_insert(now);

            if now - since < CANCEL_AFTER_MS {
                wake = earliest(wake, Some(since + CANCEL_AFTER_MS));

                return true;
            }

            state.requested = None;
            state.unwanted_since = None;
            self.in_flight -= 1;
            self.work.cancel.push(node);

            false
        });
        self.asked = asked;

        wake
    }

    /// Asks for the wanted nodes that need their content, in the view's order, while fewer than `MAX_REQUESTS` are in
    /// flight: once wanted for `REQUEST_AFTER_MS` while the view moves, once their pause is over after a failure. The
    /// time the next one waiting is due
    fn plan_requests(&mut self, moving: bool, now: f64) -> Option<f64> {
        let mut wake = None;

        for rank in 0..self.wanted.len() {
            if self.in_flight >= MAX_REQUESTS {
                break;
            }

            let node = self.wanted[rank];

            if !self.tree.has(node, HAS_CONTENT) {
                continue;
            }

            let state = &mut self.nodes[node as usize];

            if state.requested.is_some() || (self.tree.content(node).is_some() && !state.stale) {
                continue;
            }

            let due = if moving {
                state.wanted_since.map_or(now, |since| since + REQUEST_AFTER_MS)
            } else {
                now
            }
            .max(state.retry_at);

            if due > now {
                wake = earliest(wake, Some(due));
                continue;
            }

            state.requested = Some(now);
            self.in_flight += 1;
            self.asked.push(node);
            self.work.load.push(Load {
                node,
                key: self.tree.key(node),
                urgent: rank < URGENT_REQUESTS,
            });
        }

        wake
    }

    /// Lets go of the contents held but not drawn past `kept_bytes`, the least recently drawn first
    fn keep_to_budget(&mut self) {
        let mut kept: Vec<(u64, usize, u32)> = Vec::new();

        for (node, state) in self.nodes.iter().enumerate() {
            if state.drawn != self.updates && self.tree.content(node as u32).is_some() {
                kept.push((state.drawn, state.bytes, node as u32));
            }
        }

        let mut held: usize = kept.iter().map(|&(_, bytes, _)| bytes).sum();

        if held <= self.kept_bytes {
            return;
        }

        kept.sort_unstable();
        for (_, bytes, node) in kept {
            if held <= self.kept_bytes {
                break;
            }

            held -= bytes;
            self.nodes[node as usize].stale = false;
            if let Some(content) = self.tree.take_content(node) {
                self.release(node, content);
            }
        }
    }

    /// Removes the children of the nodes unvisited for `PRUNE_AFTER_TRAVERSALS` whose children are leaves of the
    /// tree as it stands, holding nothing and asked for nothing: the tree shrinks from its leaves up, a level per
    /// traversal
    fn prune(&mut self) {
        let Some(oldest) = self.traversals.checked_sub(PRUNE_AFTER_TRAVERSALS) else {
            return;
        };

        for node in 0..self.tree.len() as u32 {
            if !self.tree.is_live(node) || self.nodes[node as usize].visited > oldest {
                continue;
            }

            let children = self.tree.children(node);
            let empty = !children.is_empty()
                && children.clone().all(|child| {
                    let state = &self.nodes[child as usize];

                    self.tree.children(child).is_empty()
                        && self.tree.content(child).is_none()
                        && state.requested.is_none()
                });

            if empty {
                let nodes = &mut self.nodes;

                self.tree
                    .remove_children(node, &mut |removed, _| nodes[removed as usize] = NodeState::default());
            }
        }
    }
}

/// The earlier of two times, either of them missing
fn earliest(a: Option<f64>, b: Option<f64>) -> Option<f64> {
    match (a, b) {
        (Some(a), Some(b)) => Some(a.min(b)),
        _ => a.or(b),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::spatial::CHILDREN_UNKNOWN;

    /// A quadtree of square tiles down to level `deepest`, keyed by level, column and row
    struct Quadtree {
        deepest: u32,
    }

    fn key(z: u32, x: u32, y: u32) -> u64 {
        (u64::from(z) << 58) | (u64::from(x) << 29) | u64::from(y)
    }

    fn tile(key: u64) -> (u32, u32, u32) {
        (
            (key >> 58) as u32,
            ((key >> 29) & 0x1fff_ffff) as u32,
            (key & 0x1fff_ffff) as u32,
        )
    }

    fn quad(z: u32, x: u32, y: u32) -> Node {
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
    struct Wants(Vec<(u32, u32, u32)>);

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

    fn tiles(streaming: &Streaming<()>, nodes: &[u32]) -> Vec<(u32, u32, u32)> {
        nodes.iter().map(|&n| tile(streaming.tree().key(n))).collect()
    }

    fn node_of(streaming: &Streaming<()>, wanted: (u32, u32, u32)) -> u32 {
        (0..streaming.tree().len() as u32)
            .find(|&n| streaming.tree().is_live(n) && tile(streaming.tree().key(n)) == wanted)
            .expect("the tile is in the tree")
    }

    fn streaming() -> Streaming<()> {
        Streaming::new(DVec3::ZERO, 1.0, usize::MAX)
    }

    #[test]
    fn a_view_gets_its_tiles_asked_for_the_most_wanted_first_and_drawn_once_loaded() {
        let mut s = streaming();
        let source = Quadtree { deepest: 4 };
        let view = Wants(vec![(2, 1, 1), (2, 2, 1), (2, 1, 2)]);

        s.update(&source, &view, (true, false), 0.0);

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
        s.update(&source, &view, (false, false), 1.0);
        assert_eq!(tiles(&s, s.drawn()), [(2, 1, 1)]);
        // Nothing asked twice
        assert_eq!(s.take_work().load, []);
    }

    #[test]
    fn a_content_is_held_by_the_tree_and_comes_back_to_be_freed_once_let_go() {
        let mut s = Streaming::<&str>::new(DVec3::ZERO, 1.0, usize::MAX);
        let source = Quadtree { deepest: 4 };
        let view = Wants(vec![(2, 1, 1)]);

        s.update(&source, &view, (true, false), 0.0);

        let node = s.take_work().load[0].node;

        assert_eq!(s.loaded(node, "first", 10), Ok(()));
        assert_eq!(s.content(node), Some(&"first"));
        s.update(&source, &view, (false, false), 0.5);
        assert_eq!(s.drawn(), [node]);

        // Cut again: the new content replaces the old one, released
        s.invalidate();
        s.update(&source, &view, (false, false), 1.0);
        assert_eq!(s.take_work().load.len(), 1);
        assert_eq!(s.loaded(node, "second", 10), Ok(()));
        assert_eq!(s.take_work().released, ["first"]);

        // The engine's memory budget lets it go: the node told to the source, the content given back
        s.unload(node);
        let work = s.take_work();

        assert_eq!((work.unload, work.released), (vec![node], vec!["second"]));
        assert!(!s.holds(node));
    }

    #[test]
    fn a_tile_loading_shows_its_ancestor_or_the_tiles_drawn_inside_it_until_it_is_there() {
        let mut s = streaming();
        let source = Quadtree { deepest: 4 };

        // Zoom in: the parent stands in until its children are there
        s.update(&source, &Wants(vec![(1, 0, 0)]), (true, false), 0.0);

        let parent = s.take_work().load[0].node;

        assert!(s.loaded(parent, (), 1).is_ok());

        let children = Wants(vec![(2, 0, 0), (2, 1, 0), (2, 0, 1), (2, 1, 1)]);

        s.update(&source, &children, (true, false), 1.0);
        assert_eq!(tiles(&s, s.drawn()), [(1, 0, 0)]);

        let loads = s.take_work().load;

        assert!(s.loaded(loads[0].node, (), 1).is_ok());
        s.update(&source, &children, (false, false), 2.0);
        // One child there, the parent for the others
        assert_eq!(tiles(&s, s.drawn()), [(2, 0, 0), (1, 0, 0)]);
        for load in &loads[1..] {
            assert!(s.loaded(load.node, (), 1).is_ok());
        }
        s.update(&source, &children, (false, false), 3.0);
        assert_eq!(tiles(&s, s.drawn()), children.0);

        // Zoom out again: the parent, kept, shown at once
        s.update(&source, &Wants(vec![(1, 0, 0)]), (true, false), 4.0);
        assert_eq!(tiles(&s, s.drawn()), [(1, 0, 0)]);
        assert_eq!(s.take_work().load, []);

        // Zoom out to a level never loaded: what is drawn inside it stays
        s.update(&source, &Wants(vec![(0, 0, 0)]), (true, false), 5.0);
        assert_eq!(tiles(&s, s.drawn()), [(1, 0, 0)]);
    }

    #[test]
    fn while_the_view_moves_a_tile_is_asked_for_once_wanted_long_enough_and_cancelled_once_left() {
        let mut s = streaming();
        let source = Quadtree { deepest: 4 };
        let here = Wants(vec![(3, 1, 1)]);
        let there = Wants(vec![(3, 5, 5)]);

        // Passed over: not asked yet
        assert_eq!(s.update(&source, &here, (true, true), 0.0), Some(REQUEST_AFTER_MS));
        assert_eq!(s.take_work().load, []);
        s.update(&source, &here, (true, true), REQUEST_AFTER_MS);
        assert_eq!(s.take_work().load.len(), 1);

        // Left: cancelled after its grace, not before
        let left = REQUEST_AFTER_MS + 10.0;

        assert_eq!(
            s.update(&source, &there, (true, true), left),
            Some(left + REQUEST_AFTER_MS)
        );
        assert_eq!(s.take_work().cancel, [0u32; 0]);
        s.update(&source, &there, (false, true), left + CANCEL_AFTER_MS);
        assert_eq!(s.take_work().cancel.len(), 1);
        assert_eq!(s.in_flight(), 1);
    }

    #[test]
    fn a_failed_tile_is_asked_again_after_a_pause_doubled_at_each_failure() {
        let mut s = streaming();
        let source = Quadtree { deepest: 2 };
        let view = Wants(vec![(1, 1, 1)]);

        s.update(&source, &view, (true, false), 0.0);

        let node = s.take_work().load[0].node;

        s.failed(node, 100.0);
        assert_eq!(
            s.update(&source, &view, (false, false), 101.0),
            Some(100.0 + RETRY_FIRST_MS)
        );
        assert_eq!(s.take_work().load, []);
        s.update(&source, &view, (false, false), 100.0 + RETRY_FIRST_MS);
        assert_eq!(s.take_work().load.len(), 1);
        s.failed(node, 1000.0);
        assert_eq!(
            s.update(&source, &view, (false, false), 1001.0),
            Some(1000.0 + 2.0 * RETRY_FIRST_MS)
        );

        // A content no request waits for: refused
        assert!(s.loaded(node, (), 1).is_err());
    }

    #[test]
    fn contents_kept_out_of_view_are_let_go_past_the_budget_least_recently_drawn_first() {
        let mut s = Streaming::<()>::new(DVec3::ZERO, 1.0, 25);
        let source = Quadtree { deepest: 3 };
        // Each tile loaded in turn, what was let go meanwhile
        let load = |s: &mut Streaming<()>, wanted: (u32, u32, u32), now: f64| {
            s.update(&source, &Wants(vec![wanted]), (true, false), now);

            let work = s.take_work();

            for l in work.load {
                assert!(s.loaded(l.node, (), 10).is_ok());
            }
            s.update(&source, &Wants(vec![wanted]), (false, false), now);

            [work.unload, s.take_work().unload].concat()
        };

        assert_eq!(load(&mut s, (3, 0, 0), 0.0), [0u32; 0]);
        assert_eq!(load(&mut s, (3, 7, 7), 1.0), [0u32; 0]);
        // 20 bytes kept, under the budget
        assert_eq!(load(&mut s, (3, 0, 7), 2.0), [0u32; 0]);

        let oldest = node_of(&s, (3, 0, 0));

        assert_eq!(load(&mut s, (3, 7, 0), 3.0), [oldest]);
        assert!(!s.holds(oldest));
    }

    #[test]
    fn a_split_tile_stays_split_until_it_measures_under_the_threshold_over_the_hysteresis() {
        /// Every tile measuring `error` at level 0, half as much a level down
        struct Uniform(f64);

        impl View for Uniform {
            fn measure<C>(&self, tree: &SpatialTree<C>, node: u32) -> Option<Measure> {
                let (z, _, _) = tile(tree.key(node));

                Some(Measure {
                    error: self.0 / f64::from(1u32 << z),
                    priority: 0.0,
                })
            }
        }

        let mut s = streaming();
        let source = Quadtree { deepest: 4 };
        let mut level = |error: f64| {
            s.update(&source, &Uniform(error), (true, false), 0.0);
            tile(s.tree().key(s.wanted()[0])).0
        };

        assert_eq!(level(1.05), 1);
        // Back under the threshold, not under it over the hysteresis: still split
        assert_eq!(level(0.95), 1);
        assert_eq!(level(0.85), 0);
        // Not split again under the threshold
        assert_eq!(level(0.95), 0);
    }

    #[test]
    fn the_branches_out_of_view_long_enough_are_pruned_from_their_leaves_up() {
        let mut s = streaming();
        let source = Quadtree { deepest: 6 };

        s.update(&source, &Wants(vec![(6, 0, 0)]), (true, false), 0.0);
        let _asked = s.take_work();

        let grown = s.tree().live();

        for frame in 0..PRUNE_AFTER_TRAVERSALS + 8 * PRUNE_EVERY {
            s.update(&source, &Wants(vec![(1, 1, 1)]), (true, false), frame as f64 * 16.0);
        }

        // The far tile's request cancelled, its branch gone but for the first level
        assert!(s.tree().live() < grown);
        assert_eq!(s.tree().live(), 5);

        let first = node_of(&s, (1, 0, 0));

        assert!(s.tree().children(first).is_empty() && s.tree().has(first, CHILDREN_UNKNOWN));
    }

    /// An octree of cubes `2^(1 - level)` wide round the origin, each refined by adding to it, as a point cloud's
    struct Octree {
        deepest: u32,
    }

    fn cube(level: u32, [x, y, z]: [u32; 3]) -> Node {
        let size = 2f32.powi(1 - level as i32);
        let center = [x, y, z].map(|c| -1.0 + (c as f32 + 0.5) * size);

        Node {
            key: (u64::from(level) << 60) | (u64::from(x) << 40) | (u64::from(y) << 20) | u64::from(z),
            bounds: [center[0], center[1], center[2], size * 0.866],
            error: size / 16.0,
            flags: HAS_CONTENT | REFINE_ADD,
        }
    }

    impl Source for Octree {
        fn roots(&self, out: &mut Vec<Node>) {
            out.push(cube(0, [0, 0, 0]));
        }

        fn children(&self, key: u64, out: &mut Vec<Node>) {
            let level = (key >> 60) as u32;
            let [x, y, z] = [(key >> 40) & 0xf_ffff, (key >> 20) & 0xf_ffff, key & 0xf_ffff].map(|c| c as u32);

            if level < self.deepest {
                for i in 0..8 {
                    out.push(cube(
                        level + 1,
                        [2 * x + (i & 1), 2 * y + ((i >> 1) & 1), 2 * z + (i >> 2)],
                    ));
                }
            }
        }
    }

    /// An eye above the cube: the spheres above it are out of view; the error on screen is the geometric error over
    /// the distance, times `pixels` (the screen's height over the field of view)
    struct Eye {
        at: DVec3,
        pixels: f64,
    }

    impl View for Eye {
        fn measure<C>(&self, tree: &SpatialTree<C>, node: u32) -> Option<Measure> {
            let [x, y, z, radius] = tree.bounds(node).map(f64::from);
            let center = tree.origin + DVec3::new(x, y, z);

            if center.z - radius > self.at.z {
                return None;
            }

            let distance = (center.distance(self.at) - radius).max(1e-6);

            Some(Measure {
                error: f64::from(tree.error(node)) * self.pixels / distance,
                priority: distance,
            })
        }
    }

    #[test]
    fn the_same_traversal_streams_an_octree_refined_by_adding() {
        let mut s = streaming();
        let source = Octree { deepest: 5 };
        let eye = Eye {
            at: DVec3::new(0.0, 0.0, 0.6),
            pixels: 64.0,
        };

        s.update(&source, &eye, (true, false), 0.0);

        let asked = s.take_work().load.len();
        let wanted = s.wanted().to_vec();
        let level = |node: u32| s.tree().key(node) >> 60;
        let deepest = wanted.iter().map(|&n| level(n)).max().unwrap_or(0);

        // The root wanted with its children (added to, not replaced), finer near the eye, none above it
        assert!(wanted.contains(&0));
        assert!(deepest >= 3, "{deepest}");
        assert!(
            wanted
                .iter()
                .all(|&n| s.tree().bounds(n)[2] - s.tree().bounds(n)[3] <= 0.6)
        );
        assert_eq!(asked, wanted.len().min(MAX_REQUESTS));
        // The finest under the eye only: a cube of the first level away from it is not refined
        let far = s
            .tree()
            .children(0)
            .find(|&c| s.tree().bounds(c)[0] > 0.0 && s.tree().bounds(c)[2] < 0.0);

        assert!(far.is_some_and(|c| s.tree().children(c).all(|g| !wanted.contains(&g))));
    }
}
