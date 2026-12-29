//! The archives module (`isard_archives_bg.wasm`): the tiles of a `PMTiles` archive, an `MBTiles` file or a
//! `GeoPackage`'s tile table (`pmtiles://<file>/{z}/{x}/{y}`, `mbtiles://…`, `gpkg://<file>/<table>/…`), read in place
//! by range requests through the page's or the worker's `fetch` (`isard-system::web`, with the page's request rules)
//! and decompressed, by `isard-layers`' `xyz::archive`, the one reader of isard (natively too); and a Cloud-Optimized
//! `GeoTIFF`'s head and tiles (`cog://<file>/<level>/<column>/<row>`), by `xyz::cog`. Out of the vector tiles module, which every vector map
//! loads: the page or a worker loads it with its first file (`cartography/archives.ts`).

use isard_layers::vector_tiles::basic_style::basic_style;
use isard_layers::xyz::archive::{self, ArchivedTile};
use isard_layers::xyz::cog::{self, CogTile, Colors};
use isard_layers::xyz::file_grid::tile_values;
use isard_layers::xyz::reprojection::Matrix;
use isard_system::web::values::object;
use isard_system::web::{Browser, FetchPriority, failures};
use wasm_bindgen::prelude::*;

/// The bytes of the tile of a file at `url` (`pmtiles://<file>/{z}/{x}/{y}` or `mbtiles://…`), decompressed, read at
/// `priority`, aborted with `signal`; undefined where the file has no tile
///
/// # Errors
///
/// `isard: <url>: …`: not such a URL, the file could not be read, or is not of its kind
#[wasm_bindgen(js_name = readArchiveTile, unchecked_return_type = "Uint8Array<ArrayBuffer> | undefined")]
pub async fn read_archive_tile(
    url: String,
    priority: FetchPriority,
    signal: web_sys::AbortSignal,
) -> Result<JsValue, JsValue> {
    let tile = ArchivedTile::of_url(&url).ok_or_else(|| {
        JsError::new(&format!(
            "isard: {url}: not a pmtiles://, mbtiles:// or gpkg:// tile URL"
        ))
    })?;
    let bytes = archive::tile(&Browser::new(Some(signal)), &tile, priority.into())
        .await
        .map_err(|error| failures::thrown(&url, &error))?;

    Ok(bytes.map_or(JsValue::UNDEFINED, |bytes| js_sys::Uint8Array::from(&bytes[..]).into()))
}

/// What the file of tiles at `url` (`pmtiles://<file>` or `mbtiles://<file>`) holds: `tileType` (`mvt`, `png`,
/// `jpeg`, `webp`, `avif` or `unknown`), its shallowest and deepest levels, and its JSON metadata as text (a `PMTiles`
/// archive's own; an `MBTiles` file's `metadata` table as an object of strings)
///
/// # Errors
///
/// `isard: <url>: …`: not such a URL, the file could not be read, or is not of its kind
#[wasm_bindgen(
    js_name = describeArchive,
    unchecked_return_type = "{ tileType: string; minZoom: number; maxZoom: number; bounds: [west: number, south: number, east: number, north: number] | undefined; metadata: string }"
)]
pub async fn describe_archive(url: String) -> Result<JsValue, JsError> {
    let description = archive::describe(&Browser::new(None), &url)
        .await
        .map_err(|error| JsError::new(&format!("isard: {url}: {error}")))?;
    let object = js_sys::Object::new();
    let set = |key: &str, value: JsValue| js_sys::Reflect::set(&object, &JsValue::from_str(key), &value);

    set("tileType", description.tile_type.into())
        .and_then(|_| set("minZoom", description.zooms.0.into()))
        .and_then(|_| set("maxZoom", description.zooms.1.into()))
        .and_then(|_| {
            set(
                "bounds",
                description
                    .bounds
                    .map(|bounds| bounds.map(JsValue::from).iter().collect::<js_sys::Array>())
                    .into(),
            )
        })
        .and_then(|_| set("metadata", description.metadata.into()))
        .map_err(|_| JsError::new("isard: an archive's description could not be made"))?;

    Ok(object.into())
}

