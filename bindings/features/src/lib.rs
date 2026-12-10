//! The features module (`isard_features_bg.wasm`): a GeoArrow table's geometry column read into a feature layer's
//! columns (`isard_data::features::formats::geoarrow`), from the buffers the SDK lists (`data/geoarrow.ts`), handed
//! back as flat arrays. Embedded in the package and compiled with the first GeoArrow table a layer is given.

use isard_data::features::formats::geoarrow::{
    self, Chunk, ColumnEncoding, Coordinates, Field, GeometryField, WkbChunk,
};
use isard_data::features::{Geometry, Kind};
use wasm_bindgen::prelude::*;

/// A native chunk's buffers, copied in
struct NativeChunk {
    length: usize,
    offsets: Vec<Vec<i32>>,
    /// Interleaved: the numbers; separated: x then y
    values: Vec<f64>,
    y: Option<Vec<f64>>,
    z: Option<Vec<f64>>,
    size: usize,
    interleaved_z: bool,
}

/// A WKB chunk's buffers, copied in
struct BinaryChunk {
    offsets: Vec<i32>,
    bytes: Vec<u8>,
    valid: Option<Vec<bool>>,
}

/// A table's geometry column, its chunks given one by one (`interleavedChunk`, `separatedChunk`, `wkbChunk`), then read in
/// a kind (`read`); `free()` once read
#[wasm_bindgen]
pub struct GeoArrowColumn {
    field: GeometryField,
    native: Vec<NativeChunk>,
    binary: Vec<BinaryChunk>,
}

/// A reading's error as the SDK's errors read
fn error(error: &geoarrow::Error) -> JsError {
    JsError::new(&format!("isard: {error}"))
}

/// A text given, None for an empty one
fn given(text: &str) -> Option<&str> {
    (!text.is_empty()).then_some(text)
}

/// A chunk's list offsets, from the outermost: those given, as many as the encoding has
fn levels(offsets: [Option<Vec<i32>>; 3]) -> Vec<Vec<i32>> {
    offsets.into_iter().map_while(|o| o).collect()
}

#[wasm_bindgen]
impl GeoArrowColumn {
    /// The geometry column's name
    #[must_use]
    pub fn name(&self) -> String {
        self.field.name.clone()
    }

    /// The name of its CRS; undefined for longitudes and latitudes
    #[must_use]
    pub fn crs(&self) -> Option<String> {
        self.field.crs.clone()
    }

    /// Whether it is WKB (its chunks given by `wkbChunk`)
    #[wasm_bindgen(js_name = isWkb)]
    #[must_use]
    pub fn is_wkb(&self) -> bool {
        self.field.encoding == ColumnEncoding::Wkb
    }

    /// How many lists its coordinates are nested in (0 for points, 3 for multipolygons); 0 for WKB
    #[must_use]
    pub fn depth(&self) -> usize {
        match self.field.encoding {
            ColumnEncoding::Native(encoding) => encoding.depth(),
            ColumnEncoding::Wkb => 0,
        }
    }

