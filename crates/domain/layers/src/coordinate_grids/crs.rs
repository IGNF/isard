//! Domain · `coordinate_grids` — a projected CRS's grid (Lambert-93's kilometric grid by default): its lines every round
//! step of the CRS's metres (1, 2 or 5 times a power of ten, fitted to the zoom), labelled with their coordinate, kept
//! to an area (the CRS's area of use: Lambert-93's mainland France), whose rectangle in the CRS may be shaded under
//! them; does not know how lines and text are drawn.
//!
//! The CRS converts arrays of points (`Conversion`): a built-in one (`isard_geodesy::crs::Crs`) itself, or one the
//! application brings (a proj4 converter in the SDK), called back a few times a view.

use super::{GridDrawing, GridView, LabelKind, STEPS, ticks};
use glam::DVec2;
use isard_geodesy::coordinate_text;
use isard_geodesy::crs::{Crs, WEB_MERCATOR_MAX_LATITUDE, WEB_MERCATOR_WORLD};
use isard_map::camera::scale::round_length;

/// How a CRS converts its points, an array at a time: longitudes and latitudes (degrees) to its coordinates
/// (`forward_many`) and back (`inverse_many`), in place; a point that does not convert becomes NaN or infinite. A
/// conversion that fails (an application's, called back) fails the grid: its points would be left in degrees
pub trait Conversion {
    /// Why a conversion failed
    type Error;

    /// Longitudes and latitudes to the CRS's coordinates
    ///
    /// # Errors
    /// The conversion's own.
    fn forward_many(&self, points: &mut [[f64; 2]]) -> Result<(), Self::Error>;

    /// The CRS's coordinates to longitudes and latitudes
    ///
    /// # Errors
    /// The conversion's own.
    fn inverse_many(&self, points: &mut [[f64; 2]]) -> Result<(), Self::Error>;
}

/// A built-in CRS converts its points itself, never failing
impl Conversion for Crs {
    type Error = std::convert::Infallible;

    fn forward_many(&self, points: &mut [[f64; 2]]) -> Result<(), Self::Error> {
        Crs::forward_many(self, points);

        Ok(())
    }

    fn inverse_many(&self, points: &mut [[f64; 2]]) -> Result<(), Self::Error> {
        Crs::inverse_many(self, points);

        Ok(())
    }
}

