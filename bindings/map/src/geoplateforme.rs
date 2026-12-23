//! The Géoplateforme's rasters (`isard_layers::xyz::geoplateforme`) for the SDK: the functions declared for
//! `bun run api`, which writes the SDK's (`map/module.api.ts`); `cartography/geoplateforme.ts` makes raster options of
//! them, `cartography/basemap-layers.ts` adds the basemaps

use isard_layers::xyz::geoplateforme::{self, Basemap, HILLSHADE, MatrixSet};
use wasm_bindgen::prelude::*;

/// The tile template of a layer of the Géoplateforme's WMTS in tile matrix set `matrixSet` (`{z}`, `{x}`, `{y}`)
#[cfg_attr(isard_api, api(function, module = "map", internal))]
#[wasm_bindgen(js_name = geoplateformeWmtsTemplate)]
#[must_use]
pub fn wmts_template(layer: &str, format: &str, style: &str, matrix_set: &str) -> String {
    geoplateforme::wmts_template(layer, format, style, matrix_set)
}

/// The tile template of layers of the Géoplateforme's WMS (`{bbox}`, and `{width}`, `{height}` in a `crs` other than
/// EPSG:3857)
#[cfg_attr(isard_api, api(function, module = "map", internal))]
#[wasm_bindgen(js_name = geoplateformeWmsTemplate)]
#[must_use]
pub fn wms_template(layers: &str, format: &str, styles: &str, crs: &str) -> String {
    geoplateforme::wms_template(layers, format, styles, crs)
}

/// The levels of one of the Géoplateforme's tile matrix sets the map knows without its capabilities: the deepest of a
/// Web Mercator set (`PM`, `PM_0_18`), the first and the deepest of a Lambert-93 set of 5 or 10 cm (`2154_10cm_6_20`);
/// none for another, whose grid only its capabilities give
#[cfg_attr(isard_api, api(function, module = "map", internal, returns = "MatrixSetLevels"))]
#[wasm_bindgen(js_name = geoplateformeMatrixSet)]
#[must_use]
pub fn matrix_set(name: &str) -> Vec<f64> {
    // A record crosses as the numbers of its fields: the facade makes the object
    match geoplateforme::matrix_set(name) {
        Some(MatrixSet::Mercator { deepest }) => vec![0.0, f64::from(deepest), 0.0],
        Some(MatrixSet::Lambert93 { first, deepest }) => vec![f64::from(first), f64::from(deepest), 1.0],
        None => Vec::new(),
    }
}

/// The Géoplateforme's Lambert-93 tile matrix set `name` of 5 or 10 cm (`2154_10cm_6_20`), as `addRaster`'s `grid`
/// takes it (`TileMatrixSet`); undefined for another set. Made as a plain object, not through JSON: the map module
/// stays without `serde_json` (`scripts/build/size.ts`)
#[cfg_attr(
    isard_api,
    api(
        function,
        module = "map",
        internal,
        // A record of the services module's file
        returns = "import('../services/services.api.ts').TileMatrixSet | undefined"
    )
)]
#[wasm_bindgen(js_name = geoplateformeGrid)]
#[must_use]
pub fn lambert93_grid(name: &str) -> JsValue {
    let Some(MatrixSet::Lambert93 { first, deepest }) = geoplateforme::matrix_set(name) else {
        return JsValue::UNDEFINED;
    };
    let set = geoplateforme::lambert93_grid(name, first, deepest);
    let pair = |[a, b]: [f64; 2]| js_sys::Array::of2(&a.into(), &b.into());
    let matrices: js_sys::Array = set
        .matrices
        .iter()
        .map(|m| {
            object(&[
                ("id", m.id.as_str().into()),
                ("resolution", m.resolution.into()),
                ("origin", pair(m.origin).into()),
                ("tileWidth", m.tile_width.into()),
                ("tileHeight", m.tile_height.into()),
            ])
        })
        .collect();
    let bounds = set.bounds.map_or(JsValue::UNDEFINED, |b| {
        b.iter().map(|&v| JsValue::from(v)).collect::<js_sys::Array>().into()
    });

    object(&[
        ("crs", set.crs.as_str().into()),
        ("matrices", matrices.into()),
        ("bounds", bounds),
        ("name", name.into()),
    ])
}

/// A plain object of `fields`
fn object(fields: &[(&str, JsValue)]) -> JsValue {
    let object = js_sys::Object::new();

    for (key, value) in fields {
        // A plain object made here: setting a field cannot fail
        let _ = js_sys::Reflect::set(&object, &JsValue::from_str(key), value);
    }

    object.into()
}

/// The levels of a tile matrix set (`geoplateformeMatrixSet`): none known, NaN
#[cfg(isard_api)]
#[api(record, module = "map", internal)]
pub struct MatrixSetLevels {
    /// Its first level
    first: f64,
    /// Its deepest level
    deepest: f64,
    /// 1 for a Lambert-93 set, 0 for Web Mercator
    lambert93: f64,
}

/// The raster basemap of the Géoplateforme `name` (`ign-plan`, `ign-plan-grey`, `ign-ortho`) or its hillshade
/// (`hillshade`)
fn basemap(name: &str) -> Option<Basemap> {
    if name == "hillshade" {
        Some(HILLSHADE)
    } else {
        geoplateforme::basemap(name)
    }
}

/// The tile template of the Géoplateforme's raster basemap `name` (`ign-plan`, `ign-plan-grey`, `ign-ortho`) or of
/// its hillshade (`hillshade`); none for another name
#[cfg_attr(isard_api, api(function, module = "map", internal))]
#[wasm_bindgen(js_name = rasterBasemapTemplate)]
#[must_use]
pub fn raster_basemap_template(name: &str) -> Option<String> {
    basemap(name).map(|basemap| basemap.template())
}

/// How the Géoplateforme's raster basemap `name` (or `hillshade`) is shown: its levels and saturation; NaN for
/// another name
#[cfg_attr(isard_api, api(function, module = "map", internal, returns = "RasterBasemapLook"))]
#[wasm_bindgen(js_name = rasterBasemapLook)]
#[must_use]
pub fn raster_basemap_look(name: &str) -> Vec<f64> {
    basemap(name).map_or_else(Vec::new, |basemap| {
        vec![
            f64::from(basemap.min_zoom),
            f64::from(basemap.max_zoom),
            f64::from(basemap.saturation),
        ]
    })
}

/// How a raster basemap is shown (`rasterBasemapLook`)
#[cfg(isard_api)]
#[api(record, module = "map", internal)]
pub struct RasterBasemapLook {
    /// Its first level
    min_zoom: f64,
    /// Its deepest level
    max_zoom: f64,
    /// Its saturation (0 grey, 1 as served)
    saturation: f64,
}
