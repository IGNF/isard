//! The JavaScript API of the 3D Tiles layers: the pool of decoding workers, the page's host of the contents' tasks
//! (`Tiles3dTaskHost`) and their arrivals, the GPU's texture formats, the layer added and styled, a picked feature and
//! the layer's counters. Natively, the layer added and styled (the workers,
//! the features' properties and colors are the page's).

use super::Tiles3dLayer;
use crate::engine::Engine;
#[cfg(target_arch = "wasm32")]
use crate::js;
#[cfg(target_arch = "wasm32")]
use wasm_bindgen::JsCast;
use wasm_bindgen::prelude::*;

#[cfg(target_arch = "wasm32")]
#[wasm_bindgen(typescript_custom_section)]
const TYPES: &str = r#"
/** The page's side of the 3D Tiles contents' tasks (`setTiles3dTasks`): its decoding workers */
export interface Tiles3dTaskHost {
  /** Runs task `request` (`input`: `Tiles3dTask::to_bytes`, a view of the engine's memory valid during the call only:
   * copied to be kept or posted): its words and the images prepared for the GPU given back by `tiles3dArrived`, a
   * failure by `tiles3dFailed` */
  start(request: number, input: Uint8Array<ArrayBuffer>): void;
  /** Task `request` is no longer wanted: aborted, nothing given back */
  cancel(request: number): void;
}

/** What the engine expects from a pool of decoding workers (`Engine.setTileLoader`) */
export interface TileLoaderLike {
  abort(id: number): void;
  /**
   * The points of a COPC node: its LAZ chunk (`size` bytes at `offset` of the file at `url`, a range request), the
   * data of the file's LAZ VLR, its layout (format, record length, scale, offset), the grid positioning its points
   * and its point count; resolves with its vertices (20 bytes each: x, y, z (f32) about the grid's anchor, RGB, a
   * normal)
   */
  loadPoints?(
    id: number,
    url: string,
    offset: number,
    size: number,
    laz: Uint8Array,
    layout: Float64Array,
    grid: Float64Array,
    count: number,
    priority?: 'high' | 'low',
  ): Promise<Uint8Array<ArrayBuffer>>;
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
#[wasm_bindgen]
extern "C" {
    /// The page's side of the 3D Tiles contents' tasks (`setTiles3dTasks`): its decoding workers
    pub type Tiles3dTaskHost;

    /// Runs task `request` on a decoding worker
    #[wasm_bindgen(method)]
    fn start(this: &Tiles3dTaskHost, request: u32, input: &[u8]);

    /// Task `request` is no longer wanted: aborted
    #[wasm_bindgen(method)]
    fn cancel(this: &Tiles3dTaskHost, request: u32);
}

/// `Tasks` on the page's decoding workers: each task numbered as one request of the worker pool (`next_request`, which
/// the models share), its result given back through the page's own call (`tiles3dArrived`, `tiles3dFailed`)
#[cfg(target_arch = "wasm32")]
struct PageTiles3dTasks(Tiles3dTaskHost);

#[cfg(target_arch = "wasm32")]
impl isard_system::Tasks for PageTiles3dTasks {
    fn broadcast(&mut self, _version: u32, _state: &[u8]) {}

    fn start(&mut self, task: isard_system::Task) {
        self.0.start(task.id, &task.input);
    }

    fn cancel(&mut self, id: u32) {
        self.0.cancel(id);
    }

    fn forget(&mut self, _id: u32) {}

    fn finished(&mut self) -> Vec<(u32, isard_system::Output)> {
        Vec::new()
    }
}

#[cfg(target_arch = "wasm32")]
#[wasm_bindgen]
impl Engine {
    /// Where the 3D Tiles layers' contents are downloaded and decoded: the page's decoding workers (or the page itself
    /// without them), through `host`. Without it a 3D Tiles layer stays empty, said once
    #[wasm_bindgen(js_name = setTiles3dTasks)]
    pub fn set_tiles3d_tasks(&mut self, host: Tiles3dTaskHost) {
        self.map
            .tiles3d_tasks
            .borrow_mut()
            .set_host(Box::new(PageTiles3dTasks(host)));
    }

