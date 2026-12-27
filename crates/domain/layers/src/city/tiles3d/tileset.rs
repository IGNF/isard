//! A 3D Tiles tileset read (`tileset.json`, an external tileset, OGC 3D Tiles 1.0 and 1.1): its tiles as plain values,
//! each with its bounding sphere and oriented box (`super::volume`), its geometric error, its refinement, the URIs of
//! its contents resolved against the tileset, its transform and the up axis of its glTF. A tile with implicit tiling
//! (`super::implicit`) is read as a placeholder whose content is its first subtree file: the tiles below come from that
//! file once loaded (`Placeholder::expand`).
//!
//! Only the reading is here: the tree the tiles go into and its traversal are the layer's
//! (`graphic-engine::streaming`). Only the fields read are declared (serde), unknown ones are ignored.

use super::implicit::{Coord, Implicit, Placeholder, RootTile};
use super::volume::{Volume, largest_scale};
use glam::{DMat4, DVec3};
use isard_map::camera::volumes::{OrientedBox, Volume as Measured};
// A content's URI against its tileset's URL, the tileset's query kept (signed URLs)
use isard_system::url::resolve_signed as resolve;
use serde::Deserialize;
use serde_json::Value;
use std::collections::HashMap;
use std::rc::Rc;

/// What the content of a tile is, by its URI
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Content {
    /// `.b3dm`, `.pnts` or `.glb` (or an unknown extension: the decoder tells by the first bytes)
    Mesh(String),
    /// External tileset or implicit-tiling subtree: the tiles below the tile, read once loaded
    Tileset(String),
    /// A format this engine does not draw (vector tiles, geometry, a glTF that is not binary)
    Unsupported,
}

/// A tile read: its bounding volume and error, its contents, its children by index in the same list
pub struct Tile {
    /// Bounding sphere center, ECEF
    pub center: DVec3,
    /// Bounding sphere radius, metres
    pub radius: f64,
    /// Oriented bounding box, for a box or a region small enough
    pub bounds: Option<OrientedBox>,
    /// The volume the viewer is to stand in for it to be drawn or refined (`viewerRequestVolume`)
    pub request_volume: Option<Measured>,
    /// The ground under it: west, south, east, north (degrees)
    pub ground: [f64; 4],
    /// Geometric error, metres
    pub error: f64,
    /// REPLACE refinement (children replace it), else ADD (children are drawn with it)
    pub replace: bool,
    /// What it holds (3D Tiles 1.1 `contents`: several), none for an empty tile
    pub contents: Vec<Content>,
    /// World transform of its contents
    pub transform: DMat4,
    /// glTF y-up (3D Tiles 1.0 default)
    pub y_up: bool,
    /// Its depth from the root tile of the whole tree (0), external tilesets and subtrees included
    pub depth: u32,
    /// Its child tiles, indices in the list it was read into (`Tiles::add_child`)
    pub children: Vec<usize>,
    /// The implicit tiling it stands for until expanded: its content is the subtree file holding it
    pub implicit: Option<Placeholder>,
}

/// What the root tile of a tileset takes from the tile it is grafted under (an external tileset)
#[derive(Clone, Copy, Debug)]
pub struct Inherited {
    /// The parent tile's world transform
    pub transform: DMat4,
    /// Its refinement, the root's when it gives none
    pub replace: bool,
    /// The root tile's depth in the whole tree
    pub depth: u32,
}

impl Inherited {
    /// What the root tileset's root takes: no transform, REPLACE refinement, depth 0
    pub const ROOT: Self = Self {
        transform: DMat4::IDENTITY,
        replace: true,
        depth: 0,
    };
}

/// Deepest tile read, external tilesets included: a tileset nesting tiles past it is refused
pub const MAX_DEPTH: u32 = 64;

/// Where the tiles read go, each as it is read: a tree keeps them in its own shape, with no list in between
pub trait Tiles {
    /// Checked before each tile of a tileset is read, so that a tileset too big stops before its next tile is parsed
    ///
    /// # Errors
    ///
    /// When it keeps no more tiles.
    fn room(&self) -> Result<(), String> {
        Ok(())
    }

    /// Keeps a tile (its children come after it, linked by `add_child`); returns its index
    fn push(&mut self, tile: Tile) -> usize;

    /// Makes `child` a child of `parent`, both indices `push` returned
    fn add_child(&mut self, parent: usize, child: usize);
}

/// A list of tiles, the children by index in it
impl Tiles for Vec<Tile> {
    fn push(&mut self, tile: Tile) -> usize {
        self.push(tile);

        self.len() - 1
    }

    fn add_child(&mut self, parent: usize, child: usize) {
        self[parent].children.push(child);
    }
}

