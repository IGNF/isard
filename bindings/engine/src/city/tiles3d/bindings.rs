//! The JavaScript API of the 3D Tiles layers: the pool of decoding workers, their contents' tasks' arrivals
//! (`tiles3d_arrived`, from `taskArrived`), the GPU's texture formats, the layer added and styled, a picked feature and
//! the layer's counters. Natively, the layer added and styled (the workers,
//! the features' properties and colors are the page's).

use crate::engine::Engine;
#[cfg(target_arch = "wasm32")]
use crate::imagery::prepared_image::prepared_images;
#[cfg(target_arch = "wasm32")]
use crate::js;
#[cfg(not(target_arch = "wasm32"))]
use isard_layers::city::tiles3d::layer::Tiles3dStats;
use isard_layers::city::tiles3d::layer::{FeatureColors, Tiles3dHost, Tiles3dLayer, Tiles3dOptions};
use isard_layers::city::tiles3d::metadata::Properties;
use std::rc::Rc;
#[cfg(target_arch = "wasm32")]
use wasm_bindgen::JsCast;
use wasm_bindgen::prelude::*;

#[cfg(target_arch = "wasm32")]
#[wasm_bindgen(typescript_custom_section)]
const TYPES: &str = r#"
/** What the engine expects from a pool of decoding workers (`Engine.setTileLoader`) */
export interface TileLoaderLike {
  abort(id: number): void;
  /**
   * A raster tile's image decoded at `size` × `size`, with its four edges' pixels (`size` RGBA8 pixels each: the top
   * and bottom rows from the left, the left and right columns from the top), which the engine reads for the
   * orthophotos padded with white (`raster::blank`); null when the pool cannot (no worker left): the engine decodes it
   * then. Rejects when decoding fails or `signal` aborts
   */
  decodeImage?(
    blob: Blob,
    size: number,
    signal: AbortSignal,
  ): Promise<{ bitmap: ImageBitmap; edges: Uint8Array<ArrayBuffer> } | null>;
}
"#;

#[cfg(target_arch = "wasm32")]
impl Engine {
    /// Task `request` of a 3D Tiles content finished (`taskArrived`): its words (`Loaded::to_words`) and the images
    /// the worker prepared for its tile, one per index of its mesh's images (an `ImageBitmap`, a `CompressedTexture`,
    /// or null for one that could not be read), taken in by the next frame; the images closed when no layer waits for
    /// it any more
    pub(crate) fn tiles3d_arrived(&mut self, request: u32, words: Box<[u64]>, images: &js_sys::Array) {
        let mut images = Some(prepared_images(images));

        for (_, layer) in self.map_view.layered.map.layers.iter_mut() {
            if let Some(tiles) = layer
                .as_any_mut()
                .and_then(|layer| layer.downcast_mut::<Tiles3dLayer>())
                && let Some(given) = images.take()
            {
                images = tiles.images_prepared(request, given).err();
            }
        }
        self.map_view
            .layered
            .tiles3d_tasks
            .borrow_mut()
            .arrived(request, Ok(words));
    }
}

#[wasm_bindgen]
impl Engine {
    /// Pool of the decoding workers: their `decodeImage` and `abort` (`TileLoaderLike`), for the raster tiles whose
    /// edges are read (the orthophotos padded with white, `raster::blank`)
    #[cfg(target_arch = "wasm32")]
    #[wasm_bindgen(js_name = setTileLoader)]
    pub fn set_tile_loader(&mut self, #[wasm_bindgen(unchecked_param_type = "TileLoaderLike | null")] loader: JsValue) {
        self.loader = (!loader.is_null() && !loader.is_undefined()).then_some(loader);

        // The raster layers already added: their orthophotos' edges read by these workers
        for (_, slot) in self.map_view.layered.map.layers.iter_mut() {
            if let Some(layer) = isard_layers::xyz::layer::as_raster_mut::<_, crate::host::Platform>(&mut **slot) {
                layer.set_decoders(self.loader.clone());
            }
        }
        // The relief's PNG tiles decoded into pixels by these workers
        if let Some((terrain, _)) = &mut self.map_view.layered.map.terrain {
            terrain.set_decoders(self.loader.clone());
        }
    }

    /// Compressed texture formats of the GPU, for the KTX2 transcoding
    #[cfg(target_arch = "wasm32")]
    #[wasm_bindgen(js_name = textureFormats, unchecked_return_type = "import('./isard_ktx2.js').TextureFormats")]
    #[must_use]
    pub fn texture_formats(&self) -> JsValue {
        let features = self.wgpu.device.device.features();
        let has = |feature| features.contains(feature).into();

        js::object(&[
            ("astc", has(wgpu::Features::TEXTURE_COMPRESSION_ASTC)),
            ("bptc", has(wgpu::Features::TEXTURE_COMPRESSION_BC)),
            ("etc", has(wgpu::Features::TEXTURE_COMPRESSION_ETC2)),
            ("s3tc", has(wgpu::Features::TEXTURE_COMPRESSION_BC)),
        ])
    }

