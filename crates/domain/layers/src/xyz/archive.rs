//! Files that hold tiles, read in place by range requests through the `Fetch` port: a tile URL
//! `pmtiles://<archive>/{z}/{x}/{y}`, `mbtiles://<file>/{z}/{x}/{y}` or `gpkg://<file>/<table>/{z}/{x}/{y}` (with its
//! numbers in) names a tile of a file, as MapLibre's `pmtiles://` protocol does. What was read of a file (its header, directories, pages) is kept per
//! thread (a worker, a native thread), `OPENED` files at most, for the next tiles of the same file.
//!
//! - `pmtiles`: `PMTiles` v3 archives
//! - `mbtiles`: `MBTiles` files, on `graphic_engine::formats::sqlite`
//! - `geopackage`: a `GeoPackage`'s tile tables, each in its own grid, and its features, on the same reader
//! - `layer`: what a file is added to a map as (`map.addPmtiles`, `map.addMbtiles`), its credits as text
//!
//! A Cloud-Optimized `GeoTIFF` is kept open here too, its tiles read by `super::cog`.

pub mod geopackage;
pub mod layer;
mod mbtiles;
mod pmtiles;

use geopackage::{Content, FeatureTable, Geopackage, Srs, TileTable};
use isard_graphic_engine::formats::bytes::ReadBytes;
use isard_system::{Fetch, IntoBytes, Priority, Request};
use mbtiles::Mbtiles;
use pmtiles::Pmtiles;
use std::cell::RefCell;
use std::io::Read;
use std::pin::Pin;
use std::rc::Rc;
use std::task::{Context, Poll, Waker};

/// Files kept open per thread, the least recently used let go first
const OPENED: usize = 16;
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
    pub(super) whole: RefCell<Option<Rc<[u8]>>>,
}

