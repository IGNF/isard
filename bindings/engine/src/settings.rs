//! How the engine draws and loads: the background, the projection, the body and its sky, the headers of the requests.

use crate::engine::Engine;
use crate::layer::Loading;
use isard_layers::backdrop::{self, Atmosphere};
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

            self.map_view.layered.map.nav.camera.body = isard_geodesy::body::Body {
                radius,
                flattening,
                relief,
            };
        }
        self.map_view.backdrop.halo = backdrop::halo(halo.as_deref());
    }

    /// Space behind the globe (stars, atmosphere halo), in the globe projection
    #[wasm_bindgen(js_name = setSky)]
    pub fn set_sky(&mut self, enabled: bool) {
        self.map_view.backdrop.enabled = enabled;
    }

    /// Sky over the plane (`MapLibre`'s `setSky`): colors of the sky, the horizon and the fog (RGB 0-1, 9 numbers),
    /// then the sky-horizon, horizon-fog and fog-ground blends; `undefined` for none (the background color shows)
    #[wasm_bindgen(js_name = setAtmosphere)]
    #[expect(
        clippy::needless_pass_by_value,
        reason = "a wasm-bindgen export: JavaScript hands its values over"
    )]
    pub fn set_atmosphere(&mut self, settings: Option<Box<[f32]>>) {
        self.map_view.backdrop.atmosphere = settings.as_deref().and_then(|s| {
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
        self.map_view.backdrop.color = [r, g, b];
    }

    /// The largest texture the device takes (pixels a side): the symbol layers' atlases stay within it
    #[wasm_bindgen(js_name = maxTextureSize)]
    #[must_use]
    pub fn max_texture_size(&self) -> u32 {
        self.wgpu.device.device.limits().max_texture_dimension_2d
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

/// The web adapter's exports: the rules of the browser's requests
#[cfg(target_arch = "wasm32")]
#[wasm_bindgen]
impl Engine {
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

    /// `reader(url, priority, signal)`: the bytes of a raster tile of a file (`pmtiles://<file>/{z}/{x}/{y}`,
    /// `mbtiles://…`, a `GeoPackage`'s `gpkg://<file>/<table>/{z}/{x}/{y}`), a promise of a `Uint8Array`, undefined where
    /// the file has none: the page's archives module, its `GeoPackage`s
    #[wasm_bindgen(js_name = setArchiveReader)]
    pub fn set_archive_reader(&self, reader: Option<js_sys::Function>) {
        crate::cartography::page::set_archive_reader(reader);
    }
}

/// The exports taking the host's loaders (`host::TileLoader`): the page's functions in a browser, the application's
/// natively, where the methods are plain Rust
#[cfg_attr(target_arch = "wasm32", wasm_bindgen)]
impl Engine {
    /// `map.setTerrain`: the relief under the raster layers from its JSON (`true`, a model's name, or the JSON of
    /// `isard_layers::relief::presets::TerrainOptions`, its exaggeration with it); `undefined` turns it off.
    /// `loaders`: the application's loaders that read some of its sources, `cogs`: what reads the grid of each of its
    /// COGs (`host::SourceGrid`), both by the index its options give them. Its
    /// credits returned (`isard_layers::relief::layer::set_terrain`)
    ///
    /// # Errors
    ///
    /// Not the JSON of a relief, or a relief that cannot be (`presets::resolve`)
    #[cfg_attr(target_arch = "wasm32", wasm_bindgen(js_name = setTerrain))]
    #[expect(clippy::needless_pass_by_value, reason = "wasm-bindgen takes its strings by value")]
    pub fn set_terrain(
        &mut self,
        terrain: Option<String>,
        loaders: Vec<crate::host::TileLoader>,
        cogs: Vec<crate::host::SourceGrid>,
    ) -> Result<Vec<String>, crate::host::Error> {
        use isard_layers::xyz::host::GivesGrid;

        // A COG's grid is its file's, read with its first tile
        let cogs = cogs
            .into_iter()
            .filter_map(|cog| match cog.grid() {
                Some(isard_layers::xyz::grid::GridSource::File(file)) => Some(file),
                _ => None,
            })
            .collect();
        let credits = isard_layers::relief::layer::set_terrain(
            &mut self.map_view.layered.map,
            &*self.shared.memory,
            terrain.as_deref(),
            loaders,
            cogs,
            self.map_view.redraw.clone(),
        )?;

        // Its PNG tiles decoded into pixels by the page's decoding workers
        #[cfg(target_arch = "wasm32")]
        if let Some((source, _)) = &mut self.map_view.layered.map.terrain {
            source.set_decoders(self.loader.clone());
        }
        (self.map_view.redraw)();

        Ok(credits)
    }
}
