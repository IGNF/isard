//! The traversal: the tiles to draw, to stand in for their loading children, to load (in priority order) and to
//! prefetch for a view, by screen-space error; within a focus box, down to the finest tiles whatever their error.

use super::{Bounds, Content, Node, Tree};
use glam::{DVec3, DVec4};
use isard_core::loading;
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

/// Load state of a tile, as the traversal sees it
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Readiness {
    /// Content drawable now
    Ready,
    /// No drawable content (none, unsupported, failed for good, or an external tileset already grafted)
    Empty,
    /// Content to load (or loading)
    Pending,
    /// Failed, waiting before a new attempt: not drawable, and its parent keeps standing in for it
    Unavailable,
}

impl Readiness {
    /// What the traversal needs of a tile in its loading state: ready, empty, unavailable (in its cooldown at `now`,
    /// ms) or pending
    #[must_use]
    pub fn of<M, C>(state: Option<&loading::State<M, C>>, now: f64) -> Self {
        match state {
            Some(loading::State::Ready(_)) => Self::Ready,
            Some(loading::State::Empty) => Self::Empty,
            Some(loading::State::Failed(until)) if now < *until => Self::Unavailable,
            _ => Self::Pending,
        }
    }

    /// State of a tile from those of its contents: the least ready wins
    fn merge(self, other: Self) -> Self {
        let rank = |r: Self| match r {
            Self::Empty => 0,
            Self::Ready => 1,
            Self::Pending => 2,
            Self::Unavailable => 3,
        };

        if rank(other) > rank(self) { other } else { self }
    }
}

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
mod tests {
    use super::super::tests::{sphere_tile, tileset, tree, view};
    use super::*;
    use isard_core::body::geodesy;
    use isard_core::view::camera::Camera;

    #[test]
    fn readiness_follows_the_loading_state() {
        let state = |s: loading::State<(), ()>, now| Readiness::of(Some(&s), now);

        assert_eq!(state(loading::State::Ready(()), 0.0), Readiness::Ready);
        assert_eq!(state(loading::State::Empty, 0.0), Readiness::Empty);
        assert_eq!(state(loading::State::Failed(1000.0), 500.0), Readiness::Unavailable);
        assert_eq!(state(loading::State::Failed(1000.0), 1500.0), Readiness::Pending);
        assert_eq!(state(loading::State::Unloaded, 0.0), Readiness::Pending);
        assert_eq!(Readiness::of::<(), ()>(None, 0.0), Readiness::Pending);
    }

    #[test]
    fn selections_kept_from_frame_to_frame_are_the_same() {
        let (tree, root) = tree();
        let (mut out, mut scratch) = (Selection::default(), Scratch::default());
        let ready = |i: usize| {
            if i.is_multiple_of(2) {
                Readiness::Pending
            } else {
                Readiness::Ready
            }
        };

        for zoom in [9.0, 16.0, 14.0, 16.0] {
            let fresh = select(&tree, root, &view(zoom), 16.0, &ready);

            select_into(
                &tree,
                root,
                &view(zoom),
                Refinement {
                    max_error: 16.0,
                    focus: None,
                    flight: false,
                },
                &ready,
                &mut out,
                &mut scratch,
            );
            assert_eq!(
                (&out.draw, &out.backfill, &out.request, &out.prefetch, &out.visible),
                (
                    &fresh.draw,
                    &fresh.backfill,
                    &fresh.request,
                    &fresh.prefetch,
                    &fresh.visible
                ),
                "{zoom}"
            );
        }
    }

