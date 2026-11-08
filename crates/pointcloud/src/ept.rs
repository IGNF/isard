//! EPT (Entwine Point Tile): an octree of point files beside its `ept.json`, as COPC's in one file. Its metadata (the
//! octree's cube, its span, the format of its nodes, its CRS) gives the same `Info` as a COPC file's, and its
//! hierarchy files (`ept-hierarchy/{d-x-y-z}.json`: the point count of each node, -1 for a hierarchy file of its own)
//! the same entries as COPC's pages: the octree (`copc::Hierarchy`) and its traversal are shared. A node's points are
//! the whole LAZ file `ept-data/{d-x-y-z}.laz`, decoded in the workers (`laz::decompress_file`).

use crate::copc::{Entry, Info, Key, Page};
use serde_json::Value;

/// What the reader keeps of an `ept.json`
#[derive(Clone, Debug, PartialEq)]
pub struct Ept {
    /// The octree's cube and spacing, as COPC's (its root page: the root's hierarchy file)
    pub info: Info,
    /// Its CRS: the WKT, else `EPSG:` and its horizontal code; None without
    pub crs: Option<String>,
    /// Points of the whole cloud
    pub points: u64,
    /// Its points have colors (`Red`, `Green`, `Blue` in its schema)
    pub colors: bool,
    /// The lowest and highest altitudes of its points (`boundsConforming`, else the cube's)
    pub altitudes: [f64; 2],
}

/// The numbers of a JSON array of `N` numbers
fn numbers<const N: usize>(value: &Value) -> Option<[f64; N]> {
    let list = value.as_array().filter(|a| a.len() == N)?;
    let mut out = [0.0; N];

    for (o, v) in out.iter_mut().zip(list) {
        *o = v.as_f64().filter(|v| v.is_finite())?;
    }

    Some(out)
}

/// The metadata of an EPT (`ept.json`)
///
/// # Errors
///
/// Errors on what is not JSON, a cube without six finite numbers or not a cube, a span below 1, nodes in another
/// format than LAZ (`dataType` `binary`, `zstandard`) or a hierarchy in another than JSON
pub fn parse(bytes: &[u8]) -> Result<Ept, String> {
    let json: Value = serde_json::from_slice(bytes).map_err(|e| format!("ept.json: {e}"))?;
    let [xmin, ymin, zmin, xmax, ymax, zmax] = numbers::<6>(&json["bounds"]).ok_or("ept.json without its bounds")?;
    let side = xmax - xmin;

    if side.is_nan()
        || side <= 0.0
        || ((ymax - ymin) - side).abs() > side * 1e-6
        || ((zmax - zmin) - side).abs() > side * 1e-6
    {
        return Err("ept.json's bounds are not a cube".into());
    }

    let span = json["span"]
        .as_f64()
        .filter(|s| *s >= 1.0)
        .ok_or("ept.json without its span")?;

    match json["dataType"].as_str() {
        Some("laszip") => {}
        other => return Err(format!("EPT nodes as {}: LAZ (laszip) are read", other.unwrap_or("?"))),
    }
    if json["hierarchyType"].as_str().is_some_and(|h| h != "json") {
        return Err("EPT hierarchy not in JSON: not read".into());
    }

    let srs = &json["srs"];
    let crs = srs["wkt"]
        .as_str()
        .filter(|w| !w.is_empty())
        .map(str::to_owned)
        .or_else(|| {
            let code = srs["horizontal"]
                .as_str()
                .map(str::to_owned)
                .or_else(|| srs["horizontal"].as_u64().map(|c| c.to_string()))?;

            (srs["authority"].as_str() == Some("EPSG")).then(|| format!("EPSG:{code}"))
        });

    Ok(Ept {
        info: Info {
            center: [
                f64::midpoint(xmin, xmax),
                f64::midpoint(ymin, ymax),
                f64::midpoint(zmin, zmax),
            ],
            halfsize: side / 2.0,
            spacing: side / span,
            root_page: Page { offset: 0, size: 0 },
        },
        crs,
        points: json["points"].as_u64().unwrap_or(0),
        altitudes: numbers::<6>(&json["boundsConforming"]).map_or([zmin, zmax], |b| [b[2], b[5]]),
        colors: json["schema"]
            .as_array()
            .is_some_and(|s| s.iter().any(|d| d["name"].as_str() == Some("Red"))),
    })
}

