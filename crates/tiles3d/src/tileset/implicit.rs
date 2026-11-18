//! Implicit tiling (3D Tiles 1.1, and `3DTILES_implicit_tiling`): QUADTREE and OCTREE tilesets whose tiles are
//! given by the availability bits of subtree files rather than listed. Placeholders stand for what is not expanded
//! yet; a subtree becomes nodes a few levels at a time.

use super::json::ImplicitJson;
use super::volume::Volume;
use super::{Base, Content, Tree, classify, resolve};
use crate::bytes::{trim_padding, u64_at};
use glam::{DMat4, DVec3};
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

/// Deepest subtree file allowed: its bitstreams index `branching^levels` bits in u64
const MAX_SUBTREE_LEVELS: [u32; 2] = [31, 20];
/// Levels of a subtree turned into nodes at once (the deeper ones wait behind placeholders)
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

/// An implicit node waiting for its expansion: `tile` and below, from `subtree` if already loaded (else its file is
/// the content of the node)
pub(super) struct Placeholder {
    /// The tiling it belongs to
    tiling: Rc<Implicit>,
    /// The implicit tile it stands for
    tile: Coord,
    /// The subtree holding `tile`, None while its file is to download
    pub(super) subtree: Option<Rc<Subtree>>,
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
    let index = |v: &Value| v.as_u64().and_then(|n| usize::try_from(n).ok());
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

impl Tree {
    /// A node standing for the implicit tile `tile` and below until they are expanded: its content is the subtree
    /// file (the one to download, or the one already in memory)
    pub(super) fn placeholder(
        &mut self,
        tiling: &Rc<Implicit>,
        tile: Coord,
        subtree: Option<Rc<Subtree>>,
        depth: u32,
    ) -> usize {
        let url = subtree
            .as_ref()
            .map_or_else(|| tile.fill(&tiling.subtrees), |s| s.url.clone());
        let base = tiling.base(tile, depth);
        let index = self.push(&base, vec![Content::Tileset(url)]);

        self.pending.insert(
            index,
            Placeholder {
                tiling: tiling.clone(),
                tile,
                subtree,
            },
        );

        index
    }

    /// Expands a placeholder: its tile and the levels below it, grafted under it. Returns the tile's node, or the
    /// placeholder itself (left empty) if the tile is not available
    pub(super) fn expand(
        &mut self,
        index: usize,
        placeholder: Placeholder,
        bytes: &[u8],
        url: &str,
    ) -> Result<usize, String> {
        let Placeholder { tiling, tile, subtree } = placeholder;
        let subtree = match subtree {
            Some(s) => s,
            None => Rc::new(parse_subtree(bytes, url, tile, &tiling)?),
        };

        // Once expanded the placeholder is a plain empty node
        self.nodes[index].content = Content::None;

        let local = tile.level - subtree.root.level;

        if !subtree.tiles.get(tiling.bit(&subtree, tile, local)) {
            return Ok(index);
        }

        let depth = self.nodes[index].depth + 1;
        let chunk = CHUNK_LEVELS[usize::from(tiling.octree)];
        let node = self.expand_tile(&tiling, &subtree, tile, chunk, depth);

        self.nodes[index].children.push(node);

        Ok(node)
    }

    /// Nodes of an available implicit tile and of its available descendants, `levels` deep; deeper ones and child
    /// subtrees as placeholders
    fn expand_tile(
        &mut self,
        tiling: &Rc<Implicit>,
        subtree: &Rc<Subtree>,
        tile: Coord,
        levels: u32,
        depth: u32,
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
        let index = self.push(&tiling.base(tile, depth), contents);

        if tile.level + 1 >= tiling.available_levels {
            return index;
        }

        for child in tile.children(tiling.octree) {
            let node = if local + 1 == tiling.subtree_levels {
                // The root of a child subtree
                let (x, y, z) = relative(subtree, child, local + 1);

                subtree
                    .children
                    .get(morton(x, y, z, tiling.octree))
                    .then(|| self.placeholder(tiling, child, None, depth + 1))
            } else if !subtree.tiles.get(tiling.bit(subtree, child, local + 1)) {
                None
            } else if levels > 1 {
                Some(self.expand_tile(tiling, subtree, child, levels - 1, depth + 1))
            } else {
                Some(self.placeholder(tiling, child, Some(subtree.clone()), depth + 1))
            };

            if let Some(node) = node {
                self.nodes[index].children.push(node);
            }
        }

        index
    }
}

impl Implicit {
    /// The implicit tiling of a tile: its scheme and levels checked, its templates resolved against the tileset's
    /// `url`, its root's volume and `base` fields kept for the tiles below. Errors on a sphere or bad levels
    pub(super) fn new(
        json: &ImplicitJson,
        url: &str,
        contents: &[&String],
        volume: Volume,
        base: &Base,
    ) -> Result<Self, String> {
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
            error: base.error,
            transform: base.transform,
            replace: base.replace,
            y_up: base.y_up,
        })
    }

    /// Bit of a tile in the availability of its subtree: levels one after the other, Morton order within a level
    fn bit(&self, subtree: &Subtree, tile: Coord, local: u32) -> u64 {
        let branching = self.branching();
        let (x, y, z) = relative(subtree, tile, local);

        (branching.pow(local) - 1) / (branching - 1) + morton(x, y, z, self.octree)
    }

    /// Bounding sphere and box, error and the rest of an implicit tile
    fn base(&self, tile: Coord, depth: u32) -> Base {
        let volume = self.volume.subdivide(tile, self.octree);
        let (center, radius) = volume.sphere(&self.transform).unwrap_or((DVec3::ZERO, 0.0));

        Base {
            center,
            radius,
            bounds: volume.oriented(&self.transform),
            error: self.error / f64::from(tile.level).exp2(),
            replace: self.replace,
            transform: self.transform,
            y_up: self.y_up,
            depth,
        }
    }
}

#[cfg(test)]
mod tests;
