//! The features module (`isard_features_bg.wasm`): a GeoArrow table's geometry column read into a feature layer's
//! columns (`isard_data::features::formats::geoarrow`), from the buffers the SDK lists (`data/geoarrow.ts`), handed
//! back as flat arrays; and a file's features (GeoJSON, KML, GPX, CSV, TopoJSON, Shapefile) read into the same
//! columns (`readFile`, `readShapefile`), in the decoding worker. Embedded in the package and compiled with the first
//! GeoArrow table or file a layer is given, the compiled module sent to the worker.

use isard_data::bounds;
use isard_data::features::attributes::Column;
use isard_data::features::formats::geoarrow::{
    self, Chunk, ColumnEncoding, Coordinates, Field, GeometryField, WkbChunk,
};
use isard_data::features::formats::{csv, geojson, gpx, kml, shapefile, topojson};
use isard_data::features::{Features, Geometry, Kind, PropertyValue, gather};
use isard_data::zip;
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
    valid: Option<Vec<bool>>,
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

/// A kind by its number: 0 points, 1 lines, 2 polygons
fn kind_of(kind: u8) -> Kind {
    match kind {
        0 => Kind::Points,
        1 => Kind::Lines,
        _ => Kind::Polygons,
    }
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

    /// A chunk of interleaved coordinates: `size` numbers a coordinate, the third a height if `z`; `valid` 0 for a null
    /// row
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
        valid: Option<Vec<u8>>,
    ) {
        self.native.push(NativeChunk {
            length,
            offsets: levels([outer, middle, inner]),
            values,
            y: None,
            z: None,
            size,
            interleaved_z: z,
            valid: valid.map(rows_valid),
        });
    }

    /// A chunk of separated coordinates: x, y and maybe z; `valid` 0 for a null row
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
        valid: Option<Vec<u8>>,
    ) {
        self.native.push(NativeChunk {
            length,
            offsets: levels([outer, middle, inner]),
            values: x,
            y: Some(y),
            z,
            size: 0,
            interleaved_z: false,
            valid: valid.map(rows_valid),
        });
    }

    /// A chunk of WKB: each row's bytes from `offsets[i]` to `offsets[i + 1]`, `valid` 0 for a null row
    #[wasm_bindgen(js_name = wkbChunk)]
    pub fn add_wkb(&mut self, offsets: Vec<i32>, bytes: Vec<u8>, valid: Option<Vec<u8>>) {
        self.binary.push(BinaryChunk {
            offsets,
            bytes,
            valid: valid.map(rows_valid),
        });
    }

    /// The column's chunks in a kind (0 points, 1 lines, 2 polygons), the positions in its CRS
    ///
    /// # Errors
    /// When the kind does not draw the column's encoding, or a chunk does not match it
    pub fn read(&self, kind: u8) -> Result<GeoArrowGeometry, JsError> {
        let kind = kind_of(kind);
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
                valid: c.valid.as_deref(),
            })
            .collect()
    }
}

