//! The SDK's coordinate reference systems, declared for `bun run api`, which writes their TypeScript
//! (`geodesy/geodesy.api.ts`): the class `Crs` (a point at a time, its two numbers left in `out` with no allocation,
//! or an array of points converted in place, one call for all of them), the CRSs' names (built in, or registered by
//! the application), the projections made from their parameters.

use glam::DVec2;
use isard_geodesy::crs::{
    self as geo, CrsParameters, NameKey, Named, Registry, epsg_code as code_of, grid_north_of as numeric_grid_north,
};
use isard_geodesy::projection::Ellipsoid;
use js_sys::{Array, Float64Array, Function, Reflect};
use std::cell::RefCell;
use std::sync::atomic::{AtomicU64, Ordering};
use wasm_bindgen::prelude::*;

/// The two numbers of the last point converted (their bits), read by the page in the module's memory
static OUT: [AtomicU64; 2] = [AtomicU64::new(0), AtomicU64::new(0)];

/// Where `Crs::forward` and `inverse` leave their two numbers (f64), in the module's memory
#[wasm_bindgen]
#[must_use]
pub fn out() -> *const f64 {
    OUT.as_ptr().cast()
}

fn write(p: DVec2) {
    OUT[0].store(p.x.to_bits(), Ordering::Relaxed);
    OUT[1].store(p.y.to_bits(), Ordering::Relaxed);
}

/// The EPSG code of a CRS name: `EPSG:2154`, `urn:ogc:def:crs:EPSG::2154`, `urn:ogc:def:crs:EPSG:6.3:2154`,
/// `http://www.opengis.net/def/crs/EPSG/0/2154`; `CRS:84`, `OGC:CRS84` and the IGN's `IGNF:WGS84G` are 4326, its
/// `IGNF:LAMB93` 2154, the old names of Web Mercator 3857. Undefined for another name
#[cfg_attr(isard_api, api(function, module = "geodesy"))]
#[wasm_bindgen(js_name = epsgCode)]
#[must_use]
pub fn epsg_code(name: &str) -> Option<u32> {
    code_of(name)
}

/// A coordinate reference system isard computes (its doc, the SDK's, on its `impl` block). `GeodesyCrs` in
/// JavaScript, so that the SDK's class of the same name, which holds it, is the only `Crs` there
#[wasm_bindgen(js_name = GeodesyCrs)]
pub struct Crs {
    crs: geo::Crs,
}

/// A coordinate reference system isard computes: longitudes and latitudes (degrees) to its coordinates (x east, y
/// north, metres) and back, exact to a micrometre against PROJ. Built in (`getCrs('EPSG:2154')`), read from a proj4
/// definition (`registerCrs`), made from a projection's parameters (`lambertConformalConic`…) or from a `.prj`
/// (`crsOfWkt`)
#[cfg_attr(
    isard_api,
    api(
        class,
        module = "geodesy",
        js_class = "GeodesyCrs",
        like = "ApplicationCrs",
        like_doc = "A CRS the application computes itself, such as a converter of proj4js (`proj4('EPSG:27572')`): its point conversions"
    )
)]
#[wasm_bindgen(js_class = GeodesyCrs)]
impl Crs {
    /// A longitude and latitude (degrees) to the CRS's coordinates
    #[cfg_attr(isard_api, api(out = 2))]
    pub fn forward(&self, lon: f64, lat: f64) {
        write(self.crs.forward(lon, lat));
    }

    /// The CRS's coordinates to a longitude and latitude (degrees)
    #[cfg_attr(isard_api, api(out = 2))]
    pub fn inverse(&self, x: f64, y: f64) {
        write(self.crs.inverse(DVec2::new(x, y)));
    }

    /// Points (x, y pairs, or `stride` numbers each, the rest left alone: a height) converted in place: longitudes and
    /// latitudes to the CRS's coordinates, one call for all of them
    #[cfg_attr(isard_api, api(many = "forward", unless = "is_geographic"))]
    #[wasm_bindgen(js_name = forwardMany)]
    pub fn forward_many(&self, points: &mut [f64], stride: usize) {
        if stride == 2 {
            self.crs.forward_many(points.as_chunks_mut::<2>().0);
        } else {
            self.crs.forward_strided(points, stride);
        }
    }

