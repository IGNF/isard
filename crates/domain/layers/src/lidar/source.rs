//! Domain · lidar — the source of a point cloud's tree (`graphic-engine::streaming::Source`): the nodes read, by their
//! key (`streaming::KeyedSlots`), each with what the tree does not hold of it: its sphere in longitude, latitude and
//! height (what the view measures it by, `map::camera::volumes`), its file, its place in the file's octree, its chunk.
//! Does not know how a node's bytes are fetched or decoded, nor how its points are drawn.
//!
//! A cloud of one file has its head for root. A cloud cut in files has them as nodes of the tree (the loading of a
//! node gives a content or its children), as a tileset has its external tilesets:
//! - `LiDAR HD`'s: a quadtree of Web Mercator tiles down to the cells of its index (`lidar_hd::INDEX_ZOOM`), each cell's
//!   content the vector tile listing its files;
//! - the page's own (`Files::Asked`): the same quadtree down to the cells of the zoom it names, each cell's content
//!   the files the page gives for its box;
//! - a Virtual Point Cloud's: its files read at once, the root's content.
//!
//! Each file is a footprint opened once its error counts on screen (its root's spacing, guessed from its side before
//! its head is read: `ROOT_CELLS`), its one child its head. The head's content gives the root's hierarchy page, a page's
//! content the node it stands for with the nodes under it that the page lists (`spatial::CHILDREN_IN_CONTENT`), the
//! deeper pages as nodes of their own. A node's weight is its points, known as soon as its entry is read
//! (`Source::weight`). A file cut by the index's cells is one node, under the cell that read it first: the cells that
//! read it after grow its footprint, and the box of the cell holding it, so that it is reached wherever it shows.
//!
//! The nodes a hierarchy page gave are let go once the source holds many and the page is long out of view (`forget`,
//! asked by the streaming), and the page is downloaded again when it is back. The files stay, with their head: a few
//! nodes each, and a cell let go would take with it the files that its neighbors list too.

use super::copc::{Entry as PageEntry, Info, Key, Page};
use super::files::PointCloudFile;
use super::files::lidar_hd::{INDEX_ZOOM, LIDAR_HD_FILE_SIDE};
use super::frame::{self, Units};
use crate::xyz::reprojection::eastward;
use glam::DVec3;
use isard_geodesy::body::{self as geodesy, Body};
use isard_geodesy::crs::lon_lat;
use isard_geodesy::crs::mercator;
use isard_graphic_engine::spatial::{CHILDREN_IN_CONTENT, HAS_CONTENT, Node, REFINE_ADD};
use isard_graphic_engine::streaming::{KeyedSlots, Source};
use isard_map::camera::tiles::{self, TileId};
use isard_map::camera::volumes::{OrientedBox, Volume};
use std::collections::{BTreeMap, HashMap, HashSet};

/// Most nodes held of a file's octree: a page past it is refused
const MAX_NODES: usize = 1 << 20;

/// The cells across an octree's root, which the spacing of its points is its side over: a file's error before its head
/// is read (Potree's 128; `LiDAR HD`'s COPC files have 147, an EPT 256: a file is opened a little early rather than late)
const ROOT_CELLS: f64 = 128.0;

/// Tiles of the quadtree up to this side (metres) are measured by their box on the ground besides their sphere: larger
/// ones are too curved to be one
const LARGEST_BOX: f64 = 200_000.0;

/// The bit telling a tile of the quadtree's key from a node read, whose key never has it (`streaming::KeyedSlots`)
const TILE: u64 = 1 << 63;

/// Where a point cloud's files come from
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Files {
    /// One file: a COPC file, an EPT's `ept.json`, a Potree's `metadata.json` or `cloud.js`
    One(String),
    /// The files of a Virtual Point Cloud at a URL (a `data:` URL holds one)
    Vpc(String),
    /// The IGN's `LiDAR HD` over France, its files listed by the cells of its index
    LidarHd,
    /// The page's (or the application's) own, asked for each cell of the quadtree at `zoom`
    Asked {
        /// The zoom of the cells
        zoom: u32,
    },
}

/// What is loaded for a node, as the layer fetches it
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Content<'a> {
    /// The files of a cell (a tile at the cells' zoom, and its box: west, south, east, north, degrees): `LiDAR HD`'s index
    /// tile, or the page's own files there
    Cell {
        /// Zoom, column and row
        tile: (u32, u32, u32),
        /// West, south, east, north (degrees)
        bbox: [f64; 4],
    },
    /// The Virtual Point Cloud at a URL
    Vpc(&'a str),
    /// The head of file `file` (`url`): a COPC file's header and VLRs, an EPT's or a Potree's metadata
    Head {
        /// The file's number in the source
        file: usize,
        /// Its URL
        url: &'a str,
    },
    /// The hierarchy page `page` of file `file`, which node `key` and those under it are in
    Page {
        /// The file's number in the source
        file: usize,
        /// The node it stands for
        key: Key,
        /// Where it is
        page: Page,
    },
    /// The points of node `key` of file `file`: `count` of them, in `size` bytes at `offset`
    Points {
        /// The file's number in the source
        file: usize,
        /// The node
        key: Key,
        /// Where its chunk is
        offset: u64,
        /// Bytes of its chunk
        size: u32,
        /// Points of its chunk
        count: u32,
    },
}

/// What a node of the tree stands for
#[derive(Clone, Copy, Debug, PartialEq)]
enum EntryKind {
    /// The Virtual Point Cloud listing the files: its content
    Vpc,
    /// A file's footprint: opened once its error counts on screen, its one child its head
    Footprint { file: usize },
    /// A file's head: its content, its child the root's hierarchy page
    Head { file: usize },
    /// A hierarchy page standing for node `key` of the file's octree
    Page { file: usize, key: Key, page: Page },
    /// A node of the file's octree, its points (none when `count` is 0)
    Points {
        file: usize,
        key: Key,
        offset: u64,
        size: u32,
        count: u32,
    },
}

