//! A style loaded as a vector basemap reads it, in one place for the page and the native application: fetched by its
//! URL through the `Fetch` port (or given as text), its first vector source and its raster sources resolved to their
//! tiles' URL template and deepest level (their TileJSON fetched when they name one instead of their tiles), and only
//! the layers of those sources and the background kept. A source in an archive (`pmtiles://`, `mbtiles://`) is read by
//! the host (`Archives`).
//!
//! A source's `minzoom` and `bounds` are not read: its tiles are asked for there too, and found missing.

use super::json::Json;
use isard_system::{Fetch, FetchError, IntoBytes, Request, SILENCE, Timeout};
use std::fmt;
use std::time::Duration;

/// Deepest level of a vector source that does not give its own: that of OpenMapTiles' tiles, isard's own choice (the
/// style specification says 22)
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
    /// The URL template of its tiles (`{-y}` for the row of a source whose rows are counted from the south,
    /// `"scheme": "tms"`)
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
    /// Why some of its raster sources could not be read, for the host to say: their layers are left out, the rest of
    /// the style is drawn
    pub unread: Vec<LoadError>,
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

/// Reads the sources the style keeps in an archive (`pmtiles://`, `mbtiles://`): the page's archive readers, whose
/// module (`bindings/archives`) is loaded with the first archive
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
    /// A vector source after the first, whose layers are not drawn: its name
    SecondVectorSource(String),
    /// A source has no tiles: its name
    NoTiles(String),
    /// An archive could not be read: its URL and why
    Archive(String, String),
}

impl fmt::Display for LoadError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Fetch(url, error) => write!(f, "{url}: {error}"),
            Self::SecondVectorSource(name) => write!(f, "{name}: only the first vector source of a style is drawn"),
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

/// The style at `input` loaded: fetched through `fetch` if it is a URL, its first vector source and its raster sources
/// resolved (in an archive through `archives`, else their tiles, else their TileJSON), its layers of other sources and
/// kinds (hillshade, heatmap…) left out. A raster source that cannot be read is left out too, as are
/// the vector sources after the first (`LoadedStyle::unread`)
///
/// # Errors
///
/// The style could not be fetched or is not one, it has no vector source, or that source could not be read
/// (`LoadError`)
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
    let vector = resolve(fetch, archives, source, vector).await?;
    let (mut rasters, mut unread) = (Vec::new(), Vec::new());

    for (name, raster) in sources.iter().filter(|(_, s)| kind(s) == Some("raster")) {
        match resolve(fetch, archives, name, raster).await {
            Ok(found) => rasters.push(RasterSource {
                name: name.clone(),
                tiles: found.tiles,
                max_zoom: found.max_zoom.unwrap_or(DEFAULT_RASTER_MAX_ZOOM),
                tile_size: found.tile_size.unwrap_or(DEFAULT_RASTER_TILE_SIZE),
            }),
            Err(error) => unread.push(error),
        }
    }

    let others = sources
        .iter()
        .filter(|(name, s)| kind(s) == Some("vector") && name != source);

    unread.extend(others.map(|(name, _)| LoadError::SecondVectorSource(name.clone())));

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
        tiles: vector.tiles,
        max_zoom: vector.max_zoom.unwrap_or(DEFAULT_MAX_ZOOM),
        rasters,
        unread,
    })
}

/// How long a file of a style may take (the style, a TileJSON, a sprite): the map is not idle meanwhile, and a server
/// that never answers would keep it so. Its body has the time of some megabytes on a slow connection
const TIMEOUT: Timeout = Timeout {
    answer: SILENCE,
    body: Duration::from_secs(120),
};

/// A GET of a file of a style, within `TIMEOUT`
pub(super) fn request(url: impl Into<String>) -> Request {
    Request {
        timeout: Some(TIMEOUT),
        ..Request::new(url)
    }
}

/// The JSON at `url`, None if it is not JSON
async fn fetch_json(fetch: &impl Fetch<Body: IntoBytes>, url: &str) -> Result<Option<Json>, LoadError> {
    let body = fetch
        .fetch(&request(url))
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

/// A source's tiles, as its style and its TileJSON give them
struct Found {
    /// Their URL template
    tiles: String,
    max_zoom: Option<u8>,
    tile_size: Option<u32>,
}

/// The tiles of `source`, called `name` in the style: read from its archive, else its first tile template, else that
/// of its TileJSON; what the source says itself (its deepest level, its tiles' size, its rows' order) before what its
/// archive or its TileJSON says, as MapLibre reads them
async fn resolve(
    fetch: &impl Fetch<Body: IntoBytes>,
    archives: &impl Archives,
    name: &str,
    source: &Json,
) -> Result<Found, LoadError> {
    let given = url(source).or(first_tile(source)).unwrap_or_default();
    let archive = archives
        .tiles(given)
        .await
        .map_err(|error| LoadError::Archive(given.to_owned(), error))?;

    if let Some(archive) = archive {
        return Ok(Found {
            tiles: archive.tiles,
            max_zoom: source.get("maxzoom").and_then(level).or(archive.max_zoom),
            tile_size: tile_size(source),
        });
    }

    let tilejson = match (first_tile(source), url(source)) {
        (None, Some(url)) => tilejson(fetch_json(fetch, url).await?, url)?,
        _ => Json::Null,
    };
    let field = |key: &str| source.get(key).or(tilejson.get(key));
    let tiles = first_tile(source)
        .or(first_tile(&tilejson))
        .ok_or_else(|| LoadError::NoTiles(name.to_owned()))?;
    let from_the_south = field("scheme").and_then(Json::as_str) == Some("tms");

    Ok(Found {
        tiles: if from_the_south {
            tiles.replace("{y}", "{-y}")
        } else {
            tiles.to_owned()
        },
        max_zoom: field("maxzoom").and_then(level),
        tile_size: tile_size(source).or(tile_size(&tilejson)),
    })
}

/// A TileJSON checked: its tiles, a list of texts, and its deepest level, a number if it gives one
fn tilejson(json: Option<Json>, url: &str) -> Result<Json, LoadError> {
    json.filter(|json| {
        let tiles = json.get("tiles").and_then(Json::as_array);

        tiles.is_some_and(|tiles| tiles.iter().all(|t| t.as_str().is_some()))
            && json.get("maxzoom").is_none_or(|z| z.as_f64().is_some())
    })
    .ok_or_else(|| LoadError::NotATileJson(url.to_owned()))
}

/// The first tile template of a source or a TileJSON
fn first_tile(source: &Json) -> Option<&str> {
    source.get("tiles")?.as_array()?.first()?.as_str()
}

/// The size of the tiles of a source or a TileJSON, in CSS pixels
fn tile_size(source: &Json) -> Option<u32> {
    source.get("tileSize").and_then(Json::as_f64).map(|size| size as u32)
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
        Json::Object(entries) => entries.iter_mut().rev().find(|(k, _)| k == key).map(|(_, v)| v),
        _ => None,
    }
}

/// A level of the tiles' pyramid (0 to 30), from a JSON number
fn level(json: &Json) -> Option<u8> {
    json.as_f64().filter(|z| (0.0..=30.0).contains(z)).map(|z| z as u8)
}
