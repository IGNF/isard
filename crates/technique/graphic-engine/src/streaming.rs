//! Streaming: which nodes of a `SpatialTree` a view wants, which are drawn while the others load, which contents are
//! asked for, cancelled, kept and let go. One traversal for every hierarchical source, generic over the source and the
//! view (monomorphized: no dynamic call per node), modelled on cesium-native's `Tileset::updateView` and on
//! 3DTilesRendererJS.
//!
//! What one update does (`Streaming::update`, called each frame):
//! 1. chooses the nodes the view wants and those drawn, if the view or the tree changed (`select`, `choose_drawn`);
//! 2. lets go of the contents past the budget (`keep_to_budget`);
//! 3. cancels the requests no longer wanted (`cancel_unwanted`);
//! 4. asks for the contents missing, the most wanted first (`plan_requests`).
//!
//! The engine calls it with the frame's view. The traversal runs only when the view or
//! the tree changed since the last one; the requests are planned every time, since a request waiting for its turn may
//! become due at a still view. The engine then takes what to do (`take_work`): contents to load, requests to cancel,
//! contents to let go. It tells back what happened: `loaded` (the content given to the tree, `SpatialTree::content`),
//! `failed`, `unload` (the engine's own memory budget). A content let go comes back in the work (`Work::released`), for
//! the engine to free once the frame no longer draws it.
//!
//! What streaming knows of a node is only what the tree and the view say: its key (opaque), its children, its error on
//! screen. It never knows what a tile, a level or a style is: the source's adapter does (`vector_tiles::source`,
//! `isard_map::ground::pyramid`).
//!
//! A node with nothing there (`missing`: a 404) is not asked again until the source changes, or until the node, unseen
//! for `PRUNE_AFTER_TRAVERSALS`, was removed from the tree and comes back in view; its nearest ancestor
//! that can load asked for in its place and standing in for good (MapLibre's `findLoadedParent`). A source asks for
//! fewer requests than `MAX_REQUESTS` with `max_requests`.
//!
//! What a source may ask besides the defaults is its `Policy`, each part off by default (the rasters set them all,
//! `isard_layers::xyz::tiles`):
//! - the loaded descendants of a node still loading stand in for it where they tile it whole, or where no ancestor is
//!   loaded (`replacing_levels`, `REPLACING_LEVELS` for the rasters: MapLibre's `_retainLoadedChildren`), its nearest
//!   loaded ancestor first otherwise, as Cesium; without it, those drawn before inside it
//!   stand in before its ancestor;
//! - a cap on the contents held (`max_contents`: a pool of fixed slots), the least recently drawn let go to make room,
//!   nothing more asked once every content is drawn (a grazing view keeps its nearest nodes);
//! - coarse nodes first (`cover_levels`, `COVER_LEVELS` for the rasters): where nothing loaded covers a node yet, its
//!   ancestor that many levels up is asked first, and a node waiting after a failure has its nearest ancestor that can
//!   load asked (3DTilesRendererJS loads shallow tiles first); the request of an
//!   ancestor of a wanted node is not cancelled (MapLibre retains a parent
//!   being loaded);
//! - requests halved for a while when the server asks for fewer (`throttle`, `throttled`);
//! - nodes kept besides the view's (`keep`: a flight's destination, the relief round a viewshed's observers): asked
//!   for after the view's, held, never drawn;
//! - in a flight to the nodes kept (`fly`), the levels flown through skipped (`skip_flown_levels`): only the covers,
//!   the wanted nodes too coarse to have one and the destination asked, as Cesium preloads a flight's destination;
//! - the nodes refined on the way to the wanted ones asked too, by the same priority (`ask_refined`, the 3D Tiles):
//!   their content stands in while their children load, as Cesium's base traversal loads each level it goes through;
//! - the children out of view of the nodes refined asked once every node of the view is (`siblings`, the 3D Tiles,
//!   while the engine's memory has room: `siblings_room`), so that turning the camera finds them ready
//!   (3DTilesRendererJS's `loadSiblings`);
//! - a budget of weight (`max_weight`: the splats of the 3D Tiles, the points of a point cloud): the nodes taken by
//!   priority, the most wanted first, each refined only while the weight of those selected before it and its own
//!   stay within it (Potree's `pointBudget`); past it, a node replacing its children is drawn as it is, one adding to
//!   its parent left out. A node's weight is its content's: told by its source when the node joins the tree
//!   (`Source::weight`: a point cloud's entry says its points), or once its content is loaded (`weigh`);
//! - requests a second at most (`requests_per_second`: a server that allows only so many, the Géoplateforme's ten),
//!   one at a time, evenly spaced: a second's worth at once and the next second's on top went past the server's limit
//!   (answered 429).
//!
//! A node's children may come with its content rather than from its source (`spatial::CHILDREN_IN_CONTENT`: a 3D
//! Tiles' external tileset, a subtree of implicit tiling): the node is asked as any other, its load giving its children
//! (`children_loaded`), then it is gone through whenever reached, as cesium-native loads an external tileset as the
//! content of its tile. Those children are never pruned: they would be downloaded again.
//!
//! A caller may also read the tree where it looks besides the view (`explore`: the ground a 3D Tiles tileset covers
//! under a vector tile, whatever the camera sees). It gives a region as a test on node keys, and how many nodes with
//! their children in their content may be read on the way down from a root. The walk goes from the roots through the
//! nodes meeting the region that have nothing to draw of their own (a tileset's file, a tile grouping others), their
//! children asked of the source or read: each node still to read is asked after the view's and the kept ones, never
//! drawn, never cancelled while explored. It ends at the first nodes with a content to draw, at the leaves and past the
//! levels read; `region_ends` gives those nodes once nothing on the way is left to read. Several regions at once are
//! one test meeting any of them.
//!
//! What a source changed and a tree let go forget: `invalidate` (another source) forgets what the source said of each
//! node (missing, its failures and their pause) and asks every content again; `release_all` (the same source read
//! again from nothing after a mask changed, or a tree about to be replaced) lets go of every content and request but
//! keeps what the source said. Neither changes the requests a throttled server takes: that is the server's and the
//! link's pace, which another source on the same server shares; it grows back by one at each content loaded.
//!
//! How a content shows once there (its fade-in over what stood in) is the renderer's (`renderer::pages`), not streaming's.
//!
//! - `budgets`: the GPU memory the layers' tiles share and what is unloaded past it, how tiles load and show
//! - `quality`: what a map draws less of on a device that cannot keep up, and 'auto' stepping it down

pub mod budgets;
pub mod quality;

use crate::spatial::{CHILDREN_IN_CONTENT, CHILDREN_UNKNOWN, HAS_CONTENT, NO_NODE, Node, REFINE_ADD, SpatialTree};
use glam::{DMat4, DVec3, DVec4};
use std::collections::BinaryHeap;

/// How much under the refinement threshold a node split by the last traversal must measure before it is whole again
/// (its children go back to it under `max_error / HYSTERESIS`): a camera resting near the size where a node splits does
/// not make its level go back and forth from frame to frame. Larger, a level is let go later; the value was not measured
pub const HYSTERESIS: f64 = 1.15;
/// Most nodes a traversal selects: past it, the nodes left are drawn as they are, not refined (a tilted view over the
/// horizon). It bounds a frame's draws against the detail of such a view; the value was not measured
pub const MAX_SELECTED: usize = 400;
/// While the view moves, a node is asked for once it has been wanted this long (ms): the tiles a pan or a flight only
/// passes over are never downloaded. At a still view, a node is asked for at once. isard's own rule: Cesium's
/// `foveatedTimeDelay` (0.2 s) defers the tiles off the screen's center until the camera has stopped that long, only the
/// additive ones unless it skips levels of detail (`isPriorityDeferred`)
pub const REQUEST_AFTER_MS: f64 = 200.0;
/// A request no longer wanted is cancelled once it has stayed unwanted this long (ms): a node at the edge of the view,
/// wanted and unwanted from frame to frame, keeps its download. Longer, downloads out of view hold the
/// others back; the value was not measured
pub const CANCEL_AFTER_MS: f64 = 250.0;
/// Requests in flight at most: the others wait for a turn, in the order of the view's wants. Cesium's
/// `RequestScheduler.maximumRequests` (50); 64 keeps a tilted city view's first tiles all asked at once
pub const MAX_REQUESTS: usize = 64;
/// The first requests in the view's order are urgent (the screen center's): the host asks for them first. More
/// of them, and none comes before the others; the value was not measured
pub const URGENT_REQUESTS: usize = 4;
/// The pause before a node that failed is asked again (ms), doubled at each failure in a row up to `RETRY_MAX_MS`. A
/// vector tile's download already asks an
/// error status again twice (`isard-layers`' `xyz::download`) before the tile fails
pub const RETRY_FIRST_MS: f64 = 1_000.0;
/// The longest pause before a node that failed is asked again (ms)
pub const RETRY_MAX_MS: f64 = 30_000.0;

/// The pause before what has failed `failures` times before, and again now, is asked again (ms)
#[must_use]
pub fn retry_pause(failures: u32) -> f64 {
    (RETRY_FIRST_MS * 2f64.powi(failures.min(16) as i32)).min(RETRY_MAX_MS)
}

/// Levels under a node still loading searched for loaded descendants to stand in for it (MapLibre's
/// `_retainLoadedChildren`), for a source that asks for it (`Policy::replacing_levels`). Three levels are up to
/// 64 tiles in place of one: deeper, more tiles to draw for a gap already covered
pub const REPLACING_LEVELS: u32 = 3;
/// Levels up from a node nothing covers yet to the coarse node asked first, for a source that asks for it
/// (`Policy::cover_levels`): it arrives fast and covers the area while the fine nodes load. Two levels up,
/// one tile stands for 16; the value was not measured
pub const COVER_LEVELS: u32 = 2;
/// How long a source asked for fewer requests (429, 503: `throttled`) asks for none (ms), before
/// it tries half as many
pub const THROTTLE_PAUSE_MS: f64 = 1000.0;
/// Requests in flight a throttled source keeps at least
pub const THROTTLED_REQUESTS: usize = 2;
/// Siblings out of view asked at most at once, for a source that asks for them (`Policy::siblings`): the bandwidth
/// stays for what is on screen; the value was not measured
pub const SIBLINGS: usize = 4;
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

    /// The weight of node `key`'s content (`Policy::max_weight`) when its source knows it before the content loads (a
    /// point cloud's entry says its points); 0 when it is told once loaded (`Streaming::weigh`)
    fn weight(&self, _key: u64) -> usize {
        0
    }
}

/// How a view sees the nodes of a tree
pub trait View {
    /// How node `node` of `tree` appears in the view; None when it is out of view
    fn measure<C>(&self, tree: &SpatialTree<C>, node: u32) -> Option<Measure>;

    /// Whether node `node`, not to be asked yet though it may be in view, keeps the content it would replace drawn
    fn waits<C>(&self, _tree: &SpatialTree<C>, _node: u32) -> bool {
        false
    }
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

/// What a source asks of its streaming besides the defaults (the module's doc), each part off in `Policy::default()`:
/// the vector tiles keep it so, the rasters set it all
#[derive(Clone, Copy, Debug, PartialEq)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "independent parts of a source's policy, not a state machine"
)]
pub struct Policy {
    /// Contents held at most, those asked for counted (a pool of fixed slots); `usize::MAX`: no cap. A node's refresh
    /// (its content out of date, `invalidate`) needs no room: its new content takes its old one's place
    pub max_contents: usize,
    /// Levels up from a node nothing covers yet to the coarse node asked first (`COVER_LEVELS`); 0: none
    pub cover_levels: u32,
    /// Levels under a node still loading searched for loaded descendants to stand in for it where they tile it whole
    /// or where no ancestor is loaded, its nearest loaded ancestor first otherwise (`REPLACING_LEVELS`); 0: none, the
    /// nodes drawn before inside it stand in before its ancestor
    pub replacing_levels: u32,
    /// The requests follow the server's pace (`throttled`); false: a throttled request only fails
    pub throttle: bool,
    /// Nodes may be kept besides the view's (`keep`); false: `keep` keeps none
    pub keep: bool,
    /// While the view flies to the nodes kept (`fly`), only the covers, the wanted nodes too coarse to have one and
    /// the destination are asked: the levels flown through are skipped (Cesium's skip LOD); false: asked as at any move
    pub skip_flown_levels: bool,
    /// The nodes refined on the way to the wanted ones are asked too, in the same order (their content stands in while
    /// their children load); false: only the wanted ones
    pub ask_refined: bool,
    /// Siblings out of view of the nodes refined asked at most at once, once every node of the view is (`SIBLINGS`);
    /// 0: none
    pub siblings: usize,
    /// The weight of the nodes selected at most (`weigh`), taken by priority; `usize::MAX`: no budget (the traversal
    /// goes depth first)
    pub max_weight: usize,
    /// Requests a second at most, evenly spaced (the point clouds of the Géoplateforme, which allows ten); infinite: no
    /// limit
    pub requests_per_second: f64,
}

