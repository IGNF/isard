//! Domain · `coordinate_grids` — the MGRS grid (#263), as its squares are talked about: far out the UTM zones and
//! latitude bands (`31U`), then each zone's 100 km squares (`DQ`), then their 10 km and 1 km lines, labelled with their
//! kilometres within the square as a military map reads them; does not know how lines and text are drawn.
//!
//! Each zone's lines are its own projection's straight lines, cut at its edges: 6° apart, but in Norway and Svalbard
//! (`isard_geodesy::mgrs::zone_edges`), where a zone is cut at the parallels its edges change at too.

use super::{GridDrawing, GridView, LabelKind, STEPS, ticks};
use glam::DVec2;
use isard_geodesy::mgrs::{grid_zone, square_id, zone_edges};
use isard_geodesy::projection::{Ellipsoid, Transverse};

/// Lines across a zone's whole box at most along an axis: past them, the step grows tenfold
const MAX_LINES: f64 = 120.0;
/// The lines some 120 CSS pixels apart at least, except the 100 km squares, drawn as long as `ZONES_ALONE` allows
const MIN_PIXELS_APART: f64 = 120.0;
/// Past this many metres a pixel, the zones alone: the 100 km squares are 33 pixels wide there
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

/// A value's kilometres within its 100 km square, two digits at least (`07`, `48`)
fn kilometres(value: f64) -> String {
    // A northing below the equator in the northern zone (a view across it) is negative: its square counted from below
    let km = (value.rem_euclid(SQUARE) / 1000.0).round() as i64;

    format!("{km:02}")
}

/// A zone's part of a view between two latitudes, over which its edges stay the same
struct ZonePart {
    zone: u32,
    /// The zone's edges there (degrees), past the view's when the view shows a part of it
    edges: (f64, f64),
    /// From where to where the part goes north
    latitudes: (f64, f64),
    /// Latitudes its lines are cut at: where the zone's edges change, no limit at the view's own edges
    cut: (f64, f64),
}

/// The parts of a zone from `south` to `north`: one, but where its edges change with the latitude (Norway and Svalbard)
fn zone_parts(zone: u32, south: f64, north: f64) -> Vec<ZonePart> {
    let mut parts: Vec<ZonePart> = Vec::new();

    for (band_south, band_north) in bands() {
        let (low, high) = (band_south.max(south), band_north.min(north));

        if low >= high {
            continue;
        }

        let Some(edges) = zone_edges(zone, band_south) else {
            continue;
        };

        match parts.last_mut() {
            Some(part) if part.edges == edges => part.latitudes.1 = high,
            _ => parts.push(ZonePart {
                zone,
                edges,
                latitudes: (low, high),
                cut: (f64::NEG_INFINITY, f64::INFINITY),
            }),
        }
    }
    for part in &mut parts {
        if part.latitudes.0 > south {
            part.cut.0 = part.latitudes.0;
        }
        if part.latitudes.1 < north {
            part.cut.1 = part.latitudes.1;
        }
    }

    parts
}

/// The southern and northern edges of the latitude bands, from C to X
fn bands() -> impl Iterator<Item = (f64, f64)> {
    (-80..=72).step_by(8).map(|south| {
        let north = if south == 72 { NORTH } else { f64::from(south + 8) };

        (f64::from(south), north)
    })
}