/// A node read
struct Entry {
    kind: EntryKind,
    /// Longitude, latitude (degrees) and height (metres) of its sphere's center
    center: DVec3,
    /// Its sphere's radius (metres); infinite for a node everywhere (a file's head before it is read)
    radius: f64,
    /// Its geometric error (metres)
    error: f64,
    /// Its footprint on the ground (west, south, east, north, degrees), measured as a box besides its sphere: a file
    /// before its head is read
    ground: Option<[f64; 4]>,
    /// Its children, by key
    children: Vec<u64>,
    /// Its content read into its children (a page, a head, the cell's or the VPC's files): read again, it gives the
    /// same ones
    read: bool,
}

/// A file of the cloud
struct File {
    url: String,
    /// Its octree's cube and spacing, once its head is read
    info: Option<Info>,
    /// What its CRS gives of its units, once its head is read
    units: Option<Units>,
    /// Nodes of its octree held
    nodes: usize,
    /// Its footprint's node, for a cloud cut in files
    footprint: Option<u64>,
    /// The cell of the quadtree that read it first, holding its footprint
    cell: Option<u64>,
}

/// The nodes read of a point cloud's tree
pub struct PointCloudSource {
    files_from: Files,
    entries: KeyedSlots<Entry>,
    files: Vec<File>,
    /// The files by URL: a file listed by several cells is one
    by_url: HashMap<String, usize>,
    /// The footprints each cell of the quadtree read, by its key: read again, it gives the same ones
    cells: HashMap<u64, Vec<u64>>,
    /// The boxes of the quadtree's tiles grown past their own to hold the files their cells read (west, south, east,
    /// north, degrees), by key
    grown: HashMap<u64, [f64; 4]>,
    /// `MAX_NODES` (fewer in the tests)
    max_nodes: usize,
}

impl PointCloudSource {
    /// The source of a cloud's files from `files`, nothing read yet
    #[must_use]
    pub fn new(files: Files) -> Self {
        let mut source = Self {
            files_from: files,
            entries: KeyedSlots::default(),
            files: Vec::new(),
            by_url: HashMap::new(),
            cells: HashMap::new(),
            grown: HashMap::new(),
            max_nodes: MAX_NODES,
        };

        match &source.files_from {
            Files::One(url) => {
                let file = source.add_file(url.clone());

                source.push(EntryKind::Head { file }, Volume::EVERYWHERE, None);
            }
            Files::Vpc(_) => {
                source.push(EntryKind::Vpc, Volume::EVERYWHERE, None);
            }
            Files::LidarHd | Files::Asked { .. } => {}
        }

        source
    }

    /// Where its files come from
    #[must_use]
    pub fn files_from(&self) -> &Files {
        &self.files_from
    }

    /// What is loaded for node `key`; None for a node with nothing to load
    #[must_use]
    pub fn content(&self, key: u64) -> Option<Content<'_>> {
        if key & TILE != 0 {
            let tile = tile_of(key);

            return (tile.0 == self.cell_zoom()?).then(|| Content::Cell {
                tile,
                bbox: tile_box(tile),
            });
        }

