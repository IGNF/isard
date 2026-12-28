//! Domain · `coordinate_grids` — the coordinate grids drawn over the map: the MGRS grid (`mgrs`) and a projected CRS's
//! kilometric grid (`crs`), which lines and labels a view shows; does not know how lines and text are drawn.
//!
//! Each grid gives, for a view, its lines as longitudes and latitudes (straight lines of the grid's projection, curved
//! on the map) and its labels (a place and a text), made again when the camera stops. The projections, the zones and
//! the squares' letters are `isard-geodesy`'s; the feature layers draw the result.

#[cfg(isard_api)]
pub mod api;
pub mod crs;
pub mod mgrs;

use glam::DVec2;

/// What a grid draws over a view: lines of points and labels, in longitudes and latitudes (degrees), and its step
#[derive(Clone, Debug, Default, PartialEq)]
pub struct GridDrawing {
    /// Every line's points, one after the other
    pub points: Vec<DVec2>,
    /// Where each line starts in `points`; a line ends where the next starts
    pub starts: Vec<u32>,
    /// The labels, in the order drawn
    pub labels: Vec<GridLabel>,
    /// The step drawn, in the grid's metres (the MGRS grid's 0 when it shows its zones alone)
    pub spacing: f64,
}

impl GridDrawing {
    /// Adds a line of points (two at least)
    fn push_line(&mut self, line: impl IntoIterator<Item = DVec2>) {
        self.starts.push(self.points.len() as u32);
        self.points.extend(line);
    }

    /// Adds a label
    fn push_label(&mut self, at: DVec2, text: String, kind: LabelKind) {
        self.labels.push(GridLabel { at, text, kind });
    }

    /// Each line's points
    pub fn lines(&self) -> impl Iterator<Item = &[DVec2]> {
        let ends = self.starts.iter().skip(1).copied().chain([self.points.len() as u32]);

        self.starts
            .iter()
            .zip(ends)
            .map(|(&start, end)| &self.points[start as usize..end as usize])
    }
}

/// A label of a grid
#[derive(Clone, Debug, PartialEq)]
pub struct GridLabel {
    /// Longitude and latitude
    pub at: DVec2,
    /// What it reads (`31U`, `48`, `652 km`)
    pub text: String,
    /// What it names
    pub kind: LabelKind,
}

/// What a label names, and so how it is drawn
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum LabelKind {
    /// An MGRS zone's or 100 km square's name, larger than the lines' values
    Name,
    /// An MGRS line's kilometres within its square, at its middle
    Kilometres,
    /// A CRS line's easting, written above and right of its point (its bottom-left there)
    Easting,
    /// A CRS line's northing, written right of its point (its left there)
    Northing,
}

/// The view a grid is drawn for
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GridView {
    /// Its western edge, a longitude (degrees), as the map gives its bounds (`getBounds`)
    pub west: f64,
    /// Its southern edge, a latitude
    pub south: f64,
    /// Its eastern edge, a longitude, past 180° when the view crosses the antimeridian
    pub east: f64,
    /// Its northern edge, a latitude
    pub north: f64,
    /// Metres of the ground a CSS pixel shows at its center
    pub metres_per_pixel: f64,
}

/// Points along each line, so that it curves on the map as it does
const STEPS: u32 = 24;

/// The multiples of `spacing` from `low` to `high`
fn ticks(low: f64, high: f64, spacing: f64) -> impl Iterator<Item = f64> {
    let first = (low / spacing).ceil();
    let count = ((high / spacing).floor() - first + 1.0).max(0.0);

    (0..count as u64).map(move |i| (first + i as f64) * spacing)
}

/// `Math.round` as JavaScript rounds: halves up
fn round_half_up(value: f64) -> f64 {
    (value + 0.5).floor()
}
