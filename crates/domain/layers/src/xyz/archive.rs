//! Files that hold tiles, read in place by range requests through the `Fetch` port: a tile URL
//! `pmtiles://<archive>/{z}/{x}/{y}`, `mbtiles://<file>/{z}/{x}/{y}` or `gpkg://<file>/<table>/{z}/{x}/{y}` (with its
//! numbers in) names a tile of a file, as MapLibre's `pmtiles://` protocol does. What was read of a file (its header, directories, pages) is kept per
//! thread (a worker, a native thread), `OPENED` files at most, for the next tiles of the same file.
//!
//! - `pmtiles`: `PMTiles` v3 archives
//! - `mbtiles`: `MBTiles` files, on `graphic_engine::formats::sqlite`
//! - `geopackage`: a `GeoPackage`'s tile tables, each in its own grid, its features and its elevations, on the same
//!   reader
//! - `layer`: what a file is added to a map as (`map.addPmtiles`, `map.addMbtiles`), its credits as text
//!
//! A Cloud-Optimized `GeoTIFF` is kept open here too, its tiles read by `super::cog`.

pub mod geopackage;
pub mod layer;
mod mbtiles;
mod pmtiles;

use super::cog::TileValues;
use super::download::{ANSWER_TIMEOUT, BODY_TIMEOUT};
use super::kept::Once;
use geopackage::elevations::{ElevationTile, Elevations};
use geopackage::{Content, FeatureTable, Geopackage, Srs, TileTable};
use isard_data::bounds;
use isard_graphic_engine::formats::bytes::ReadBytes;
use isard_system::{Fetch, FetchError, IntoBytes, Priority, Request, Timeout};
use mbtiles::Mbtiles;
use pmtiles::Pmtiles;
use std::cell::RefCell;
use std::rc::Rc;

/// Files kept open per thread, the least recently used let go first. Chosen, not measured: one whose
/// server ignores ranges may hold `WHOLE_FILE_MAX`
const OPENED: usize = 16;
/// How long a range of a file, or a file read whole, may take: a tile's times
pub(super) const TIMEOUT: Timeout = Timeout {
    answer: ANSWER_TIMEOUT,
    body: BODY_TIMEOUT,
};
/// Past this, a whole file a server sent for a range request (it ignores ranges) is an error rather than kept (bytes);
/// a file dropped on the page (`blob:`) is kept whatever its size, the page holding it already
const WHOLE_FILE_MAX: usize = 64 << 20;

/// A tile of a file named by its URL
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ArchivedTile<'a> {
    /// The file's kind
    pub kind: Kind,
    /// The file's URL
    pub file: &'a str,
    /// Its level, column and row (from the north)
    pub zxy: (u8, u32, u32),
    /// Its table in a `GeoPackage`, as the URL writes it (percent-encoded); empty for the other files
    pub table: &'a str,
}

/// The kinds of files that hold tiles
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// A `PMTiles` archive (`pmtiles://`)
    Pmtiles,
    /// An `MBTiles` file (`mbtiles://`)
    Mbtiles,
    /// A `GeoPackage`'s tile tables (`gpkg://`)
    Geopackage,
    /// A Cloud-Optimized `GeoTIFF`: no URL of these names it, its tiles are read by `super::cog` (`cog://`)
    Cog,
}

impl Kind {
    /// The kind of a URL `pmtiles://…`, `mbtiles://…` or `gpkg://…` and the file's URL after it; None for another URL
    #[must_use]
    pub fn of_url(url: &str) -> Option<(Self, &str)> {
        [
            ("pmtiles://", Self::Pmtiles),
            ("mbtiles://", Self::Mbtiles),
            ("gpkg://", Self::Geopackage),
        ]
        .into_iter()
        .find_map(|(scheme, kind)| url.strip_prefix(scheme).map(|file| (kind, file)))
    }
}

