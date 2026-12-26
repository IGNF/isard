//! A style loaded as a vector basemap reads it, in one place for the page and the native application: fetched by its
//! URL through the `Fetch` port (or given as text), its first vector source resolved to its tiles' URL template and
//! deepest level (its TileJSON fetched when the source names one instead of its tiles), its raster sources of tiles,
//! and only the layers of those sources and the background kept. A source in an archive (`pmtiles://`, `mbtiles://`)
//! is read by the caller (`Archives`) until the archives' slice (`layers::xyz`).

use super::json::Json;
use isard_system::{Fetch, FetchError, IntoBytes, Request};
use std::fmt;

/// Deepest level of a vector source that does not give its own
pub const DEFAULT_MAX_ZOOM: u8 = 14;
/// Deepest level of a raster source that does not give its own
pub const DEFAULT_RASTER_MAX_ZOOM: u8 = 22;
/// Tile size of a raster source that does not give its own, in CSS pixels (MapLibre's `tileSize`)
pub const DEFAULT_RASTER_TILE_SIZE: u32 = 512;

/// A style to load: its URL, or its JSON text
#[derive(Clone, Copy, Debug)]
pub enum StyleInput<'a> {
    /// Fetched there
    Url(&'a str),
    /// Given as it is
    Text(&'a str),
}

/// A source's tiles: their URL template (`…/{z}/{x}/{y}…`) and the source's deepest level, if it says
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SourceTiles {
    /// The URL template of its tiles
    pub tiles: String,
    /// Its deepest level, if known
    pub max_zoom: Option<u8>,
}

/// A raster source of the style, drawn into the same images (a shaded relief at low zoom)
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RasterSource {
    /// Its name in the style's `sources`
    pub name: String,
    /// The URL template of its tiles
    pub tiles: String,
    /// Its deepest level
    pub max_zoom: u8,
    /// Its tiles' size, in CSS pixels
    pub tile_size: u32,
}

/// A style loaded
#[derive(Clone, Debug, PartialEq)]
pub struct LoadedStyle {
    /// The style, only the layers of its vector source, of its raster sources and its background kept
    pub style: Json,
    /// Its vector source's name in `sources`
    pub source: String,
    /// The URL template of the vector source's tiles
    pub tiles: String,
    /// The vector source's deepest level
    pub max_zoom: u8,
    /// Its raster sources of tiles, in the style's order
    pub rasters: Vec<RasterSource>,
}

impl LoadedStyle {
    /// Its layers, in the style's order
    #[must_use]
    pub fn layers(&self) -> &[Json] {
        self.style
            .get("layers")
            .and_then(Json::as_array)
            .map_or(&[], Vec::as_slice)
    }

    /// The style with its `fill-extrusion` layers as flat fills in their color, as a backdrop draws them (the map's
    /// basemap): their buildings are not raised
    #[must_use]
    pub fn with_flat_buildings(mut self) -> Self {
        if let Some(Json::Array(layers)) = field_mut(&mut self.style, "layers") {
            for layer in layers.iter_mut().filter(|layer| kind(layer) == Some("fill-extrusion")) {
                flatten_extrusion(layer);
            }
        }

        self
    }
}

/// Makes a `fill-extrusion` layer a `fill`: the paint properties a fill has too take its names, the others (its
/// height, its base) are left out
fn flatten_extrusion(layer: &mut Json) {
    let paint = layer.get("paint").and_then(object).unwrap_or_default();
    let flat = paint
        .into_iter()
        .filter_map(|(name, value)| {
            let property = name.strip_prefix("fill-extrusion-")?;

            matches!(
                property,
                "color" | "opacity" | "pattern" | "translate" | "translate-anchor"
            )
            .then(|| (format!("fill-{property}"), value))
        })
        .collect();

    layer.set("type", Json::String("fill".to_owned()));
    layer.set("paint", Json::Object(flat));
}

/// Reads the sources the style keeps in an archive (`pmtiles://`, `mbtiles://`): the page's archive readers until the
/// archives' slice
pub trait Archives {
    /// The tiles of the source given as `url` (its `url`, or its first tile template) if it is in an archive, None
    /// if it is not
    ///
    /// # Errors
    ///
    /// The archive could not be read
    fn tiles(&self, url: &str) -> impl Future<Output = Result<Option<SourceTiles>, String>>;
}

/// No archive: every source is fetched as it is (the native application)
#[derive(Clone, Copy, Debug, Default)]
pub struct NoArchives;

impl Archives for NoArchives {
    #[expect(clippy::unused_async_trait_impl, reason = "answered at once")]
    async fn tiles(&self, _url: &str) -> Result<Option<SourceTiles>, String> {
        Ok(None)
    }
}

/// Why a style could not be loaded
#[derive(Clone, Debug, PartialEq)]
pub enum LoadError {
    /// A document could not be fetched: its URL and why
    Fetch(String, FetchError),
    /// Nothing at a document's URL (204, 404, 410)
    Missing(String),
    /// The style is not a MapLibre style: where it comes from (its URL, or `the style`)
    NotAStyle(String),
    /// A TileJSON is not one: its URL
    NotATileJson(String),
    /// The style has no vector source
    NoVectorSource,
    /// The vector source has no tiles: its name
    NoTiles(String),
    /// An archive could not be read: its URL and why
    Archive(String, String),
}

impl fmt::Display for LoadError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Fetch(url, error) => write!(f, "{url}: {error}"),
            Self::Missing(url) => write!(f, "{url}: nothing there"),
            Self::NotAStyle(from) => write!(f, "{from}: not a MapLibre style"),
            Self::NotATileJson(url) => write!(f, "{url}: not a TileJSON"),
            Self::NoVectorSource => f.write_str("the style has no vector source"),
            Self::NoTiles(name) => write!(f, "the source {name} has no tiles"),
            Self::Archive(url, error) => write!(f, "{url}: {error}"),
        }
    }
}

