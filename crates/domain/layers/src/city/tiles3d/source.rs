//! The source of a 3D Tiles tileset's tree (`graphic-engine::streaming::Source`): the tiles read, by their key
//! (`streaming::KeyedSlots`), each with what the tree does not hold of it: its bounding volume in f64 (what the view
//! measures it by, `map::camera::volumes`), its contents' URIs, its transform and up axis, its depth.
//!
//! The tree starts from one node standing for the root tileset's file (`ROOT`, everywhere): its content is that file,
//! its children the tiles it reads (`spatial::CHILDREN_IN_CONTENT`), as an external tileset's tile and the placeholder
//! of a subtree of implicit tiling have theirs: the streaming asks for them as for any content, and the engine hands
//! the file downloaded to `read`, which gives the children (`Streaming::children_loaded`). A placeholder whose subtree
//! is in memory already is read without a download (`expandable`). The children of the other tiles were read with
//! their tileset: `Source::children` gives them.
//!
//! The tiles of an external tileset or of a subtree long out of view are let go once the source holds many
//! (`forget`, asked by the streaming). A view reaching them again has their file downloaded and read again.
//!
//! A tileset grafting itself (directly or through others) is refused, one that is the content of a tile with children of
//! its own too, and so is anything past `MAX_TILES`.
//!
//! Where a tileset's tiles stand inside a box (`coverage`, the vector tiles' buildings left out there) is read from the
//! tree: the streaming reads the tilesets meeting the box whatever the view (`Streaming::explore`), `COVERAGE_LEVELS`
//! deep, and the coverage is the ground of the tiles where that walk ends (`Streaming::region_ends`).

use super::implicit::Placeholder;
use super::tileset::{self, Content, Inherited, Tile, Tiles};
use glam::{DMat4, DVec3};
use isard_geodesy::body as geodesy;
use isard_graphic_engine::spatial::{CHILDREN_IN_CONTENT, HAS_CONTENT, Node, REFINE_ADD, SpatialTree};
use isard_graphic_engine::streaming::{self, KeyedSlots, Measure, Source, Streaming};
use isard_map::camera::View;
use isard_map::camera::volumes::{Focus, OrientedBox, StreamedVolumes, Volume};

/// Most tiles held at once: an external tileset read past it is refused. Each one adds a whole tileset, and a tileset may
/// graft others (itself under another name) without end
pub const MAX_TILES: usize = 1 << 20;

/// The key of the node standing for the root tileset's file
pub const ROOT: u64 = 0;

/// Tilesets read on the way down to a coverage (`Tiles3dSource::coverage`): the root one and those under it, the
/// départements of the IGN's Bâtiments 3D (one box would otherwise spill over their borders: Brussels in the Nord's);
/// the cities' tilesets under them are not read, their boxes are the coverage
pub const COVERAGE_LEVELS: u32 = 2;

/// A tile read
struct Entry {
    /// Its bounding volume, as the view measures it
    volume: Volume,
    /// The volume the viewer is to stand in for it to be drawn or refined; boxed, as few tiles have one
    request_volume: Option<Box<Volume>>,
    /// The ground under it: west, south, east, north (degrees), its coverage
    ground: [f64; 4],
    /// Its bounding sphere's center (ECEF), the tree's column
    center: DVec3,
    /// REPLACE refinement (its children replace it), else ADD
    replace: bool,
    /// Its contents (one is loaded: `content`)
    contents: Vec<Content>,
    /// The world transform of its contents, and the up axis of their glTF
    transform: DMat4,
    y_up: bool,
    /// Its depth from the root tile (0), external tilesets and subtrees included
    depth: u32,
    /// Its children, by key
    children: Vec<u64>,
    /// The implicit tiling it stands for
    implicit: Option<Placeholder>,
    /// The tileset it was read from (`Tiles3dSource::tilesets`); none for `ROOT`
    tileset: Option<u64>,
    /// Its content was read into its children (`Tiles3dSource::read`), or is a subtree that does not parse: read again
    /// (its children let go of and asked again), it gives the same ones. A tileset that could not be read leaves it
    /// false, and is read again
    read: bool,
}

