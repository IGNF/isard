//! 3D Tiles tileset tree and its traversal (pure Rust, no I/O, no GPU).
//!
//! The traversal is driven by the screen-space error, as in Cesium and 3DTilesRendererJS: a tile is refined when its
//! geometric error covers more than `max_error` pixels on screen. With REPLACE refinement, children replace their
//! parent only once all the visible ones are ready, so a loading area keeps its coarser tile instead of a hole.
//! Requests are ordered coarse first (the shallow tiles cover the view quickly), then nearest first.
//!
//! The tileset is read by `isard_layers::city::tiles3d::tileset` (its volumes by `volume`, its implicit tiling by
//! `implicit`), the tiles it gives copied into the tree here until the traversal moves to `graphic-engine::streaming`
//! (slice 20). 3D Tiles 1.1: a tile with several contents is a node whose other contents are companion nodes, loaded
//! and drawn together with it. Implicit tiling grows the tree lazily: a placeholder node stands for each subtree not
//! loaded yet, its content the subtree file (`Content::Tileset`, so it is fetched like an external tileset and handed
//! back to `Tree::add`), or expands from the subtree already in memory (`Tree::expandable`).
//!
//! This module builds the tree (`Tree::add`); `traversal` selects the tiles for a view (`select`).

#![forbid(unsafe_code)]

mod traversal;

use glam::{DMat4, DVec3};
use isard_geodesy::body as geodesy;
use isard_layers::city::tiles3d::implicit::Placeholder;
use isard_layers::city::tiles3d::tileset::{self as read, Inherited, Tile};
pub use isard_layers::city::tiles3d::volume::Bounds;
use std::collections::HashMap;
pub use traversal::{Focus, Refinement, Scratch, Selection, select, select_into};

/// What the content of a node is
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Content {
    /// No content: an empty tile, only its children are drawn
    None,
    /// `.b3dm`, `.pnts` or `.glb` (or an unknown extension: the decoder tells by the first bytes)
    Mesh(String),
    /// External tileset or implicit-tiling subtree, grafted under the tile once loaded (`Tree::add`)
    Tileset(String),
    /// A format this engine does not draw (vector tiles, geometry, a glTF that is not binary)
    Unsupported,
}

impl From<read::Content> for Content {
    fn from(content: read::Content) -> Self {
        match content {
            read::Content::Mesh(url) => Self::Mesh(url),
            read::Content::Tileset(url) => Self::Tileset(url),
            read::Content::Unsupported => Self::Unsupported,
        }
    }
}

/// What downloaded content is, by its first bytes (its URI may not tell)
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// `b3dm`, `pnts` or `glTF` binary
    Mesh,
    /// JSON: an external tileset (or a JSON subtree)
    Json,
    /// Binary implicit-tiling subtree
    Subtree,
    /// Anything else (an error page, an unknown format)
    Other,
}

/// The kind of downloaded content, by its magic bytes
#[must_use]
pub fn sniff(bytes: &[u8]) -> Kind {
    match bytes.get(..4) {
        Some(b"b3dm" | b"i3dm" | b"cmpt" | b"pnts" | b"glTF") => Kind::Mesh,
        Some(b"subt") => Kind::Subtree,
        _ if bytes.trim_ascii_start().starts_with(b"{") => Kind::Json,
        _ => Kind::Other,
    }
}

/// A tile of the tree: its bounding sphere and box and its error, its content, its children by index in `Tree::nodes`
pub struct Node {
    /// Bounding sphere center, ECEF
    pub center: DVec3,
    /// Bounding sphere radius, metres
    pub radius: f64,
    /// Oriented bounding box, for a box or a region small enough (`volume::Bounds`)
    pub bounds: Option<Bounds>,
    /// Longitude, latitude (degrees) and height (m) of `center`, computed once
    pub geodetic: DVec3,
    /// Geometric error, metres
    pub error: f64,
    /// REPLACE refinement (children replace it), else ADD (children are drawn with it)
    pub replace: bool,
    /// What it holds
    pub content: Content,
    /// Its child tiles, indices in `Tree::nodes`
    pub children: Vec<usize>,
    /// Nodes holding the other contents of this tile (3D Tiles 1.1 `contents`): in no children list, selected
    /// with this node
    pub companions: Vec<usize>,
    /// World transform of the content
    pub transform: DMat4,
    /// glTF y-up (3D Tiles 1.0 default)
    pub y_up: bool,
    /// Its depth from the root tile (0), external tilesets and subtrees included
    pub depth: u32,
}

