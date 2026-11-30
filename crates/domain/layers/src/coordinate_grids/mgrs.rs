//! Domain · `coordinate_grids` — the MGRS grid (#263), as its squares are talked about: far out the UTM zones and
//! latitude bands (`31U`), then each zone's 100 km squares (`DQ`), then their 10 km and 1 km lines, labelled with their
//! kilometres within the square as a military map reads them; does not know how lines and text are drawn.
//!
//! Each zone's lines are its own projection's straight lines, cut at its edges. The standard 6° zones (Norway's and
//! Svalbard's exceptions drawn as the others).

use super::{GridDrawing, GridView, LabelKind, STEPS, round_half_up, ticks};
use glam::DVec2;
use isard_geodesy::mgrs::{grid_zone, square_id};
use isard_geodesy::projection::{Ellipsoid, Transverse};

/// Lines of a zone at most along each axis (four times this over the zone's box): past them, the zone is left out
const MAX_LINES: f64 = 30.0;
/// A line some 120 CSS pixels apart at least
const MIN_PIXELS_APART: f64 = 120.0;
/// Past this many metres a pixel, the zones alone
const ZONES_ALONE: f64 = 3000.0;
/// The side of an MGRS square
const SQUARE: f64 = 100_000.0;
/// A square's part in view narrower than this (metres) is left unnamed
const NAMED_SQUARE: f64 = 15_000.0;
/// Latitudes UTM covers
const SOUTH: f64 = -80.0;
const NORTH: f64 = 84.0;

/// The step of a view: the zones alone far out (0), then 100 km, 10 km, 1 km
#[must_use]
pub fn spacing(metres_per_pixel: f64) -> f64 {
    [1000.0, 10_000.0, SQUARE]
        .into_iter()
        .find(|step| step / metres_per_pixel >= MIN_PIXELS_APART)
        .unwrap_or(if metres_per_pixel > ZONES_ALONE { 0.0 } else { SQUARE })
}

/// The western edge of a zone (degrees)
fn zone_west(zone: u32) -> f64 {
    f64::from(zone) * 6.0 - 186.0
}

/// A value's kilometres within its 100 km square, two digits at least (`07`, `48`)
fn kilometres(value: f64) -> String {
    // A northing below the equator in the northern zone (a view across it) is negative: its square counted from below
    let km = round_half_up(value.rem_euclid(SQUARE) / 1000.0) as i64;

    format!("{km:02}")
}

/// The MGRS grid's lines and labels over a view
#[must_use]
pub fn lines(view: &GridView) -> GridDrawing {
    let GridView {
        west,
        south,
        east,
        north,
        metres_per_pixel,
    } = *view;
    let (s, n) = (south.max(SOUTH), north.min(NORTH));
    let spacing = spacing(metres_per_pixel);

    // Far out: the zones alone, the same whatever the view
    if spacing == 0.0 {
        return zones();
    }

    // The 6° strips in view, counted from 180° W: past the antimeridian (east over 180°, west under -180°) a strip is
    // its zone a turn of the Earth away, drawn there
    let first_strip = ((west + 180.0) / 6.0).floor() as i64;
    let strips = (((east + 180.0) / 6.0).floor() as i64 - first_strip + 1).clamp(0, 60);
    let mut grid = GridDrawing {
        spacing,
        ..GridDrawing::default()
    };

    if s >= n {
        return grid;
    }

    // The zones' meridians in view and the bands' parallels
    let first_meridian = ((west + 180.0) / 6.0).ceil();
    let meridians = (((east + 180.0) / 6.0).floor() - first_meridian + 1.0).max(0.0) as u32;

    for i in 0..meridians {
        let lon = (first_meridian + f64::from(i)) * 6.0 - 180.0;

        grid.push_line((0..=STEPS).map(|i| DVec2::new(lon, s + (n - s) * f64::from(i) / f64::from(STEPS))));
    }
    for lat in (-80..=72).step_by(8).map(f64::from) {
        if lat >= s && lat <= n {
            grid.push_line([
                DVec2::new(west, lat),
                DVec2::new(f64::midpoint(west, east), lat),
                DVec2::new(east, lat),
            ]);
        }
    }
    for strip in first_strip..first_strip + strips {
        let zone = strip.rem_euclid(60) as u32 + 1;
        let turn = 360.0 * strip.div_euclid(60) as f64;
        let (lines, labels) = (grid.points.len(), grid.labels.len());

        zone_lines(&mut grid, zone, (west - turn, s, east - turn, n), spacing);
        grid.points[lines..].iter_mut().for_each(|p| p.x += turn);
        grid.labels[labels..].iter_mut().for_each(|l| l.at.x += turn);
    }

    grid
}

/// The UTM zones and latitude bands of the whole Earth, far out: each zone's meridians and each band's parallel, each
/// zone and band named at its middle (`31U`). They do not depend on the view: the SDK makes them once
#[must_use]
pub fn zones() -> GridDrawing {
    let mut grid = GridDrawing::default();

    for strip in 0..=60 {
        let lon = f64::from(strip) * 6.0 - 180.0;

        grid.push_line((0..=STEPS).map(|i| DVec2::new(lon, SOUTH + (NORTH - SOUTH) * f64::from(i) / f64::from(STEPS))));
    }
    for lat in (-80..=72).step_by(8).map(f64::from) {
        // A point every zone, so that the parallel follows the globe too
        grid.push_line((0..=60).map(|strip| DVec2::new(f64::from(strip) * 6.0 - 180.0, lat)));
    }
    for zone in 1..=60 {
        for band in (-80..=72).step_by(8) {
            let high = if band == 72 { NORTH } else { f64::from(band + 8) };
            let lat = f64::midpoint(f64::from(band), high);

            grid.push_label(
                DVec2::new(zone_west(zone) + 3.0, lat),
                grid_zone(zone, lat),
                LabelKind::Name,
            );
        }
    }

    grid
}

