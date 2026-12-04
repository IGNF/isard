//! The JavaScript API of the vector layers, and the tiles installed as the vector tiles module made them ready

use super::VectorLayer;
use crate::engine::Engine;
use isard_graphic_engine::renderer::feature_texels_of_floats;
use isard_layers::vector_tiles::rules::{is_street, rules};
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
    /// An empty layer of vector tiles drawn as geometry: its style layers come with `setVectorStyleLayers`, its tiles
    /// with `vectorTileArrived`
    ///
    /// # Errors
    ///
    /// Never in practice: the layer starts empty
    #[wasm_bindgen(js_name = addVectorTiles)]
    pub fn add_vector_tiles(&mut self) -> Result<u32, crate::host::Error> {
        let layer = VectorLayer::new(&self.gpu.device, &self.shared, self.redraw.clone());

        Ok(self.add_layer(Box::new(layer)))
    }

    /// The style layers of a vector tile layer, in drawing order: `layers` a style's `layers` array as JSON text,
    /// each drawn as vectors (a fill, background, line, circle or fill-extrusion), their values of the zoom alone
    /// (opacity, caps, joins, translation, dashes) followed at each frame's zoom; layer `i`'s lines glow at night
    /// when `lit[i]` is not 0, or, `lit` empty, when the layer draws streets (`isStreet`)
    ///
    /// # Errors
    ///
    /// `layers` is not a JSON array of layers drawn as vectors, or `lit` neither empty nor a number per layer
    #[wasm_bindgen(js_name = setVectorStyleLayers)]
    pub fn set_vector_style_layers(&mut self, id: u32, layers: &str, lit: &[u8]) -> Result<(), crate::host::Error> {
        let rules = rules(layers, lit).map_err(|e| format!("isard: setVectorStyleLayers: {e}"))?;

        self.map.set_vector_style_layers(id, rules);

        Ok(())
    }

    /// Whether a vector tile layer is shown at all (`setVisible`), and whether its fills and lines are draped by a
    /// raster layer in their place over the relief (then not drawn as geometry)
    #[wasm_bindgen(js_name = setVectorLayerShown)]
    pub fn set_vector_layer_shown(&mut self, id: u32, shown: bool, flat_draped: bool) {
        self.map.set_vector_layer_shown(id, shown, flat_draped);
    }

    /// The styles of the features of tile `key` of a vector tile layer, as the vector tiles module evaluates them
    /// (`styleVectorTile`'s `styles`: `isard_data::style::TileStyles::to_floats`), their patterns' places in the icon
    /// atlas (five numbers per pattern of the tile, by its index: x, y, width, height in texels, pixels per CSS pixel;
    /// zeros for one the atlas lacks); ignored if they are not the tile's features. A tile waiting for its upload
    /// takes them with it
    #[wasm_bindgen(js_name = setVectorTileStyles)]
    pub fn set_vector_tile_styles(&mut self, id: u32, key: u32, styles: &[f32], places: &[f32]) {
        if self.map.restyle_arrived_vector_tile(id, key, styles, places) {
            return;
        }
        // Packed from the floats where they are: no list of the styles made first
        let Some(texels) = feature_texels_of_floats(styles, places.as_chunks::<5>().0) else {
            return;
        };
        let shared = self.shared.clone();

        self.map.set_vector_tile_texels(&shared.memory, (id, key), &texels);
    }

    /// Tile `key` of a vector tile layer as its task prepared it (`isard_layers::vector_tiles::task::run`, the basemap
    /// workers' `packed`, with its source tile's MVT bytes if the task asked for them), uploaded by a coming frame
    /// within its budget; where its patterns are in the icon atlas (five numbers per pattern of the tile, by its index:
    /// x, y, width, height in texels, pixels per CSS pixel; zeros for one the atlas lacks). False, dropped, if the
    /// layer no longer waits for it (cancelled meanwhile)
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
            .vector_tile_arrived(id, key, packed, places)
            .map_err(|e| format!("isard: vectorTileArrived: {e}"))?;

        (self.redraw)();

        Ok(taken)
    }

    /// The style a vector tile layer's tiles are prepared under, broadcast once to its tasks (`setVectorTileTasks`
    /// first): its style layers drawn (JSON, those the workers cut: draped fills and lines filtered out), its source's
    /// tile URL (`{z}`, `{x}`, `{y}`) and deepest level `maxzoom`, its buildings' roofs (`"data"`, `"generated"`,
    /// `"flat"`); the tiles asked from now on are cut under it
    ///
    /// # Errors
    ///
    /// `roofs` is not one of the three
    #[wasm_bindgen(js_name = setVectorTileStyle)]
    pub fn set_vector_tile_style(
        &mut self,
        id: u32,
        layers: &str,
        tiles: &str,
        maxzoom: u8,
        roofs: &str,
    ) -> Result<(), crate::host::Error> {
        use isard_layers::city::RoofMode;

        let roofs = match roofs {
            "data" => RoofMode::Data,
            "generated" => RoofMode::Generated,
            "flat" => RoofMode::Flat,
            _ => {
                return Err(crate::host::Error::from(format!(
                    "isard: setVectorTileStyle: roofs \"{roofs}\" is not \"data\", \"generated\" or \"flat\""
                )));
            }
        };

        self.map.set_vector_tile_style(id, layers, (tiles, maxzoom), roofs);

        Ok(())
    }

    /// Streams the tiles of a vector tile layer from now on: those of levels `first_level` (the source's first with
    /// content) to `deepest` (past the source's deepest level, cut from its tiles), as far toward the horizon as
    /// `reach` times the screen center's distance. Called again (a new quality's reach), its tiles are kept. Each frame
    /// then hands the tiles to prepare to the layer's tasks (`setVectorTileTasks`)
    #[wasm_bindgen(js_name = setVectorTileLoading)]
    pub fn set_vector_tile_loading(&mut self, id: u32, first_level: u8, deepest: u8, reach: f64) {
        let source = isard_layers::vector_tiles::source::VectorTileSource { first_level, deepest };

        self.map.set_vector_tile_loading(id, source, reach);
        (self.redraw)();
    }

    /// The tile `key` of a vector tile layer, asked for by its loader, failed to come (a download, a trap of the
    /// worker's module): asked again after a pause, its parent drawn meanwhile
    #[wasm_bindgen(js_name = vectorTileFailed)]
    pub fn vector_tile_failed(&mut self, id: u32, key: u32) {
        self.map.vector_tile_failed(id, key, crate::host::now());
        (self.redraw)();
    }

    /// The tiles of a vector tile layer are out of date: all of them (`all`: cut again, those drawn staying until
    /// their new cut is there), or only those kept out of view (restyled: they would come back with the former style)
    #[wasm_bindgen(js_name = forgetVectorTiles)]
    pub fn forget_vector_tiles(&mut self, id: u32, all: bool) {
        self.map.forget_vector_tiles(id, all);
        (self.redraw)();
    }

    /// The keys of the tiles a vector tile layer draws, in their order (the picking numbers their features so)
    #[wasm_bindgen(js_name = vectorTilesDrawn)]
    #[must_use]
    pub fn vector_tiles_drawn(&self, id: u32) -> Vec<u32> {
        self.layer::<VectorLayer>(id)
            .map(|layer| layer.tiles.iter().map(|(key, _, _)| key).collect())
            .unwrap_or_default()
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
        use isard_layers::vector_tiles::pick::Property;

        let Some((sublayer, feature)) = self
            .map
            .vector_feature(id, (node, index))
            .map_err(|error| crate::host::Error::from(error.to_string()))?
        else {
            return Ok(JsValue::UNDEFINED);
        };
        let properties = js_sys::Object::new();

        for (key, value) in &feature.properties {
            let value = match value {
                Property::String(text) => JsValue::from_str(text),
                Property::Number(number) => JsValue::from_f64(*number),
                Property::Bool(flag) => JsValue::from_bool(*flag),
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
        use isard_layers::vector_tiles::{source::key_tile, task::VectorTileTask};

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
        self.map.set_vector_tile_tasks(id, Box::new(PageTasks(host)));
    }
}

/// Natively, the application gives the threads the tiles are prepared on
#[cfg(not(target_arch = "wasm32"))]
impl Engine {
    /// Where the tiles of vector tile layer `id` are prepared (`isard_system::native::threads::Threads`)
    pub fn set_vector_tile_tasks(&mut self, id: u32, tasks: Box<dyn isard_system::Tasks>) {
        self.map.set_vector_tile_tasks(id, tasks);
    }

    /// The style the tiles of vector tile layer `id` are prepared under (the page's `setVectorTileStyle`, its roofs
    /// typed)
    pub fn set_vector_tile_style_natively(
        &mut self,
        id: u32,
        layers: &str,
        source: (&str, u8),
        roofs: isard_layers::city::RoofMode,
    ) {
        self.map.set_vector_tile_style(id, layers, source, roofs);
        (self.redraw)();
    }

    /// Whether vector tiles are on their way: asked of their tasks, or come and not uploaded yet
    #[must_use]
    pub fn vector_tiles_loading(&self) -> bool {
        self.map.vector_tiles_loading()
    }

    /// Feature `index` of tile `node` of vector tile layer `id`, as a picking answered it (`take_pick`'s hit): its
    /// style layer's index and the feature read from the tile's source tile; None for a tile let go since (the page's
    /// `vectorFeature`)
    ///
    /// # Errors
    ///
    /// The source tile is malformed
    pub fn vector_feature(
        &mut self,
        id: u32,
        node: u32,
        index: u32,
    ) -> Result<Option<(usize, isard_layers::vector_tiles::pick::PickedFeature)>, isard_layers::vector_tiles::mvt::Error>
    {
        self.map.vector_feature(id, (node, index))
    }
}
