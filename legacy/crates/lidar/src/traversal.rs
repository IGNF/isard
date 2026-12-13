//! The traversal of a point cloud's octrees for a view (one per file: a cloud of many files, a survey cut in tiles,
//! is traversed as one): nodes taken by priority (their screen-space error, more for those near the middle of the
//! screen), whatever their file, each refined while the spacing of its points covers more than `max_error` pixels,
//! until the point budget is spent (as Potree does). Points refine additively: a node's points stay drawn under its
//! children's. What is visible and not loaded is requested in the same order, the pages of the hierarchy first
//! reached. A cloud cut in files opens those nearest the view's center (`nearest`).

use crate::copc::{Content, Hierarchy};
use glam::DVec3;
use isard_core::loading::Readiness;
use isard_graphic_engine::streaming::Frustum;
use isard_layers::lidar::files::PointCloudFile;
use isard_map::camera::View;
use std::cmp::Ordering;
use std::collections::{BinaryHeap, HashMap};

/// A node of one of the trees: the tree's key (as `select` is given it) and its index in its `Hierarchy::nodes`
pub type NodeId = (usize, usize);

/// What the traversal selected for a view; kept from frame to frame (`select` clears it)
#[derive(Default, Debug)]
pub struct Selection {
    /// Nodes to draw, by priority, and the level their points are sized at: the deepest level drawn below each that
    /// covers it whole (its own depth when a child is missing)
    pub draw: Vec<(NodeId, u32)>,
    /// Nodes whose chunk to load, by priority
    pub request: Vec<NodeId>,
    /// Nodes whose hierarchy page to load, by priority
    pub pages: Vec<NodeId>,
    /// The nodes of the selection, drawn or not (their downloads are kept)
    pub visible: Vec<NodeId>,
    /// Points of the selection, loaded or not
    pub points: u64,
}

/// A node in the queue: its priority and id
struct Queued(f64, NodeId);

impl PartialEq for Queued {
    fn eq(&self, other: &Self) -> bool {
        self.cmp(other) == Ordering::Equal
    }
}

impl Eq for Queued {}

impl PartialOrd for Queued {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for Queued {
    fn cmp(&self, other: &Self) -> Ordering {
        // The lower id first among equals: the same selection from frame to frame
        self.0.total_cmp(&other.0).then(other.1.cmp(&self.1))
    }
}

/// Selects the nodes to draw and to load for a view among `trees` (each with its key), into `out` (cleared first).
/// `max_error`: the spacing of the points (CSS pixels) above which a node is refined; `budget`: the points selected at
/// most (the first node always)
pub fn select(
    trees: &[(usize, &Hierarchy)],
    view: &View,
    max_error: f64,
    budget: u64,
    ready: &dyn Fn(NodeId) -> Readiness,
    out: &mut Selection,
) {
    out.draw.clear();
    out.request.clear();
    out.pages.clear();
    out.visible.clear();
    out.points = 0;

    let frustum = view.frustum();
    let by_key: HashMap<usize, &Hierarchy> = trees.iter().copied().collect();
    let mut queue: BinaryHeap<Queued> = trees
        .iter()
        .filter_map(|&(key, tree)| measure(tree, 0, view, &frustum).map(|(_, priority)| Queued(priority, (key, 0))))
        .collect();
    let mut drawn = HashMap::new();

    while let Some(Queued(_, id)) = queue.pop() {
        let (key, i) = id;
        let tree = by_key[&key];
        let node = &tree.nodes[i];

        match node.content {
            Content::Page(_) => {
                out.pages.push(id);
                out.visible.push(id);
                continue;
            }
            Content::Points { count, .. } => {
                if out.points > 0 && out.points + u64::from(count) > budget {
                    break;
                }
                out.points += u64::from(count);
                out.visible.push(id);

                match ready(id) {
                    Readiness::Ready => {
                        drawn.insert(id, out.draw.len());
                        out.draw.push((id, node.key.depth));
                    }
                    Readiness::Pending => out.request.push(id),
                    // Refused for good (`setAllowedOrigins`), or waiting before a new attempt
                    Readiness::Empty | Readiness::Unavailable => {}
                }
            }
            Content::Empty => {}
        }

        let Some((error, _)) = measure(tree, i, view, &frustum) else {
            continue;
        };

        if error <= max_error {
            continue;
        }

        for &child in &node.children {
            if let Some((_, priority)) = measure(tree, child, view, &frustum) {
                queue.push(Queued(priority, (key, child)));
            }
        }
    }

    // The size level of each node drawn, from the nodes drawn below it
    for k in 0..out.draw.len() {
        let ((key, i), _) = out.draw[k];

        out.draw[k].1 = level(by_key[&key], key, i, &drawn);
    }
}

/// The nodes drawn lately, kept drawn a while (`hold`) once out of the selection: as the camera moves, a node at the
/// edge of the budget or of the view leaves the selection for a frame and comes back the next, a whole tile of points
/// blinking (the more so as the frames are slow)
#[derive(Default, Debug)]
pub struct Held {
    /// Each node drawn lately, the level its points are sized at and until when it stays drawn (ms), in the order
    /// first drawn (a few hundred at most: a list is enough)
    nodes: Vec<(NodeId, u32, f64)>,
}

impl Held {
    /// The nodes of `draw` held until `now + hold`; those held, out of it and still ready, drawn after it. Whether
    /// any is drawn so (a frame to come takes them away)
    pub fn apply(
        &mut self,
        draw: &mut Vec<(NodeId, u32)>,
        now: f64,
        hold: f64,
        ready: &dyn Fn(NodeId) -> Readiness,
    ) -> bool {
        let selected = draw.len();

        for &(id, level) in draw.iter() {
            match self.nodes.iter_mut().find(|(held, ..)| *held == id) {
                Some(node) => *node = (id, level, now + hold),
                None => self.nodes.push((id, level, now + hold)),
            }
        }
        self.nodes
            .retain(|&(id, _, until)| now < until && ready(id) == Readiness::Ready);

        for &(id, level, _) in &self.nodes {
            if !draw[..selected].iter().any(|&(d, _)| d == id) {
                draw.push((id, level));
            }
        }

        draw.len() > selected
    }