        match self.entries.get(key)?.kind {
            EntryKind::Vpc => match &self.files_from {
                Files::Vpc(url) => Some(Content::Vpc(url)),
                _ => None,
            },
            EntryKind::Footprint { .. } | EntryKind::Points { count: 0, .. } => None,
            EntryKind::Head { file } => Some(Content::Head {
                file,
                url: &self.files[file].url,
            }),
            EntryKind::Page { file, key, page } => Some(Content::Page { file, key, page }),
            EntryKind::Points {
                file,
                key,
                offset,
                size,
                count,
            } => Some(Content::Points {
                file,
                key,
                offset,
                size,
                count,
            }),
        }
    }

    /// The volume of node `key`, as the view measures it
    #[must_use]
    pub fn volume(&self, key: u64) -> Volume {
        if key & TILE != 0 {
            let tile = tile_of(key);
            let bbox = self.grown.get(&key).copied().unwrap_or_else(|| tile_box(tile));

            return ground_volume(bbox, self.cell_error(bbox));
        }

        let entry = &self.entries[key];

        Volume {
            center: entry.center,
            radius: entry.radius,
            error: entry.error,
            oriented: entry.ground.and_then(ground_box),
            on_ground: entry.ground.is_some(),
        }
    }

    /// The URL of file `file`
    #[must_use]
    pub fn url(&self, file: usize) -> &str {
        &self.files[file].url
    }

    /// The URLs of the files whose head is read, the first read first
    pub fn files_open(&self) -> impl Iterator<Item = &str> {
        self.files
            .iter()
            .filter(|file| file.info.is_some())
            .map(|file| file.url.as_str())
    }

    /// The nodes of the octrees held
    #[must_use]
    pub fn known(&self) -> usize {
        self.files.iter().map(|file| file.nodes).sum()
    }

    /// The cube of node `key` of a file's octree (minimum corner and side, CRS units) and the units of its file's CRS,
    /// to position its points (`frame::node_grid`); None for a node of no octree
    #[must_use]
    pub fn cube(&self, key: u64) -> Option<(([f64; 3], f64), Units)> {
        let (EntryKind::Points { file, key, .. } | EntryKind::Page { file, key, .. }) =
            self.entries.get(key)?.kind
        else {
            return None;
        };
        let file = &self.files[file];

        Some((key.cube(file.info.as_ref()?), file.units?))
    }

    /// The spacing of the points of node `key` (metres) `levels` below it (`renderer::points::size_level`), and the
    /// latitude of its center; None for a node of no octree
    #[must_use]
    pub fn spacing(&self, key: u64, levels: u32) -> Option<(f64, f64)> {
        let entry = self.entries.get(key)?;
        let EntryKind::Points { key: node, .. } = entry.kind else {
            return None;
        };
        let deeper = levels.min(31 - node.depth.min(31));

        Some((entry.error / f64::from(1u32 << deeper), entry.center.y))
    }

    /// Reads the files of node `key`'s content (a cell's, the VPC's) into its children: a footprint each, but those
    /// another cell read first (their footprint grown by this one's, with the cells holding it)
    pub fn read_files(&mut self, key: u64, files: Vec<PointCloudFile>) -> Vec<Node> {
        let cell = key & TILE != 0;
        let read = if cell {
            self.cells.get(&key)
        } else {
            let entry = &self.entries[key];

            entry.read.then_some(&entry.children)
        };

        if let Some(children) = read {
            return self.nodes(&children.clone());
        }

        let mut children = Vec::new();

        for PointCloudFile { url, bbox } in files {
            let bbox = eastward(bbox);

            if let Some(&file) = self.by_url.get(&url) {
                self.grow_footprint(file, bbox);
                continue;
            }

            let file = self.add_file(url);
            let side = side_metres(bbox);
            let volume = ground_volume(bbox, side / ROOT_CELLS);
            let footprint = self.push(EntryKind::Footprint { file }, volume, Some(bbox));
            let head = self.push(EntryKind::Head { file }, volume, Some(bbox));

            self.entries[footprint].children.push(head);
            self.files[file].footprint = Some(footprint);
            self.files[file].cell = cell.then_some(key);
            children.push(footprint);
        }

        if cell {
            self.cells.insert(key, children.clone());
        } else {
            let entry = &mut self.entries[key];

            entry.children.clone_from(&children);
            entry.read = true;
        }

        self.nodes(&children)
    }

    /// Reads the head of node `key`'s file: its octree's cube and spacing (`info`), what its CRS gives of its units
    /// (`units`), its x, y pairs to longitudes and latitudes (`inverse`). Its child, the root's hierarchy page; its
    /// footprint's sphere and error become the root's
    ///
    /// # Errors
    ///
    /// `inverse`'s, or a node that is no file's head
    pub fn read_head(
        &mut self,
        key: u64,
        info: Info,
        units: Units,
        inverse: impl Fn(&[f64]) -> Result<Vec<f64>, String>,
    ) -> Result<Vec<Node>, String> {
        let EntryKind::Head { file } = self.entries.get(key).ok_or("no such node")?.kind else {
            return Err("not a file's head".into());
        };

        if self.entries[key].read {
            return Ok(self.nodes(&self.entries[key].children.clone()));
        }

        let (cube, side) = Key::ROOT.cube(&info);
        let center = [0, 1, 2].map(|i| cube[i] + side / 2.0);
        let geodetic = frame::geodetic(&[center], &units, inverse)?[0];
        let (radius, error) = sphere(&info, &units, Key::ROOT);
        let root = Volume {
            center: geodetic,
            radius,
            error,
            oriented: None,
            on_ground: false,
        };
        let page = self.push(
            EntryKind::Page {
                file,
                key: Key::ROOT,
                page: info.root_page,
            },
            root,
            None,
        );

        self.files[file].info = Some(info);
        self.files[file].units = Some(units);
        self.files[file].nodes = 0;
        // The head and its footprint now measured as the root they hold
        for node in std::iter::once(key).chain(self.files[file].footprint) {
            let entry = &mut self.entries[node];

            (entry.center, entry.radius, entry.error, entry.ground) = (geodetic, radius, error, None);
        }
        self.entries[key].children = vec![page];
        self.entries[key].read = true;

        Ok(self.nodes(&[page]))
    }

    /// Reads node `key`'s hierarchy page, its `entries` (`copc::parse_page`, `ept::parse_hierarchy`, …): its child,
    /// the node it stands for, with the nodes under it the page lists (those of another subtree left out, those
    /// missing between an entry and its node added empty), each placed by the file's CRS (`inverse`, once for all);
    /// a deeper page a node of its own
    ///
    /// # Errors
    ///
    /// `inverse`'s, a node that is no page, a page naming a node out of its level (or past `copc::MAX_DEPTH`), or one
    /// that would take the file's octree past `MAX_NODES`: nothing is read, the page has no child
    pub fn read_page(
        &mut self,
        key: u64,
        entries: &[PageEntry],
        inverse: impl Fn(&[f64]) -> Result<Vec<f64>, String>,
    ) -> Result<Vec<Node>, String> {
        let EntryKind::Page { file, key: top, .. } = self.entries.get(key).ok_or("no such node")?.kind else {
            return Err("not a hierarchy page".into());
        };

        if self.entries[key].read {
            return Ok(self.nodes(&self.entries[key].children.clone()));
        }
        // Read once, whatever happens: the page gives what it says, or nothing
        self.entries[key].read = true;

        let (Some(info), Some(units)) = (self.files[file].info, self.files[file].units) else {
            return Err("a page of a file whose head is not read".into());
        };
        let listed = page_nodes(file, top, entries)?;

        if self.files[file].nodes.saturating_add(listed.len()) > self.max_nodes {
            return Err(format!("point cloud: more than {} nodes", self.max_nodes));
        }

        let centers: Vec<[f64; 3]> = listed
            .keys()
            .map(|node| {
                let (min, side) = node.cube(&info);

                [0, 1, 2].map(|i| min[i] + side / 2.0)
            })
            .collect();
        let placed = frame::geodetic(&centers, &units, inverse)?;
        let mut index: HashMap<Key, u64> = HashMap::new();

        // Parents first (the keys by depth): each node under the one above it
        for ((&node, &kind), center) in listed.iter().zip(placed) {
            let (radius, error) = sphere(&info, &units, node);
            let volume = Volume {
                center,
                radius,
                error,
                oriented: None,
                on_ground: false,
            };
            let child = self.push(kind, volume, None);

            if let Some(parent) = node.parent().and_then(|p| index.get(&p)) {
                self.entries[*parent].children.push(child);
            }
            index.insert(node, child);
        }

        self.files[file].nodes += listed.len();

        let children: Vec<u64> = index.get(&top).copied().into_iter().collect();

        self.entries[key].children.clone_from(&children);

        Ok(self.nodes(&children))
    }

    /// Lets go of the nodes read from the content of node `key`, a hierarchy page, those of the pages under it
    /// included. They left the tree (`streaming::Work::forgotten`), and `read_page` reads them again
    pub fn forget(&mut self, key: u64) {
        let Some(entry) = self.entries.get_mut(key) else {
            return;
        };
        let EntryKind::Page { file, .. } = entry.kind else {
            return;
        };
        let mut below = std::mem::take(&mut entry.children);

        entry.read = false;
        while let Some(entry) = below.pop().and_then(|key| self.entries.remove(key)) {
            below.extend(entry.children);
            self.files[file].nodes -= 1;
        }
    }

    /// The zoom of the cells of the quadtree, for a cloud cut by them
    fn cell_zoom(&self) -> Option<u32> {
        match self.files_from {
            Files::LidarHd => Some(INDEX_ZOOM),
            Files::Asked { zoom } => Some(zoom),
            Files::One(_) | Files::Vpc(_) => None,
        }
    }

    /// The error of a tile of the quadtree over `bbox`: a file's under it (`LiDAR HD`'s square kilometre, a cell's side
    /// for the page's own files), so that a cell is read once its files are about to count on screen
    fn cell_error(&self, bbox: [f64; 4]) -> f64 {
        match self.files_from {
            Files::Asked { zoom } => {
                let lat = f64::midpoint(bbox[1], bbox[3]);
                let cell =
                    360.0 / f64::from(1u32 << zoom.min(31)) * Body::EARTH.metres_per_degree() * lat.to_radians().cos();

                cell / ROOT_CELLS
            }
            _ => LIDAR_HD_FILE_SIDE / ROOT_CELLS,
        }
    }

    /// A file of `url`, numbered
    fn add_file(&mut self, url: String) -> usize {
        self.by_url.insert(url.clone(), self.files.len());
        self.files.push(File {
            url,
            info: None,
            units: None,
            nodes: 0,
            footprint: None,
            cell: None,
        });

        self.files.len() - 1
    }

    /// The footprint of file `file` grown by `bbox`, another cell's part of it, and the boxes of the cell holding it
    /// and the tiles above it grown to hold it
    fn grow_footprint(&mut self, file: usize, bbox: [f64; 4]) {
        let File {
            footprint, cell, info, ..
        } = self.files[file];

        if let Some(footprint) = footprint
            && info.is_none()
        {
            let grown = union(self.entries[footprint].ground.unwrap_or(bbox), bbox);
            let volume = ground_volume(grown, side_metres(grown) / ROOT_CELLS);

            let nodes: Vec<u64> = std::iter::once(footprint)
                .chain(self.entries[footprint].children.iter().copied())
                .collect();

            for node in nodes {
                let entry = &mut self.entries[node];

                (entry.center, entry.radius, entry.error, entry.ground) =
                    (volume.center, volume.radius, volume.error, Some(grown));
            }
        }

        let Some(mut tile) = cell.map(tile_of) else {
            return;
        };

        loop {
            let key = tile_key(tile);
            let own = self.grown.get(&key).copied().unwrap_or_else(|| tile_box(tile));

            self.grown.insert(key, union(own, bbox));
            if tile.0 == 0 {
                break;
            }
            tile = (tile.0 - 1, tile.1 / 2, tile.2 / 2);
        }
    }

    /// A node read, its key
    fn push(&mut self, kind: EntryKind, volume: Volume, ground: Option<[f64; 4]>) -> u64 {
        self.entries.insert(Entry {
            kind,
            center: volume.center,
            radius: volume.radius,
            error: volume.error,
            ground,
            children: Vec::new(),
            read: false,
        })
    }

    /// The tree's nodes of `keys`
    fn nodes(&self, keys: &[u64]) -> Vec<Node> {
        keys.iter().map(|&key| self.node(key)).collect()
    }

    /// The tree's node of `key`: its sphere about the Earth's center, its error, what it holds
    fn node(&self, key: u64) -> Node {
        let volume = self.volume(key);
        let flags = match self.content(key) {
            Some(Content::Points { .. }) => HAS_CONTENT,
            Some(_) => HAS_CONTENT | CHILDREN_IN_CONTENT,
            None => 0,
        };
        let center = if volume.radius.is_finite() {
            geodesy::to_ecef(volume.center.x, volume.center.y, volume.center.z)
        } else {
            DVec3::ZERO
        };

        Node {
            key,
            bounds: [center.x as f32, center.y as f32, center.z as f32, volume.radius as f32],
            error: volume.error as f32,
            // A point cloud refines by adding: a node's points stay drawn under its children's
            flags: REFINE_ADD | flags,
        }
    }
}

