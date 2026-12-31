//! How the engine draws and loads: the background, the projection, the body and its sky, the headers of the requests.

use crate::engine::Engine;
#[cfg(target_arch = "wasm32")]
use crate::js::setting_json;
use crate::layer::Loading;
#[cfg(target_arch = "wasm32")]
use isard_layers::backdrop::Atmosphere;
#[cfg(target_arch = "wasm32")]
use isard_layers::backdrop::settings::CelestialBody;
use isard_layers::layered_map::view::Swipe;
#[cfg(target_arch = "wasm32")]
use isard_system::web::rules;
use wasm_bindgen::prelude::*;

#[wasm_bindgen]
impl Engine {
    /// Color the canvas is cleared to (RGB 0-1), where neither ground nor sky is drawn
    #[wasm_bindgen(js_name = setBackground)]
    pub fn set_background(&mut self, r: f32, g: f32, b: f32) {
        self.background = [r, g, b];
    }

    /// The projection: the globe (`globe`), or a flat view, in a projected CRS by its EPSG code (`plane`,
    /// `Projection::from_epsg`: Lambert-93, the CC zones, the UTM zones), Web Mercator's for none or another code
    #[wasm_bindgen(js_name = setProjection)]
    pub fn set_projection(&mut self, globe: bool, plane: Option<u32>) {
        self.map_view.layered.map.nav.camera.globe = globe;
        self.map_view.layered.map.nav.camera.plane = plane.and_then(isard_geodesy::projection::Projection::from_epsg);
    }

    /// Seen through parallel rays (an orthographic projection) on the plane, at the scale the perspective has at the
    /// center; the perspective on the globe
    #[wasm_bindgen(js_name = setOrthographic)]
    pub fn set_orthographic(&mut self, orthographic: bool) {
        self.map_view.layered.map.nav.camera.orthographic = orthographic;
    }

    /// How tiles load and show: `true`, immediately (everything visible loads, no fade, the default); `false`,
    /// smoothly (levels skipped during flights, off-center tiles waiting while the camera moves, fade-in)
    #[wasm_bindgen(js_name = setImmediateLoading)]
    pub fn set_immediate_loading(&mut self, immediate: bool) {
        self.map_view.layered.map.loading = if immediate { Loading::IMMEDIATE } else { Loading::SMOOTH };
    }

    /// Space behind the globe (stars, atmosphere halo), in the globe projection
    #[wasm_bindgen(js_name = setSky)]
    pub fn set_sky(&mut self, enabled: bool) {
        self.map_view.backdrop.enabled = enabled;
    }

    /// Color of the globe under the tiles (polar caps)
    #[wasm_bindgen(js_name = setGlobeColor)]
    pub fn set_globe_color(&mut self, r: f32, g: f32, b: f32) {
        self.map_view.backdrop.color = [r, g, b];
    }

    /// Shows `layers` left of `x` (CSS pixels from the left of the canvas; right of it if `right`), `others` on the
    /// other side only; `x` not a number, or no layer: no swipe
    #[wasm_bindgen(js_name = setSwipe)]
    pub fn set_swipe(&mut self, x: f64, right: bool, layers: &[u32], others: &[u32]) {
        self.map_view.swipe = (x.is_finite() && !(layers.is_empty() && others.is_empty())).then(|| Swipe {
            x,
            right,
            layers: layers.to_vec(),
            others: others.to_vec(),
        });
        (self.map_view.redraw)();
    }
}

/// The web adapter's exports: the settings given as the page's objects, the rules of the browser's requests
#[cfg(target_arch = "wasm32")]
#[wasm_bindgen]
impl Engine {
    /// The body the map is drawn on (`CelestialBody`: a name, or its radius with the rest): its size, its halo and the
    /// color of its globe; undefined or null for the Earth
    ///
    /// # Errors
    ///
    /// Throws (to JavaScript) when `body` is not a body, the map left on its own
    #[wasm_bindgen(js_name = setBody)]
    pub fn set_body(
        &mut self,
        #[wasm_bindgen(unchecked_param_type = "CelestialBody | undefined")] body: &JsValue,
    ) -> Result<(), crate::host::Error> {
        let json = setting_json(body).unwrap_or_else(|| "\"earth\"".to_owned());
        let CelestialBody { body, halo, color } = CelestialBody::from_json(&json)?;

        self.map_view.layered.map.nav.camera.body = body;
        self.map_view.backdrop.halo = halo;
        self.map_view.backdrop.color = color;

        Ok(())
    }

    /// Sky over the plane (`MapLibre`'s `setSky`, `AtmosphereOptions`); undefined or null for none (the background
    /// color shows)
    ///
    /// # Errors
    ///
    /// Throws (to JavaScript) when `options` is not an atmosphere
    #[wasm_bindgen(js_name = setAtmosphere)]
    pub fn set_atmosphere(
        &mut self,
        #[wasm_bindgen(unchecked_param_type = "AtmosphereOptions | undefined")] options: &JsValue,
    ) -> Result<(), crate::host::Error> {
        self.map_view.backdrop.atmosphere = setting_json(options)
            .map(|json| Atmosphere::from_json(&json))
            .transpose()?;

        Ok(())
    }

    /// The headers added to the engine's requests by URL prefix (`setRequestHeaders`, the same for every map of the
    /// page): `prefixes[i]` with `counts[i]` name and value pairs, in order, flattened into `pairs`
    #[wasm_bindgen(js_name = setRequestHeaders)]
    pub fn set_request_headers(&self, prefixes: Vec<String>, counts: Vec<u32>, pairs: Vec<String>) {
        rules::set_request_headers(prefixes, counts, pairs);
    }

    /// `check(url)`: false where a request may not go (`setAllowedOrigins`); none for any
    #[wasm_bindgen(js_name = setUrlCheck)]
    pub fn set_url_check(&self, check: Option<js_sys::Function>) {
        rules::set_url_check(check);
    }

    /// `reader(url, priority, signal, cog)` (`cog`: how a COG's values are read): the bytes of a raster tile of a file
    /// (`pmtiles://<file>/{z}/{x}/{y}`, `mbtiles://…`, a `GeoPackage`'s `gpkg://<file>/<table>/{z}/{x}/{y}`), a promise
    /// of a `Uint8Array`, undefined where the file has none: the page's archives module, its `GeoPackage`s. This map's:
    /// a COG's tiles are read by its own workers. Given before its layers and its relief, which take it as they are made
    #[wasm_bindgen(js_name = setArchiveReader)]
    pub fn set_archive_reader(&mut self, reader: Option<js_sys::Function>) {
        self.decoders.files = reader;
    }
}