/// Most nodes of a tree: an external tileset grafted past it is refused. Each graft adds a whole tileset, and a
/// tileset may graft others (itself under another name) without end
pub const MAX_NODES: usize = 1 << 20;

/// The tree of a tileset, its external tilesets and implicit subtrees grafted under their tiles as they are loaded
pub struct Tree {
    /// All the tiles, the root first; indices never change (nodes are only appended)
    pub nodes: Vec<Node>,
    /// `MAX_NODES` (fewer in the tests)
    max_nodes: usize,
    /// Implicit-tiling placeholders not expanded yet, by node
    pending: HashMap<usize, Placeholder>,
    /// The tilesets added: their URL and the tileset they were grafted into (None for the root)
    tilesets: Vec<(String, Option<usize>)>,
    /// The tileset of each node
    node_tileset: Vec<usize>,
}

impl Default for Tree {
    fn default() -> Self {
        Self {
            nodes: Vec::new(),
            max_nodes: MAX_NODES,
            pending: HashMap::new(),
            tilesets: Vec::new(),
            node_tileset: Vec::new(),
        }
    }
}

impl Tree {
    /// Adds a tileset; `parent`: the tile it is grafted under (external tileset), None for the root. Relative URIs
    /// resolve against `url`. Returns the index of its root.
    ///
    /// Under an implicit-tiling placeholder, `json` is its subtree file (binary or JSON; ignored when the subtree is
    /// in memory already, see `expandable`): the tiles it makes available are grafted under the placeholder.
    ///
    /// An external tileset already among the tilesets above `parent` (one that grafts itself, directly or through
    /// others) is refused, and so is anything once the tree holds `MAX_NODES` nodes.
    ///
    /// # Errors
    ///
    /// Errors when the tree holds `MAX_NODES` nodes already (or would past them), on an external tileset that
    /// includes itself, a JSON that is not a tileset, a bad bounding volume or implicit tiling, a subtree that does not
    /// parse, or a tileset too deep; a refused tileset leaves nothing in the tree
    pub fn add(&mut self, json: &[u8], url: &str, parent: Option<usize>) -> Result<usize, String> {
        if self.nodes.len() >= self.max_nodes {
            return Err(format!("tileset: more than {} tiles", self.max_nodes));
        }

        if let Some(p) = parent
            && let Some(placeholder) = self.pending.remove(&p)
        {
            let tiles = placeholder.expand(json, url)?;
            let tileset = self.node_tileset.get(p).copied().unwrap_or(0);

            // Once expanded the placeholder is a plain empty node, the tile it stood for under it if available
            self.nodes[p].content = Content::None;

            let tile = if tiles.is_empty() {
                p
            } else {
                let tile = self.graft(tiles, false)?;

                self.nodes[p].children.push(tile);

                tile
            };

            self.node_tileset.resize(self.nodes.len(), tileset);

            return Ok(tile);
        }

        let above = parent.and_then(|p| self.node_tileset.get(p).copied());
        let mut ancestor = above;

        while let Some(t) = ancestor {
            if self.tilesets[t].0 == url {
                return Err(format!("tileset {url} includes itself"));
            }
            ancestor = self.tilesets[t].1;
        }

        let inherited = parent.map_or(Inherited::ROOT, |p| {
            let node = &self.nodes[p];

            Inherited {
                transform: node.transform,
                replace: node.replace,
                depth: node.depth + 1,
            }
        });
        let root = self.graft(read::read(json, url, &inherited)?, true)?;

        self.tilesets.push((url.to_owned(), above));
        self.node_tileset.resize(self.nodes.len(), self.tilesets.len() - 1);

        if let Some(p) = parent {
            self.nodes[p].children.push(root);
        }

        Ok(root)
    }

    /// Whether a tile is an implicit placeholder whose subtree is in memory already: `add(&[], "", Some(tile))`
    /// expands it without downloading anything
    #[must_use]
    pub fn expandable(&self, tile: usize) -> bool {
        self.pending.get(&tile).is_some_and(Placeholder::in_memory)
    }

