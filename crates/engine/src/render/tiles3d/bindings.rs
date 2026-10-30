//! The JavaScript API of the 3D Tiles layers: the pool of decoding workers, the GPU's texture formats, the layer
//! added and styled, a picked feature and the layer's counters.

use super::Tiles3dLayer;
use super::state::State;
use crate::engine::Engine;
use crate::js;
use wasm_bindgen::JsCast;
use wasm_bindgen::prelude::*;

#[wasm_bindgen]
impl Engine {
    /// Pool of workers that fetch and decode 3D Tiles content off the main thread: an object with
    /// `load(id, url, transform, yUp, reload, priority) → Promise<{ anchor, primitives }>` and `abort(id)`. Without
    /// it, tiles are decoded on the main thread. Set it before adding 3D Tiles layers.
    #[wasm_bindgen(js_name = setTileLoader)]
    pub fn set_tile_loader(
        &mut self,
        #[wasm_bindgen(unchecked_param_type = "import('./isard_tiles3d.js').TileLoaderLike | null")] loader: JsValue,
    ) {
        self.loader = (!loader.is_null() && !loader.is_undefined()).then_some(loader);
    }

    /// Compressed texture formats of the GPU (their WebGL extensions get enabled), for the KTX2 transcoding
    #[wasm_bindgen(js_name = textureFormats, unchecked_return_type = "import('./isard_tiles3d.js').TextureFormats")]
    #[must_use]
    pub fn texture_formats(&self) -> JsValue {
        let has = |names: &[&str]| names.iter().any(|n| self.raw.get_extension(n).ok().flatten().is_some());

        js::object(&[
            ("astc", has(&["WEBGL_compressed_texture_astc"]).into()),
            ("bptc", has(&["EXT_texture_compression_bptc"]).into()),
            ("etc", has(&["WEBGL_compressed_texture_etc"]).into()),
            ("s3tc", has(&["WEBGL_compressed_texture_s3tc"]).into()),
        ])
    }

    /// 3D Tiles (b3dm / glb textured meshes, external tilesets) from the URL of a `tileset.json`. `max_error`:
    /// screen-space error (CSS pixels) above which a tile is refined; 16 is the usual value, lower is finer.
    /// `geoid`: its heights are altitudes (NGF-IGN69), each tile raised by the RAF20 geoid onto the relief.
    ///
    /// # Errors
    ///
    /// Throws (to JavaScript) when one of the layer's programs fails to compile or link (the error carries
    /// its info log). The tileset itself is read later: a bad one leaves the layer empty, it does not throw
    #[wasm_bindgen(js_name = addTiles3d)]
    pub fn add_tiles3d(&mut self, url: String, max_error: f64, geoid: Option<bool>) -> Result<u32, JsValue> {
        let mut layer = Tiles3dLayer::new(&self.gl, url, max_error, self.loader.clone(), &self.redraw)?;

        layer.geoid = geoid.unwrap_or(false);

        Ok(self.add_layer(Box::new(layer)))
    }

    /// Screen-space error threshold, opacity, size of the points (CSS pixels, 2 if not given) and color (RGB 0-1, empty
    /// for none: it tints the textures and colors the untextured meshes) of a 3D Tiles layer
    #[wasm_bindgen(js_name = setTiles3dStyle)]
    pub fn set_tiles3d_style(&mut self, id: u32, max_error: f64, opacity: f32, point_size: Option<f64>, color: &[f32]) {
        if let Some((layer, _)) = self.layer_mut::<Tiles3dLayer>(id) {
            layer.max_error = max_error;
            layer.opacity = opacity;
            layer.color = match *color {
                [r, g, b, ..] => Some([r, g, b].map(|c| c.clamp(0.0, 1.0))),
                _ => None,
            };
            layer.point_size = point_size
                .filter(|s| s.is_finite() && *s > 0.0)
                .unwrap_or(2.0)
                .min(64.0);
        }
    }