/// A meridian's points from `south` to `north`
fn meridian(lon: f64, (south, north): (f64, f64)) -> impl Iterator<Item = DVec2> {
    (0..=STEPS).map(move |i| DVec2::new(lon, south + (north - south) * f64::from(i) / f64::from(STEPS)))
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
    let mut spacing = spacing(metres_per_pixel);

    // Far out: the zones alone, the same whatever the view
    if spacing == 0.0 {
        return zones();
    }

    // The 6° strips in view, counted from 180° W: past the antimeridian (east over 180°, west under -180°) a strip is
    // its zone a turn of the Earth away, drawn there. One more on each side: a zone widened over its neighbour
    let first_strip = ((west + 180.0) / 6.0).floor() as i64;
    let strips = (((east + 180.0) / 6.0).floor() as i64 - first_strip + 1).clamp(0, 60);
    let shown: Vec<(f64, ZoneLines)> = (first_strip - 1..=first_strip + strips)
        .flat_map(|strip| {
            let zone = strip.rem_euclid(60) as u32 + 1;
            let turn = 360.0 * strip.div_euclid(60) as f64;

            zone_parts(zone, s, n)
                .into_iter()
                .filter_map(move |part| Some((turn, ZoneLines::new(part, west - turn, east - turn)?)))
        })
        .collect();
    // A tilted view reaches far for the metres a pixel shows at its center: a coarser step rather than too many lines
    let longest = shown
        .iter()
        .map(|(_, zone)| (zone.max - zone.min).max_element())
        .fold(0.0, f64::max);

    while spacing < SQUARE && longest / spacing > MAX_LINES {
        spacing *= 10.0;
    }
    if longest / spacing > MAX_LINES {
        return zones();
    }

    let mut grid = GridDrawing {
        spacing,
        ..GridDrawing::default()
    };

    if s >= n {
        return grid;
    }

    // The zones' meridians in view (each zone's western edge, the eastern one the next zone's) and the bands' parallels
    for (turn, zone) in &shown {
        let lon = zone.part.edges.0 + turn;

        if lon >= west {
            grid.push_line(meridian(lon, zone.part.latitudes));
        }
    }
    for (lat, _) in bands() {
        if lat >= s && lat <= n {
            grid.push_line([
                DVec2::new(west, lat),
                DVec2::new(f64::midpoint(west, east), lat),
                DVec2::new(east, lat),
            ]);
        }
    }
    for (turn, zone) in &shown {
        let (lines, labels) = (grid.points.len(), grid.labels.len());

        zone.draw(&mut grid, spacing);
        grid.points[lines..].iter_mut().for_each(|p| p.x += turn);
        grid.labels[labels..].iter_mut().for_each(|l| l.at.x += turn);
    }

    grid
}

/// The UTM zones and latitude bands of the whole Earth, far out: each zone's meridians and each band's parallel, each
/// zone and band named at its middle (`31U`). They do not depend on the view: the page makes them once
#[must_use]
pub fn zones() -> GridDrawing {
    let mut grid = GridDrawing::default();

    for part in (1..=60).flat_map(|zone| zone_parts(zone, SOUTH, NORTH)) {
        grid.push_line(meridian(part.edges.0, part.latitudes));
    }
    grid.push_line(meridian(180.0, (SOUTH, NORTH)));
    for (lat, _) in bands() {
        // The line layer cuts it into pieces short enough to follow the globe
        grid.push_line([-180.0, 0.0, 180.0].map(|lon| DVec2::new(lon, lat)));
    }
    for zone in 1..=60 {
        for (south, north) in bands() {
            let Some((west, east)) = zone_edges(zone, south) else {
                continue;
            };
            let middle = DVec2::new(f64::midpoint(west, east), f64::midpoint(south, north));

            grid.push_label(middle, grid_zone(zone, middle.y), LabelKind::Name);
        }
    }

    grid
}

/// A part of a zone in view, ready to draw its lines
struct ZoneLines {
    part: ZonePart,
    /// The view's western and eastern edges, a turn of the Earth taken off where the zone is drawn a turn away
    view: (f64, f64),
    projection: Transverse,
    /// The box of the part in view, in the zone's projection (metres)
    min: DVec2,
    max: DVec2,
}

impl ZoneLines {
    /// `part` seen in a view from `west` to `east`; none out of it
    fn new(part: ZonePart, west: f64, east: f64) -> Option<Self> {
        let (left, right) = (part.edges.0.max(west), part.edges.1.min(east));

        if left >= right {
            return None;
        }

        let (s, n) = part.latitudes;
        let projection = Transverse::utm(Ellipsoid::WGS84, part.zone, s < 0.0 && n <= 0.0);
        // Its box measured on nine points. The central meridian, where a parallel comes nearest the equator, is not in the
        // middle of a zone widened over its neighbours
        let widened = part.edges.1 - part.edges.0 > 6.0;
        let central = if widened {
            (f64::from(part.zone) * 6.0 - 183.0).clamp(left, right)
        } else {
            f64::midpoint(left, right)
        };
        let (mut min, mut max) = (DVec2::INFINITY, DVec2::NEG_INFINITY);

        for lon in [left, central, right] {
            for lat in [s, f64::midpoint(s, n), n] {
                let p = projection.forward(lon, lat);

                min = min.min(p);
                max = max.max(p);
            }
        }

        Some(Self {
            part,
            view: (west, east),
            projection,
            min,
            max,
        })
    }

    /// Whether a point lies in the part, its edges included
    fn holds(&self, lon_lat: DVec2) -> bool {
        let ((west, east), (south, north)) = (self.part.edges, self.part.cut);

        lon_lat.x >= west - 1e-9 && lon_lat.x <= east + 1e-9 && lon_lat.y >= south - 1e-9 && lon_lat.y <= north + 1e-9
    }

