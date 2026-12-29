//! Implicit tiling (3D Tiles 1.1, and `3DTILES_implicit_tiling`): QUADTREE and OCTREE tilesets whose tiles are
//! given by the availability bits of subtree files rather than listed. A placeholder tile stands for what is not
//! expanded yet, its content the subtree file holding it; a subtree becomes tiles a few levels at a time
//! (`CHUNK_LEVELS`), the deeper ones behind placeholders that expand from the subtree already in memory.
//!
//! Not read: the metadata of the tiles and of their contents (`TILE_BOUNDING_BOX`, `TILE_MINIMUM_HEIGHT`,
//! `TILE_GEOMETRIC_ERROR`…), which the specification gives precedence over the volumes and errors worked out here. The
//! tiles of such a tileset are drawn, in looser volumes, at a level that may not be its author's.

use super::tileset::{Content, ImplicitJson, Tile, Tiles, classify};
use super::volume::Volume;
use glam::{DMat4, DVec3};
use isard_graphic_engine::formats::bytes::{index, trim_padding, u64_at};
use isard_system::url::resolve_signed as resolve;
use serde_json::Value;
use std::rc::Rc;

/// Coordinates of an implicit tile
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Coord {
    /// Level in the whole tiling, 0 at its root tile
    pub(super) level: u32,
    /// Column at that level, 0 to 2^level - 1
    pub(super) x: u32,
    /// Row at that level, 0 to 2^level - 1
    pub(super) y: u32,
    /// Height at that level, 0 to 2^level - 1 (always 0 in a quadtree)
    pub(super) z: u32,
}

impl Coord {
    /// The root tile of a tiling
    pub(super) const ROOT: Self = Self {
        level: 0,
        x: 0,
        y: 0,
        z: 0,
    };

    /// Its 4 (quadtree) or 8 (octree) children, in Morton order
    fn children(self, octree: bool) -> impl Iterator<Item = Self> {
        let n = if octree { 8 } else { 4 };

        (0..n).map(move |k| Self {
            level: self.level + 1,
            x: self.x * 2 + (k & 1),
            y: self.y * 2 + ((k >> 1) & 1),
            z: self.z * 2 + ((k >> 2) & 1),
        })
    }

    /// Fills a template URI (`{level}`, `{x}`, `{y}`, `{z}`)
    fn fill(self, template: &str) -> String {
        template
            .replace("{level}", &self.level.to_string())
            .replace("{x}", &self.x.to_string())
            .replace("{y}", &self.y.to_string())
            .replace("{z}", &self.z.to_string())
    }
}

/// Morton index: the bits of x, y (and z) interleaved, x lowest
fn morton(x: u32, y: u32, z: u32, octree: bool) -> u64 {
    let dimensions = if octree { 3 } else { 2 };
    let mut index = 0u64;

    for i in 0..32u32 {
        let bit = |v: u32| u64::from((v >> i) & 1);
        let at = i * dimensions;

        if at >= 64 {
            break;
        }

        let put = |v: u32, offset: u32| bit(v).checked_shl(at + offset).unwrap_or(0);

        index |= put(x, 0) | put(y, 1);

        if octree {
            index |= put(z, 2);
        }
    }

    index
}

/// Coordinates of a tile relative to the root of a subtree, `local` levels below it
fn relative(subtree: &Subtree, tile: Coord, local: u32) -> (u32, u32, u32) {
    let root = subtree.root;
    let shift = |v: u32| v.checked_shl(local).unwrap_or(0);

    (
        tile.x.wrapping_sub(shift(root.x)),
        tile.y.wrapping_sub(shift(root.y)),
        tile.z.wrapping_sub(shift(root.z)),
    )
}

/// Deepest subtree file allowed: its bitstreams index `branching^levels` bits in u64 (quadtree, octree)
const MAX_SUBTREE_LEVELS: [u32; 2] = [31, 20];
/// Levels of a subtree turned into nodes at once (the deeper ones wait behind placeholders;
/// quadtree, octree)
const CHUNK_LEVELS: [u32; 2] = [4, 3];
/// Implicit levels: tile coordinates are u32
const MAX_LEVELS: u32 = 31;
/// Bytes of the binary subtree header: magic, version, JSON length (u64), binary length (u64)
const SUBTREE_HEADER: usize = 24;