/// Why a projected grid cannot be made or drawn
#[derive(Clone, Debug, PartialEq)]
pub enum GridError<E> {
    /// A step that is not a positive number of the CRS's units
    Spacing(f64),
    /// The CRS's conversion failed
    Conversion(E),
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

/// A number as French writes it (`coordinate_text::french`), three decimals at most, its trailing zeros dropped
/// (`1 234 567`, `12,5`, `-2 000`)
fn french(value: f64) -> String {
    let text = coordinate_text::french(value, 3);
    let Some((whole, fraction)) = text.split_once(',') else {
        return text;
    };
    let fraction = fraction.trim_end_matches('0');

    if fraction.is_empty() {
        whole.to_string()
    } else {
        format!("{whole},{fraction}")
    }
}

/// A line's coordinate as a label: kilometres from a step of 1 km, metres under it (a CRS in feet is written so too)
fn coordinate(value: f64, spacing: f64) -> String {
    if spacing >= 1000.0 {
        format!("{} km", french(value / 1000.0))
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

/// Longitudes and latitudes converted into the CRS, in place; a point that does not convert there, or that lands past
/// 20 000 km near a pole (Web Mercator's are at 238 000 km and at infinity), taken again at the latitude where Web
/// Mercator's square ends
fn projected<C: Conversion>(conversion: &C, points: &mut [[f64; 2]]) -> Result<(), C::Error> {
    let lon_lats = points.to_vec();

    conversion.forward_many(points)?;

    let missed: Vec<usize> = (0..points.len())
        .filter(|&i| {
            let ([x, y], [_, lat]) = (points[i], lon_lats[i]);
            let too_far = lat.abs() > WEB_MERCATOR_MAX_LATITUDE && y.abs() > WEB_MERCATOR_WORLD / 2.0;

            !(x.is_finite() && y.is_finite()) || too_far
        })
        .collect();

    if missed.is_empty() {
        return Ok(());
    }

    let mut again: Vec<[f64; 2]> = missed
        .iter()
        .map(|&i| {
            let [lon, lat] = lon_lats[i];

            [lon, lat.clamp(-WEB_MERCATOR_MAX_LATITUDE, WEB_MERCATOR_MAX_LATITUDE)]
        })
        .collect();

    conversion.forward_many(&mut again)?;
    for (&i, point) in missed.iter().zip(again) {
        points[i] = point;
    }

    Ok(())
}

/// A projected CRS's grid: the area its lines stay in and its step, the same for every view
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ProjectedGrid {
    area: Option<[f64; 4]>,
    spacing: Option<f64>,
}

impl ProjectedGrid {
    /// A grid kept to `extent` (`[west, south, east, north]` in degrees: the CRS's area of use, or the application's;
    /// None for the whole view), its lines every `spacing` of the CRS's units (None: fitted to the zoom)
    ///
    /// # Errors
    /// `Spacing` for a step not positive and finite; `Conversion` when the CRS fails.
    pub fn new<C: Conversion>(
        conversion: &C,
        extent: Option<[f64; 4]>,
        spacing: Option<f64>,
    ) -> Result<Self, GridError<C::Error>> {
        if let Some(step) = spacing.filter(|step| !(step.is_finite() && *step > 0.0)) {
            return Err(GridError::Spacing(step));
        }

        let area = match extent {
            Some(extent) => {
                // Its east past 180° when it is across the antimeridian
                let [west, south, east, north] = extent;
                let east = if east < west { east + 360.0 } else { east };
                let mut ring = rectangle_ring([west, south, east, north]);

                projected(conversion, &mut ring).map_err(GridError::Conversion)?;

                Some(box_of(&ring))
            }
            None => None,
        };

        Ok(Self { area, spacing })
    }

    /// The box of the extent in the CRS, `[xmin, ymin, xmax, ymax]`, the lines kept inside it; None without an extent
    #[must_use]
    pub fn area(&self) -> Option<[f64; 4]> {
        self.area
    }

    /// The area's rectangle, straight in the CRS, as longitudes and latitudes: a closed ring, bent on the map; None
    /// without an area
    ///
    /// # Errors
    /// The CRS's conversion's.
    pub fn footprint<C: Conversion>(&self, conversion: &C) -> Result<Option<Vec<DVec2>>, C::Error> {
        let Some(area) = self.area else {
            return Ok(None);
        };
        let mut ring = rectangle_ring(area);

        conversion.inverse_many(&mut ring)?;

        Ok(Some(ring.into_iter().map(DVec2::from).collect()))
    }

    /// The grid's lines and labels over a view
    ///
    /// # Errors
    /// The CRS's conversion's.
    pub fn lines<C: Conversion>(&self, conversion: &C, view: &GridView) -> Result<GridDrawing, C::Error> {
        let GridView {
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

        projected(conversion, &mut samples)?;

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

        let mut grid = GridDrawing {
            spacing,
            ..GridDrawing::default()
        };

        // A view beside the area, along one axis or both: nothing of the grid in it
        if xmin > xmax || ymin > ymax {
            return Ok(grid);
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

        conversion.inverse_many(&mut points)?;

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

        Ok(grid)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn french_numbers() {
        assert_eq!(french(1_234_567.0), "1\u{202f}234\u{202f}567");
        assert_eq!(french(-2000.0), "-2\u{202f}000");
        assert_eq!(french(12.5), "12,5");
        assert_eq!(french(650.0), "650");
        assert_eq!(french(0.125_4), "0,125");
        assert_eq!(coordinate(652_000.0, 1000.0), "652 km");
    }

    #[test]
    fn a_line_between_two_kilometres_says_so() {
        assert_eq!(coordinate(2500.0, 2500.0), "2,5 km");
        assert_eq!(coordinate(5000.0, 2500.0), "5 km");
        assert_eq!(coordinate(-1500.0, 1500.0), "-1,5 km");
    }

    #[test]
    fn a_view_beside_the_area_has_no_line() {
        let crs = Crs::from_epsg(2154).expect("Lambert-93");
        // Mainland France, then a view of Salzburg, east of it at its latitudes
        let grid = ProjectedGrid::new(&crs, Some([-5.1, 41.3, 9.6, 51.1]), None).expect("a grid");
        let salzburg = GridView {
            west: 12.9,
            south: 47.7,
            east: 13.2,
            north: 47.9,
            metres_per_pixel: 50.0,
        };
        let drawn = grid.lines(&crs, &salzburg).expect("drawn");

        assert_eq!((drawn.points.len(), drawn.labels.len()), (0, 0));
    }
}