/// Content of a URI, by its extension; unknown ones are taken for meshes (the decoder checks the first bytes)
pub(super) fn classify(url: &str, uri: &str) -> Content {
    let absolute = resolve(url, uri);
    let path = absolute.split(['?', '#']).next().unwrap_or("");
    let file = path.rsplit('/').next().unwrap_or("");
    let extension = file.rsplit_once('.').map_or("", |(_, e)| e).to_ascii_lowercase();

    match extension.as_str() {
        "json" => Content::Tileset(absolute),
        "gltf" | "vctr" | "geom" | "geojson" => Content::Unsupported,
        _ => Content::Mesh(absolute),
    }
}

/// Reads a tileset whose URL is `url` (relative URIs resolve against it), its root tile taking `inherited`: its tiles,
/// each to `tiles` as it is read, before its children; returns the root's index.
///
/// # Errors
///
/// A JSON that is not a tileset, a bounding volume without sphere, box or region or not finite, a bad implicit tiling,
/// a tile deeper than `MAX_DEPTH`.
pub fn read<T: Tiles>(json: &[u8], url: &str, inherited: &Inherited, tiles: &mut T) -> Result<usize, String> {
    let tileset: TilesetJson = serde_json::from_slice(json).map_err(|e| format!("tileset: {e}"))?;
    let y_up = !tileset
        .asset
        .gltf_up_axis
        .as_deref()
        .is_some_and(|a| a.eq_ignore_ascii_case("z"));
    read_tile(&tileset.root, url, inherited, y_up, tiles)
}

/// Reads a tile and its children (or the placeholder of its implicit tiling) into `tiles`; returns its index.
/// `inherited`: its parent's transform and refinement, and its depth
fn read_tile<T: Tiles>(
    tile: &TileJson,
    url: &str,
    inherited: &Inherited,
    y_up: bool,
    tiles: &mut T,
) -> Result<usize, String> {
    let depth = inherited.depth;

    if depth > MAX_DEPTH {
        return Err("tileset too deep".into());
    }

    tiles.room()?;

    let transform = tile.transform.map_or(inherited.transform, |t| {
        inherited.transform * DMat4::from_cols_array(&t)
    });
    // "The transform property scales the geometricError by the largest scaling factor from the matrix" (3D Tiles 1.1)
    let error = tile.geometric_error * largest_scale(&transform);
    let volume = Volume::parse(&tile.bounding_volume)?;
    let (center, radius) = volume.sphere(&transform)?;
    let request_volume = tile
        .request_volume
        .as_ref()
        .map(|given| Volume::parse(given)?.measured(&transform))
        .transpose()?;
    let replace = tile
        .refine
        .as_deref()
        .map_or(inherited.replace, |r| !r.eq_ignore_ascii_case("add"));
    let multiple: Vec<ContentJson> = tile
        .extensions
        .get("3DTILES_multiple_contents")
        .and_then(|e| serde_json::from_value(e["contents"].clone()).ok())
        .unwrap_or_default();
    let uris: Vec<&String> = tile
        .content
        .iter()
        .chain(&tile.contents)
        .chain(&multiple)
        .filter_map(|c| c.uri.as_ref().or(c.url.as_ref()))
        .collect();
    let extension = match (&tile.implicit_tiling, tile.extensions.get("3DTILES_implicit_tiling")) {
        (None, Some(e)) => {
            Some(serde_json::from_value::<ImplicitJson>(e.clone()).map_err(|e| format!("implicit tiling: {e}"))?)
        }
        _ => None,
    };

    if let Some(implicit) = tile.implicit_tiling.as_ref().or(extension.as_ref()) {
        let root = RootTile {
            volume,
            error,
            transform,
            replace,
            y_up,
        };
        let tiling = Implicit::new(implicit, url, &uris, &root)?;

        let mut placeholder = Placeholder::tile(Rc::new(tiling), Coord::ROOT, None, depth);

        placeholder.request_volume = request_volume;

        return Ok(tiles.push(placeholder));
    }

    let index = tiles.push(Tile {
        center,
        radius,
        bounds: volume.oriented(&transform),
        request_volume,
        ground: volume.ground(&transform, center, radius),
        error,
        replace,
        contents: uris.iter().map(|uri| classify(url, uri)).collect(),
        transform,
        y_up,
        depth,
        children: Vec::new(),
        implicit: None,
    });

    let below = Inherited {
        transform,
        replace,
        depth: depth + 1,
    };

    for child in &tile.children {
        let child = read_tile(child, url, &below, y_up, tiles)?;

        tiles.add_child(index, child);
    }

    Ok(index)
}

/// `read` into a list, for the tests
#[cfg(test)]
pub(super) fn read_list(json: &[u8], url: &str, inherited: &Inherited) -> Result<Vec<Tile>, String> {
    let mut tiles = Vec::new();

    read(json, url, inherited, &mut tiles)?;

    Ok(tiles)
}

