//! The JavaScript API of the vector layers, and the tiles installed as the vector tiles module made them ready

use super::VectorLayer;
use crate::engine::Engine;
use isard_layers::maplibre_style::json::Json;
use isard_layers::vector_tiles::layer::{Group, VectorTileLayer};
use isard_layers::vector_tiles::rules::is_street;
use wasm_bindgen::prelude::*;

/// Whether the style layer of id `id` draws streets, which glow at night by default (`vectors({ streets })`) and are
/// lit by `lamps()`: its id names a road, not its casing, a railway, a path or a tunnel
#[wasm_bindgen(js_name = isStreet)]
#[must_use]
pub fn street(id: &str) -> bool {
    is_street(id)
}

#[wasm_bindgen]
impl Engine {
    /// An empty layer of vector tiles drawn as geometry: its style comes with `setVectorTileLayer`, its tiles
    /// with `vectorTileArrived`
    ///
    /// # Errors
    ///
    /// Never in practice: the layer starts empty
    #[wasm_bindgen(js_name = addVectorTiles)]
    pub fn add_vector_tiles(&mut self) -> Result<u32, crate::host::Error> {
        let layer = VectorLayer::new(&self.shared);

        let id = self.map.layers.add(Box::new(layer));

        self.map.vector_tiles.add(id);

        Ok(id)
    }

