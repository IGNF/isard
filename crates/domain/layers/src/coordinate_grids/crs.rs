//! Domain · `coordinate_grids` — a projected CRS's grid (Lambert-93's kilometric grid by default): its lines every round
//! step of the CRS's metres (1, 2 or 5 times a power of ten, fitted to the zoom), labelled with their coordinate, kept
//! to an area (the CRS's area of use: Lambert-93's mainland France), whose rectangle in the CRS may be shaded under
//! them; does not know how lines and text are drawn.
//!
//! The CRS converts arrays of points (`Conversion`): a built-in one (`isard_geodesy::crs::Crs`), or one the
//! application brings (a proj4 converter in the SDK), a few calls a view.

use super::{GridLines, LabelKind, STEPS, View, round_half_up, ticks};
use glam::DVec2;
use isard_geodesy::crs::{Crs, WEB_MERCATOR_MAX_LATITUDE};

/// How a CRS converts its points, an array at a time: longitudes and latitudes (degrees) to its coordinates
/// (`forward_many`) and back (`inverse_many`), in place; a point that does not convert becomes NaN or infinite
pub trait Conversion {
    /// Longitudes and latitudes to the CRS's coordinates
    fn forward_many(&self, points: &mut [[f64; 2]]);
    /// The CRS's coordinates to longitudes and latitudes
    fn inverse_many(&self, points: &mut [[f64; 2]]);
}

impl Conversion for Crs {
    fn forward_many(&self, points: &mut [[f64; 2]]) {
        Crs::forward_many(self, points);
    }

    fn inverse_many(&self, points: &mut [[f64; 2]]) {
        Crs::inverse_many(self, points);
    }
}

/// Lines at most along each axis: past them, the step grows tenfold
const MAX_LINES: f64 = 40.0;
/// Points along each edge of the area's rectangle: its box measured on them, its footprint bent through them
const EDGE_STEPS: u32 = 64;
/// The lines some 150 CSS pixels apart
const PIXELS_APART: f64 = 150.0;
/// Metres a pixel when the map does not say
const DEFAULT_METRES_PER_PIXEL: f64 = 100.0;
/// The labels a little inside the view's west and south edges, their text whole
const LABEL_INSET: f64 = 0.01;

/// A length rounded down to 1, 2 or 5 times a power of ten (the scale bar's lengths)
#[must_use]
pub fn round_length(metres: f64) -> f64 {
    let power = 10f64.powi(metres.log10().floor() as i32);
    let step = [5.0, 2.0, 1.0]
        .into_iter()
        .find(|step| step * power <= metres)
        .unwrap_or(1.0);

    step * power
}

/// A number as French writes it: its thousands apart by a narrow no-break space, its decimal comma, three decimals at
/// most (`1 234 567`, `12,5`, `-2 000`). Written from integers: the geodesy module carries no float formatting for it
fn french(value: f64) -> String {
    let thousandths = (value.abs() * 1000.0).round() as u64;
    let whole = (thousandths / 1000).to_string();
    let mut fraction = thousandths % 1000;
    let mut text = String::from(if value.is_sign_negative() { "-" } else { "" });

    for (i, digit) in whole.chars().enumerate() {
        if i > 0 && (whole.len() - i).is_multiple_of(3) {
            text.push('\u{202f}');
        }
        text.push(digit);
    }
    if fraction > 0 {
        text.push(',');
        for unit in [100, 10, 1] {
            if fraction == 0 {
                break;
            }
            text.push(char::from(b'0' + (fraction / unit) as u8));
            fraction %= unit;
        }
    }

    text
}

/// A line's coordinate as a label: kilometres from a step of 1 km, metres under it
fn coordinate(value: f64, spacing: f64) -> String {
    if spacing >= 1000.0 {
        format!("{} km", french(round_half_up(value / 1000.0)))
    } else {
        format!("{} m", french(value))
    }
}

/// The box `[xmin, ymin, xmax, ymax]` of points, those that do not convert (infinite, NaN) left out
fn box_of(points: &[[f64; 2]]) -> [f64; 4] {
    points.iter().filter(|[x, y]| x.is_finite() && y.is_finite()).fold(
        [f64::INFINITY, f64::INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY],
        |[x0, y0, x1, y1], &[x, y]| [x0.min(x), y0.min(y), x1.max(x), y1.max(y)],
    )
}

/// A rectangle's edges walked round, `EDGE_STEPS` points each, closed
fn rectangle_ring([xmin, ymin, xmax, ymax]: [f64; 4]) -> Vec<[f64; 2]> {
    let corners = [[xmin, ymin], [xmax, ymin], [xmax, ymax], [xmin, ymax]];
    let mut ring: Vec<[f64; 2]> = (0..4)
        .flat_map(|side| {
            let ([x0, y0], [x1, y1]) = (corners[side], corners[(side + 1) % 4]);

            (0..EDGE_STEPS).map(move |i| {
                let t = f64::from(i) / f64::from(EDGE_STEPS);

                [x0 + (x1 - x0) * t, y0 + (y1 - y0) * t]
            })
        })
        .collect();

    ring.push([xmin, ymin]);

    ring
}

