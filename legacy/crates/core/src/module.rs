//! The vector tiles module (`isard_vector_tiles_bg.wasm`): what the basemap workers run on the vector tiles. It reads them
//! (`isard_layers::vector_tiles::mvt`, the one MVT reader of isard), styles the features of `vectorTiles().vectors()`
//! (`isard_layers::vector_tiles::styles`, a style compiled once: `VectorStyle`), and makes the geometry they cut ready
//! for the GPU (`cartography::vector_tiles`, the code the engine would run on the main
//! thread), so that the main thread only uploads the result. Its arrays go to JavaScript as typed arrays copied once
//! out of the module's memory. The page tells the workers where it is when a `VectorTiles` starts; a worker loads it
//! with its first tile.

use crate::cartography::vector_tiles::{self, TileFills, TileLines};
use crate::city::extrusion::Roofs;
use crate::mesh::polylines::Polylines;
use crate::mesh::shapes::Polygons;
use isard_layers::maplibre_style::{self, paint::Part};
use isard_layers::vector_tiles::{mvt, styles};
use wasm_bindgen::prelude::*;

/// A vector tile read (`mvt::decode`), every layer of it, its columns (`mvt::TileLayer`) left in the module's memory:
/// `columns` says where each is, and JavaScript copies them out at once (`data/mvt.ts`), a few calls a tile whatever
/// its number of layers
#[wasm_bindgen]
pub struct VectorTile {
    layers: Vec<mvt::TileLayer>,
    /// Per layer, its keys' and its values' ranges of text in UTF-16 code units (`utf16_ranges`)
    key_text: Vec<Vec<u32>>,
    value_text: Vec<Vec<u32>>,
}

/// The words `columns` gives per layer, after the number of layers
const LAYER_WORDS: usize = 25;

#[wasm_bindgen]
impl VectorTile {
    /// Where the columns are in the module's memory (`vectorTilesMemory`), as 32-bit words: the number of layers, then
    /// per layer (`LAYER_WORDS` words) its extent and, as a pointer and a length each, in this order:
    ///
    /// - bytes: its name (UTF-8), its text (the keys and string values, UTF-8: decoded at once, each a slice of it),
    ///   per feature its geometry type (0 not said, 1 point, 2 line, 3 polygon), per value its type (0 a string,
    ///   1 a number, 2 a boolean);
    /// - 32-bit integers: its points (x then y, one feature's after the other); per point list its first point and the
    ///   end; per feature its first point list and the end; the properties (a key's index then a value's); per
    ///   feature its first property and the end; per key and per value the start and end of its text, in UTF-16 code
    ///   units (the indices of the JavaScript string; empty for a number or a boolean);
    /// - 64-bit floats: per value its number (a boolean's 0 or 1).
    ///
    /// The pointers hold while the tile lives and nothing else runs in the module
    #[must_use]
    pub fn columns(&self) -> Vec<u32> {
        // A slice's pointer and length (in its own elements); the module's addresses are 32-bit
        fn at<T>(slice: &[T]) -> [u32; 2] {
            [slice.as_ptr() as u32, slice.len() as u32]
        }

        let mut words = Vec::with_capacity(1 + LAYER_WORDS * self.layers.len());

        words.push(self.layers.len() as u32);
        for (l, layer) in self.layers.iter().enumerate() {
            words.push(layer.extent);
            words.extend(at(layer.name.as_bytes()));
            words.extend(at(layer.text().as_bytes()));
            words.extend(at(layer.geometry_types()));
            words.extend(at(layer.value_types()));
            words.extend(at(layer.points().as_flattened()));
            words.extend(at(layer.point_list_start()));
            words.extend(at(layer.feature_list_start()));
            words.extend(at(layer.tags().as_flattened()));
            words.extend(at(layer.feature_tag_start()));
            words.extend(at(&self.key_text[l]));
            words.extend(at(&self.value_text[l]));
            words.extend(at(layer.value_numbers()));
        }

        words
    }
}

