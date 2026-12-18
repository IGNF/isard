//! The reprojection module (`isard_reprojection_bg.wasm`): the map zooms a grid of another CRS spans, for the page
//! (`isard_layers::xyz::reprojection`): those of a vector tileset in another tile matrix set
//! (`packages/typescript/src/cartography/ogcapi.ts`). Every raster of another grid is planned by the engine
//! (`isard_engine::raster::Grid`). Embedded in the package and compiled with the first such grid
//! (`packages/typescript/src/cartography/grid.ts`), so that a map without one never pays for it; the points projected
//! by the page's geodesy module (`forward`, `inverse`: a batch of points converted in place).

use isard_layers::xyz::reprojection::{Matrix, Reprojection, SourceCrs};
use js_sys::{Float64Array, Function};
use wasm_bindgen::prelude::*;

/// Numbers given for each matrix: resolution, its height, origin x and y, tile width and height, matrix width and
/// height (infinite: unbounded), limits (first column, first row, last column, last row; NaN: none)
const MATRIX_NUMBERS: usize = 12;

/// The page's CRS: its batch conversions, the first exception they threw kept to be thrown again
struct PageCrs<'a> {
    forward: &'a Function,
    inverse: Option<&'a Function>,
    error: Option<JsValue>,
}

impl PageCrs<'_> {
    fn convert(function: Option<&Function>, error: &mut Option<JsValue>, points: &mut [f64]) {
        let Some(function) = function else {
            points.fill(f64::NAN);
            return;
        };
        let array = Float64Array::from(&*points);

        match function.call1(&JsValue::NULL, &array) {
            Ok(_) => array.copy_to(points),
            Err(thrown) => {
                points.fill(f64::NAN);
                error.get_or_insert(thrown);
            }
        }
    }

    /// The planning's result, or what a conversion threw
    fn checked<T>(self, result: T) -> Result<T, JsValue> {
        self.error.map_or(Ok(result), Err)
    }
}

impl SourceCrs for PageCrs<'_> {
    fn forward_points(&mut self, points: &mut [f64]) {
        Self::convert(Some(self.forward), &mut self.error, points);
    }

    fn inverse_points(&mut self, points: &mut [f64]) {
        Self::convert(self.inverse, &mut self.error, points);
    }
}

/// A source's grid, its levels against the map's
#[wasm_bindgen]
pub struct TileReprojection {
    grid: Reprojection,
}

#[wasm_bindgen]
impl TileReprojection {
    /// The grid of matrices `ids` (what replaces `{z}`) and their `numbers` (`MATRIX_NUMBERS` each), over `bounds`
    /// (west, south, east, north; none: everywhere), its CRS's `forward`
    ///
    /// # Errors
    /// What the page's `forward` threw, thrown again.
    #[wasm_bindgen(constructor)]
    pub fn new(
        ids: Vec<String>,
        numbers: &[f64],
        bounds: Option<Box<[f64]>>,
        forward: &Function,
    ) -> Result<TileReprojection, JsValue> {
        let matrices = ids
            .into_iter()
            .zip(numbers.as_chunks::<MATRIX_NUMBERS>().0)
            .map(|(id, n)| Matrix {
                id,
                resolution: n[0],
                resolution_y: n[1],
                origin: [n[2], n[3]],
                tile_width: n[4],
                tile_height: n[5],
                matrix_width: n[6],
                matrix_height: n[7],
                limits: (!n[8].is_nan()).then(|| [n[8], n[9], n[10], n[11]]),
            })
            .collect();
        let bounds = bounds.and_then(|b| <[f64; 4]>::try_from(&*b).ok());
        let mut crs = PageCrs {
            forward,
            inverse: None,
            error: None,
        };
        let grid = Reprojection::new(matrices, bounds, &mut crs);

        crs.checked(Self { grid })
    }

    /// The map zooms the grid spans: smallest, largest
    ///
    /// # Errors
    /// What the page's `forward` or `inverse` threw, thrown again.
    pub fn zooms(&self, forward: &Function, inverse: &Function) -> Result<Box<[u8]>, JsValue> {
        let mut crs = PageCrs {
            forward,
            inverse: Some(inverse),
            error: None,
        };
        let (min, max) = self.grid.zooms(&mut crs);

        crs.checked(Box::new([min, max]))
    }
}
