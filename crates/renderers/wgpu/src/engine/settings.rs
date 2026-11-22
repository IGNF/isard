//! How the engine draws and loads: the background, the projection, the body and its sky, the headers of the requests.

use super::Engine;
#[cfg(target_arch = "wasm32")]
use crate::host::web as js;
use crate::layer::Loading;
use crate::render::layers::raster::{RasterOptions, RasterSource, terrain_geoid, terrain_levels};
use isard_scene::backdrop::{self, Atmosphere};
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
        self.map.nav.camera.globe = globe;
    }

    /// A flat view in a projected CRS in place of Web Mercator's plane, by its EPSG code (`Projection::from_epsg`):
    /// Lambert-93, the CC zones, the UTM zones; none (or another code): Web Mercator's
    #[wasm_bindgen(js_name = setPlane)]
    pub fn set_plane(&mut self, code: Option<u32>) {
        self.map.nav.camera.plane = code.and_then(isard_geodesy::projection::Projection::from_epsg);
    }

    /// Seen through parallel rays (an orthographic projection) on the plane, at the scale the perspective has at the
    /// center; the perspective on the globe
    #[wasm_bindgen(js_name = setOrthographic)]
    pub fn set_orthographic(&mut self, orthographic: bool) {
        self.map.nav.camera.orthographic = orthographic;
    }

    /// How tiles load and show: `true`, immediately (everything visible loads, no fade, the default); `false`,
    /// smoothly (levels skipped during flights, off-center tiles waiting while the camera moves, fade-in)
    #[wasm_bindgen(js_name = setImmediateLoading)]
    pub fn set_immediate_loading(&mut self, immediate: bool) {
        self.map.loading = if immediate { Loading::IMMEDIATE } else { Loading::SMOOTH };
    }

    /// The body the map is drawn on: its equatorial radius (metres) and flattening (0 for a sphere), the halo of its
    /// atmosphere around the globe (RGB 0-1 and its strength, 4 numbers; `undefined` for an airless body), and the
    /// lowest and highest altitudes of its ground (metres: what its relief may raise into view). WGS 84, the Earth's
    /// blue halo and the range of its relief worldwide (-450 m to 8900 m) by default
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

            self.map.nav.camera.body = isard_geodesy::body::Body {
                radius,
                flattening,
                relief,
            };
        }
        self.backdrop.halo = backdrop::halo(halo.as_deref());
    }

    /// Space behind the globe (stars, atmosphere halo), in the globe projection
    #[wasm_bindgen(js_name = setSky)]
    pub fn set_sky(&mut self, enabled: bool) {
        self.backdrop.enabled = enabled;
    }

    /// Sky over the plane (`MapLibre`'s `setSky`): colors of the sky, the horizon and the fog (RGB 0-1, 9 numbers),
    /// then the sky-horizon, horizon-fog and fog-ground blends; `undefined` for none (the background color shows)
    #[wasm_bindgen(js_name = setAtmosphere)]
    #[expect(
        clippy::needless_pass_by_value,
        reason = "a wasm-bindgen export: JavaScript hands its values over"
    )]
    pub fn set_atmosphere(&mut self, settings: Option<Box<[f32]>>) {
        self.backdrop.atmosphere = settings.as_deref().and_then(|s| {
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

    /// Color of the globe under the tiles (polar caps)
    #[wasm_bindgen(js_name = setGlobeColor)]
    pub fn set_globe_color(&mut self, r: f32, g: f32, b: f32) {
        self.backdrop.color = [r, g, b];
    }

    /// The largest texture the device takes (pixels a side): the symbol layers' atlases stay within it
    #[wasm_bindgen(js_name = maxTextureSize)]
    #[must_use]
    pub fn max_texture_size(&self) -> u32 {
        self.gpu.device.limits().max_texture_dimension_2d
    }

    /// Shows `layers` left of `x` (CSS pixels from the left of the canvas; right of it if `right`), `others` on the
    /// other side only; `x` not a number, or no layer: no swipe
    #[wasm_bindgen(js_name = setSwipe)]
    pub fn set_swipe(&mut self, x: f64, right: bool, layers: &[u32], others: &[u32]) {
        self.swipe = (x.is_finite() && !(layers.is_empty() && others.is_empty())).then(|| super::Swipe {
            x,
            right,
            layers: layers.to_vec(),
            others: others.to_vec(),
        });
        (self.redraw)();
    }
}

/// The web adapter's exports: the rules of the browser's requests
#[cfg(target_arch = "wasm32")]
#[wasm_bindgen]
impl Engine {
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

    /// `check(url)`: false where a request may not go (`setAllowedOrigins`); none for any
    #[wasm_bindgen(js_name = setUrlCheck)]
    pub fn set_url_check(&self, check: Option<js_sys::Function>) {
        js::set_url_check(check);
    }
}

/// The exports taking the host's loaders (`host::TileLoader`): the page's functions in a browser, the application's
/// natively, where the methods are plain Rust
#[cfg_attr(target_arch = "wasm32", wasm_bindgen)]
impl Engine {
    /// Relief under the raster layers, from raw altitudes (`image/x-bil;bits=32`, 256 × 256, or the same followed by
    /// the validity mask of an `ArcGIS` raw grid): `url` is a template with `{bbox}` (WMS `GetMap` in EPSG:3857, or in
    /// the Mercator metres of another body) or `{z}/{x}/{y}`; `undefined` turns it off. `exaggeration` scales the
    /// heights (1: true relief); `max_z`: finest level loaded; `geoid`: altitudes raised by the French geoid height
    /// (heights above the ellipsoid, those of 3D Tiles; over France, on the Earth only), else left as served (the
    /// default); `loader`: gives the altitudes of each tile instead of fetching `url` (an encoding decoded by the
    /// page: Terrarium, Terrain-RGB)
    #[cfg_attr(target_arch = "wasm32", wasm_bindgen(js_name = setTerrain))]
    pub fn set_terrain(
        &mut self,
        url: Option<String>,
        exaggeration: f64,
        max_z: Option<u8>,
        geoid: Option<bool>,
        loader: Option<crate::host::TileLoader>,
    ) {
        let exaggeration = exaggeration.max(0.0) as f32;
        let body = self.map.nav.camera.body;
        let (min_z, max_z) = terrain_levels(&body, max_z);
        let geoid = terrain_geoid(geoid, &body);

        match (url, &mut self.map.terrain) {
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
                    &self.shared.memory,
                    RasterOptions {
                        url,
                        min_z,
                        max_z,
                        ground: true,
                        elevation: true,
                        body,
                        geoid,
                        size: 256,
                        loader,
                        blank: std::rc::Rc::from([]),
                    },
                    isard_scene::ground::Look {
                        opacity: 1.0,
                        saturation: 1.0,
                        clip: crate::render::layers::raster::UNCLIPPED,
                    },
                );

                self.map.terrain = Some((source, exaggeration));
            }
            (None, _) => self.map.terrain = None,
        }
        (self.redraw)();
    }
}
