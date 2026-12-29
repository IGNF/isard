//! The geoid grids' manifest (`data/geoid/grids.json`): read by `build.rs` when the crate is built, which writes the
//! grids' constants for `geoid.rs`, and by the tests. A grid is added or replaced in data alone (its file, its entry,
//! `bun scripts/dev/geoid.ts`); a manifest that does not hold gives a `ManifestError` naming the grid and the field at
//! fault.

use serde_json::Value;
use std::fmt;

/// Which grids a grid is among: the territories' (the first a place is in wins, else those in reach blended) or the
/// islands' laid over them
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Layer {
    /// The grid of a territory (`"base"` in the manifest)
    Territory,
    Island,
}

/// A grid of the manifest
#[derive(Clone, Debug, PartialEq)]
pub struct Entry {
    /// Its file, `<name>.bin`
    pub name: String,
    pub territory: String,
    /// The PROJ grid it is made from
    pub proj: String,
    /// The datum of the altitudes it lifts, as the IGN names it
    pub datum: String,
    /// Their vertical CRS in the EPSG registry: its code, and its name without `height`
    pub vertical_code: u32,
    pub vertical_name: String,
    /// One node in this many of the full grid is kept (`every` in the file)
    pub kept_one_in: usize,
    pub layer: Layer,
    /// The largest error of its kept nodes, interpolated, against the full grid (metres; `within` in the file)
    pub max_error_metres: f64,
    pub columns: usize,
    pub rows: usize,
    /// Its north-west node (degrees)
    pub west: f64,
    pub north: f64,
    /// Its nodes' spacing (degrees)
    pub step_lon: f64,
    pub step_lat: f64,
}

/// The manifest
#[derive(Clone, Debug, PartialEq)]
pub struct Manifest {
    /// Beyond a grid, its edge value holds this far (degrees), then fades to 0 over `fade` (degrees)
    pub margin: f64,
    pub fade: f64,
    /// An island's grid fades in over this distance inside its edge (degrees)
    pub island_edge: f64,
    /// The base grids first (in their order: the first a place is in wins), then the islands
    pub grids: Vec<Entry>,
}

/// The part of the manifest a faulty field is in: its top level or one of its grids
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Section {
    Top,
    /// The grid at this index of `grids`, with its name once it has been read
    Grid {
        index: usize,
        name: Option<String>,
    },
}

impl fmt::Display for Section {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Section::Top => write!(f, "the manifest"),
            Section::Grid { index, name: None } => write!(f, "grid {index}"),
            Section::Grid {
                index,
                name: Some(name),
            } => write!(f, "grid {index} (`{name}`)"),
        }
    }
}

/// Why a manifest cannot be read. Each error names the grid and the field at fault, so that whoever edits
/// `grids.json` knows what to fix.
#[derive(Debug)]
pub enum ManifestError {
    /// The file is not valid JSON
    NotJson(serde_json::Error),
    /// The top level has no `grids` array
    NoGridArray,
    /// The field is missing, or is not a positive finite number
    NotPositive { section: Section, key: &'static str },
    /// The field is missing, or is not a finite number
    NotANumber { section: Section, key: &'static str },
    /// The field is missing, or is not a non-empty string
    EmptyText { section: Section, key: &'static str },
    /// The field is missing, or is not a whole number of nodes of at least 2
    TooFewNodes { section: Section, key: &'static str },
    /// The grid's `every` is missing, or is not a whole number of at least 1
    EveryBelowOne { section: Section },
    /// The field's whole number does not fit in this machine's `usize`
    TooLarge { section: Section, key: &'static str },
    /// The grid's `name` is not a file name of lowercase letters, digits and dashes
    BadName { section: Section },
    /// The grid's `layer` is neither `"base"` nor `"island"`
    BadLayer { section: Section },
    /// The grid's west or east edge is outside -180° to 180° (degrees)
    LongitudesOutOfRange { section: Section, west: f64, east: f64 },
    /// The grid's south or north edge is outside -90° to 90° (degrees)
    LatitudesOutOfRange { section: Section, south: f64, north: f64 },
    /// Two grids have this name
    GivenTwice { name: String },
    /// This base grid comes after an island grid: the base grids must come first
    TerritoryAfterIsland { name: String },
    /// The manifest has island grids only
    NoTerritoryGrid,
}

impl fmt::Display for ManifestError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ManifestError::NotJson(error) => write!(f, "not JSON: {error}"),
            ManifestError::NoGridArray => write!(f, "`grids` must be an array of grids"),
            ManifestError::NotPositive { section, key } => write!(f, "{section}: `{key}` must be a positive number"),
            ManifestError::NotANumber { section, key } => write!(f, "{section}: `{key}` must be a number"),
            ManifestError::EmptyText { section, key } => write!(f, "{section}: `{key}` must be a non-empty string"),
            ManifestError::TooFewNodes { section, key } => {
                write!(f, "{section}: `{key}` must be a whole number of nodes, at least 2")
            }
            ManifestError::EveryBelowOne { section } => {
                write!(f, "{section}: `every` must be a whole number, at least 1")
            }
            ManifestError::TooLarge { section, key } => write!(f, "{section}: `{key}` is too large for this machine"),
            ManifestError::BadName { section } => write!(
                f,
                "{section}: `name` must be a file name of lowercase letters, digits and dashes"
            ),
            ManifestError::BadLayer { section } => write!(f, "{section}: `layer` must be \"base\" or \"island\""),
            ManifestError::LongitudesOutOfRange { section, west, east } => {
                write!(f, "{section}: its longitudes ({west} to {east}) out of -180° to 180°")
            }
            ManifestError::LatitudesOutOfRange { section, south, north } => {
                write!(f, "{section}: its latitudes ({south} to {north}) out of -90° to 90°")
            }
            ManifestError::GivenTwice { name } => write!(f, "grid `{name}` given twice"),
            ManifestError::TerritoryAfterIsland { name } => {
                write!(f, "grid `{name}`: the base grids come before the islands")
            }
            ManifestError::NoTerritoryGrid => write!(f, "no base grid"),
        }
    }
}

impl std::error::Error for ManifestError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            ManifestError::NotJson(error) => Some(error),
            _ => None,
        }
    }
}