    /// Points converted in place: the CRS's coordinates to longitudes and latitudes (`forwardMany`'s inverse)
    #[cfg_attr(isard_api, api(many = "inverse", unless = "is_geographic"))]
    #[wasm_bindgen(js_name = inverseMany)]
    pub fn inverse_many(&self, points: &mut [f64], stride: usize) {
        if stride == 2 {
            self.crs.inverse_many(points.as_chunks_mut::<2>().0);
        } else {
            self.crs.inverse_strided(points, stride);
        }
    }

    /// The bearing (degrees, clockwise from true north) at which the CRS's grid north points up at a longitude and
    /// latitude: its meridians' convergence there (Lambert-93: 0 on the 3° E meridian, some -5.4° at Brest and 3.4° at
    /// Strasbourg), as PROJ gives it (`tests/fixtures/crs.json`) and the command line turns panoramas by
    /// (`isard attitudes`)
    #[cfg_attr(isard_api, api(application = "gridNorthOf"))]
    #[wasm_bindgen(js_name = gridNorth)]
    #[must_use]
    pub fn grid_north(&self, lon: f64, lat: f64) -> f64 {
        self.crs.convergence(lon, lat).to_degrees()
    }

    /// Whether it is longitudes and latitudes themselves (its conversions change nothing)
    #[wasm_bindgen(js_name = isGeographic)]
    #[must_use]
    pub fn is_geographic(&self) -> bool {
        self.crs.is_geographic()
    }
}

impl From<geo::Crs> for Crs {
    fn from(crs: geo::Crs) -> Self {
        Self { crs }
    }
}

/// The CRSs the page (or a worker) names: the registry, the objects of those the application computes, the proj4
/// definitions registered as their parameters (what the workers are sent)
#[derive(Default)]
struct Names {
    registry: Registry,
    applications: Vec<(NameKey, JsValue)>,
    /// The names registered by a proj4 definition, in their order
    definitions: Vec<String>,
    /// Their parameters, `CrsParameters::NUMBERS` numbers each
    parameters: Vec<f64>,
}

thread_local! {
    static NAMES: RefCell<Names> = RefCell::default();
}

/// The CRS of a name, registered or built in (`'EPSG:2154'`, `'urn:ogc:def:crs:EPSG::2154'`, `'CRS:84'`…): a `Crs`,
/// or the object the application registered
///
/// # Errors
/// For an unknown name, saying how to register it
#[cfg_attr(isard_api, api(function, module = "geodesy", lookup))]
#[wasm_bindgen(js_name = getCrs)]
pub fn get_crs(name: &str) -> Result<JsValue, JsError> {
    NAMES.with_borrow(|names| match names.registry.get(name) {
        Some(Named::Crs(crs)) => Ok(Crs::from(crs).into()),
        Some(Named::Application) => {
            let key = Registry::key(name);

            Ok(names
                .applications
                .iter()
                .find(|(k, _)| *k == key)
                .map(|(_, object)| object.clone())
                .unwrap_or_default())
        }
        None => Err(JsError::new(
            &[
                "isard: unknown CRS ",
                name,
                ": registerCrs('",
                name,
                "', proj4('",
                name,
                "')) names it",
            ]
            .concat(),
        )),
    })
}

/// Names a CRS for every place that takes one (the `crs` of a tile grid, the `crs` member of GeoJSON, `reproject`),
/// over a built-in one of that name: a proj4 definition (`registerCrs('EPSG:27572', '+proj=lcc …')`, read by isard
/// and sent to the workers: Lambert Conformal Conic, Transverse Mercator, UTM, polar stereographic, longitudes and
/// latitudes, Web Mercator, on WGS 84's datum, in metres), a `Crs`, or an object the application computes with
/// (`proj4('EPSG:27572')`, kept by the page)
///
/// A definition is read by the texts module (`readProj4`, compiled at its first use), which hands this function its
/// parameters (a `Float64Array`): this module reads no text.
///
/// # Errors
/// For a proj4 definition isard cannot read, saying why
#[cfg_attr(isard_api, api(function, module = "geodesy", registers))]
#[wasm_bindgen(js_name = registerCrs)]
pub fn register_crs(
    name: &str,
    #[cfg_attr(isard_api, api(ts = "string | Crs | ApplicationCrs", read = "readProj4"))] definition: JsValue,
) -> Result<(), JsError> {
    if let Some(parameters) = definition.dyn_ref::<Float64Array>() {
        return register_parameters(name, &parameters.to_vec());
    }

    NAMES.with_borrow_mut(|names| {
        let key = Registry::key(name);

        names.registry.register(name, Named::Application);
        names.applications.retain(|(k, _)| *k != key);
        names.applications.push((key, definition));
    });

    Ok(())
}