    /// The style of a vector tile layer: `layers` the style layers it draws (a style's `layers` array as JSON text,
    /// each a fill, background, line, circle or fill-extrusion), their values of the zoom alone (opacity, caps, joins,
    /// translation, dashes) followed at each frame's zoom; layer `i`'s lines glow at night when `lit[i]` is not 0, or,
    /// `lit` empty, when the layer draws streets (`isStreet`); its tiles cut from the source's tile URL `tiles` (`{z}`,
    /// `{x}`, `{y}`) and deepest level `maxzoom`, their buildings' roofs made as `roofs` says (`"data"`, `"generated"`,
    /// `"flat"`); `labels`, its tiles' labels if it has some (`VectorTileLayer::with_labels`: a JSON object of the
    /// style's symbol and fill-extrusion layers, its glyphs URL, its sprites' indexes, whether a label in a building
    /// stands on its roof), shown by `setVectorTileLabels`. Broadcast to its tasks, the tiles asked from now on cut
    /// under it
    ///
    /// # Errors
    ///
    /// `layers` is not a JSON array of layers drawn as vectors, `lit` neither empty nor a number per layer, or `roofs`
    /// not one of the three
    #[wasm_bindgen(js_name = setVectorTileLayer)]
    #[expect(
        clippy::too_many_arguments,
        reason = "a wasm-bindgen export: its arguments are the JavaScript API"
    )]
    pub fn set_vector_tile_layer(
        &mut self,
        id: u32,
        layers: &str,
        lit: &[u8],
        tiles: &str,
        maxzoom: u8,
        roofs: &str,
        labels: Option<String>,
    ) -> Result<(), crate::host::Error> {
        use isard_layers::city::RoofMode;

        let error = |e: String| crate::host::Error::from(format!("isard: setVectorTileLayer: {e}"));
        let roofs = match roofs {
            "data" => RoofMode::Data,
            "generated" => RoofMode::Generated,
            "flat" => RoofMode::Flat,
            _ => {
                return Err(error(format!(
                    "roofs \"{roofs}\" is not \"data\", \"generated\" or \"flat\""
                )));
            }
        };
        let layer = VectorTileLayer::new(layers, lit, (tiles, maxzoom), roofs).map_err(error)?;
        let layer = match labels {
            Some(labels) => layer.with_labels(labels),
            None => layer,
        };

        self.map
            .vector_tiles
            .set_layer(&mut self.map.layers, id, layer)
            .map_err(error)?;
        (self.redraw)();

        Ok(())
    }

    /// The labels of the style a vector tile layer has (as `setVectorTileLayer`'s `labels`), come after it, their
    /// sprites loaded meanwhile: its tiles stay, a labels task of each brings its labels; in place of other labels, its
    /// tiles are cut again
    #[wasm_bindgen(js_name = setVectorTileLabelStyle)]
    pub fn set_vector_tile_label_style(&mut self, id: u32, labels: String) {
        self.map.vector_tiles.set_label_style(&mut self.map.layers, id, labels);
        (self.redraw)();
    }

    /// Paint property `name` of style layer `layer` of a vector tile layer set to `value` (JSON text; `null`: its
    /// default), as MapLibre's `setPaintProperty`: its tiles restyled, or cut again for an outline added or taken away
    ///
    /// # Errors
    ///
    /// `value` is not JSON, or the layer draws no style layer `layer`
    #[wasm_bindgen(js_name = setVectorPaintProperty)]
    pub fn set_vector_paint_property(
        &mut self,
        id: u32,
        layer: &str,
        name: &str,
        value: &str,
    ) -> Result<(), crate::host::Error> {
        self.set_vector_property(id, (Group::Paint, layer, name), value)
            .map_err(|e| crate::host::Error::from(format!("isard: setVectorPaintProperty: {e}")))
    }

    /// Layout property `name` of style layer `layer` of a vector tile layer set to `value` (JSON text; `null`: its
    /// default), as MapLibre's `setLayoutProperty`: `visibility` shown or hidden at once, the others restyle its tiles
    ///
    /// # Errors
    ///
    /// `value` is not JSON, or the layer draws no style layer `layer`
    #[wasm_bindgen(js_name = setVectorLayoutProperty)]
    pub fn set_vector_layout_property(
        &mut self,
        id: u32,
        layer: &str,
        name: &str,
        value: &str,
    ) -> Result<(), crate::host::Error> {
        self.set_vector_property(id, (Group::Layout, layer, name), value)
            .map_err(|e| crate::host::Error::from(format!("isard: setVectorLayoutProperty: {e}")))
    }

    /// Whether a vector tile layer is shown at all (`setVisible`)
    #[wasm_bindgen(js_name = setVectorLayerShown)]
    pub fn set_vector_layer_shown(&mut self, id: u32, shown: bool) {
        if let Some(layer) = self
            .map
            .layers
            .scene_layer_mut::<isard_layers::vector_tiles::drawn::VectorLayer>(id)
        {
            layer.shown = shown;
        }
        (self.redraw)();
    }

    /// The opacity of a vector tile layer as a whole, from 0 to 1 (`setOpacity`): its fills and lines, drawn into the
    /// ground's pages, shown through as one image; its buildings and circles keep theirs
    #[wasm_bindgen(js_name = setVectorLayerOpacity)]
    pub fn set_vector_layer_opacity(&mut self, id: u32, opacity: f32) {
        if let Some(layer) = self
            .map
            .layers
            .scene_layer_mut::<isard_layers::vector_tiles::drawn::VectorLayer>(id)
        {
            layer.set_opacity(opacity);
        }
        (self.redraw)();
    }

    /// The first `under` style layers of a vector tile layer are drawn under the raster layers of the ground they
    /// are over, not over them: the backgrounds of a style before its `raster` layers, which are raster layers of
    /// the map placed under the vector layer
    #[wasm_bindgen(js_name = setVectorLayerUnder)]
    pub fn set_vector_layer_under(&mut self, id: u32, under: u32) {
        if let Some(layer) = self
            .map
            .layers
            .scene_layer_mut::<isard_layers::vector_tiles::drawn::VectorLayer>(id)
        {
            layer.under = under as usize;
        }
        (self.redraw)();
    }

    /// Whether the picking answers a vector tile layer's features (`pickFeature`, `'hoverfeature'`): false for the
    /// map's basemap and the vector archives, which are a backdrop
    #[wasm_bindgen(js_name = setVectorLayerPickable)]
    pub fn set_vector_layer_pickable(&mut self, id: u32, pickable: bool) {
        if let Some(layer) = self
            .map
            .layers
            .scene_layer_mut::<isard_layers::vector_tiles::drawn::VectorLayer>(id)
        {
            layer.pickable = pickable;
        }
        (self.redraw)();
    }

    /// Tile `key` of a vector tile layer as its task prepared it (`isard_layers::vector_tiles::task::run`, the basemap
    /// workers' `packed`, with its source tile's MVT bytes if the task asked for them), uploaded by a coming frame
    /// within its budget; where its patterns are in the icon atlas (five numbers per pattern of the tile, by its index:
    /// x, y, width, height in texels, pixels per CSS pixel; zeros for one the atlas lacks: `patternPlaces`). False,
    /// dropped, if the layer no longer waits for it (cancelled meanwhile)
    ///
    /// # Errors
    ///
    /// `packed` is not a packed tile
    #[wasm_bindgen(js_name = vectorTileArrived)]
    pub fn vector_tile_arrived(
        &mut self,
        id: u32,
        key: u32,
        packed: Box<[u64]>,
        places: Vec<f32>,
    ) -> Result<bool, crate::host::Error> {
        let taken = self
            .map
            .vector_tiles
            .arrived(&self.map.layers, id, key, packed, places)
            .map_err(|e| format!("isard: vectorTileArrived: {e}"))?;

        (self.redraw)();

        Ok(taken)
    }

    /// Streams the tiles of a vector tile layer from now on: those of levels `first_level` (the source's first with
    /// content) down to the source's deepest level `max_zoom`, then cut from its tiles down to
    /// `vector_tiles::source::OVERZOOM_LEVEL`, as far toward the horizon as
    /// `reach` times the screen center's distance. Called again (a new quality's reach), its tiles are kept. Each frame
    /// then hands the tiles to prepare to the layer's tasks (`setVectorTileTasks`)
    #[wasm_bindgen(js_name = setVectorTileLoading)]
    pub fn set_vector_tile_loading(&mut self, id: u32, first_level: u8, max_zoom: u8, reach: f64) {
        let source = isard_layers::vector_tiles::source::VectorTileSource::new(first_level, max_zoom);

        self.map
            .vector_tiles
            .set_source(&mut self.map.layers, id, source, reach);
        (self.redraw)();
    }

    /// The tile `key` of a vector tile layer, asked for by its loader, failed to come (a download, a trap of the
    /// worker's module): asked again after a pause, its parent drawn meanwhile
    #[wasm_bindgen(js_name = vectorTileFailed)]
    pub fn vector_tile_failed(&mut self, id: u32, key: u32) {
        self.map
            .vector_tiles
            .failed(&mut self.map.layers, id, key, isard_system::platform::now());
        (self.redraw)();
    }

    /// The keys of the tiles a vector tile layer draws, in their order (the picking numbers their features so)
    #[wasm_bindgen(js_name = vectorTilesDrawn)]
    #[must_use]
    pub fn vector_tiles_drawn(&self, id: u32) -> Vec<u32> {
        self.layer::<VectorLayer>(id)
            .map(|layer| layer.scene.drawn().to_vec())
            .unwrap_or_default()
    }

    /// The tiles a vector tile layer draws, in their order: level, column and row each
    #[wasm_bindgen(js_name = vectorTileKeys)]
    #[must_use]
    pub fn vector_tile_keys(&self, id: u32) -> Vec<u32> {
        let Some(layer) = self.layer::<VectorLayer>(id) else {
            return Vec::new();
        };
        let tree = layer.scene.streaming.tree();

        layer
            .scene
            .drawn()
            .iter()
            .flat_map(|&node| {
                let (z, x, y) = isard_map::camera::tiles::key_tile(tree.key(node));

                [u32::from(z), x, y]
            })
            .collect()
    }

    /// A property of a style layer of vector tile layer `id` set (`setVectorPaintProperty`, `setVectorLayoutProperty`)
    fn set_vector_property(&mut self, id: u32, property: (Group, &str, &str), value: &str) -> Result<(), String> {
        let value = Json::parse(value).map_err(|e| format!("the value is not JSON (byte {})", e.at))?;

        self.map
            .vector_tiles
            .set_property(&mut self.map.layers, id, property, value)?;
        (self.redraw)();

        Ok(())
    }
}