impl std::error::Error for LoadError {}

/// The style at `input` loaded: fetched through `fetch` if it is a URL, its first vector source resolved (in an
/// archive through `archives`, else its tiles, else its TileJSON), its raster sources of tiles, its layers of other
/// sources and kinds (hillshade, heatmap…) left out
///
/// # Errors
///
/// A document fetched failed or is not what it should be, the style has no vector source or that source no tiles, an
/// archive could not be read (`LoadError`)
pub async fn load_style(
    fetch: &impl Fetch<Body: IntoBytes>,
    archives: &impl Archives,
    input: StyleInput<'_>,
) -> Result<LoadedStyle, LoadError> {
    let mut style = match input {
        StyleInput::Url(url) => style(fetch_json(fetch, url).await?.as_ref(), url)?,
        StyleInput::Text(text) => style(Json::parse(text).ok().as_ref(), "the style")?,
    };
    let sources = style.get("sources").and_then(object).unwrap_or_default();
    let (source, vector) = sources
        .iter()
        .find(|(_, s)| kind(s) == Some("vector"))
        .ok_or(LoadError::NoVectorSource)?;
    let given = resolve(archives, vector).await?;
    let tilejson = match (&given.tiles, url(vector)) {
        (None, Some(url)) => Some(tilejson(fetch_json(fetch, url).await?.as_ref(), url)?),
        _ => None,
    };
    let max_zoom = given.max_zoom.or(tilejson.as_ref().and_then(|t| t.max_zoom));
    let tiles = given
        .tiles
        .or(tilejson.and_then(|t| t.tiles))
        .ok_or_else(|| LoadError::NoTiles(source.clone()))?;
    let mut rasters = Vec::new();

    for (name, raster) in sources.iter().filter(|(_, s)| kind(s) == Some("raster")) {
        let given = resolve(archives, raster).await?;

        if let Some(tiles) = given.tiles {
            rasters.push(RasterSource {
                name: name.clone(),
                tiles,
                max_zoom: given.max_zoom.unwrap_or(DEFAULT_RASTER_MAX_ZOOM),
                tile_size: raster
                    .get("tileSize")
                    .and_then(Json::as_f64)
                    .map_or(DEFAULT_RASTER_TILE_SIZE, |size| size as u32),
            });
        }
    }

    let source = source.clone();
    let kept = |layer: &Json| {
        let of = layer.get("source").and_then(Json::as_str);

        match layer.get("type").and_then(Json::as_str) {
            Some("background") => true,
            Some("raster") => rasters.iter().any(|r| Some(r.name.as_str()) == of),
            _ => of == Some(source.as_str()),
        }
    };

    if let Some(Json::Array(layers)) = field_mut(&mut style, "layers") {
        layers.retain(kept);
    }

    Ok(LoadedStyle {
        style,
        source,
        tiles,
        max_zoom: max_zoom.unwrap_or(DEFAULT_MAX_ZOOM),
        rasters,
    })
}

