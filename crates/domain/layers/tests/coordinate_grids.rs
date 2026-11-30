//! The coordinate grids against `tests/fixtures/coordinate-grids.json`, which the SDK's tests read too: on each
//! recorded view, the step, the lines, the labels (text and place) and, for a CRS's grid, its area and footprint, as
//! the SDK's TypeScript drew them before their port.

use glam::DVec2;
use isard_geodesy::crs::{Crs, area_of_use};
use isard_layers::coordinate_grids::crs::CrsGrid;
use isard_layers::coordinate_grids::{GridLines, LabelKind, View, mgrs};
use serde_json::Value;

/// A tenth of a millimetre of longitude or latitude, about
const TOLERANCE: f64 = 1e-8;

fn fixture() -> Value {
    serde_json::from_str(include_str!("../../../../tests/fixtures/coordinate-grids.json")).unwrap()
}

fn numbers(value: &Value) -> Vec<f64> {
    value.as_array().unwrap().iter().map(|v| v.as_f64().unwrap()).collect()
}

fn view_of(recorded: &Value) -> View {
    let [west, south, east, north] = numbers(&recorded["bounds"])[..] else {
        panic!("four bounds")
    };

    View {
        west,
        south,
        east,
        north,
        metres_per_pixel: recorded["perPixel"].as_f64().unwrap(),
    }
}

/// The points of a recorded line
fn points(line: &Value) -> Vec<DVec2> {
    line.as_array()
        .unwrap()
        .iter()
        .map(|p| DVec2::from_slice(&numbers(p)))
        .collect()
}

/// The largest gap between two lists of points; infinite when their lengths differ
fn gap(a: &[DVec2], b: &[DVec2]) -> f64 {
    if a.len() != b.len() {
        return f64::INFINITY;
    }

    a.iter()
        .zip(b)
        .map(|(p, q)| (*p - *q).abs().max_element())
        .fold(0.0, f64::max)
}

/// The grid drawn as recorded: its step, its lines, its labels' texts, kinds and places
fn assert_drawn(what: &str, grid: &GridLines, recorded: &Value, kind_of: impl Fn(&Value) -> LabelKind) {
    assert_eq!(grid.spacing, recorded["spacing"].as_f64().unwrap(), "{what}: spacing");

    let lines: Vec<&[DVec2]> = grid.lines().collect();
    let expected = recorded["lines"].as_array().unwrap();

    assert_eq!(lines.len(), expected.len(), "{what}: lines");
    for (i, (line, expected)) in lines.iter().zip(expected).enumerate() {
        assert!(gap(line, &points(expected)) < TOLERANCE, "{what}: line {i}");
    }

    let labels = recorded["labels"].as_array().unwrap();

    // Without labels (`labels: false`) the SDK left them out, not the grid
    if recorded["options"]["labels"] == false {
        return;
    }

    assert_eq!(grid.labels.len(), labels.len(), "{what}: labels");
    for (label, expected) in grid.labels.iter().zip(labels) {
        assert_eq!(label.text, expected["text"].as_str().unwrap(), "{what}");
        assert_eq!(label.kind, kind_of(expected), "{what}: {}", label.text);
        assert!(
            gap(&[label.at], &points(&Value::Array(vec![expected["at"].clone()]))) < TOLERANCE,
            "{what}: {}",
            label.text
        );
    }
}

#[test]
fn the_mgrs_grid_as_recorded() {
    for recorded in fixture()["mgrs"].as_array().unwrap() {
        let what = recorded["what"].as_str().unwrap();
        let kind = |label: &Value| {
            if label["name"] == true {
                LabelKind::Name
            } else {
                LabelKind::Kilometres
            }
        };

        assert_drawn(what, &mgrs::lines(&view_of(recorded)), recorded, kind);
    }
}

#[test]
fn crs_grids_as_recorded() {
    for recorded in fixture()["crs"].as_array().unwrap() {
        let what = recorded["what"].as_str().unwrap();
        let options = &recorded["options"];
        let name = options["crs"].as_str().unwrap_or("EPSG:2154");
        let crs = Crs::from_name(name).unwrap();
        let extent = options.get("extent").map_or_else(
            || isard_geodesy::crs::epsg_code(name).and_then(area_of_use),
            |extent| numbers(extent).try_into().ok(),
        );
        let grid = CrsGrid::new(&crs, extent, options["spacing"].as_f64());
        let kind = |label: &Value| {
            if label["anchor"] == "left" {
                LabelKind::Northing
            } else {
                LabelKind::Easting
            }
        };

        match (grid.area(), recorded["area"].as_array()) {
            (None, None) => {}
            (Some(area), Some(expected)) => {
                for (a, b) in area.iter().zip(expected) {
                    assert!((a - b.as_f64().unwrap()).abs() < 1e-6, "{what}: area {area:?}");
                }
            }
            (area, _) => panic!("{what}: area {area:?}"),
        }
        assert_drawn(what, &grid.lines(&crs, &view_of(recorded)), recorded, kind);
        if let Some(footprint) = recorded["footprint"].as_object() {
            let ring = grid.footprint(&crs).unwrap();
            let edge = points(&footprint["edge"][0]);

            assert!(gap(&ring, &edge) < TOLERANCE, "{what}: footprint");
        }
    }
}