#[wasm_bindgen(typescript_custom_section)]
const VECTOR_FEATURE: &str = r#"
/** A vector tile's feature picked, read from its source tile (`vectorFeature`) */
export interface VectorTileFeature {
  /** Its style layer's index among the layer's */
  sublayer: number;
  /** The source layer it was read from */
  sourceLayer: string;
  /** Its properties */
  properties: Record<string, string | number | boolean>;
}
"#;

/// The web adapter's exports of the vector layers: a picked feature as a JavaScript object
#[cfg(target_arch = "wasm32")]
#[wasm_bindgen]
impl Engine {
    /// Feature `index` of tile `node` of a vector tile layer, as a picking answered it (`pollPick`'s `hit`), read from
    /// the tile's source tile; undefined for a tile let go since
    ///
    /// # Errors
    ///
    /// The source tile is malformed
    #[wasm_bindgen(js_name = vectorFeature, unchecked_return_type = "VectorTileFeature | undefined")]
    pub fn vector_feature(&mut self, id: u32, node: u32, index: u32) -> Result<JsValue, crate::host::Error> {
        use isard_data::features::PropertyValue;

        let layer = self
            .map
            .layers
            .scene_layer::<isard_layers::vector_tiles::drawn::VectorLayer>(id);
        let Some((sublayer, feature)) = layer
            .map_or(Ok(None), |layer| layer.feature(node, index))
            .map_err(|error| crate::host::Error::from(error.to_string()))?
        else {
            return Ok(JsValue::UNDEFINED);
        };
        let properties = js_sys::Object::new();

        for (key, value) in &feature.properties {
            let value = match value {
                PropertyValue::Text(text) => JsValue::from_str(text),
                PropertyValue::Number(number) => JsValue::from_f64(*number),
                PropertyValue::Bool(flag) => JsValue::from_bool(*flag),
                PropertyValue::Null => JsValue::NULL,
            };

            js_sys::Reflect::set(&properties, &JsValue::from_str(key), &value)
                .map_err(|_| crate::host::Error::from("a property not set".to_owned()))?;
        }

        Ok(crate::js::object(&[
            ("sublayer", JsValue::from(sublayer as u32)),
            ("sourceLayer", JsValue::from_str(&feature.source_layer)),
            ("properties", properties.into()),
        ]))
    }
}

