//! The geoid's reference points (`tests/fixtures/geoid.json`) made again with PROJ and compared: each point's height
//! by `cct` with its territory's full grid (`+proj=vgridshift`, the PROJ grid the manifest names), against the file
//! and against isard's grids (`isard_geodesy::geoid::height`: within the error the manifest gives the kept nodes, and
//! a centimetre). Every grid of the manifest has a point: a grid added is tested once its point is.

use crate::Report;
use isard_geodesy::geoid::{self, GeoidGrid};
use serde_json::{Map, Value, json};
use std::path::Path;

/// A reference point of the geoid
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Point {
    pub grid: String,
    pub place: String,
    pub lon: f64,
    pub lat: f64,
    /// PROJ's geoid height (metres)
    pub height: f64,
}

/// The fixture's points
pub(crate) fn points(fixture: &Value) -> Result<Vec<Point>, String> {
    fixture["points"]
        .as_array()
        .ok_or("no points")?
        .iter()
        .map(|p| {
            let text = |key: &str| {
                p[key]
                    .as_str()
                    .map(str::to_owned)
                    .ok_or(format!("a point without {key}: {p}"))
            };
            let number = |key: &str| p[key].as_f64().ok_or(format!("a point without {key}: {p}"));

            Ok(Point {
                grid: text("grid")?,
                place: text("place")?,
                lon: number("lon")?,
                lat: number("lat")?,
                height: number("height")?,
            })
        })
        .collect()
}

/// The grid a point names
fn grid_of(point: &Point) -> Result<&'static GeoidGrid, String> {
    geoid::grids().iter().find(|g| g.name == point.grid).ok_or_else(|| {
        format!(
            "{}: no grid `{}` in crates/domain/geodesy/data/geoid/grids.json",
            point.place, point.grid
        )
    })
}

/// PROJ's heights of points on one PROJ grid
fn with_proj(proj: &str, points: &[&Point]) -> Result<Vec<f64>, String> {
    let mut input = Report::default();

    for p in points {
        input.line(&format!("{} {} 0", p.lon, p.lat));
    }

    let input = input.finish() + "\n";
    let out = crate::proj::run(
        "cct",
        &[
            "-d",
            "6",
            "+proj=vgridshift",
            &format!("+grids={proj}"),
            "+multiplier=1",
        ],
        &input,
    )?;
    let heights: Vec<f64> = out
        .lines()
        .filter_map(|line| line.split_whitespace().nth(2)?.parse().ok())
        .collect();

    if heights.len() != points.len() {
        return Err(format!(
            "cct with {proj}: {} heights for {} points",
            heights.len(),
            points.len()
        ));
    }

    Ok(heights)
}

/// The command's geoid part: the points made again with PROJ, compared with the file and with isard; the file written
/// again with `write`
pub(crate) fn check(path: &Path, write: bool) -> Result<String, String> {
    let fixture = crate::geojson::read(path)?;
    let points = points(&fixture)?;
    let untested: Vec<&str> = geoid::grids()
        .iter()
        .filter(|g| !points.iter().any(|p| p.grid == g.name))
        .map(|g| g.name)
        .collect();

    if !untested.is_empty() {
        return Err(format!(
            "grids without a reference point: {} (a point each in {})",
            untested.join(", "),
            path.display()
        ));
    }

    let mut fresh = points.clone();

    for grid in geoid::grids() {
        let on: Vec<&Point> = points.iter().filter(|p| p.grid == grid.name).collect();
        let heights = with_proj(grid.proj, &on)?;

        fresh
            .iter_mut()
            .filter(|p| p.grid == grid.name)
            .zip(heights)
            .for_each(|(p, h)| p.height = h);
    }

    let mut worst = 0.0f64;
    let mut failures = Vec::new();

    for p in &fresh {
        let grid = grid_of(p)?;
        let off = (geoid::height(p.lon, p.lat) - p.height).abs();

        worst = worst.max(off);
        if off >= grid.max_error_metres + 0.01 {
            failures.push(format!(
                "{} ({}): isard {:.4} m from PROJ, the grid within {} m",
                p.place, grid.name, off, grid.max_error_metres
            ));
        }
    }

    let changed = points
        .iter()
        .zip(&fresh)
        .filter(|(a, b)| (a.height - b.height).abs() > 1e-4)
        .count();
    let mut report = Report::default();

    report.line(&format!(
        "{} geoid points of {} grids: isard within {worst:.3} m of PROJ",
        fresh.len(),
        geoid::grids().len()
    ));

    if write {
        let file = json!({
            "generator": format!("isard proj-check --write, {}", crate::proj::version()),
            "points": fresh.iter().map(|p| {
                let mut o = Map::new();

                o.insert("grid".into(), json!(p.grid));
                o.insert("place".into(), json!(p.place));
                o.insert("lon".into(), json!(p.lon));
                o.insert("lat".into(), json!(p.lat));
                o.insert("height".into(), json!(p.height));

                Value::Object(o)
            }).collect::<Vec<_>>(),
        });
        let text = serde_json::to_string_pretty(&file).map_err(|e| e.to_string())?;

        std::fs::write(path, text + "\n").map_err(|e| format!("{}: {e}", path.display()))?;
        report.line(&format!("{} written", path.display()));
    } else if changed > 0 {
        report.line(&format!(
            "{changed} geoid points differ from the file: --write writes it again"
        ));
    }

    if !failures.is_empty() {
        report.line(&format!("isard differs from PROJ:\n  {}", failures.join("\n  ")));

        return Err(report.finish());
    }
    if !write && changed > 0 {
        return Err(report.finish());
    }

    Ok(report.finish())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Points of the fixture (`tests/fixtures/geoid.json`, which the geodesy crate's tests read whole, every grid's): the
    /// mainland's grid and an overseas one
    const POINTS: &str = r#"{"points": [
    {"grid": "raf20", "height": 43.7955, "lat": 48.85, "lon": 2.35, "place": "Paris"},
    {"grid": "martinique", "height": -38.249766, "lat": 14.61, "lon": -61.07, "place": "Fort-de-France"}
]}"#;

    #[test]
    fn points_are_read_on_their_grids() {
        // As the fixture's are read and checked, against isard's grids (PROJ itself only by the command)
        let fixture: Value = serde_json::from_str(POINTS).unwrap();
        let points = points(&fixture).unwrap();

        assert_eq!(points.len(), 2);
        for p in &points {
            let grid = grid_of(p).unwrap();

            assert!(
                (geoid::height(p.lon, p.lat) - p.height).abs() < grid.max_error_metres + 0.01,
                "{}",
                p.place
            );
        }

        let unknown = Point {
            grid: "tahiti".into(),
            ..points[0].clone()
        };

        assert!(grid_of(&unknown).unwrap_err().contains("no grid `tahiti`"));
    }
}