/// A positive finite number
fn positive(object: &Value, key: &'static str, section: &Section) -> Result<f64, ManifestError> {
    match object.get(key).and_then(Value::as_f64) {
        Some(v) if v.is_finite() && v > 0.0 => Ok(v),
        _ => Err(ManifestError::NotPositive {
            section: section.clone(),
            key,
        }),
    }
}

/// A finite number
fn finite(object: &Value, key: &'static str, section: &Section) -> Result<f64, ManifestError> {
    match object.get(key).and_then(Value::as_f64) {
        Some(v) if v.is_finite() => Ok(v),
        _ => Err(ManifestError::NotANumber {
            section: section.clone(),
            key,
        }),
    }
}

/// A non-empty string
fn text(object: &Value, key: &'static str, section: &Section) -> Result<String, ManifestError> {
    match object.get(key).and_then(Value::as_str) {
        Some(s) if !s.trim().is_empty() => Ok(s.to_owned()),
        _ => Err(ManifestError::EmptyText {
            section: section.clone(),
            key,
        }),
    }
}

/// A whole number as a `usize`: it fails only on a 32-bit machine, for a number beyond 4 billion
fn whole(n: u64, key: &'static str, section: &Section) -> Result<usize, ManifestError> {
    usize::try_from(n).map_err(|_| ManifestError::TooLarge {
        section: section.clone(),
        key,
    })
}

/// A count of nodes, at least 2
fn count(object: &Value, key: &'static str, section: &Section) -> Result<usize, ManifestError> {
    match object.get(key).and_then(Value::as_u64) {
        Some(n) if n >= 2 => whole(n, key, section),
        _ => Err(ManifestError::TooFewNodes {
            section: section.clone(),
            key,
        }),
    }
}

/// One grid's entry
fn entry(grid: &Value, index: usize) -> Result<Entry, ManifestError> {
    let name = text(grid, "name", &Section::Grid { index, name: None })?;
    let section = Section::Grid {
        index,
        name: Some(name.clone()),
    };

    if !name
        .bytes()
        .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
    {
        return Err(ManifestError::BadName { section });
    }

    let layer = match grid.get("layer").and_then(Value::as_str) {
        Some("base") => Layer::Territory,
        Some("island") => Layer::Island,
        _ => return Err(ManifestError::BadLayer { section }),
    };
    let (west, north) = (finite(grid, "west", &section)?, finite(grid, "north", &section)?);
    let entry = Entry {
        territory: text(grid, "territory", &section)?,
        proj: text(grid, "proj", &section)?,
        datum: text(grid, "datum", &section)?,
        vertical_code: grid
            .get("verticalCode")
            .and_then(Value::as_u64)
            .and_then(|code| u32::try_from(code).ok())
            .ok_or(ManifestError::NotANumber {
                section: section.clone(),
                key: "verticalCode",
            })?,
        vertical_name: text(grid, "verticalName", &section)?,
        kept_one_in: match grid.get("every").and_then(Value::as_u64) {
            Some(n) if n >= 1 => whole(n, "every", &section)?,
            _ => return Err(ManifestError::EveryBelowOne { section }),
        },
        layer,
        max_error_metres: positive(grid, "within", &section)?,
        columns: count(grid, "columns", &section)?,
        rows: count(grid, "rows", &section)?,
        west,
        north,
        step_lon: positive(grid, "stepLon", &section)?,
        step_lat: positive(grid, "stepLat", &section)?,
        name,
    };
    let east = west + (entry.columns - 1) as f64 * entry.step_lon;
    let south = north - (entry.rows - 1) as f64 * entry.step_lat;

    if !(-180.0..=180.0).contains(&west) || !(-180.0..=180.0).contains(&east) {
        return Err(ManifestError::LongitudesOutOfRange { section, west, east });
    }
    if !(-90.0..=90.0).contains(&south) || !(-90.0..=90.0).contains(&north) {
        return Err(ManifestError::LatitudesOutOfRange { section, south, north });
    }

    Ok(entry)
}

