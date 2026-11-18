//! The traversal: the tiles to draw, to stand in for their loading children, to load (in priority order) and to
//! prefetch for a view, by screen-space error; within a focus box, down to the finest tiles whatever their error.

use super::{Bounds, Content, Node, Tree};
use glam::{DVec3, DVec4};
use isard_core::loading::Readiness;
use isard_core::view::camera::View;
use isard_core::view::tiles::frustum_planes;
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::hash::{BuildHasherDefault, Hasher};

/// Hashes a node index with one multiplication (Fibonacci hashing): the traversal looks tiles up by index thousands of
/// times a frame, where `SipHash`'s resistance to chosen keys buys nothing
#[derive(Default)]
struct IndexHasher(u64);

/// 2^64 divided by the golden ratio: the multiplier of Fibonacci hashing
const FIBONACCI: u64 = 0x9e37_79b9_7f4a_7c15;

impl Hasher for IndexHasher {
    fn finish(&self) -> u64 {
        self.0
    }

    fn write(&mut self, bytes: &[u8]) {
        for &b in bytes {
            self.0 = (self.0.rotate_left(8) ^ u64::from(b)).wrapping_mul(FIBONACCI);
        }
    }

    fn write_usize(&mut self, n: usize) {
        self.0 = (self.0 ^ n as u64).wrapping_mul(FIBONACCI);
    }
}

/// A map keyed by node index, hashed by `IndexHasher`
type IndexMap<V> = HashMap<usize, V, BuildHasherDefault<IndexHasher>>;
/// A set of node indices, hashed by `IndexHasher`
type IndexSet = HashSet<usize, BuildHasherDefault<IndexHasher>>;

/// A box the traversal loads to its finest tiles whatever their error on screen, first: a feature framed to be found
/// in them (its finest geometry, its ID). Longitudes and latitudes in degrees, altitudes in metres
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Focus {
    /// Its western longitude
    pub west: f64,
    /// Its southern latitude
    pub south: f64,
    /// Its eastern longitude
    pub east: f64,
    /// Its northern latitude
    pub north: f64,
    /// Its lowest altitude
    pub bottom: f64,
    /// Its highest altitude
    pub top: f64,
}

impl Focus {
    /// Whether a tile's bounding sphere meets the box (the sphere's radius taken in degrees at its latitude)
    fn meets(&self, node: &Node) -> bool {
        const METRES_PER_DEGREE: f64 = 111_320.0;
        let [lon, lat, height] = node.geodetic.to_array();
        let dlat = node.radius / METRES_PER_DEGREE;
        let dlon = dlat / lat.to_radians().cos().max(1e-6);

        lon + dlon >= self.west
            && lon - dlon <= self.east
            && lat + dlat >= self.south
            && lat - dlat <= self.north
            && height + node.radius >= self.bottom
            && height - node.radius <= self.top
    }
}

/// How far the traversal refines: past a screen-space error, and within a focus box to the finest tiles
#[derive(Clone, Copy, Debug)]
pub struct Refinement {
    /// Screen-space error threshold, CSS pixels
    pub max_error: f64,
    /// A box loaded to its finest tiles
    pub focus: Option<Focus>,
    /// A camera flight: a tile is asked only where no tile above it is ready to stand in (the coarse coverage), the
    /// levels flown through skipped (Cesium's skip LOD, 3DTilesRendererJS's `loadAncestors` off), no sibling
    /// prefetched
    pub flight: bool,
}

/// What the traversal selected for a view, as indices in `Tree::nodes`
#[derive(Default, Debug)]
pub struct Selection {
    /// Tiles to draw
    pub draw: Vec<usize>,
    /// Parents standing in for children still loading: drawn after `draw`, only where no finer tile covers the
    /// screen (finest first)
    pub backfill: Vec<usize>,
    /// Tiles to load, in priority order
    pub request: Vec<usize>,
    /// Siblings out of view of refined tiles: loaded when the network has room, so turning the camera finds them
    /// ready (3DTilesRendererJS's loadSiblings)
    pub prefetch: Vec<usize>,
    /// Visible tiles (to keep in the cache and their downloads alive)
    pub visible: Vec<usize>,
    /// Tiles meeting the focus box still to load (`Refinement::focus`): 0 once its finest tiles are all there
    pub focus_pending: usize,
}

