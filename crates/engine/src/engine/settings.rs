//! How the engine draws and loads: the background, the projection, the body and its sky, the relief, the swipe and
//! the headers of the requests.

use super::{Engine, Swipe};
use crate::js;
use crate::layer::Loading;
use crate::render::backdrop::sky::{self, Atmosphere};
use crate::render::raster::{RasterOptions, RasterSource, terrain_geoid, terrain_levels};
use wasm_bindgen::prelude::*;

#[wasm_bindgen]
impl Engine {
    /// Color the canvas is cleared to (RGB 0-1), where neither ground nor sky is drawn
    #[wasm_bindgen(js_name = setBackground)]
    pub fn set_background(&mut self, r: f32, g: f32, b: f32) {
        self.background = [r, g, b];
    }

    /// Globe (true) or Web Mercator (false)
    #[wasm_bindgen(js_name = setGlobe)]
    pub fn set_globe(&mut self, globe: bool) {
        self.camera.globe = globe;
    }

    /// How tiles load and show: `true`, immediately (everything visible loads, no fade, the default); `false`,
    /// smoothly (levels skipped during flights, off-center tiles waiting while the camera moves, fade-in)
    #[wasm_bindgen(js_name = setImmediateLoading)]
    pub fn set_immediate_loading(&mut self, immediate: bool) {
        self.loading = if immediate { Loading::IMMEDIATE } else { Loading::SMOOTH };
    }