/// Longitudes and latitudes converted into the CRS, in place; a point that does not convert there (Web Mercator's
/// poles) taken again at the edge of the Mercator map
fn projected(conversion: &impl Conversion, points: &mut [[f64; 2]]) {
    let lon_lats = points.to_vec();

    conversion.forward_many(points);

    let missed: Vec<usize> = (0..points.len())
        .filter(|&i| !(points[i][0].is_finite() && points[i][1].is_finite()))
        .collect();

    if missed.is_empty() {
        return;
    }

    let mut again: Vec<[f64; 2]> = missed
        .iter()
        .map(|&i| {
            let [lon, lat] = lon_lats[i];

            [lon, lat.clamp(-WEB_MERCATOR_MAX_LATITUDE, WEB_MERCATOR_MAX_LATITUDE)]
        })
        .collect();

    conversion.forward_many(&mut again);
    for (&i, point) in missed.iter().zip(again) {
        points[i] = point;
    }
}

/// A CRS's grid: the area its lines stay in and its step, the same for every view
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CrsGrid {
    area: Option<[f64; 4]>,
    spacing: Option<f64>,
}

impl CrsGrid {
    /// A grid kept to `extent` (`[west, south, east, north]` in degrees: the CRS's area of use, or the application's;
    /// None for the whole view), its lines every `spacing` of the CRS's units (None: fitted to the zoom)
    #[must_use]
    pub fn new(conversion: &impl Conversion, extent: Option<[f64; 4]>, spacing: Option<f64>) -> Self {
        let area = extent.map(|extent| {
            let mut ring = rectangle_ring(extent);

            projected(conversion, &mut ring);

            box_of(&ring)
        });

        Self { area, spacing }
    }

    /// The box of the extent in the CRS, `[xmin, ymin, xmax, ymax]`, the lines kept inside it; None without an extent
    #[must_use]
    pub fn area(&self) -> Option<[f64; 4]> {
        self.area
    }

    /// The area's rectangle, straight in the CRS, as longitudes and latitudes: a closed ring, bent on the map
    #[must_use]
    pub fn footprint(&self, conversion: &impl Conversion) -> Option<Vec<DVec2>> {
        let mut ring = rectangle_ring(self.area?);

        conversion.inverse_many(&mut ring);

        Some(ring.into_iter().map(DVec2::from).collect())
    }

    /// The grid's lines and labels over a view
    #[must_use]
    pub fn lines(&self, conversion: &impl Conversion, view: &View) -> GridLines {
        let View {
            west,
            south,
            east,
            north,
            metres_per_pixel,
        } = *view;
        // The view's corners and edges in the CRS: its box there, kept to the area
        let quarters = [0.0, 0.25, 0.5, 0.75, 1.0];
        let mut samples: Vec<[f64; 2]> = quarters
            .iter()
            .flat_map(|u| {
                quarters
                    .iter()
                    .map(move |v| [west + (east - west) * u, south + (north - south) * v])
            })
            .collect();

        projected(conversion, &mut samples);

        let seen = box_of(&samples);
        let [xmin, ymin, xmax, ymax] = match self.area {
            Some(area) => [
                seen[0].max(area[0]),
                seen[1].max(area[1]),
                seen[2].min(area[2]),
                seen[3].min(area[3]),
            ],
            None => seen,
        };
        let metres_per_pixel = if metres_per_pixel.is_finite() {
            metres_per_pixel
        } else {
            DEFAULT_METRES_PER_PIXEL
        };
        let mut spacing = self
            .spacing
            .unwrap_or_else(|| round_length((metres_per_pixel * PIXELS_APART).max(1.0)));

        while (xmax - xmin).max(ymax - ymin) / spacing > MAX_LINES {
            spacing *= 10.0;
        }

        let vertical: Vec<f64> = ticks(xmin, xmax, spacing).collect();
        let horizontal: Vec<f64> = ticks(ymin, ymax, spacing).collect();
        let along =
            |low: f64, high: f64| (0..=STEPS).map(move |i| low + (high - low) * f64::from(i) / f64::from(STEPS));
        // Every line's points and every label's place in the CRS, converted in one call
        let mut points: Vec<[f64; 2]> = vertical
            .iter()
            .flat_map(|&x| along(ymin, ymax).map(move |y| [x, y]))
            .chain(horizontal.iter().flat_map(|&y| along(xmin, xmax).map(move |x| [x, y])))
            .chain(vertical.iter().map(|&x| [x, ymin + (ymax - ymin) * LABEL_INSET]))
            .chain(horizontal.iter().map(|&y| [xmin + (xmax - xmin) * LABEL_INSET, y]))
            .collect();

        conversion.inverse_many(&mut points);

        let mut grid = GridLines {
            spacing,
            ..GridLines::default()
        };
        let per_line = STEPS as usize + 1;
        let lines = vertical.len() + horizontal.len();

        for line in points[..lines * per_line].chunks(per_line) {
            grid.push_line(line.iter().copied().map(DVec2::from));
        }

        let mut places = points[lines * per_line..].iter().copied().map(DVec2::from);

        for (&x, at) in vertical.iter().zip(places.by_ref()) {
            grid.push_label(at, coordinate(x, spacing), LabelKind::Easting);
        }
        for (&y, at) in horizontal.iter().zip(places) {
            grid.push_label(at, coordinate(y, spacing), LabelKind::Northing);
        }

        grid
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_lengths_and_french_numbers() {
        assert_eq!(
            [1.0, 7.0, 150.0, 1500.0, 0.3].map(round_length),
            [1.0, 5.0, 100.0, 1000.0, 0.2]
        );
        assert_eq!(french(1_234_567.0), "1\u{202f}234\u{202f}567");
        assert_eq!(french(-2000.0), "-2\u{202f}000");
        assert_eq!(french(12.5), "12,5");
        assert_eq!(french(650.0), "650");
        assert_eq!(coordinate(652_000.0, 1000.0), "652 km");
    }
}