impl Selection {
    /// Empties every list, keeping their capacity
    fn clear(&mut self) {
        self.draw.clear();
        self.backfill.clear();
        self.request.clear();
        self.prefetch.clear();
        self.visible.clear();
        self.focus_pending = 0;
    }
}

/// The working buffers of the traversal, kept from frame to frame with the selection (`select_into`)
#[derive(Default)]
pub struct Scratch {
    /// Tiles to load with their screen-space error and distance, before sorting
    requests: Vec<(usize, f64, f64)>,
    /// Screen-space error and distance of each tile measured this frame, None when out of view
    measures: IndexMap<Option<(f64, f64)>>,
    /// Tiles already in `request`, to drop duplicates
    seen: IndexSet,
}

/// Selects the tiles to draw and to load for a view. `max_error`: screen-space error threshold (CSS pixels).
pub fn select(tree: &Tree, root: usize, view: &View, max_error: f64, ready: &dyn Fn(usize) -> Readiness) -> Selection {
    let mut out = Selection::default();
    let refinement = Refinement {
        max_error,
        focus: None,
        flight: false,
    };

    select_into(tree, root, view, refinement, ready, &mut out, &mut Scratch::default());

    out
}

/// `select` into a selection and buffers kept from the last frame (cleared first): no allocation once they have
/// grown to the tileset's needs
pub fn select_into(
    tree: &Tree,
    root: usize,
    view: &View,
    refinement: Refinement,
    ready: &dyn Fn(usize) -> Readiness,
    out: &mut Selection,
    scratch: &mut Scratch,
) {
    out.clear();
    scratch.requests.clear();
    scratch.measures.clear();
    scratch.seen.clear();

    let planes = frustum_planes(view);
    let mut traversal = Traversal {
        tree,
        view,
        planes,
        max_error: refinement.max_error,
        focus: refinement.focus,
        flight: refinement.flight,
        covered: false,
        ready,
        out: std::mem::take(out),
        requests: std::mem::take(&mut scratch.requests),
        measures: RefCell::new(std::mem::take(&mut scratch.measures)),
    };

    traversal.visit(root);

    let mut requests = traversal.requests;

    // Largest screen-space error first (as Cesium does): coarse tiles and nearby tiles, the most visible gaps
    requests.sort_by(|&(_, a_error, a_distance), &(_, b_error, b_distance)| {
        b_error.total_cmp(&a_error).then(a_distance.total_cmp(&b_distance))
    });

    let seen = &mut scratch.seen;

    requests.retain(|&(tile, ..)| seen.insert(tile));
    *out = traversal.out;
    out.request.extend(requests.iter().map(|&(tile, ..)| tile));
    out.backfill.sort_by_key(|&i| std::cmp::Reverse(tree.nodes[i].depth));
    scratch.requests = requests;
    scratch.measures = traversal.measures.into_inner();
}

/// One traversal of the tree for a view: its inputs, and the selection it fills
struct Traversal<'a> {
    tree: &'a Tree,
    view: &'a View,
    /// The view's frustum (`frustum_planes`)
    planes: [DVec4; 6],
    /// Screen-space error threshold, CSS pixels
    max_error: f64,
    /// A box loaded to its finest tiles
    focus: Option<Focus>,
    /// A camera flight (`Refinement::flight`)
    flight: bool,
    /// A tile above the one visited is ready: during a flight, it stands in, nothing under it is asked
    covered: bool,
    /// The load state of a node's content, from the caller's cache
    ready: &'a dyn Fn(usize) -> Readiness,
    out: Selection,
    /// (tile, screen-space error, distance)
    requests: Vec<(usize, f64, f64)>,
    /// `measure` of the tiles met this frame
    measures: RefCell<IndexMap<Option<(f64, f64)>>>,
}

/// A tile's box in the view's local frame (pixels): its center and half-axes through the view's linear map at its center
/// (`View::enu_matrix`)
struct ViewBox {
    center: DVec3,
    axes: [DVec3; 3],
}

impl ViewBox {
    fn of(view: &View, bounds: &Bounds) -> Self {
        let map = view.enu_matrix(bounds.geodetic);

        Self {
            center: map.w_axis.truncate(),
            axes: bounds.axes.map(|a| map.transform_vector3(a)),
        }
    }

