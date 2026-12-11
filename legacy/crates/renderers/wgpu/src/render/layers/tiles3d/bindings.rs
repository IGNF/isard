//! The JavaScript API of the 3D Tiles layers: the pool of decoding workers, the GPU's texture formats, the layer
//! added and styled, a picked feature and the layer's counters. Natively, the layer added and styled (the workers,
//! the features' properties and colors are the page's).

use super::Tiles3dLayer;
use crate::engine::Engine;
#[cfg(target_arch = "wasm32")]
use crate::js;
#[cfg(target_arch = "wasm32")]
use wasm_bindgen::JsCast;
use wasm_bindgen::prelude::*;

#[wasm_bindgen]
impl Engine {
    /// Pool of workers that fetch and decode 3D Tiles content off the main thread: an object with
    /// `load(id, url, transform, yUp, reload, priority) → Promise<{ anchor, primitives }>` and `abort(id)`. Without
    /// it, tiles are decoded on the main thread. Set it before adding 3D Tiles layers. Its `decodeImage` also decodes
    /// the raster tiles whose edges are read (the orthophotos padded with white, `raster::blank`)
    #[cfg(target_arch = "wasm32")]
    #[wasm_bindgen(js_name = setTileLoader)]
    pub fn set_tile_loader(
        &mut self,
        #[wasm_bindgen(unchecked_param_type = "import('./isard_tiles3d.js').TileLoaderLike | null")] loader: JsValue,
    ) {
        self.loader = (!loader.is_null() && !loader.is_undefined()).then_some(loader);

        // The raster layers already added: their orthophotos' edges read by these workers
        for (_, slot) in self.map.layers.iter_mut() {
            if let isard_engine::map::Slot::Raster(layer) = slot {
                layer.set_decoders(self.loader.clone());
            }
        }
        // The relief's PNG tiles decoded into pixels by these workers
        if let Some((terrain, _)) = &mut self.map.terrain {
            terrain.set_decoders(self.loader.clone());
        }
    }