    /// A chunk of interleaved coordinates: `size` numbers a coordinate, the third a height if `z`
    #[wasm_bindgen(js_name = interleavedChunk)]
    #[expect(
        clippy::too_many_arguments,
        reason = "a chunk's buffers, each a typed array from JavaScript"
    )]
    pub fn add_interleaved(
        &mut self,
        length: usize,
        outer: Option<Vec<i32>>,
        middle: Option<Vec<i32>>,
        inner: Option<Vec<i32>>,
        values: Vec<f64>,
        size: usize,
        z: bool,
    ) {
        self.native.push(NativeChunk {
            length,
            offsets: levels([outer, middle, inner]),
            values,
            y: None,
            z: None,
            size,
            interleaved_z: z,
        });
    }

    /// A chunk of separated coordinates: x, y and maybe z
    #[wasm_bindgen(js_name = separatedChunk)]
    #[expect(
        clippy::too_many_arguments,
        reason = "a chunk's buffers, each a typed array from JavaScript"
    )]
    pub fn add_separated(
        &mut self,
        length: usize,
        outer: Option<Vec<i32>>,
        middle: Option<Vec<i32>>,
        inner: Option<Vec<i32>>,
        x: Vec<f64>,
        y: Vec<f64>,
        z: Option<Vec<f64>>,
    ) {
        self.native.push(NativeChunk {
            length,
            offsets: levels([outer, middle, inner]),
            values: x,
            y: Some(y),
            z,
            size: 0,
            interleaved_z: false,
        });
    }

    /// A chunk of WKB: each row's bytes from `offsets[i]` to `offsets[i + 1]`, `valid` 0 for a null row
    #[wasm_bindgen(js_name = wkbChunk)]
    pub fn add_wkb(&mut self, offsets: Vec<i32>, bytes: Vec<u8>, valid: Option<Vec<u8>>) {
        let valid = valid.map(|v| v.iter().map(|&v| v != 0).collect());

        self.binary.push(BinaryChunk { offsets, bytes, valid });
    }

    /// The column's chunks in a kind (0 points, 1 lines, 2 polygons), the positions in its CRS
    ///
    /// # Errors
    /// When the kind does not draw the column's encoding, or a chunk does not match it
    pub fn read(&self, kind: u8) -> Result<GeoArrowGeometry, JsError> {
        let kind = match kind {
            0 => Kind::Points,
            1 => Kind::Lines,
            _ => Kind::Polygons,
        };
        let geometry = match self.field.encoding {
            ColumnEncoding::Wkb => {
                let chunks: Vec<WkbChunk> = self
                    .binary
                    .iter()
                    .map(|c| WkbChunk {
                        offsets: &c.offsets,
                        bytes: &c.bytes,
                        valid: c.valid.as_deref(),
                    })
                    .collect();

                geoarrow::read_wkb(&chunks, kind).map_err(|e| error(&e))?
            }
            ColumnEncoding::Native(encoding) => {
                geoarrow::read(encoding, &self.chunks(), kind).map_err(|e| error(&e))?
            }
        };

        Ok(GeoArrowGeometry(geometry))
    }
}

impl GeoArrowColumn {
    fn chunks(&self) -> Vec<Chunk<'_>> {
        self.native
            .iter()
            .map(|c| Chunk {
                length: c.length,
                offsets: c.offsets.iter().map(Vec::as_slice).collect(),
                coordinates: match &c.y {
                    Some(y) => Coordinates::Separated {
                        x: &c.values,
                        y,
                        z: c.z.as_deref(),
                    },
                    None => Coordinates::Interleaved {
                        values: &c.values,
                        size: c.size,
                        z: c.interleaved_z,
                    },
                },
            })
            .collect()
    }
}

/// The geometry column of a table's schema: the first field with a GeoArrow extension (names, extensions and their
/// metadata in the fields' order, an empty string for none), else the primary column of its GeoParquet `geo` metadata
///
/// # Errors
/// When the table has no geometry column, or one of an encoding not read
#[wasm_bindgen(js_name = geoArrowColumn)]
#[expect(clippy::needless_pass_by_value, reason = "wasm-bindgen takes lists of texts owned")]
pub fn geo_arrow_column(
    names: Vec<String>,
    extensions: Vec<String>,
    metadata: Vec<String>,
    geo: Option<String>,
) -> Result<GeoArrowColumn, JsError> {
    let fields: Vec<Field> = names
        .iter()
        .zip(&extensions)
        .zip(&metadata)
        .map(|((name, extension), metadata)| Field {
            name,
            extension: given(extension),
            metadata: given(metadata),
        })
        .collect();
    let field = geoarrow::geometry_field(&fields, geo.as_deref()).map_err(|e| error(&e))?;

    Ok(GeoArrowColumn {
        field,
        native: Vec::new(),
        binary: Vec::new(),
    })
}

/// A column read in a kind, its positions in the column's CRS; `free()` once its arrays are taken
#[wasm_bindgen]
pub struct GeoArrowGeometry(Geometry);

#[wasm_bindgen]
impl GeoArrowGeometry {
    /// x, y of each position, interleaved, in the column's CRS
    #[must_use]
    pub fn positions(&self) -> Vec<f64> {
        self.0.positions.clone()
    }

    /// Metres, one per position; undefined when the column has no z
    #[must_use]
    pub fn heights(&self) -> Option<Vec<f64>> {
        self.0.heights.clone()
    }

    /// Its levels of offsets, from the outermost: 1 for points, 2 for lines, 3 for polygons
    #[must_use]
    pub fn levels(&self) -> usize {
        self.0.offsets.len()
    }

    /// The offsets of a level, from the outermost
    #[must_use]
    pub fn offsets(&self, level: usize) -> Vec<u32> {
        self.0.offsets.get(level).cloned().unwrap_or_default()
    }
}
