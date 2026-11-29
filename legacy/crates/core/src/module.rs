//! The vector tiles module (`isard_vector_tiles_bg.wasm`): what the basemap workers run on the vector tiles. It reads them
//! (`isard_layers::vector_tiles::mvt`, the one MVT reader of isard), and makes the geometry they cut for
//! `vectorTiles().vectors()` ready for the GPU (`cartography::vector_tiles`, the code the engine would run on the main
//! thread), so that the main thread only uploads the result. Its arrays go to JavaScript as typed arrays copied once
//! out of the module's memory. The page tells the workers where it is when a `VectorTiles` starts; a worker loads it
//! with its first tile.

use crate::cartography::vector_tiles::{self, TileFills, TileLines};
use crate::city::extrusion::Roofs;
use crate::mesh::polylines::Polylines;
use crate::mesh::shapes::Polygons;
use isard_layers::vector_tiles::mvt;
use wasm_bindgen::prelude::*;

/// A vector tile read (`mvt::decode`), every layer of it: each layer's columns (`mvt::TileLayer`), copied once each into
/// a typed array when asked for, its layer given by its index (below `layerCount`)
#[wasm_bindgen]
pub struct VectorTile {
    layers: Vec<mvt::TileLayer>,
}

#[wasm_bindgen]
impl VectorTile {
    /// Its number of layers
    #[must_use]
    #[wasm_bindgen(js_name = layerCount)]
    pub fn layer_count(&self) -> usize {
        self.layers.len()
    }

    /// A layer's name
    #[must_use]
    pub fn name(&self, layer: usize) -> String {
        self.layers[layer].name.clone()
    }

    /// A layer's tile units across the tile
    #[must_use]
    pub fn extent(&self, layer: usize) -> u32 {
        self.layers[layer].extent
    }

    /// Per feature, its geometry type (0 not said, 1 point, 2 line, 3 polygon)
    #[must_use]
    #[wasm_bindgen(js_name = geometryTypes)]
    pub fn geometry_types(&self, layer: usize) -> Vec<u8> {
        self.layers[layer]
            .geometry_types()
            .iter()
            .map(|&geometry_type| geometry_type as u8)
            .collect()
    }

    /// Every point of the layer, x then y, one feature's after the other
    #[must_use]
    pub fn points(&self, layer: usize) -> js_sys::Int32Array {
        js_sys::Int32Array::from(self.layers[layer].points().as_flattened())
    }

    /// Per point list, its first point, and the end
    #[must_use]
    #[wasm_bindgen(js_name = pointListStart)]
    pub fn point_list_start(&self, layer: usize) -> js_sys::Uint32Array {
        js_sys::Uint32Array::from(self.layers[layer].point_list_start())
    }

    /// Per feature, its first point list, and the end
    #[must_use]
    #[wasm_bindgen(js_name = featureListStart)]
    pub fn feature_list_start(&self, layer: usize) -> js_sys::Uint32Array {
        js_sys::Uint32Array::from(self.layers[layer].feature_list_start())
    }

    /// The features' properties: a key's index then a value's, one feature's after the other
    #[must_use]
    pub fn tags(&self, layer: usize) -> js_sys::Uint32Array {
        js_sys::Uint32Array::from(self.layers[layer].tags().as_flattened())
    }

    /// Per feature, its first property (a pair of `tags`), and the end
    #[must_use]
    #[wasm_bindgen(js_name = featureTagStart)]
    pub fn feature_tag_start(&self, layer: usize) -> js_sys::Uint32Array {
        js_sys::Uint32Array::from(self.layers[layer].feature_tag_start())
    }

    /// The keys' and the string values' text, UTF-8: decoded at once into one JavaScript string, a key or a value
    /// is a slice of it (five times as fast as a decoding each)
    #[must_use]
    pub fn text(&self, layer: usize) -> js_sys::Uint8Array {
        js_sys::Uint8Array::from(self.layers[layer].text().as_bytes())
    }

