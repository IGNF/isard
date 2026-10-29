//! The JavaScript API of the vector layers: the layer added, its style layers, its tiles as the page cuts them (or
//! as the tessellation module made them ready), removed.

use super::{Kind, ReadyTile, Sublayer, VectorLayer, ranges};
use crate::engine::Engine;
use crate::render::features::LayerStyle;
use geo::mesh::shapes::{Polygons, Roofs};
use geo::mesh::vector_tiles::{self, Polylines, TileFills, TileLines};
use glam::DVec2;
use wasm_bindgen::prelude::*;

#[wasm_bindgen]
impl Engine {
    /// An empty layer of vector tiles drawn as geometry: its style layers come with `setVectorSublayers`, its tiles
    /// with `setVectorTile`
    ///
    /// # Errors
    ///
    /// Throws (to JavaScript) when a shader fails to compile (the error carries its info log)
    #[wasm_bindgen(js_name = addVectorTiles)]
    pub fn add_vector_tiles(&mut self) -> Result<u32, JsValue> {
        let layer = VectorLayer::new(&self.gl)?;

        Ok(self.add_layer(Box::new(layer)))
    }

    /// The style layers of a vector tile layer, in drawing order: per layer, its kind (0 fill, 1 line, 2 extrusion, 3
    /// circle), its zoom range
    /// (two numbers: shown from the first, included, to the second, excluded), whether it shows (0 or 1), its dashes
    /// (four numbers: dash, gap, dash, gap, in line widths; 0: solid), its opacity as zoom stops (four zooms then four
    /// values; missing: opaque), the caps of its lines' ends (0 butt, 1 round, 2 square; missing: round), whether its
    /// lines glow at night (streets; 0 or 1), the joins of its lines (two numbers: 0 round, 1 miter, 2 bevel, then the
    /// miter limit in line widths; missing: round), the translation of its fills or lines (three numbers: x and y in CSS
    /// pixels, x right and y down, then 0 if it turns with the map, 1 if it stays on the screen; missing: none), whether its
    /// fills have patterns (0 or 1)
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
        let sublayers = kinds
            .iter()
            .enumerate()
            .map(|(i, &kind)| {
                let zoom = |k: usize, fallback: f64| {
                    zooms
                        .get(i * 2 + k)
                        .copied()
                        .filter(|z| !z.is_nan())
                        .unwrap_or(fallback)
                };
                let mut dash = [0f32; 4];

                for (k, d) in dash.iter_mut().enumerate() {
                    *d = dashes
                        .get(i * 4 + k)
                        .copied()
                        .filter(|d| d.is_finite())
                        .unwrap_or(0.0)
                        .max(0.0);
                }

                Sublayer {
                    kind: match kind {
                        1 => Kind::Line,
                        2 => Kind::Extrusion,
                        3 => Kind::Circle,
                        _ => Kind::Fill,
                    },
                    dash,
                    cap: caps.get(i).copied().unwrap_or(1).min(2),
                    // A join that is not a number is round, a limit that is not one MapLibre's default
                    join: joins
                        .get(i * 2)
                        .filter(|j| j.is_finite())
                        .map_or(0, |&j| j.clamp(0.0, 2.0) as u8),
                    miter_limit: joins
                        .get(i * 2 + 1)
                        .copied()
                        .filter(|l| l.is_finite())
                        .unwrap_or(2.0)
                        .max(1.0),
                    translate: [0, 1].map(|k| {
                        translates
                            .get(i * 3 + k)
                            .copied()
                            .filter(|t| t.is_finite())
                            .unwrap_or(0.0)
                    }),
                    translate_viewport: translates.get(i * 3 + 2).is_some_and(|&a| a > 0.5),
                    patterned: patterned.get(i).is_some_and(|&p| p != 0),
                    lit: lit.get(i).is_some_and(|&l| l != 0),
                    style: LayerStyle {
                        min_zoom: zoom(0, 0.0),
                        max_zoom: zoom(1, 24.0),
                        visible: visible.get(i).is_none_or(|&v| v != 0),
                        ..LayerStyle::default()
                    }
                    .with_opacity(opacities.get(i * 8..)),
                }
            })
            .collect();