/// The tiles of a tileset, its external tilesets and implicit subtrees as they are read
pub struct Tiles3dSource {
    tiles: KeyedSlots<Entry>,
    /// The tilesets read: their URL and the tileset they were grafted into (none for the root one)
    tilesets: KeyedSlots<(String, Option<u64>)>,
    /// `MAX_TILES` (fewer in the tests)
    max_tiles: usize,
    /// The root tileset's file when it is made in memory (`in_memory`), until read
    root_file: Option<Vec<u8>>,
    /// Its heights are altitudes (`raised_by_geoid`)
    geoid: bool,
}

impl Tiles3dSource {
    /// The source of the tileset at `url`, nothing read yet: its tree a node standing for that file
    #[must_use]
    pub fn new(url: &str) -> Self {
        Self::limited(url, MAX_TILES)
    }

    /// The source of a tileset made in memory (`city::splats`), standing at `url` for the URIs it holds: read without a
    /// download (`expandable`)
    #[must_use]
    pub fn in_memory(url: &str, file: Vec<u8>) -> Self {
        Self {
            root_file: Some(file),
            ..Self::new(url)
        }
    }

    /// Its heights are altitudes if `geoid` (NGF-IGN69): the volumes of its tiles raised by the geoid's height at their
    /// center, as the layer raises their contents, so that a tile is culled and measured where it is drawn
    #[must_use]
    pub fn raised_by_geoid(self, geoid: bool) -> Self {
        Self { geoid, ..self }
    }

    /// `new`, refusing tilesets past `max_tiles`
    fn limited(url: &str, max_tiles: usize) -> Self {
        let root = Entry {
            volume: Volume::EVERYWHERE,
            request_volume: None,
            ground: [-180.0, -90.0, 180.0, 90.0],
            center: DVec3::ZERO,
            replace: true,
            contents: vec![Content::Tileset(url.to_owned())],
            transform: DMat4::IDENTITY,
            y_up: true,
            depth: 0,
            children: Vec::new(),
            implicit: None,
            tileset: None,
            read: false,
        };

        let mut tiles = KeyedSlots::default();

        // The first key given is `ROOT`
        tiles.insert(root);

        Self {
            tiles,
            tilesets: KeyedSlots::default(),
            max_tiles,
            root_file: None,
            geoid: false,
        }
    }

    /// `volume` where its tile is drawn (`raised_by_geoid`)
    fn raised(&self, volume: Volume) -> Volume {
        if !self.geoid {
            return volume;
        }

        let raise = |p: DVec3| p.with_z(p.z + isard_geodesy::geoid::height(p.x, p.y));

        Volume {
            center: raise(volume.center),
            oriented: volume.oriented.map(|bounds| OrientedBox {
                center: raise(bounds.center),
                ..bounds
            }),
            ..volume
        }
    }

    /// The tiles held, `ROOT` included
    #[must_use]
    pub fn len(&self) -> usize {
        self.tiles.len()
    }