/// What the file of tiles at `url` (`pmtiles://<file>` or `mbtiles://<file>`, absolute) is added to a map as
/// (`map.addPmtiles`, `map.addMbtiles`, `archive::layer`): `vector` tiles or images, the levels of its tiles, its
/// credits as text, and the plain style of its vector layers (`basicStyle`, its source the file), as JSON
///
/// # Errors
///
/// `isard: <url>: …`: not such a URL, the file could not be read, or is not of its kind
#[wasm_bindgen(
    js_name = archiveLayer,
    unchecked_return_type = "{ vector: boolean; minZoom: number; maxZoom: number; attribution: string | undefined; style: string }"
)]
pub async fn archive_layer(url: String) -> Result<JsValue, JsError> {
    let layer = archive::describe(&Browser::new(None), &url)
        .await
        .map_err(|error| JsError::new(&format!("isard: {url}: {error}")))?
        .layer();
    let source = serde_json::Map::from_iter([("url".to_owned(), serde_json::Value::from(url.as_str()))]);
    let style = basic_style(&source, &layer.layers).to_string();
    let object = js_sys::Object::new();
    let set = |key: &str, value: JsValue| js_sys::Reflect::set(&object, &JsValue::from_str(key), &value);

    set("vector", layer.vector.into())
        .and_then(|_| set("minZoom", layer.zooms.0.into()))
        .and_then(|_| set("maxZoom", layer.zooms.1.into()))
        .and_then(|_| set("attribution", layer.attribution.into()))
        .and_then(|_| set("style", style.into()))
        .map_err(|_| JsError::new("isard: an archive's layer could not be made"))?;

    Ok(object.into())
}

/// The tile tables of the `GeoPackage` at `url` (`gpkg://<file>`, absolute), as JSON: each table's name, its CRS as
/// the file holds it (`srs`: its `id`, `organization`, `code` and WKT `definition`) and its levels as a tile matrix
/// set's `matrices` (`archive::geopackage`), in the order the file lists them
///
/// # Errors
///
/// `isard: <url>: …`: not such a URL, or the file could not be read
#[wasm_bindgen(js_name = geoPackageTiles)]
pub async fn geopackage_tiles(url: String) -> Result<String, JsError> {
    let failed = |error: String| JsError::new(&format!("isard: {url}: {error}"));
    let tables = archive::geopackage_tile_tables(&Browser::new(None), &url)
        .await
        .map_err(failed)?;

    serde_json::to_string(&tables).map_err(|error| failed(error.to_string()))
}

/// The tables of the `GeoPackage` at `url` (`gpkg://<file>`, absolute), as JSON, in the order the file lists them: each
/// one's `table`, `dataType`, `identifier`, `description` and `srsId` (null for a table without a CRS)
///
/// # Errors
///
/// `isard: <url>: …`: not such a URL, or the file could not be read
#[wasm_bindgen(js_name = geoPackageContents)]
pub async fn geopackage_contents(url: String) -> Result<String, JsError> {
    let failed = |error: String| JsError::new(&format!("isard: {url}: {error}"));
    let contents = archive::geopackage_contents(&Browser::new(None), &url)
        .await
        .map_err(failed)?;

    serde_json::to_string(&contents).map_err(|error| failed(error.to_string()))
}

/// The CRS of id `id` in the `GeoPackage` at `url` (`gpkg://<file>`, absolute), as JSON (`id`, `organization`, `code`,
/// WKT `definition`); null for one it does not have
///
/// # Errors
///
/// `isard: <url>: …`: not such a URL, or the file could not be read
#[wasm_bindgen(js_name = geoPackageSrs)]
pub async fn geopackage_srs(url: String, id: f64) -> Result<String, JsError> {
    let failed = |error: String| JsError::new(&format!("isard: {url}: {error}"));
    let srs = archive::geopackage_srs(&Browser::new(None), &url, id as i64)
        .await
        .map_err(failed)?;

    serde_json::to_string(&srs).map_err(|error| failed(error.to_string()))
}

/// The features of the table `table` of the `GeoPackage` at `url` (`gpkg://<file>`, absolute): its CRS as JSON (`srs`, as
/// `geoPackageSrs` gives it), each one's geometry in flat arrays, in that CRS (`shapes`, `positions`, `heights`:
/// `isard_data`'s `MixedGeometries`), and their `properties`, a JSON array of an object each
///
/// # Errors
///
/// `isard: <url>: …`: not such a URL, the file could not be read, or has no such table
#[wasm_bindgen(
    js_name = geoPackageFeatures,
    unchecked_return_type = "{ srs: string; shapes: Uint32Array; positions: Float64Array; heights: Float64Array; properties: string }"
)]
pub async fn geopackage_features(url: String, table: String) -> Result<JsValue, JsError> {
    let failed = |error: String| JsError::new(&format!("isard: {url}: {error}"));
    let read = archive::geopackage_features(&Browser::new(None), &url, &table)
        .await
        .map_err(failed)?;
    let srs = serde_json::to_string(&read.srs).map_err(|error| failed(error.to_string()))?;
    let geometries = &read.geometries;

    Ok(object(&[
        ("srs", srs.into()),
        ("shapes", js_sys::Uint32Array::from(&geometries.shapes[..]).into()),
        (
            "positions",
            js_sys::Float64Array::from(&geometries.positions[..]).into(),
        ),
        ("heights", js_sys::Float64Array::from(&geometries.heights[..]).into()),
        ("properties", read.properties.as_str().into()),
    ]))
}