    /// Forgets the nodes of the tree `key` (its file closed: its slot may hold another)
    pub fn forget(&mut self, key: usize) {
        self.nodes.retain(|&((k, _), ..)| k != key);
    }
}

/// The deepest level drawn below a drawn node (of the tree `key`) that covers it whole: its own depth if a child
/// holding points is not drawn
fn level(tree: &Hierarchy, key: usize, i: usize, drawn: &HashMap<NodeId, usize>) -> u32 {
    let depth = tree.nodes[i].key.depth;
    let mut deepest = u32::MAX;

    for &child in &tree.nodes[i].children {
        match cover(tree, key, child, drawn) {
            Some(l) => deepest = deepest.min(l),
            None => return depth,
        }
    }

    if deepest == u32::MAX { depth } else { deepest }
}

/// The level a child covers its cube down to: None if points there are not drawn, `u32::MAX` if it holds none
fn cover(tree: &Hierarchy, key: usize, child: usize, drawn: &HashMap<NodeId, usize>) -> Option<u32> {
    let node = &tree.nodes[child];

    match node.content {
        Content::Points { .. } => drawn
            .contains_key(&(key, child))
            .then(|| level(tree, key, child, drawn)),
        Content::Page(_) => None,
        Content::Empty => node.children.iter().try_fold(u32::MAX, |deepest, &grandchild| {
            cover(tree, key, grandchild, drawn).map(|l| deepest.min(l))
        }),
    }
}

/// Screen-space error (CSS pixels: the spacing of the node's points at its distance) and priority of a visible node;
/// None out of the view
fn measure(tree: &Hierarchy, i: usize, view: &View, frustum: &Frustum) -> Option<(f64, f64)> {
    let node = &tree.nodes[i];
    let center = view.geodetic(node.geodetic);
    let scale = view.pixels_per_metre(node.geodetic.y);
    let radius = node.radius * scale;

    if !frustum.reaches_sphere(center, radius) || view.behind_horizon(center, radius) {
        return None;
    }

    let distance = (center.distance(view.eye) - radius).max(1e-6);
    let error = node.spacing * scale * view.center_distance / distance;
    // Nearer the middle of the screen first: the angle from the line of sight (the eye to the center)
    let sight = (DVec3::new(0.0, 0.0, view.lift) - view.eye).normalize_or_zero();
    let angle = sight
        .dot((center - view.eye).normalize_or_zero())
        .clamp(-1.0, 1.0)
        .acos();

    Some((error, error / (1.0 + 2.0 * angle)))
}

/// The squared distance of a file open is divided by this: twice as far, it still goes before a file not open (closed,
/// then opened and its hierarchy fetched again, as the camera goes to and fro)
pub const OPEN_BOOST: f64 = 4.0;

/// The squared distance from `center` (longitude, latitude) to the middle of a box, in degrees of latitude
fn distance2([lon, lat]: [f64; 2], [west, south, east, north]: [f64; 4]) -> f64 {
    let dx = (f64::midpoint(west, east) - lon) * lat.to_radians().cos();
    let dy = f64::midpoint(south, north) - lat;

    dx * dx + dy * dy
}

/// The URLs of the files of a cloud cut in tiles to open among `found` (those over the view): the `max` nearest
/// `center`, those in `open` nearer by `OPEN_BOOST`, the nearest first
#[must_use]
pub fn nearest(found: &[PointCloudFile], center: [f64; 2], open: &[String], max: usize) -> Vec<String> {
    let mut ranked: Vec<(f64, &str)> = found
        .iter()
        .map(|file| {
            let boost = if open.contains(&file.url) { OPEN_BOOST } else { 1.0 };

            (distance2(center, file.bbox) / boost, file.url.as_str())
        })
        .collect();

    ranked.sort_by(|a, b| a.0.total_cmp(&b.0));
    ranked.into_iter().take(max).map(|(_, url)| url.to_owned()).collect()
}