    #[test]
    fn a_focus_box_is_loaded_to_its_finest_tiles_from_afar() {
        let (tree, root) = tree();
        let far = view(9.0);
        // Where the root is, with room around it: the far view draws the root alone, the focus goes down to leaves
        let [lon, lat, height] = tree.nodes[root].geodetic.to_array();
        let focus = Focus {
            west: lon - 1.0,
            south: lat - 1.0,
            east: lon + 1.0,
            north: lat + 1.0,
            bottom: height - 1e4,
            top: height + 1e4,
        };
        let refinement = Refinement {
            max_error: 16.0,
            focus: Some(focus),
            flight: false,
        };
        let (mut out, mut scratch) = (Selection::default(), Scratch::default());

        select_into(
            &tree,
            root,
            &far,
            refinement,
            &|_| Readiness::Ready,
            &mut out,
            &mut scratch,
        );
        assert!(!out.draw.contains(&root) && !out.draw.is_empty(), "{out:?}");
        assert!(
            out.draw.iter().all(|&i| tree.nodes[i].children.is_empty()),
            "leaves only: {out:?}"
        );
        assert_eq!(out.focus_pending, 0);

        // The leaves still loading: counted, and asked for first
        select_into(
            &tree,
            root,
            &far,
            refinement,
            &|i| {
                if i == root {
                    Readiness::Ready
                } else {
                    Readiness::Pending
                }
            },
            &mut out,
            &mut scratch,
        );
        assert!(
            out.focus_pending > 0 && out.focus_pending == out.request.len(),
            "{out:?}"
        );

        // The camera still elsewhere (on its way): the box loaded all the same, nothing else
        let mut elsewhere = Camera::new(lon + 2.0, lat, 16.0);

        (elsewhere.width, elsewhere.height) = (1200.0, 800.0);
        select_into(
            &tree,
            root,
            &elsewhere.view(),
            refinement,
            &|_| Readiness::Ready,
            &mut out,
            &mut scratch,
        );
        assert!(
            !out.draw.is_empty() && out.draw.iter().all(|&i| tree.nodes[i].children.is_empty()),
            "{out:?}"
        );
        assert_eq!(
            select(&tree, root, &elsewhere.view(), 16.0, &|_| Readiness::Ready).draw,
            Vec::<usize>::new()
        );

        // Elsewhere: as without a focus
        let away = Refinement {
            max_error: 16.0,
            focus: Some(Focus {
                west: lon + 10.0,
                east: lon + 11.0,
                ..focus
            }),
            flight: false,
        };

        select_into(&tree, root, &far, away, &|_| Readiness::Ready, &mut out, &mut scratch);
        assert_eq!(out.draw, vec![root]);
    }