    /// Whether only `ROOT` is there (never: it is the source's first tile)
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.tiles.is_empty()
    }

    /// The bounding volume of tile `key`
    #[must_use]
    pub fn volume(&self, key: u64) -> &Volume {
        &self.tiles[key].volume
    }

    /// Its tiles as `view` sees them: the tiles meeting `focus` refined to the finest, first, and those whose
    /// `viewerRequestVolume` the eye is out of left out with all under them, neither asked nor drawn
    #[must_use]
    pub fn seen_from<'a>(&'a self, view: &'a View, focus: Option<Focus>) -> impl streaming::View + 'a {
        TilesSeen {
            source: self,
            view,
            volumes: StreamedVolumes::new(view, focus, |key| self.volume(key)),
        }
    }

    /// The content of tile `key` to load (the first one isard reads), none for an empty tile. The
    /// streaming counts one request a tile: several contents would take a task merging them, as a composite's are
    #[must_use]
    pub fn content(&self, key: u64) -> Option<&Content> {
        let contents = &self.tiles[key].contents;

        contents
            .iter()
            .find(|content| !matches!(content, Content::Unsupported))
            .or(contents.first())
    }

    /// The world transform of tile `key`'s content, and whether its glTF is y-up
    #[must_use]
    pub fn placement(&self, key: u64) -> (DMat4, bool) {
        let entry = &self.tiles[key];

        (entry.transform, entry.y_up)
    }

    /// The depth of tile `key` from the root tile (0)
    #[must_use]
    pub fn depth(&self, key: u64) -> u32 {
        self.tiles[key].depth
    }

    /// The root tile, once the root tileset is read
    #[must_use]
    pub fn root_tile(&self) -> Option<u64> {
        self.tiles[ROOT].children.first().copied()
    }

    /// Whether tile `key`'s file is in memory already, the placeholder of a subtree or a root tileset made in memory:
    /// `read(key, &[], "")` reads it without a download
    #[must_use]
    pub fn expandable(&self, key: u64) -> bool {
        let tile = &self.tiles[key];

        (key == ROOT && self.root_file.is_some()) || tile.implicit.as_ref().is_some_and(Placeholder::in_memory)
    }

    /// The node of tile `key` in the tree
    #[must_use]
    pub fn node(&self, key: u64) -> Node {
        let entry = &self.tiles[key];
        let content = match self.content(key) {
            Some(Content::Mesh(_)) => HAS_CONTENT,
            Some(Content::Tileset(_)) => HAS_CONTENT | CHILDREN_IN_CONTENT,
            Some(Content::Unsupported) | None => 0,
        };
        let refine = if entry.replace { 0 } else { REFINE_ADD };

        Node {
            key,
            bounds: [
                entry.center.x as f32,
                entry.center.y as f32,
                entry.center.z as f32,
                entry.volume.radius as f32,
            ],
            error: entry.volume.error as f32,
            flags: refine | content,
        }
    }

    /// Reads the file of tile `key`'s content, downloaded from `url`: the tileset it is (the root tileset's for `ROOT`,
    /// an external one), or the subtree of its implicit tiling (ignored when in memory: `expandable`). Its children,
    /// none when its implicit tile is not available.
    ///
    /// # Errors
    ///
    /// A tileset past `MAX_TILES`, one grafting itself, one under a tile that has children of its own, a JSON that is not
    /// a tileset, a bad bounding volume or implicit tiling, a subtree that does not parse, a tileset too deep: nothing is
    /// read
    pub fn read(&mut self, key: u64, bytes: &[u8], url: &str) -> Result<Vec<Node>, String> {
        if self.tiles[key].read {
            let mut children = Vec::new();

            self.children(key, &mut children);
            return Ok(children);
        }
        if self.tiles.len() >= self.max_tiles {
            return Err(format!("tileset: more than {} tiles", self.max_tiles));
        }
        // "The tile has no children" when its content is a tileset (3D Tiles 1.1, external tilesets)
        if !self.tiles[key].children.is_empty() {
            return Err(format!(
                "tileset {url} is the content of a tile that has children: left out"
            ));
        }

        let tileset = self.tiles[key].tileset;
        let root_file = if key == ROOT { self.root_file.take() } else { None };
        let child = if let Some(file) = root_file {
            let url = match self.content(ROOT) {
                Some(Content::Tileset(url)) => url.clone(),
                _ => String::new(),
            };

            Some(self.read_tileset(key, &file, &url)?)
        } else if let Some(placeholder) = self.tiles[key].implicit.clone() {
            // A subtree that does not parse leaves its placeholder an empty tile
            self.tiles[key].read = true;

            let mut graft = Graft {
                source: self,
                tileset,
                limited: false,
                read: Vec::new(),
            };

            placeholder
                .expand(bytes, url, &mut graft)?
                .map(|index| graft.read[index])
        } else {
            Some(self.read_tileset(key, bytes, url)?)
        };

        self.tiles[key].read = true;
        self.tiles[key].children.extend(child);

        Ok(child.into_iter().map(|child| self.node(child)).collect())
    }

    /// Lets go of the tiles read from the content of tile `key`, those read under them included. They left the tree
    /// (`streaming::Work::forgotten`), and `read` reads them again
    pub fn forget(&mut self, key: u64) {
        let Some(tile) = self.tiles.get_mut(key) else {
            return;
        };
        let own_tileset = tile.tileset;
        let mut below = std::mem::take(&mut tile.children);

        tile.read = false;
        while let Some(tile) = below.pop().and_then(|key| self.tiles.remove(key)) {
            below.extend(tile.children);
            // A subtree's tiles are in the tileset of the tile they were read under, which stays
            if let Some(tileset) = tile.tileset.filter(|_| tile.tileset != own_tileset) {
                self.tilesets.remove(tileset);
            }
        }
    }

    /// Reads the tileset at `url` under tile `at`; the key of its root tile
    fn read_tileset(&mut self, at: u64, bytes: &[u8], url: &str) -> Result<u64, String> {
        let above = self.tiles[at].tileset;
        let mut ancestor = above;

        while let Some(t) = ancestor {
            if self.tilesets[t].0 == url {
                return Err(format!("tileset {url} includes itself"));
            }
            ancestor = self.tilesets[t].1;
        }

        let parent = &self.tiles[at];
        let inherited = if above.is_none() {
            Inherited::ROOT
        } else {
            Inherited {
                transform: parent.transform,
                replace: parent.replace,
                depth: parent.depth + 1,
            }
        };
        let tileset = self.tilesets.insert((url.to_owned(), above));
        let mut graft = Graft {
            source: self,
            tileset: Some(tileset),
            limited: true,
            read: Vec::new(),
        };
        let root = tileset::read(bytes, url, &inherited, &mut graft);
        let read = graft.read;

        root.map(|index| read[index]).inspect_err(|_| {
            // Nothing half-read
            for key in read {
                self.tiles.remove(key);
            }
            self.tilesets.remove(tileset);
        })
    }
}