/// A node's key as EPT writes it: `d-x-y-z`
#[must_use]
pub fn key_name(key: &Key) -> String {
    format!("{}-{}-{}-{}", key.depth, key.x, key.y, key.z)
}

/// The key of `d-x-y-z`, None for another text
fn key_of(name: &str) -> Option<Key> {
    let mut parts = name.split('-').map(str::parse::<u32>);
    let (Some(Ok(depth)), Some(Ok(x)), Some(Ok(y)), Some(Ok(z)), None) =
        (parts.next(), parts.next(), parts.next(), parts.next(), parts.next())
    else {
        return None;
    };

    Some(Key { depth, x, y, z })
}

/// The entries of a hierarchy file: each node's point count, -1 for a node whose own hierarchy file is to load (as a
/// COPC page entry: its offset unused and its size 1, a node's file found by its key, not by a range)
///
/// # Errors
///
/// Errors on what is not a JSON object, a key not `d-x-y-z` or a count not an integer from -1
pub fn parse_hierarchy(bytes: &[u8]) -> Result<Vec<Entry>, String> {
    let json: Value = serde_json::from_slice(bytes).map_err(|e| format!("EPT hierarchy: {e}"))?;
    let object = json.as_object().ok_or("an EPT hierarchy that is not an object")?;

    object
        .iter()
        .map(|(name, count)| {
            let key = key_of(name).ok_or_else(|| format!("an EPT hierarchy key {name}"))?;
            let count = count
                .as_i64()
                .filter(|c| *c >= -1)
                .and_then(|c| i32::try_from(c).ok())
                .ok_or_else(|| format!("an EPT hierarchy count at {name}"))?;

            Ok(Entry {
                key,
                offset: 0,
                // Not a range: a size all the same, the hierarchy taking an entry of none for no content
                size: 1,
                count,
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The USGS's EPT of Los Angeles (2016): Web Mercator, 75 billion points
    const USGS: &[u8] = include_bytes!("../tests/data/ept_usgs.json");

    #[test]
    fn reads_the_metadata_of_an_ept() {
        let ept = parse(USGS).unwrap();

        assert_eq!(ept.info.halfsize, 206_728.0 / 2.0);
        assert_eq!(ept.info.center[0], f64::midpoint(-13_271_559.0, -13_064_831.0));
        assert_eq!(ept.info.spacing, 206_728.0 / 256.0);
        assert!(
            ept.crs
                .as_deref()
                .is_some_and(|w| w.contains("PROJCS") || w.starts_with("EPSG:"))
        );
        assert_eq!(ept.points, 75_242_414_417);
        assert!(!ept.colors);

        // Not LAZ, not a cube: errors
        let binary = String::from_utf8_lossy(USGS).replace("\"laszip\"", "\"binary\"");

        assert!(parse(binary.as_bytes()).unwrap_err().contains("binary"));
        assert!(parse(br#"{"bounds":[0,0,0,1,2,1],"span":128,"dataType":"laszip"}"#).is_err());
        assert!(parse(b"not json").is_err());
    }

    #[test]
    fn reads_a_hierarchy_as_page_entries() {
        let entries = parse_hierarchy(br#"{"0-0-0-0": 36873, "1-0-1-1": 8473, "4-3-2-9": -1}"#).unwrap();
        let find = |name: &str| entries.iter().find(|e| key_name(&e.key) == name).map(|e| e.count);

        assert_eq!(entries.len(), 3);
        assert_eq!(find("0-0-0-0"), Some(36_873));
        assert_eq!(find("4-3-2-9"), Some(-1));
        // A content each, as the hierarchy reads its entries
        let mut tree = crate::copc::Hierarchy::new(parse(USGS).unwrap().info);
        let added = tree.add_page(0, entries).unwrap();

        assert!(
            added
                .iter()
                .any(|&i| matches!(tree.nodes[i].content, crate::copc::Content::Points { count: 8473, .. }))
        );
        assert!(matches!(
            tree.nodes[0].content,
            crate::copc::Content::Points { count: 36_873, .. }
        ));
        assert!(parse_hierarchy(br#"{"0-0-0": 1}"#).is_err());
        assert!(parse_hierarchy(br#"{"0-0-0-0": -2}"#).is_err());
        assert!(parse_hierarchy(b"[1, 2]").is_err());
    }
}