    /// Wholly behind one of the frustum's planes: its center farther behind it than the box reaches across it
    fn outside(&self, planes: &[DVec4; 6]) -> bool {
        planes.iter().any(|p| {
            let normal = p.truncate();

            normal.dot(self.center) + p.w < -self.axes.iter().map(|a| normal.dot(*a).abs()).sum::<f64>()
        })
    }

    /// Distance from `eye` to the box: to its point nearest along each axis (the axes square to one another, as the
    /// projections are conformal)
    fn distance(&self, eye: DVec3) -> f64 {
        let d = eye - self.center;
        let nearest = self.axes.iter().fold(self.center, |p, &a| {
            let reach = a.length_squared();

            if reach > 0.0 {
                p + a * (d.dot(a) / reach).clamp(-1.0, 1.0)
            } else {
                p
            }
        });

        eye.distance(nearest)
    }
}

impl<'a> Traversal<'a> {
    /// Screen-space error and distance to the camera of a tile (pixels); None if out of view or behind the horizon.
    /// Computed once per tile and frame
    fn measure(&self, i: usize) -> Option<(f64, f64)> {
        if let Some(measured) = self.measures.borrow().get(&i) {
            return *measured;
        }

        let node = &self.tree.nodes[i];
        let center = self.view.geodetic(node.geodetic);
        let scale = self.view.pixels_per_metre(node.geodetic.y);
        let radius = node.radius * scale;
        // Its box, where it has one: out of view though its sphere is not, and farther (the larger of the two
        // distances, each a bound of the tile's)
        let placed = node.bounds.as_ref().map(|b| ViewBox::of(self.view, b));
        let measured = if self.planes.iter().any(|p| p.truncate().dot(center) + p.w < -radius)
            || self.view.behind_horizon(center, radius)
            || placed.as_ref().is_some_and(|b| b.outside(&self.planes))
        {
            None
        } else {
            let sphere = center.distance(self.view.eye) - radius;
            let distance = placed
                .map_or(sphere, |b| sphere.max(b.distance(self.view.eye)))
                .max(1e-6);

            Some((node.error * scale * self.view.center_distance / distance, distance))
        };

        self.measures.borrow_mut().insert(i, measured);

        measured
    }

    /// A tile and its companions (borrowing the tree, not the traversal: no copy needed to push while iterating)
    fn members(&self, i: usize) -> impl Iterator<Item = usize> + use<'a> {
        let tree: &'a Tree = self.tree;