/// The page's side of a vector tile layer's `Tasks` (`isard_system::ports::tasks`): its basemap workers
#[cfg(target_arch = "wasm32")]
#[wasm_bindgen]
extern "C" {
    /// The page's host of a vector tile layer's tasks
    #[wasm_bindgen(typescript_type = "VectorTileTaskHost")]
    pub type VectorTileTaskHost;

    /// The style the tasks read from now on, `version`, sent to every worker
    #[wasm_bindgen(method)]
    fn broadcast(this: &VectorTileTaskHost, version: u32, style: &[u8]);

    /// Runs task `id` (`input`, read by the workers' module, a view to copy) on the worker of its source tile; `tiles`:
    /// its tile's level, column and row, then its source tile's; its result given back by `vectorTileArrived`, or
    /// `vectorTileFailed`
    #[wasm_bindgen(method)]
    fn start(this: &VectorTileTaskHost, id: u32, input: &[u8], tiles: &[u32], urgent: bool);

    /// Task `id` is no longer wanted: its request aborted
    #[wasm_bindgen(method)]
    fn cancel(this: &VectorTileTaskHost, id: u32);

    /// The tile of task `id` was let go by the engine: what the page kept of it goes too
    #[wasm_bindgen(method)]
    fn forget(this: &VectorTileTaskHost, id: u32);
}