    /// 3D Tiles (b3dm / glb textured meshes, external tilesets) from the URL of a `tileset.json`. `max_error`:
    /// screen-space error (CSS pixels) above which a tile is refined; 16 is the usual value, lower is finer.
    /// `geoid`: its heights are altitudes (NGF-IGN69), each tile raised by the French geoid onto the relief.
    /// `compress_textures` (default true): its opaque images compressed for the GPU in the workers (BC1 or ETC1, an
    /// eighth of RGBA8's memory). `splats` (`map.addSplats`): the URL is a file of Gaussian splats, not a tileset, placed
    /// by this JSON of `SplatsOptions`' placing fields (`city::splats::Placement`).
    ///
    /// The tileset is read later: a bad one leaves the layer empty
    ///
    /// # Errors
    ///
    /// `splats` is not a placement
    #[wasm_bindgen(js_name = addTiles3d)]
    pub fn add_tiles3d(
        &mut self,
        url: String,
        max_error: f64,
        geoid: Option<bool>,
        compress_textures: Option<bool>,
        splats: Option<String>,
    ) -> Result<u32, crate::host::Error> {
        let placement = splats
            .map(|json| isard_layers::city::splats::Placement::from_json(&json))
            .transpose()
            .map_err(|e| crate::host::Error::from(format!("isard: addSplats: {e}")))?;
        let options = Tiles3dOptions {
            url,
            max_error,
            geoid: geoid.unwrap_or(false),
            compress_textures: compress_textures.unwrap_or(true),
            splats: placement,
        };
        let layer = Tiles3dLayer::new(
            options,
            Tiles3dHost {
                tasks: self.map_view.layered.tiles3d_tasks.clone(),
                // In a browser its images come with its tiles, prepared by the page's workers
                #[cfg(target_arch = "wasm32")]
                decode_images: None,
                #[cfg(not(target_arch = "wasm32"))]
                decode_images: Some(Rc::new(isard_layers::city::native::decode_images)),
                host: Rc::new(
                    isard_layers::layered_map::host::LayersHost::<crate::host::Platform>::new(
                        self.map_view.redraw.clone(),
                    ),
                ),
            },
        );

        Ok(self.add_layer(Box::new(layer)))
    }

    /// Screen-space error threshold, opacity, size of the points (CSS pixels, 2 if not given) and color (RGB 0-1, empty
    /// for none: it tints the textures and colors the untextured meshes) of a 3D Tiles layer
    #[wasm_bindgen(js_name = setTiles3dStyle)]
    pub fn set_tiles3d_style(&mut self, id: u32, max_error: f64, opacity: f32, point_size: Option<f64>, color: &[f32]) {
        if let Some(layer) = self.layer_mut::<Tiles3dLayer>(id) {
            let color = match *color {
                [r, g, b, ..] => Some([r, g, b]),
                _ => None,
            };

            layer.set_style(max_error, opacity, point_size, color);
        }
    }