    /// The body the map is drawn on: its equatorial radius (metres) and flattening (0 for a sphere), the halo of its
    /// atmosphere around the globe (RGB 0-1 and its strength, 4 numbers; `undefined` for an airless body), and the
    /// lowest and highest altitudes of its ground (metres: what its relief may raise into view). WGS 84, the Earth's
    /// blue halo and the range of its relief worldwide (-450 m to 8900 m) by default; set before the layers and the
    /// relief, whose shaders may take its size (`ISARD_CIRCUMFERENCE` of the ground layers)
    #[wasm_bindgen(js_name = setBody)]
    #[expect(
        clippy::needless_pass_by_value,
        reason = "a wasm-bindgen export: JavaScript hands its values over"
    )]
    pub fn set_body(&mut self, radius: f64, flattening: f64, halo: Option<Box<[f32]>>, lowest: f64, highest: f64) {
        if radius.is_finite() && radius > 0.0 && (0.0..1.0).contains(&flattening) {
            // Not a range around the ellipsoid: 1 % of the radius up and down
            let relief = if lowest.is_finite() && highest.is_finite() && lowest <= 0.0 && highest >= 0.0 {
                (lowest, highest)
            } else {
                (-0.01 * radius, 0.01 * radius)
            };

            self.camera.body = geo::body::geodesy::Body {
                radius,
                flattening,
                relief,
            };
        }
        self.sky.halo = sky::halo(halo.as_deref());
    }

    /// Space behind the globe (stars, atmosphere halo), in the globe projection
    #[wasm_bindgen(js_name = setSky)]
    pub fn set_sky(&mut self, enabled: bool) {
        self.sky.enabled = enabled;
    }

    /// Sky over the plane (`MapLibre`'s `setSky`): colors of the sky, the horizon and the fog (RGB 0-1, 9 numbers),
    /// then the sky-horizon, horizon-fog and fog-ground blends; `undefined` for none (the background color shows)
    #[wasm_bindgen(js_name = setAtmosphere)]
    #[expect(
        clippy::needless_pass_by_value,
        reason = "a wasm-bindgen export: JavaScript hands its values over"
    )]
    pub fn set_atmosphere(&mut self, settings: Option<Box<[f32]>>) {
        self.sky.atmosphere = settings.as_deref().and_then(|s| {
            let &[sr, sg, sb, hr, hg, hb, fr, fg, fb, sky_horizon, horizon_fog, fog_ground] = s else {
                return None;
            };

            Some(Atmosphere {
                sky: [sr, sg, sb],
                horizon: [hr, hg, hb],
                fog: [fr, fg, fb],
                sky_horizon_blend: sky_horizon,
                horizon_fog_blend: horizon_fog,
                fog_ground_blend: fog_ground,
            })
        });
    }

    /// Relief under the raster layers, from raw altitudes (`image/x-bil;bits=32`, 256 × 256, or the same followed by
    /// the validity mask of an `ArcGIS` raw grid): `url` is a template with `{bbox}` (WMS `GetMap` in EPSG:3857, or in
    /// the Mercator metres of another body) or `{z}/{x}/{y}`; `undefined` turns it off. `exaggeration` scales the
    /// heights (1: true relief); `max_z`: finest level loaded (up to 15, from 6 on the Earth, coarser on bodies of a
    /// larger relief for their size: `terrain_levels`); `geoid`: altitudes raised by the RAF20 geoid height (heights
    /// above the ellipsoid, those of 3D Tiles; over France, on the Earth only), else left as served (the default);
    /// `loader`: gives the
    /// altitudes of each tile instead of fetching `url` (an encoding decoded by the page: Terrarium, Terrain-RGB)
    ///
    /// # Errors
    ///
    /// Throws (to JavaScript) when the texture holding the relief's tiles cannot be created
    #[wasm_bindgen(js_name = setTerrain)]
    pub fn set_terrain(
        &mut self,
        url: Option<String>,
        exaggeration: f64,
        max_z: Option<u8>,
        geoid: Option<bool>,
        #[wasm_bindgen(
            unchecked_param_type = "((z: number, x: number, y: number, signal: AbortSignal) => Promise<Float32Array | null>) | undefined"
        )]
        loader: Option<js_sys::Function>,
    ) -> Result<(), JsValue> {
        let exaggeration = exaggeration.max(0.0) as f32;
        let body = self.body();
        let (min_z, max_z) = terrain_levels(&body, max_z);
        let geoid = terrain_geoid(geoid, &body);

        match (url, &mut self.terrain) {
            (Some(url), Some((source, current)))
                if source.options.url == url
                    && source.options.max_z == max_z
                    && source.options.geoid == geoid
                    && source.options.body == body
                    && source.options.loader == loader =>
            {
                *current = exaggeration;
            }
            (Some(url), _) => {
                let source = RasterSource::new(
                    &self.gl,
                    RasterOptions {
                        url,
                        min_z,
                        max_z,
                        opacity: 1.0,
                        saturation: 1.0,
                        ground: true,
                        elevation: true,
                        body,
                        geoid,
                        size: 256,
                        loader,
                    },
                )?;

                if let Some((old, _)) = self.terrain.replace((source, exaggeration)) {
                    old.delete(&self.gl);
                }
            }
            (None, _) => {
                if let Some((old, _)) = self.terrain.take() {
                    old.delete(&self.gl);
                }
            }
        }
        (self.redraw)();

        Ok(())
    }

    /// Color of the globe under the tiles (polar caps)
    #[wasm_bindgen(js_name = setGlobeColor)]
    pub fn set_globe_color(&mut self, r: f32, g: f32, b: f32) {
        self.globe.color = [r, g, b];
    }

    /// Shows `layers` on one side of a vertical line only, the others beneath on the other side (comparing two states
    /// of a place): left of `x` (CSS pixels from the left of the canvas), or right of it; `others` on the other side
    /// only (two meshes of the same place, each on its side, never drawn over each other); a non-finite `x` stops
    #[wasm_bindgen(js_name = setSwipe)]
    pub fn set_swipe(&mut self, x: f64, right: bool, layers: &[u32], others: &[u32]) {
        self.swipe = (x.is_finite() && !(layers.is_empty() && others.is_empty())).then(|| Swipe {
            x,
            right,
            layers: layers.to_vec(),
            others: others.to_vec(),
        });
        (self.redraw)();
    }

    /// The headers added to the engine's requests by URL prefix (`setRequestHeaders`, the same for every map of the
    /// page): `prefixes[i]` with `counts[i]` name and value pairs, in order, flattened into `pairs`
    #[wasm_bindgen(js_name = setRequestHeaders)]
    pub fn set_request_headers(&self, prefixes: Vec<String>, counts: Vec<u32>, pairs: Vec<String>) {
        let mut pairs = pairs.into_iter();
        let rules = prefixes
            .into_iter()
            .zip(counts)
            .map(|(prefix, count)| {
                let headers = (0..count)
                    .filter_map(|_| Some((pairs.next()?, pairs.next()?)))
                    .collect();

                (prefix, headers)
            })
            .collect();

        js::set_request_headers(rules);
    }
}