/// The head of the Cloud-Optimized `GeoTIFF` at `url` (absolute): its levels as the matrices of a grid (`ids`, and 12
/// `numbers` each: resolution, its height, origin x and y, tile width and height, matrix width and height, no
/// limits), the box of its image in its CRS (`extent`), its CRS's EPSG code (none for one of its own), and whether
/// its pixels are one sample to color (`takesColors`)
///
/// # Errors
///
/// `isard: <url>: …`: the file could not be read, or is no COG
#[wasm_bindgen(
    js_name = describeCog,
    unchecked_return_type = "{ ids: string[]; numbers: Float64Array; extent: Float64Array; epsg: number | undefined; takesColors: boolean }"
)]
pub async fn describe_cog(url: String) -> Result<JsValue, JsValue> {
    let file = cog::open(&Browser::new(None), &url, isard_system::Priority::High)
        .await
        .map_err(|error| failures::thrown(&url, &error))?;
    let matrices = file.matrices();
    let numbers: Vec<f64> = matrices.iter().flat_map(Matrix::to_numbers).collect();
    let ids: js_sys::Array = matrices.iter().map(|m| JsValue::from_str(&m.id)).collect();

    Ok(object(&[
        ("ids", ids.into()),
        ("numbers", js_sys::Float64Array::from(&numbers[..]).into()),
        ("extent", js_sys::Float64Array::from(&file.extent()[..]).into()),
        ("epsg", file.epsg.into()),
        ("takesColors", file.takes_colors().into()),
    ]))
}

/// The grid of the elevations of the `GeoPackage` at `url` (absolute; its first table of them): its levels as the
/// matrices of a grid (`ids`, `numbers`, as `describeCog` gives them), its box in its CRS (`extent`) and that CRS as
/// JSON (`srs`, as `geoPackageSrs` gives it)
///
/// # Errors
///
/// `isard: <url>: …`: the file could not be read, or has no elevations
#[wasm_bindgen(
    js_name = describeGeoPackageElevations,
    unchecked_return_type = "{ ids: string[]; numbers: Float64Array; extent: Float64Array; srs: string }"
)]
pub async fn describe_geopackage_elevations(url: String) -> Result<JsValue, JsValue> {
    let elevations = archive::geopackage_elevations(&Browser::new(None), &url, isard_system::Priority::High)
        .await
        .map_err(|error| failures::thrown(&url, &error))?;
    let matrices: Vec<Matrix> = elevations.tiles.matrices.iter().map(Into::into).collect();
    let numbers: Vec<f64> = matrices.iter().flat_map(Matrix::to_numbers).collect();
    let ids: js_sys::Array = matrices.iter().map(|m| JsValue::from_str(&m.id)).collect();
    let srs = serde_json::to_string(&elevations.tiles.srs).map_err(|error| JsError::new(&error.to_string()))?;

    Ok(object(&[
        ("ids", ids.into()),
        ("numbers", js_sys::Float64Array::from(&numbers[..]).into()),
        ("extent", js_sys::Float64Array::from(&elevations.extent[..]).into()),
        ("srs", srs.into()),
    ]))
}

/// The least and greatest values of the coarsest level of the COG at `url`, for the grey its one sample is colored
/// with by default; undefined if it has no value
///
/// # Errors
///
/// `isard: <url>: …`: the file or a tile could not be read
#[wasm_bindgen(js_name = cogValueRange, unchecked_return_type = "[least: number, greatest: number] | undefined")]
pub async fn cog_value_range(url: String) -> Result<JsValue, JsValue> {
    let range = cog::value_range(&Browser::new(None), &url)
        .await
        .map_err(|error| failures::thrown(&url, &error))?;

    Ok(range.map_or(JsValue::UNDEFINED, |(least, greatest)| {
        js_sys::Array::of2(&least.into(), &greatest.into()).into()
    }))
}