impl Source for PointCloudSource {
    fn roots(&self, out: &mut Vec<Node>) {
        if self.cell_zoom().is_some() {
            out.push(self.node(tile_key((0, 0, 0))));
        } else {
            out.push(self.node(0));
        }
    }

    fn children(&self, key: u64, out: &mut Vec<Node>) {
        if key & TILE != 0 {
            let (z, x, y) = tile_of(key);

            if self.cell_zoom().is_some_and(|cells| z < cells) {
                for (dx, dy) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
                    out.push(self.node(tile_key((z + 1, 2 * x + dx, 2 * y + dy))));
                }
            }
            return;
        }

        out.extend(
            self.entries[key]
                .children
                .iter()
                .map(|&child| self.node(child)),
        );
    }

    fn weight(&self, key: u64) -> usize {
        match self.content(key) {
            Some(Content::Points { count, .. }) => count as usize,
            _ => 0,
        }
    }

    fn read_nodes(&self) -> usize {
        self.entries.len()
    }

    /// The hierarchy pages (`forget`)
    fn may_forget(&self, key: u64) -> bool {
        matches!(self.content(key), Some(Content::Page { .. }))
    }
}

/// The nodes a page of node `top` of file `file` lists, parents first (by depth), each made into what it is: its entry's
/// points, a page of its own (but `top`'s), or nothing (a node missing between an entry and `top`, an entry of no
/// points). Entries outside `top`'s subtree, and under a deeper page (in that page), are left out; of a node listed
/// twice, the first entry holding something counts. An error on a key out of the octree, whatever the format: the
/// ancestors of each are walked, and its position shifted by its depth
fn page_nodes(file: usize, top: Key, entries: &[PageEntry]) -> Result<BTreeMap<Key, EntryKind>, String> {
    if let Some(entry) = entries.iter().find(|entry| !entry.key.in_octree()) {
        return Err(format!("a node out of its level: {:?}", entry.key));
    }

    let empty = |key: Key| EntryKind::Points {
        file,
        key,
        offset: 0,
        size: 0,
        count: 0,
    };
    let pages: HashSet<Key> = entries
        .iter()
        .filter(|e| e.count == -1 && e.key != top && e.key.within(&top))
        .map(|e| e.key)
        .collect();
    // A key's ancestors up to `top` looked up, not every page tested: an EPT page lists tens of thousands of entries and
    // as many pages below it, which a test of each entry against each page took seconds to go through
    let under_page = |key: &Key| {
        std::iter::successors(key.parent(), Key::parent)
            .take_while(|ancestor| ancestor.depth > top.depth)
            .any(|ancestor| pages.contains(&ancestor))
    };
    // Ordered as keys are, by depth first: a parent before its children
    let mut nodes: BTreeMap<Key, EntryKind> = BTreeMap::new();

    nodes.insert(top, empty(top));
    for e in entries.iter().filter(|e| e.key.within(&top) && !under_page(&e.key)) {
        let kind = match e.count {
            -1 if e.key != top && e.size > 0 => EntryKind::Page {
                file,
                key: e.key,
                page: Page {
                    offset: e.offset,
                    size: u64::from(e.size),
                },
            },
            1.. if e.size > 0 => EntryKind::Points {
                file,
                key: e.key,
                offset: e.offset,
                size: e.size,
                count: e.count.unsigned_abs(),
            },
            _ => empty(e.key),
        };
        let listed = nodes.entry(e.key).or_insert(kind);

        if *listed == empty(e.key) {
            *listed = kind;
        }

        // The nodes between it and `top`, empty where not listed
        let mut above = e.key.parent().filter(|_| e.key != top);

        while let Some(key) = above {
            nodes.entry(key).or_insert_with(|| empty(key));
            above = key.parent().filter(|_| key != top);
        }
    }

    Ok(nodes)
}