impl Opened {
    /// The head of a file opened as a COG, read once
    pub(super) fn cog(&self) -> Option<&Once<Rc<super::cog::Cog>>> {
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
    Cog(Once<Rc<super::cog::Cog>>),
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
    pub(super) fetch: &'a F,
    pub(super) url: &'a str,
    pub(super) priority: Priority,
    pub(super) whole: &'a RefCell<Option<Rc<[u8]>>>,
}

/// `length` bytes of `whole` from `offset`, fewer past its end
fn slice(whole: &[u8], offset: u64, length: u64) -> Vec<u8> {
    let start = (offset as usize).min(whole.len());
    let end = (start + length as usize).min(whole.len());

    whole[start..end].to_vec()
}

impl<F: Fetch<Body: IntoBytes>> ReadBytes for Ranges<'_, F> {
    async fn read_bytes(&self, offset: u64, length: u64) -> Result<Vec<u8>, String> {
        let kept = self.whole.borrow().clone();

        if let Some(whole) = kept {
            return Ok(slice(&whole, offset, length));
        }

        let request = Request {
            priority: self.priority,
            range: Some(offset..offset + length.max(1)),
            ..Request::new(self.url)
        };
        let body = match self.fetch.fetch(&request).await {
            Ok(Some(body)) => body.into_bytes(),
            Ok(None) => return Err("no file there".to_owned()),
            Err(error) => return Err(error.to_string()),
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
/// The file could not be read, or is not of its kind, as a sentence
pub async fn tile<F: Fetch<Body: IntoBytes>>(
    fetch: &F,
    tile: &ArchivedTile<'_>,
    priority: Priority,
) -> Result<Option<Vec<u8>>, String> {
    let file = opened(tile.kind, tile.file);
    let bytes = Ranges {
        fetch,
        url: tile.file,
        priority,
        whole: &file.whole,
    };
    let (z, x, y) = tile.zxy;

    match &file.archive {
        Archive::Pmtiles(archive) => archive.tile(&bytes, z, x, y).await,
        Archive::Mbtiles(archive) => archive.tile(&bytes, z, x, y).await,
        Archive::Geopackage(file) => file.tile(&bytes, &geopackage::table_name(tile.table), tile.zxy).await,
        Archive::Cog(_) => Err("a COG's tiles are images or values (`xyz::cog`)".to_owned()),
    }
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
    let bytes = Ranges {
        fetch,
        url: file_url,
        priority: Priority::High,
        whole: &file.whole,
    };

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
    let bytes = Ranges {
        fetch,
        url: file_url,
        priority: Priority::High,
        whole: &file.whole,
    };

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
            let fields: Vec<String> = metadata
                .iter()
                .map(|(key, value)| format!("{}:{}", json_string(key), json_string(value)))
                .collect();

            Ok(Description {
                tile_type: tile_type.to_owned(),
                zooms: (zoom("minzoom").unwrap_or(0), deepest),
                bounds: value("bounds").and_then(bounds_of),
                metadata: format!("{{{}}}", fields.join(",")),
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

/// Text as a JSON string, quoted and escaped
fn json_string(text: &str) -> String {
    let mut out = String::with_capacity(text.len() + 2);

    out.push('"');
    for c in text.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            // A control character as \u00XX
            c if u32::from(c) < 0x20 => {
                let hex = |digit: u32| char::from_digit(digit, 16).unwrap_or('0');

                out.push_str("\\u00");
                out.push(hex(u32::from(c) >> 4));
                out.push(hex(u32::from(c) & 15));
            }
            c => out.push(c),
        }
    }
    out.push('"');

    out
}

/// Gzipped bytes inflated
fn gunzip(bytes: &[u8]) -> Result<Vec<u8>, String> {
    let mut out = Vec::with_capacity(bytes.len() * 4);

    flate2::read::GzDecoder::new(bytes)
        .read_to_end(&mut out)
        .map_err(|e| format!("gzip: {e}"))?;

    Ok(out)
}

/// A value loaded once by the first caller, the callers meanwhile waiting on it rather than loading it again (a
/// file's header, asked by every tile of a first view at once); a load that fails is not kept: the next caller loads
/// it again
pub(crate) struct Once<T> {
    state: RefCell<State<T>>,
}

enum State<T> {
    Empty,
    Loading(Vec<Waker>),
    Loaded(T),
}

impl<T> Default for Once<T> {
    fn default() -> Self {
        Self {
            state: RefCell::new(State::Empty),
        }
    }
}

impl<T: Clone> Once<T> {
    /// The value, `load`ed if no caller has it or is loading it
    ///
    /// # Errors
    ///
    /// `load`'s
    pub async fn get_or_load(&self, load: impl Future<Output = Result<T, String>>) -> Result<T, String> {
        loop {
            match &mut *self.state.borrow_mut() {
                State::Loaded(value) => return Ok(value.clone()),
                state @ State::Empty => {
                    *state = State::Loading(Vec::new());
                    break;
                }
                State::Loading(_) => {}
            }
            Settled(self).await;
        }

        // Dropped before the load ends (its caller aborted): the next caller loads it
        let mut loading = Loading(self, None);
        let loaded = load.await;

        loading.1 = Some(match &loaded {
            Ok(value) => State::Loaded(value.clone()),
            Err(_) => State::Empty,
        });

        loaded
    }
}

/// The load in progress of a `Once`: its waiting callers woken when it ends with what it gave (`Empty` when it failed
/// or was dropped)
struct Loading<'a, T>(&'a Once<T>, Option<State<T>>);

impl<T> Drop for Loading<'_, T> {
    fn drop(&mut self) {
        let next = self.1.take().unwrap_or(State::Empty);

        if let State::Loading(waiting) = std::mem::replace(&mut *self.0.state.borrow_mut(), next) {
            waiting.into_iter().for_each(Waker::wake);
        }
    }
}

/// Waits until a `Once` is no longer loading
struct Settled<'a, T>(&'a Once<T>);

impl<T> Future for Settled<'_, T> {
    type Output = ();

    fn poll(self: Pin<&mut Self>, context: &mut Context<'_>) -> Poll<()> {
        match &mut *self.0.state.borrow_mut() {
            State::Loading(waiting) => {
                waiting.push(context.waker().clone());
                Poll::Pending
            }
            _ => Poll::Ready(()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