/// A COG's tile named by its URL
fn cog_tile(url: &str) -> Result<CogTile<'_>, JsError> {
    CogTile::of_url(url).ok_or_else(|| JsError::new(&format!("isard: {url}: not a cog:// tile URL")))
}

/// The tile of a COG at `url` (`cog://<file>/<level>/<column>/<row>`) for a raster, its pixels within the file's
/// image: `pixels` (RGBA, straight alpha) of `width` × `height`, one sample colored by `rgba` (256 colors from `min`
/// to `max`; none: grey); or a JPEG or WebP tile as its `bytes` for the browser to decode, a whole tile of which the
/// top-left `width` × `height` pixels are within the image. Undefined where the file has no tile
///
/// # Errors
///
/// `isard: <url>: …`: not such a URL, the file or the tile could not be read, or is of a compression not read
#[wasm_bindgen(
    js_name = readCogTile,
    unchecked_return_type = "{ pixels: Uint8Array<ArrayBuffer>; width: number; height: number } | { bytes: Uint8Array<ArrayBuffer>; width: number; height: number } | undefined"
)]
pub async fn read_cog_tile(
    url: String,
    priority: FetchPriority,
    signal: web_sys::AbortSignal,
    rgba: Option<Vec<u8>>,
    min: f64,
    max: f64,
) -> Result<JsValue, JsValue> {
    if rgba.as_ref().is_some_and(|rgba| rgba.len() != 1024) {
        return Err(JsError::new(&format!("isard: {url}: a palette is 256 RGBA colors, 1024 bytes")).into());
    }

    let colors = rgba.map(|rgba| Colors { rgba, min, max });
    let image = cog::image(
        &Browser::new(Some(signal)),
        &cog_tile(&url)?,
        colors.as_ref(),
        priority.into(),
    )
    .await
    .map_err(|error| failures::thrown(&url, &error))?;
    let (name, bytes, (width, height)) = match image {
        None => return Ok(JsValue::UNDEFINED),
        Some(cog::Image::Pixels(rgba, size)) => ("pixels", rgba, size),
        Some(cog::Image::Encoded { bytes, within, .. }) => ("bytes", bytes, within),
    };

    Ok(object(&[
        (name, js_sys::Uint8Array::from(&bytes[..]).into()),
        ("width", width.into()),
        ("height", height.into()),
    ]))
}

/// The values of a file's tile, a relief's altitudes (NaN where there is no data): of a COG (`cog://…`, its first
/// sample, `width` × `height` within the file's image) or of a `GeoPackage`'s elevations
/// (`gpkg-elevations://<file>/<level>/<column>/<row>`). Undefined where the file has no tile
///
/// # Errors
///
/// `isard: <url>: …`: not such a URL, the file or the tile could not be read, or its tiles are images
#[wasm_bindgen(
    js_name = readFileValues,
    unchecked_return_type = "{ values: Float32Array<ArrayBuffer>; width: number; height: number } | undefined"
)]
pub async fn read_file_values(
    url: String,
    priority: FetchPriority,
    signal: web_sys::AbortSignal,
) -> Result<JsValue, JsValue> {
    let values = tile_values(&Browser::new(Some(signal)), &url, priority.into())
        .await
        .map_err(|error| failures::thrown(&url, &error))?;
    let Some((values, (width, height))) = values else {
        return Ok(JsValue::UNDEFINED);
    };

    Ok(object(&[
        ("values", js_sys::Float32Array::from(&values[..]).into()),
        ("width", width.into()),
        ("height", height.into()),
    ]))
}

/// A plain MapLibre style, as JSON, for vector tiles known only by their layers' names: `source` the JSON of its
/// vector source's fields (`url`, or `tiles`, `minzoom`, `maxzoom`)
///
/// # Errors
///
/// `isard: …`: `source` is not a JSON object
#[wasm_bindgen(js_name = basicStyle)]
#[expect(clippy::needless_pass_by_value, reason = "wasm-bindgen takes lists of texts owned")]
pub fn basic_style_of(source: &str, layers: Vec<String>) -> Result<String, JsError> {
    let serde_json::Value::Object(source) = serde_json::from_str(source)
        .map_err(|error| JsError::new(&format!("isard: a basic style's source: {error}")))?
    else {
        return Err(JsError::new("isard: a basic style's source is not an object"));
    };

    Ok(basic_style(&source, &layers).to_string())
}

isard_system::export_request_rules!();