    /// Each feature of a 3D Tiles layer its color (null: the layer's)
    // `colors(properties, count) → Uint8Array`: called once a tile with its properties (one object per feature,
    // undefined without) and its count of features, answering RGBA bytes for each (alpha 0: the layer's color, 1:
    // hidden); called again for every tile when set again. (A `//` comment: the `///` ones are copied into the
    // JavaScript bindings)
    #[cfg(target_arch = "wasm32")]
    #[wasm_bindgen(js_name = setTiles3dFeatureColors)]
    pub fn set_tiles3d_feature_colors(
        &mut self,
        id: u32,
        #[wasm_bindgen(
            unchecked_param_type = "((properties: Record<string, unknown>[] | undefined, count: number) => Uint8Array) | null"
        )]
        colors: JsValue,
    ) {
        if let Some(layer) = self.layer_mut::<Tiles3dLayer>(id) {
            layer.set_feature_colors(colors.dyn_into().ok().map(feature_colors));
        }
    }

    /// A box a 3D Tiles layer loads to its finest tiles, first, in view or not: west, south, east, north (degrees),
    /// bottom and top (metres above the ellipsoid); empty for none
    #[wasm_bindgen(js_name = setTiles3dFocus)]
    pub fn set_tiles3d_focus(&mut self, id: u32, focus: &[f64]) {
        if let Some(layer) = self.layer_mut::<Tiles3dLayer>(id) {
            layer.set_focus(<[f64; 6]>::try_from(focus).ok());
        }
        (self.map_view.redraw)();
    }

    /// The tiles of a 3D Tiles layer's focus box still to load at the last frame (0 without a box); undefined before a
    /// frame selected them with its box, or before its root tileset
    #[must_use]
    #[wasm_bindgen(js_name = tiles3dFocusPending)]
    pub fn tiles3d_focus_pending(&self, id: u32) -> Option<u32> {
        self.layer::<Tiles3dLayer>(id)
            .and_then(Tiles3dLayer::focus_pending)
            .map(|n| n as u32)
    }

    /// The box of a 3D Tiles layer's root tile, about its bounding sphere: west, south, east, north (degrees), bottom
    /// and top (metres above the ellipsoid); undefined before its root tileset
    #[must_use]
    #[wasm_bindgen(js_name = tiles3dBounds)]
    pub fn tiles3d_bounds(&self, id: u32) -> Option<Vec<f64>> {
        self.layer::<Tiles3dLayer>(id)?.bounds().map(Vec::from)
    }

    /// Where a 3D Tiles layer's tiles stand inside a box (west, south, east, north, degrees): the ground boxes of its
    /// tiles meeting it, one after the other; undefined while a tileset on the way is still to read, the box then read
    /// at the next frames whether in view or not
    #[must_use]
    #[wasm_bindgen(js_name = tiles3dCoverage)]
    pub fn tiles3d_coverage(
        &mut self,
        id: u32,
        #[wasm_bindgen(unchecked_param_type = "number[]")] area: &[f64],
    ) -> Option<Vec<f64>> {
        let area = <[f64; 4]>::try_from(area).ok()?;

        self.layer_mut::<Tiles3dLayer>(id)?.coverage(area)
    }

    /// Whether the walls of a 3D Tiles layer's untextured meshes show their windows: glass by day, some lit at night
    #[wasm_bindgen(js_name = setTiles3dFacades)]
    pub fn set_tiles3d_facades(&mut self, id: u32, facades: bool) {
        if let Some(layer) = self.layer_mut::<Tiles3dLayer>(id) {
            layer.facades = facades;
        }
    }

    /// The feature of a picked handle (`pick`'s index on a 3D Tiles layer): `[properties, feature]`, its properties
    /// (undefined when its tile has none) and its index in its tile; undefined if the handle is not of the last picking
    /// pass
    #[cfg(target_arch = "wasm32")]
    #[wasm_bindgen(js_name = tiles3dFeature, unchecked_return_type = "[properties: Record<string, unknown> | undefined, feature: number] | undefined")]
    #[must_use]
    pub fn tiles3d_feature(&self, id: u32, index: u32) -> JsValue {
        let Some((properties, feature)) = self
            .layer::<Tiles3dLayer>(id)
            .and_then(|layer| layer.picked_feature(index))
        else {
            return JsValue::UNDEFINED;
        };
        let properties = properties.map_or(JsValue::UNDEFINED, |p| feature_js(&p, feature as usize));

        js_sys::Array::of2(&properties, &JsValue::from(feature)).into()
    }

    /// The first feature of a 3D Tiles layer's tiles drawn whose properties `matches` takes, the finest tiles first:
    /// `[properties, feature]`, its properties and its index in its tile; undefined if none
    #[cfg(target_arch = "wasm32")]
    #[wasm_bindgen(js_name = tiles3dFind, unchecked_return_type = "[properties: Record<string, unknown>, feature: number] | undefined")]
    #[must_use]
    pub fn tiles3d_find(
        &self,
        id: u32,
        #[wasm_bindgen(unchecked_param_type = "(properties: Record<string, unknown>) => boolean")]
        matches: &js_sys::Function,
    ) -> JsValue {
        self.layer::<Tiles3dLayer>(id)
            .and_then(|layer| {
                layer.find(&|properties, row| {
                    // A function that throws matches nothing
                    matches
                        .call1(&JsValue::NULL, &feature_js(properties, row))
                        .is_ok_and(|answer| answer.is_truthy())
                })
            })
            .map_or(JsValue::UNDEFINED, |(properties, feature)| {
                js_sys::Array::of2(&feature_js(&properties, feature as usize), &JsValue::from(feature)).into()
            })
    }

    /// Counters of a 3D Tiles layer, undefined if there is none with this id
    #[cfg(target_arch = "wasm32")]
    #[wasm_bindgen(js_name = tiles3dStats, unchecked_return_type = "Tiles3dStats | undefined")]
    #[must_use]
    pub fn tiles3d_stats(&self, id: u32) -> JsValue {
        self.layer::<Tiles3dLayer>(id).map_or(JsValue::UNDEFINED, |layer| {
            let stats = layer.stats;

            js::object(&[
                ("drawn", stats.drawn.into()),
                ("loaded", stats.loaded.into()),
                ("inFlight", stats.in_flight.into()),
                ("prefetching", stats.prefetching.into()),
                ("gpuMb", (stats.gpu_bytes as f64 / 1_048_576.0).into()),
                ("tiles", stats.tiles.into()),
                ("splats", stats.splats.into()),
            ])
        })
    }
}