    /// Compressed texture formats of the GPU, for the KTX2 transcoding
    #[cfg(target_arch = "wasm32")]
    #[wasm_bindgen(js_name = textureFormats, unchecked_return_type = "import('./isard_ktx2.js').TextureFormats")]
    #[must_use]
    pub fn texture_formats(&self) -> JsValue {
        let features = self.gpu.device.features();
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
    ///
    /// The tileset is read later: a bad one leaves the layer empty
    ///
    /// # Errors
    ///
    /// The browser refused to create the 3D Tiles' pipelines, made with the first layer (`gpu::catching`)
    #[wasm_bindgen(js_name = addTiles3d)]
    pub fn add_tiles3d(&mut self, url: String, max_error: f64, geoid: Option<bool>) -> Result<u32, crate::host::Error> {
        let gpu = (&self.gpu.device, &self.gpu.queue, self.shared.as_ref());
        let mut layer = crate::render::catching(|| {
            Tiles3dLayer::new(
                gpu,
                url,
                max_error,
                #[cfg(target_arch = "wasm32")]
                self.loader.clone(),
                self.map.tiles3d_tasks.clone(),
                &self.redraw,
            )
        })?;

        layer.geoid = geoid.unwrap_or(false);

        Ok(self.add_layer(Box::new(layer)))
    }

    /// Screen-space error threshold, opacity, size of the points (CSS pixels, 2 if not given) and color (RGB 0-1, empty
    /// for none: it tints the textures and colors the untextured meshes) of a 3D Tiles layer
    #[wasm_bindgen(js_name = setTiles3dStyle)]
    pub fn set_tiles3d_style(&mut self, id: u32, max_error: f64, opacity: f32, point_size: Option<f64>, color: &[f32]) {
        if let Some(layer) = self.layer_mut::<Tiles3dLayer>(id) {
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
            layer.feature_colors = colors.dyn_into::<js_sys::Function>().ok();
            layer.colors_version = layer.colors_version.wrapping_add(1).max(1);
        }
    }

    /// A box a 3D Tiles layer loads to its finest tiles, first, in view or not: west, south, east, north (degrees),
    /// bottom and top (metres above the ellipsoid); empty for none
    #[wasm_bindgen(js_name = setTiles3dFocus)]
    pub fn set_tiles3d_focus(&mut self, id: u32, focus: &[f64]) {
        if let Some(layer) = self.layer_mut::<Tiles3dLayer>(id) {
            layer.focus = match *focus {
                [west, south, east, north, bottom, top] => {
                    // A layer of altitudes: its tiles stand at them, lowered by the geoid from the box's heights
                    let geoid = if layer.geoid {
                        isard_geodesy::geoid::height(f64::midpoint(west, east), f64::midpoint(south, north))
                    } else {
                        0.0
                    };

                    Some(isard_map::camera::volumes::Focus {
                        west,
                        south,
                        east,
                        north,
                        bottom: bottom - geoid,
                        top: top - geoid,
                    })
                }
                _ => None,
            };
            layer.focus_selected = false;
        }
        (self.redraw)();
    }

    /// The tiles of a 3D Tiles layer's focus box still to load at the last frame; undefined before its root tileset
    #[must_use]
    #[wasm_bindgen(js_name = tiles3dFocusPending)]
    pub fn tiles3d_focus_pending(&self, id: u32) -> Option<u32> {
        self.layer::<Tiles3dLayer>(id)
            .and_then(|layer| layer.focus_pending())
            .map(|n| n as u32)
    }

    /// The box of a 3D Tiles layer's root tile, about its bounding sphere: west, south, east, north (degrees), bottom
    /// and top (metres above the ellipsoid); undefined before its root tileset
    #[must_use]
    #[wasm_bindgen(js_name = tiles3dBounds)]
    pub fn tiles3d_bounds(&self, id: u32) -> Option<Vec<f64>> {
        let layer = self.layer::<Tiles3dLayer>(id)?;
        let root = layer.root_volume()?;
        let [lon, lat, height] = root.center.to_array();
        let geoid = if layer.geoid {
            isard_geodesy::geoid::height(lon, lat)
        } else {
            0.0
        };
        let radius = root.radius;
        let metres_per_degree = 111_320.0;
        let dlon = radius / (metres_per_degree * lat.to_radians().cos().max(0.01));
        let dlat = radius / metres_per_degree;

        Some(vec![
            lon - dlon,
            (lat - dlat).max(-90.0),
            lon + dlon,
            (lat + dlat).min(90.0),
            height + geoid - radius,
            height + geoid + radius,
        ])
    }

    /// Whether the walls of a 3D Tiles layer's untextured meshes show their windows: glass by day, some lit at night
    #[wasm_bindgen(js_name = setTiles3dFacades)]
    pub fn set_tiles3d_facades(&mut self, id: u32, facades: bool) {
        if let Some(layer) = self.layer_mut::<Tiles3dLayer>(id) {
            layer.facades = facades;
        }
    }

    /// Whether a 3D Tiles layer's opaque images are compressed for the GPU in the workers (BC1 or ETC1, an eighth of
    /// RGBA8's memory), for the tiles it loads from now on
    #[wasm_bindgen(js_name = setTiles3dCompressTextures)]
    pub fn set_tiles3d_compress_textures(&mut self, id: u32, compress: bool) {
        if let Some(layer) = self.layer_mut::<Tiles3dLayer>(id) {
            layer.compress_textures = compress;
        }
    }

    /// The feature of a picked handle (`pick`'s index on a 3D Tiles layer): `[properties, feature]`, its properties
    /// (undefined when its tile has none) and its index in its tile; undefined if the handle is not of the last picking
    /// pass
    #[cfg(target_arch = "wasm32")]
    #[wasm_bindgen(js_name = tiles3dFeature, unchecked_return_type = "[properties: Record<string, unknown> | undefined, feature: number] | undefined")]
    #[must_use]
    pub fn tiles3d_feature(&self, id: u32, index: u32) -> JsValue {
        let Some((mesh, feature)) = self
            .layer::<Tiles3dLayer>(id)
            .and_then(|layer| layer.picked_feature(index))
        else {
            return JsValue::UNDEFINED;
        };
        let properties = mesh.properties.as_ref().map_or(JsValue::UNDEFINED, |list| {
            js_sys::Reflect::get_u32(list, feature).unwrap_or(JsValue::UNDEFINED)
        });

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
            .and_then(|layer| layer.find(matches))
            .map_or(JsValue::UNDEFINED, |(properties, feature)| {
                js_sys::Array::of2(&properties, &JsValue::from(feature)).into()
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
        self.map.tiles3d_tasks.borrow_mut().set_host(host);
    }

    /// The colors of a 3D Tiles layer's features (`setTiles3dFeatureColors`): from a tile's features' properties and
    /// their count, RGBA for each feature (alpha 0: the layer's color, 1/255: hidden); asked again for every tile when
    /// set again; None: the layer's color for all
    pub fn set_tiles3d_feature_colors(&mut self, id: u32, colors: Option<super::FeatureColors>) {
        if let Some(layer) = self.layer_mut::<Tiles3dLayer>(id) {
            layer.feature_colors = colors;
            layer.colors_version = layer.colors_version.wrapping_add(1).max(1);
        }
    }

    /// The feature of a picked handle (`pick`'s index on a 3D Tiles layer, `tiles3dFeature`): its tile's properties
    /// (none when its tile has none) and its index in its tile; None if the handle is not of the last picking pass
    #[must_use]
    pub fn tiles3d_feature(
        &self,
        id: u32,
        index: u32,
    ) -> Option<(
        Option<std::rc::Rc<isard_layers::city::tiles3d::metadata::Properties>>,
        u32,
    )> {
        let (mesh, feature) = self.layer::<Tiles3dLayer>(id)?.picked_feature(index)?;

        Some((mesh.properties.clone(), feature))
    }

    /// The first feature of a 3D Tiles layer's tiles drawn that `matches` takes (its tile's properties, its row), the
    /// finest tiles first (`tiles3dFind`): its tile's properties and its index in its tile
    #[must_use]
    pub fn tiles3d_find(
        &self,
        id: u32,
        matches: &dyn Fn(&isard_layers::city::tiles3d::metadata::Properties, usize) -> bool,
    ) -> Option<(std::rc::Rc<isard_layers::city::tiles3d::metadata::Properties>, u32)> {
        self.layer::<Tiles3dLayer>(id)?.find(matches)
    }

    /// Counters of a 3D Tiles layer's last frame (`tiles3dStats`)
    #[must_use]
    pub fn tiles3d_stats(&self, id: u32) -> Option<super::Tiles3dStats> {
        self.layer::<Tiles3dLayer>(id).map(|layer| layer.stats)
    }
}