/// An implicit tileset: its root tile and how it subdivides
pub(super) struct Implicit {
    /// OCTREE, else QUADTREE
    octree: bool,
    /// Levels of each subtree file
    subtree_levels: u32,
    /// Levels of the whole tiling (at most `MAX_LEVELS`)
    available_levels: u32,
    /// Template URI of the subtree files, resolved against the tileset
    subtrees: String,
    /// Template URIs of the contents, resolved against the tileset
    contents: Vec<String>,
    /// Bounding volume of the root tile, halved at each level
    volume: Volume,
    /// Geometric error of the root tile (metres), halved at each level
    error: f64,
    /// World transform of the root tile, shared by all
    transform: DMat4,
    /// REPLACE refinement, shared by all
    replace: bool,
    /// glTF y-up, shared by all
    y_up: bool,
}

impl Implicit {
    /// Children per tile: 4 or 8
    fn branching(&self) -> u64 {
        if self.octree { 8 } else { 4 }
    }
}

/// Availability bits of a subtree
enum Bits {
    /// Every bit the same (`constant`)
    Constant(bool),
    /// A bitstream, least significant bit first in each byte
    Stream(Vec<u8>),
}

impl Bits {
    /// Bit `i`, false past the end of the stream
    fn get(&self, i: u64) -> bool {
        match self {
            Self::Constant(c) => *c,
            Self::Stream(s) => usize::try_from(i / 8)
                .ok()
                .and_then(|b| s.get(b))
                .is_some_and(|b| b >> (i % 8) & 1 == 1),
        }
    }
}

/// A loaded subtree: availability of its tiles, of their contents, of the subtrees below it
pub(super) struct Subtree {
    /// Its root tile
    root: Coord,
    /// Its file, resolved
    url: String,
    /// Availability of its tiles (`tileAvailability`), level after level, Morton order within one
    tiles: Bits,
    /// Availability of each content of its tiles (`contentAvailability`), in the order of `Implicit::contents`
    contents: Vec<Bits>,
    /// Availability of the subtrees below its last level (`childSubtreeAvailability`), Morton order
    children: Bits,
}

/// An implicit tile waiting for its expansion: `tile` and below, from `subtree` if already loaded (else its file is
/// the content of the placeholder tile)
pub struct Placeholder {
    /// The tiling it belongs to
    tiling: Rc<Implicit>,
    /// The implicit tile it stands for
    tile: Coord,
    /// The subtree holding `tile`, None while its file is to download
    subtree: Option<Rc<Subtree>>,
    /// The depth of the placeholder tile in the whole tree
    depth: u32,
}