/// The radius of the sphere of node `key`'s cube in the octree of `info` and the spacing of its points (metres), with
/// the units of its CRS
fn sphere(info: &Info, units: &Units, key: Key) -> (f64, f64) {
    let half = info.halfsize / f64::from(1u32 << key.depth.min(31));
    let radius = (2.0 * (half * units.metres).powi(2) + (half * units.vertical).powi(2)).sqrt();
    let spacing = info.spacing * units.metres / f64::from(1u32 << key.depth.min(31));

    (radius, spacing)
}

/// How much larger than its tile a sphere on the ground is made: the view's globe is a sphere where the distances are
/// measured on the ellipsoid (0.3 % apart), and a projected plane has its own scale from place to place
const SPHERE_MARGIN: f64 = 1.01;

/// The volume of a footprint on the ground (`bbox`: west, south, east, north, degrees) of geometric error `error`: its
/// sphere, and its box where it is small enough to be one; its height is the ground's, not known here
/// (`Volume::on_ground`)
fn ground_volume(bbox: [f64; 4], error: f64) -> Volume {
    Volume {
        center: ground_center(bbox),
        radius: ground_radius(bbox),
        error,
        oriented: ground_box(bbox),
        on_ground: true,
    }
}

/// The middle of a footprint (longitude, latitude), at height 0
fn ground_center([west, south, east, north]: [f64; 4]) -> DVec3 {
    DVec3::new(f64::midpoint(west, east), f64::midpoint(south, north), 0.0)
}

/// The radius (metres) of the sphere about `ground_center` holding a footprint both on the globe and on the Mercator
/// plane, whose scale grows with the latitude: the distance to its farthest corner, or to the middle of its side when
/// it goes round the Earth. Three positions for a tile of the quadtree, at each traversal; the footprints keep theirs
fn ground_radius(bbox: [f64; 4]) -> f64 {
    let [west, south, _, north] = bbox;
    let center = ground_center(bbox);
    let on_globe = geodesy::to_ecef(center.x, center.y, 0.0);
    let on_plane = mercator(center.x, center.y);
    // The Mercator plane's width (1) is the equator's circumference; at a latitude, a length of the plane covers that
    // length times the cosine of the latitude on the ground
    let plane_metres = Body::EARTH.circumference() * center.y.to_radians().cos();

    [south, center.y, north]
        .map(|lat| {
            let globe = geodesy::to_ecef(west, lat, 0.0).distance(on_globe);
            let plane = mercator(west, lat).distance(on_plane) * plane_metres;

            globe.max(plane)
        })
        .into_iter()
        .fold(0.0, f64::max)
        * SPHERE_MARGIN
}

/// The box of a footprint on the ground, none when it is too large to be one (`LARGEST_BOX`)
fn ground_box(bbox: [f64; 4]) -> Option<OrientedBox> {
    let [west, south, east, north] = bbox;
    let center = ground_center(bbox);
    let half_east = (east - west) / 2.0 * Body::EARTH.metres_per_degree() * center.y.to_radians().cos();
    let half_north = (north - south) / 2.0 * Body::EARTH.metres_per_degree();

    (half_east.max(half_north) * 2.0 <= LARGEST_BOX).then_some(OrientedBox {
        center,
        axes: [DVec3::X * half_east, DVec3::Y * half_north, DVec3::ZERO],
    })
}

