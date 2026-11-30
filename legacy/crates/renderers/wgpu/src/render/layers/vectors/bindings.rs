//! The JavaScript API of the vector layers, and the tiles installed as the vector tiles module made them ready

use super::VectorLayer;
use crate::engine::Engine;
use isard_core::cartography::vector_layer::SublayerArrays;
use isard_graphic_engine::renderer::feature_texels_of_floats;
use wasm_bindgen::prelude::*;

#[wasm_bindgen]
impl Engine {
    /// An empty layer of vector tiles drawn as geometry: its style layers come with `setVectorSublayers`, its tiles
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

    /// The style layers of a vector tile layer, in drawing order: per layer, its kind (0 fill, 1 line, 2 extrusion, 3
    /// circle), its zoom range (two numbers: shown from the first, included, to the second, excluded), whether it shows
    /// (0 or 1), its dashes (four numbers: dash, gap, dash, gap, in line widths; 0: solid), its opacity as zoom stops
    /// (four zooms then four values; missing: opaque), the caps of its lines' ends (0 butt, 1 round, 2 square; missing:
    /// round), whether its lines glow at night (streets; 0 or 1), the joins of its lines (two numbers: 0 round, 1
    /// miter, 2 bevel, then the miter limit in line widths; missing: round), the translation of its fills or lines
    /// (three numbers: x and y in CSS pixels, x right and y down, then 0 if it turns with the map, 1 if it stays on the
    /// screen; missing: none), whether its fills have patterns (0 or 1)
    #[wasm_bindgen(js_name = setVectorSublayers)]
    #[expect(
        clippy::too_many_arguments,
        reason = "a wasm-bindgen export: its arguments are the JavaScript API"
    )]
    pub fn set_vector_sublayers(
        &mut self,
        id: u32,
        kinds: &[u8],
        zooms: &[f64],
        visible: &[u8],
        dashes: &[f32],
        opacities: &[f32],
        caps: &[u8],
        lit: &[u8],
        joins: &[f32],
        translates: &[f32],
        patterned: &[u8],
    ) {
        self.map.set_vector_sublayers(
            id,
            &SublayerArrays {
                kinds,
                zooms,
                visible,
                dashes,
                opacities,
                caps,
                lit,
                joins,
                translates,
                patterned,
            },
        );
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
    /// points (`bounds`: min x, min y, max x, max y), its features' sublayers (one each, the features of a sublayer after those of the one before)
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
    ) -> Result<(), crate::host::Error> {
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

    /// Removes tile `key` of a vector tile layer (nothing if there is none); `keep`: kept on the GPU, not drawn, until
    /// `restoreVectorTile` shows it again or the map's memory budget unloads it (else freed, a kept one too)
    #[wasm_bindgen(js_name = removeVectorTile)]
    pub fn remove_vector_tile(&mut self, id: u32, key: u32, keep: bool) {
        self.map.remove_vector_tile(id, key, keep);
    }

    /// Shows again tile `key` of a vector tile layer, kept by `removeVectorTile`: false if it is not kept (never, or
    /// unloaded since)
    #[wasm_bindgen(js_name = restoreVectorTile)]
    pub fn restore_vector_tile(&mut self, id: u32, key: u32) -> bool {
        self.map.restore_vector_tile(id, key)
    }
}