/// Parses a subtree file (binary `.subtree` or JSON) rooted at `root` (3D Tiles 1.1, Implicit Tiling, Subtrees)
fn parse_subtree(bytes: &[u8], url: &str, root: Coord, tiling: &Implicit) -> Result<Subtree, String> {
    let bad = || "bad subtree".to_string();
    // Binary format: magic `subt`, version 1, JSON length and binary length (u64), then the JSON and binary chunks;
    // a JSON subtree has no binary chunk (its buffers would be external, unsupported)
    let (json, binary): (Value, &[u8]) = if bytes.starts_with(b"subt") {
        if bytes.get(4..8) != Some(&1u32.to_le_bytes()[..]) {
            return Err("subtree version 1 expected".into());
        }

        let json_length = u64_at(bytes, 8).and_then(|n| usize::try_from(n).ok()).ok_or_else(bad)?;
        let binary_length = u64_at(bytes, 16)
            .and_then(|n| usize::try_from(n).ok())
            .ok_or_else(bad)?;
        let json_end = json_length.checked_add(SUBTREE_HEADER).ok_or_else(bad)?;
        let text = bytes.get(SUBTREE_HEADER..json_end).ok_or("truncated subtree")?;
        let binary = json_end
            .checked_add(binary_length)
            .and_then(|end| bytes.get(json_end..end))
            .ok_or("truncated subtree")?;

        (
            serde_json::from_slice(trim_padding(text)).map_err(|e| format!("subtree: {e}"))?,
            binary,
        )
    } else {
        (
            serde_json::from_slice(trim_padding(bytes)).map_err(|e| format!("subtree: {e}"))?,
            &[],
        )
    };
    // Buffer views: only the internal buffer (the binary chunk, no `uri`) is read
    let view = |i: usize| -> Result<&[u8], String> {
        let view = &json["bufferViews"][i];
        let buffer = &json["buffers"][index(&view["buffer"]).ok_or_else(bad)?];

        if !buffer.is_object() || !buffer["uri"].is_null() {
            return Err("subtree buffers outside the subtree file are unsupported".into());
        }

        let start = if view["byteOffset"].is_null() {
            0
        } else {
            index(&view["byteOffset"]).ok_or_else(bad)?
        };
        let length = index(&view["byteLength"]).ok_or_else(bad)?;

        start
            .checked_add(length)
            .and_then(|end| binary.get(start..end))
            .ok_or_else(|| "subtree buffer view out of range".into())
    };
    // Availability: a `constant` (0 or 1), or a `bitstream` buffer view of at least `count` bits (`bufferView` in
    // `3DTILES_implicit_tiling`)
    let bits = |v: &Value, count: u64| -> Result<Bits, String> {
        if let Some(c) = v["constant"].as_u64() {
            return Ok(Bits::Constant(c == 1));
        }

        let stream = index(&v["bitstream"])
            .or(index(&v["bufferView"]))
            .ok_or("subtree availability")?;
        let stream = view(stream)?;

        if (stream.len() as u64) < count.div_ceil(8) {
            return Err("subtree availability too short".into());
        }

        Ok(Bits::Stream(stream.to_vec()))
    };
    // Bit counts: (n^levels - 1) / (n - 1) tiles over the subtree's levels, n^levels child subtrees below its last
    let branching = tiling.branching();
    let levels = tiling.subtree_levels;
    let child_bits = branching.pow(levels);
    let tile_bits = (child_bits - 1) / (branching - 1);
    // One content availability per content of the tiles (an object alone in `3DTILES_implicit_tiling`)
    let contents = match &json["contentAvailability"] {
        Value::Array(a) => a.iter().collect(),
        Value::Null => Vec::new(),
        one => vec![one],
    };

    Ok(Subtree {
        root,
        url: url.to_owned(),
        tiles: bits(&json["tileAvailability"], tile_bits)?,
        contents: (0..tiling.contents.len())
            .map(|k| {
                contents
                    .get(k)
                    .map_or(Ok(Bits::Constant(false)), |c| bits(c, tile_bits))
            })
            .collect::<Result<_, _>>()?,
        children: if levels > 0 {
            bits(&json["childSubtreeAvailability"], child_bits)?
        } else {
            Bits::Constant(false)
        },
    })
}

impl Placeholder {
    /// The tile standing for the implicit tile `tile` and below until they are expanded: its content is the subtree
    /// file (the one to download, or the one already in memory)
    pub(super) fn tile(tiling: Rc<Implicit>, tile: Coord, subtree: Option<Rc<Subtree>>, depth: u32) -> Tile {
        let url = subtree
            .as_ref()
            .map_or_else(|| tile.fill(&tiling.subtrees), |s| s.url.clone());
        let mut placeholder = tiling.tile(tile, depth, vec![Content::Tileset(url)]);

        placeholder.implicit = Some(Self {
            tiling,
            tile,
            subtree,
            depth,
        });

        placeholder
    }

    /// Whether its subtree is in memory already: `expand(&[], "")` needs no download
    #[must_use]
    pub fn in_memory(&self) -> bool {
        self.subtree.is_some()
    }