/// A tileset file (`tileset.json`, an external tileset)
#[derive(Deserialize)]
struct TilesetJson {
    /// Its `asset` (default when absent)
    #[serde(default)]
    asset: AssetJson,
    /// Its root tile
    root: TileJson,
}

/// The `asset` of a tileset
#[derive(Deserialize, Default)]
struct AssetJson {
    /// `Y` (the 3D Tiles 1.0 default when absent) or `Z`: the up axis of its glTF
    #[serde(rename = "gltfUpAxis")]
    gltf_up_axis: Option<String>,
}

/// A tile of a tileset and its children
#[derive(Deserialize)]
struct TileJson {
    /// Its bounding volume (sphere, region or box)
    #[serde(rename = "boundingVolume")]
    bounding_volume: VolumeJson,
    /// The volume the viewer is to be inside of before the tile's content is requested and the tile refined
    #[serde(rename = "viewerRequestVolume")]
    request_volume: Option<VolumeJson>,
    /// Metres: the error of the tile's content, the screen-space error is computed from
    #[serde(rename = "geometricError")]
    geometric_error: f64,
    /// `REPLACE` or `ADD`, inherited from the parent when absent
    refine: Option<String>,
    /// Its single content (3D Tiles 1.0)
    content: Option<ContentJson>,
    /// 3D Tiles 1.1: several contents
    #[serde(default)]
    contents: Vec<ContentJson>,
    /// Its child tiles
    #[serde(default)]
    children: Vec<TileJson>,
    /// Column-major 4x4 matrix from the tile's frame to its parent's
    transform: Option<[f64; 16]>,
    /// 3D Tiles 1.1: the implicit tiling rooted at this tile
    #[serde(rename = "implicitTiling")]
    implicit_tiling: Option<ImplicitJson>,
    /// 3D Tiles 1.0 extensions of the same (`3DTILES_implicit_tiling`, `3DTILES_multiple_contents`)
    #[serde(default)]
    extensions: HashMap<String, Value>,
}

/// The content of a tile
#[derive(Deserialize)]
struct ContentJson {
    /// Its URI, relative to the tileset (an implicit tiling template for implicit tiles)
    uri: Option<String>,
    /// 3D Tiles 0.0 name
    url: Option<String>,
}

/// A bounding volume: one of the three is given
#[derive(Deserialize)]
pub(super) struct VolumeJson {
    /// Center x, y, z and radius, in the tile's frame (metres)
    pub(super) sphere: Option<[f64; 4]>,
    /// West, south, east, north (radians), minimum and maximum height (metres above the ellipsoid)
    pub(super) region: Option<[f64; 6]>,
    /// Center then three half-axes, in the tile's frame (metres)
    #[serde(rename = "box")]
    pub(super) oriented_box: Option<[f64; 12]>,
}

/// The implicit tiling of a tile (`implicitTiling`, or the `3DTILES_implicit_tiling` extension)
#[derive(Deserialize)]
pub(super) struct ImplicitJson {
    /// `QUADTREE` or `OCTREE`
    #[serde(rename = "subdivisionScheme")]
    pub(super) subdivision_scheme: String,
    /// Levels of each subtree file
    #[serde(rename = "subtreeLevels")]
    pub(super) subtree_levels: u32,
    /// Levels of the whole tiling (3D Tiles 1.1)
    #[serde(rename = "availableLevels")]
    pub(super) available_levels: Option<u32>,
    /// `3DTILES_implicit_tiling` name: the last level rather than the count
    #[serde(rename = "maximumLevel")]
    pub(super) maximum_level: Option<u32>,
    /// The URI template of the subtree files
    pub(super) subtrees: UriJson,
}

/// An object holding a URI
#[derive(Deserialize)]
pub(super) struct UriJson {
    /// A template with `{level}`, `{x}`, `{y}`, `{z}`
    pub(super) uri: String,
}

#[cfg(test)]
mod tests {
    use super::*;
    use isard_geodesy::body as geodesy;

    /// A tile with a sphere at a longitude and latitude, as JSON
    fn sphere_tile(lon: f64, lat: f64, radius: f64, error: f64, extra: &str) -> String {
        let p = geodesy::to_ecef(lon, lat, 30.0);

        format!(
            r#"{{"boundingVolume":{{"sphere":[{},{},{},{radius}]}},"geometricError":{error}{extra}}}"#,
            p.x, p.y, p.z
        )
    }