    /// Each feature of a 3D Tiles layer its color (null: the layer's)
    // `colors(properties, count) → Uint8Array`: called once a tile with its properties (one object per feature,
    // undefined without) and its count of features, answering RGBA bytes for each (alpha 0: the layer's color); called
    // again for every tile when set again. (A `//` comment: the `///` ones are copied into the JavaScript bindings)
    #[wasm_bindgen(js_name = setTiles3dFeatureColors)]
    pub fn set_tiles3d_feature_colors(
        &mut self,
        id: u32,
        #[wasm_bindgen(
            unchecked_param_type = "((properties: Record<string, unknown>[] | undefined, count: number) => Uint8Array) | null"
        )]
        colors: JsValue,
    ) {
        if let Some((layer, _)) = self.layer_mut::<Tiles3dLayer>(id) {
            layer.feature_colors = colors.dyn_into::<js_sys::Function>().ok();
            layer.colors_version = layer.colors_version.wrapping_add(1).max(1);
        }
    }

    /// Whether the walls of a 3D Tiles layer's untextured meshes show their windows: glass by day, some lit at night
    #[wasm_bindgen(js_name = setTiles3dFacades)]
    pub fn set_tiles3d_facades(&mut self, id: u32, facades: bool) {
        if let Some((layer, _)) = self.layer_mut::<Tiles3dLayer>(id) {
            layer.facades = facades;
        }
    }

    /// A raster layer draped on a 3D Tiles layer's roofs, or all its faces (`raster` undefined: none)
    #[wasm_bindgen(js_name = setTiles3dDrape)]
    pub fn set_tiles3d_drape(&mut self, id: u32, raster: Option<u32>, all_faces: bool, opacity: f32) {
        if let Some((layer, _)) = self.layer_mut::<Tiles3dLayer>(id) {
            layer.drape = raster.map(|raster| super::DrapeStyle {
                raster,
                all_faces,
                opacity: opacity.clamp(0.0, 1.0),
            });
        }
    }

    /// The feature of a picked handle (`pick`'s index on a 3D Tiles layer): `[properties, feature]`, its properties
    /// (undefined when its tile has none) and its index in its tile; undefined if the handle is not of the last picking
    /// pass
    #[wasm_bindgen(js_name = tiles3dFeature, unchecked_return_type = "[properties: Record<string, unknown> | undefined, feature: number] | undefined")]
    #[must_use]
    pub fn tiles3d_feature(&self, id: u32, index: u32) -> JsValue {
        let Some(layer) = self.layer::<Tiles3dLayer>(id) else {
            return JsValue::UNDEFINED;
        };
        let picked = layer.picked.borrow();
        let found = picked
            .iter()
            .rev()
            .find(|(base, _)| *base <= index)
            .and_then(|&(base, tile)| match layer.states.get(tile) {
                Some(State::Ready(mesh)) if index - base < mesh.feature_count.max(1) => Some((mesh, index - base)),
                _ => None,
            });
        let Some((mesh, feature)) = found else {
            return JsValue::UNDEFINED;
        };
        let out = js_sys::Array::new();
        let properties = mesh.properties.as_ref().map_or(JsValue::UNDEFINED, |list| {
            js_sys::Reflect::get_u32(list, feature).unwrap_or(JsValue::UNDEFINED)
        });

        out.push(&properties);
        out.push(&JsValue::from(feature));

        out.into()
    }

    /// Counters of a 3D Tiles layer, undefined if there is none with this id
    #[wasm_bindgen(js_name = tiles3dStats, unchecked_return_type = "Tiles3dStats | undefined")]
    #[must_use]
    pub fn tiles3d_stats(&self, id: u32) -> JsValue {
        self.layer::<Tiles3dLayer>(id).map_or(JsValue::UNDEFINED, |layer| {
            let s = layer.stats;

            js::object(&[
                ("drawn", s.drawn.into()),
                ("loaded", s.loaded.into()),
                ("inFlight", s.in_flight.into()),
                ("prefetching", s.prefetching.into()),
                ("gpuMb", (s.gpu_bytes as f64 / 1_048_576.0).into()),
                ("tiles", s.tiles.into()),
            ])
        })
    }
}