/// The JSON at `url`, None if it is not JSON
async fn fetch_json(fetch: &impl Fetch<Body: IntoBytes>, url: &str) -> Result<Option<Json>, LoadError> {
    let body = fetch
        .fetch(&Request::new(url))
        .await
        .map_err(|error| LoadError::Fetch(url.to_owned(), error))?
        .ok_or_else(|| LoadError::Missing(url.to_owned()))?
        .into_bytes();

    Ok(std::str::from_utf8(&body).ok().and_then(|text| Json::parse(text).ok()))
}

/// A MapLibre style, as the SDK takes one: sources each with a type, layers each with an id and a type
fn style(json: Option<&Json>, from: &str) -> Result<Json, LoadError> {
    let not_a_style = || LoadError::NotAStyle(from.to_owned());
    let style = json.ok_or_else(not_a_style)?;
    let sources = style.get("sources").and_then(object).ok_or_else(not_a_style)?;
    let layers = style.get("layers").and_then(Json::as_array).ok_or_else(not_a_style)?;
    let has_text = |value: &Json, key: &str| value.get(key).and_then(Json::as_str).is_some();

    if sources.iter().all(|(_, s)| has_text(s, "type"))
        && layers.iter().all(|l| has_text(l, "id") && has_text(l, "type"))
    {
        Ok(style.clone())
    } else {
        Err(not_a_style())
    }
}

/// A TileJSON's tiles (its first template, None if it lists none) and deepest level
fn tilejson(json: Option<&Json>, url: &str) -> Result<Found, LoadError> {
    let not_a_tilejson = || LoadError::NotATileJson(url.to_owned());
    let json = json.ok_or_else(not_a_tilejson)?;
    let tiles = json.get("tiles").and_then(Json::as_array).ok_or_else(not_a_tilejson)?;
    let max_zoom = json.get("maxzoom");

    if !tiles.iter().all(|t| t.as_str().is_some()) || max_zoom.is_some_and(|z| z.as_f64().is_none()) {
        return Err(not_a_tilejson());
    }

    Ok(Found {
        tiles: tiles.first().and_then(Json::as_str).map(str::to_owned),
        max_zoom: max_zoom.and_then(level),
    })
}

/// A source's tiles and deepest level as far as they are known
struct Found {
    tiles: Option<String>,
    max_zoom: Option<u8>,
}

/// A source's tiles as the style gives them: read from its archive, or its first tile template (none for a source
/// naming its TileJSON), its own deepest level first
async fn resolve(archives: &impl Archives, source: &Json) -> Result<Found, LoadError> {
    let first_tile = source
        .get("tiles")
        .and_then(Json::as_array)
        .and_then(|tiles| tiles.first())
        .and_then(Json::as_str);
    let given = url(source).or(first_tile).unwrap_or_default();
    let max_zoom = source.get("maxzoom").and_then(level);
    let archive = archives
        .tiles(given)
        .await
        .map_err(|error| LoadError::Archive(given.to_owned(), error))?;

    Ok(match archive {
        Some(archive) => Found {
            tiles: Some(archive.tiles),
            max_zoom: max_zoom.or(archive.max_zoom),
        },
        None => Found {
            tiles: first_tile.map(str::to_owned),
            max_zoom,
        },
    })
}

/// A source's `url`
fn url(source: &Json) -> Option<&str> {
    source.get("url").and_then(Json::as_str)
}

/// A source's `type`
fn kind(source: &Json) -> Option<&str> {
    source.get("type").and_then(Json::as_str)
}

/// An object's entries
fn object(json: &Json) -> Option<Vec<(String, Json)>> {
    match json {
        Json::Object(entries) => Some(entries.clone()),
        _ => None,
    }
}

/// An object's value at `key`, to change
fn field_mut<'a>(json: &'a mut Json, key: &str) -> Option<&'a mut Json> {
    match json {
        Json::Object(entries) => entries.iter_mut().find(|(k, _)| k == key).map(|(_, v)| v),
        _ => None,
    }
}

/// A level of the tiles' pyramid (0 to 30), from a JSON number
fn level(json: &Json) -> Option<u8> {
    json.as_f64().filter(|z| (0.0..=30.0).contains(z)).map(|z| z as u8)
}