impl Tiles3dSource {
    /// Whether the ground of tile `key` meets one of `areas` (west, south, east, north, degrees each)
    #[must_use]
    pub fn meets_any(&self, key: u64, areas: &[[f64; 4]]) -> bool {
        let ground = self.tiles[key].ground;

        areas.iter().any(|&area| overlap(ground, area))
    }

    /// Where its tiles stand inside `area` (west, south, east, north, degrees): the ground boxes of the tiles meeting it
    /// where the walk of `streaming` down `COVERAGE_LEVELS` tilesets ends (`Streaming::region_ends`: a city's tileset
    /// of the IGN's Bâtiments 3D, a tile with a content of its own, a tileset that could not be read), one after the
    /// other. None while a tileset on the way is still to read
    #[must_use]
    pub fn coverage<C>(&self, streaming: &Streaming<C>, area: [f64; 4]) -> Option<Vec<f64>> {
        let ends = streaming.region_ends(|key| self.meets_any(key, &[area]), COVERAGE_LEVELS)?;
        let tree = streaming.tree();

        Some(
            ends.iter()
                .map(|&node| tree.key(node))
                // The root tileset could not be read: nothing known
                .filter(|&key| key != ROOT)
                .flat_map(|key| self.tiles[key].ground)
                .collect(),
        )
    }
}

/// Whether two boxes (west, south, east, north, degrees) overlap, one of them written a turn away from the other too
/// (170 to 190, and -180 to -170)
fn overlap([west, south, east, north]: [f64; 4], [w, s, e, n]: [f64; 4]) -> bool {
    let along = [-360.0, 0.0, 360.0]
        .iter()
        .any(|turn| west <= e + turn && w + turn <= east);

    along && south <= n && s <= north
}

impl Source for Tiles3dSource {
    fn roots(&self, out: &mut Vec<Node>) {
        out.push(self.node(ROOT));
    }

    fn children(&self, key: u64, out: &mut Vec<Node>) {
        out.extend(self.tiles[key].children.iter().map(|&child| self.node(child)));
    }

    fn read_nodes(&self) -> usize {
        self.tiles.len()
    }