impl Default for Policy {
    fn default() -> Self {
        Self {
            max_contents: usize::MAX,
            cover_levels: 0,
            replacing_levels: 0,
            throttle: false,
            keep: false,
            skip_flown_levels: false,
            ask_refined: false,
            siblings: 0,
            max_weight: usize::MAX,
            requests_per_second: f64::INFINITY,
        }
    }
}

/// Where a node's content is, as streaming follows it
#[derive(Clone, Copy, Debug)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "a node's states, independent of each other, each read by its name"
)]
struct NodeState {
    /// The bytes of its content (on the GPU), while the tree holds one
    bytes: usize,
    /// The weight of its content (`weigh`), 0 until told
    weight: usize,
    /// What it holds is out of date (`invalidate`): still drawn, asked for again
    stale: bool,
    /// When it was asked for (ms), None when no request is in flight
    requested: Option<f64>,
    /// Failures in a row, and when it may be asked again (ms)
    failures: u32,
    retry_at: f64,
    /// Its source has nothing there (`missing`): not asked again until the source changes (`invalidate`), or
    /// until its node was removed from the tree (`prune`) and comes back
    absent: bool,
    /// Kept besides the view (`keep`): held, never pruned
    kept: bool,
    /// Its children read for a region besides the view (`explore`): asked, never pruned
    explored: bool,
    /// Since when the view wants it (ms), None when the last traversal did not
    wanted_since: Option<f64>,
    /// Since when it is unwanted while asked for (ms)
    unwanted_since: Option<f64>,
    /// The last traversal split it (an ancestor of a node it selected): `HYSTERESIS` holds it split
    split: bool,
    /// The last traversal that found it in view, the last that selected it, and the last that wanted its content
    /// besides (refined on the way, `Policy::ask_refined`, or a sibling out of view, `Policy::siblings`)
    visited: u64,
    selected: u64,
    asked_besides: u64,
    /// The last update that drew it
    drawn: u64,
    /// The last update where it was wanted but not ready, and where something drawn inside it stood in
    waiting: u64,
    covered: u64,
    /// The last update where it was on the way from a node still loading down to a node standing inside it, and
    /// where it stood inside one (`stand_inside`)
    path: u64,
    stands: u64,
    /// The last update where it was an ancestor of a wanted node: its request is not cancelled (with `cover_levels`)
    awaited: u64,
}

impl Default for NodeState {
    fn default() -> Self {
        Self {
            bytes: 0,
            weight: 0,
            stale: false,
            requested: None,
            failures: 0,
            retry_at: f64::NEG_INFINITY,
            absent: false,
            kept: false,
            explored: false,
            wanted_since: None,
            unwanted_since: None,
            split: false,
            visited: 0,
            selected: 0,
            asked_besides: 0,
            drawn: 0,
            waiting: 0,
            covered: 0,
            path: 0,
            stands: 0,
            awaited: 0,
        }
    }
}

impl NodeState {
    /// Whether traversal `traversal` wanted it (selected, or its content asked besides), or it is kept or explored
    fn wanted_by(&self, traversal: u64) -> bool {
        self.selected == traversal || self.asked_besides == traversal || self.kept || self.explored
    }

    /// Not asked for before a pause from `now` (ms), doubled at each failure in a row
    fn pause(&mut self, now: f64) {
        self.retry_at = now + retry_pause(self.failures);
        self.failures += 1;
    }
}