impl<'a> ArchivedTile<'a> {
    /// The tile a URL `pmtiles://<archive>/{z}/{x}/{y}`, `mbtiles://<file>/{z}/{x}/{y}` or
    /// `gpkg://<file>/<table>/{z}/{x}/{y}` names; None for another URL
    #[must_use]
    pub fn of_url(url: &'a str) -> Option<Self> {
        let (kind, rest) = Kind::of_url(url)?;
        let mut parts = rest.rsplitn(4, '/');
        let y = parts.next()?.parse().ok()?;
        let x = parts.next()?.parse().ok()?;
        let z = parts.next()?.parse().ok()?;
        let file = parts.next().filter(|file| !file.is_empty())?;
        // A GeoPackage's table after its file
        let (file, table) = match kind {
            Kind::Geopackage => file.rsplit_once('/').filter(|(file, _)| !file.is_empty())?,
            _ => (file, ""),
        };

        Some(Self {
            kind,
            file,
            zxy: (z, x, y),
            table,
        })
    }
}

/// What a file holds, as its header or metadata says
#[derive(Clone, Debug, PartialEq)]
pub struct Description {
    /// What its tiles are: `mvt` (vector tiles), `png`, `jpeg`, `webp`, `avif`, or `unknown`
    pub tile_type: String,
    /// Its shallowest and deepest levels
    pub zooms: (u8, u8),
    /// `[west, south, east, north]`, degrees: a `PMTiles` archive's header's, an `MBTiles` file's `bounds` when it has them
    pub bounds: Option<[f64; 4]>,
    /// Its JSON metadata as text: a `PMTiles` archive's own, an `MBTiles` file's `metadata` table as an object of strings
    pub metadata: String,
}

/// An open file: what was read of it, and the whole file when its server sent it whole
pub(super) struct Opened {
    archive: Archive,
    whole: RefCell<Option<Rc<[u8]>>>,
}

impl Opened {
    /// The head of a file opened as a COG, read once
    pub(super) fn cog(&self) -> Option<&Once<Rc<super::cog::Cog>, FetchError>> {
        match &self.archive {
            Archive::Cog(cog) => Some(cog),
            _ => None,
        }
    }
}

enum Archive {
    Pmtiles(Pmtiles),
    Mbtiles(Mbtiles),
    Geopackage(Geopackage),
    /// A COG's head, read once
    Cog(Once<Rc<super::cog::Cog>, FetchError>),
}

thread_local! {
    /// The files open on this thread, by URL, the most recently used last
    static OPEN: RefCell<Vec<(String, Rc<Opened>)>> = const { RefCell::new(Vec::new()) };
}

/// The file at `url` of `kind`, opened the first time
pub(super) fn opened(kind: Kind, url: &str) -> Rc<Opened> {
    OPEN.with_borrow_mut(|open| {
        if let Some(at) = open.iter().position(|(file, _)| file == url) {
            let entry = open.remove(at);
            let file = entry.1.clone();

            open.push(entry);

            return file;
        }

        let archive = match kind {
            Kind::Pmtiles => Archive::Pmtiles(Pmtiles::default()),
            Kind::Mbtiles => Archive::Mbtiles(Mbtiles::default()),
            Kind::Geopackage => Archive::Geopackage(Geopackage::default()),
            Kind::Cog => Archive::Cog(Once::default()),
        };
        let file = Rc::new(Opened {
            archive,
            whole: RefCell::default(),
        });

        open.push((url.to_owned(), file.clone()));
        if open.len() > OPENED {
            open.remove(0);
        }

        file
    })
}

/// The bytes of a file at a URL by range requests through `fetch`
pub(super) struct Ranges<'a, F> {
    fetch: &'a F,
    url: &'a str,
    priority: Priority,
    whole: &'a RefCell<Option<Rc<[u8]>>>,
    /// The request that failed last: the readers of the formats only carry a sentence (`ReadBytes`)
    failed: RefCell<Option<FetchError>>,
}

impl<'a, F> Ranges<'a, F> {
    /// The bytes of `file`, at `url`, through `fetch`
    pub(super) fn new(fetch: &'a F, url: &'a str, priority: Priority, file: &'a Opened) -> Self {
        Self {
            fetch,
            url,
            priority,
            whole: &file.whole,
            failed: RefCell::default(),
        }
    }

    /// Why reading the file failed, `why` what its reader says: the request that failed, else what came is unreadable
    pub(super) fn failure(&self, why: String) -> FetchError {
        self.failed.take().unwrap_or(FetchError::Unreadable(why))
    }
}