        if let Some((layer, _)) = self.layer_mut::<VectorLayer>(id) {
            layer.set_sublayers(sublayers);
        }
    }

    /// Adds or replaces tile `key` of a vector tile layer: its polygons as for `addFills` (`fill_start`: the first
    /// polygon of each sublayer, and the end; those of an extrusion sublayer raised into blocks), its lines as for
    /// `addLines` (`line_start`: the first line of each sublayer, and the end), its features' sublayers (one each, the
    /// features of a sublayer after those of the one before), styled as an
    /// extrusion layer's (`setFeatureStyle` with the key: a color, then a line's width or a block's height and base);
    /// `tile`: the corners of the tile they are cut to (west, north, east, south; empty: none), along whose edges no
    /// wall of a block rises; `roofs` and `roof_heights`: per polygon, the shape and height of its block's roof
    /// (`shapes::Roofs`: 0 flat, 1 to 5 `RoofShape::number`, 255 generated from its outline; metres, not a number: as
    /// its slopes make it; empty: flat), the whole outlines of the buildings the tile cuts (`roof_outlines`, interleaved
    /// Mercator points, `roof_outline_start`: where each polygon's starts, and the end), `roof_metres` the metres per
    /// Mercator unit at the tile
    ///
    /// # Errors
    ///
    /// Throws (to JavaScript) when a WebGL object of the tile cannot be created, or when its features or lines need a
    /// table texture past the GPU's `MAX_TEXTURE_SIZE`
    #[wasm_bindgen(js_name = setVectorTile)]
    #[expect(
        clippy::too_many_arguments,
        reason = "a wasm-bindgen export: its arguments are the JavaScript API"
    )]
    pub fn set_vector_tile(
        &mut self,
        id: u32,
        key: u32,
        points: &[f64],
        ring_start: &[u32],
        polygon_start: &[u32],
        polygon_feature: &[u32],
        fill_start: &[u32],
        line_points: &[f64],
        line_first: &[u32],
        line_feature: &[u32],
        line_start: &[u32],
        feature_sublayer: &[u16],
        tile: &[f64],
        roofs: &[u8],
        roof_heights: &[f32],
        roof_outlines: &[f64],
        roof_outline_start: &[u32],
        roof_metres: f64,
    ) -> Result<(), JsValue> {
        let points = vector_tiles::points(points);
        let outlines = vector_tiles::points(roof_outlines);

        if let Some((layer, gl)) = self.layer_mut::<VectorLayer>(id) {
            let raised = layer.raised();
            let fills = TileFills {
                polygons: Polygons {
                    points: &points,
                    ring_start,
                    polygon_start,
                },
                feature: polygon_feature,
                start: fill_start,
                raised: &raised,
                tile: vector_tiles::tile_corners(tile),
                roofs: Roofs {
                    shapes: roofs,
                    heights: roof_heights,
                    outlines: &outlines,
                    outline_start: roof_outline_start,
                    metres: roof_metres,
                },
            };
            let lines = TileLines {
                lines: Polylines {
                    points: line_points,
                    start: line_first,
                    feature: line_feature,
                },
                start: line_start,
            };

            layer.set_tile(gl, key, &fills, &lines, feature_sublayer)?;
        }

        Ok(())
    }

    /// The points of tile `key` of a vector tile layer, after the tile itself (`setVectorTile`, `setVectorTileMesh`):
    /// Mercator, interleaved, each with its feature (styled as a circle's: a color, a radius and a stroke width, then the
    /// stroke's color), `start` the first point of each sublayer and the end; the circle sublayers draw theirs
    #[wasm_bindgen(js_name = setVectorTilePoints)]
    pub fn set_vector_tile_points(&mut self, id: u32, key: u32, points: &[f64], feature: &[u32], start: &[u32]) {
        if let Some((layer, gl)) = self.layer_mut::<VectorLayer>(id) {
            layer.set_points(gl, key, points, feature, start);
        }
    }

    /// Adds or replaces tile `key` of a vector tile layer ready for the GPU, as the basemap workers make it (the
    /// tessellation module): its polygons as for `setVectorTile` (picked here; their prisms built here if drawn in
    /// relief while `prism` is false), the vertices of its fills (`shapes::Vertex` as bytes, each with its feature),
    /// their triangles, per sublayer its top cap and the rest of its prism (`fill_ranges`: four numbers, first and
    /// end of each), its line pieces (`pieces::Piece` as bytes), the line table (feature and length of each line),
    /// per sublayer its pieces (`line_ranges`: first, end), the blocks of its extrusion sublayers (`shapes::Block` as
    /// bytes), their triangles, per sublayer its blocks' triangles (`block_ranges`: first, end), the extent of its
    /// points (`bounds`: min x, min y, max x, max y), its features' sublayers (one each, as for `setVectorTile`)
    ///
    /// # Errors
    ///
    /// Throws (to JavaScript) when the vertices, pieces or blocks are cut short, when a WebGL object of the tile cannot be
    /// created, or when its features or lines need a table texture past the GPU's `MAX_TEXTURE_SIZE`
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
    ) -> Result<(), JsValue> {
        let points = vector_tiles::points(points);
        let corner = |k: usize| {
            DVec2::new(
                bounds.get(k).copied().unwrap_or(0.0),
                bounds.get(k + 1).copied().unwrap_or(0.0),
            )
        };
        let ready = ReadyTile {
            vertices,
            indices,
            fill_ranges: ranges::<2>(fill_ranges),
            prism,
            pieces,
            line_table,
            line_ranges: ranges::<1>(line_ranges).into_iter().map(|[r]| r).collect(),
            blocks,
            block_indices,
            block_ranges: ranges::<1>(block_ranges).into_iter().map(|[r]| r).collect(),
            min: corner(0),
            max: corner(2),
        };

        if let Some((layer, gl)) = self.layer_mut::<VectorLayer>(id) {
            let fills = TileFills {
                polygons: Polygons {
                    points: &points,
                    ring_start,
                    polygon_start,
                },
                feature: polygon_feature,
                start: fill_start,
                raised: &[],
                // Its blocks already made
                tile: None,
                roofs: Roofs::default(),
            };

            layer.install(gl, key, &ready, &fills, feature_sublayer)?;
        }

        Ok(())
    }

    /// Uploads a part more of the blocks of tile `key` of a vector tile layer (a large tile's, a part at a time over
    /// several frames); whether some are left. Its blocks are drawn once they are all there
    #[wasm_bindgen(js_name = uploadVectorTile)]
    pub fn upload_vector_tile(&mut self, id: u32, key: u32) -> bool {
        self.layer_mut::<VectorLayer>(id)
            .is_some_and(|(layer, gl)| layer.upload(gl, key))
    }

    /// Removes tile `key` of a vector tile layer (nothing if there is none)
    #[wasm_bindgen(js_name = removeVectorTile)]
    pub fn remove_vector_tile(&mut self, id: u32, key: u32) {
        if let Some((layer, gl)) = self.layer_mut::<VectorLayer>(id) {
            layer.remove_tile(gl, key);
        }
    }
}