    /// Where a line leaves the part between a point in it and the next out of it: on the edge it crosses first
    fn crossing(&self, inside: DVec2, outside: DVec2) -> DVec2 {
        let ((west, east), (south, north)) = (self.part.edges, self.part.cut);
        let to = |edge: f64, from: f64, past: f64| (edge - from) / (past - from);
        let mut share: f64 = 1.0;

        if outside.x < west {
            share = share.min(to(west, inside.x, outside.x));
        } else if outside.x > east {
            share = share.min(to(east, inside.x, outside.x));
        }
        if outside.y < south {
            share = share.min(to(south, inside.y, outside.y));
        } else if outside.y > north {
            share = share.min(to(north, inside.y, outside.y));
        }

        inside.lerp(outside, share)
    }

    /// Draws a line of the zone's projection (`point`: from its start, 0, to its end, 1), its pieces within the part,
    /// each to the very edge: the next zone's lines start there
    fn cut(&self, grid: &mut GridDrawing, point: &dyn Fn(f64) -> DVec2) {
        let mut piece = Vec::new();
        let mut last = None;

        for i in 0..=STEPS {
            let p = point(f64::from(i) / f64::from(STEPS));

            if self.holds(p) {
                if let Some(outside) = last.filter(|_| piece.is_empty()) {
                    piece.push(self.crossing(p, outside));
                }
                piece.push(p);
            } else if let Some(&inside) = piece.last() {
                piece.push(self.crossing(inside, p));
                grid.push_line(std::mem::take(&mut piece));
            }
            last = Some(p);
        }
        if piece.len() > 1 {
            grid.push_line(piece);
        }
    }

    /// Its lines every `spacing` metres and their labels
    fn draw(&self, grid: &mut GridDrawing, spacing: f64) {
        let (min, max) = (self.min, self.max);
        let size = max - min;
        let lon_lat = |x: f64, y: f64| self.projection.inverse(DVec2::new(x, y));

        for x in ticks(min.x, max.x, spacing) {
            self.cut(grid, &|t| lon_lat(x, min.y + size.y * t));
            if spacing < SQUARE {
                let at = lon_lat(x, min.y + size.y * 0.02);

                // Where the zone is narrower at the bottom of the view (south of the equator), the line starts higher
                if self.holds(at) {
                    grid.push_label(at, kilometres(x), LabelKind::Kilometres);
                }
            }
        }
        for y in ticks(min.y, max.y, spacing) {
            self.cut(grid, &|t| lon_lat(min.x + size.x * t, y));
            if spacing < SQUARE {
                let at = lon_lat(min.x + size.x * 0.02, y);

                if self.holds(at) {
                    grid.push_label(at, kilometres(y), LabelKind::Kilometres);
                }
            }
        }
        if spacing == SQUARE {
            self.name_squares(grid);
        }
    }