        std::iter::once(i).chain(tree.nodes[i].companions.iter().copied())
    }

    /// Readiness of a tile with all its contents
    fn state(&self, i: usize) -> Readiness {
        self.members(i)
            .fold(Readiness::Empty, |state, member| state.merge((self.ready)(member)))
    }

    /// Whether a tile meets the focus box
    fn focused(&self, i: usize) -> bool {
        self.focus.is_some_and(|focus| focus.meets(&self.tree.nodes[i]))
    }

    /// Requests the contents of a tile still to load; those meeting the focus box before all others, counted
    fn request(&mut self, i: usize, error: f64, distance: f64) {
        let focused = self.focused(i);

        if self.flight && self.covered && !focused {
            return;
        }

        let error = if focused { f64::INFINITY } else { error };

        for member in self.members(i) {
            if (self.ready)(member) == Readiness::Pending {
                self.requests.push((member, error, distance));
                self.out.focus_pending += usize::from(focused);
            }
        }
    }

    /// The contents of a tile that are ready
    fn ready_members(&self, i: usize) -> impl Iterator<Item = usize> + use<'a> {
        let ready = self.ready;

        self.members(i).filter(move |&member| ready(member) == Readiness::Ready)
    }

    /// Visits a tile and the tiles below it, if it is in view or meets the focus box (loaded out of view too: the
    /// camera on its way there finds it ready)
    fn visit(&mut self, i: usize) {
        if let Some((error, distance)) = self.measure(i) {
            self.visit_visible(i, error, distance);
        } else if self.focused(i) {
            self.visit_visible(i, 0.0, f64::MAX);
        }
    }

    /// Visits a tile in view (its screen-space error and distance measured): draws it, or refines it into its
    /// children by its refinement (ADD, REPLACE with backfill), requesting what is not loaded
    fn visit_visible(&mut self, i: usize, error: f64, distance: f64) {
        // A visible tile: its downloads must survive the next frame
        let members = self.members(i);

        self.out.visible.extend(members);

        let node = &self.tree.nodes[i];
        let state = self.state(i);
        // A grafted external tileset stands for nothing itself, its root carries the error: always go down (as Cesium
        // does). An empty grouping tile keeps its own error: refined only when it is too coarse, so a tileset whose
        // tiles are all of the finest level (Bâtiments 3D) is not drawn whole up to the horizon
        let hollow = state == Readiness::Empty && matches!(node.content, Content::Tileset(_));
        let refine = (error > self.max_error || hollow || self.focused(i)) && !node.children.is_empty();

        if !refine {
            self.draw_or_request(i, state, error, distance);

            return;
        }

        // Under a tile ready, the tiles below are covered (`covered`: during a flight, not asked)
        let covered = self.covered;

        self.covered = covered || state == Readiness::Ready;
        self.refine(i, state, error, distance);
        self.covered = covered;
    }

    /// Refines a tile in view into its children by its refinement (ADD, REPLACE with backfill)
    fn refine(&mut self, i: usize, state: Readiness, error: f64, distance: f64) {
        let node = &self.tree.nodes[i];

        if !node.replace {
            // ADD: the tile and its children together. A child where the tile already meets the error, the tile's
            // error seen from the child's distance, left out (as Cesium and 3DTilesRendererJS do): only under a tile
            // drawing a mesh of its own, not an external tileset's (the child its root, of the same error)
            self.draw_or_request(i, state, error, distance);

            let drawn = matches!(node.content, Content::Mesh(_));

            for &child in &node.children {
                let met = drawn
                    && !self.focused(child)
                    && self.measure(child).is_some_and(|(child_error, _)| {
                        let geometric = self.tree.nodes[child].error;

                        geometric > 0.0 && child_error * node.error / geometric <= self.max_error
                    });

                if !met {
                    self.visit(child);
                }
            }

            return;
        }

        // REPLACE: the children take over; while some visible ones load, the parent fills only the pixels the ready
        // ones leave (as Cesium does), so neither a hole nor a whole area turning coarse again because one child
        // entered the view. A parent that cannot be drawn yet does not hold them back either
        if matches!(state, Readiness::Pending | Readiness::Unavailable) {
            self.request(i, error, distance);
        }
        if state == Readiness::Ready && !self.children_ready(i, 3) {
            let ready = self.ready_members(i);

            self.out.backfill.extend(ready);
        }

        for &child in &node.children {
            if let Some((error, distance)) = self.measure(child) {
                self.visit_visible(child, error, distance);
            } else if self.focused(child) {
                self.visit_visible(child, 0.0, f64::MAX);
            } else if !self.flight && self.state(child) == Readiness::Pending {
                // A sibling out of view: its download is kept, it loads when there is room (not during a flight)
                for member in self.members(child) {
                    if (self.ready)(member) == Readiness::Pending {
                        self.out.visible.push(member);
                        self.out.prefetch.push(member);
                    }
                }
            }
        }
    }

    /// Draws the ready contents of a tile, or requests the ones to load
    fn draw_or_request(&mut self, i: usize, state: Readiness, error: f64, distance: f64) {
        match state {
            Readiness::Ready => {
                let ready = self.ready_members(i);

                self.out.draw.extend(ready);
            }
            // A content failed: the others still load
            Readiness::Pending | Readiness::Unavailable => self.request(i, error, distance),
            Readiness::Empty => {}
        }
    }

    /// Whether the visible children of a tile can replace it: drawable, or empty with drawable children
    fn children_ready(&self, i: usize, depth: u32) -> bool {
        self.tree.nodes[i].children.iter().all(|&child| {
            if self.measure(child).is_none() {
                return true;
            }

            let node = &self.tree.nodes[child];

            match self.state(child) {
                Readiness::Ready => true,
                Readiness::Pending | Readiness::Unavailable => false,
                Readiness::Empty => {
                    depth > 0 && !node.children.is_empty() && self.children_ready(child, depth - 1)
                        || node.children.is_empty() && !matches!(node.content, Content::Tileset(_))
                }
            }
        })
    }
}

#[cfg(test)]
mod tests;