/// The manifest of a file's text
///
/// # Errors
///
/// A [`ManifestError`] naming the grid and the field at fault, when the text is not JSON or a field does not hold.
pub fn parse(json: &str) -> Result<Manifest, ManifestError> {
    let root: Value = serde_json::from_str(json).map_err(ManifestError::NotJson)?;
    let grids = root
        .get("grids")
        .and_then(Value::as_array)
        .ok_or(ManifestError::NoGridArray)?
        .iter()
        .enumerate()
        .map(|(i, grid)| entry(grid, i))
        .collect::<Result<Vec<_>, _>>()?;

    if let Some(twice) = grids
        .iter()
        .enumerate()
        .find(|(i, g)| grids[..*i].iter().any(|other| other.name == g.name))
    {
        return Err(ManifestError::GivenTwice {
            name: twice.1.name.clone(),
        });
    }
    if let Some(after) = grids
        .windows(2)
        .find(|pair| pair[0].layer == Layer::Island && pair[1].layer == Layer::Territory)
    {
        return Err(ManifestError::TerritoryAfterIsland {
            name: after[1].name.clone(),
        });
    }
    if !grids.iter().any(|g| g.layer == Layer::Territory) {
        return Err(ManifestError::NoTerritoryGrid);
    }

    Ok(Manifest {
        margin: positive(&root, "margin", &Section::Top)?,
        fade: positive(&root, "fade", &Section::Top)?,
        island_edge: positive(&root, "islandEdge", &Section::Top)?,
        grids,
    })
}

/// How many numbers a grid's file holds (LEB128: the bytes whose high bit is clear end one)
pub fn numbers(encoded: &[u8]) -> usize {
    encoded.iter().filter(|&&b| b < 128).count()
}

#[cfg(test)]
mod tests {
    use super::*;

    const MANIFEST: &str = include_str!("../../data/geoid/grids.json");

    #[test]
    fn the_manifest_read() {
        let m = parse(MANIFEST).unwrap();

        assert_eq!((m.margin, m.fade, m.island_edge), (1.0, 3.0, 0.015));
        assert_eq!(m.grids[0].name, "raf20");
        // RAF20's step a fraction of a degree, as written in the JSON (4 / 30)
        assert_eq!(m.grids[0].step_lon.to_bits(), (4.0f64 / 30.0).to_bits());
        assert!(m.grids.iter().any(|g| g.layer == Layer::Island));
    }

    /// The manifest with `from` replaced by `to`
    fn broken(from: &str, to: &str) -> String {
        assert!(MANIFEST.contains(from), "{from}");

        MANIFEST.replacen(from, to, 1)
    }

    #[test]
    fn a_manifest_error_says_which_grid_and_why() {
        for (from, to, says) in [
            (
                "\"stepLat\": 0.1",
                "\"stepLat\": -0.1",
                "grid 0 (`raf20`): `stepLat` must be a positive number",
            ),
            (
                "\"columns\": 106",
                "\"columns\": 1",
                "grid 0 (`raf20`): `columns` must be a whole number of nodes",
            ),
            (
                "\"layer\": \"island\"",
                "\"layer\": \"atoll\"",
                "`layer` must be \"base\" or \"island\"",
            ),
            (
                "\"name\": \"guadeloupe\"",
                "\"name\": \"raf20\"",
                "grid `raf20` given twice",
            ),
            (
                "\"name\": \"martinique\"",
                "\"name\": \"Martinique.bin\"",
                "`name` must be a file name",
            ),
            ("\"west\": -5.5", "\"west\": 170.5", "out of -180° to 180°"),
            (
                "\"datum\": \"NGF-IGN69\"",
                "\"datum\": \"\"",
                "`datum` must be a non-empty string",
            ),
            (
                "\"fade\": 3",
                "\"fade\": 0",
                "the manifest: `fade` must be a positive number",
            ),
            ("\"grids\": [", "\"grids\": {", "not JSON"),
        ] {
            let error = parse(&broken(from, to)).unwrap_err().to_string();

            assert!(error.contains(says), "{to}: {error}");
        }

        // An island before a base grid
        let mut m: serde_json::Value = serde_json::from_str(MANIFEST).unwrap();
        let grids = m["grids"].as_array_mut().unwrap();
        let island = grids.pop().unwrap();

        grids.insert(1, island);
        assert!(matches!(
            parse(&m.to_string()),
            Err(ManifestError::TerritoryAfterIsland { .. })
        ));
    }

    #[test]
    fn each_file_holds_its_nodes() {
        // As build.rs checks it: a file of another grid's size fails the build
        for grid in parse(MANIFEST).unwrap().grids {
            let bytes = std::fs::read(format!("{}/data/geoid/{}.bin", env!("CARGO_MANIFEST_DIR"), grid.name)).unwrap();

            assert_eq!(numbers(&bytes), grid.columns * grid.rows, "{}", grid.name);
        }
    }
}
