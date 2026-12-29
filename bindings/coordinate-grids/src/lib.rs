//! The coordinate grids module (`isard_coordinate_grids_bg.wasm`): `isard_layers::coordinate_grids` for the SDK's grid
//! layers (`packages/typescript/src/cartography/coordinate-grids.ts`), a view's lines and labels in one call, as flat
//! arrays. A module of its own, fetched when the first grid is added: a page that only converts coordinates loads the
//! geodesy module alone.

use glam::DVec2;
use isard_geodesy::crs::Crs;
use isard_layers::coordinate_grids::crs::{Conversion, GridError, ProjectedGrid as Grid};
use isard_layers::coordinate_grids::{self as grids, GridView, LabelKind};
use js_sys::{Float64Array, Function};
use wasm_bindgen::prelude::*;

/// What a grid's label names, and so how it is drawn (`isard_layers::coordinate_grids::LabelKind`)
#[wasm_bindgen]
#[derive(Clone, Copy)]
pub enum GridLabelKind {
    /// An MGRS zone's or 100 km square's name
    Name = 0,
    /// An MGRS line's kilometres within its square
    Kilometres = 1,
    /// A CRS line's easting, written above and right of its point
    Easting = 2,
    /// A CRS line's northing, written right of its point
    Northing = 3,
}

impl From<LabelKind> for GridLabelKind {
    fn from(kind: LabelKind) -> Self {
        match kind {
            LabelKind::Name => Self::Name,
            LabelKind::Kilometres => Self::Kilometres,
            LabelKind::Easting => Self::Easting,
            LabelKind::Northing => Self::Northing,
        }
    }
}

/// A grid's lines and labels over a view, as flat arrays; `free()` once read
#[wasm_bindgen]
pub struct GridDrawing(grids::GridDrawing);

#[wasm_bindgen]
impl GridDrawing {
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

    /// What each label names, a `GridLabelKind` each
    #[wasm_bindgen(js_name = labelKinds)]
    #[must_use]
    pub fn label_kinds(&self) -> Vec<u8> {
        self.0
            .labels
            .iter()
            .map(|l| GridLabelKind::from(l.kind) as u8)
            .collect()
    }

    /// The step drawn, in the grid's metres (the MGRS grid's 0 when it shows its zones alone)
    #[wasm_bindgen(getter)]
    #[must_use]
    pub fn spacing(&self) -> f64 {
        self.0.spacing
    }
}

fn view(west: f64, south: f64, east: f64, north: f64, metres_per_pixel: f64) -> GridView {
    GridView {
        west,
        south,
        east,
        north,
        metres_per_pixel,
    }
}

/// The MGRS grid's step at so many metres a CSS pixel: 0 far out, where it shows the zones alone (`mgrsGridZones`)
#[wasm_bindgen(js_name = mgrsGridSpacing)]
#[must_use]
pub fn mgrs_grid_spacing(metres_per_pixel: f64) -> f64 {
    grids::mgrs::spacing(metres_per_pixel)
}

/// The MGRS grid far out: the zones and bands of the whole Earth, the same for every view
#[wasm_bindgen(js_name = mgrsGridZones)]
#[must_use]
pub fn mgrs_grid_zones() -> GridDrawing {
    GridDrawing(grids::mgrs::zones())
}

/// The MGRS grid's lines and labels over a view (its bounds in degrees, its metres a CSS pixel: NaN when unknown)
#[wasm_bindgen(js_name = mgrsGridLines)]
#[must_use]
pub fn mgrs_grid_lines(west: f64, south: f64, east: f64, north: f64, metres_per_pixel: f64) -> GridDrawing {
    GridDrawing(grids::mgrs::lines(&view(west, south, east, north, metres_per_pixel)))
}

/// A CRS the page converts: `project(points, inverse)` converts its x, y pairs in place, longitudes and latitudes to
/// the CRS's coordinates, or back when `inverse` (the SDK's `forwardMany` and `inverseMany`); what it throws fails the
/// grid
struct PageConversion(Function);

impl PageConversion {
    fn convert(&self, points: &mut [[f64; 2]], inverse: bool) -> Result<(), JsValue> {
        let flat = points.as_flattened_mut();
        let array = Float64Array::from(&flat[..]);

        self.0.call2(&JsValue::NULL, &array, &JsValue::from_bool(inverse))?;
        array.copy_to(flat);

        Ok(())
    }
}

impl Conversion for PageConversion {
    type Error = JsValue;

    fn forward_many(&self, points: &mut [[f64; 2]]) -> Result<(), JsValue> {
        self.convert(points, false)
    }