    /// Not the root tileset, which every view goes through and which may be made in memory
    fn may_forget(&self, key: u64) -> bool {
        key != ROOT
    }
}

/// Where the tiles of a file read go, as they are read: an entry each, in the tileset they belong to
struct Graft<'a> {
    source: &'a mut Tiles3dSource,
    tileset: Option<u64>,
    /// Refused past `max_tiles` (a tileset; a subtree's tiles are not)
    limited: bool,
    /// The keys of the tiles read so far, a tile's index being its place here
    read: Vec<u64>,
}

/// The tiles of a source as a view sees them (`Tiles3dSource::seen_from`)
struct TilesSeen<'a, V> {
    source: &'a Tiles3dSource,
    view: &'a View,
    volumes: V,
}

impl<V: streaming::View> streaming::View for TilesSeen<'_, V> {
    fn measure<C>(&self, tree: &SpatialTree<C>, node: u32) -> Option<Measure> {
        if self.waits(tree, node) {
            return None;
        }

        self.volumes.measure(tree, node)
    }

    fn waits<C>(&self, tree: &SpatialTree<C>, node: u32) -> bool {
        let requested = &self.source.tiles[tree.key(node)].request_volume;

        requested.as_ref().is_some_and(|volume| !self.view.eye_is_in(volume))
    }
}