    /// Names the 100 km squares at the middle of their part in view, a sliver of one left unnamed
    fn name_squares(&self, grid: &mut GridDrawing) {
        let (min, max) = (self.min, self.max);
        let ((west, east), (s, n)) = (self.view, self.part.latitudes);

        for x in ticks(min.x - SQUARE, max.x, SQUARE) {
            for y in ticks(min.y - SQUARE, max.y, SQUARE) {
                let (left, right) = (x.max(min.x), (x + SQUARE).min(max.x));
                let (bottom, top) = (y.max(min.y), (y + SQUARE).min(max.y));
                let middle = DVec2::new(f64::midpoint(left, right), f64::midpoint(bottom, top));
                let at = self.projection.inverse(middle);
                let wide_enough = (right - left).min(top - bottom) > NAMED_SQUARE;
                let in_view = at.x > west && at.x < east && at.y > s && at.y < n;

                if wide_enough && in_view && self.holds(at) {
                    let name = square_id(self.part.zone, x + SQUARE / 2.0, y + SQUARE / 2.0);

                    grid.push_label(at, name, LabelKind::Name);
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

    /// How near the meridian `edge` each line running west to east (the northings) comes, degrees
    fn reaches(grid: &GridDrawing, edge: f64) -> Vec<f64> {
        let ends = grid.starts.iter().skip(1).copied().chain([grid.points.len() as u32]);

        grid.starts
            .iter()
            .zip(ends)
            .map(|(&start, end)| &grid.points[start as usize..end as usize])
            .filter(|line| (line[0].y - line[line.len() - 1].y).abs() < (line[0].x - line[line.len() - 1].x).abs())
            .map(|line| line.iter().map(|p| (p.x - edge).abs()).fold(f64::INFINITY, f64::min))
            .collect()
    }

    #[test]
    fn a_zone_s_northings_go_to_its_edges() {
        // Zone 31 whole and the zones beside it: every 100 km northing reaches 0° and 6° E
        let grid = lines(&GridView {
            west: -1.0,
            south: 46.5,
            east: 7.0,
            north: 50.5,
            metres_per_pixel: 700.0,
        });

        for edge in [0.0, 6.0] {
            let gaps = reaches(&grid, edge);

            assert!(gaps.iter().filter(|&&gap| gap < 1e-9).count() >= 4, "{edge}: {gaps:?}");
            assert!(gaps.iter().all(|gap| !(1e-9..0.4).contains(gap)), "{edge}: {gaps:?}");
        }
    }

    #[test]
    fn a_line_out_of_its_zone_at_the_bottom_of_the_view_is_not_named_there() {
        // Near Sydney, zone 56's western edge is 224.5 km east at 34.5° S (`cct +proj=utm +zone=56 +south`: 150 -34.5)
        // and 221.3 km at 33.5° S: the line at 222 km starts above the bottom of the view
        let grid = lines(&GridView {
            west: 150.0,
            south: -34.5,
            east: 150.3,
            north: -33.5,
            metres_per_pixel: 8.0,
        });

        assert!(grid.labels.iter().all(|label| label.at.x >= 150.0 - 1e-9));
        assert!(!grid.labels.iter().any(|label| label.text == "22" && label.at.y < -34.4));
    }

    #[test]
    fn a_line_south_of_the_equator_in_a_northern_zone_named_by_its_square() {
        assert_eq!(kilometres(-52_000.0), "48");
    }

    #[test]
    fn one_label_a_zone_and_band_far_out() {
        let names: Vec<String> = zones().labels.into_iter().map(|l| l.text).collect();
        let x31 = names.iter().filter(|n| *n == "31X").count();

        // Without 32X, 34X and 36X, which do not exist
        assert_eq!((names.len(), x31), (60 * 20 - 3, 1));
        assert!(!names.iter().any(|n| ["32X", "34X", "36X"].contains(&n.as_str())));
    }

    #[test]
    fn at_bergen_the_grid_is_of_zone_32_as_the_coordinates_are() {
        // Bergen, 32V KM: in the 6° strip of zone 31, which stops at 3° E there
        let grid = lines(&GridView {
            west: 4.5,
            south: 60.0,
            east: 6.0,
            north: 60.8,
            metres_per_pixel: 700.0,
        });
        let nearest = grid
            .labels
            .iter()
            .min_by(|a, b| {
                let far = |label: &super::super::GridLabel| label.at.distance(DVec2::new(5.33, 60.39));

                far(a).total_cmp(&far(b))
            })
            .expect("a square named");

        assert_eq!(
            isard_geodesy::mgrs::to_mgrs(nearest.at.x, nearest.at.y, 0),
            Ok(format!("32V {}", nearest.text))
        );
    }

    #[test]
    fn a_zone_s_lines_stop_where_its_edges_change() {
        // Zone 31 is 6° wide south of 56° N, 3° wide north of it: no line of it goes on past 3° E there
        let grid = lines(&GridView {
            west: 3.5,
            south: 55.0,
            east: 5.5,
            north: 57.0,
            metres_per_pixel: 100.0,
        });
        let crossing = grid
            .lines()
            .filter(|line| line.iter().any(|p| p.y < 56.0 - 1e-6) && line.iter().any(|p| p.y > 56.0 + 1e-6))
            .count();

        assert_eq!(crossing, 0);
        assert!(grid.lines().any(|line| line.iter().all(|p| p.y > 56.0 - 1e-6)));
    }

    #[test]
    fn a_view_reaching_far_takes_a_coarser_step_rather_than_no_line() {
        // A tilted view: 5 m a pixel at its center, 330 km to its far edge
        let grid = lines(&GridView {
            west: 1.0,
            south: 46.0,
            east: 4.0,
            north: 49.0,
            metres_per_pixel: 5.0,
        });

        assert_eq!(grid.spacing, 10_000.0);
        assert!(grid.labels.len() > 30, "{}", grid.labels.len());
    }

    #[test]
    fn the_step_of_a_view() {
        assert_eq!([5.0, 50.0, 500.0, 5000.0].map(spacing), [1000.0, 10_000.0, SQUARE, 0.0]);
        assert_eq!([kilometres(448_252.0), kilometres(5_407_000.0)], ["48", "07"]);
    }
}