#[cfg(target_arch = "wasm32")]
#[wasm_bindgen(typescript_custom_section)]
const VECTOR_TILE_TASK_HOST: &str = r#"
/** The page's side of a vector tile layer's tasks (`setVectorTileTasks`): its basemap workers */
export interface VectorTileTaskHost {
  /** The style the tasks read from now on, `version`, sent to every worker */
  broadcast(version: number, style: Uint8Array): void;
  /** Runs task `id` (`input`: a view of the engine's memory, copied if kept) on the worker of its source tile; `tiles`:
   * its tile's level, column and row, then its source tile's; its result given back by `vectorTileArrived`, or
   * `vectorTileFailed` */
  start(id: number, input: Uint8Array, tiles: Uint32Array, urgent: boolean): void;
  /** Task `id` is no longer wanted: its request aborted */
  cancel(id: number): void;
  /** The tile of task `id` was let go by the engine: what the page kept of it goes too */
  forget(id: number): void;
}
"#;

/// `Tasks` on the page's workers: each result comes back through the page's own call (`vectorTileArrived`)
#[cfg(target_arch = "wasm32")]
struct PageTasks(VectorTileTaskHost);

#[cfg(target_arch = "wasm32")]
impl isard_system::Tasks for PageTasks {
    fn broadcast(&mut self, version: u32, state: &[u8]) {
        self.0.broadcast(version, state);
    }

    fn start(&mut self, task: isard_system::Task) {
        use isard_layers::vector_tiles::task::VectorTileTask;
        use isard_map::camera::tiles::key_tile;

        // The engine made the input: the key of its tile cannot be wrong
        let (z, x, y) = VectorTileTask::from_bytes(&task.input).map_or((0, 0, 0), |t| t.tile());
        let (sz, sx, sy) = key_tile(task.affinity.unwrap_or_default());
        let urgent = task.priority == isard_system::Priority::High;

        self.0.start(
            task.id,
            &task.input,
            &[u32::from(z), x, y, u32::from(sz), sx, sy],
            urgent,
        );
    }

    fn cancel(&mut self, id: u32) {
        self.0.cancel(id);
    }

    fn forget(&mut self, id: u32) {
        self.0.forget(id);
    }

    fn finished(&mut self) -> Vec<(u32, isard_system::Output)> {
        Vec::new()
    }
}

#[cfg(target_arch = "wasm32")]
#[wasm_bindgen]
impl Engine {
    /// Where a vector tile layer's tiles are prepared: the page's basemap workers, through `host`
    #[wasm_bindgen(js_name = setVectorTileTasks)]
    pub fn set_vector_tile_tasks(&mut self, id: u32, host: VectorTileTaskHost) {
        self.map.vector_tiles.set_tasks(id, Box::new(PageTasks(host)));
    }

    /// The labels of a vector tile layer (its style's, `setVectorTileLayer`'s `labels`) shown in symbol layer
    /// `symbols`: those of its tiles drawn, joined by the frame each time they change, their icons the images of the
    /// sprites added under prefix `sprites` (`addSprite`)
    #[wasm_bindgen(js_name = setVectorTileLabels)]
    pub fn set_vector_tile_labels(&mut self, id: u32, symbols: u32, sprites: &str) {
        self.map.vector_tiles.set_labels(id, symbols, sprites);
        (self.redraw)();
    }
}

/// Natively, the application reaches the map's vector tile layers itself (the same calls as on Metal)
#[cfg(not(target_arch = "wasm32"))]
impl Engine {
    /// The loading of the map's vector tile layers (`isard_layers::vector_tiles::loading::VectorTileLoading`: their
    /// tasks given, the native threads, their style, their source) and the layers it reaches them in
    pub fn vector_tiles(
        &mut self,
    ) -> (
        &mut isard_layers::vector_tiles::loading::VectorTileLoading,
        &mut isard_engine::map::Layers<dyn crate::layer::Layer>,
    ) {
        (&mut self.map.vector_tiles, &mut self.map.layers)
    }

    /// The images of the vector styles' sprites, for the native application to add a style's
    pub fn sprites(&mut self) -> &mut isard_layers::maplibre_style::sprites::Sprites {
        &mut self.map.sprites
    }
}