/// `length` bytes of `whole` from `offset`, fewer past its end; both come from the file
fn slice(whole: &[u8], offset: u64, length: u64) -> Vec<u8> {
    let within = |at: u64| usize::try_from(at).map_or(whole.len(), |at| at.min(whole.len()));

    whole[within(offset)..within(offset.saturating_add(length))].to_vec()
}

impl<F: Fetch<Body: IntoBytes>> ReadBytes for Ranges<'_, F> {
    async fn read_bytes(&self, offset: u64, length: u64) -> Result<Vec<u8>, String> {
        // A damaged file's: a request cannot ask for no byte
        if length == 0 {
            return Ok(Vec::new());
        }

        let kept = self.whole.borrow().clone();

        if let Some(whole) = kept {
            return Ok(slice(&whole, offset, length));
        }

        let request = Request {
            priority: self.priority,
            range: Some(offset..offset.saturating_add(length)),
            // The file's own: a tile read from it gives its request the time its body takes
            timeout: Some(TIMEOUT),
            ..Request::new(self.url)
        };
        let body = match self.fetch.fetch(&request).await {
            Ok(Some(body)) => body.into_bytes(),
            Ok(None) => return Err("no file there".to_owned()),
            Err(error) => {
                let why = error.to_string();

                *self.failed.borrow_mut() = Some(error);

                return Err(why);
            }
        };

        // A range answered; from the start and shorter than asked, it is the whole file too
        let whole_file = body.len() as u64 > length || (offset == 0 && (body.len() as u64) < length);

        if !whole_file {
            return Ok(body);
        }

        // The whole file (its server ignoring ranges, or a small file): kept, when small enough, for the next ranges
        if body.len() > WHOLE_FILE_MAX && !self.url.starts_with("blob:") {
            return Err("the server ignores range requests (HTTP 206 expected)".to_owned());
        }

        let part = slice(&body, offset, length);

        *self.whole.borrow_mut() = Some(body.into());

        Ok(part)
    }
}

/// The bytes of a tile of a file (decompressed), None where the file has none; `priority` its requests'
///
/// # Errors
///
/// The file could not be read, or is not of its kind (`FetchError::Unreadable`)
pub async fn tile<F: Fetch<Body: IntoBytes>>(
    fetch: &F,
    tile: &ArchivedTile<'_>,
    priority: Priority,
) -> Result<Option<Vec<u8>>, FetchError> {
    let file = opened(tile.kind, tile.file);
    let bytes = Ranges::new(fetch, tile.file, priority, &file);
    let (z, x, y) = tile.zxy;
    let read = match &file.archive {
        Archive::Pmtiles(archive) => archive.tile(&bytes, z, x, y).await,
        Archive::Mbtiles(archive) => archive.tile(&bytes, z, x, y).await,
        Archive::Geopackage(file) => file.tile(&bytes, &geopackage::table_name(tile.table), tile.zxy).await,
        Archive::Cog(_) => Err("a COG's tiles are images or values (`xyz::cog`)".to_owned()),
    };

    read.map_err(|why| bytes.failure(why))
}