/// The larger side of a footprint (metres)
fn side_metres([west, south, east, north]: [f64; 4]) -> f64 {
    let lat = f64::midpoint(south, north);

    ((east - west) * lat.to_radians().cos()).max(north - south) * Body::EARTH.metres_per_degree()
}

/// The box holding two boxes (west, south, east, north)
fn union(a: [f64; 4], b: [f64; 4]) -> [f64; 4] {
    [a[0].min(b[0]), a[1].min(b[1]), a[2].max(b[2]), a[3].max(b[3])]
}

/// The key of a tile of the quadtree: the shared packing of its level, column and row, with the `TILE` bit
fn tile_key((z, x, y): (u32, u32, u32)) -> u64 {
    TILE | tiles::tile_key(level(z), x, y)
}

/// The tile of a key (`tile_key`)
fn tile_of(key: u64) -> (u32, u32, u32) {
    let (z, x, y) = tiles::key_tile(key & !TILE);

    (u32::from(z), x, y)
}

/// The box of a Web Mercator tile: west, south, east, north (degrees)
fn tile_box((z, x, y): (u32, u32, u32)) -> [f64; 4] {
    let (north_west, south_east) = TileId::new(level(z), x, y).bounds();
    let (north_west, south_east) = (lon_lat(north_west), lon_lat(south_east));

    [north_west.x, south_east.y, south_east.x, north_west.y]
}

