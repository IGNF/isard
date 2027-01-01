//! The JavaScript API of the 3D Tiles layers: the pool of decoding workers, their contents' tasks' arrivals
//! (`tiles3d_arrived`, from `taskArrived`), the GPU's texture formats, the layer added and styled, a picked feature and
//! the layer's counters. Natively, the layer added and styled (the workers,
//! the features' properties and colors are the page's).

#[cfg(target_arch = "wasm32")]
use crate::city::prepared_image::prepared_images;
use crate::engine::Engine;
#[cfg(target_arch = "wasm32")]
use crate::js;
#[cfg(target_arch = "wasm32")]
use isard_layers::city::tiles3d::layer::FeatureColors;
use isard_layers::city::tiles3d::layer::{Tiles3dHost, Tiles3dLayer, Tiles3dOptions};
#[cfg(target_arch = "wasm32")]
use isard_layers::city::tiles3d::metadata::Properties;
use isard_map::time::feature_time::FeatureTime;
use std::rc::Rc;
#[cfg(target_arch = "wasm32")]
use wasm_bindgen::JsCast;
use wasm_bindgen::prelude::*;

#[cfg(target_arch = "wasm32")]
impl Engine {
    /// Task `request` of a 3D Tiles content finished (`taskArrived`): its words (`Loaded::to_words`) and the images
    /// the worker prepared for its tile, one per index of its mesh's images (an `ImageBitmap`, a `CompressedTexture`,
    /// or null for one that could not be read), taken in by the next frame; the images closed when no layer waits for
    /// it any more
    pub(crate) fn tiles3d_arrived(&mut self, request: u32, words: Box<[u64]>, images: &js_sys::Array) {
        let mut images = Some(prepared_images(images));

        for (_, layer) in self.map_view.layered.map.layers.all_mut() {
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
    /// edges are read (the orthophotos padded with white, `isard_layers::xyz::blank`)
    #[cfg(target_arch = "wasm32")]
    #[wasm_bindgen(js_name = setTileLoader)]
    pub fn set_tile_loader(&mut self, #[wasm_bindgen(unchecked_param_type = "TileLoaderLike | null")] loader: JsValue) {
        self.decoders.images = (!loader.is_null() && !loader.is_undefined()).then_some(loader);

        // The raster layers already added: their orthophotos' edges read by these workers
        for (_, slot) in self.map_view.layered.map.layers.all_mut() {
            if let Some(layer) = isard_layers::xyz::layer::as_raster_mut::<_, crate::host::Platform>(&mut **slot) {
                layer.set_decoders(self.decoders.clone());
            }
        }
        // The relief's PNG tiles decoded into pixels by these workers
        if let Some((terrain, _)) = &mut self.map_view.layered.map.terrain {
            terrain.set_decoders(self.decoders.clone());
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
    /// `geoid`: its heights are altitudes (NGF-IGN69; IGN78 in Corsica), each tile raised by the French geoid onto the relief.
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
        let mut layer = Tiles3dLayer::new(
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
                    )
                    .of_layer(
                        self.map_view.layered.map.layers.next_id(),
                        self.map_view.failures.clone(),
                    ),
                ),
            },
        );

        layer.set_time(self.map_view.layered.map.time);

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

    /// Shows a 3D Tiles layer or hides it, its tiles kept
    #[wasm_bindgen(js_name = setTiles3dShown)]
    pub fn set_tiles3d_shown(&mut self, id: u32, shown: bool) {
        if let Some(layer) = self.layer_mut::<Tiles3dLayer>(id) {
            layer.shown = shown;
        }
        (self.map_view.redraw)();
    }

    /// Each feature of a 3D Tiles layer its color (null: the layer's)
    // `colors(properties, count) → Uint8Array`: called once a tile with its properties (one object per feature,
    // undefined without) and its count of features, answering RGBA bytes for each (alpha 0: the layer's color, 1:
    // hidden); called again for every tile when set again, and for a tile whose features standing change with the
    // map's time (`setTiles3dTime`). (A `//` comment: the `///` ones are copied into the JavaScript bindings)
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

    /// The features of a 3D Tiles layer shown at the map's time only (`setMapTime`), by the dates in their properties
    /// `start` and `end` (a date by one of them alone; without either, all are shown)
    #[wasm_bindgen(js_name = setTiles3dTime)]
    pub fn set_tiles3d_time(&mut self, id: u32, start: Option<String>, end: Option<String>) {
        if let Some(layer) = self.layer_mut::<Tiles3dLayer>(id) {
            let dated = start.is_some() || end.is_some();

            layer.set_feature_time(dated.then_some(FeatureTime { start, end }));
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
    ///
    /// # Errors
    ///
    /// Throws (to JavaScript) what `matches` throws
    #[cfg(target_arch = "wasm32")]
    #[wasm_bindgen(js_name = tiles3dFind, unchecked_return_type = "[properties: Record<string, unknown>, feature: number] | undefined")]
    pub fn tiles3d_find(
        &self,
        id: u32,
        #[wasm_bindgen(unchecked_param_type = "(properties: Record<string, unknown>) => boolean")]
        matches: &js_sys::Function,
    ) -> Result<JsValue, crate::host::Error> {
        let Some(layer) = self.layer::<Tiles3dLayer>(id) else {
            return Ok(JsValue::UNDEFINED);
        };
        let thrown = std::cell::RefCell::new(None);
        let found = layer.find(&|properties, row| {
            match matches.call1(&JsValue::NULL, &feature_js(properties, row)) {
                Ok(answer) => answer.is_truthy(),
                // The search ends at the feature the function throws on
                Err(error) => {
                    *thrown.borrow_mut() = Some(error);
                    true
                }
            }
        });

        match thrown.into_inner() {
            Some(error) => Err(error.into()),
            None => Ok(found.map_or(JsValue::UNDEFINED, |(properties, feature)| {
                js_sys::Array::of2(&feature_js(&properties, feature as usize), &JsValue::from(feature)).into()
            })),
        }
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

/// The page's colors of a tile's features (`(properties, count) → Uint8Array`) as the layer asks for them; a function
/// that throws or answers something else leaves the tile in the layer's color, and the first failure is said
#[cfg(target_arch = "wasm32")]
fn feature_colors(colors: js_sys::Function) -> FeatureColors {
    let said = std::cell::Cell::new(false);
    let say = move |why: &str| {
        if !said.replace(true) {
            isard_system::platform::warn(&format!("the features' colors: {why}"));
        }
    };

    Rc::new(move |properties, count| {
        let properties = properties.map_or(JsValue::UNDEFINED, |p| {
            (0..p.features.len())
                .map(|row| feature_js(p, row))
                .collect::<js_sys::Array>()
                .into()
        });

        match colors.call2(&JsValue::NULL, &properties, &JsValue::from(count)) {
            Ok(answer) => {
                let answer = answer.dyn_into::<js_sys::Uint8Array>();

                if answer.is_err() {
                    say("not a Uint8Array");
                }
                Some(answer.ok()?.to_vec())
            }
            Err(error) => {
                let message = crate::js::get(&error, "message").as_string();

                say(&message.or_else(|| error.as_string()).unwrap_or_default());
                None
            }
        }
    })
}

/// The properties of a tile's feature `row` as a JavaScript object, by their names (undefined past its features)
#[cfg(target_arch = "wasm32")]
fn feature_js(properties: &Properties, row: usize) -> JsValue {
    let Some(feature) = properties.features.get(row) else {
        return JsValue::UNDEFINED;
    };
    let object = js_sys::Object::new();

    for (name, value) in properties.names.iter().zip(feature) {
        // Setting a property on a fresh plain object cannot fail
        let _ = js_sys::Reflect::set(&object, &JsValue::from_str(name), &crate::js::property_value(value));
    }

    object.into()
}