/// Names the CRS of a proj4 definition's parameters (`CrsParameters::numbers`), and keeps them for the workers
fn register_parameters(name: &str, numbers: &[f64]) -> Result<(), JsError> {
    let numbers = numbers.get(..CrsParameters::NUMBERS).unwrap_or_default();
    let parameters = CrsParameters::from_numbers(numbers);
    let Some(crs) = parameters.and_then(CrsParameters::crs) else {
        let why = match parameters {
            Some(CrsParameters::Epsg(code)) => ["EPSG:", &code.to_string(), " is not built in"].concat(),
            _ => "not a CRS's parameters".to_owned(),
        };

        return Err(JsError::new(&["isard: ", name, ": ", &why].concat()));
    };

    NAMES.with_borrow_mut(|names| {
        let key = Registry::key(name);

        names.registry.register(name, Named::Crs(crs));
        names.applications.retain(|(k, _)| *k != key);
        names.definitions.push(name.to_owned());
        names.parameters.extend_from_slice(numbers);
    });

    Ok(())
}

/// The CRSs the page registered by a proj4 definition, registered in a worker in turn: their names, and their
/// parameters one after the other (`crsDefinitionParameters`)
///
/// # Errors
/// For parameters of no CRS
#[cfg_attr(isard_api, api(function, module = "geodesy", registers))]
#[wasm_bindgen(js_name = registerCrsDefinitions)]
pub fn register_crs_definitions(names: Vec<String>, parameters: &[f64]) -> Result<(), JsError> {
    names
        .into_iter()
        .zip(parameters.as_chunks::<{ CrsParameters::NUMBERS }>().0)
        .try_for_each(|(name, numbers)| register_parameters(&name, numbers))
}

/// The names registered by a proj4 definition, in their order, past the first `from`: what the workers are sent
#[wasm_bindgen(js_name = crsDefinitionNames)]
#[must_use]
pub fn crs_definition_names(from: usize) -> Vec<String> {
    NAMES.with_borrow(|names| names.definitions.get(from..).unwrap_or_default().to_vec())
}

/// The parameters of those names, `crsDefinitionNames`' order, past the first `from` names
#[wasm_bindgen(js_name = crsDefinitionParameters)]
#[must_use]
pub fn crs_definition_parameters(from: usize) -> Vec<f64> {
    NAMES.with_borrow(|names| {
        names
            .parameters
            .get(from * CrsParameters::NUMBERS..)
            .unwrap_or_default()
            .to_vec()
    })
}

/// How many names were registered by a proj4 definition: whether one was since the workers were sent them
#[wasm_bindgen(js_name = crsDefinitionCount)]
#[must_use]
pub fn crs_definition_count() -> usize {
    NAMES.with_borrow(|names| names.definitions.len())
}

/// Whether a CRS name is known: registered, or built in
#[cfg_attr(isard_api, api(function, module = "geodesy"))]
#[wasm_bindgen(js_name = isKnownCrs)]
#[must_use]
pub fn is_known_crs(name: &str) -> bool {
    NAMES.with_borrow(|names| names.registry.get(name).is_some())
}

/// Whether a CRS name is built in and not registered (its EPSG code is the CRS)
#[cfg_attr(isard_api, api(function, module = "geodesy"))]
#[wasm_bindgen(js_name = isBuiltInCrs)]
#[must_use]
pub fn is_built_in_crs(name: &str) -> bool {
    NAMES.with_borrow(|names| names.registry.built_in(name).is_some())
}