    /// The tiles it stands for, from its subtree file (`bytes`, downloaded from `url`; ignored when the subtree is in
    /// memory), each to `tiles` before its children: its tile first, deeper levels and child subtrees as placeholders.
    /// Returns its tile's index, None when its tile is not available (the placeholder is then an empty tile).
    ///
    /// # Errors
    ///
    /// A subtree file that does not parse, or whose availability is too short or in a buffer outside the file.
    pub fn expand<T: Tiles>(self, bytes: &[u8], url: &str, tiles: &mut T) -> Result<Option<usize>, String> {
        let Self {
            tiling,
            tile,
            subtree,
            depth,
        } = self;
        let subtree = match subtree {
            Some(s) => s,
            None => Rc::new(parse_subtree(bytes, url, tile, &tiling)?),
        };
        let local = tile.level - subtree.root.level;

        if !subtree.tiles.get(tiling.bit(&subtree, tile, local)) {
            return Ok(None);
        }

        let chunk = CHUNK_LEVELS[usize::from(tiling.octree)];

        Ok(Some(expand_tile(&tiling, &subtree, tile, chunk, depth + 1, tiles)))
    }
}

/// Reads an available implicit tile and its available descendants, `levels` deep, into `tiles`; deeper ones and child
/// subtrees as placeholders. Returns its index
fn expand_tile<T: Tiles>(
    tiling: &Rc<Implicit>,
    subtree: &Rc<Subtree>,
    tile: Coord,
    levels: u32,
    depth: u32,
    tiles: &mut T,
) -> usize {
    let local = tile.level - subtree.root.level;
    let bit = tiling.bit(subtree, tile, local);
    let contents = tiling
        .contents
        .iter()
        .zip(&subtree.contents)
        .filter(|(_, available)| available.get(bit))
        .map(|(template, _)| classify("", &tile.fill(template)))
        .collect();
    let index = tiles.push(tiling.tile(tile, depth, contents));

    if tile.level + 1 >= tiling.available_levels {
        return index;
    }

    for child in tile.children(tiling.octree) {
        let node = if local + 1 == tiling.subtree_levels {
            // The root of a child subtree
            let (x, y, z) = relative(subtree, child, local + 1);

            if subtree.children.get(morton(x, y, z, tiling.octree)) {
                Some(tiles.push(Placeholder::tile(tiling.clone(), child, None, depth + 1)))
            } else {
                None
            }
        } else if !subtree.tiles.get(tiling.bit(subtree, child, local + 1)) {
            None
        } else if levels > 1 {
            Some(expand_tile(tiling, subtree, child, levels - 1, depth + 1, tiles))
        } else {
            Some(tiles.push(Placeholder::tile(
                tiling.clone(),
                child,
                Some(subtree.clone()),
                depth + 1,
            )))
        };

        if let Some(node) = node {
            tiles.add_child(index, node);
        }
    }

    index
}

/// The tile an implicit tiling is declared on: what the tiles below take from it
pub(super) struct RootTile {
    /// Its bounding volume, halved at each level
    pub volume: Volume,
    /// Its geometric error (metres), halved at each level
    pub error: f64,
    /// Its world transform, shared by all
    pub transform: DMat4,
    /// REPLACE refinement, shared by all
    pub replace: bool,
    /// glTF y-up, shared by all
    pub y_up: bool,
}

impl Implicit {
    /// The implicit tiling of a tile: its scheme and levels checked, its templates resolved against the tileset's
    /// `url`, its root tile's fields kept for the tiles below. Errors on a sphere or bad levels
    pub(super) fn new(json: &ImplicitJson, url: &str, contents: &[&String], root: &RootTile) -> Result<Self, String> {
        let RootTile {
            volume,
            error,
            transform,
            replace,
            y_up,
        } = *root;
        let octree = match json.subdivision_scheme.as_str() {
            "QUADTREE" => false,
            "OCTREE" => true,
            other => return Err(format!("implicit tiling {other} unsupported")),
        };

        if matches!(volume, Volume::Sphere(_)) {
            return Err("implicit tiling of a bounding sphere".into());
        }

        let subtree_levels = json.subtree_levels;

        if subtree_levels == 0 || subtree_levels > MAX_SUBTREE_LEVELS[usize::from(octree)] {
            return Err("implicit tiling: bad subtreeLevels".into());
        }

        let available_levels = json
            .available_levels
            .or(json.maximum_level.map(|m| m.saturating_add(1)))
            .ok_or("implicit tiling without availableLevels")?
            .min(MAX_LEVELS);

        if available_levels == 0 {
            return Err("implicit tiling: bad availableLevels".into());
        }

        Ok(Self {
            octree,
            subtree_levels,
            available_levels,
            subtrees: resolve(url, &json.subtrees.uri),
            contents: contents.iter().map(|uri| resolve(url, uri)).collect(),
            volume,
            error,
            transform,
            replace,
            y_up,
        })
    }