impl Tiles for Graft<'_> {
    fn room(&self) -> Result<(), String> {
        if self.limited && self.source.tiles.len() >= self.source.max_tiles {
            return Err(format!("tileset: more than {} tiles", self.source.max_tiles));
        }

        Ok(())
    }

    fn push(&mut self, tile: Tile) -> usize {
        let Tile {
            center,
            radius,
            bounds,
            request_volume,
            ground,
            error,
            replace,
            contents,
            transform,
            y_up,
            depth,
            children: _,
            implicit,
        } = tile;
        let volume = self.source.raised(Volume {
            center: geodesy::from_ecef(center),
            radius,
            error,
            oriented: bounds,
            on_ground: false,
        });
        let request_volume = request_volume.map(|volume| Box::new(self.source.raised(volume)));
        let center = if self.source.geoid {
            geodesy::to_ecef(volume.center.x, volume.center.y, volume.center.z)
        } else {
            center
        };
        let key = self.source.tiles.insert(Entry {
            volume,
            request_volume,
            ground,
            center,
            replace,
            contents,
            transform,
            y_up,
            depth,
            children: Vec::new(),
            implicit,
            tileset: self.tileset,
            read: false,
        });

        self.read.push(key);

        self.read.len() - 1
    }

    fn add_child(&mut self, parent: usize, child: usize) {
        let child = self.read[child];

        self.source.tiles[self.read[parent]].children.push(child);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A sphere tile at a longitude and latitude, as JSON
    fn sphere_tile(lon: f64, lat: f64, radius: f64, error: f64, extra: &str) -> String {
        let p = geodesy::to_ecef(lon, lat, 30.0);

        format!(
            r#"{{"boundingVolume":{{"sphere":[{},{},{},{radius}]}},"geometricError":{error}{extra}}}"#,
            p.x, p.y, p.z
        )
    }

    /// A small REPLACE tileset over Lille: a root, two children, one an external tileset
    fn tileset() -> String {
        let child = |dx: f64, uri: &str| {
            sphere_tile(
                3.06 + dx,
                50.63,
                800.0,
                2.0,
                &format!(r#","content":{{"uri":"{uri}"}}"#),
            )
        };

        format!(
            r#"{{"asset":{{"version":"1.0"}},"geometricError":500,"root":{}}}"#,
            sphere_tile(
                3.06,
                50.63,
                3000.0,
                64.0,
                &format!(
                    r#","refine":"REPLACE","content":{{"uri":"root.b3dm"}},"children":[{},{}]"#,
                    child(-0.01, "a.b3dm"),
                    child(0.01, "sub/tileset.json")
                )
            )
        )
    }

    const URL: &str = "https://example.org/mesh/tileset.json?key=1";

    #[test]
    fn a_root_tileset_made_in_memory_is_read_without_a_download() {
        let mut source = Tiles3dSource::in_memory(URL, tileset().into_bytes());

        assert!(source.expandable(ROOT));

        let children = source.read(ROOT, &[], "").unwrap();

        assert_eq!(children.len(), 1);
        assert!(!source.expandable(ROOT));
        // The same root tile as the file downloaded
        let downloaded = Tiles3dSource::new(URL).read(ROOT, tileset().as_bytes(), URL).unwrap();

        assert_eq!(children[0].bounds, downloaded[0].bounds);
    }

    #[test]
    fn the_root_tileset_is_the_content_of_a_node_standing_for_it() {
        let mut source = Tiles3dSource::new(URL);
        let mut roots = Vec::new();

        source.roots(&mut roots);
        assert_eq!(roots.len(), 1);
        assert_eq!(roots[0].flags, HAS_CONTENT | CHILDREN_IN_CONTENT);
        assert_eq!(source.content(ROOT), Some(&Content::Tileset(URL.into())));

        let children = source.read(ROOT, tileset().as_bytes(), URL).unwrap();

        assert_eq!(children.len(), 1);
        assert_eq!(children[0].flags, HAS_CONTENT);
        assert_eq!(source.root_tile(), Some(children[0].key));

        // The root tile's children, read with it; the external tileset's content its children
        let mut below = Vec::new();

        source.children(children[0].key, &mut below);
        assert_eq!(
            below.iter().map(|n| n.flags).collect::<Vec<_>>(),
            [HAS_CONTENT, HAS_CONTENT | CHILDREN_IN_CONTENT]
        );
        assert_eq!(
            source.content(below[1].key),
            Some(&Content::Tileset(
                "https://example.org/mesh/sub/tileset.json?key=1".into()
            ))
        );
        assert!((source.volume(below[0].key).center.x - 3.05).abs() < 1e-9);
        assert_eq!(source.depth(below[0].key), 1);
    }

    #[test]
    fn a_tileset_grafting_itself_is_refused_and_leaves_nothing() {
        let mut source = Tiles3dSource::new(URL);
        let root = source.read(ROOT, tileset().as_bytes(), URL).unwrap()[0].key;
        let mut below = Vec::new();

        source.children(root, &mut below);

        let sub = "https://example.org/mesh/sub/tileset.json?key=1";
        let external = below[1].key;
        // The external tileset holds a tile whose content is itself
        let json = format!(
            r#"{{"asset":{{"version":"1.0"}},"geometricError":5,"root":{}}}"#,
            sphere_tile(3.07, 50.64, 800.0, 2.0, r#","content":{"uri":"tileset.json"}"#)
        );
        let grafted = source.read(external, json.as_bytes(), sub).unwrap()[0].key;

        assert_eq!(source.content(grafted), Some(&Content::Tileset(sub.into())));
        assert_eq!(source.depth(grafted), 2);

        let before = source.len();

        assert!(
            source
                .read(grafted, json.as_bytes(), sub)
                .unwrap_err()
                .contains("includes itself")
        );
        assert!(source.read(grafted, json.as_bytes(), URL).is_err());
        assert_eq!(source.len(), before);
    }

    #[test]
    fn a_tree_stops_growing_at_its_limit() {
        let mut source = Tiles3dSource::limited(URL, 6);
        let root = source.read(ROOT, tileset().as_bytes(), URL).unwrap()[0].key;
        let mut below = Vec::new();

        source.children(root, &mut below);

        let place = below[1].key;

        // 4 tiles and 3 more: past the limit, refused, nothing read
        assert!(
            source
                .read(place, external(2).as_bytes(), "https://example.org/x.json")
                .unwrap_err()
                .contains("more than 6")
        );
        assert_eq!(source.len(), 4);
        assert!(
            source
                .read(place, external(1).as_bytes(), "https://example.org/x.json")
                .is_ok()
        );
        assert_eq!(source.len(), 6);
    }

    /// A tileset of a root tile and `children` tiles
    fn external(children: usize) -> String {
        let children = vec![sphere_tile(3.06, 50.63, 100.0, 1.0, ""); children].join(",");

        format!(
            r#"{{"asset":{{"version":"1.0"}},"geometricError":5,"root":{}}}"#,
            sphere_tile(3.06, 50.63, 800.0, 2.0, &format!(r#","children":[{children}]"#))
        )
    }

    #[test]
    fn a_day_of_external_tilesets_read_and_forgotten_stays_under_the_limit() {
        // 4 tiles for the root tileset, then an external one of 10 tiles at once
        let mut source = Tiles3dSource::limited(URL, 14);
        let root = source.read(ROOT, tileset().as_bytes(), URL).unwrap()[0].key;
        let mut below = Vec::new();

        source.children(root, &mut below);

        let (tile, json) = (below[1].key, external(9));
        let mut former = None;

        for _ in 0..5_000 {
            let children = source
                .read(tile, json.as_bytes(), "https://example.org/x.json")
                .unwrap();

            assert_eq!(source.len(), 14);
            // The keys of the tiles forgotten name none of those read in their place
            assert_ne!(former, Some(children[0].key));
            former = Some(children[0].key);
            source.forget(tile);
            assert_eq!(source.len(), 4);
        }
        assert_eq!((source.tiles.slots(), source.tilesets.slots()), (14, 2));
        // The rest of the tree as it was
        assert_eq!(
            source.content(below[0].key),
            Some(&Content::Mesh("https://example.org/mesh/a.b3dm?key=1".into()))
        );
        assert_eq!(source.root_tile(), Some(root));
    }

    /// A view of one tile of the root one, and of what is under it, to its finest
    struct Over(u64);

    impl streaming::View for Over {
        fn measure<C>(&self, tree: &SpatialTree<C>, node: u32) -> Option<Measure> {
            // The nodes from this one up to the root tileset's, the root tile and the tile seen the last two before it
            let mut path = vec![node];

            while tree.parent(path[path.len() - 1]) != isard_graphic_engine::spatial::NO_NODE {
                path.push(tree.parent(path[path.len() - 1]));
            }

            let under = path.len().checked_sub(3).map(|index| tree.key(path[index]));

            under.is_none_or(|key| key == self.0).then_some(Measure {
                error: f64::INFINITY,
                priority: 0.0,
            })
        }
    }

    #[test]
    fn a_day_over_more_external_tilesets_than_the_limit_holds_loads_them_all() {
        // 40 external tilesets of 10 tiles, for a limit of 250 tiles
        let tiles: Vec<String> = (0..40)
            .map(|i| {
                sphere_tile(
                    3.0,
                    50.0,
                    800.0,
                    2.0,
                    &format!(r#","content":{{"uri":"{i}/tileset.json"}}"#),
                )
            })
            .collect();
        let root = format!(
            r#"{{"asset":{{"version":"1.0"}},"geometricError":500,"root":{}}}"#,
            sphere_tile(
                3.0,
                50.0,
                9000.0,
                64.0,
                &format!(r#","children":[{}]"#, tiles.join(","))
            )
        );
        let mut source = Tiles3dSource::limited(URL, 250);
        let mut streaming = Streaming::<()>::new(DVec3::ZERO, 16.0, usize::MAX);
        let motion = streaming::Motion {
            changed: true,
            moving: false,
        };

        streaming.kept_read_nodes = 60;
        source.read(ROOT, root.as_bytes(), URL).unwrap();

        let root_tile = source.root_tile().unwrap();
        let mut seen = Vec::new();

        source.children(root_tile, &mut seen);
        for frame in 0..5 * 40 * 10 {
            let view = Over(seen[frame / 10 % 40].key);

            streaming.update(&source, &view, motion, frame as f64 * 16.0);

            let work = streaming.take_work();

            for key in work.forgotten {
                source.forget(key);
            }
            for load in work.load {
                let url = match source.content(load.key) {
                    Some(Content::Tileset(url)) => url.clone(),
                    content => panic!("{content:?} asked for"),
                };
                let children = source.read(load.key, external(9).as_bytes(), &url).unwrap();

                streaming.children_loaded(load.node, &source, &children);
            }
            // Its tiles are there before the view leaves
            assert!(frame % 10 < 9 || streaming.wanted().len() == 9, "frame {frame}");
        }
        assert!(source.tiles.slots() <= 250, "{}", source.tiles.slots());
    }

    #[test]
    fn a_tileset_forgotten_takes_with_it_those_read_under_it() {
        let mut source = Tiles3dSource::new(URL);
        let root = source.read(ROOT, tileset().as_bytes(), URL).unwrap()[0].key;
        let mut below = Vec::new();

        source.children(root, &mut below);

        // The external tileset is one like the first, whose own external tileset is read too
        let nested = "https://example.org/nested/tileset.json";
        let grafted = source.read(below[1].key, tileset().as_bytes(), nested).unwrap()[0].key;
        let mut under = Vec::new();

        source.children(grafted, &mut under);
        source
            .read(under[1].key, external(3).as_bytes(), "https://example.org/x.json")
            .unwrap();
        assert_eq!((source.len(), source.tilesets.len()), (11, 3));

        source.forget(below[1].key);
        assert_eq!((source.len(), source.tilesets.len()), (4, 1));
        assert!(source.read(below[1].key, tileset().as_bytes(), nested).is_ok());
    }

    #[test]
    fn a_tileset_under_a_tile_with_children_is_refused() {
        let mut source = Tiles3dSource::new(URL);
        let root = source.read(ROOT, tileset().as_bytes(), URL).unwrap()[0].key;
        let before = source.len();
        let error = source
            .read(root, tileset().as_bytes(), "https://example.org/mesh/root.b3dm")
            .unwrap_err();

        assert!(error.contains("a tile that has children"), "{error}");
        assert_eq!(source.len(), before);
    }

    #[test]
    fn the_volumes_of_a_source_of_altitudes_are_raised_by_the_geoid() {
        let root = |geoid: bool| {
            let mut source = Tiles3dSource::new(URL).raised_by_geoid(geoid);
            let root = source.read(ROOT, tileset().as_bytes(), URL).unwrap()[0];

            (source.volume(root.key).center, root.bounds)
        };
        let ((as_given, _), (raised, bounds)) = (root(false), root(true));

        // The tile given 30 m high over Lille, where RAF20 has the geoid 43.94 m above the ellipsoid (PROJ's `cct`)
        assert!((as_given.z - 30.0).abs() < 1e-6);
        assert!((raised.z - 73.94).abs() < 0.05, "{}", raised.z);
        // The tree's sphere too
        let center = geodesy::from_ecef(DVec3::new(bounds[0].into(), bounds[1].into(), bounds[2].into()));

        assert!((center.z - raised.z).abs() < 1.0);
    }

    #[test]
    fn boxes_overlap_across_the_antimeridian() {
        // Fiji's Taveuni, from 179.8 to 180.2
        let taveuni = [179.8, -17.0, 180.2, -16.7];

        assert!(overlap(taveuni, [-179.9, -17.0, -179.5, -16.8]));
        assert!(overlap([-179.9, -17.0, -179.5, -16.8], taveuni));
        assert!(!overlap(taveuni, [-179.7, -17.0, -179.5, -16.8]));
        assert!(!overlap(taveuni, [-10.0, -17.0, 10.0, -16.8]));
    }

    #[test]
    fn a_content_not_read_does_not_hide_the_next_one() {
        let json = format!(
            r#"{{"root":{}}}"#,
            sphere_tile(
                3.06,
                50.63,
                800.0,
                2.0,
                r#","contents":[{"uri":"a.geojson"},{"uri":"b.glb"}]"#
            )
        );
        let mut source = Tiles3dSource::new(URL);
        let root = source.read(ROOT, json.as_bytes(), URL).unwrap()[0];

        assert_eq!(root.flags, HAS_CONTENT);
        assert!(matches!(source.content(root.key), Some(Content::Mesh(url)) if url.contains("b.glb")));
    }
}