/// The 3D Tiles' features natively: the application's colors, a picked feature, a search, the counters
#[cfg(not(target_arch = "wasm32"))]
impl Engine {
    /// Where the 3D Tiles layers' contents are downloaded and decoded from now on: threads running
    /// `isard_layers::city::tiles3d::task::download_and_decode` (the application's network). Without them a 3D Tiles
    /// layer stays empty, said once
    pub fn set_tiles3d_tasks(&mut self, host: Box<dyn isard_system::Tasks>) {
        self.map_view.layered.tiles3d_tasks.borrow_mut().set_host(host);
    }

    /// The colors of a 3D Tiles layer's features (`setTiles3dFeatureColors`): from a tile's features' properties and
    /// their count, RGBA for each feature (alpha 0: the layer's color, 1/255: hidden); asked again for every tile when
    /// set again; None: the layer's color for all
    pub fn set_tiles3d_feature_colors(&mut self, id: u32, colors: Option<FeatureColors>) {
        if let Some(layer) = self.layer_mut::<Tiles3dLayer>(id) {
            layer.set_feature_colors(colors);
        }
    }

    /// The feature of a picked handle (`pick`'s index on a 3D Tiles layer, `tiles3dFeature`): its tile's properties
    /// (none when its tile has none) and its index in its tile; None if the handle is not of the last picking pass
    #[must_use]
    pub fn tiles3d_feature(&self, id: u32, index: u32) -> Option<(Option<Rc<Properties>>, u32)> {
        self.layer::<Tiles3dLayer>(id)?.picked_feature(index)
    }

    /// The first feature of a 3D Tiles layer's tiles drawn that `matches` takes (its tile's properties, its row), the
    /// finest tiles first (`tiles3dFind`): its tile's properties and its index in its tile
    #[must_use]
    pub fn tiles3d_find(&self, id: u32, matches: &dyn Fn(&Properties, usize) -> bool) -> Option<(Rc<Properties>, u32)> {
        self.layer::<Tiles3dLayer>(id)?.find(matches)
    }

    /// Counters of a 3D Tiles layer's last frame (`tiles3dStats`)
    #[must_use]
    pub fn tiles3d_stats(&self, id: u32) -> Option<Tiles3dStats> {
        self.layer::<Tiles3dLayer>(id).map(|layer| layer.stats)
    }
}

/// The page's colors of a tile's features (`(properties, count) → Uint8Array`) as the layer asks for them; a function
/// that throws or answers something else leaves the tile in the layer's color
#[cfg(target_arch = "wasm32")]
fn feature_colors(colors: js_sys::Function) -> FeatureColors {
    Rc::new(move |properties, count| {
        let properties = properties.map_or(JsValue::UNDEFINED, |p| {
            (0..p.features.len())
                .map(|row| feature_js(p, row))
                .collect::<js_sys::Array>()
                .into()
        });
        let answer = colors.call2(&JsValue::NULL, &properties, &JsValue::from(count)).ok()?;

        Some(answer.dyn_into::<js_sys::Uint8Array>().ok()?.to_vec())
    })
}

/// The properties of a tile's feature `row` as a JavaScript object, by their names (undefined past its features)
#[cfg(target_arch = "wasm32")]
fn feature_js(properties: &Properties, row: usize) -> JsValue {
    use isard_data::features::PropertyValue;

    let Some(feature) = properties.features.get(row) else {
        return JsValue::UNDEFINED;
    };
    let object = js_sys::Object::new();

    for (name, value) in properties.names.iter().zip(feature) {
        let value = match value {
            PropertyValue::Null => JsValue::NULL,
            PropertyValue::Bool(b) => JsValue::from_bool(*b),
            PropertyValue::Number(n) => JsValue::from_f64(*n),
            PropertyValue::Text(s) => JsValue::from_str(s),
        };
        // Setting a property on a fresh plain object cannot fail
        let _ = js_sys::Reflect::set(&object, &JsValue::from_str(name), &value);
    }

    object.into()
}