    /// Per key, the start and end of its text, in UTF-16 code units (the indices of the JavaScript string)
    #[must_use]
    #[wasm_bindgen(js_name = keyText)]
    pub fn key_text(&self, layer: usize) -> js_sys::Uint32Array {
        let layer = &self.layers[layer];

        js_sys::Uint32Array::from(utf16_ranges(layer.text(), layer.key_text()).as_slice())
    }

    /// Per value, what it is: 0 a string, 1 a number, 2 a boolean
    #[must_use]
    #[wasm_bindgen(js_name = valueTypes)]
    pub fn value_types(&self, layer: usize) -> Vec<u8> {
        self.layers[layer]
            .value_types()
            .iter()
            .map(|&value_type| value_type as u8)
            .collect()
    }

    /// Per value, its number (a boolean's 0 or 1)
    #[must_use]
    #[wasm_bindgen(js_name = valueNumbers)]
    pub fn value_numbers(&self, layer: usize) -> js_sys::Float64Array {
        js_sys::Float64Array::from(self.layers[layer].value_numbers())
    }

    /// Per value, the start and end of a string's text, in UTF-16 code units (empty for a number or a boolean)
    #[must_use]
    #[wasm_bindgen(js_name = valueText)]
    pub fn value_text(&self, layer: usize) -> js_sys::Uint32Array {
        let layer = &self.layers[layer];

        js_sys::Uint32Array::from(utf16_ranges(layer.text(), layer.value_text()).as_slice())
    }
}

/// Ranges of `text` in bytes, in ascending order, as ranges in UTF-16 code units: the indices of the same text once
/// JavaScript decodes it into a string. A character takes one code unit, two from four bytes of UTF-8 up
fn utf16_ranges(text: &str, ranges: &[[u32; 2]]) -> Vec<u32> {
    if text.is_ascii() {
        return ranges.as_flattened().to_vec();
    }

    let bytes = text.as_bytes();
    // The bytes read so far, and the code units they make
    let (mut byte, mut unit) = (0, 0);

    ranges
        .as_flattened()
        .iter()
        .map(|&end| {
            let read = bytes.get(byte..end as usize).unwrap_or_default();

            unit += read
                .iter()
                .map(|&b| u32::from(b & 0xc0 != 0x80) + u32::from(b >= 0xf0))
                .sum::<u32>();
            byte = end as usize;

            unit
        })
        .collect()
}

/// A vector tile read, every layer of it
///
/// # Errors
///
/// The tile is malformed (`mvt::Error`): none of it is read
#[wasm_bindgen(js_name = readVectorTile)]
pub fn read_vector_tile(bytes: &[u8]) -> Result<VectorTile, JsError> {
    Ok(VectorTile {
        layers: mvt::decode(bytes, |_| true)?,
    })
}

/// A vector tile ready for the GPU (`cartography::vector_tiles::TileMesh`), as the engine's `setVectorTileMesh` takes it
#[wasm_bindgen]
pub struct TessellatedTile {
    mesh: vector_tiles::TileMesh,
}

#[wasm_bindgen]
impl TessellatedTile {
    /// The fill vertices (`shapes::Vertex`, 24 bytes each), as bytes
    #[must_use]
    pub fn vertices(&self) -> js_sys::Uint8Array {
        js_sys::Uint8Array::from(bytemuck::cast_slice::<_, u8>(&self.mesh.vertices))
    }

    /// The fill triangles
    #[must_use]
    pub fn indices(&self) -> js_sys::Uint32Array {
        js_sys::Uint32Array::from(self.mesh.indices.as_slice())
    }

    /// Per sublayer: its top cap and the rest of its prism, first and end of each (four numbers)
    #[must_use]
    #[wasm_bindgen(js_name = fillRanges)]
    pub fn fill_ranges(&self) -> Vec<u32> {
        self.mesh
            .fill_ranges
            .iter()
            .flat_map(|&[(a, b), (c, d)]| [a, b, c, d])
            .collect()
    }

    /// Whether the prisms were built
    #[must_use]
    pub fn prism(&self) -> bool {
        self.mesh.prism
    }