/// The module's memory, where `VectorTile::columns` points (made anew when the module is, after a trap)
#[must_use]
#[wasm_bindgen(js_name = vectorTilesMemory)]
pub fn vector_tiles_memory() -> JsValue {
    wasm_bindgen::memory()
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
    let layers = mvt::decode(bytes, |_| true)?;
    let utf16 = |ranges: fn(&mvt::TileLayer) -> &[[u32; 2]]| {
        layers
            .iter()
            .map(|layer| utf16_ranges(layer.text(), ranges(layer)))
            .collect()
    };

    Ok(VectorTile {
        key_text: utf16(mvt::TileLayer::key_text),
        value_text: utf16(mvt::TileLayer::value_text),
        layers,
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

/// The layers of a style `vectors()` draws, compiled once (`maplibre_style::Style`), numbered as its sublayers; given
/// to `styleVectorTile`
#[wasm_bindgen]
pub struct VectorStyle {
    style: maplibre_style::Style,
}

#[wasm_bindgen]
impl VectorStyle {
    /// From the JSON of the style's layers
    ///
    /// # Errors
    ///
    /// The text is not JSON, or not a list of layers (`maplibre_style::Error`)
    #[wasm_bindgen(constructor)]
    pub fn new(layers: &str) -> Result<VectorStyle, JsError> {
        Ok(Self {
            style: maplibre_style::Style::parse(layers)?,
        })
    }

    /// The operators of its expressions isard does not know (they give no value)
    #[must_use]
    pub fn unsupported(&self) -> Vec<String> {
        self.style.unsupported.clone()
    }

    /// Per layer, 1 if its polygons are raised into buildings (`fill-extrusion`), else 0: what `tessellateVectorTile`
    /// takes
    #[must_use]
    pub fn raised(&self) -> Vec<u8> {
        self.style
            .layers
            .iter()
            .map(|l| u8::from(l.drawn == Some(maplibre_style::Drawn::Extrusion)))
            .collect()
    }
}

/// Where a tile is, for `styleVectorTile`: its level, column and row, the source's deepest level (a tile past it is
/// cut from its tile there) and the deepest the tiles are cut at
#[wasm_bindgen]
pub struct VectorTileAt {
    z: u8,
    x: u32,
    y: u32,
    source_max_zoom: u8,
    deepest: u8,
}

#[wasm_bindgen]
impl VectorTileAt {
    /// Its level, column, row, the source's deepest level and the deepest cut
    #[wasm_bindgen(constructor)]
    #[must_use]
    pub fn new(z: u8, x: u32, y: u32, source_max_zoom: u8, deepest: u8) -> VectorTileAt {
        Self {
            z,
            x,
            y,
            source_max_zoom,
            deepest,
        }
    }
}

/// The styles of a tile's features (`styles::style_tile`), read by JavaScript in a few calls
#[wasm_bindgen]
pub struct StyledVectorTile {
    tile: styles::StyledTile,
    /// The names of the tile's layers read, which the features' sources number
    layer_names: Vec<String>,
}

#[wasm_bindgen]
impl StyledVectorTile {
    /// Its styles as the engine's `setVectorTileStyles` takes them (`isard_data::style::TileStyles::to_floats`)
    #[must_use]
    pub fn styles(&self) -> Vec<f32> {
        self.tile.styles.to_floats()
    }

    /// The names of the patterns its styles point at, by their index
    #[must_use]
    pub fn patterns(&self) -> Vec<String> {
        self.tile.styles.patterns.clone()
    }

    /// Per styled feature, five numbers: its sublayer; its layer among `layerNames` and its index in that layer (0
    /// and 0 for a background); what it is cut as: 0 a fill's polygons, 1 a background (the whole tile), 2 lines, 3
    /// circles, 4 buildings' polygons, 5 a fill's outline (its rings as lines)
    #[must_use]
    pub fn features(&self) -> Vec<u32> {
        use maplibre_style::Drawn;

        self.tile
            .features
            .iter()
            .flat_map(|f| {
                let (layer, feature) = match f.source {
                    styles::Source::Feature { layer, feature } => (layer, feature),
                    styles::Source::Background => (0, 0),
                };
                let cut = match (f.drawn, f.part) {
                    (_, Part::Outline) => 5,
                    (Drawn::Fill, _) => 0,
                    (Drawn::Background, _) => 1,
                    (Drawn::Line, _) => 2,
                    (Drawn::Circle, _) => 3,
                    (Drawn::Extrusion, _) => 4,
                };

                [u32::from(f.sublayer), layer, feature, cut]
            })
            .collect()
    }

    /// The names of the tile's layers read, in the order `features` numbers them
    #[wasm_bindgen(js_name = layerNames)]
    #[must_use]
    pub fn layer_names(&self) -> Vec<String> {
        self.layer_names.clone()
    }
}

/// The styles of a tile's features (the tile `at`, read from `bytes`: its tile of the source's deepest level past it),
/// as `vectors()` draws them under `style` (`styles::style_tile`); `covered`: where 3D buildings take the place of
/// raised ones (west, south, east, north each, degrees)
///
/// # Errors
///
/// The tile is malformed (`mvt::Error`)
#[wasm_bindgen(js_name = styleVectorTile)]
#[expect(
    clippy::needless_pass_by_value,
    reason = "a wasm-bindgen export: JavaScript hands its tile over"
)]
pub fn style_vector_tile(
    style: &VectorStyle,
    bytes: &[u8],
    at: VectorTileAt,
    covered: &[f64],
) -> Result<StyledVectorTile, JsError> {
    let at = styles::TileAt {
        z: at.z,
        x: at.x,
        y: at.y,
        source_max_zoom: at.source_max_zoom,
        deepest: at.deepest,
        covered: covered.as_chunks::<4>().0,
    };
    let wanted = styles::source_layers(&style.style);
    let layers = if styles::reads_geometry(&style.style, &at) {
        mvt::decode(bytes, wanted)?
    } else {
        mvt::decode_without_geometry(bytes, wanted)?
    };

    Ok(StyledVectorTile {
        tile: styles::style_tile(&style.style, &layers, at),
        layer_names: layers.into_iter().map(|l| l.name).collect(),
    })
}
