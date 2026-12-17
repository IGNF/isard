//! The reprojection module (`isard_reprojection_bg.wasm`): a raster in another grid planned for the page
//! (`isard_layers::xyz::reprojection`). Embedded in the package and compiled with the first raster of another grid
//! (`packages/typescript/src/cartography/grid.ts`), so that a map without one never pays for it. `cartography/grid.ts`
//! asks the plan of each Web Mercator tile and polar cap its loader draws, the points of the plan projected by the
//! page's geodesy module (`forward`, `inverse`: a batch of points converted in place), which holds the CRSs the
//! application registered or computes itself. Until the engine plans the tiles it wants itself (slice 13.3).

use isard_layers::xyz::reprojection::{CELLS, Matrix, Plan, Reprojection, SourceCrs, equirectangular};
use js_sys::{Array, Float32Array, Float64Array, Function, Object, Reflect};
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

/// A source's grid ready to plan Web Mercator tiles and polar caps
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

    /// Tiles in longitudes and latitudes, levels `min` to `max` (`isard_layers::xyz::reprojection::equirectangular`),
    /// EPSG:4326's `forward`
    ///
    /// # Errors
    /// What the page's `forward` threw, thrown again.
    pub fn equirectangular(min: u8, max: u8, forward: &Function) -> Result<TileReprojection, JsValue> {
        let mut crs = PageCrs {
            forward,
            inverse: None,
            error: None,
        };
        let grid = Reprojection::new(equirectangular(min, max), None, &mut crs);

        crs.checked(Self { grid })
    }

    /// Whether the source reaches past Web Mercator's tiles towards a pole: its polar caps are drawn
    #[wasm_bindgen(js_name = hasCaps)]
    #[must_use]
    pub fn has_caps(&self) -> bool {
        self.grid.reaches_cap(true) || self.grid.reaches_cap(false)
    }

    /// The plan of Web Mercator tile `z/x/y` (`size` pixels a side) from a source of URL `template` (a `Job` of
    /// `cartography/resample.ts`, its sources' `id`, `col`, `row` added); undefined where the source has nothing
    ///
    /// # Errors
    /// What the page's `forward` threw, thrown again.
    #[wasm_bindgen(js_name = planTile)]
    pub fn plan_tile(
        &self,
        template: &str,
        z: u8,
        x: u32,
        y: u32,
        size: f64,
        forward: &Function,
    ) -> Result<JsValue, JsValue> {
        let mut crs = PageCrs {
            forward,
            inverse: None,
            error: None,
        };
        let plan = self.grid.plan_tile(template, (z, x, y), size, &mut crs);

        crs.checked(plan.map_or(JsValue::UNDEFINED, |plan| self.job(&plan)))
    }

    /// The plan of a polar cap's image (`pole` 0 the north, 1 the south; `size` pixels a side), as `planTile`'s
    ///
    /// # Errors
    /// What the page's `forward` threw, thrown again.
    #[wasm_bindgen(js_name = planCap)]
    pub fn plan_cap(&self, template: &str, pole: u8, size: f64, forward: &Function) -> Result<JsValue, JsValue> {
        let mut crs = PageCrs {
            forward,
            inverse: None,
            error: None,
        };
        let plan = self.grid.plan_cap(template, pole == 0, size, &mut crs);

        crs.checked(plan.map_or(JsValue::UNDEFINED, |plan| self.job(&plan)))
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

    /// A plan as the page's drawing takes it (`Job`)
    fn job(&self, plan: &Plan) -> JsValue {
        let job = Object::new();
        let sources: Array = plan
            .sources
            .iter()
            .map(|s| {
                let source = Object::new();
                let id = s.matrix.and_then(|m| self.grid.matrices.get(m)).map(|m| m.id.as_str());

                set(&source, "url", &s.url.as_str().into());
                set(&source, "x", &s.x.into());
                set(&source, "y", &s.y.into());
                set(&source, "w", &s.w.into());
                set(&source, "h", &s.h.into());
                set(&source, "id", &id.map_or(JsValue::UNDEFINED, Into::into));
                set(&source, "col", &(s.col as f64).into());
                set(&source, "row", &(s.row as f64).into());
                JsValue::from(source)
            })
            .collect();

        set(&job, "size", &plan.size.into());
        set(&job, "width", &plan.width.into());
        set(&job, "height", &plan.height.into());
        set(&job, "n", &(CELLS as f64).into());
        set(&job, "mesh", &Float32Array::from(plan.mesh.as_slice()).into());
        set(&job, "sources", &sources.into());

        job.into()
    }
}

/// A field of an object made here (a plain object: setting it cannot fail)
fn set(object: &Object, key: &str, value: &JsValue) {
    let _ = Reflect::set(object, &key.into(), value);
}
