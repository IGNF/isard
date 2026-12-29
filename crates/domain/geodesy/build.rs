//! The geoid grids' constants for `src/geoid.rs`, from their manifest (`data/geoid/grids.json`,
//! `src/geoid/manifest.rs`): each grid's file embedded with its geometry, the margins and fades, written to
//! `$OUT_DIR/geoid_grids.rs`. A grid is added or replaced in data alone; a manifest that does not hold fails the build,
//! saying which grid and why.

#[path = "src/geoid/manifest.rs"]
mod manifest;

use manifest::{Entry, Layer};
use std::fmt::Write as _;
use std::path::Path;

/// The Rust file `src/geoid.rs` includes: the margins and fades, the territories' grids, the islands' grids, then what
/// each grid is. Writing into a `String` cannot fail; the `?` only carries `std::fmt::Write`'s result.
fn generated(
    manifest: &manifest::Manifest,
    territories: &[String],
    islands: &[String],
) -> Result<String, std::fmt::Error> {
    let mut out = String::from("// Made by build.rs from data/geoid/grids.json: not to edit\n\n");

    writeln!(
        out,
        "/// Beyond a grid, its edge value holds this far (degrees: Corsica's south, the coasts)\npub(super) const MARGIN: f64 = {:?};",
        manifest.margin
    )?;
    writeln!(
        out,
        "/// Then fades smoothly to 0 over this distance (degrees): no step in the surface at the border of the grid\npub(super) const FADE: f64 = {:?};",
        manifest.fade
    )?;
    writeln!(
        out,
        "/// An island's grid fades in over this distance inside its edge (degrees: at sea, short of the land)\npub(super) const ISLAND_EDGE: f64 = {:?};\n",
        manifest.island_edge
    )?;

    writeln!(
        out,
        "/// The territories' grids, each held beyond its edge over `MARGIN` then faded over `FADE`; the first a place is in \
         wins\npub(super) const TERRITORY_SOURCES: [Source; {}] = [\n{}];\n",
        territories.len(),
        territories.concat()
    )?;

    writeln!(
        out,
        "/// The islands with altitudes of their own next to a grid above, within its margin: each laid over it, faded in \
         across `ISLAND_EDGE` inside its edge\npub(super) const ISLAND_SOURCES: [Source; {}] = [\n{}];",
        islands.len(),
        islands.concat()
    )?;

    writeln!(
        out,
        "\n/// What each grid is, the territories' first\npub(super) const GRIDS: [super::GeoidGrid; {}] = [",
        manifest.grids.len()
    )?;
    for g in &manifest.grids {
        writeln!(
            out,
            "    super::GeoidGrid {{ name: {:?}, territory: {:?}, proj: {:?}, datum: {:?}, vertical_code: {:?}, vertical_name: {:?}, island: {}, max_error_metres: {:?} }},",
            g.name,
            g.territory,
            g.proj,
            g.datum,
            g.vertical_code,
            g.vertical_name,
            g.layer == Layer::Island,
            g.max_error_metres
        )?;
    }
    writeln!(out, "];")?;

    Ok(out)
}

/// A grid's `Source`, its file checked against its size
fn source(entry: &Entry, dir: &Path) -> Result<String, String> {
    let file = dir.join(format!("{}.bin", entry.name));
    let bytes = std::fs::read(&file).map_err(|e| format!("grid `{}`: {}: {e}", entry.name, file.display()))?;
    let numbers = manifest::numbers(&bytes);

    if numbers != entry.columns * entry.rows {
        return Err(format!(
            "grid `{}`: {} holds {numbers} nodes, its entry says {} × {} = {} (`bun scripts/dev/geoid.ts` writes both)",
            entry.name,
            file.display(),
            entry.columns,
            entry.rows,
            entry.columns * entry.rows
        ));
    }

    Ok(format!(
        "    // {} ({}, {} altitudes): one node in {} kept, within {} m\n    Source::new(\n        \
         include_bytes!({:?}),\n        ({}, {}),\n        ({:?}, {:?}),\n        ({:?}, {:?}),\n    ),\n",
        entry.territory,
        entry.proj,
        entry.datum,
        entry.kept_one_in,
        entry.max_error_metres,
        file.display().to_string(),
        entry.columns,
        entry.rows,
        entry.west,
        entry.north,
        entry.step_lon,
        entry.step_lat
    ))
}

fn main() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("data/geoid");
    let path = dir.join("grids.json");

    println!("cargo::rerun-if-changed={}", dir.display());

    let fail = |e: String| -> ! { panic!("{}: {e}", path.display()) };
    let text = std::fs::read_to_string(&path).unwrap_or_else(|e| fail(e.to_string()));
    let manifest = manifest::parse(&text).unwrap_or_else(|e| fail(e.to_string()));
    let of = |layer: Layer| -> Vec<String> {
        manifest
            .grids
            .iter()
            .filter(|g| g.layer == layer)
            .map(|g| source(g, &dir).unwrap_or_else(|e| fail(e)))
            .collect()
    };
    let (territories, islands) = (of(Layer::Territory), of(Layer::Island));
    let out = generated(&manifest, &territories, &islands).unwrap_or_else(|e| fail(e.to_string()));

    let target = Path::new(&std::env::var("OUT_DIR").unwrap_or_else(|e| fail(e.to_string()))).join("geoid_grids.rs");

    std::fs::write(&target, out).unwrap_or_else(|e| fail(e.to_string()));
}