    fn tileset(root: &str) -> String {
        format!(r#"{{"asset":{{"version":"1.0"}},"geometricError":500,"root":{root}}}"#)
    }

    #[test]
    fn tiles_come_before_their_children_their_uris_resolved() {
        let child = |uri: &str| sphere_tile(3.07, 50.64, 800.0, 2.0, &format!(r#","content":{{"uri":"{uri}"}}"#));
        let json = tileset(&sphere_tile(
            3.06,
            50.63,
            3000.0,
            64.0,
            &format!(
                r#","refine":"REPLACE","content":{{"uri":"root.b3dm"}},"children":[{},{},{}]"#,
                child("a.b3dm"),
                child("sub/tileset.json"),
                child("v.vctr")
            ),
        ));
        let tiles = read_list(
            json.as_bytes(),
            "https://example.org/mesh/tileset.json?key=1",
            &Inherited::ROOT,
        )
        .unwrap();

        assert_eq!(tiles.len(), 4);
        assert_eq!(tiles[0].children, [1, 2, 3]);
        assert_eq!(
            tiles[0].contents,
            [Content::Mesh("https://example.org/mesh/root.b3dm?key=1".into())]
        );
        assert_eq!(
            tiles[2].contents,
            [Content::Tileset(
                "https://example.org/mesh/sub/tileset.json?key=1".into()
            )]
        );
        assert_eq!(tiles[3].contents, [Content::Unsupported]);
        assert!(tiles[0].replace && tiles[0].y_up && tiles[1].replace);
        assert_eq!((tiles[0].depth, tiles[3].depth), (0, 1));
    }

    #[test]
    fn a_grafted_tileset_takes_its_parents_transform_refinement_and_depth() {
        let json = format!(
            r#"{{"asset":{{"version":"1.1","gltfUpAxis":"Z"}},"geometricError":5,"root":{}}}"#,
            sphere_tile(
                3.06,
                50.63,
                800.0,
                2.0,
                r#","transform":[1,0,0,0,0,1,0,0,0,0,1,0,10,0,0,1],"contents":[{"uri":"a.glb"},{"uri":"b.glb"}]"#
            )
        );
        let inherited = Inherited {
            transform: DMat4::from_translation(DVec3::new(0.0, 5.0, 0.0)),
            replace: false,
            depth: 7,
        };
        let tiles = read_list(json.as_bytes(), "https://example.org/t/tileset.json", &inherited).unwrap();
        let center = geodesy::to_ecef(3.06, 50.63, 30.0) + DVec3::new(10.0, 5.0, 0.0);

        assert!(tiles[0].center.distance(center) < 1e-6);
        assert!(!tiles[0].replace && !tiles[0].y_up);
        assert_eq!(tiles[0].depth, 7);
        assert_eq!(tiles[0].contents.len(), 2);
    }

    #[test]
    fn malformed_tilesets_are_errors() {
        let deep = (0..5).fold(sphere_tile(3.06, 50.63, 1.0, 1.0, ""), |inner, _| {
            sphere_tile(3.06, 50.63, 1.0, 1.0, &format!(r#","children":[{inner}]"#))
        });

        for json in [
            "{}".to_owned(),
            tileset(r#"{"boundingVolume":{},"geometricError":1}"#),
            tileset(r#"{"boundingVolume":{"sphere":[0,0,0,-1]},"geometricError":1}"#),
        ] {
            assert!(read_list(json.as_bytes(), "", &Inherited::ROOT).is_err(), "{json}");
        }
        // Six tiles nested in a tileset grafted 60 tiles down: past the depth limit
        let inherited = Inherited {
            depth: MAX_DEPTH - 4,
            ..Inherited::ROOT
        };

        assert!(read_list(tileset(&deep).as_bytes(), "", &inherited).is_err_and(|e| e.contains("too deep")));
        assert!(read_list(tileset(&deep).as_bytes(), "", &Inherited::ROOT).is_ok());
    }

    #[test]
    fn a_transform_scales_the_geometric_error() {
        // A model in millimetres, its root scaled by 0.001 and one of its children by 2 more
        let json = r#"{"root":{"boundingVolume":{"sphere":[0,0,0,1000]},"geometricError":5000,
            "transform":[0.001,0,0,0,0,0.001,0,0,0,0,0.001,0,6378137,0,0,1],"children":[
            {"boundingVolume":{"sphere":[0,0,0,500]},"geometricError":1000},
            {"boundingVolume":{"sphere":[0,0,0,500]},"geometricError":1000,
             "transform":[1,0,0,0,0,2,0,0,0,0,1,0,0,0,0,1]}]}}"#;
        let tiles = read_list(json.as_bytes(), "https://example.org/tileset.json", &Inherited::ROOT).unwrap();
        let errors: Vec<f64> = tiles.iter().map(|tile| tile.error).collect();

        assert!(
            errors.iter().zip([5.0, 1.0, 2.0]).all(|(a, b)| (a - b).abs() < 1e-9),
            "{errors:?}"
        );
    }
}