/// What `read` reads of the `GeoPackage` at `url` (`gpkg://<file>`), opened the first time
async fn of_geopackage<F: Fetch<Body: IntoBytes>, T>(
    fetch: &F,
    url: &str,
    read: impl AsyncFnOnce(&Geopackage, &Ranges<'_, F>) -> Result<T, String>,
) -> Result<T, String> {
    let file_url = url.strip_prefix("gpkg://").ok_or("not a gpkg:// URL")?;
    let file = opened(Kind::Geopackage, file_url);
    let Archive::Geopackage(geopackage) = &file.archive else {
        return Err("not opened as a GeoPackage".to_owned());
    };
    let bytes = Ranges::new(fetch, file_url, Priority::High, &file);

    read(geopackage, &bytes).await
}

/// The tile tables of the `GeoPackage` at `url` (`gpkg://<file>`), each with its grid and its CRS, in the order the
/// file lists them
///
/// # Errors
///
/// Not such a URL, or the file could not be read
pub async fn geopackage_tile_tables<F: Fetch<Body: IntoBytes>>(fetch: &F, url: &str) -> Result<Vec<TileTable>, String> {
    of_geopackage(fetch, url, async |file, bytes| file.tile_tables(bytes).await).await
}

/// The tables of the `GeoPackage` at `url` (`gpkg://<file>`), in the order the file lists them
///
/// # Errors
///
/// Not such a URL, or the file could not be read
pub async fn geopackage_contents<F: Fetch<Body: IntoBytes>>(fetch: &F, url: &str) -> Result<Vec<Content>, String> {
    of_geopackage(fetch, url, async |file, bytes| file.contents(bytes).await).await
}

/// The CRS of id `id` in the `GeoPackage` at `url` (`gpkg://<file>`), None for one it does not have
///
/// # Errors
///
/// Not such a URL, or the file could not be read
pub async fn geopackage_srs<F: Fetch<Body: IntoBytes>>(fetch: &F, url: &str, id: i64) -> Result<Option<Srs>, String> {
    of_geopackage(fetch, url, async |file, bytes| file.srs(bytes, id).await).await
}

/// The elevations of the `GeoPackage` at `file`, read once and kept with the thread's open files: their grid, their CRS
/// and how their values are stored
///
/// # Errors
///
/// The request that failed, else the file has no elevations or is not `SQLite`'s (`FetchError::Unreadable`)
pub async fn geopackage_elevations<F: Fetch<Body: IntoBytes>>(
    fetch: &F,
    file: &str,
    priority: Priority,
) -> Result<Rc<Elevations>, FetchError> {
    let opened = opened(Kind::Geopackage, file);
    let bytes = Ranges::new(fetch, file, priority, &opened);

    elevations_of(&opened, &bytes).await
}

/// The altitudes of a tile of a `GeoPackage`'s elevations, NaN where there is no data, and its width and height; None
/// where the file has none
///
/// # Errors
///
/// The request that failed, else the file or the tile cannot be read (`FetchError::Unreadable`)
pub async fn geopackage_elevation_tile<F: Fetch<Body: IntoBytes>>(
    fetch: &F,
    tile: &ElevationTile<'_>,
    priority: Priority,
) -> Result<Option<TileValues>, FetchError> {
    let opened = opened(Kind::Geopackage, tile.file);
    let bytes = Ranges::new(fetch, tile.file, priority, &opened);
    let elevations = elevations_of(&opened, &bytes).await?;

    geopackage_of(&opened)?
        .elevation_tile(&bytes, &elevations, tile.position)
        .await
        .map_err(|why| bytes.failure(why))
}

/// The elevations of `opened`, a `GeoPackage` read by `bytes`, once
async fn elevations_of<F: Fetch<Body: IntoBytes>>(
    opened: &Opened,
    bytes: &Ranges<'_, F>,
) -> Result<Rc<Elevations>, FetchError> {
    let geopackage = geopackage_of(opened)?;

    geopackage
        .elevations
        .get_or_load(async {
            geopackage
                .read_elevations(bytes)
                .await
                .map(Rc::new)
                .map_err(|why| bytes.failure(why))
        })
        .await
}

/// A file opened as a `GeoPackage`
fn geopackage_of(opened: &Opened) -> Result<&Geopackage, FetchError> {
    match &opened.archive {
        Archive::Geopackage(geopackage) => Ok(geopackage),
        _ => Err(FetchError::Unreadable("not opened as a GeoPackage".to_owned())),
    }
}

/// The features of the table `table` of the `GeoPackage` at `url` (`gpkg://<file>`)
///
/// # Errors
///
/// Not such a URL, the file could not be read, or has no such table
pub async fn geopackage_features<F: Fetch<Body: IntoBytes>>(
    fetch: &F,
    url: &str,
    table: &str,
) -> Result<FeatureTable, String> {
    of_geopackage(fetch, url, async |file, bytes| file.features(bytes, table).await).await
}

/// What the file at `url` (`pmtiles://…` or `mbtiles://…`) holds
///
/// # Errors
///
/// Not such a URL, the file could not be read, or is not of its kind
pub async fn describe<F: Fetch<Body: IntoBytes>>(fetch: &F, url: &str) -> Result<Description, String> {
    let (kind, file_url) = Kind::of_url(url).ok_or("not a pmtiles:// or mbtiles:// URL")?;
    let file = opened(kind, file_url);
    let bytes = Ranges::new(fetch, file_url, Priority::High, &file);

    match &file.archive {
        Archive::Pmtiles(archive) => {
            let header = archive.header(&bytes).await?;
            let types = ["unknown", "mvt", "png", "jpeg", "webp", "avif"];

            Ok(Description {
                tile_type: types
                    .get(usize::from(header.tile_type))
                    .unwrap_or(&"unknown")
                    .to_string(),
                zooms: (header.min_zoom, header.max_zoom),
                bounds: Some(header.bounds),
                metadata: archive.metadata(&bytes).await?,
            })
        }
        Archive::Mbtiles(archive) => {
            let metadata = archive.metadata(&bytes).await?;
            let value = |name: &str| {
                metadata
                    .iter()
                    .find(|(key, _)| key == name)
                    .map(|(_, value)| value.as_str())
            };
            let zoom = |name: &str| value(name).and_then(|z| z.trim().parse().ok());
            let deepest = match zoom("maxzoom") {
                Some(level) => level,
                None => archive.deepest_level(&bytes).await?.unwrap_or(0),
            };
            let tile_type = match value("format") {
                Some("pbf") => "mvt",
                Some("jpg") => "jpeg",
                Some(format) => format,
                None => "unknown",
            };
            let json = metadata
                .iter()
                .map(|(key, value)| (key.clone(), value.as_str().into()))
                .collect::<serde_json::Map<_, _>>();

            Ok(Description {
                tile_type: tile_type.to_owned(),
                zooms: (zoom("minzoom").unwrap_or(0), deepest),
                bounds: value("bounds").and_then(bounds_of),
                metadata: serde_json::Value::Object(json).to_string(),
            })
        }
        Archive::Geopackage(_) | Archive::Cog(_) => Err("not a file of tiles in one grid".to_owned()),
    }
}

/// An `MBTiles` file's `bounds` row, `west,south,east,north`; none when it is not four numbers
fn bounds_of(text: &str) -> Option<[f64; 4]> {
    let values: Vec<f64> = text.split(',').filter_map(|value| value.trim().parse().ok()).collect();

    <[f64; 4]>::try_from(values)
        .ok()
        .filter(|bounds| bounds.iter().all(|value| value.is_finite()))
}

/// Gzipped bytes inflated, within `bounds::MAX_DECODED_BYTES` or its ratio
fn gunzip(bytes: &[u8]) -> Result<Vec<u8>, String> {
    bounds::read_to_end(flate2::read::GzDecoder::new(bytes), bytes.len()).map_err(|e| format!("gzip: {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_range_past_the_end_of_the_file_is_what_there_is_of_it() {
        assert_eq!(slice(&[1, 2, 3], 1, 1), [2]);
        assert_eq!(slice(&[1, 2, 3], 1, u64::MAX), [2, 3]);
        assert_eq!(slice(&[1, 2, 3], u64::MAX, u64::MAX), [0u8; 0]);
    }

    #[test]
    fn a_tile_url_names_its_file_and_its_tile() {
        assert_eq!(
            ArchivedTile::of_url("pmtiles://https://h/a.pmtiles/3/4/5"),
            Some(ArchivedTile {
                kind: Kind::Pmtiles,
                file: "https://h/a.pmtiles",
                zxy: (3, 4, 5),
                table: ""
            })
        );
        assert_eq!(
            ArchivedTile::of_url("gpkg://https://h/a.gpkg/plan%20IGN/3/4/5"),
            Some(ArchivedTile {
                kind: Kind::Geopackage,
                file: "https://h/a.gpkg",
                zxy: (3, 4, 5),
                table: "plan%20IGN"
            })
        );
        assert_eq!(
            ArchivedTile::of_url("mbtiles://blob:x/0/0/0").map(|t| (t.kind, t.file)),
            Some((Kind::Mbtiles, "blob:x"))
        );
        assert_eq!(ArchivedTile::of_url("https://h/3/4/5.pbf"), None);
        assert_eq!(ArchivedTile::of_url("pmtiles://h/a.pmtiles/{z}/{x}/{y}"), None);
    }
}
