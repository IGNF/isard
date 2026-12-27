//! The geodesy's export: the geoid (`isard_geodesy::geoid`). The projections and the reference systems are read by the
//! page's geodesy module (`bindings/geodesy`)

use crate::engine::Engine;
use wasm_bindgen::prelude::*;

#[wasm_bindgen]
impl Engine {
    /// Height of the French geoid above the ellipsoid at a position (metres; 0 away from France): what raises
    /// the altitudes (NGF-IGN69) of a source onto the IGN relief
    #[must_use]
    #[wasm_bindgen(js_name = geoidHeight)]
    pub fn geoid_height(&self, lon: f64, lat: f64) -> f64 {
        isard_geodesy::geoid::height(lon, lat)
    }
}