    /// The line pieces (`pieces::Piece`, 28 bytes each), as bytes
    #[must_use]
    pub fn pieces(&self) -> js_sys::Uint8Array {
        js_sys::Uint8Array::from(bytemuck::cast_slice::<_, u8>(&self.mesh.pieces))
    }

    /// Feature and length of each line
    #[must_use]
    #[wasm_bindgen(js_name = lineTable)]
    pub fn line_table(&self) -> js_sys::Float32Array {
        js_sys::Float32Array::from(self.mesh.line_table.as_slice())
    }

    /// Per sublayer: its pieces, first and end
    #[must_use]
    #[wasm_bindgen(js_name = lineRanges)]
    pub fn line_ranges(&self) -> Vec<u32> {
        self.mesh.line_ranges.iter().flat_map(|&(a, b)| [a, b]).collect()
    }

    /// The blocks of the raised sublayers (`extrusion::Block`, 32 bytes each), as bytes
    #[must_use]
    pub fn blocks(&self) -> js_sys::Uint8Array {
        js_sys::Uint8Array::from(bytemuck::cast_slice::<_, u8>(&self.mesh.blocks))
    }

    /// Their triangles
    #[must_use]
    #[wasm_bindgen(js_name = blockIndices)]
    pub fn block_indices(&self) -> js_sys::Uint32Array {
        js_sys::Uint32Array::from(self.mesh.block_indices.as_slice())
    }

    /// Per sublayer: its blocks' indices, first and end
    #[must_use]
    #[wasm_bindgen(js_name = blockRanges)]
    pub fn block_ranges(&self) -> Vec<u32> {
        self.mesh.block_ranges.iter().flat_map(|&(a, b)| [a, b]).collect()
    }

    /// The extent of the tile's points: min x, min y, max x, max y
    #[must_use]
    pub fn bounds(&self) -> Vec<f64> {
        vec![self.mesh.min.x, self.mesh.min.y, self.mesh.max.x, self.mesh.max.y]
    }
}

/// The geometry of a vector tile made ready for the GPU, as the engine's `setVectorTile` takes it: its polygons
/// (interleaved points, `ring_start`, `polygon_start`, the feature of each, `fill_start`: the first polygon of each
/// sublayer and the end), its lines (interleaved points, `line_first`: the first point of each, the feature of each,
/// `line_start`: the first line of each sublayer and the end); `raised`: per sublayer, whether its polygons are extruded
/// into blocks rather than filled; `roofs` and `roof_heights`: per polygon, the shape and height of its block's roof
/// (`extrusion::Roofs`; empty: flat), the whole outlines of the buildings the tile cuts (`roof_outlines`, interleaved
/// Mercator points, `roof_outline_start`: where each polygon's starts, and the end), `roof_metres` the metres per
/// Mercator unit at the tile; `prism`: with the prisms the fills need over the relief; `tile`: the corners of the
/// tile they are cut to (west, north, east, south, Mercator; empty: none), along whose edges no wall of a block rises
#[wasm_bindgen(js_name = tessellateVectorTile)]
#[must_use]
#[expect(
    clippy::too_many_arguments,
    reason = "a wasm-bindgen export: its arguments are the JavaScript API"
)]
pub fn tessellate_vector_tile(
    points: &[f64],
    ring_start: &[u32],
    polygon_start: &[u32],
    polygon_feature: &[u32],
    fill_start: &[u32],
    line_points: &[f64],
    line_first: &[u32],
    line_feature: &[u32],
    line_start: &[u32],
    raised: &[u8],
    roofs: &[u8],
    roof_heights: &[f32],
    roof_outlines: &[f64],
    roof_outline_start: &[u32],
    roof_metres: f64,
    prism: bool,
    tile: &[f64],
) -> TessellatedTile {
    let points = vector_tiles::points(points);
    let outlines = vector_tiles::points(roof_outlines);
    let fills = TileFills {
        polygons: Polygons {
            points: &points,
            ring_start,
            polygon_start,
        },
        feature: polygon_feature,
        start: fill_start,
        raised,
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

    TessellatedTile {
        mesh: vector_tiles::tessellate(&fills, &lines, prism),
    }
}
