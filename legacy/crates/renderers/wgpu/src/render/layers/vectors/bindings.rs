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
    /// with `setVectorTileMesh`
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
    /// zeros for one the atlas lacks); ignored if they are not the tile's features
    #[wasm_bindgen(js_name = setVectorTileStyles)]
    pub fn set_vector_tile_styles(&mut self, id: u32, key: u32, styles: &[f32], places: &[f32]) {
        // Packed from the floats where they are: no list of the styles made first
        let Some(texels) = feature_texels_of_floats(styles, places.as_chunks::<5>().0) else {
            return;
        };
        let shared = self.shared.clone();

        self.map.set_vector_tile_texels(&shared.memory, (id, key), &texels);
    }

    /// The points of tile `key` of a vector tile layer, after the tile itself (`setVectorTileMesh`):
    /// Mercator, interleaved, each with its feature (styled as a circle's: a color, a radius and a stroke width, then the
    /// stroke's color), `start` the first point of each sublayer and the end; the circle sublayers draw theirs
    #[wasm_bindgen(js_name = setVectorTilePoints)]
    pub fn set_vector_tile_points(&mut self, id: u32, key: u32, points: &[f64], feature: &[u32], start: &[u32]) {
        let shared = self.shared.clone();

        if let Some(layer) = self.layer_mut::<VectorLayer>(id) {
            layer.set_points(&shared.memory, key, (points, feature, start));
        }
    }

    /// Adds or replaces tile `key` of a vector tile layer ready for the GPU, as the basemap workers make it (the
    /// vector tiles module): its polygons as for `addFills` (`fill_start`: the first polygon of each sublayer, and the
    /// end) (their prisms built here if drawn in relief while
    /// `prism` is false), the vertices of its fills (`shapes::Vertex` as bytes, each with its feature), their
    /// triangles, per sublayer its top cap and the rest of its prism (`fill_ranges`: four numbers, first and end of
    /// each), its line pieces (`vector_tiles::TilePiece` as bytes), the line table (feature and length of each line),
    /// per sublayer its pieces (`line_ranges`: first, end), the blocks of its extrusion sublayers (`extrusion::Block` as
    /// bytes), their triangles, per sublayer its blocks' triangles (`block_ranges`: first, end), the extent of its
    /// points (`bounds`: min x, min y, max x, max y), its features' sublayers (one each, the features of a sublayer after those of the one before).
    /// False, nothing installed, if the layer's streaming no longer wants it (cancelled meanwhile)
    ///
    /// # Errors
    ///
    /// Throws (to JavaScript) when the vertices, pieces or blocks are cut short, or when its features or lines need a
    /// table past the GPU's largest texture
    #[wasm_bindgen(js_name = setVectorTileMesh)]
    #[expect(
        clippy::too_many_arguments,
        reason = "a wasm-bindgen export: its arguments are the JavaScript API"
    )]
    pub fn set_vector_tile_mesh(
        &mut self,
        id: u32,
        key: u32,
        points: &[f64],
        ring_start: &[u32],
        polygon_start: &[u32],
        polygon_feature: &[u32],
        fill_start: &[u32],
        vertices: &[u8],
        indices: &[u32],
        fill_ranges: &[u32],
        prism: bool,
        pieces: &[u8],
        line_table: &[f32],
        line_ranges: &[u32],
        blocks: &[u8],
        block_indices: &[u32],
        block_ranges: &[u32],
        bounds: &[f64],
        feature_sublayer: &[u16],
    ) -> Result<bool, crate::host::Error> {
        let shared = self.shared.clone();

        self.map.set_vector_tile_mesh(
            &shared.memory,
            (id, key),
            &isard_engine::api::TileMesh {
                points,
                ring_start,
                polygon_start,
                polygon_feature,
                fill_start,
                vertices,
                indices,
                fill_ranges,
                prism,
                pieces,
                line_table,
                line_ranges,
                blocks,
                block_indices,
                block_ranges,
                bounds,
                feature_sublayer,
            },
        )
    }

    /// What tells the features of tile `key` of a vector tile layer apart for the picking, after `setVectorTileMesh`:
    /// its source tile's level, column and row and its MVT bytes (undefined: kept already, `hasVectorTileSource`), the
    /// source layers its style read and each feature's layer and index there (two numbers a feature, the vector tiles
    /// module's `features`); false when neither the tile nor its source is there (let go meanwhile)
    ///
    /// # Errors
    ///
    /// `sourceTile` is not three numbers
    #[wasm_bindgen(js_name = setVectorTileFeatures)]
    pub fn set_vector_tile_features(
        &mut self,
        id: u32,
        key: u32,
        source_tile: &[u32],
        source: Option<Box<[u8]>>,
        layer_names: Vec<String>,
        features: &[u32],
    ) -> Result<bool, crate::host::Error> {
        let &[z, x, y] = source_tile else {
            return Err(crate::host::Error::from(
                "setVectorTileFeatures: the source tile is three numbers, its level, column and row".to_owned(),
            ));
        };

        Ok(self.map.set_vector_tile_features(
            (id, key),
            ([z, x, y], source.map(std::sync::Arc::from)),
            layer_names,
            features,
        ))
    }

    /// Whether a vector tile layer keeps the bytes of its source tile at level `z`, column `x`, row `y` (a tile cut from
    /// it is there): they need not be given again (`setVectorTileFeatures`)
    #[wasm_bindgen(js_name = hasVectorTileSource)]
    pub fn has_vector_tile_source(&mut self, id: u32, z: u32, x: u32, y: u32) -> bool {
        self.map.has_vector_tile_source(id, [z, x, y])
    }

    /// Streams the tiles of a vector tile layer from now on: those of levels `first_level` (the source's first with
    /// content) to `deepest` (past the source's deepest level, cut from its tiles), as far toward the horizon as
    /// `reach` times the screen center's distance. Called again (a new quality's reach), its tiles are kept. Each frame
    /// then says which tiles to download (`setVectorTileLoader`'s loader; natively `takeVectorTileWork`)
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