    /// Appends the tiles read (each before its children), a node and its companions each, the placeholders pending;
    /// returns the first one's index. `limited`: refused past `max_nodes`, leaving nothing in the tree
    fn graft(&mut self, tiles: Vec<Tile>, limited: bool) -> Result<usize, String> {
        let first = self.nodes.len();
        // Each tile's node: the tiles before it and their companions (a node for each content past the first)
        let node_of: Vec<usize> = tiles
            .iter()
            .scan(first, |next, tile| {
                let node = *next;

                *next += tile.contents.len().max(1);

                Some(node)
            })
            .collect();

        self.nodes.reserve(tiles.len());

        for tile in tiles {
            if limited && self.nodes.len() >= self.max_nodes {
                // Nothing half-added: the nodes of a refused tileset are not in the tree
                self.nodes.truncate(first);
                self.pending.retain(|&node, _| node < first);

                return Err(format!("tileset: more than {} tiles", self.max_nodes));
            }

            let Tile {
                center,
                radius,
                bounds,
                error,
                replace,
                contents,
                transform,
                y_up,
                depth,
                mut children,
                implicit,
            } = tile;
            let index = self.nodes.len();

            for child in &mut children {
                *child = node_of[*child];
            }

            let node = |content: Content, children: Vec<usize>| Node {
                center,
                radius,
                bounds,
                geodetic: geodesy::from_ecef(center),
                error,
                replace,
                content,
                children,
                companions: Vec::new(),
                transform,
                y_up,
                depth,
            };
            let mut contents = contents.into_iter().map(Content::from);

            self.nodes
                .push(node(contents.next().unwrap_or(Content::None), children));
            for content in contents {
                let companion = self.nodes.len();

                self.nodes.push(node(content, Vec::new()));
                self.nodes[index].companions.push(companion);
            }
            if let Some(placeholder) = implicit {
                self.pending.insert(index, placeholder);
            }
        }

        Ok(first)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use isard_map::camera::{Camera, View};

    /// A small REPLACE tileset over Lille: a root, four children, one external tileset
    pub(super) fn tree() -> (Tree, usize) {
        let c = geodesy::to_ecef(3.06, 50.63, 30.0);
        let child = |dx: f64, dy: f64, uri: &str| {
            let p = geodesy::to_ecef(3.06 + dx, 50.63 + dy, 30.0);

            format!(
                r#"{{"boundingVolume":{{"sphere":[{},{},{},800]}},"geometricError":2,"content":{{"uri":"{uri}"}}}}"#,
                p.x, p.y, p.z
            )
        };
        let json = format!(
            r#"{{"asset":{{"version":"1.0"}},"geometricError":500,"root":{{"boundingVolume":{{"sphere":[{},{},{},3000]}},"geometricError":64,"refine":"REPLACE","content":{{"uri":"root.b3dm"}},"children":[{},{},{},{}]}}}}"#,
            c.x,
            c.y,
            c.z,
            child(-0.01, -0.01, "a.b3dm"),
            child(0.01, -0.01, "b.b3dm"),
            child(-0.01, 0.01, "c.glb"),
            child(0.01, 0.01, "sub/tileset.json"),
        );
        let mut tree = Tree::default();
        let root = tree
            .add(json.as_bytes(), "https://example.org/mesh/tileset.json?key=1", None)
            .unwrap();

        (tree, root)
    }

    pub(super) fn view(zoom: f64) -> View {
        let mut c = Camera::new(3.06, 50.63, zoom);

        c.width = 1200.0;
        c.height = 800.0;

        c.view()
    }

    #[test]
    fn parses_and_resolves_uris() {
        let (tree, root) = tree();

        assert_eq!(tree.nodes.len(), 5);
        assert_eq!(
            tree.nodes[root].content,
            Content::Mesh("https://example.org/mesh/root.b3dm?key=1".into())
        );
        assert_eq!(
            tree.nodes[4].content,
            Content::Tileset("https://example.org/mesh/sub/tileset.json?key=1".into())
        );
        assert!(tree.nodes[root].replace && tree.nodes[root].y_up);
    }

    /// A sphere tile at a longitude and latitude, as JSON
    pub(super) fn sphere_tile(lon: f64, lat: f64, radius: f64, error: f64, extra: &str) -> String {
        let p = geodesy::to_ecef(lon, lat, 30.0);

        format!(
            r#"{{"boundingVolume":{{"sphere":[{},{},{},{radius}]}},"geometricError":{error}{extra}}}"#,
            p.x, p.y, p.z
        )
    }

    pub(super) fn tileset(root: &str) -> Tree {
        let mut tree = Tree::default();
        let json = format!(r#"{{"asset":{{"version":"1.1"}},"geometricError":500,"root":{root}}}"#);

        tree.add(json.as_bytes(), "https://example.org/t/tileset.json", None)
            .unwrap();

        tree
    }

    #[test]
    fn content_kinds_by_their_bytes() {
        assert_eq!(sniff(b"b3dm...."), Kind::Mesh);
        assert_eq!(sniff(b"glTF...."), Kind::Mesh);
        assert_eq!(sniff(b"subt...."), Kind::Subtree);
        assert_eq!(sniff(b" \n{\"asset\":{}}"), Kind::Json);
        assert_eq!(sniff(b"pnts"), Kind::Mesh);
        assert_eq!(sniff(b"i3dm"), Kind::Mesh);
        assert_eq!(sniff(b"cmpt"), Kind::Mesh);
        assert_eq!(sniff(b"vctr"), Kind::Other);
        assert_eq!(sniff(b""), Kind::Other);
    }

    #[test]
    fn tilesets_grafting_themselves_are_refused() {
        let (mut tree, _) = tree();
        let external = 4;
        let sub = "https://example.org/mesh/sub/tileset.json?key=1";
        // The external tileset holds a tile whose content is itself
        let p = geodesy::to_ecef(3.07, 50.64, 30.0);
        let json = format!(
            r#"{{"asset":{{"version":"1.0"}},"geometricError":5,"root":{{"boundingVolume":{{"sphere":[{},{},{},800]}},"geometricError":2,"content":{{"uri":"tileset.json"}}}}}}"#,
            p.x, p.y, p.z
        );
        let root = tree.add(json.as_bytes(), sub, Some(external)).unwrap();

        assert_eq!(tree.nodes[root].content, Content::Tileset(sub.into()));

        let before = tree.nodes.len();
        let err = tree.add(json.as_bytes(), sub, Some(root)).unwrap_err();

        assert!(err.contains("includes itself"), "{err}");
        // So is the root tileset, deeper down
        assert!(
            tree.add(
                json.as_bytes(),
                "https://example.org/mesh/tileset.json?key=1",
                Some(root)
            )
            .is_err()
        );
        assert_eq!(tree.nodes.len(), before);
        // Another tileset is grafted, and the same one elsewhere (a sibling, not an ancestor) too
        assert!(
            tree.add(
                json.as_bytes(),
                "https://example.org/mesh/sub/other.json?key=1",
                Some(root)
            )
            .is_ok()
        );
        assert!(tree.add(json.as_bytes(), sub, Some(0)).is_ok());
    }

    #[test]
    fn a_tree_stops_growing_at_its_limit() {
        let (mut tree, root) = tree();

        tree.max_nodes = 7;

        let json = |n: usize| {
            let children = vec![sphere_tile(3.06, 50.63, 100.0, 1.0, ""); n].join(",");

            format!(
                r#"{{"asset":{{"version":"1.0"}},"geometricError":5,"root":{}}}"#,
                sphere_tile(3.06, 50.63, 800.0, 2.0, &format!(r#","children":[{children}]"#))
            )
        };
        // 5 nodes and 3 more: past the limit, refused, nothing added
        let err = tree
            .add(json(2).as_bytes(), "https://example.org/x.json", Some(root))
            .unwrap_err();

        assert!(err.contains("more than 7"), "{err}");
        assert_eq!(tree.nodes.len(), 5);
        assert!(
            tree.add(json(1).as_bytes(), "https://example.org/x.json", Some(root))
                .is_ok()
        );
        assert_eq!(tree.nodes.len(), 7);
        assert!(
            tree.add(json(0).as_bytes(), "https://example.org/y.json", Some(root))
                .is_err()
        );
    }
}
