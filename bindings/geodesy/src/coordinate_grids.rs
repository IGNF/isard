//! The coordinate grids (`isard_layers::coordinate_grids`) for the SDK's grid layers
//! (`packages/typescript/src/cartography/coordinate-grids.ts`): a view's lines and labels in one call, as flat arrays.

use glam::DVec2;
use isard_layers::coordinate_grids::crs::{Conversion, CrsGrid as Grid};
use isard_layers::coordinate_grids::{self as grids, View};
use js_sys::{Float64Array, Function};
use wasm_bindgen::prelude::*;

/// A grid's lines and labels over a view, as flat arrays; `free()` once read
#[wasm_bindgen]
pub struct GridLines(grids::GridLines);

#[wasm_bindgen]
impl GridLines {
    /// Every line's points, longitude and latitude pairs one line after the other
    #[must_use]
    pub fn points(&self) -> Vec<f64> {
        self.0.points.iter().flat_map(DVec2::to_array).collect()
    }

    /// Where each line starts, in points; a line ends where the next starts
    #[must_use]
    pub fn starts(&self) -> Vec<u32> {
        self.0.starts.clone()
    }

    /// Each label's place, longitude and latitude pairs
    #[wasm_bindgen(js_name = labelPoints)]
    #[must_use]
    pub fn label_points(&self) -> Vec<f64> {
        self.0.labels.iter().flat_map(|l| l.at.to_array()).collect()
    }

    /// The labels' texts, one a line: one string to decode, not one a label
    #[wasm_bindgen(js_name = labelTexts)]
    #[must_use]
    pub fn label_texts(&self) -> String {
        let mut texts = String::with_capacity(self.0.labels.len() * 4);

        for (i, label) in self.0.labels.iter().enumerate() {
            if i > 0 {
                texts.push('\n');
            }
            texts += &label.text;
        }

        texts
    }

    /// What each label names: 0 a zone's or a square's name, 1 an MGRS line's kilometres, 2 a CRS line's easting, 3 its
    /// northing (`isard_layers::coordinate_grids::LabelKind`)
    #[wasm_bindgen(js_name = labelKinds)]
    #[must_use]
    pub fn label_kinds(&self) -> Vec<u8> {
        self.0.labels.iter().map(|l| l.kind as u8).collect()
    }

    /// The step drawn, in the grid's metres (the MGRS grid's 0 when it shows its zones alone)
    #[wasm_bindgen(getter)]
    #[must_use]
    pub fn spacing(&self) -> f64 {
        self.0.spacing
    }
}

fn view(west: f64, south: f64, east: f64, north: f64, metres_per_pixel: f64) -> View {
    View {
        west,
        south,
        east,
        north,
        metres_per_pixel,
    }
}

/// The MGRS grid's lines and labels over a view (its bounds in degrees, its metres a CSS pixel: NaN when unknown)
#[wasm_bindgen(js_name = mgrsGridLines)]
#[must_use]
pub fn mgrs_grid_lines(west: f64, south: f64, east: f64, north: f64, metres_per_pixel: f64) -> GridLines {
    GridLines(grids::mgrs::lines(&view(west, south, east, north, metres_per_pixel)))
}

/// A CRS the page converts: `project(points, inverse)` converts its x, y pairs in place, longitudes and latitudes to
/// the CRS's coordinates, or back when `inverse` (the SDK's `forwardMany` and `inverseMany`)
struct PageConversion(Function);

impl PageConversion {
    fn convert(&self, points: &mut [[f64; 2]], inverse: bool) {
        let flat = points.as_flattened_mut();
        let array = Float64Array::from(&flat[..]);

        // A conversion that throws leaves the points as they were: the grid then draws nothing out of them
        if self
            .0
            .call2(&JsValue::NULL, &array, &JsValue::from_bool(inverse))
            .is_ok()
        {
            array.copy_to(flat);
        }
    }
}

impl Conversion for PageConversion {
    fn forward_many(&self, points: &mut [[f64; 2]]) {
        self.convert(points, false);
    }

    fn inverse_many(&self, points: &mut [[f64; 2]]) {
        self.convert(points, true);
    }
}

/// A projected CRS's grid over the map: its area, its footprint, its lines and labels for each view; `free()` once
/// removed
#[wasm_bindgen]
pub struct CrsGrid {
    grid: Grid,
    conversion: PageConversion,
}

#[wasm_bindgen]
impl CrsGrid {
    /// A grid in the CRS `project` converts (`PageConversion`), kept to `extent` (`[west, south, east, north]` in
    /// degrees, or none), every `spacing` of the CRS's units (or fitted to the zoom)
    #[wasm_bindgen(constructor)]
    #[must_use]
    pub fn new(
        #[wasm_bindgen(unchecked_param_type = "(points: Float64Array, inverse: boolean) => void")] project: Function,
        extent: Option<Vec<f64>>,
        spacing: Option<f64>,
    ) -> Self {
        let conversion = PageConversion(project);
        let extent = extent.and_then(|e| <[f64; 4]>::try_from(e).ok());

        Self {
            grid: Grid::new(&conversion, extent, spacing),
            conversion,
        }
    }

    /// The box of the extent in the CRS, `[xmin, ymin, xmax, ymax]`; undefined without an extent
    #[must_use]
    pub fn area(&self) -> Option<Vec<f64>> {
        self.grid.area().map(Vec::from)
    }

    /// The area's rectangle as longitude and latitude pairs, a closed ring; undefined without an extent
    #[must_use]
    pub fn footprint(&self) -> Option<Vec<f64>> {
        let ring = self.grid.footprint(&self.conversion)?;

        Some(ring.iter().flat_map(DVec2::to_array).collect())
    }

    /// The grid's lines and labels over a view (its bounds in degrees, its metres a CSS pixel: NaN when unknown)
    #[must_use]
    pub fn lines(&self, west: f64, south: f64, east: f64, north: f64, metres_per_pixel: f64) -> GridLines {
        GridLines(
            self.grid
                .lines(&self.conversion, &view(west, south, east, north, metres_per_pixel)),
        )
    }
}