/// What the engine asks of the page for the tiles of a vector tile layer (`setVectorTileLoader`)
#[cfg(target_arch = "wasm32")]
#[wasm_bindgen]
extern "C" {
    /// The page's loader of a vector tile layer's tiles
    #[wasm_bindgen(typescript_type = "VectorTileLoader")]
    pub type VectorTileLoader;

    /// Downloads and prepares tile `z/x/y`, given back under `key` (`setVectorTileMesh`, `vectorTileFailed`);
    /// `urgent`: among the first the view wants
    #[wasm_bindgen(method)]
    fn load(this: &VectorTileLoader, key: u32, z: u8, x: u32, y: u32, urgent: bool);

    /// The tile `key` is no longer wanted: its request aborted
    #[wasm_bindgen(method)]
    fn cancel(this: &VectorTileLoader, key: u32);

    /// The tile `key` was let go by the engine: what the page kept of it goes too
    #[wasm_bindgen(method)]
    fn unload(this: &VectorTileLoader, key: u32);
}

#[cfg(target_arch = "wasm32")]
#[wasm_bindgen(typescript_custom_section)]
const VECTOR_TILE_LOADER: &str = r#"
/** What loads the tiles of a vector tile layer (`setVectorTileLoader`) */
export interface VectorTileLoader {
  /** Downloads and prepares tile `z/x/y`, given back under `key` (`setVectorTileMesh`, `vectorTileFailed`) */
  load(key: number, z: number, x: number, y: number, urgent: boolean): void;
  /** The tile `key` is no longer wanted: its request aborted */
  cancel(key: number): void;
  /** The tile `key` was let go by the engine: what the page kept of it goes too */
  unload(key: number): void;
}
"#;

#[cfg(target_arch = "wasm32")]
#[wasm_bindgen]
impl Engine {
    /// What downloads and prepares the tiles of a vector tile layer (the page's basemap workers): asked after each
    /// frame for the tiles to load, cancel and let go
    #[wasm_bindgen(js_name = setVectorTileLoader)]
    pub fn set_vector_tile_loader(&mut self, id: u32, loader: VectorTileLoader) {
        self.vector_loaders.insert(id, loader);
    }

    /// Hands each vector tile layer's loader what the last frames asked (`take_vector_tile_work`); the loaders of the
    /// layers removed let go
    pub(crate) fn send_vector_tile_work(&mut self) {
        let map = &mut self.map;

        self.vector_loaders.retain(|&id, _| map.vector_tiles.contains_key(&id));
        for (&id, loader) in &self.vector_loaders {
            let work = map.take_vector_tile_work(id);

            for key in work.cancel {
                loader.cancel(key);
            }
            for key in work.unload {
                loader.unload(key);
            }
            for load in work.load {
                let (z, x, y) = isard_layers::vector_tiles::source::key_tile(load.key);

                loader.load(load.node, z, x, y, load.urgent);
            }
        }
    }
}

/// Natively, the application loads the tiles itself
#[cfg(not(target_arch = "wasm32"))]
impl Engine {
    /// What the frames since the last call ask of the application for the tiles of vector tile layer `id`
    #[must_use]
    pub fn take_vector_tile_work(&mut self, id: u32) -> isard_graphic_engine::streaming::Work {
        self.map.take_vector_tile_work(id)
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