/// Each row's validity as JavaScript gives it, 0 for a null
#[expect(clippy::needless_pass_by_value, reason = "a typed array copied in from JavaScript")]
fn rows_valid(valid: Vec<u8>) -> Vec<bool> {
    valid.iter().map(|&v| v != 0).collect()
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

// ── Files ──

/// A file's features read in a kind (`readFile`, `readShapefile`): their geometry in the file's CRS, their attributes
/// a column each; `free()` once its arrays are taken
#[wasm_bindgen]
pub struct FileFeatures(Features);

/// A reading's error as the SDK's errors read
fn file_error(format: &str, error: &impl std::fmt::Display) -> JsError {
    JsError::new(&format!("isard: the {format} file is not read: {error}"))
}

/// A value as JSON: null, a boolean, a number, a text
fn json_of(value: &PropertyValue) -> serde_json::Value {
    match value {
        PropertyValue::Null => serde_json::Value::Null,
        PropertyValue::Bool(b) => (*b).into(),
        PropertyValue::Number(n) => serde_json::Number::from_f64(*n).map_or(serde_json::Value::Null, Into::into),
        PropertyValue::Text(t) => t.as_str().into(),
    }
}

#[wasm_bindgen]
impl FileFeatures {
    /// x, y of each position, interleaved, in the file's CRS
    #[must_use]
    pub fn positions(&self) -> Vec<f64> {
        self.0.geometry.positions.clone()
    }

    /// Metres, one per position; undefined when no position has a third coordinate
    #[must_use]
    pub fn heights(&self) -> Option<Vec<f64>> {
        self.0.geometry.heights.clone()
    }

    /// Its levels of offsets, from the outermost: 1 for points, 2 for lines, 3 for polygons
    #[must_use]
    pub fn levels(&self) -> usize {
        self.0.geometry.offsets.len()
    }

    /// The offsets of a level, from the outermost
    #[must_use]
    pub fn offsets(&self, level: usize) -> Vec<u32> {
        self.0.geometry.offsets.get(level).cloned().unwrap_or_default()
    }

    /// The name of the CRS the file names (a GeoJSON's `crs` member); undefined for none
    #[must_use]
    pub fn crs(&self) -> Option<String> {
        self.0.crs.clone()
    }

    /// The attributes' names, in the order of their columns
    #[must_use]
    pub fn names(&self) -> Vec<String> {
        self.0.attributes.names.clone()
    }

    /// How column `index` is held: 0 numbers (`numbers`, `valid`), 1 texts (`textOffsets`, `textBytes`, `valid`),
    /// 2 values of mixed types (`values`)
    #[wasm_bindgen(js_name = columnType)]
    #[must_use]
    pub fn column_type(&self, index: usize) -> u8 {
        match self.0.attributes.columns.get(index) {
            Some(Column::Numbers { .. }) => 0,
            Some(Column::Texts { .. }) => 1,
            _ => 2,
        }
    }

    /// The numbers of column `index`, one per feature (0 where none); empty for another type
    #[must_use]
    pub fn numbers(&self, index: usize) -> Vec<f64> {
        match self.0.attributes.columns.get(index) {
            Some(Column::Numbers { values, .. }) => values.clone(),
            _ => Vec::new(),
        }
    }

    /// 1 where a feature has a value in column `index`, 0 where it has none; undefined when all have one
    #[must_use]
    pub fn valid(&self, index: usize) -> Option<Vec<u8>> {
        match self.0.attributes.columns.get(index) {
            Some(Column::Numbers { valid, .. } | Column::Texts { valid, .. }) => {
                valid.as_ref().map(|v| v.iter().map(|&v| u8::from(v)).collect())
            }
            _ => None,
        }
    }

    /// The texts of column `index`: feature i's UTF-8 bytes from `offsets[i]` to `offsets[i + 1]` of `textBytes`
    #[wasm_bindgen(js_name = textOffsets)]
    #[must_use]
    pub fn text_offsets(&self, index: usize) -> Vec<u32> {
        match self.0.attributes.columns.get(index) {
            Some(Column::Texts { offsets, .. }) => offsets.clone(),
            _ => Vec::new(),
        }
    }

    /// The UTF-8 bytes of column `index`'s texts, one after the other
    #[wasm_bindgen(js_name = textBytes)]
    #[must_use]
    pub fn text_bytes(&self, index: usize) -> Vec<u8> {
        match self.0.attributes.columns.get(index) {
            Some(Column::Texts { text, .. }) => text.as_bytes().to_vec(),
            _ => Vec::new(),
        }
    }

    /// The values of column `index` as a JSON array, one per feature (null, booleans, numbers, texts)
    #[must_use]
    pub fn values(&self, index: usize) -> String {
        let Some(column) = self.0.attributes.columns.get(index) else {
            return "[]".to_owned();
        };
        let values: Vec<serde_json::Value> = (0..column.len()).map(|i| json_of(&column.value(i))).collect();

        serde_json::Value::Array(values).to_string()
    }
}

/// A file's features in a kind (0 points, 1 lines, 2 polygons): `format` one of `geojson`, `kml`, `gpx`, `csv`,
/// `topojson`. A CSV's columns of longitudes and latitudes, of WKT, and its separator, found from its header when not
/// given (empty); `name` a TopoJSON's object (empty: its first)
///
/// # Errors
/// An unknown format, or a file its reader refuses
#[wasm_bindgen(js_name = readFile)]
#[expect(
    clippy::too_many_arguments,
    reason = "the options of the formats, each a text from JavaScript"
)]
pub fn read_file(
    format: &str,
    bytes: &[u8],
    kind: u8,
    lon: &str,
    lat: &str,
    wkt: &str,
    delimiter: &str,
    name: &str,
) -> Result<FileFeatures, JsError> {
    let kind = kind_of(kind);
    let features = match format {
        "geojson" => geojson::read(bytes, kind).map_err(|e| file_error(format, &e))?,
        "kml" => kml::read(bytes, kind).map_err(|e| file_error(format, &e))?,
        "gpx" => gpx::read(bytes, kind).map_err(|e| file_error(format, &e))?,
        "topojson" => topojson::read(bytes, given(name), kind).map_err(|e| file_error(format, &e))?,
        "csv" => {
            let options = csv::Options {
                lon: given(lon).map(str::to_owned),
                lat: given(lat).map(str::to_owned),
                wkt: given(wkt).map(str::to_owned),
                delimiter: delimiter.chars().next(),
            };

            csv::read(bytes, &options, kind).map_err(|e| file_error(format, &e))?
        }
        other => return Err(JsError::new(&format!("isard: no reader of the format {other}"))),
    };

    Ok(FileFeatures(features))
}

/// A Shapefile's features in a kind from its parts: its `.shp`, and as far as given its `.dbf`, its `.cpg`'s encoding
/// (empty: UTF-8 when its texts read as such, else Windows-1252)
///
/// # Errors
/// A `.shp` that is not one
#[wasm_bindgen(js_name = readShapefile)]
pub fn read_shapefile(shp: Vec<u8>, dbf: Option<Vec<u8>>, cpg: &str, kind: u8) -> Result<FileFeatures, JsError> {
    let parts = shapefile::Parts {
        shp,
        dbf,
        prj: None,
        cpg: given(cpg).map(str::to_owned),
    };

    shapefile::read(&parts, kind_of(kind))
        .map(FileFeatures)
        .map_err(|e| file_error("Shapefile", &e))
}