    /// Bit of a tile in the availability of its subtree: levels one after the other, Morton order within a level
    fn bit(&self, subtree: &Subtree, tile: Coord, local: u32) -> u64 {
        let branching = self.branching();
        let (x, y, z) = relative(subtree, tile, local);

        (branching.pow(local) - 1) / (branching - 1) + morton(x, y, z, self.octree)
    }

    /// An implicit tile with `contents`: its bounding sphere and box, its error halved at each level, the rest its
    /// root's
    fn tile(&self, tile: Coord, depth: u32, contents: Vec<Content>) -> Tile {
        let volume = self.volume.subdivide(tile, self.octree);
        let (center, radius) = volume.sphere(&self.transform).unwrap_or((DVec3::ZERO, 0.0));

        Tile {
            center,
            radius,
            bounds: volume.oriented(&self.transform),
            request_volume: None,
            ground: volume.ground(&self.transform, center, radius),
            error: self.error / f64::from(tile.level).exp2(),
            replace: self.replace,
            contents,
            transform: self.transform,
            y_up: self.y_up,
            depth,
            children: Vec::new(),
            implicit: None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::tileset::{Inherited, read_list};
    use super::*;

    impl Placeholder {
        /// `expand` into a list
        fn expand_list(self, bytes: &[u8], url: &str) -> Result<Vec<Tile>, String> {
            let mut tiles = Vec::new();

            self.expand(bytes, url, &mut tiles)?;

            Ok(tiles)
        }
    }

    /// A quadtree over a region around Lille: subtrees of 2 levels, 4 levels in all; its placeholder tile
    fn implicit() -> Tile {
        let r = |d: f64| d.to_radians();
        let json = format!(
            r#"{{"asset":{{"version":"1.1"}},"geometricError":1000,"root":{{
                "boundingVolume":{{"region":[{},{},{},{},0,100]}},"geometricError":500,"refine":"REPLACE",
                "content":{{"uri":"content/{{level}}/{{x}}/{{y}}.glb"}},
                "implicitTiling":{{"subdivisionScheme":"QUADTREE","subtreeLevels":2,"availableLevels":4,
                    "subtrees":{{"uri":"subtrees/{{level}}/{{x}}/{{y}}.subtree"}}}}}}}}"#,
            r(3.0),
            r(50.58),
            r(3.12),
            r(50.68)
        );
        let mut tiles = read_list(
            json.as_bytes(),
            "https://example.org/implicit/tileset.json?key=1",
            &Inherited::ROOT,
        )
        .unwrap();

        assert_eq!(tiles.len(), 1);

        tiles.remove(0)
    }

    /// A binary subtree file
    fn subtree_file(json: &str, binary: &[u8]) -> Vec<u8> {
        let mut text = json.as_bytes().to_vec();

        while !text.len().is_multiple_of(8) {
            text.push(b' ');
        }

        let mut out = b"subt".to_vec();

        out.extend(1u32.to_le_bytes());
        out.extend((text.len() as u64).to_le_bytes());
        out.extend((binary.len() as u64).to_le_bytes());
        out.extend(text);
        out.extend(binary);

        out
    }

    /// Subtree 0/0/0 of `implicit()`: the root (no content), tiles 1/0/0 and 1/1/1 (with content), subtree 2/0/0 below
    fn root_subtree() -> Vec<u8> {
        let mut binary = vec![0u8; 24];

        binary[0] = 0b1_0011;
        binary[8] = 0b1_0010;
        binary[16] = 0b1;

        subtree_file(
            r#"{"buffers":[{"byteLength":24}],"bufferViews":[
                {"buffer":0,"byteOffset":0,"byteLength":1},{"buffer":0,"byteOffset":8,"byteLength":1},
                {"buffer":0,"byteOffset":16,"byteLength":2}],
                "tileAvailability":{"bitstream":0},"contentAvailability":[{"bitstream":1}],
                "childSubtreeAvailability":{"bitstream":2}}"#,
            &binary,
        )
    }

    /// The placeholder of a tile
    fn placeholder(tile: Tile) -> Placeholder {
        tile.implicit.expect("a placeholder")
    }

    #[test]
    fn implicit_tiling_grows_from_its_subtrees() {
        let url = |s: &str| format!("https://example.org/implicit/{s}?key=1");
        let root = implicit();

        assert_eq!(root.contents, [Content::Tileset(url("subtrees/0/0/0.subtree"))]);
        assert_eq!(root.depth, 0);

        let root = placeholder(root);

        assert!(!root.in_memory());

        let tiles = root
            .expand_list(&root_subtree(), &url("subtrees/0/0/0.subtree"))
            .unwrap();

        // The root (no content), 1/0/0 and the placeholder of subtree 2/0/0 below it, 1/1/1
        assert_eq!(tiles.len(), 4);
        assert_eq!(tiles[0].contents, []);
        assert_eq!(tiles[0].depth, 1);
        assert_eq!(tiles[0].children, [1, 3]);
        assert_eq!(tiles[1].contents, [Content::Mesh(url("content/1/0/0.glb"))]);
        assert_eq!(tiles[3].contents, [Content::Mesh(url("content/1/1/1.glb"))]);
        assert!((tiles[1].error - 250.0).abs() < 1e-9);
        assert_eq!(tiles[1].children, [2]);
        assert_eq!(tiles[3].children, Vec::<usize>::new());
        assert_eq!(tiles[2].contents, [Content::Tileset(url("subtrees/2/0/0.subtree"))]);
        assert_eq!(tiles[2].depth, 3);

        // The south-west child is west and south of the north-east one
        let [a, b] = [&tiles[1], &tiles[3]].map(|t| t.bounds.unwrap().center);

        assert!(a.x < b.x && a.y < b.y, "{a} {b}");

        // Subtree 2/0/0 in JSON, everything available: its root and 4 children, the last level
        let constant = br#"{"tileAvailability":{"constant":1},"contentAvailability":[{"constant":1}],
            "childSubtreeAvailability":{"constant":0}}"#;
        let mut tiles = tiles;
        let below = placeholder(tiles.remove(2))
            .expand_list(constant, &url("subtrees/2/0/0.subtree"))
            .unwrap();

        assert_eq!(below.len(), 5);
        assert_eq!(below[0].contents, [Content::Mesh(url("content/2/0/0.glb"))]);
        assert_eq!(below[0].children, [1, 2, 3, 4]);
        assert_eq!(below[0].depth, 4, "below its placeholder");
        assert!(below[1..].iter().all(|t| t.children.is_empty() && t.implicit.is_none()));
    }

    #[test]
    fn a_tile_not_available_expands_into_nothing() {
        let nothing = br#"{"tileAvailability":{"constant":0},"childSubtreeAvailability":{"constant":0}}"#;

        assert!(placeholder(implicit()).expand_list(nothing, "").unwrap().is_empty());
    }

    #[test]
    fn deep_subtrees_expand_a_few_levels_at_a_time() {
        let r = |d: f64| d.to_radians();
        let json = format!(
            r#"{{"asset":{{"version":"1.1"}},"geometricError":1000,"root":{{
                "boundingVolume":{{"region":[{},{},{},{},0,100]}},"geometricError":500,
                "content":{{"uri":"c/{{level}}/{{x}}/{{y}}/{{z}}"}},
                "implicitTiling":{{"subdivisionScheme":"OCTREE","subtreeLevels":6,"availableLevels":6,
                    "subtrees":{{"uri":"s/{{level}}/{{x}}/{{y}}/{{z}}.json"}}}}}}}}"#,
            r(3.0),
            r(50.58),
            r(3.12),
            r(50.68)
        );
        let mut root = read_list(json.as_bytes(), "https://example.org/o/tileset.json", &Inherited::ROOT).unwrap();
        let constant = br#"{"tileAvailability":{"constant":1},"contentAvailability":[{"constant":1}],
            "childSubtreeAvailability":{"constant":0}}"#;
        let mut tiles = placeholder(root.remove(0))
            .expand_list(constant, "https://example.org/o/s/0/0/0/0.json")
            .unwrap();

        // 3 levels (1 + 8 + 64 tiles), then 512 placeholders expanding from memory
        assert_eq!(tiles.len(), 73 + 512);
        // Contents without extension are taken for meshes (the decoder tells by the bytes)
        assert_eq!(
            tiles[0].contents,
            [Content::Mesh("https://example.org/o/c/0/0/0/0".into())]
        );

        let last = placeholder(tiles.pop().unwrap());

        assert!(last.in_memory());

        let below = last.expand_list(&[], "").unwrap();

        assert_eq!(below.len(), 73);
        assert_eq!(
            below[0].contents,
            [Content::Mesh("https://example.org/o/c/3/7/7/7".into())]
        );
    }

    #[test]
    fn malformed_implicit_tilesets_are_errors() {
        // Too short a bitstream, an external buffer, garbage
        let short = subtree_file(
            r#"{"buffers":[{"byteLength":1}],"bufferViews":[{"buffer":0,"byteLength":1}],
                "tileAvailability":{"bitstream":0},"childSubtreeAvailability":{"bitstream":0}}"#,
            &[0xff],
        );
        let external = br#"{"buffers":[{"byteLength":8,"uri":"a.bin"}],"bufferViews":[{"buffer":0,"byteLength":8}],
            "tileAvailability":{"bitstream":0},"childSubtreeAvailability":{"constant":0}}"#;

        for file in [&short[..], external, b"subt\x01\0\0\0\xff\xff\xff\xff\xff\xff\xff\xff"] {
            assert!(placeholder(implicit()).expand_list(file, "").is_err());
        }

        // Schemes and levels
        for implicit in [
            r#""subdivisionScheme":"S2","subtreeLevels":2,"availableLevels":2"#,
            r#""subdivisionScheme":"QUADTREE","subtreeLevels":0,"availableLevels":2"#,
            r#""subdivisionScheme":"QUADTREE","subtreeLevels":40,"availableLevels":2"#,
            r#""subdivisionScheme":"QUADTREE","subtreeLevels":2,"availableLevels":0"#,
        ] {
            let json = format!(
                r#"{{"asset":{{"version":"1.1"}},"geometricError":1,"root":{{"boundingVolume":{{"region":[0,0,0.1,0.1,0,1]}},
                "geometricError":1,"implicitTiling":{{{implicit},"subtrees":{{"uri":"s"}}}}}}}}"#
            );

            assert!(read_list(json.as_bytes(), "", &Inherited::ROOT).is_err(), "{implicit}");
        }
    }

    #[test]
    fn mutated_subtrees_never_panic() {
        let file = root_subtree();
        let mut r = 0x2545_F491_4F6C_DD1Du64;
        let mut next = move |n: usize| {
            r ^= r << 13;
            r ^= r >> 7;
            r ^= r << 17;

            (r % n as u64) as usize
        };

        for _ in 0..3000 {
            let mut bytes = file.clone();

            for _ in 0..=next(4) {
                let i = next(bytes.len());

                bytes[i] = [0, 0xff, b'9', b'"', b'{', next(256) as u8][next(6)];
            }
            bytes.truncate(bytes.len() - next(8));

            // Then every placeholder the subtree leaves in memory
            let mut pending: Vec<Tile> = placeholder(implicit()).expand_list(&bytes, "").unwrap_or_default();

            while let Some(tile) = pending.pop() {
                if let Some(p) = tile.implicit.filter(Placeholder::in_memory) {
                    pending.extend(p.expand_list(&[], "").expect("a subtree in memory"));
                }
            }
        }
    }
}