/// The tree of a layer's source, its nodes' contents (`C`) and their state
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
    /// Bytes of the contents held but not drawn that are kept (a view coming back finds them), the least recently
    /// drawn let go past it
    pub kept_bytes: usize,
    /// Requests in flight at most (`MAX_REQUESTS` by default)
    pub max_requests: usize,
    /// How much under `max_error` a node split by the last traversal must measure before it is whole again
    /// (`HYSTERESIS` by default, the tiles'); 1: none, as Cesium and 3DTilesRendererJS refine 3D Tiles
    pub hysteresis: f64,
    /// The engine's memory has room for contents never drawn: the siblings out of view may be asked
    /// (`Policy::siblings`)
    pub siblings_room: bool,
    /// What the source asks besides the defaults
    pub policy: Policy,
    /// Contents held, and their bytes
    contents: usize,
    bytes: usize,
    /// The nodes kept besides the view's (`keep`), and the coarse ones asked to stand in (`cover_levels`, a missing
    /// node's ancestor), wanted while they are
    kept: Vec<u32>,
    covers: Vec<u32>,
    /// The nodes whose children `explore` reads, wanted while they are
    explored: Vec<u32>,
    /// The view flies to the nodes kept (`fly`)
    flying: bool,
    /// Some node was found missing since the last `invalidate`: the covers are searched for it
    some_absent: bool,
    /// Requests in flight the server takes (halved at each `throttled`, one more at each content loaded), and until
    /// when it takes none (ms)
    throttle: Throttle,
    /// The requests the rate allows now (`Policy::requests_per_second`), counted at a time (ms)
    tokens: TokenBucket,
    /// The nodes the last traversal selected, the most wanted first
    wanted: Vec<u32>,
    /// The nodes it refined whose content is asked (`Policy::ask_refined`), the most wanted first; with them, the
    /// order the view's nodes are asked in (`wanted` merged by priority)
    refined: Vec<u32>,
    asks: Vec<u32>,
    /// The siblings out of view of the nodes it refined (`Policy::siblings`)
    siblings: Vec<u32>,
    /// The nodes drawn by the last update: the wanted ones loaded, and while some load, what stands in for them
    drawn: Vec<u32>,
    /// The nodes drawn in the place of a wanted node still loading, inside it, by that node (`tiling`)
    inside: Vec<(u32, u32)>,
    /// The nodes the last traversal split
    split: Vec<u32>,
    /// Requests in flight, and their nodes (some cancelled or answered since: checked when read)
    in_flight: usize,
    asked: Vec<u32>,
    /// The tree or a content changed since the last traversal
    changed: bool,
    /// The last update stopped asking at the most requests in flight
    capped: bool,
    /// A node failed or has nothing there since the last update, which gives its retry's time or asks for its ancestor
    unanswered: bool,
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
            max_requests: MAX_REQUESTS,
            hysteresis: HYSTERESIS,
            siblings_room: true,
            policy: Policy::default(),
            contents: 0,
            bytes: 0,
            kept: Vec::new(),
            covers: Vec::new(),
            explored: Vec::new(),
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

    /// The nodes to draw: the wanted ones loaded, and while some load, the nodes drawn before over their ground, or
    /// their nearest loaded ancestor
    #[must_use]
    pub fn drawn(&self) -> &[u32] {
        &self.drawn
    }

    /// The nodes that tile the view without overlapping: each wanted node with a content, or while it loads, the nodes
    /// drawn in its place inside it (`drawn`). A node with neither is there itself: its nearest ancestor drawn stands
    /// in over it
    pub fn tiling(&self) -> impl Iterator<Item = u32> + '_ {
        self.wanted
            .iter()
            .filter(|&&node| self.tree.has(node, HAS_CONTENT))
            .flat_map(|&node| {
                let first = self.inside.partition_point(|&(wanted, _)| wanted < node);
                let group = &self.inside[first..];
                let group = &group[..group.partition_point(|&(wanted, _)| wanted == node)];

                group
                    .is_empty()
                    .then_some(node)
                    .into_iter()
                    .chain(group.iter().map(|&(_, inside)| inside))
            })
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

    /// Whether a request for `node` is in flight: its content, once there, is kept (`loaded`)
    #[must_use]
    pub fn awaits(&self, node: u32) -> bool {
        self.state(node).is_some_and(|s| s.requested.is_some())
    }

    /// Whether the content of `node` may still come: not held, and its source did not say it has none (`missing`)
    #[must_use]
    pub fn may_come(&self, node: u32) -> bool {
        !self.holds(node) && self.state(node).is_some_and(|s| !s.absent)
    }

    /// Takes what the engine is asked to do since the last time
    pub fn take_work(&mut self) -> Work<C> {
        std::mem::take(&mut self.work)
    }

    /// Brings the tree to `view`: selects the nodes it wants (only if the view or the tree changed),
    /// the nodes drawn, the requests to make or cancel and the contents to let go (`take_work`). `now`: the time (ms).
    /// The time of the next update needed though nothing changes (a request becoming due, a retry, a cancel), None if
    /// none
    pub fn update<S: Source, V: View>(&mut self, source: &S, view: &V, motion: Motion, now: f64) -> Option<f64> {
        self.plant(source);
        self.capped = false;
        self.unanswered = false;
        // The nodes wanted and drawn change only with the view or the tree: a still view only plans its requests
        if motion.changed || self.changed {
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

        earliest(wake, self.plan_requests(motion.moving, now))
    }

    /// Whether the answers come since the last update call for another one: requests it held back at the most in flight
    /// may be asked now, or a node failed. A host that takes its answers after the update asks for a frame then, as no
    /// other answer may come to bring one
    #[must_use]
    pub fn needs_update(&self) -> bool {
        self.unanswered || (self.capped && self.in_flight < self.max_requests.min(self.throttle.limit))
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

        if self.tree.content(node).is_some() {
            self.bytes -= state.bytes;
        }
        self.bytes += bytes;
        state.bytes = bytes;
        state.stale = false;
        state.failures = 0;
        state.absent = false;
        self.in_flight -= 1;
        self.throttle.limit = self.throttle.limit.saturating_add(1);
        self.changed = true;
        match self.tree.set_content(node, content) {
            Some(old) => self.work.released.push(old),
            None => self.contents += 1,
        }

        Ok(())
    }

    /// The source has nothing for `node` (a 404): not asked again until the source changes (`invalidate`), nor
    /// while its node stays in the tree (`prune` removes those long unseen), its
    /// nearest ancestor that can load asked for in its place and standing in for good; an out of date content it held
    /// let go (it is not the source's any more)
    pub fn missing(&mut self, node: u32) {
        let Some(state) = self.nodes.get_mut(node as usize) else {
            return;
        };

        if state.requested.take().is_none() {
            return;
        }

        state.absent = true;
        state.failures = 0;
        self.some_absent = true;
        self.in_flight -= 1;
        self.changed = true;
        self.unanswered = true;
        if self.nodes[node as usize].stale {
            self.nodes[node as usize].stale = false;
            if let Some(content) = self.take(node) {
                self.release(node, content);
            }
        }
    }

    /// The content of `node` gave its children (`CHILDREN_IN_CONTENT`: an external tileset, a subtree, a hierarchy
    /// page), none if it has none: they join the tree, each weighed by `source` (`Source::weight`), the node has nothing
    /// to draw of its own and is gone through from now on. Ignored when no request waits for it (cancelled meanwhile)
    pub fn children_loaded<S: Source>(&mut self, node: u32, source: &S, children: &[Node]) {
        let Some(state) = self.nodes.get_mut(node as usize) else {
            return;
        };

        if state.requested.take().is_none() {
            return;
        }

        state.failures = 0;
        self.in_flight -= 1;
        self.throttle.limit = self.throttle.limit.saturating_add(1);
        self.changed = true;
        self.tree.add_children_from_content(node, children);
        self.nodes.resize(self.tree.len(), NodeState::default());
        for child in self.tree.children(node) {
            self.nodes[child as usize].weight = source.weight(self.tree.key(child));
        }
    }

    /// The weight of `node`'s content (its splats, its points), counted against `Policy::max_weight` from the next
    /// traversal: told before its content is `loaded`
    pub fn weigh(&mut self, node: u32, weight: usize) {
        if let Some(state) = self.nodes.get_mut(node as usize) {
            state.weight = weight;
        }
    }

    /// The server of `node`'s content asked for fewer requests (429, 503) at `now` (ms): the node failed
    /// (`failed`); with `Policy::throttle`, the source's requests in flight halved (`THROTTLED_REQUESTS` at least) and
    /// none asked for `THROTTLE_PAUSE_MS`. The refusals that arrive during the pause answer requests sent before it:
    /// they halve nothing more. One more request is allowed at each content loaded after, so that the limit doubles in
    /// a round trip until the server refuses again
    pub fn throttled(&mut self, node: u32, now: f64) {
        let in_flight = self.in_flight;

        self.failed(node, now);
        if !self.policy.throttle {
            return;
        }

        if now >= self.throttle.paused_until {
            self.throttle = Throttle {
                limit: (self.throttle.limit.min(in_flight) / 2).max(THROTTLED_REQUESTS),
                paused_until: now + THROTTLE_PAUSE_MS,
            };
        }
    }

    /// Keeps the `count` nodes `view` selects most wanted besides the view's own (no view, or without `Policy::keep`:
    /// none): asked for after them, held, never drawn. A flight's destination loaded ahead, the relief round a
    /// viewshed's observers. Called when they change, not every frame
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

        // The most wanted first, as the view's own (`select`), those refined on the way among them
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

    /// Whether the view flies to the nodes kept (a camera flight to its destination): with
    /// `Policy::skip_flown_levels`, the levels it flies through are not asked
    pub fn fly(&mut self, flying: bool) {
        self.flying = flying;
    }

    /// The nodes kept besides the view's (`keep`)
    #[must_use]
    pub fn kept(&self) -> &[u32] {
        &self.kept
    }

    /// Reads the tree where the caller looks besides the view (the module's doc): from the roots, through the nodes
    /// whose key `meets` takes and that have nothing to draw of their own, their children asked of `source`, and each
    /// node whose children come with its content asked for after the view's and the kept ones; `levels` such nodes
    /// read at most on the way down from a root, the root's own included. Called at each update while the caller
    /// looks (the tree grows as the contents read arrive), with a test meeting nothing once it no longer does
    pub fn explore<S: Source>(&mut self, source: &S, meets: impl Fn(u64) -> bool, levels: u32) {
        for &node in &self.explored {
            let state = &mut self.nodes[node as usize];

            state.explored = false;
            if !state.wanted_by(self.traversals) {
                state.wanted_since = None;
            }
        }
        self.explored.clear();
        self.plant(source);

        let mut next: Vec<(u32, u32)> = self.tree.roots().map(|root| (root, 0)).collect();
        let mut children = Vec::new();

        while let Some((node, read)) = next.pop() {
            if !meets(self.tree.key(node)) {
                continue;
            }

            let mut step = self.region_step(node, read, levels);

            // Children computed by the source: asked now, then gone through
            if step == RegionStep::ToRead && !self.tree.has(node, CHILDREN_IN_CONTENT) {
                children.clear();
                source.children(self.tree.key(node), &mut children);
                self.add_children(source, node, &children);
                step = self.region_step(node, read, levels);
            }

            match step {
                RegionStep::Ends => {}
                RegionStep::ToRead => {
                    let state = &mut self.nodes[node as usize];

                    state.explored = true;
                    state.wanted_since.get_or_insert(f64::NEG_INFINITY);
                    self.explored.push(node);
                }
                RegionStep::Through => {
                    let read = read + u32::from(self.tree.has(node, CHILDREN_IN_CONTENT));

                    next.extend(self.tree.children(node).map(|child| (child, read)));
                }
            }
        }
    }

    /// The nodes where the walk of `explore` with `meets` and `levels` ends: the first nodes with a content to draw,
    /// the leaves, the nodes past the levels read, and a node whose content could not be read (missing, or failed
    /// last time); None while a node on the way is still to read
    #[must_use]
    pub fn region_ends(&self, meets: impl Fn(u64) -> bool, levels: u32) -> Option<Vec<u32>> {
        let mut ends = Vec::new();
        let mut next: Vec<(u32, u32)> = self.tree.roots().map(|root| (root, 0)).collect();

        while let Some((node, read)) = next.pop() {
            if !meets(self.tree.key(node)) {
                continue;
            }

            match self.region_step(node, read, levels) {
                RegionStep::Ends => ends.push(node),
                RegionStep::ToRead => {
                    let state = &self.nodes[node as usize];
                    let unreadable = self.tree.has(node, CHILDREN_IN_CONTENT) && (state.absent || state.failures > 0);

                    if !unreadable {
                        return None;
                    }
                    ends.push(node);
                }
                RegionStep::Through => {
                    let read = read + u32::from(self.tree.has(node, CHILDREN_IN_CONTENT));

                    next.extend(self.tree.children(node).map(|child| (child, read)));
                }
            }
        }

        Some(ends)
    }

    /// What the walk of a region does at `node`, under `read` nodes whose children came with their content, `levels` at
    /// most (`explore`)
    fn region_step(&self, node: u32, read: u32, levels: u32) -> RegionStep {
        let unknown = self.tree.has(node, CHILDREN_UNKNOWN);

        if self.tree.has(node, CHILDREN_IN_CONTENT) {
            if read >= levels {
                RegionStep::Ends
            } else if unknown {
                RegionStep::ToRead
            } else if self.tree.children(node).is_empty() {
                RegionStep::Ends
            } else {
                RegionStep::Through
            }
        } else if self.tree.has(node, HAS_CONTENT) {
            RegionStep::Ends
        } else if unknown {
            RegionStep::ToRead
        } else if self.tree.children(node).is_empty() {
            RegionStep::Ends
        } else {
            RegionStep::Through
        }
    }

    /// Counts of the tree's nodes at `now` (ms), for diagnostics: one pass over them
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

        state.pause(now);
        self.in_flight -= 1;
        self.changed = true;
        self.unanswered = true;
    }

    /// The content `node` holds could not be brought up to date at `now` (ms): out of date, it stays drawn until the
    /// one asked for after a pause (`failed`'s) is there. Nothing without a content or while a request is in flight,
    /// whose content replaces it anyway
    pub fn update_failed(&mut self, node: u32, now: f64) {
        if self.tree.content(node).is_none() || self.awaits(node) {
            return;
        }

        let state = &mut self.nodes[node as usize];

        state.stale = true;
        state.pause(now);
        self.changed = true;
        self.unanswered = true;
    }

    /// Lets go of the content of `node` for the engine's own memory budget: asked again when wanted
    pub fn unload(&mut self, node: u32) {
        if let Some(content) = self.take(node) {
            self.nodes[node as usize].stale = false;
            self.release(node, content);
            self.changed = true;
        }
    }

    /// Every content is out of date (a source changed: the tiles cut again): those drawn stay until their new content
    /// is there, those kept not drawn are let go, the requests in flight cancelled and made again; what the
    /// source said of each node forgotten (missing, its failures and their pause). The throttle stays (the module's
    /// doc)
    pub fn invalidate(&mut self) {
        self.unload_kept();
        for node in 0..self.nodes.len() as u32 {
            let state = &mut self.nodes[node as usize];

            if self.tree.content(node).is_some() {
                state.stale = true;
            }
            state.absent = false;
            state.failures = 0;
            state.retry_at = f64::NEG_INFINITY;
            if state.requested.take().is_some() {
                self.in_flight -= 1;
                self.work.cancel.push(node);
            }
        }
        self.some_absent = false;
        self.changed = true;
    }

    /// Lets go of everything (the same source read again from nothing, or the tree about to be replaced): every
    /// request cancelled, every content let go, asked again when wanted. What the source said of each node stays
    /// (missing, its failures and their pause), and the throttle (the module's doc)
    pub fn release_all(&mut self) {
        for node in 0..self.nodes.len() as u32 {
            let state = &mut self.nodes[node as usize];

            state.stale = false;
            if state.requested.take().is_some() {
                self.work.cancel.push(node);
            }
            if let Some(content) = self.take(node) {
                self.release(node, content);
            }
        }
        self.in_flight = 0;
        self.asked.clear();
        self.drawn.clear();
        self.inside.clear();
        self.changed = true;
    }

    /// Lets go of the contents held but not drawn (a style changed: they would come back with the old one)
    pub fn unload_kept(&mut self) {
        for node in 0..self.nodes.len() as u32 {
            if self.nodes[node as usize].drawn < self.updates
                && let Some(content) = self.take(node)
            {
                self.nodes[node as usize].stale = false;
                self.release(node, content);
            }
        }
        self.changed = true;
    }

    /// The tree's roots from `source`, the first time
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

    /// Adds the children of `node` its source computed, each weighed by it (`Source::weight`)
    fn add_children<S: Source>(&mut self, source: &S, node: u32, children: &[Node]) {
        self.tree.add_children(node, children);
        self.nodes.resize(self.tree.len(), NodeState::default());
        for child in self.tree.children(node) {
            self.nodes[child as usize].weight = source.weight(self.tree.key(child));
        }
    }

    /// Takes `node`'s content from the tree, counted
    fn take(&mut self, node: u32) -> Option<C> {
        let content = self.tree.take_content(node);

        if content.is_some() {
            self.contents -= 1;
            self.bytes -= std::mem::take(&mut self.nodes[node as usize].bytes);
        }

        content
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

    /// Selects the nodes `view` wants (`traverse`, held split by the hysteresis), by priority. Marks the nodes split for
    /// the next traversal and when each selected node became wanted
    fn select<S: Source, V: View>(&mut self, source: &S, view: &V, now: f64) {
        let Traversal {
            mut selected,
            mut refined,
            siblings,
        } = self.traverse(source, view, true);

        selected.sort_by(|a, b| a.1.total_cmp(&b.1));
        refined.sort_by(|a, b| a.1.total_cmp(&b.1));

        let before = [
            std::mem::take(&mut self.wanted),
            std::mem::take(&mut self.refined),
            std::mem::take(&mut self.siblings),
        ];

        self.wanted.extend(selected.iter().map(|&(node, _)| node));
        self.refined.extend(refined.iter().map(|&(node, _)| node));
        self.siblings = siblings;
        for &node in &self.wanted {
            self.nodes[node as usize].selected = self.traversals;
        }
        for &node in self.refined.iter().chain(&self.siblings) {
            self.nodes[node as usize].asked_besides = self.traversals;
        }
        for &node in self.wanted.iter().chain(&self.refined).chain(&self.siblings) {
            let state = &mut self.nodes[node as usize];

            state.wanted_since.get_or_insert(now);
            state.unwanted_since = None;
        }
        // Those that left the selection are no longer wanted
        for node in before.into_iter().flatten() {
            let state = &mut self.nodes[node as usize];

            if !state.wanted_by(self.traversals) {
                state.wanted_since = None;
            }
        }
        // The order the view's nodes are asked in: those refined on the way among the wanted ones, by priority
        self.asks.clear();
        if !refined.is_empty() {
            let (mut w, mut r) = (0, 0);

            while w < selected.len() || r < refined.len() {
                if w == selected.len() || (r < refined.len() && refined[r].1 < selected[w].1) {
                    self.asks.push(refined[r].0);
                    r += 1;
                } else {
                    self.asks.push(selected[w].0);
                    w += 1;
                }
            }
        }
        self.mark_split();
    }

    /// The nodes `view` selects, from the roots, with their priority: a node is refined while its error on screen is
    /// past `max_error` (past `max_error / self.hysteresis` if the last traversal split it, with `hysteresis`) and it
    /// has children, its children created by `source` the first time (or read from its content: then it is always gone
    /// through); the others are selected. Depth first, or the most wanted first with a budget of weight
    /// (`Policy::max_weight`). With them, the nodes refined whose content is asked (`Policy::ask_refined`) and the
    /// siblings out of view (`Policy::siblings`)
    fn traverse<S: Source, V: View>(&mut self, source: &S, view: &V, hysteresis: bool) -> Traversal {
        let mut found = Traversal {
            selected: Vec::with_capacity(self.wanted.len()),
            refined: Vec::new(),
            siblings: Vec::new(),
        };
        let mut next = Next::new(self.policy.max_weight < usize::MAX);
        let mut children = Vec::new();
        // The weight of the nodes selected so far (`Policy::max_weight`)
        let mut weight = 0usize;

        for root in self.tree.roots() {
            next.push(root, view.measure(&self.tree, root));
        }

        while let Some((node, measure)) = next.pop() {
            let Some(measure) = measure else {
                continue;
            };
            let state = &mut self.nodes[node as usize];

            state.visited = self.traversals;
            let margin = if hysteresis && state.split {
                1.0 / self.hysteresis
            } else {
                1.0
            };
            let coarse = measure.error > self.max_error * margin;
            // Its children read from its content: gone through once they are there
            let through = self.tree.has(node, CHILDREN_IN_CONTENT);

            if coarse && !through && self.tree.has(node, CHILDREN_UNKNOWN) {
                children.clear();
                source.children(self.tree.key(node), &mut children);
                self.add_children(source, node, &children);
            }

            let node_weight = self.nodes[node as usize].weight;
            let within = weight.saturating_add(node_weight) <= self.policy.max_weight;
            let adds = self.tree.has(node, REFINE_ADD);

            // Past the budget, a node adding to its parent is left out with its descendants
            if !within && adds {
                continue;
            }

            // A content its children replace stays whole, for all of them, while one is not to be asked yet (as Cesium
            // does)
            let kept =
                coarse && !adds && !through && self.tree.has(node, HAS_CONTENT) && self.one_waits_under(node, view);
            let refine = (coarse || through) && within && !kept && !self.tree.children(node).is_empty();

            if refine && found.selected.len() + next.len() < MAX_SELECTED {
                if adds {
                    // Its own content drawn with its children's
                    found.selected.push((node, measure.priority));
                    weight += node_weight;
                } else if self.policy.ask_refined && self.tree.has(node, HAS_CONTENT) && !self.holds(node) {
                    found.refined.push((node, measure.priority));
                }
                self.push_children(node, view, &mut next, &mut found.siblings);
            } else {
                found.selected.push((node, measure.priority));
                weight += node_weight;
            }
        }

        found
    }

    /// Whether one of the nodes that would replace the content of `node` waits (`View::waits`): one of its children, or
    /// of those under a child that draws nothing itself (a group of tiles, an external tileset)
    fn one_waits_under<V: View>(&self, node: u32, view: &V) -> bool {
        self.tree.children(node).any(|child| {
            let draws = self.tree.has(child, HAS_CONTENT) && !self.tree.has(child, CHILDREN_IN_CONTENT);

            view.waits(&self.tree, child) || (!draws && self.one_waits_under(child, view))
        })
    }

    /// Measures the children of `node`, refined, and adds them to the nodes to visit. A child of a node adding to its
    /// own content is left out where that content, seen from the child, already meets the error (as Cesium and
    /// 3DTilesRendererJS do); a child out of view of a node replaced by its children, its content to load, is a sibling
    /// (`Policy::siblings`)
    fn push_children<V: View>(&self, node: u32, view: &V, next: &mut Next, siblings: &mut Vec<u32>) {
        let adds = self.tree.has(node, REFINE_ADD);
        // Only under a node drawing a content of its own: not an external tileset's, whose root has its error
        let drawn = adds && self.tree.has(node, HAS_CONTENT) && !self.tree.has(node, CHILDREN_IN_CONTENT);

        for child in self.tree.children(node) {
            let measure = view.measure(&self.tree, child);

            match measure {
                None if !adds
                    && self.policy.siblings > 0
                    && self.tree.has(child, HAS_CONTENT)
                    && !self.holds(child)
                    && !view.waits(&self.tree, child) =>
                {
                    siblings.push(child);
                }
                Some(seen) if drawn && self.tree.error(child) > 0.0 => {
                    let parent = f64::from(self.tree.error(node)) / f64::from(self.tree.error(child));

                    if seen.error * parent <= self.max_error {
                        continue;
                    }
                }
                _ => {}
            }
            // One out of view is not visited: it takes no place among those drawn (`MAX_SELECTED`)
            if measure.is_some() {
                next.push(child, measure);
            }
        }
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
    /// out keeps the finer ones until it is there), else its loaded descendants down to `replacing_levels`, else its
    /// nearest loaded ancestor (a zoom in keeps the coarser one). With `replacing_levels` (the rasters), the loaded
    /// ancestor comes first, the finer ones drawn instead only where they tile the whole node (MapLibre's
    /// `_retainLoadedChildren`), or where no ancestor is loaded, the rest of the node tiled with its nodes there
    /// (`tiling`), as Cesium does; without it (the vector tiles), those drawn before stand
    /// in before the ancestor
    fn choose_drawn(&mut self) {
        let update = self.updates;
        let before = std::mem::take(&mut self.drawn);
        let replacing = self.policy.replacing_levels > 0;
        let mut waiting = Vec::new();

        self.inside.clear();

        for i in 0..self.wanted.len() {
            let node = self.wanted[i];

            if !self.ready(node) {
                self.nodes[node as usize].waiting = update;
                waiting.push(node);
            } else if self.tree.has(node, HAS_CONTENT) {
                self.draw(node, update);
            }
            self.await_ancestors(node, update);
        }

        // The nodes drawn before inside a node still loading
        for old in before {
            if !self.tree.is_live(old) || self.tree.content(old).is_none() {
                continue;
            }

            let mut ancestor = self.tree.parent(old);

            while ancestor != NO_NODE {
                if self.nodes[ancestor as usize].waiting == update {
                    self.nodes[ancestor as usize].covered = update;
                    if replacing {
                        self.stand_inside(old, ancestor, update);
                    } else {
                        self.draw(old, update);
                        self.inside.push((ancestor, old));
                    }
                    break;
                }
                ancestor = self.tree.parent(ancestor);
            }
        }

        // Elsewhere (or with `replacing_levels`, everywhere), its loaded descendants; the nearest loaded ancestor
        let mut found = Vec::new();
        let mut pieces = Vec::new();

        for node in waiting {
            let covered = self.nodes[node as usize].covered == update;

            if covered && !replacing {
                continue;
            }

            found.clear();
            self.loaded_descendants(node, self.policy.replacing_levels, &mut found);
            for &descendant in &found {
                self.stand_inside(descendant, node, update);
            }

            let mut ancestor = self.tree.parent(node);

            while ancestor != NO_NODE
                && (!self.tree.has(ancestor, HAS_CONTENT) || self.tree.content(ancestor).is_none())
            {
                ancestor = self.tree.parent(ancestor);
            }

            pieces.clear();
            let whole = (covered || !found.is_empty()) && self.tile_inside(node, node, update, &mut pieces);

            if ancestor != NO_NODE && !whole {
                self.draw(ancestor, update);
                continue;
            }
            for &(piece, stands) in &pieces {
                if stands {
                    self.draw(piece, update);
                }
                self.inside.push((node, piece));
            }
        }
        // By the node they stand in for, each one's in the order drawn
        self.inside.sort_by_key(|&(node, _)| node);
    }

    /// Marks the ancestors of `node`, a wanted one, as awaited: their requests in flight are not cancelled (with
    /// `cover_levels`), as MapLibre retains a parent being loaded
    fn await_ancestors(&mut self, node: u32, update: u64) {
        let mut ancestor = self.tree.parent(node);

        while ancestor != NO_NODE && self.nodes[ancestor as usize].awaited != update {
            self.nodes[ancestor as usize].awaited = update;
            ancestor = self.tree.parent(ancestor);
        }
    }

    /// Marks `descendant` as standing inside `waiting`, a node still loading, and the nodes on the way between
    fn stand_inside(&mut self, descendant: u32, waiting: u32, update: u64) {
        let mut node = descendant;

        self.nodes[descendant as usize].stands = update;
        while node != waiting {
            node = self.tree.parent(node);
            if node == NO_NODE || self.nodes[node as usize].path == update {
                return;
            }
            self.nodes[node as usize].path = update;
        }
    }

    /// Tiles `node`, inside `waiting` still loading, with the nodes standing inside it (`stand_inside`) and, where
    /// none is, the node of the tree there, into `pieces` (each with whether it stands); whether those standing tile
    /// it whole
    fn tile_inside(&self, waiting: u32, node: u32, update: u64, pieces: &mut Vec<(u32, bool)>) -> bool {
        let state = &self.nodes[node as usize];

        if node != waiting && state.stands == update {
            pieces.push((node, true));

            return true;
        }
        if state.path != update {
            pieces.push((node, false));

            return false;
        }

        let mut whole = true;

        for child in self.tree.children(node) {
            whole &= self.tile_inside(waiting, child, update, pieces);
        }

        whole
    }

    /// The descendants of `node` holding their content, `levels` deep at most, the shallowest in each branch, into `out`
    fn loaded_descendants(&self, node: u32, levels: u32, out: &mut Vec<u32>) {
        if levels == 0 {
            return;
        }

        for child in self.tree.children(node) {
            if self.tree.content(child).is_some() {
                out.push(child);
            } else {
                self.loaded_descendants(child, levels - 1, out);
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

    /// Cancels the requests unwanted for `CANCEL_AFTER_MS` at `now`, those of an ancestor of a wanted node aside
    /// (`cover_levels`); the time the next one is due
    fn cancel_unwanted(&mut self, now: f64) -> Option<f64> {
        let mut wake = None;
        let mut asked = std::mem::take(&mut self.asked);
        let (covering, updates) = (self.policy.cover_levels > 0, self.updates);

        // Those no longer asked for (answered, failed, cancelled) leave the list
        asked.retain(|&node| {
            let state = &mut self.nodes[node as usize];

            if state.requested.is_none() {
                return false;
            }
            // An ancestor of a node still loading arrives to stand in (MapLibre's retained parent being loaded)
            if state.wanted_since.is_some() || (covering && state.awaited == updates) {
                state.unwanted_since = None;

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

    /// Asks for the nodes that need their content, the most wanted first: the coarse nodes standing in (`covers`), the
    /// wanted ones (`ask_wanted`), those kept (`keep`), those explored (`explore`), then the siblings out of view
    /// (`ask_siblings`). It stops when nothing more can be asked: `max_requests` in flight (fewer while the server
    /// throttles), or `max_contents` held and asked, the least recently drawn let go to make room. The time the next
    /// one waiting is due
    fn plan_requests(&mut self, moving: bool, now: f64) -> Option<f64> {
        self.plan_covers(now);
        if now < self.throttle.paused_until {
            return Some(self.throttle.paused_until);
        }

        let mut plan = Plan {
            limit: self.max_requests.min(self.throttle.limit),
            wake: None,
            refreshing: None,
            room: None,
        };
        // In a flight, the levels flown through are skipped: the covers and the destination load
        let flying = self.flying && self.policy.skip_flown_levels && !self.kept.is_empty();
        // Each list read by index: asking changes none of them
        let room_left = (0..self.covers.len()).all(|i| self.ask(self.covers[i], Asking::URGENT, now, &mut plan))
            && self.ask_wanted(flying, moving, now, &mut plan)
            && (0..self.kept.len()).all(|i| self.ask(self.kept[i], Asking::IN_TURN, now, &mut plan))
            && (0..self.explored.len()).all(|i| self.ask(self.explored[i], Asking::IN_TURN, now, &mut plan));

        // The siblings once every node of the view is asked (none waits for its turn), not in a flight
        if room_left && !flying && plan.wake.is_none() {
            self.ask_siblings(now, &mut plan);
        }

        plan.wake
    }

    /// Asks for the wanted nodes in the view's order, those refined on the way among them (`Policy::ask_refined`):
    /// while the view moves, once wanted for `REQUEST_AFTER_MS`; `flying`, only those nothing covers and too coarse to
    /// have a cover. False when nothing more can be asked
    fn ask_wanted(&mut self, flying: bool, moving: bool, now: f64, plan: &mut Plan) -> bool {
        let refined_too = !self.asks.is_empty();
        let count = if refined_too {
            self.asks.len()
        } else {
            self.wanted.len()
        };

        for rank in 0..count {
            let node = if refined_too {
                self.asks[rank]
            } else {
                self.wanted[rank]
            };

            if flying && (self.covered(node) || self.ancestor_up(node, self.policy.cover_levels, now).is_some()) {
                continue;
            }

            let asking = Asking {
                urgent: rank < URGENT_REQUESTS || flying,
                delayed: moving && !flying,
            };

            if !self.ask(node, asking, now, plan) {
                return false;
            }
        }

        true
    }

    /// Asks for the siblings out of view, `Policy::siblings` in flight at most, while the engine's memory has room
    fn ask_siblings(&mut self, now: f64, plan: &mut Plan) {
        if self.policy.siblings == 0 || !self.siblings_room {
            return;
        }

        let mut in_flight = self
            .siblings
            .iter()
            .filter(|&&node| self.nodes[node as usize].requested.is_some())
            .count();

        for i in 0..self.siblings.len() {
            let node = self.siblings[i];

            if in_flight >= self.policy.siblings {
                return;
            }
            if !self.wants_content(node) {
                continue;
            }
            if !self.ask(node, Asking::IN_TURN, now, plan) {
                return;
            }
            in_flight += usize::from(self.nodes[node as usize].requested.is_some());
        }
    }

    /// Asks for `node` if it needs its content and its time has come, room made for it within `max_contents`; false
    /// when nothing more can be asked by this plan (the requests or the contents at their most)
    fn ask(&mut self, node: u32, asking: Asking, now: f64, plan: &mut Plan) -> bool {
        if self.in_flight >= plan.limit {
            self.capped = true;
            return false;
        }
        if !self.wants_content(node) {
            return true;
        }

        let state = &self.nodes[node as usize];
        let due = if asking.delayed {
            state.wanted_since.map_or(now, |since| since + REQUEST_AFTER_MS)
        } else {
            now
        }
        .max(state.retry_at);

        if due > now {
            plan.wake = earliest(plan.wake, Some(due));
            return true;
        }

        if let Err(next) = self.take_token(now) {
            plan.wake = earliest(plan.wake, Some(next));
            return false;
        }

        // A refresh of an out of date content takes its place: it needs no room
        if self.tree.content(node).is_some() {
            if let Some(refreshing) = plan.refreshing.as_mut() {
                *refreshing += 1;
            }
        } else if self.full(plan) && !self.make_room(&mut plan.room) {
            return false;
        }

        self.nodes[node as usize].requested = Some(now);
        self.in_flight += 1;
        self.asked.push(node);
        self.work.load.push(Load {
            node,
            key: self.tree.key(node),
            urgent: asking.urgent,
        });

        true
    }

    /// Takes a request's token at `now` (ms) when the rate allows one (`Policy::requests_per_second`, one token held at
    /// most, so that no second holds more than the rate and one); else when the next one is there (ms)
    fn take_token(&mut self, now: f64) -> Result<(), f64> {
        let rate = self.policy.requests_per_second;

        if !rate.is_finite() {
            return Ok(());
        }

        let elapsed = (now - self.tokens.at).max(0.0) / 1000.0;
        let held = (self.tokens.held + elapsed * rate).min(1.0);

        self.tokens = TokenBucket { held, at: now };
        if held < 1.0 {
            return Err(now + (1.0 - held) / rate * 1000.0);
        }
        self.tokens.held -= 1.0;

        Ok(())
    }

    /// Whether the contents held and asked for, the refreshes aside, are at `max_contents`. The refreshes in flight
    /// counted the first time the contents reach it
    fn full(&self, plan: &mut Plan) -> bool {
        let used = self.contents + self.in_flight;

        if used < self.policy.max_contents {
            return false;
        }

        let refreshing = *plan.refreshing.get_or_insert_with(|| {
            self.asked
                .iter()
                .filter(|&&node| self.nodes[node as usize].requested.is_some() && self.tree.content(node).is_some())
                .count()
        });

        used - refreshing >= self.policy.max_contents
    }

    /// Whether `node` has a content to ask for now: one to load, not held (or out of date), not asked, not missing
    fn wants_content(&self, node: u32) -> bool {
        let state = &self.nodes[node as usize];

        self.tree.has(node, HAS_CONTENT)
            && !state.absent
            && state.requested.is_none()
            && (self.tree.content(node).is_none() || state.stale)
    }

    /// The coarse nodes to ask first, wanted while they are: for a wanted node missing (or with `cover_levels`, waiting
    /// after a failure), its nearest ancestor that can load; with `cover_levels`, where nothing loaded covers a wanted
    /// node yet, its ancestor `cover_levels` up. The covers of the last plan no longer needed are no longer wanted
    fn plan_covers(&mut self, now: f64) {
        for &node in &self.covers {
            let state = &mut self.nodes[node as usize];

            if !state.wanted_by(self.traversals) {
                state.wanted_since = None;
            }
        }
        self.covers.clear();
        // Without covers asked for nor a node missing (the vector tiles), nothing to search
        if self.policy.cover_levels == 0 && !self.some_absent {
            return;
        }

        for rank in 0..self.wanted.len() {
            let node = self.wanted[rank];

            if !self.tree.has(node, HAS_CONTENT) || self.tree.content(node).is_some() {
                continue;
            }

            let state = &self.nodes[node as usize];
            let failed = self.policy.cover_levels > 0 && state.retry_at > now;
            let cover = if state.absent || failed {
                self.loadable_ancestor(node, now)
            } else if self.policy.cover_levels > 0 && !self.covered(node) {
                self.ancestor_up(node, self.policy.cover_levels, now)
            } else {
                None
            };

            if let Some(cover) = cover
                && !self.covers.contains(&cover)
            {
                self.nodes[cover as usize].wanted_since.get_or_insert(now);
                self.nodes[cover as usize].unwanted_since = None;
                self.covers.push(cover);
            }
        }
    }

    /// Whether an ancestor of `node` holds its content
    fn covered(&self, node: u32) -> bool {
        let mut ancestor = self.tree.parent(node);

        while ancestor != NO_NODE {
            if self.tree.content(ancestor).is_some() {
                return true;
            }
            ancestor = self.tree.parent(ancestor);
        }

        false
    }

    /// The ancestor of `node` `levels` up, or the highest with content below that; None when it is `node` itself or
    /// it cannot be asked (missing, waiting after a failure)
    fn ancestor_up(&self, node: u32, levels: u32, now: f64) -> Option<u32> {
        let mut cover = node;

        for _ in 0..levels {
            let parent = self.tree.parent(cover);

            if parent == NO_NODE || !self.tree.has(parent, HAS_CONTENT) {
                break;
            }
            cover = parent;
        }

        let state = &self.nodes[cover as usize];

        (cover != node && !state.absent && state.retry_at <= now).then_some(cover)
    }

    /// The nearest ancestor of a node missing or failed that may stand in for it: the first with content not missing
    /// and not waiting after a failure; None if one holding its content comes first
    fn loadable_ancestor(&self, node: u32, now: f64) -> Option<u32> {
        let mut ancestor = self.tree.parent(node);

        while ancestor != NO_NODE && self.tree.has(ancestor, HAS_CONTENT) {
            let state = &self.nodes[ancestor as usize];

            if self.tree.content(ancestor).is_some() {
                return None;
            }
            if !state.absent && state.retry_at <= now {
                return Some(ancestor);
            }
            ancestor = self.tree.parent(ancestor);
        }

        None
    }

    /// Lets go of the least recently drawn content not drawn by this update, not kept and not being refreshed, for a
    /// request's room; false when every content is drawn. `room`: those contents, listed at the first call
    fn make_room(&mut self, room: &mut Option<Vec<(u64, u32)>>) -> bool {
        let updates = self.updates;
        let room = room.get_or_insert_with(|| {
            let mut list: Vec<(u64, u32)> = (0..self.nodes.len() as u32)
                .filter(|&node| {
                    let state = &self.nodes[node as usize];

                    state.drawn != updates
                        && !state.kept
                        && state.requested.is_none()
                        && self.tree.content(node).is_some()
                })
                .map(|node| (self.nodes[node as usize].drawn, node))
                .collect();

            list.sort_unstable_by(|a, b| b.cmp(a));
            list
        });
        let Some((_, node)) = room.pop() else {
            return false;
        };

        self.nodes[node as usize].stale = false;
        if let Some(content) = self.take(node) {
            self.release(node, content);
        }

        true
    }

    /// Lets go of the contents held but not drawn past `kept_bytes`, the least recently drawn first; those kept besides
    /// the view stay
    fn keep_to_budget(&mut self) {
        let mut kept: Vec<(u64, usize, u32)> = Vec::new();

        for (node, state) in self.nodes.iter().enumerate() {
            if state.drawn != self.updates && !state.kept && self.tree.content(node as u32).is_some() {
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
            if let Some(content) = self.take(node) {
                self.release(node, content);
            }
        }
    }

    /// Removes the children of the nodes unvisited for `PRUNE_AFTER_TRAVERSALS` whose children are leaves of the
    /// tree as it stands, holding nothing, asked for nothing and not kept: the tree shrinks from its leaves up, a
    /// level at each call
    fn prune(&mut self) {
        let Some(oldest) = self.traversals.checked_sub(PRUNE_AFTER_TRAVERSALS) else {
            return;
        };

        for node in 0..self.tree.len() as u32 {
            // Children read from a content stay: they would be downloaded again
            if !self.tree.is_live(node)
                || self.nodes[node as usize].visited > oldest
                || self.tree.has(node, CHILDREN_IN_CONTENT)
            {
                continue;
            }

            let children = self.tree.children(node);
            let empty = !children.is_empty()
                && children.clone().all(|child| {
                    let state = &self.nodes[child as usize];

                    self.tree.children(child).is_empty()
                        && self.tree.content(child).is_none()
                        && state.requested.is_none()
                        && !state.kept
                        && !state.explored
                        && !self.covers.contains(&child)
                });

            if empty {
                let nodes = &mut self.nodes;

                self.tree
                    .remove_children(node, &mut |removed, _| nodes[removed as usize] = NodeState::default());
            }
        }
    }
}

/// What a traversal found (`Streaming::traverse`)
struct Traversal {
    /// The nodes selected, with their priority
    selected: Vec<(u32, f64)>,
    /// The nodes refined whose content is asked (`Policy::ask_refined`), with their priority
    refined: Vec<(u32, f64)>,
    /// The siblings out of view of the nodes refined, their content to load (`Policy::siblings`)
    siblings: Vec<u32>,
}

/// What the walk of a region does at a node (`Streaming::explore`)
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum RegionStep {
    /// The walk ends there: a content to draw, a leaf, past the levels read
    Ends,
    /// Its children are still to read: from its source, or from its content
    ToRead,
    /// Its children are walked through
    Through,
}

/// The nodes a traversal is yet to visit, each with its measure (None: out of view): a stack, depth first, or the most
/// wanted first when a budget of weight makes the order matter (`Policy::max_weight`)
enum Next {
    Stack(Vec<(u32, Option<Measure>)>),
    Queue(BinaryHeap<Queued>),
}

impl Next {
    fn new(by_priority: bool) -> Self {
        if by_priority {
            Self::Queue(BinaryHeap::new())
        } else {
            Self::Stack(Vec::new())
        }
    }

    fn push(&mut self, node: u32, measure: Option<Measure>) {
        match self {
            Self::Stack(stack) => stack.push((node, measure)),
            // Out of view, nothing to visit
            Self::Queue(queue) => {
                if let Some(measure) = measure {
                    queue.push(Queued { node, measure });
                }
            }
        }
    }

    fn pop(&mut self) -> Option<(u32, Option<Measure>)> {
        match self {
            Self::Stack(stack) => stack.pop(),
            Self::Queue(queue) => queue.pop().map(|q| (q.node, Some(q.measure))),
        }
    }

    fn len(&self) -> usize {
        match self {
            Self::Stack(stack) => stack.len(),
            Self::Queue(queue) => queue.len(),
        }
    }
}

/// A node waiting in the queue of a traversal by priority: the most wanted (the lowest priority) on top
struct Queued {
    node: u32,
    measure: Measure,
}

impl Ord for Queued {
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        other.measure.priority.total_cmp(&self.measure.priority)
    }
}

impl PartialOrd for Queued {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}

impl PartialEq for Queued {
    fn eq(&self, other: &Self) -> bool {
        self.cmp(other).is_eq()
    }
}

impl Eq for Queued {}

/// How the view moves at an update (`Streaming::update`)
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Motion {
    /// The view is not the last update's: the nodes wanted and drawn are chosen again
    pub changed: bool,
    /// The view goes on moving: a node is asked for only once wanted for `REQUEST_AFTER_MS`
    pub moving: bool,
}

impl Motion {
    /// The last update's view
    pub const STILL: Self = Self {
        changed: false,
        moving: false,
    };
    /// Another view, at rest
    pub const ARRIVED: Self = Self {
        changed: true,
        moving: false,
    };
    /// Another view, still moving
    pub const MOVING: Self = Self {
        changed: true,
        moving: true,
    };
}

/// How a node is asked for (`Streaming::ask`)
#[derive(Clone, Copy)]
struct Asking {
    /// First among the requests
    urgent: bool,
    /// Only once wanted for `REQUEST_AFTER_MS`
    delayed: bool,
}

impl Asking {
    /// At once, first among the requests
    const URGENT: Self = Self {
        urgent: true,
        delayed: false,
    };
    /// At once, in its turn
    const IN_TURN: Self = Self {
        urgent: false,
        delayed: false,
    };
}

/// The pace a server that asked for fewer requests is kept to (`Streaming::throttled`)
#[derive(Clone, Debug)]
struct Throttle {
    /// Requests in flight at most
    limit: usize,
    /// No request before this time (ms)
    paused_until: f64,
}

/// The requests a second allowed, as a bucket holding one token at most (`Policy::requests_per_second`)
#[derive(Clone, Debug)]
struct TokenBucket {
    /// Tokens held at `at`, a request takes one
    held: f64,
    /// When they were counted (ms)
    at: f64,
}

/// A plan of requests under way (`Streaming::plan_requests`)
struct Plan {
    /// Requests in flight at most
    limit: usize,
    /// When the next request waiting is due
    wake: Option<f64>,
    /// Requests in flight refreshing a content held (they need no room), counted once the contents reach
    /// `max_contents`
    refreshing: Option<usize>,
    /// The contents that may be let go for room, the most recently drawn first (taken from the end), listed the
    /// first time one is needed
    room: Option<Vec<(u64, u32)>>,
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

/// The next update a layer's streaming needs though nothing changes (`Streaming::update`), and whether a frame was asked
/// for it
#[derive(Default)]
pub struct NextUpdate {
    due: Option<f64>,
    asked: Option<f64>,
}

impl NextUpdate {
    /// Keeps the `due` time (ms) of the next update, none if none is needed. The time to ask a frame for, once for
    /// each: none while the camera is `moving`, whose frames come anyway; the first one it is still asks for what was
    /// due meanwhile (a retry after a failure)
    pub fn set(&mut self, due: Option<f64>, moving: bool) -> Option<f64> {
        self.due = due;
        if moving {
            self.asked = None;

            return None;
        }
        if self.asked == due {
            return None;
        }
        self.asked = due;

        due
    }

    /// Whether another update is needed
    #[must_use]
    pub const fn is_needed(&self) -> bool {
        self.due.is_some()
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

    /// The tiles asked since the last work taken
    fn asked(streaming: &mut Streaming<()>) -> Vec<(u32, u32, u32)> {
        streaming.take_work().load.iter().map(|load| tile(load.key)).collect()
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
    fn a_retry_due_since_a_move_is_asked_for_once_the_camera_is_still() {
        let mut next = NextUpdate::default();

        assert_eq!(next.set(Some(1000.0), true), None, "the move's frames come anyway");
        assert!(next.is_needed());
        assert_eq!(next.set(Some(1000.0), false), Some(1000.0));
        assert_eq!(next.set(Some(1000.0), false), None, "asked for once");
        assert_eq!(next.set(Some(2000.0), false), Some(2000.0));
        assert_eq!(next.set(None, false), None);
        assert!(!next.is_needed());
    }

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

    #[test]
    fn the_children_out_of_view_take_no_place_among_the_nodes_drawn() {
        let mut s = streaming();
        // 380 tiles, fewer than are drawn at most, in the last corner ten levels down: at each level on the way, three
        // children are out of view
        let corner = ((1 << 10) - 1) * 32;
        let wanted = (0..19).flat_map(|x| (0..20).map(move |y| (15, corner + x, corner + y)));
        let view = Wants(wanted.collect());

        s.update(&Quadtree { deepest: 15 }, &view, Motion::ARRIVED, 0.0);

        let mut found = tiles(&s, s.wanted());

        found.sort_unstable();
        assert_eq!(found, view.0);
    }

    #[test]
    fn a_content_is_held_by_the_tree_and_comes_back_to_be_freed_once_let_go() {
        let mut s = Streaming::<&str>::new(DVec3::ZERO, 1.0, usize::MAX);
        let source = Quadtree { deepest: 4 };
        let view = Wants(vec![(2, 1, 1)]);

        s.update(&source, &view, Motion::ARRIVED, 0.0);

        let node = s.take_work().load[0].node;

        assert_eq!(s.loaded(node, "first", 10), Ok(()));
        assert_eq!(s.content(node), Some(&"first"));
        s.update(&source, &view, Motion::STILL, 0.5);
        assert_eq!(s.drawn(), [node]);

        // Cut again: the new content replaces the old one, released
        s.invalidate();
        s.update(&source, &view, Motion::STILL, 1.0);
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
        s.update(&source, &Wants(vec![(1, 0, 0)]), Motion::ARRIVED, 0.0);

        let parent = s.take_work().load[0].node;

        assert!(s.loaded(parent, (), 1).is_ok());

        let children = Wants(vec![(2, 0, 0), (2, 1, 0), (2, 0, 1), (2, 1, 1)]);

        s.update(&source, &children, Motion::ARRIVED, 1.0);
        assert_eq!(tiles(&s, s.drawn()), [(1, 0, 0)]);

        let loads = s.take_work().load;

        assert!(s.loaded(loads[0].node, (), 1).is_ok());
        s.update(&source, &children, Motion::STILL, 2.0);
        // One child there, the parent for the others
        assert_eq!(tiles(&s, s.drawn()), [(2, 0, 0), (1, 0, 0)]);
        for load in &loads[1..] {
            assert!(s.loaded(load.node, (), 1).is_ok());
        }
        s.update(&source, &children, Motion::STILL, 3.0);
        assert_eq!(tiles(&s, s.drawn()), children.0);

        // Zoom out again: the parent, kept, shown at once
        s.update(&source, &Wants(vec![(1, 0, 0)]), Motion::ARRIVED, 4.0);
        assert_eq!(tiles(&s, s.drawn()), [(1, 0, 0)]);
        assert_eq!(s.take_work().load, []);

        // Zoom out to a level never loaded: what is drawn inside it stays
        s.update(&source, &Wants(vec![(0, 0, 0)]), Motion::ARRIVED, 5.0);
        assert_eq!(tiles(&s, s.drawn()), [(1, 0, 0)]);
    }

    #[test]
    fn while_the_view_moves_a_tile_is_asked_for_once_wanted_long_enough_and_cancelled_once_left() {
        let mut s = streaming();
        let source = Quadtree { deepest: 4 };
        let here = Wants(vec![(3, 1, 1)]);
        let there = Wants(vec![(3, 5, 5)]);

        // Passed over: not asked yet
        assert_eq!(s.update(&source, &here, Motion::MOVING, 0.0), Some(REQUEST_AFTER_MS));
        assert_eq!(s.take_work().load, []);
        s.update(&source, &here, Motion::MOVING, REQUEST_AFTER_MS);
        assert_eq!(s.take_work().load.len(), 1);

        // Left: cancelled after its grace, not before
        let left = REQUEST_AFTER_MS + 10.0;

        assert_eq!(
            s.update(&source, &there, Motion::MOVING, left),
            Some(left + REQUEST_AFTER_MS)
        );
        assert_eq!(s.take_work().cancel, [0u32; 0]);
        s.update(
            &source,
            &there,
            Motion {
                changed: false,
                moving: true,
            },
            left + CANCEL_AFTER_MS,
        );
        assert_eq!(s.take_work().cancel.len(), 1);
        assert_eq!(s.in_flight(), 1);
    }

    #[test]
    fn answers_all_come_after_an_update_call_for_the_one_that_asks_the_rest() {
        let mut s = streaming();
        let source = Quadtree { deepest: 2 };
        let view = Wants(vec![(1, 0, 0), (1, 1, 0), (1, 1, 1)]);

        s.max_requests = 2;
        s.update(&source, &view, Motion::ARRIVED, 0.0);

        let asked = s.take_work().load;

        assert_eq!(asked.len(), 2);
        assert!(!s.needs_update(), "both still in flight");
        for load in asked {
            s.loaded(load.node, (), 1).expect("asked for");
        }
        assert!(s.needs_update(), "the third held back, nothing in flight");
        s.update(&source, &view, Motion::STILL, 16.0);

        let last = s.take_work().load[0].node;

        assert!(!s.needs_update());
        s.failed(last, 20.0);
        assert!(s.needs_update(), "its retry's time not given yet");
        s.update(&source, &view, Motion::STILL, 32.0);
        assert!(!s.needs_update());
    }

    #[test]
    fn a_failed_tile_is_asked_again_after_a_pause_doubled_at_each_failure() {
        let mut s = streaming();
        let source = Quadtree { deepest: 2 };
        let view = Wants(vec![(1, 1, 1)]);

        s.update(&source, &view, Motion::ARRIVED, 0.0);

        let node = s.take_work().load[0].node;

        s.failed(node, 100.0);
        assert_eq!(
            s.update(&source, &view, Motion::STILL, 101.0),
            Some(100.0 + RETRY_FIRST_MS)
        );
        assert_eq!(s.take_work().load, []);
        s.update(&source, &view, Motion::STILL, 100.0 + RETRY_FIRST_MS);
        assert_eq!(s.take_work().load.len(), 1);
        s.failed(node, 1000.0);
        assert_eq!(
            s.update(&source, &view, Motion::STILL, 1001.0),
            Some(1000.0 + 2.0 * RETRY_FIRST_MS)
        );

        // A content no request waits for: refused
        assert!(s.loaded(node, (), 1).is_err());
    }

    #[test]
    fn a_content_not_brought_up_to_date_stays_drawn_until_the_one_asked_after_a_pause() {
        let mut s = streaming();
        let source = Quadtree { deepest: 2 };
        let view = Wants(vec![(1, 1, 1)]);

        s.update(&source, &view, Motion::ARRIVED, 0.0);

        let node = s.take_work().load[0].node;

        s.loaded(node, (), 1).expect("awaited");
        s.update(&source, &view, Motion::STILL, 50.0);
        s.update_failed(node, 100.0);
        s.update(&source, &view, Motion::STILL, 101.0);
        assert_eq!(s.take_work().load, []);
        assert_eq!(s.drawn(), [node]);
        s.update(&source, &view, Motion::STILL, 100.0 + RETRY_FIRST_MS);
        assert_eq!(s.take_work().load.len(), 1);
        assert_eq!(s.drawn(), [node]);
    }

    #[test]
    fn contents_kept_out_of_view_are_let_go_past_the_budget_least_recently_drawn_first() {
        let mut s = Streaming::<()>::new(DVec3::ZERO, 1.0, 25);
        let source = Quadtree { deepest: 3 };
        // Each tile loaded in turn, what was let go meanwhile
        let load = |s: &mut Streaming<()>, wanted: (u32, u32, u32), now: f64| {
            s.update(&source, &Wants(vec![wanted]), Motion::ARRIVED, now);

            let work = s.take_work();

            for l in work.load {
                assert!(s.loaded(l.node, (), 10).is_ok());
            }
            s.update(&source, &Wants(vec![wanted]), Motion::STILL, now);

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
            s.update(&source, &Uniform(error), Motion::ARRIVED, 0.0);
            tile(s.tree().key(s.wanted()[0])).0
        };

        assert_eq!(level(1.05), 1);
        // Back under the threshold, not under it over the hysteresis: still split
        assert_eq!(level(0.95), 1);
        assert_eq!(level(0.85), 0);
        // Not split again under the threshold
        assert_eq!(level(0.95), 0);

        // Without hysteresis (the 3D Tiles'), whole again as soon as it is under the threshold
        s.hysteresis = 1.0;
        let mut level = |error: f64| {
            s.update(&source, &Uniform(error), Motion::ARRIVED, 0.0);
            tile(s.tree().key(s.wanted()[0])).0
        };

        assert_eq!(level(1.05), 1);
        assert_eq!(level(0.95), 0);
    }

    #[test]
    fn the_branches_out_of_view_long_enough_are_pruned_from_their_leaves_up() {
        let mut s = streaming();
        let source = Quadtree { deepest: 6 };

        s.update(&source, &Wants(vec![(6, 0, 0)]), Motion::ARRIVED, 0.0);
        let _asked = s.take_work();

        let grown = s.tree().live();

        for frame in 0..PRUNE_AFTER_TRAVERSALS + 8 * PRUNE_EVERY {
            s.update(&source, &Wants(vec![(1, 1, 1)]), Motion::ARRIVED, frame as f64 * 16.0);
        }

        // The far tile's request cancelled, its branch gone but for the first level
        assert!(s.tree().live() < grown);
        assert_eq!(s.tree().live(), 5);

        let first = node_of(&s, (1, 0, 0));

        assert!(s.tree().children(first).is_empty() && s.tree().has(first, CHILDREN_UNKNOWN));
    }

    /// Loads every content asked by the last update, `bytes` each; their nodes
    fn load_all(s: &mut Streaming<()>, bytes: usize) -> Vec<u32> {
        let loads = s.take_work().load;

        for load in &loads {
            assert!(s.loaded(load.node, (), bytes).is_ok());
        }

        loads.iter().map(|l| l.node).collect()
    }

    #[test]
    fn a_tile_with_nothing_there_has_its_nearest_ancestor_asked_and_standing_in_for_good() {
        let mut s = streaming();
        let source = Quadtree { deepest: 4 };
        let view = Wants(vec![(3, 2, 2)]);

        s.update(&source, &view, Motion::ARRIVED, 0.0);

        let node = s.take_work().load[0].node;

        s.missing(node);
        s.update(&source, &view, Motion::STILL, 1.0);

        // Its parent asked in its place, urgent; the tile itself never again
        let asked = s.take_work().load;

        assert_eq!(asked.iter().map(|l| tile(l.key)).collect::<Vec<_>>(), [(2, 1, 1)]);
        assert!(s.loaded(asked[0].node, (), 1).is_ok());
        s.update(&source, &view, Motion::STILL, 2.0);
        assert_eq!(tiles(&s, s.drawn()), [(2, 1, 1)]);
        assert_eq!(s.take_work().load, []);
        assert_eq!(s.counts(2.0).absent, 1);

        // The source changed: asked again
        s.invalidate();
        s.update(&source, &view, Motion::STILL, 3.0);
        assert!(s.take_work().load.iter().any(|l| l.node == node));
    }

    #[test]
    fn where_nothing_covers_a_tile_its_ancestor_some_levels_up_is_asked_first() {
        let mut s = streaming();
        let source = Quadtree { deepest: 6 };

        s.policy.cover_levels = 2;
        s.update(&source, &Wants(vec![(5, 4, 4), (5, 5, 4)]), Motion::ARRIVED, 0.0);

        let asked: Vec<_> = s.take_work().load.iter().map(|l| (tile(l.key), l.urgent)).collect();

        // One cover for both, first and urgent
        assert_eq!(asked, [((3, 1, 1), true), ((5, 4, 4), true), ((5, 5, 4), true)]);
    }

    #[test]
    fn the_loaded_descendants_of_a_tile_still_loading_stand_in_for_it() {
        let mut s = streaming();
        let source = Quadtree { deepest: 6 };

        s.policy.replacing_levels = REPLACING_LEVELS;
        // Two grandchildren loaded, then kept off the view
        s.update(&source, &Wants(vec![(4, 0, 0), (4, 3, 3)]), Motion::ARRIVED, 0.0);
        load_all(&mut s, 1);
        s.update(&source, &Wants(vec![(5, 31, 31)]), Motion::ARRIVED, 1.0);
        let _asked = s.take_work();

        // Their grandparent wanted: they stand in rather than nothing
        s.update(&source, &Wants(vec![(2, 0, 0)]), Motion::ARRIVED, 2.0);
        assert_eq!(tiles(&s, s.drawn()), [(4, 0, 0), (4, 3, 3)]);
    }

    #[test]
    fn without_replacing_levels_the_loaded_descendants_of_a_tile_still_loading_do_not_stand_in() {
        let mut s = streaming();
        let source = Quadtree { deepest: 6 };

        s.update(&source, &Wants(vec![(4, 0, 0), (4, 3, 3)]), Motion::ARRIVED, 0.0);
        load_all(&mut s, 1);
        s.update(&source, &Wants(vec![(5, 31, 31)]), Motion::ARRIVED, 1.0);
        let _asked = s.take_work();

        // Their grandparent wanted: nothing stands in, as for the vector tiles
        s.update(&source, &Wants(vec![(2, 0, 0)]), Motion::ARRIVED, 2.0);
        assert_eq!(tiles(&s, s.drawn()), []);
    }

    #[test]
    fn a_capped_tree_asks_only_what_it_can_hold_letting_go_of_what_is_not_drawn() {
        let mut s = streaming();
        let source = Quadtree { deepest: 4 };

        s.policy.max_contents = 3;
        s.update(&source, &Wants(vec![(2, 0, 0), (2, 1, 0)]), Motion::ARRIVED, 0.0);
        assert_eq!(load_all(&mut s, 1).len(), 2);

        // Four wanted, two held and drawn: room for one; the other waits
        let four = Wants(vec![(2, 0, 0), (2, 1, 0), (2, 2, 0), (2, 3, 0)]);

        s.update(&source, &four, Motion::ARRIVED, 1.0);
        assert_eq!(load_all(&mut s, 1).len(), 1);
        s.update(&source, &four, Motion::STILL, 2.0);
        assert_eq!(s.take_work().load, []);

        // Elsewhere: the least recently drawn let go to make room
        s.update(&source, &Wants(vec![(2, 3, 3)]), Motion::ARRIVED, 3.0);

        let work = s.take_work();

        assert_eq!(work.load.len(), 1);
        assert_eq!(work.unload.len(), 1);
        assert_eq!(s.counts(3.0).held, 2);
    }

    #[test]
    fn a_throttled_source_halves_its_requests_and_pauses() {
        let mut s = streaming();
        let source = Quadtree { deepest: 4 };
        let view = Wants((0..16).map(|x| (4, x, 0)).collect());

        s.policy.throttle = true;
        s.update(&source, &view, Motion::ARRIVED, 0.0);

        let loads = s.take_work().load;

        assert_eq!(loads.len(), 16);
        s.throttled(loads[0].node, 10.0);
        assert_eq!(
            s.update(&source, &view, Motion::STILL, 11.0),
            Some(10.0 + THROTTLE_PAUSE_MS)
        );
        assert_eq!(s.take_work().load, []);
        // Half of the 16 in flight, once: the other refusals of the burst answer requests sent before
        assert_eq!(s.throttle.limit, 8);
        s.throttled(loads[1].node, 12.0);
        s.throttled(loads[2].node, 13.0);
        assert_eq!(s.throttle.limit, 8);

        // 13 in flight, the source takes 8: nothing more until some come back
        s.update(&source, &view, Motion::STILL, 10.0 + RETRY_FIRST_MS);
        assert_eq!(s.take_work().load, []);

        // One more at each content loaded
        for load in &loads[3..6] {
            s.loaded(load.node, (), 1).expect("waited for");
        }
        assert_eq!(s.throttle.limit, 11);

        // Refused again after the pause: halved again, from the 10 in flight
        s.throttled(loads[6].node, 14.0 + THROTTLE_PAUSE_MS);
        assert_eq!(s.throttle.limit, 5);
    }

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

        s.update(&source, &eye, Motion::ARRIVED, 0.0);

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

    #[test]
    fn a_refresh_takes_its_old_contents_place_in_a_full_capped_tree() {
        let mut s = streaming();
        let source = Quadtree { deepest: 4 };
        let two = Wants(vec![(2, 0, 0), (2, 1, 0)]);

        s.policy.max_contents = 2;
        s.update(&source, &two, Motion::ARRIVED, 0.0);
        load_all(&mut s, 1);
        s.update(&source, &two, Motion::STILL, 1.0);

        // Every content drawn, the tree full: both refreshed all the same
        s.invalidate();
        s.update(&source, &two, Motion::STILL, 2.0);
        let refreshed = load_all(&mut s, 1);

        assert_eq!(tiles(&s, &refreshed), two.0);

        // A third tile has no room while both are drawn
        let three = Wants(vec![(2, 0, 0), (2, 1, 0), (2, 2, 0)]);

        s.invalidate();
        s.update(&source, &three, Motion::ARRIVED, 3.0);
        assert_eq!(
            s.take_work().load.iter().map(|l| tile(l.key)).collect::<Vec<_>>(),
            [(2, 0, 0), (2, 1, 0)]
        );
    }

    #[test]
    fn a_failed_tile_has_its_nearest_ancestor_asked_while_it_waits() {
        let mut s = streaming();
        let source = Quadtree { deepest: 4 };
        let view = Wants(vec![(3, 2, 2)]);

        s.policy.cover_levels = 2;
        s.update(&source, &view, Motion::ARRIVED, 0.0);

        let loads = s.take_work().load;

        assert_eq!(
            loads.iter().map(|l| tile(l.key)).collect::<Vec<_>>(),
            [(1, 0, 0), (3, 2, 2)]
        );
        assert!(s.loaded(loads[0].node, (), 1).is_ok());
        s.failed(loads[1].node, 10.0);
        s.update(&source, &view, Motion::STILL, 11.0);
        // Its parent asked meanwhile, finer than the cover drawn
        assert_eq!(
            s.take_work().load.iter().map(|l| tile(l.key)).collect::<Vec<_>>(),
            [(2, 1, 1)]
        );
    }

    #[test]
    fn a_tile_out_of_date_found_missing_lets_go_of_its_content() {
        let mut s = streaming();
        let source = Quadtree { deepest: 4 };
        let view = Wants(vec![(2, 1, 1)]);

        s.update(&source, &view, Motion::ARRIVED, 0.0);

        let node = load_all(&mut s, 1)[0];

        s.update(&source, &view, Motion::STILL, 0.5);
        s.invalidate();
        s.update(&source, &view, Motion::STILL, 1.0);
        assert_eq!(s.take_work().load.len(), 1);
        // The new source has nothing there: the former content is not its own
        s.missing(node);

        let work = s.take_work();

        assert_eq!((work.unload, work.released.len()), (vec![node], 1));
        assert!(!s.holds(node));
    }

    #[test]
    fn a_source_changed_forgets_the_pause_after_a_failure() {
        let mut s = streaming();
        let source = Quadtree { deepest: 4 };
        let view = Wants(vec![(2, 1, 1)]);

        s.update(&source, &view, Motion::ARRIVED, 0.0);

        let node = s.take_work().load[0].node;

        s.failed(node, 10.0);
        assert_eq!(s.counts(11.0).backing_off, 1);
        s.invalidate();
        assert_eq!(s.counts(11.0).backing_off, 0);
        s.update(&source, &view, Motion::STILL, 11.0);
        assert_eq!(s.take_work().load.iter().map(|l| l.node).collect::<Vec<_>>(), [node]);
    }

    #[test]
    fn a_cover_no_longer_needed_is_cancelled() {
        let mut s = streaming();
        let source = Quadtree { deepest: 6 };

        s.policy.cover_levels = 2;
        s.update(&source, &Wants(vec![(5, 4, 4)]), Motion::ARRIVED, 0.0);

        let cover = s.take_work().load[0];

        assert_eq!(tile(cover.key), (3, 1, 1));
        // Elsewhere: the former cover unwanted, cancelled after its grace
        let there = Wants(vec![(5, 28, 28)]);

        s.update(&source, &there, Motion::ARRIVED, 1.0);
        // Unwanted from the next plan on
        s.update(&source, &there, Motion::STILL, 2.0);
        assert!(!s.take_work().cancel.contains(&cover.node));
        s.update(&source, &there, Motion::STILL, 2.0 + CANCEL_AFTER_MS);
        assert!(s.take_work().cancel.contains(&cover.node));
    }

    #[test]
    fn letting_go_of_everything_keeps_what_the_source_said_is_missing() {
        let mut s = streaming();
        let source = Quadtree { deepest: 4 };
        let view = Wants(vec![(3, 2, 2), (3, 3, 2)]);

        s.update(&source, &view, Motion::ARRIVED, 0.0);

        let loads = s.take_work().load;

        s.missing(loads[0].node);
        assert!(s.loaded(loads[1].node, (), 1).is_ok());
        s.update(&source, &view, Motion::STILL, 1.0);

        let parent = s.take_work().load[0].node;

        s.release_all();

        let work = s.take_work();

        // The parent's request cancelled, the tile let go
        assert_eq!((work.cancel, work.unload), (vec![parent], vec![loads[1].node]));
        assert_eq!(
            s.counts(2.0),
            Counts {
                absent: 1,
                ..Counts::default()
            }
        );
        // Asked again but for the tile missing, its parent in its place
        s.update(&source, &view, Motion::STILL, 2.0);
        assert_eq!(
            s.take_work().load.iter().map(|l| tile(l.key)).collect::<Vec<_>>(),
            [(2, 1, 1), (3, 3, 2)]
        );
    }

    #[test]
    fn the_tiling_puts_the_tiles_drawn_inside_a_tile_loading_in_its_place() {
        let mut s = streaming();
        let source = Quadtree { deepest: 6 };

        s.policy.replacing_levels = REPLACING_LEVELS;
        s.update(&source, &Wants(vec![(4, 0, 0), (4, 3, 3)]), Motion::ARRIVED, 0.0);
        load_all(&mut s, 1);
        s.update(&source, &Wants(vec![(5, 31, 31)]), Motion::ARRIVED, 1.0);
        let _asked = s.take_work();

        // Their grandparent loading, its neighbour too: the grandchildren in the place of the one, the rest of it tiled
        // by the tiles there (their ancestor stands in), the other itself
        s.update(&source, &Wants(vec![(2, 0, 0), (2, 1, 0)]), Motion::ARRIVED, 2.0);
        assert_eq!(
            tiles(&s, &s.tiling().collect::<Vec<_>>()),
            [
                (4, 0, 0),
                (4, 1, 0),
                (4, 0, 1),
                (4, 1, 1),
                (3, 1, 0),
                (3, 0, 1),
                (4, 2, 2),
                (4, 3, 2),
                (4, 2, 3),
                (4, 3, 3),
                (2, 1, 0)
            ]
        );
    }

    #[test]
    fn the_loaded_ancestor_stands_in_unless_the_loaded_descendants_tile_the_whole_tile_loading() {
        let mut s = streaming();
        let source = Quadtree { deepest: 6 };

        s.policy.replacing_levels = REPLACING_LEVELS;
        s.update(&source, &Wants(vec![(3, 0, 0)]), Motion::ARRIVED, 0.0);
        load_all(&mut s, 1);
        s.update(&source, &Wants(vec![(1, 0, 0)]), Motion::ARRIVED, 0.5);
        load_all(&mut s, 1);

        // Their tile between them loading: the ancestor rather than the descendant, which covers a quarter of it
        s.update(&source, &Wants(vec![(2, 0, 0)]), Motion::ARRIVED, 1.0);
        assert_eq!(tiles(&s, s.drawn()), [(1, 0, 0)]);
        assert_eq!(tiles(&s, &s.tiling().collect::<Vec<_>>()), [(2, 0, 0)]);

        // The four children loaded: they tile it whole, the ancestor no longer drawn
        s.update(
            &source,
            &Wants(vec![(3, 0, 0), (3, 1, 0), (3, 0, 1), (3, 1, 1)]),
            Motion::ARRIVED,
            2.0,
        );
        load_all(&mut s, 1);
        s.unload(node_of(&s, (2, 0, 0)));
        s.update(&source, &Wants(vec![(2, 0, 0)]), Motion::ARRIVED, 3.0);
        assert_eq!(tiles(&s, s.drawn()), [(3, 0, 0), (3, 1, 0), (3, 0, 1), (3, 1, 1)]);
    }

    #[test]
    fn the_request_of_an_ancestor_awaited_to_stand_in_is_not_cancelled() {
        let mut s = streaming();
        let source = Quadtree { deepest: 6 };

        s.policy.cover_levels = COVER_LEVELS;
        s.update(&source, &Wants(vec![(2, 0, 0)]), Motion::ARRIVED, 0.0);
        let _asked = s.take_work();

        // Zoomed in: the tile asked is an ancestor of those wanted, nothing loaded above it
        s.update(&source, &Wants(vec![(3, 0, 0)]), Motion::ARRIVED, 1.0);
        s.update(
            &source,
            &Wants(vec![(3, 0, 0)]),
            Motion::STILL,
            1.0 + CANCEL_AFTER_MS * 2.0,
        );
        assert_eq!(s.take_work().cancel, [0u32; 0]);
        assert!(s.awaits(node_of(&s, (2, 0, 0))));
    }

    #[test]
    fn in_a_flight_only_the_covers_and_the_destination_are_asked() {
        let mut s = streaming();
        let source = Quadtree { deepest: 8 };

        s.policy = Policy {
            cover_levels: COVER_LEVELS,
            keep: true,
            skip_flown_levels: true,
            ..Policy::default()
        };
        s.keep(&source, Some(&Wants(vec![(7, 0, 0)])), 48);
        s.fly(true);
        s.update(&source, &Wants(vec![(6, 9, 9)]), Motion::MOVING, 0.0);
        assert_eq!(
            asked(&mut s),
            [(6 - COVER_LEVELS, 9 >> COVER_LEVELS, 9 >> COVER_LEVELS), (7, 0, 0)]
        );

        // Landed: the view's tile is asked
        s.fly(false);
        s.update(&source, &Wants(vec![(6, 9, 9)]), Motion::STILL, 1.0);
        assert_eq!(asked(&mut s), [(6, 9, 9)]);
    }

    /// A tileset whose root's content is its children (an external tileset, `CHILDREN_IN_CONTENT`)
    struct Tileset;

    impl Source for Tileset {
        fn roots(&self, out: &mut Vec<Node>) {
            out.push(Node {
                flags: HAS_CONTENT | CHILDREN_IN_CONTENT,
                ..quad(0, 0, 0)
            });
        }

        fn children(&self, _: u64, _: &mut Vec<Node>) {
            unreachable!("its children come with its content");
        }
    }

    #[test]
    fn children_read_from_a_content_join_the_tree_once_it_is_loaded() {
        let mut s = streaming();
        let view = Wants(vec![(1, 0, 0)]);

        s.update(&Tileset, &view, Motion::ARRIVED, 0.0);

        let load = s.take_work().load;

        assert_eq!(load.iter().map(|l| tile(l.key)).collect::<Vec<_>>(), [(0, 0, 0)]);
        s.children_loaded(load[0].node, &Tileset, &[quad(1, 0, 0), quad(1, 1, 0)]);
        assert_eq!(s.in_flight(), 0);

        // Gone through from now on, its children asked as any node
        s.update(&Tileset, &view, Motion::STILL, 1.0);
        assert_eq!(tiles(&s, s.wanted()), [(1, 0, 0)]);
        assert_eq!(asked(&mut s), [(1, 0, 0)]);
    }

    /// A country's buildings as the IGN's Bâtiments 3D has them: the root tileset's file (0) gives its root tile (1),
    /// whose children are two départements (10, 11), each an external tileset giving its own root tile (100 + its
    /// key), whose children are its cities (each an external tileset again: 1000 + 10 times the département's key)
    struct Country;

    fn node(key: u64, flags: u32) -> Node {
        Node {
            key,
            bounds: [0.0; 4],
            error: 1.0,
            flags,
        }
    }

    impl Source for Country {
        fn roots(&self, out: &mut Vec<Node>) {
            out.push(node(0, HAS_CONTENT | CHILDREN_IN_CONTENT));
        }

        fn children(&self, key: u64, out: &mut Vec<Node>) {
            let tileset = HAS_CONTENT | CHILDREN_IN_CONTENT;

            match key {
                1 => out.extend([node(10, tileset), node(11, tileset)]),
                110 | 111 => out.extend([
                    node(1000 + 10 * (key - 100), tileset),
                    node(1001 + 10 * (key - 100), tileset),
                ]),
                _ => {}
            }
        }
    }

    fn node_with_key(streaming: &Streaming<()>, key: u64) -> u32 {
        (0..streaming.tree().len() as u32)
            .find(|&n| streaming.tree().is_live(n) && streaming.tree().key(n) == key)
            .expect("the node is in the tree")
    }

    fn keys(streaming: &Streaming<()>, nodes: &[u32]) -> Vec<u64> {
        let mut keys: Vec<u64> = nodes.iter().map(|&n| streaming.tree().key(n)).collect();

        keys.sort_unstable();
        keys
    }

    #[test]
    fn a_region_out_of_view_has_its_tilesets_read_down_to_the_levels_asked() {
        let mut s = streaming();
        let nothing_in_view = Wants(Vec::new());
        // The region meets the first département and its cities, the second one's box but none of its cities
        let meets = |key: u64| matches!(key, 0 | 1 | 10 | 11 | 110 | 1100 | 1101);
        let explore = |s: &mut Streaming<()>| s.explore(&Country, meets, 2);

        // The root tileset first: nothing to say before it is read
        explore(&mut s);
        s.update(&Country, &nothing_in_view, Motion::ARRIVED, 0.0);
        assert_eq!(s.take_work().load.iter().map(|l| l.key).collect::<Vec<_>>(), [0]);
        assert_eq!(s.region_ends(meets, 2), None);
        s.children_loaded(node_with_key(&s, 0), &Country, &[node(1, 0)]);

        // The root tile's children asked of the source, the départements met read
        explore(&mut s);
        s.update(&Country, &nothing_in_view, Motion::STILL, 1.0);

        let mut load: Vec<u64> = s.take_work().load.iter().map(|l| l.key).collect();

        load.sort_unstable();
        assert_eq!(load, [10, 11]);
        assert_eq!(s.region_ends(meets, 2), None);
        s.children_loaded(node_with_key(&s, 10), &Country, &[node(110, 0)]);
        s.children_loaded(node_with_key(&s, 11), &Country, &[node(111, 0)]);

        // The cities are past the levels: not read, the region ends at them; nothing more asked
        explore(&mut s);
        s.update(&Country, &nothing_in_view, Motion::STILL, 2.0);
        assert_eq!(s.take_work().load, []);

        let ends = s.region_ends(meets, 2).expect("everything on the way is read");

        assert_eq!(keys(&s, &ends), [1100, 1101]);

        // Looking no longer: nothing explored, nothing wanted
        s.explore(&Country, |_| false, 2);
        assert_eq!(s.explored, [0u32; 0]);
    }

    #[test]
    fn a_region_ends_at_a_tileset_that_could_not_be_read() {
        let mut s = streaming();
        let nothing_in_view = Wants(Vec::new());
        let meets = |key: u64| key < 100;

        s.explore(&Country, meets, 2);
        s.update(&Country, &nothing_in_view, Motion::ARRIVED, 0.0);
        s.take_work();
        s.children_loaded(node_with_key(&s, 0), &Country, &[node(1, 0)]);
        s.explore(&Country, meets, 2);
        s.update(&Country, &nothing_in_view, Motion::STILL, 1.0);
        s.take_work();
        s.missing(node_with_key(&s, 10));
        assert_eq!(s.region_ends(meets, 2), None);
        s.failed(node_with_key(&s, 11), 1.0);

        // Neither asked again meanwhile: the region ends at both, each standing for its own ground
        let ends = s.region_ends(meets, 2).expect("nothing left to read");

        assert_eq!(keys(&s, &ends), [10, 11]);
    }

    #[test]
    fn the_nodes_refined_on_the_way_are_asked_with_the_wanted_ones() {
        let mut s = streaming();
        let source = Quadtree { deepest: 4 };

        s.policy.ask_refined = true;
        s.update(&source, &Wants(vec![(2, 1, 1)]), Motion::ARRIVED, 0.0);
        assert_eq!(tiles(&s, s.refined()), [(0, 0, 0), (1, 0, 0)]);

        let mut all = asked(&mut s);

        all.sort_unstable();
        assert_eq!(all, [(0, 0, 0), (1, 0, 0), (2, 1, 1)]);
    }

    #[test]
    fn the_siblings_out_of_view_are_asked_a_few_at_a_time_after_the_view() {
        let mut s = streaming();
        let source = Quadtree { deepest: 4 };

        s.policy.siblings = SIBLINGS;
        s.update(&source, &Wants(vec![(2, 1, 1)]), Motion::ARRIVED, 0.0);
        assert_eq!(s.siblings().len(), 6);

        let first = asked(&mut s);

        assert_eq!(first[0], (2, 1, 1));
        assert_eq!(first.len(), 1 + SIBLINGS);

        // No room in the engine's memory: none
        let mut s = streaming();

        (s.policy.siblings, s.siblings_room) = (SIBLINGS, false);
        s.update(&source, &Wants(vec![(2, 1, 1)]), Motion::ARRIVED, 0.0);
        assert_eq!(asked(&mut s), [(2, 1, 1)]);
    }

    #[test]
    fn past_the_budget_of_weight_a_node_is_drawn_rather_than_refined() {
        let mut s = streaming();
        let source = Quadtree { deepest: 2 };
        let view = Wants(vec![(1, 0, 0), (1, 1, 0)]);

        s.policy.max_weight = 10;
        s.update(&source, &view, Motion::ARRIVED, 0.0);
        assert_eq!(tiles(&s, s.wanted()), view.0);

        // The root's content weighs more than the budget: its children are not reached
        s.weigh(node_of(&s, (0, 0, 0)), 11);
        s.update(&source, &view, Motion::ARRIVED, 1.0);
        assert_eq!(tiles(&s, s.wanted()), [(0, 0, 0)]);
    }

    /// A quadtree whose source knows each tile's weight before it loads: `weight` for every tile of level 1
    struct Weighed {
        weight: usize,
    }

    impl Source for Weighed {
        fn roots(&self, out: &mut Vec<Node>) {
            Quadtree { deepest: 2 }.roots(out);
        }

        fn children(&self, key: u64, out: &mut Vec<Node>) {
            Quadtree { deepest: 2 }.children(key, out);
        }

        fn weight(&self, key: u64) -> usize {
            if tile(key).0 == 1 { self.weight } else { 0 }
        }
    }

    #[test]
    fn a_weight_the_source_knows_counts_before_the_content_loads() {
        let mut s = streaming();
        let view = Wants(vec![(2, 0, 0), (2, 2, 0)]);

        s.policy.max_weight = 10;
        // Each tile of level 1 weighs more than the budget: drawn as they are, not refined, though none is loaded
        s.update(&Weighed { weight: 11 }, &view, Motion::ARRIVED, 0.0);
        assert_eq!(tiles(&s, s.wanted()), [(1, 0, 0), (1, 1, 0)]);
    }

    #[test]
    fn requests_are_held_to_their_rate_one_at_a_time() {
        let mut s = streaming();
        let source = Quadtree { deepest: 4 };
        let view = Wants((0..16).map(|i| (4, i, 0)).collect());

        s.policy.requests_per_second = 4.0;

        // One at once; the next due once its token is back, a quarter of a second later
        let wake = s.update(&source, &view, Motion::ARRIVED, 1000.0);

        assert_eq!(asked(&mut s), [(4, 0, 0)]);
        assert_eq!(wake, Some(1250.0));
        s.update(&source, &view, Motion::STILL, 1100.0);
        assert_eq!(asked(&mut s), []);
        s.update(&source, &view, Motion::STILL, 1250.0);
        assert_eq!(asked(&mut s), [(4, 1, 0)]);

        // Idle a while, still one at once: no burst past the rate
        s.update(&source, &view, Motion::STILL, 9000.0);
        assert_eq!(asked(&mut s).len(), 1);

        // No limit by default
        let mut s = streaming();

        s.update(&source, &view, Motion::ARRIVED, 0.0);
        assert_eq!(asked(&mut s).len(), 16);
    }
}