/// Whether `readShapefile` reads a `.dbf`'s texts in the encoding a `.cpg` names (UTF-8, Windows-1252, Latin-1)
#[wasm_bindgen(js_name = readsEncoding)]
#[must_use]
pub fn reads_encoding(label: &str) -> bool {
    shapefile::reads_encoding(label)
}

/// Where the parts of the Shapefile of base name `name` (empty: the first) are in a zip archive, for the page to
/// inflate them: for the `.shp`, `.dbf`, `.prj` and `.cpg` in turn, the start and end of its bytes in the archive, its
/// compression (0 stored, 8 deflated) and the most bytes it may inflate to, or four -1 for a part missing
///
/// # Errors
/// What is not a zip archive, or one without such a Shapefile
#[wasm_bindgen(js_name = shapefileInZip)]
pub fn shapefile_in_zip(archive: &[u8], name: &str) -> Result<Vec<f64>, JsError> {
    let entries = zip::entries(archive).map_err(|e| file_error("zip", &e))?;
    let found = shapefile::ZipParts::find(&entries, given(name)).map_err(|e| file_error("zip", &e))?;
    let base = archive.as_ptr() as usize;
    let place = |index: Option<usize>| -> [f64; 4] {
        index.map_or([-1.0; 4], |i| {
            let entry = &entries[i];
            let start = entry.data.as_ptr() as usize - base;

            [
                start as f64,
                (start + entry.data.len()) as f64,
                f64::from(entry.method),
                bounds::inflation_limit(entry.data.len()) as f64,
            ]
        })
    };

    Ok([Some(found.shp), found.dbf, found.prj, found.cpg]
        .into_iter()
        .flat_map(place)
        .collect())
}

/// The tiles of a WFS followed (`followWfs`), each one's features read from its GeoJSON as it arrives and kept until the
/// engine lets the tile go (`isard_layers::feature_layers::follow`, which says which tiles to download, show and drop);
/// the tiles shown gathered into the layer's data, one feature once by its id. `free()` once the following stops
#[wasm_bindgen]
pub struct FollowedTiles {
    kind: Kind,
    /// The CRS the features are asked in, for an answer that does not name it
    crs: Option<String>,
    /// The features of each tile, by its node in the engine's tree
    tiles: std::collections::HashMap<u32, Features>,
}

#[wasm_bindgen]
impl FollowedTiles {
    /// No tile yet; their features read in `kind` (0 points, 1 lines, 2 polygons), in `crs` when an answer does not
    /// name its CRS (undefined: longitudes and latitudes)
    #[wasm_bindgen(constructor)]
    #[must_use]
    pub fn new(kind: u8, crs: Option<String>) -> Self {
        Self {
            kind: kind_of(kind),
            crs,
            tiles: std::collections::HashMap::new(),
        }
    }

    /// Tile `node`'s features, from its answer's GeoJSON
    ///
    /// # Errors
    /// The answer is not GeoJSON
    pub fn add(&mut self, node: u32, answer: &[u8]) -> Result<(), JsError> {
        let mut features = geojson::read(answer, self.kind).map_err(|e| file_error("WFS's GeoJSON", &e))?;

        if features.crs.is_none() {
            features.crs.clone_from(&self.crs);
        }
        self.tiles.insert(node, features);

        Ok(())
    }

    /// Lets go of tile `node`'s features
    pub fn remove(&mut self, node: u32) {
        self.tiles.remove(&node);
    }

    /// The features of the tiles `nodes` loaded, gathered in their order, one feature once by its id
    #[must_use]
    pub fn gather(&self, nodes: &[u32]) -> FileFeatures {
        let parts: Vec<&Features> = nodes.iter().filter_map(|node| self.tiles.get(node)).collect();
        let mut features = gather::gather(&parts, self.kind);

        if features.crs.is_none() {
            features.crs.clone_from(&self.crs);
        }

        FileFeatures(features)
    }

    /// Where each feature `gather(nodes)` keeps comes from, in its order: its tile's node and its index in that tile,
    /// two numbers each (for a page that keeps each tile's properties: the extrusions')
    #[must_use]
    pub fn kept(&self, nodes: &[u32]) -> Vec<u32> {
        let loaded: Vec<(u32, &Features)> = nodes
            .iter()
            .filter_map(|&node| Some((node, self.tiles.get(&node)?)))
            .collect();
        let parts: Vec<&Features> = loaded.iter().map(|&(_, features)| features).collect();

        loaded
            .iter()
            .zip(gather::kept(&parts))
            .flat_map(|(&(node, _), kept)| kept.into_iter().flat_map(move |i| [node, i as u32]))
            .collect()
    }

    /// Tile `node`'s features as its answer gave them; undefined for a tile not loaded
    #[must_use]
    pub fn tile(&self, node: u32) -> Option<FileFeatures> {
        self.tiles.get(&node).cloned().map(FileFeatures)
    }
}