    fn inverse_many(&self, points: &mut [[f64; 2]]) -> Result<(), JsValue> {
        self.convert(points, true)
    }
}

/// The CRS a grid is drawn in: a built-in one converted here, or the page's called back
enum GridCrs {
    BuiltIn(Crs),
    Page(PageConversion),
}

/// A grid's failure as JavaScript sees it: the page's conversion's own exception, or an error
fn thrown<E: Into<JsValue>>(error: GridError<E>) -> JsValue {
    match error {
        GridError::Spacing(_) => JsError::new("isard: a grid's spacing must be a positive number").into(),
        GridError::Conversion(e) => e.into(),
    }
}

/// A projected CRS's grid over the map: its area, its footprint, its lines and labels for each view; `free()` once
/// removed
#[wasm_bindgen]
pub struct ProjectedGrid {
    grid: Grid,
    crs: GridCrs,
}

#[wasm_bindgen]
impl ProjectedGrid {
    /// A grid in a built-in CRS (its EPSG code), kept to `extent` (`[west, south, east, north]` in degrees, or none),
    /// every `spacing` of the CRS's units (or fitted to the zoom)
    ///
    /// # Errors
    /// A code not built in; a spacing not positive.
    #[wasm_bindgen(js_name = ofEpsg)]
    pub fn of_epsg(code: u32, extent: Option<Vec<f64>>, spacing: Option<f64>) -> Result<Self, JsValue> {
        let crs = Crs::from_epsg(code).ok_or_else(|| JsError::new(&format!("isard: EPSG:{code} is not built in")))?;
        let grid = Grid::new(&crs, extent_of(extent)?, spacing).map_err(|e| {
            thrown::<JsValue>(match e {
                GridError::Spacing(step) => GridError::Spacing(step),
                GridError::Conversion(never) => match never {},
            })
        })?;

        Ok(Self {
            grid,
            crs: GridCrs::BuiltIn(crs),
        })
    }

    /// A grid in a CRS the page converts (`project(points, inverse)`, see `PageConversion`), kept to `extent`, every
    /// `spacing`
    ///
    /// # Errors
    /// What `project` throws; a spacing not positive.
    #[wasm_bindgen(js_name = ofPage)]
    pub fn of_page(
        #[wasm_bindgen(unchecked_param_type = "(points: Float64Array, inverse: boolean) => void")] project: Function,
        extent: Option<Vec<f64>>,
        spacing: Option<f64>,
    ) -> Result<Self, JsValue> {
        let conversion = PageConversion(project);
        let grid = Grid::new(&conversion, extent_of(extent)?, spacing).map_err(thrown)?;

        Ok(Self {
            grid,
            crs: GridCrs::Page(conversion),
        })
    }

    /// The box of the extent in the CRS, `[xmin, ymin, xmax, ymax]`; undefined without an extent
    #[must_use]
    pub fn area(&self) -> Option<Vec<f64>> {
        self.grid.area().map(Vec::from)
    }

    /// The area's rectangle as longitude and latitude pairs, a closed ring; undefined without an extent
    ///
    /// # Errors
    /// What the page's conversion throws.
    pub fn footprint(&self) -> Result<Option<Vec<f64>>, JsValue> {
        let ring = match &self.crs {
            GridCrs::BuiltIn(crs) => self.grid.footprint(crs).unwrap_or_else(|never| match never {}),
            GridCrs::Page(conversion) => self.grid.footprint(conversion)?,
        };

        Ok(ring.map(|ring| ring.iter().flat_map(DVec2::to_array).collect()))
    }

    /// The grid's lines and labels over a view (its bounds in degrees, its metres a CSS pixel: NaN when unknown)
    ///
    /// # Errors
    /// What the page's conversion throws.
    pub fn lines(
        &self,
        west: f64,
        south: f64,
        east: f64,
        north: f64,
        metres_per_pixel: f64,
    ) -> Result<GridDrawing, JsValue> {
        let view = view(west, south, east, north, metres_per_pixel);
        let drawing = match &self.crs {
            GridCrs::BuiltIn(crs) => self.grid.lines(crs, &view).unwrap_or_else(|never| match never {}),
            GridCrs::Page(conversion) => self.grid.lines(conversion, &view)?,
        };

        Ok(GridDrawing(drawing))
    }
}

/// The page's `extent`, an error for what is not four numbers
fn extent_of(extent: Option<Vec<f64>>) -> Result<Option<[f64; 4]>, JsValue> {
    extent
        .map(|e| {
            <[f64; 4]>::try_from(e)
                .map_err(|_| JsError::new("isard: a grid's extent is [west, south, east, north]").into())
        })
        .transpose()
}