    #[test]
    fn a_flat_tile_is_measured_by_its_box_not_its_sphere() {
        // A tile 2 km square and 20 m high, as a box, then as the sphere bounding it (1414 m): over it, the box is
        // farther than the sphere's surface, so its tile refines later, never sooner
        let c = geodesy::to_ecef(3.06, 50.63, 30.0);
        let [east, north, up] = geodesy::enu(3.06, 50.63);
        let (x, y, z) = (east * 1000.0, north * 1000.0, up * 10.0);
        let children = sphere_tile(3.06, 50.63, 100.0, 1.0, r#","content":{"uri":"child.b3dm"}"#);
        let rest =
            format!(r#""geometricError":4,"refine":"REPLACE","content":{{"uri":"root.b3dm"}},"children":[{children}]"#);
        let boxed = tileset(&format!(
            r#"{{"boundingVolume":{{"box":[{},{},{},{},{},{},{},{},{},{},{},{}]}},{rest}}}"#,
            c.x, c.y, c.z, x.x, x.y, x.z, y.x, y.y, y.z, z.x, z.y, z.z
        ));
        let sphere = tileset(&format!(
            r#"{{"boundingVolume":{{"sphere":[{},{},{},{}]}},{rest}}}"#,
            c.x,
            c.y,
            c.z,
            (x + y + z).length()
        ));
        let refines = |tree: &Tree, zoom: f64| {
            let mut camera = Camera::new(3.06, 50.63, zoom);

            (camera.width, camera.height, camera.pitch) = (1200.0, 800.0, 60.0);
            select(tree, 0, &camera.view(), 16.0, &|_| Readiness::Ready).draw != vec![0]
        };
        let zooms: Vec<f64> = (0..40).map(|k| 12.0 + f64::from(k) * 0.1).collect();

        assert!(zooms.iter().all(|&z| !refines(&boxed, z) || refines(&sphere, z)));
        assert!(zooms.iter().any(|&z| refines(&sphere, z) && !refines(&boxed, z)));
        assert!(boxed.nodes[0].bounds.is_some() && sphere.nodes[0].bounds.is_none());
    }

    #[test]
    fn a_flight_asks_only_what_nothing_covers() {
        // Close enough for the root to refine into its four children, still loading
        let (tree, root) = tree();
        let near = view(16.0);
        let asked = |flight: bool, root_ready: bool| {
            let ready = |i: usize| match i {
                0 if root_ready => Readiness::Ready,
                _ => Readiness::Pending,
            };
            let refinement = Refinement {
                max_error: 16.0,
                focus: None,
                flight,
            };
            let (mut out, mut scratch) = (Selection::default(), Scratch::default());

            select_into(&tree, root, &near, refinement, &ready, &mut out, &mut scratch);
            out.request
        };

        assert!(!asked(false, true).is_empty() && !asked(false, true).contains(&root));
        // In flight: the root ready covers its children, none asked; the root not ready, asked itself
        assert_eq!(asked(true, true), Vec::<usize>::new());
        assert!(asked(true, false).contains(&root));
    }

    #[test]
    fn an_add_tile_leaves_out_the_children_where_it_meets_the_error() {
        // A tile of error 8 and two children of error 1, one under the camera, the other 2 km ahead of it. As REPLACE,
        // every child in view is asked once the tile refines; as ADD, a child is left out where the tile, seen from
        // there, is fine enough: the far one where the near one is still asked, both farther out
        let child = |dlat: f64, uri: &str| {
            sphere_tile(
                3.06,
                50.63 + dlat,
                100.0,
                1.0,
                &format!(r#","content":{{"uri":"{uri}"}}"#),
            )
        };
        let tree = |refine: &str| {
            let p = geodesy::to_ecef(3.06, 50.64, 30.0);

            tileset(&format!(
                r#"{{"boundingVolume":{{"sphere":[{},{},{},3000]}},"geometricError":8,"refine":"{refine}","content":{{"uri":"root.b3dm"}},"children":[{},{}]}}"#,
                p.x,
                p.y,
                p.z,
                child(0.0, "near.b3dm"),
                child(0.018, "far.b3dm"),
            ))
        };
        let (add, replace) = (tree("ADD"), tree("REPLACE"));
        let asked = |tree: &Tree, zoom: f64| {
            let mut camera = Camera::new(3.06, 50.63, zoom);

            (camera.width, camera.height, camera.pitch) = (1200.0, 800.0, 60.0);

            let ready = |i: usize| if i == 0 { Readiness::Ready } else { Readiness::Pending };
            let s = select(tree, 0, &camera.view(), 16.0, &ready);

            (s.request.contains(&1), s.request.contains(&2))
        };
        let zooms: Vec<_> = (0..60)
            .map(|k| 13.0 + f64::from(k) * 0.1)
            .map(|zoom| (asked(&add, zoom), asked(&replace, zoom)))
            .collect();

        assert!(
            zooms
                .iter()
                .all(|&((near, far), (near_r, far_r))| (near_r || !near) && (far_r || !far))
        );
        assert!(zooms.iter().any(|&((_, far), (_, far_r))| far_r && !far));
        assert!(zooms.iter().any(|&((near, _), _)| near));
    }

    #[test]
    fn far_view_draws_the_root_only() {
        let (tree, root) = tree();
        let s = select(&tree, root, &view(9.0), 16.0, &|_| Readiness::Ready);

        assert_eq!(s.draw, vec![root]);
    }

    #[test]
    fn close_view_refines_when_children_are_ready() {
        let (tree, root) = tree();
        let s = select(&tree, root, &view(16.0), 16.0, &|_| Readiness::Ready);

        assert!(
            !s.draw.contains(&root) && !s.draw.is_empty() && s.backfill.is_empty(),
            "{s:?}"
        );
    }

    #[test]
    fn parent_stays_while_children_load() {
        let (tree, root) = tree();
        let s = select(&tree, root, &view(16.0), 16.0, &|i| {
            if i == root {
                Readiness::Ready
            } else {
                Readiness::Pending
            }
        });

        assert!(
            s.draw.is_empty() && s.backfill == vec![root],
            "no hole while the children load: {s:?}"
        );
        assert!(!s.request.is_empty() && !s.request.contains(&root));
        // The children being loaded count as visible: their downloads are not aborted
        assert!(s.request.iter().all(|r| s.visible.contains(r)));
    }

    #[test]
    fn ready_children_show_while_their_parent_loads() {
        // The parent is not there yet and one child is slow: the others are drawn right away
        let (tree, root) = tree();
        let s = select(&tree, root, &view(16.0), 16.0, &|i| match i {
            0 | 1 => Readiness::Pending,
            _ => Readiness::Ready,
        });

        assert!(!s.draw.contains(&root) && s.draw.contains(&2), "{s:?}");
        assert!(s.request.contains(&root) && s.request.contains(&1));
    }

    #[test]
    fn siblings_out_of_view_are_prefetched() {
        // Close above child 0 (south-west): some of its siblings are out of view but load anyway, apart from the
        // visible tiles
        let (tree, root) = tree();
        let mut c = Camera::new(3.05, 50.62, 18.0);

        c.width = 1200.0;
        c.height = 800.0;

        let view = c.view();
        let planes = frustum_planes(&view);
        let culled: Vec<usize> = tree.nodes[root]
            .children
            .iter()
            .copied()
            .filter(|&i| {
                let n = &tree.nodes[i];
                let center = view.ecef(n.center);
                let radius = n.radius * view.pixels_per_metre(geodesy::from_ecef(n.center).y);

                planes.iter().any(|p| p.truncate().dot(center) + p.w < -radius)
            })
            .collect();

        assert_ne!(culled, Vec::<usize>::new(), "some children must be out of view");

        let s = select(&tree, root, &view, 16.0, &|i| {
            if i == root {
                Readiness::Ready
            } else {
                Readiness::Pending
            }
        });

        assert!(
            culled.iter().all(|c| s.prefetch.contains(c) && !s.request.contains(c)),
            "{culled:?} {s:?}"
        );
        assert!(
            s.prefetch.iter().all(|r| s.visible.contains(r)),
            "their downloads are kept: {s:?}"
        );
    }

    #[test]
    fn coarse_tiles_load_first() {
        let (tree, root) = tree();
        let s = select(&tree, root, &view(16.0), 16.0, &|_| Readiness::Pending);

        assert_eq!(s.request.first(), Some(&root));
    }

    #[test]
    fn grafted_tilesets_are_always_traversed() {
        // The external tileset node (4) is empty once grafted; its own error is small, but its content is in the
        // grafted root, which must be drawn (else a hole)
        let (mut tree, root) = tree();
        let p = geodesy::to_ecef(3.07, 50.64, 30.0);
        let sub = format!(
            r#"{{"asset":{{"version":"1.0"}},"geometricError":2,"root":{{"boundingVolume":{{"sphere":[{},{},{},800]}},"geometricError":1,"content":{{"uri":"x.b3dm"}}}}}}"#,
            p.x, p.y, p.z
        );
        let grafted = tree
            .add(sub.as_bytes(), "https://example.org/mesh/sub/tileset.json", Some(4))
            .unwrap();
        let s = select(&tree, root, &view(16.0), 16.0, &|i| {
            if i == 4 { Readiness::Empty } else { Readiness::Ready }
        });

        assert!(s.draw.contains(&grafted), "{s:?}");
    }

    #[test]
    fn empty_grouping_tiles_keep_their_error() {
        // A grouping tile without content over a tile of the finest level (as Bâtiments 3D's): far away, its error is
        // small enough, and nothing is drawn rather than every tile up to the horizon
        let child = sphere_tile(3.06, 50.63, 800.0, 2.0, r#","content":{"uri":"a.glb"}"#);
        let tree = tileset(&sphere_tile(
            3.06,
            50.63,
            3000.0,
            2.0,
            &format!(r#","children":[{child}]"#),
        ));
        let ready = |i: usize| if i == 0 { Readiness::Empty } else { Readiness::Ready };
        let far = select(&tree, 0, &view(9.0), 16.0, &ready);
        let close = select(&tree, 0, &view(16.0), 16.0, &ready);

        assert!(far.draw.is_empty() && far.request.is_empty(), "{far:?}");
        assert_eq!(close.draw, vec![1]);
    }

    #[test]
    fn a_failed_child_keeps_its_parent() {
        let (tree, root) = tree();
        let s = select(&tree, root, &view(16.0), 16.0, &|i| {
            if i == 2 {
                Readiness::Unavailable
            } else {
                Readiness::Ready
            }
        });

        // The ready children show, the parent fills the area of the failed one rather than a hole
        assert_eq!(s.backfill, vec![root], "{s:?}");
        assert!(
            s.draw.contains(&1) && s.draw.contains(&3) && !s.draw.contains(&root),
            "{s:?}"
        );
    }

    #[test]
    fn tiles_out_of_view_are_culled() {
        let (tree, root) = tree();
        let mut c = Camera::new(3.06, 50.63, 16.0);

        c.width = 1200.0;
        c.height = 800.0;
        // 0.5° away: nothing of the tileset in view
        c.center = isard_core::view::camera::mercator(3.56, 50.63);

        let s = select(&tree, root, &c.view(), 16.0, &|_| Readiness::Ready);

        assert!(s.draw.is_empty() && s.visible.is_empty());
    }

    #[test]
    fn add_refinement_draws_the_parent_with_its_children() {
        let child = sphere_tile(3.06, 50.63, 800.0, 2.0, r#","content":{"uri":"a.glb"}"#);
        let root = sphere_tile(
            3.06,
            50.63,
            3000.0,
            64.0,
            &format!(r#","refine":"ADD","content":{{"uri":"r.glb"}},"children":[{child}]"#),
        );
        let tree = tileset(&root);

        assert!(!tree.nodes[0].replace && !tree.nodes[1].replace, "children inherit ADD");

        let s = select(&tree, 0, &view(16.0), 16.0, &|_| Readiness::Ready);

        assert_eq!(s.draw, vec![0, 1]);
        assert_eq!(s.backfill, Vec::<usize>::new());
    }

    #[test]
    fn several_contents_load_and_draw_together() {
        let root = sphere_tile(
            3.06,
            50.63,
            3000.0,
            64.0,
            r#","contents":[{"uri":"a.glb"},{"uri":"b.b3dm"},{"uri":"c.vctr"}]"#,
        );
        let tree = tileset(&root);

        assert_eq!(tree.nodes.len(), 3);
        assert_eq!(
            tree.nodes[0].content,
            Content::Mesh("https://example.org/t/a.glb".into())
        );
        assert_eq!(tree.nodes[0].companions, [1, 2]);
        assert_eq!(
            tree.nodes[1].content,
            Content::Mesh("https://example.org/t/b.b3dm".into())
        );
        assert_eq!(tree.nodes[2].content, Content::Unsupported);

        // Both meshes requested; drawn only once both are ready (the vector tile, unsupported, stays empty)
        let pending = |i: usize| if i == 2 { Readiness::Empty } else { Readiness::Pending };
        let s = select(&tree, 0, &view(16.0), 16.0, &pending);

        assert_eq!(s.request, [0, 1]);
        assert_eq!(s.draw, Vec::<usize>::new());

        let half = |i: usize| match i {
            0 => Readiness::Ready,
            1 => Readiness::Pending,
            _ => Readiness::Empty,
        };
        let s = select(&tree, 0, &view(16.0), 16.0, &half);

        assert_eq!((s.draw.len(), s.request.as_slice()), (0, &[1][..]));

        let s = select(&tree, 0, &view(16.0), 16.0, &|i| {
            if i == 2 { Readiness::Empty } else { Readiness::Ready }
        });

        assert_eq!(s.draw, [0, 1]);
        assert_eq!(s.visible, [0, 1, 2], "no duplicates");
    }

    #[test]
    fn the_far_side_of_the_globe_is_culled() {
        // On the globe: a tile at Lille and one at its antipode, both under an ADD root covering the Earth
        let near = sphere_tile(3.06, 50.63, 1000.0, 1e5, r#","content":{"uri":"near.glb"}"#);
        let far = sphere_tile(-176.94, -50.63, 1000.0, 1e5, r#","content":{"uri":"far.glb"}"#);
        let root = format!(
            r#"{{"boundingVolume":{{"sphere":[0,0,0,7000000]}},"geometricError":1e7,"refine":"ADD","children":[{near},{far}]}}"#
        );
        let tree = tileset(&root);
        let mut c = Camera::new(3.06, 50.63, 2.0);

        c.width = 1200.0;
        c.height = 800.0;
        c.globe = true;

        let s = select(&tree, 0, &c.view(), 16.0, &|i| {
            if i == 0 { Readiness::Empty } else { Readiness::Pending }
        });

        assert!(s.request.contains(&1) && !s.request.contains(&2), "{s:?}");
        assert!(!s.visible.contains(&2));
    }
}