/// A zone's lines every `spacing` metres, cut at its edges, and their labels
fn zone_lines(grid: &mut GridDrawing, zone: u32, (west, s, east, n): (f64, f64, f64, f64), spacing: f64) {
    let (edge_west, edge_east) = (zone_west(zone), zone_west(zone) + 6.0);
    let (left, right) = (edge_west.max(west), edge_east.min(east));

    if left >= right {
        return;
    }

    let south = s < 0.0 && n <= 0.0;
    let projection = Transverse::utm(Ellipsoid::WGS84, zone, south);
    // The zone's part of the view in its projection: its box measured on nine points
    let (mut min, mut max) = (DVec2::INFINITY, DVec2::NEG_INFINITY);

    for u in [0.0, 0.5, 1.0] {
        for v in [0.0, 0.5, 1.0] {
            let p = projection.forward(left + (right - left) * u, s + (n - s) * v);

            min = min.min(p);
            max = max.max(p);
        }
    }

    let size = max - min;

    if size.x.max(size.y) / spacing > MAX_LINES * 4.0 {
        return;
    }

    let in_zone = |lon_lat: DVec2| lon_lat.x >= edge_west - 1e-9 && lon_lat.x <= edge_east + 1e-9;
    let lon_lat = |x: f64, y: f64| projection.inverse(DVec2::new(x, y));
    // A line of the zone's projection, its pieces within the zone
    let cut = |grid: &mut GridDrawing, point: &dyn Fn(f64) -> DVec2| {
        let mut piece = Vec::new();

        for i in 0..=STEPS {
            let p = point(f64::from(i) / f64::from(STEPS));

            if in_zone(p) {
                piece.push(p);
            } else if !piece.is_empty() {
                let done = std::mem::take(&mut piece);

                if done.len() > 1 {
                    grid.push_line(done);
                }
            }
        }
        if piece.len() > 1 {
            grid.push_line(piece);
        }
    };

    for x in ticks(min.x, max.x, spacing) {
        cut(grid, &|t| lon_lat(x, min.y + size.y * t));
        if spacing < SQUARE {
            grid.push_label(lon_lat(x, min.y + size.y * 0.02), kilometres(x), LabelKind::Kilometres);
        }
    }
    for y in ticks(min.y, max.y, spacing) {
        cut(grid, &|t| lon_lat(min.x + size.x * t, y));
        if spacing < SQUARE {
            let at = lon_lat(min.x + size.x * 0.02, y);

            if in_zone(at) {
                grid.push_label(at, kilometres(y), LabelKind::Kilometres);
            }
        }
    }
    // The 100 km squares named at the middle of their part in view, a sliver of one left unnamed
    if spacing == SQUARE {
        for x in ticks(min.x - SQUARE, max.x, SQUARE) {
            for y in ticks(min.y - SQUARE, max.y, SQUARE) {
                let (left, right) = (x.max(min.x), (x + SQUARE).min(max.x));
                let (bottom, top) = (y.max(min.y), (y + SQUARE).min(max.y));
                let middle = lon_lat(f64::midpoint(left, right), f64::midpoint(bottom, top));
                let seen = (right - left).min(top - bottom) > NAMED_SQUARE;
                let inside = middle.x > west && middle.x < east && middle.y > s && middle.y < n;

                if seen && in_zone(middle) && inside {
                    let name = square_id(zone, x + SQUARE / 2.0, y + SQUARE / 2.0);

                    grid.push_label(middle, name, LabelKind::Name);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn zones_past_the_antimeridian_drawn_a_turn_away() {
        let view = GridView {
            west: 175.0,
            south: -20.0,
            east: 185.0,
            north: -15.0,
            metres_per_pixel: 60.0,
        };
        let grid = lines(&view);

        // Zone 1's lines, east of 180°, as well as zone 60's
        assert!(grid.points.iter().any(|p| p.x > 180.5));
        assert!(grid.points.iter().any(|p| p.x < 179.5));
        assert!(grid.points.iter().all(|p| p.x > 174.0 && p.x < 186.0));
    }

    #[test]
    fn a_line_south_of_the_equator_in_a_northern_zone_named_by_its_square() {
        assert_eq!(kilometres(-52_000.0), "48");
    }

    #[test]
    fn one_label_a_zone_and_band_far_out() {
        let names: Vec<String> = zones().labels.into_iter().map(|l| l.text).collect();
        let x31 = names.iter().filter(|n| *n == "31X").count();

        assert_eq!((names.len(), x31), (60 * 20, 1));
    }

    #[test]
    fn the_step_of_a_view() {
        assert_eq!([5.0, 50.0, 500.0, 5000.0].map(spacing), [1000.0, 10_000.0, SQUARE, 0.0]);
        assert_eq!([kilometres(448_252.0), kilometres(5_407_000.0)], ["48", "07"]);
    }
}