/// Whether isard computes a CRS name, built in or registered by a proj4 definition, and not the application: the
/// workers know it too
#[cfg_attr(isard_api, api(function, module = "geodesy"))]
#[wasm_bindgen(js_name = isComputedCrs)]
#[must_use]
pub fn is_computed_crs(name: &str) -> bool {
    NAMES.with_borrow(|names| matches!(names.registry.get(name), Some(Named::Crs(_))))
}

/// Whether a CRS name is longitudes and latitudes (needs no reprojection): built in and not registered
#[cfg_attr(isard_api, api(function, module = "geodesy"))]
#[wasm_bindgen(js_name = isGeographic)]
#[must_use]
pub fn is_geographic(name: &str) -> bool {
    NAMES.with_borrow(|names| names.registry.is_geographic(name))
}

/// Where a built-in CRS is meant to be used, as the EPSG registry gives it: `[west, south, east, north]` in degrees
/// (Lambert-93's: mainland France and Corsica). Undefined for a CRS without one, or a registered one
#[cfg_attr(isard_api, api(function, module = "geodesy"))]
#[wasm_bindgen(js_name = areaOfUse)]
#[must_use]
pub fn area_of_use(name: &str) -> Option<Vec<f64>> {
    NAMES.with_borrow(|names| names.registry.area_of_use(name).map(Vec::from))
}

/// The grid north of a CRS the application computes (`Crs.gridNorth` for one isard computes), from its `forward` and
/// `inverse` (`isard_geodesy::crs::grid_north_of`, within some 1e-5 degree)
///
/// # Errors
/// What its `forward` or `inverse` threw
#[cfg_attr(isard_api, api(function, module = "geodesy"))]
#[wasm_bindgen(js_name = gridNorthOf)]
pub fn grid_north_of(
    #[cfg_attr(isard_api, api(ts = "ApplicationCrs"))] crs: &JsValue,
    lon: f64,
    lat: f64,
) -> Result<f64, JsValue> {
    let thrown = RefCell::new(None);
    let call = |name: &str, p: DVec2| {
        let result = Reflect::get(crs, &name.into())
            .and_then(JsCast::dyn_into::<Function>)
            .and_then(|f| f.call1(crs, &Array::of2(&p.x.into(), &p.y.into())));
        let number = |out: &JsValue, i| {
            Reflect::get_u32(out, i)
                .ok()
                .and_then(|v| v.as_f64())
                .unwrap_or(f64::NAN)
        };

        match result {
            Ok(out) => DVec2::new(number(&out, 0), number(&out, 1)),
            Err(error) => {
                thrown.borrow_mut().get_or_insert(error);
                DVec2::NAN
            }
        }
    };
    let bearing = numeric_grid_north(|p| call("forward", p), |p| call("inverse", p), lon, lat);

    thrown.into_inner().map_or(Ok(bearing), Err)
}

/// The CRS of a projection's parameters (a projection always makes one)
fn projected(parameters: CrsParameters) -> Crs {
    parameters.crs().unwrap_or(geo::Crs::Geographic).into()
}

/// Lambert Conformal Conic with two standard parallels, or one where they are equal (EPSG method 9802), angles in
/// degrees, on an ellipsoid of semi-major axis `a` (metres) and flattening `f` (default GRS80): the projection of
/// Lambert-93 and of the CC zones, and of many national grids
#[cfg_attr(
    isard_api,
    api(
        function,
        module = "geodesy",
        takes = "LambertConformalConicParameters",
        default = "a = 6378137, f = 1 / 298.257222101"
    )
)]
#[wasm_bindgen(js_name = lambertConformalConic)]
#[must_use]
#[expect(
    clippy::too_many_arguments,
    reason = "the projection's parameters, one object in TypeScript"
)]
pub fn lambert_conformal_conic(a: f64, f: f64, lat0: f64, lon0: f64, lat1: f64, lat2: f64, x0: f64, y0: f64) -> Crs {
    projected(CrsParameters::Conic {
        ellipsoid: Ellipsoid::new(a, f),
        origin: (lat0, lon0),
        parallels: (lat1, lat2),
        false_origin: (x0, y0),
    })
}

