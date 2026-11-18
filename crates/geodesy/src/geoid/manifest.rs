//! The geoid grids' manifest (`data/geoid/grids.json`): read by `build.rs` when the crate is built, which writes the
//! grids' constants for `geoid.rs`, and by the tests. A grid is added or replaced in data alone (its file, its entry,
//! `bun scripts/geoid.ts`), its error said with the grid's name and the field at fault.

use serde_json::Value;

/// Which grids a grid is among: the territories' (the first a place is in wins, else those in reach blended) or the
/// islands' laid over them
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Layer {
    Base,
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
    /// The datum of the altitudes it lifts
    pub datum: String,
    /// One node in this many of the full grid kept
    pub every: usize,
    pub layer: Layer,
    /// Its kept nodes' error against the full grid (metres)
    pub within: f64,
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

/// A positive finite number of an object, else an error naming it
fn positive(object: &Value, key: &str, of: &str) -> Result<f64, String> {
    match object.get(key).and_then(Value::as_f64) {
        Some(v) if v.is_finite() && v > 0.0 => Ok(v),
        _ => Err(format!("{of}: `{key}` must be a positive number")),
    }
}

/// A finite number
fn finite(object: &Value, key: &str, of: &str) -> Result<f64, String> {
    match object.get(key).and_then(Value::as_f64) {
        Some(v) if v.is_finite() => Ok(v),
        _ => Err(format!("{of}: `{key}` must be a number")),
    }
}

/// A non-empty string
fn text(object: &Value, key: &str, of: &str) -> Result<String, String> {
    match object.get(key).and_then(Value::as_str) {
        Some(s) if !s.trim().is_empty() => Ok(s.to_owned()),
        _ => Err(format!("{of}: `{key}` must be a non-empty string")),
    }
}

/// A count of nodes, at least 2
fn count(object: &Value, key: &str, of: &str) -> Result<usize, String> {
    match object.get(key).and_then(Value::as_u64) {
        Some(n) if n >= 2 => usize::try_from(n).map_err(|e| format!("{of}: `{key}`: {e}")),
        _ => Err(format!("{of}: `{key}` must be a whole number of nodes, at least 2")),
    }
}

/// One grid's entry
fn entry(grid: &Value, index: usize) -> Result<Entry, String> {
    let name = text(grid, "name", &format!("grid {index}"))?;
    let of = format!("grid {index} (`{name}`)");

    if !name
        .bytes()
        .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
    {
        return Err(format!(
            "{of}: `name` must be a file name of lowercase letters, digits and dashes"
        ));
    }

    let layer = match grid.get("layer").and_then(Value::as_str) {
        Some("base") => Layer::Base,
        Some("island") => Layer::Island,
        _ => return Err(format!("{of}: `layer` must be \"base\" or \"island\"")),
    };
    let (west, north) = (finite(grid, "west", &of)?, finite(grid, "north", &of)?);
    let entry = Entry {
        territory: text(grid, "territory", &of)?,
        proj: text(grid, "proj", &of)?,
        datum: text(grid, "datum", &of)?,
        every: match grid.get("every").and_then(Value::as_u64) {
            Some(n) if n >= 1 => usize::try_from(n).map_err(|e| format!("{of}: `every`: {e}"))?,
            _ => return Err(format!("{of}: `every` must be a whole number, at least 1")),
        },
        layer,
        within: positive(grid, "within", &of)?,
        columns: count(grid, "columns", &of)?,
        rows: count(grid, "rows", &of)?,
        west,
        north,
        step_lon: positive(grid, "stepLon", &of)?,
        step_lat: positive(grid, "stepLat", &of)?,
        name,
    };
    let east = west + (entry.columns - 1) as f64 * entry.step_lon;
    let south = north - (entry.rows - 1) as f64 * entry.step_lat;

    if !(-180.0..=180.0).contains(&west) || !(-180.0..=180.0).contains(&east) {
        return Err(format!("{of}: its longitudes ({west} to {east}) out of -180° to 180°"));
    }
    if !(-90.0..=90.0).contains(&south) || !(-90.0..=90.0).contains(&north) {
        return Err(format!("{of}: its latitudes ({south} to {north}) out of -90° to 90°"));
    }

    Ok(entry)
}

/// The manifest of a file's text; an error saying which grid and field is wrong
pub fn parse(json: &str) -> Result<Manifest, String> {
    let root: Value = serde_json::from_str(json).map_err(|e| format!("not JSON: {e}"))?;
    let grids = root
        .get("grids")
        .and_then(Value::as_array)
        .ok_or("`grids` must be an array of grids")?
        .iter()
        .enumerate()
        .map(|(i, grid)| entry(grid, i))
        .collect::<Result<Vec<_>, _>>()?;

    if let Some(twice) = grids
        .iter()
        .enumerate()
        .find(|(i, g)| grids[..*i].iter().any(|other| other.name == g.name))
    {
        return Err(format!("grid `{}` given twice", twice.1.name));
    }
    if let Some(after) = grids
        .windows(2)
        .find(|pair| pair[0].layer == Layer::Island && pair[1].layer == Layer::Base)
    {
        return Err(format!(
            "grid `{}`: the base grids come before the islands",
            after[1].name
        ));
    }
    if !grids.iter().any(|g| g.layer == Layer::Base) {
        return Err("no base grid".into());
    }

    Ok(Manifest {
        margin: positive(&root, "margin", "the manifest")?,
        fade: positive(&root, "fade", "the manifest")?,
        island_edge: positive(&root, "islandEdge", "the manifest")?,
        grids,
    })
}

/// How many numbers a grid's file holds (LEB128: the bytes whose high bit is clear end one)
pub fn numbers(encoded: &[u8]) -> usize {
    encoded.iter().filter(|&&b| b < 128).count()
}

#[cfg(test)]
mod tests;