    /// Task `request` of a 3D Tiles content finished (`Tiles3dTaskHost.start`): its words (`Loaded::to_words`) and the
    /// images the worker prepared for its tile, one per index of its mesh's images (an `ImageBitmap`, a
    /// `CompressedTexture`, or null for one that could not be read), taken in by the next frame; the images closed when
    /// no layer waits for it any more
    #[wasm_bindgen(js_name = tiles3dArrived)]
    pub fn tiles3d_arrived(
        &mut self,
        request: u32,
        words: Box<[u64]>,
        #[wasm_bindgen(unchecked_param_type = "(ImageBitmap | import('./isard_ktx2.js').CompressedTexture | null)[]")]
        images: js_sys::Array,
    ) {
        let mut images = Some(images);

        for (_, slot) in self.map.layers.iter_mut() {
            let isard_engine::map::Slot::Layer(layer) = slot else {
                continue;
            };
            let layer: &mut dyn std::any::Any = layer.as_mut();

            if let Some(tiles) = layer.downcast_mut::<Tiles3dLayer>()
                && let Some(given) = images.take()
            {
                images = tiles.images_prepared(request, given).err();
            }
        }
        if let Some(images) = images {
            isard_engine::tiles3d::close(&images);
        }
        self.map.tiles3d_tasks.borrow_mut().arrived(request, Ok(words));
        (self.redraw)();
    }

    /// Task `request` of a 3D Tiles content failed (`Tiles3dTaskHost.start`): asked again after a pause
    #[wasm_bindgen(js_name = tiles3dFailed)]
    pub fn tiles3d_failed(&mut self, request: u32, error: String) {
        self.map.tiles3d_tasks.borrow_mut().arrived(request, Err(error));
        (self.redraw)();
    }
}

#[wasm_bindgen]
impl Engine {
    /// Pool of the decoding workers: their `loadPoints`, `decodeImage` and `abort` (`TileLoaderLike`), for the point
    /// clouds and the raster tiles whose edges are read (the orthophotos padded with white, `raster::blank`)
    #[cfg(target_arch = "wasm32")]
    #[wasm_bindgen(js_name = setTileLoader)]
    pub fn set_tile_loader(&mut self, #[wasm_bindgen(unchecked_param_type = "TileLoaderLike | null")] loader: JsValue) {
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
    /// `compress_textures` (default true): its opaque images compressed for the GPU in the workers (BC1 or ETC1, an
    /// eighth of RGBA8's memory). `splats` (`map.addSplats`): the URL is a file of Gaussian splats, not a tileset, placed
    /// by this JSON of `SplatsOptions`' placing fields (`city::splats::Placement`).
    ///
    /// The tileset is read later: a bad one leaves the layer empty
    ///
    /// # Errors
    ///
    /// The browser refused to create the 3D Tiles' pipelines, made with the first layer (`gpu::catching`); `splats` is
    /// not a placement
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
        let gpu = (&self.gpu.device, &self.gpu.queue, self.shared.as_ref());
        let mut layer = crate::render::catching(|| {
            Tiles3dLayer::new(gpu, url, max_error, self.map.tiles3d_tasks.clone(), &self.redraw)
        })?;

        if let Some(placement) = placement {
            layer.place_splats(&placement);
        }
        layer.geoid = geoid.unwrap_or(false);
        layer.compress_textures = compress_textures.unwrap_or(true);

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

    /// The tiles of a 3D Tiles layer's focus box still to load at the last frame (0 without a box); undefined before a
    /// frame selected them with its box, or before its root tileset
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
        let properties = mesh.properties.as_deref().map_or(JsValue::UNDEFINED, |properties| {
            isard_engine::tiles3d::feature_js(properties, feature as usize)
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