/// What `lambertConformalConic` takes
#[cfg(isard_api)]
#[api(record, module = "geodesy", input)]
pub struct LambertConformalConicParameters {
    /// The ellipsoid's semi-major axis (metres; default GRS80's)
    a: Option<f64>,
    /// The ellipsoid's flattening (default GRS80's)
    f: Option<f64>,
    /// The latitude and longitude of origin
    lat0: f64,
    lon0: f64,
    /// The standard parallels
    lat1: f64,
    lat2: f64,
    /// The false easting and northing
    x0: f64,
    y0: f64,
}

/// Polar stereographic, angles in degrees, on an ellipsoid of semi-major axis `a` and flattening `f` (default WGS
/// 84): of a standard parallel `latTs` (its scale true there; EPSG method 9829, variant B: NSIDC's north, the Arctic's,
/// the Antarctic's grids), or of a scale `k0` at the pole (9810, variant A: the Universal Polar Stereographic's).
/// North of the pole of `north`, x east along the meridian 90° east of `lon0`, y north along the one 180° from it
/// (south: along `lon0`)
#[cfg_attr(
    isard_api,
    api(
        function,
        module = "geodesy",
        takes = "PolarStereographicParameters",
        default = "a = 6378137, f = 1 / 298.257223563, k0 = 1"
    )
)]
#[wasm_bindgen(js_name = polarStereographic)]
#[must_use]
#[expect(
    clippy::too_many_arguments,
    reason = "the projection's parameters, one object in TypeScript"
)]
pub fn polar_stereographic(a: f64, f: f64, north: bool, lat_ts: f64, k0: f64, lon0: f64, x0: f64, y0: f64) -> Crs {
    projected(CrsParameters::Polar {
        ellipsoid: Ellipsoid::new(a, f),
        north,
        lat_ts,
        k0,
        lon0,
        false_origin: (x0, y0),
    })
}

/// What `polarStereographic` takes
#[cfg(isard_api)]
#[api(record, module = "geodesy", input)]
pub struct PolarStereographicParameters {
    /// The ellipsoid's semi-major axis (metres; default WGS 84's)
    a: Option<f64>,
    /// The ellipsoid's flattening (default WGS 84's)
    f: Option<f64>,
    /// North or south pole
    north: bool,
    /// The standard parallel (variant B), else `k0`
    lat_ts: Option<f64>,
    /// The scale at the pole (variant A; default 1)
    k0: Option<f64>,
    /// The longitude of origin
    lon0: f64,
    /// The false easting and northing
    x0: f64,
    y0: f64,
}

/// Transverse Mercator (EPSG method 9807) by Krüger's series to the sixth order (Karney, 2011), angles in degrees, on
/// an ellipsoid of semi-major axis `a` and flattening `f` (default GRS80): exact to the tenth of a millimetre within
/// 4000 km of the central meridian. The projection of the UTM zones
#[cfg_attr(
    isard_api,
    api(
        function,
        module = "geodesy",
        takes = "TransverseMercatorParameters",
        default = "a = 6378137, f = 1 / 298.257222101"
    )
)]
#[wasm_bindgen(js_name = transverseMercator)]
#[must_use]
pub fn transverse_mercator(a: f64, f: f64, lon0: f64, k0: f64, x0: f64, y0: f64) -> Crs {
    projected(CrsParameters::Transverse {
        ellipsoid: Ellipsoid::new(a, f),
        lon0,
        k0,
        false_origin: (x0, y0),
    })
}

/// What `transverseMercator` takes
#[cfg(isard_api)]
#[api(record, module = "geodesy", input)]
pub struct TransverseMercatorParameters {
    /// The ellipsoid's semi-major axis (metres; default GRS80's)
    a: Option<f64>,
    /// The ellipsoid's flattening (default GRS80's)
    f: Option<f64>,
    /// The central meridian
    lon0: f64,
    /// The scale on the central meridian
    k0: f64,
    /// The false easting and northing
    x0: f64,
    y0: f64,
}