/// A tile's level as the shared tile type holds it (31 at most: past it a tile's size is no longer a power of two in
/// 32 bits)
fn level(z: u32) -> u8 {
    u8::try_from(z.min(31)).unwrap_or(31)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lidar::copc::{Copc, Head, parse_page};

    const PARIS: &[u8] = include_bytes!("../../data/lidar/paris_header.bin");
    const PARIS_PAGE: &[u8] = include_bytes!("../../data/lidar/paris_page.bin");

    /// Lambert-93 about Paris to longitudes and latitudes, near enough for the tests
    #[expect(clippy::unnecessary_wraps, reason = "a CRS's inverse, which may fail")]
    fn inverse(xy: &[f64]) -> Result<Vec<f64>, String> {
        Ok(xy
            .chunks(2)
            .flat_map(|p| {
                [
                    2.35 + (p[0] - 652_500.0) / 73_000.0,
                    48.85 + (p[1] - 6_861_500.0) / 111_000.0,
                ]
            })
            .collect())
    }

    const METRES: Units = Units {
        geoid: false,
        vertical: 1.0,
        metres: 1.0,
        offset: 0.0,
    };

    fn paris() -> Info {
        match Copc::parse(PARIS).unwrap() {
            Head::Ready(copc) => copc.info,
            Head::More(_) => panic!("the whole head is there"),
        }
    }

    fn roots(source: &PointCloudSource) -> Vec<Node> {
        let mut out = Vec::new();

        source.roots(&mut out);
        out
    }

    fn children(source: &PointCloudSource, key: u64) -> Vec<Node> {
        let mut out = Vec::new();

        source.children(key, &mut out);
        out
    }

    /// The Paris COPC file read down to its root page's nodes: its root node's key
    fn paris_read(source: &mut PointCloudSource, head: u64) -> u64 {
        let page = source.read_head(head, paris(), METRES, inverse).unwrap();

        source
            .read_page(page[0].key, &parse_page(PARIS_PAGE).unwrap(), inverse)
            .unwrap()[0]
            .key
    }

    #[test]
    fn a_file_is_its_head_then_its_root_page_then_the_nodes_the_page_lists() {
        let mut source = PointCloudSource::new(Files::One("paris.copc.laz".into()));
        let head = roots(&source)[0];

        assert_eq!(head.flags, REFINE_ADD | HAS_CONTENT | CHILDREN_IN_CONTENT);
        assert_eq!(
            source.content(head.key),
            Some(Content::Head {
                file: 0,
                url: "paris.copc.laz"
            })
        );

        let page = source.read_head(head.key, paris(), METRES, inverse).unwrap();

        assert!(matches!(
            source.content(page[0].key),
            Some(Content::Page { key: Key::ROOT, .. })
        ));
        assert_eq!(source.files_open().collect::<Vec<_>>(), ["paris.copc.laz"]);

        let root = source
            .read_page(page[0].key, &parse_page(PARIS_PAGE).unwrap(), inverse)
            .unwrap();

        assert_eq!(root.len(), 1);
        assert_eq!(
            source.content(root[0].key),
            Some(Content::Points {
                file: 0,
                key: Key::ROOT,
                offset: 101_315_967,
                size: 697_096,
                count: 62_403
            })
        );
        // The weight of a node: its points, known as soon as its entry is read
        assert_eq!(source.weight(root[0].key), 62_403);
        assert_eq!(source.known(), 401);

        // Every node one level under its parent; all the file's points in its nodes
        let mut stack = vec![root[0].key];
        let mut points = 0;

        while let Some(key) = stack.pop() {
            points += source.weight(key) as u64;
            for child in children(&source, key) {
                let (Some(Content::Points { key: parent, .. }), Some(Content::Points { key: node, .. })) =
                    (source.content(key), source.content(child.key))
                else {
                    stack.push(child.key);
                    continue;
                };

                assert_eq!(node.parent(), Some(parent));
                stack.push(child.key);
            }
        }
        assert_eq!(points, 15_511_179);

        // Read again: the same nodes
        assert_eq!(source.read_head(head.key, paris(), METRES, inverse).unwrap(), page);
    }

    #[test]
    fn a_node_is_measured_by_its_cube_in_metres() {
        let mut source = PointCloudSource::new(Files::One("paris.copc.laz".into()));
        let root = paris_read(&mut source, 0);
        let volume = source.volume(root);

        assert!((volume.radius - 500.0 * 3f64.sqrt()).abs() < 1e-9);
        assert!((volume.error - 6.802_721).abs() < 1e-6);
        assert!((volume.center.x - 2.35).abs() < 1e-9 && (volume.center.y - 48.85).abs() < 1e-9);
        // Its points sized two levels finer: a quarter of its spacing
        assert!((source.spacing(root, 2).unwrap().0 - 6.802_721 / 4.0).abs() < 1e-6);

        // In feet, a node's sphere and spacing in metres
        let feet = Units {
            metres: 0.3048,
            vertical: 0.3048,
            ..METRES
        };
        let (radius, spacing) = sphere(
            &paris(),
            &feet,
            Key {
                depth: 3,
                x: 0,
                y: 0,
                z: 0,
            },
        );

        assert!((radius - 500.0 / 8.0 * 3f64.sqrt() * 0.3048).abs() < 1e-9);
        assert!((spacing - 6.802_721 * 0.3048 / 8.0).abs() < 1e-6);
    }

    /// A key of depth `depth` at `x`, 0, 0
    fn key(depth: u32, x: u32) -> Key {
        Key { depth, x, y: 0, z: 0 }
    }

    fn entry(key: Key, count: i32) -> PageEntry {
        PageEntry {
            key,
            offset: 1000,
            size: 100,
            count,
        }
    }

    #[test]
    fn a_page_gives_its_subtree_with_the_nodes_missing_between_and_its_deeper_pages() {
        let mut source = PointCloudSource::new(Files::One("paris.copc.laz".into()));
        let page = source.read_head(0, paris(), METRES, inverse).unwrap()[0].key;
        let entries = [
            entry(key(0, 0), 10),
            // Its parent (depth 1) not listed: added empty
            entry(key(2, 0), 20),
            // A deeper page, and an entry under it that belongs to it
            entry(key(1, 1), -1),
            entry(key(2, 2), 30),
            // An entry of no points
            entry(key(1, 1), 0),
        ];
        let root = source.read_page(page, &entries, inverse).unwrap()[0].key;
        let level_1 = children(&source, root);

        assert_eq!(level_1.len(), 2);
        assert_eq!(source.content(level_1[0].key), None);
        assert_eq!(level_1[0].flags, REFINE_ADD);
        assert!(matches!(source.content(level_1[1].key), Some(Content::Page { key: page, .. }) if page == key(1, 1)));
        assert_eq!(level_1[1].flags, REFINE_ADD | HAS_CONTENT | CHILDREN_IN_CONTENT);
        assert_eq!(source.weight(children(&source, level_1[0].key)[0].key), 20);
        assert_eq!(source.known(), 4);
    }

    #[test]
    fn a_page_too_large_stays_a_page_for_its_request_to_say_so() {
        let mut source = PointCloudSource::new(Files::One("paris.copc.laz".into()));
        let page = source.read_head(0, paris(), METRES, inverse).unwrap()[0].key;
        let large = PageEntry {
            size: 5 << 20,
            ..entry(key(1, 1), -1)
        };
        let root = source.read_page(page, &[entry(key(0, 0), 10), large], inverse).unwrap()[0].key;
        let deeper = children(&source, root)[0].key;

        assert!(matches!(source.content(deeper), Some(Content::Page { .. })));
    }

    #[test]
    fn a_key_out_of_the_octree_is_an_error_whatever_the_format() {
        let page_of = |entries: Result<Vec<PageEntry>, String>| {
            let mut source = PointCloudSource::new(Files::One("cloud".into()));
            let page = source.read_head(0, paris(), METRES, inverse).unwrap()[0].key;

            entries.and_then(|entries| source.read_page(page, &entries, inverse))
        };

        // Four billion levels: each ancestor would be a node
        assert!(page_of(crate::lidar::ept::parse_hierarchy(br#"{"4000000000-0-0-0": 1}"#)).is_err());
        // The third node of a level of two
        assert!(page_of(crate::lidar::ept::parse_hierarchy(br#"{"1-2-0-0": 1}"#)).is_err());

        // A chain of 40 nodes, each the last child of the one before: past 32 bits of position
        let potree: Vec<u8> = (0..40).flat_map(|_| [vec![0, 0x80, 1], vec![0; 19]].concat()).collect();
        let potree1: Vec<u8> = (0..40).flat_map(|_| [0x80, 1, 0, 0, 0]).collect();

        assert!(page_of(crate::lidar::potree::parse_hierarchy(&potree, Key::ROOT)).is_err());
        // (all in one file: 40 levels under its step)
        assert!(page_of(crate::lidar::potree1::parse_hierarchy(&potree1, Key::ROOT, 40)).is_err());
    }

    #[test]
    fn a_tiles_sphere_holds_it_on_the_globe_and_on_the_plane() {
        // Every tile over France and about (0, 0), with points all over each: in metres of the globe, and in metres of
        // the Mercator plane at the latitude of the sphere's center (what the view scales the radius by)
        let places = [(0.05, 48.88), (0.0, 42.5), (2.35, 48.85), (9.0, 42.0), (0.5, 0.5)];

        for (z, (lon, lat)) in (0..=12).flat_map(|z| places.map(|place| (z, place))) {
            let at = mercator(lon, lat) * f64::from(1u32 << z);
            let tile = (z, at.x as u32, at.y as u32);
            let [west, south, east, north] = tile_box(tile);
            let volume = ground_volume([west, south, east, north], 1.0);
            let center = volume.center;
            let metres = Body::EARTH.circumference() * center.y.to_radians().cos();

            for (i, j) in (0..=8).flat_map(|i| (0..=8).map(move |j| (f64::from(i) / 8.0, f64::from(j) / 8.0))) {
                let (lon, lat) = (west + (east - west) * i, south + (north - south) * j);
                let globe = geodesy::to_ecef(lon, lat, 0.0).distance(geodesy::to_ecef(center.x, center.y, 0.0));
                let plane = mercator(lon, lat).distance(mercator(center.x, center.y)) * metres;

                assert!(
                    globe.max(plane) <= volume.radius,
                    "{tile:?} at {lon}, {lat}: {globe}, {plane}"
                );
            }
        }
    }

    #[test]
    fn a_page_past_the_most_nodes_of_a_file_is_refused() {
        let mut source = PointCloudSource::new(Files::One("paris.copc.laz".into()));
        let page = source.read_head(0, paris(), METRES, inverse).unwrap()[0].key;

        source.max_nodes = 100;
        assert!(
            source
                .read_page(page, &parse_page(PARIS_PAGE).unwrap(), inverse)
                .is_err()
        );
        assert_eq!(source.known(), 0);
    }

    #[test]
    fn a_day_of_pages_read_and_forgotten_holds_the_nodes_of_one() {
        let mut source = PointCloudSource::new(Files::One("paris.copc.laz".into()));
        let page = source.read_head(0, paris(), METRES, inverse).unwrap()[0].key;
        let entries = parse_page(PARIS_PAGE).unwrap();
        let mut held = None;
        let mut former = None;

        for _ in 0..2_000 {
            let root = source.read_page(page, &entries, inverse).unwrap()[0].key;

            assert_eq!(source.known(), *held.get_or_insert(source.known()));
            // The keys of the nodes forgotten name none of those read in their place
            assert_ne!(former, Some(root));
            former = Some(root);
            source.forget(page);
            assert_eq!(source.known(), 0);
            assert_eq!(source.content(root), None);
        }
        // The head and its page besides them
        assert_eq!(Some(source.entries.slots() - 2), held);
        // The head keeps what it read
        source.forget(0);
        assert_eq!(children(&source, 0)[0].key, page);
    }

    #[test]
    fn lidar_hd_is_a_quadtree_down_to_the_cells_of_its_index() {
        let source = PointCloudSource::new(Files::LidarHd);
        let world = roots(&source)[0];

        assert_eq!(source.content(world.key), None);
        assert_eq!(children(&source, world.key).len(), 4);

        let cell = tile_key((INDEX_ZOOM, 2074, 1409));
        let Some(Content::Cell { tile, bbox }) = source.content(cell) else {
            panic!("a cell of the index");
        };

        assert_eq!(tile, (12, 2074, 1409));
        assert!(
            bbox[0] < 2.35 && 2.35 < bbox[2] && bbox[1] < 48.85 && 48.85 < bbox[3],
            "{bbox:?}"
        );
        assert_eq!(children(&source, cell), []);
        assert_eq!(source.node(cell).flags, REFINE_ADD | HAS_CONTENT | CHILDREN_IN_CONTENT);
        // A file's error before it is read: its side over Potree's root cells
        assert!((source.volume(cell).error - 1000.0 / 128.0).abs() < 1e-9);
    }

    fn file(url: &str, bbox: [f64; 4]) -> PointCloudFile {
        PointCloudFile { url: url.into(), bbox }
    }

    #[test]
    fn a_file_two_cells_list_is_one_node_under_the_first_its_footprint_grown_by_the_second() {
        let mut source = PointCloudSource::new(Files::LidarHd);
        let (west, east) = (tile_key((12, 2074, 1409)), tile_key((12, 2075, 1409)));
        let edge = tile_box((12, 2075, 1409))[0];
        let first = source.read_files(west, vec![file("a.laz", [edge - 0.01, 48.8, edge, 48.81])]);

        assert_eq!(first.len(), 1);
        assert_eq!(first[0].flags, REFINE_ADD);
        assert_eq!(
            source.content(children(&source, first[0].key)[0].key),
            Some(Content::Head { file: 0, url: "a.laz" })
        );

        let second = source.read_files(
            east,
            vec![
                file("a.laz", [edge, 48.8, edge + 0.004, 48.81]),
                file("b.laz", [edge, 48.81, edge + 0.01, 48.82]),
            ],
        );

        assert_eq!(second.len(), 1);
        assert_eq!(source.url(1), "b.laz");
        // a.laz's footprint, and the cell holding it, reach into the second cell
        let footprint = source.volume(first[0].key).oriented.unwrap();
        let cell = source.volume(west);

        assert!(footprint.center.x > edge - 0.005);
        assert!(cell.center.x > f64::midpoint(tile_box((12, 2074, 1409))[0], edge));
        // Read again: the same footprints
        assert_eq!(source.read_files(west, Vec::new())[0].key, first[0].key);
    }

    #[test]
    fn a_vpc_reads_its_files_at_once_and_opens_each_by_its_footprint() {
        let mut source = PointCloudSource::new(Files::Vpc("tiles.vpc".into()));
        let vpc = roots(&source)[0];

        assert_eq!(source.content(vpc.key), Some(Content::Vpc("tiles.vpc")));

        let footprints = source.read_files(vpc.key, vec![file("a.laz", [2.3, 48.8, 2.31, 48.81])]);

        assert_eq!(children(&source, vpc.key), footprints);

        let head = children(&source, footprints[0].key)[0].key;

        paris_read(&mut source, head);
        // Once its head is read, a file's footprint measures as its root
        assert!((source.volume(footprints[0].key).error - 6.802_721).abs() < 1e-6);
        assert!(source.volume(footprints[0].key).oriented.is_none());
    }

    #[test]
    fn a_file_across_the_antimeridian_stands_there() {
        let mut source = PointCloudSource::new(Files::Vpc("fiji.vpc".into()));
        let vpc = roots(&source)[0];
        let footprint = source.read_files(vpc.key, vec![file("a.laz", [179.9, -17.0, -179.9, -16.9])])[0].key;

        assert!((source.volume(footprint).center.x - 180.0).abs() < 1e-9);
    }
}
