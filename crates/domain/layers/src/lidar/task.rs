//! Domain · lidar — a point cloud's content loaded away from the frame's thread, through the `Tasks` port. A task's
//! input is what the streaming asked for (`PointCloudTask`): a file's head, a hierarchy page, a cell of `LiDAR HD`'s
//! index or a Virtual Point Cloud (its files), or a node (its points, with the grid that places them). Its function
//! downloads it through the `Fetch` port (HTTP range requests for a COPC file's head, pages and chunks, as the server
//! answers them) and gives, in one buffer of words (`Loaded`), the head's or the page's bytes (read by the layer, which
//! knows the file's CRS: the D1 decision of slice 20, the loading of a node gives a content or its children), the
//! files, or the node's vertices decoded here (`points`).
//!
//! The same function runs on both hosts: natively on the application's threads (`download_and_decode`), in a browser
//! on the page's decoding workers through the point cloud module (`bindings/points`, the Potree module for a `BROTLI`
//! node). A server asking for fewer requests (429, 503) is said apart (`Loaded::Throttled`), for the streaming to slow
//! down.

use super::files::PointCloudFile;
use super::files::lidar_hd::{self, Tile};
use super::frame::PositionGrid;
use super::points::Layout;
use super::potree;
#[cfg(any(feature = "laz", test))]
use isard_system::{Fetch, FetchError, IntoBytes, Request};
use isard_system::{Output, Priority, Task, Tasks};
use std::collections::HashMap;
use std::ops::Range;

/// Bytes asked for first of a COPC file: its header and VLRs (1.5 KB with a WKT), its info VLR at 375
pub const HEAD_BYTES: u64 = 65_536;
/// The most a COPC file's VLRs may hold: a head that says more is not asked for
pub const MAX_HEAD: u64 = 16 << 20;

/// What a point cloud's task loads
#[derive(Clone, Debug, PartialEq)]
pub enum PointCloudTask {
    /// A file's head: its metadata whole (an EPT's `ept.json`, a Potree's `metadata.json` or `cloud.js`), else a COPC
    /// file's header and VLRs (`HEAD_BYTES`, more when its VLRs need it)
    Head {
        /// The file's URL
        url: String,
    },
    /// A hierarchy page: a file of its own (EPT, Potree 1.x), else its range of the file (COPC, a Potree 2.0's
    /// `hierarchy.bin`)
    Page {
        /// Where it is
        url: String,
        /// Its bytes in the file; none: the whole file
        range: Option<Range<u64>>,
    },
    /// The files of a cell of `LiDAR HD`'s index: its vector tile
    IndexTile(Tile),
    /// The files of a Virtual Point Cloud (a `data:` URL holds one)
    Vpc {
        /// Its URL
        url: String,
    },
    /// A node's points
    Node(NodeTask),
}

/// A node's points to load: where they are, how they are stored, and the grid that places them
#[derive(Clone, Debug, PartialEq)]
pub struct NodeTask {
    /// The file they are in
    pub url: String,
    /// Their bytes in the file; none: the whole file (an EPT's or a Potree 1.x's node)
    pub range: Option<Range<u64>>,
    /// How they are stored
    pub points: NodePoints,
    /// The positions of the node's square (`frame::node_grid`, made where the file's CRS is known)
    pub grid: PositionGrid,
    /// Among the first nodes the view wants: downloaded before the others
    pub urgent: bool,
}

/// How a node's points are stored
#[derive(Clone, Debug, PartialEq)]
pub enum NodePoints {
    /// A COPC chunk, decompressed as the file's LAZ VLR says
    Copc {
        /// The data of the LAZ VLR
        laz: Vec<u8>,
        /// The header's point format, record length, scale and offset
        layout: Layout,
        /// Points in the chunk
        count: u32,
    },
    /// A Potree node (2.0, or a 1.x binary node)
    Potree {
        /// How its attributes are stored
        layout: potree::Layout,
        /// Points in the node
        count: u32,
    },
    /// A whole LAS or LAZ file (an EPT node, a Potree 1.x LAS or LAZ node), its layout in its header
    LasFile,
}

impl PointCloudTask {
    /// The URL it downloads
    #[must_use]
    pub fn url(&self) -> String {
        match self {
            Self::Head { url } | Self::Page { url, .. } | Self::Vpc { url } | Self::Node(NodeTask { url, .. }) => {
                url.clone()
            }
            Self::IndexTile(tile) => lidar_hd::index_tile_url(*tile),
        }
    }

    /// When it is downloaded: a head and a page first (the nodes under them wait for them), a node of the view's first
    /// before the others, the files of a cloud as the browser chooses
    #[must_use]
    pub const fn priority(&self) -> Priority {
        match self {
            Self::Head { .. } | Self::Page { .. } | Self::Node(NodeTask { urgent: true, .. }) => Priority::High,
            Self::Node(_) | Self::Vpc { .. } => Priority::Low,
            Self::IndexTile(_) => Priority::Auto,
        }
    }

    /// Whether it decodes a Potree 2.0 `BROTLI` node: run by the Potree module in a browser, the point cloud module
    /// carrying no Brotli
    #[must_use]
    pub const fn needs_brotli(&self) -> bool {
        matches!(
            self,
            Self::Node(NodeTask {
                points: NodePoints::Potree { layout, .. },
                ..
            }) if layout.brotli
        )
    }

    /// The task in bytes, for the `Tasks` port: its kind, then its fields (`Writer`)
    #[must_use]
    pub fn to_bytes(&self) -> Box<[u8]> {
        let mut out = Writer(Vec::new());

        match self {
            Self::Head { url } => {
                out.byte(HEAD);
                out.text(url);
            }
            Self::Page { url, range } => {
                out.byte(PAGE);
                out.text(url);
                out.range(range.as_ref());
            }
            Self::IndexTile((z, x, y)) => {
                out.byte(INDEX_TILE);
                out.numbers(&[f64::from(*z), f64::from(*x), f64::from(*y)]);
            }
            Self::Vpc { url } => {
                out.byte(VPC);
                out.text(url);
            }
            Self::Node(node) => {
                out.byte(NODE);
                out.text(&node.url);
                out.range(node.range.as_ref());
                out.numbers(&node.grid.numbers());
                out.byte(u8::from(node.urgent));
                match &node.points {
                    NodePoints::Copc { laz, layout, count } => {
                        out.byte(COPC);
                        out.bytes(laz);
                        out.numbers(&layout.numbers());
                        out.numbers(&[f64::from(*count)]);
                    }
                    NodePoints::Potree { layout, count } => {
                        out.byte(POTREE);
                        out.numbers(&layout.numbers());
                        out.numbers(&[f64::from(*count)]);
                    }
                    NodePoints::LasFile => out.byte(LAS_FILE),
                }
            }
        }

        out.0.into()
    }

    /// A task read back from its bytes (`to_bytes`)
    ///
    /// # Errors
    ///
    /// Bytes cut short or not made by `to_bytes`
    pub fn from_bytes(bytes: &[u8]) -> Result<Self, String> {
        let mut read = Reader(bytes);
        let task = match read.byte()? {
            HEAD => Self::Head { url: read.text()? },
            PAGE => Self::Page {
                url: read.text()?,
                range: read.range()?,
            },
            INDEX_TILE => match read.numbers()?[..] {
                [z, x, y] => Self::IndexTile((z as u32, x as u32, y as u32)),
                _ => return Err(cut()),
            },
            VPC => Self::Vpc { url: read.text()? },
            NODE => {
                let url = read.text()?;
                let range = read.range()?;
                let grid = PositionGrid::parse(&read.numbers()?)?;
                let urgent = read.byte()? != 0;
                let points = match read.byte()? {
                    COPC => NodePoints::Copc {
                        laz: read.bytes()?.to_vec(),
                        layout: Layout::parse(&read.numbers()?)?,
                        count: read.count()?,
                    },
                    POTREE => NodePoints::Potree {
                        layout: potree::Layout::parse(&read.numbers()?)?,
                        count: read.count()?,
                    },
                    LAS_FILE => NodePoints::LasFile,
                    _ => return Err("a point cloud's task: a node's storage not known".to_owned()),
                };

                Self::Node(NodeTask {
                    url,
                    range,
                    points,
                    grid,
                    urgent,
                })
            }
            _ => return Err("a point cloud's task: a kind not known".to_owned()),
        };

        Ok(task)
    }
}

/// The first byte of a task: what it loads
const HEAD: u8 = 0;
const PAGE: u8 = 1;
const INDEX_TILE: u8 = 2;
const VPC: u8 = 3;
const NODE: u8 = 4;
/// How a node's points are stored, after its grid
const COPC: u8 = 0;
const POTREE: u8 = 1;
const LAS_FILE: u8 = 2;

/// The error of bytes or words cut short
fn cut() -> String {
    "a point cloud's task: cut short".to_owned()
}

/// A task's fields written one after the other: a byte as it is, bytes and numbers after their count (u32), numbers as
/// f64, little-endian
struct Writer(Vec<u8>);

impl Writer {
    fn byte(&mut self, value: u8) {
        self.0.push(value);
    }

    fn bytes(&mut self, bytes: &[u8]) {
        self.0.extend_from_slice(&(bytes.len() as u32).to_le_bytes());
        self.0.extend_from_slice(bytes);
    }

    fn text(&mut self, text: &str) {
        self.bytes(text.as_bytes());
    }

    fn numbers(&mut self, numbers: &[f64]) {
        self.0.extend_from_slice(&(numbers.len() as u32).to_le_bytes());
        for number in numbers {
            self.0.extend_from_slice(&number.to_le_bytes());
        }
    }

    /// A range as a flag, then its start and end (u64)
    fn range(&mut self, range: Option<&Range<u64>>) {
        self.byte(u8::from(range.is_some()));
        if let Some(range) = range {
            self.0.extend_from_slice(&range.start.to_le_bytes());
            self.0.extend_from_slice(&range.end.to_le_bytes());
        }
    }
}

/// The fields `Writer` wrote, read in the same order
struct Reader<'a>(&'a [u8]);

impl<'a> Reader<'a> {
    fn take(&mut self, length: usize) -> Result<&'a [u8], String> {
        let (taken, rest) = self.0.split_at_checked(length).ok_or_else(cut)?;

        self.0 = rest;

        Ok(taken)
    }

    fn byte(&mut self) -> Result<u8, String> {
        Ok(self.take(1)?[0])
    }

    fn u32(&mut self) -> Result<usize, String> {
        let bytes = self.take(4)?.try_into().map_err(|_| cut())?;

        Ok(u32::from_le_bytes(bytes) as usize)
    }

    fn u64(&mut self) -> Result<u64, String> {
        Ok(u64::from_le_bytes(self.take(8)?.try_into().map_err(|_| cut())?))
    }

    fn bytes(&mut self) -> Result<&'a [u8], String> {
        let length = self.u32()?;

        self.take(length)
    }

    fn text(&mut self) -> Result<String, String> {
        String::from_utf8(self.bytes()?.to_vec()).map_err(|e| format!("a point cloud's task: {e}"))
    }

    fn numbers(&mut self) -> Result<Vec<f64>, String> {
        let count = self.u32()?;
        let bytes = self.take(count.checked_mul(8).ok_or_else(cut)?)?;

        Ok(bytes
            .as_chunks::<8>()
            .0
            .iter()
            .map(|&b| f64::from_le_bytes(b))
            .collect())
    }

    /// A count of points, written as one number
    fn count(&mut self) -> Result<u32, String> {
        match self.numbers()?[..] {
            [count] if (0.0..=f64::from(u32::MAX)).contains(&count) => Ok(count as u32),
            _ => Err(cut()),
        }
    }

    fn range(&mut self) -> Result<Option<Range<u64>>, String> {
        if self.byte()? == 0 {
            return Ok(None);
        }

        Ok(Some(self.u64()?..self.u64()?))
    }
}

/// A node's vertices as a task gave them, in the words of its output (`Loaded::to_words`), read where they are
#[derive(Debug, PartialEq)]
pub struct Vertices {
    words: Box<[u64]>,
    length: usize,
}

impl Vertices {
    /// Vertices made on the task's side, copied into words once
    #[must_use]
    pub fn new(bytes: &[u8]) -> Self {
        let mut words = vec![VERTICES, bytes.len() as u64];

        push_bytes(&mut words, bytes);

        Self {
            words: words.into(),
            length: bytes.len(),
        }
    }

    /// Their bytes (`STRIDE` each, `isard_graphic_engine::renderer::meshes::vertices::points`)
    #[must_use]
    pub fn bytes(&self) -> &[u8] {
        &bytemuck::cast_slice::<u64, u8>(&self.words)[16..16 + self.length]
    }
}

/// What a point cloud's task gave, read back from its words (`Loaded::from_words`)
#[derive(Debug, PartialEq)]
pub enum Loaded {
    /// A head's or a hierarchy page's bytes, read by the layer with the file's CRS
    Children(Vec<u8>),
    /// The files of a cell or of a Virtual Point Cloud
    Files(Vec<PointCloudFile>),
    /// A node's vertices
    Vertices(Vertices),
    /// Nothing at its URL (204, 404, 410): a normal absence
    Missing,
    /// A URL the page's rules refuse (`setAllowedOrigins`): never asked again
    Refused,
    /// The server asked for fewer requests (429, 503): asked again later, the requests slowed down
    Throttled,
}

/// The first word of a task's output: what follows
const CHILDREN: u64 = 0;
const FILES: u64 = 1;
const VERTICES: u64 = 2;
const MISSING: u64 = 3;
const REFUSED: u64 = 4;
const THROTTLED: u64 = 5;

impl Loaded {
    /// In one buffer of words, for a thread or a worker to hand over: its kind, then a document's length and bytes, the
    /// files (each its box's four numbers' bits, its URL's length and bytes), or the vertices as `Vertices` holds them
    #[must_use]
    pub fn to_words(self) -> Box<[u64]> {
        match self {
            Self::Children(document) => {
                let mut out = vec![CHILDREN, document.len() as u64];

                push_bytes(&mut out, &document);

                out.into()
            }
            Self::Files(files) => {
                let mut out = vec![FILES, files.len() as u64];

                for file in files {
                    out.extend(file.bbox.map(f64::to_bits));
                    out.push(file.url.len() as u64);
                    push_bytes(&mut out, file.url.as_bytes());
                }

                out.into()
            }
            Self::Vertices(vertices) => vertices.words,
            Self::Missing => Box::new([MISSING]),
            Self::Refused => Box::new([REFUSED]),
            Self::Throttled => Box::new([THROTTLED]),
        }
    }

    /// What a task gave, read back from its words (`to_words`): a node's vertices read where they are
    ///
    /// # Errors
    ///
    /// Words cut short or not made by `to_words`
    pub fn from_words(words: Box<[u64]>) -> Result<Self, String> {
        let length = |at: usize| usize::try_from(*words.get(at).ok_or_else(cut)?).map_err(|_| cut());

        match words.first() {
            Some(&CHILDREN) => Ok(Self::Children(bytes_of(&words[2..], length(1)?)?.to_vec())),
            Some(&FILES) => {
                let mut files = Vec::new();
                let mut rest = &words[2..];

                for _ in 0..length(1)? {
                    let [w, s, e, n, url_length, after @ ..] = rest else {
                        return Err(cut());
                    };
                    let url_length = usize::try_from(*url_length).map_err(|_| cut())?;
                    let url = std::str::from_utf8(bytes_of(after, url_length)?).map_err(|e| e.to_string())?;

                    files.push(PointCloudFile {
                        url: url.to_owned(),
                        bbox: [w, s, e, n].map(|&bits| f64::from_bits(bits)),
                    });
                    rest = &after[url_length.div_ceil(8)..];
                }

                Ok(Self::Files(files))
            }
            Some(&VERTICES) => {
                let length = length(1)?;

                bytes_of(&words[2..], length)?;

                Ok(Self::Vertices(Vertices { words, length }))
            }
            Some(&MISSING) => Ok(Self::Missing),
            Some(&REFUSED) => Ok(Self::Refused),
            Some(&THROTTLED) => Ok(Self::Throttled),
            _ => Err("a point cloud's task: an output not known".to_owned()),
        }
    }
}

/// `bytes` appended to `words`, the last word padded with zeros
fn push_bytes(words: &mut Vec<u64>, bytes: &[u8]) {
    let start = words.len();

    words.resize(start + bytes.len().div_ceil(8), 0);
    bytemuck::cast_slice_mut::<u64, u8>(&mut words[start..])[..bytes.len()].copy_from_slice(bytes);
}

/// The first `length` bytes of `words`
fn bytes_of(words: &[u64], length: usize) -> Result<&[u8], String> {
    bytemuck::cast_slice::<u64, u8>(words).get(..length).ok_or_else(cut)
}

#[cfg(any(feature = "laz", test))]
/// The task's work: what `input` (`PointCloudTask::to_bytes`) asks for downloaded through `fetch`, a node decoded, in
/// words to hand over (`Loaded::to_words`). Natively a thread runs it; in a browser the decoding workers, through the
/// point cloud module
///
/// # Errors
///
/// `input` is not a task's, the download failed (an error status, no answer, aborted), or what came does not decode
pub async fn download_and_decode<F: Fetch<Body: IntoBytes>>(fetch: &F, input: &[u8]) -> Output {
    let task = PointCloudTask::from_bytes(input)?;
    let loaded = match load(fetch, &task).await {
        Ok(loaded) => loaded,
        Err(Failed::Fetch(FetchError::Refused)) => Loaded::Refused,
        Err(Failed::Fetch(error)) if error.is_throttled() => Loaded::Throttled,
        Err(Failed::Fetch(error)) => return Err(format!("{}: {error}", task.url())),
        Err(Failed::Decode(error)) => return Err(format!("{}: {error}", task.url())),
    };

    Ok(loaded.to_words())
}

#[cfg(any(feature = "laz", test))]
/// Why a task gave nothing: its download, or what came
enum Failed {
    Fetch(FetchError),
    Decode(String),
}

#[cfg(any(feature = "laz", test))]
impl From<FetchError> for Failed {
    fn from(error: FetchError) -> Self {
        Self::Fetch(error)
    }
}

#[cfg(any(feature = "laz", test))]
/// What `task` asks for, downloaded and read
async fn load<F: Fetch<Body: IntoBytes>>(fetch: &F, task: &PointCloudTask) -> Result<Loaded, Failed> {
    let url = task.url();
    let priority = task.priority();
    let found = match task {
        PointCloudTask::Head { url } => head(fetch, url).await?.map(Loaded::Children),
        PointCloudTask::Page { url, range } => download(fetch, url, range.clone(), priority)
            .await?
            .map(Loaded::Children),
        PointCloudTask::IndexTile(tile) => {
            // No tile where the index has no file: none there
            let bytes = download(fetch, &url, None, priority).await?.unwrap_or_default();
            let files = if bytes.is_empty() {
                Vec::new()
            } else {
                lidar_hd::read_index_tile(&bytes, *tile).map_err(Failed::Decode)?
            };

            Some(Loaded::Files(files))
        }
        PointCloudTask::Vpc { url } => match download(fetch, url, None, priority).await? {
            Some(bytes) => {
                let base = (!url.starts_with("data:")).then_some(url.as_str());

                Some(Loaded::Files(
                    super::files::vpc::files(&bytes, base).map_err(Failed::Decode)?,
                ))
            }
            None => None,
        },
        PointCloudTask::Node(node) => match download(fetch, &node.url, node.range.clone(), priority).await? {
            Some(bytes) => Some(Loaded::Vertices(Vertices::new(
                &decode(&node.points, &bytes, &node.grid).map_err(Failed::Decode)?,
            ))),
            None => None,
        },
    };

    Ok(found.unwrap_or(Loaded::Missing))
}

#[cfg(any(feature = "laz", test))]
/// A file's head: a cloud's metadata whole, else a COPC file's first `HEAD_BYTES`, its VLRs whole when they need more
async fn head<F: Fetch<Body: IntoBytes>>(fetch: &F, url: &str) -> Result<Option<Vec<u8>>, FetchError> {
    if super::files::is_ept(url) || super::files::is_potree(url) || super::files::is_potree1(url) {
        return download(fetch, url, None, Priority::High).await;
    }

    let Some(first) = download(fetch, url, Some(0..HEAD_BYTES), Priority::High).await? else {
        return Ok(None);
    };

    // What cannot be read is the layer's to say, with the file's other errors
    match super::copc::Copc::parse(&first) {
        Ok(super::copc::Head::More(length)) if (length as u64) <= MAX_HEAD && first.len() < length => {
            download(fetch, url, Some(0..length as u64), Priority::High).await
        }
        _ => Ok(Some(first)),
    }
}

#[cfg(any(feature = "laz", test))]
/// The body at `url` (its bytes in `range` only, if any): a server that ignores range requests answers with the whole
/// file, which is cut when it holds the range (a small file)
async fn download<F: Fetch<Body: IntoBytes>>(
    fetch: &F,
    url: &str,
    range: Option<Range<u64>>,
    priority: Priority,
) -> Result<Option<Vec<u8>>, FetchError> {
    let request = Request {
        priority,
        range: range.clone(),
        ..Request::new(url)
    };
    let Some(body) = fetch.fetch(&request).await? else {
        return Ok(None);
    };
    let body = body.into_bytes();
    let Some(range) = range else {
        return Ok(Some(body));
    };
    let length = usize::try_from(range.end - range.start).unwrap_or(usize::MAX);

    if body.len() <= length {
        return Ok(Some(body));
    }

    let start = usize::try_from(range.start).unwrap_or(usize::MAX);

    body.get(start..start.saturating_add(length))
        .map(|bytes| Some(bytes.to_vec()))
        .ok_or_else(|| FetchError::Unreadable("the server ignores range requests (HTTP 206 expected)".to_owned()))
}

#[cfg(any(feature = "laz", test))]
/// A node's points decoded into the GPU's vertices, placed by `grid` (`points`: a COPC chunk, a Potree node, a whole
/// LAS or LAZ file)
///
/// # Errors
///
/// Bytes the format's decoder cannot read, or fewer than their points; `BROTLI` without the feature `brotli`
pub fn decode(points: &NodePoints, bytes: &[u8], grid: &PositionGrid) -> Result<Vec<u8>, String> {
    match points {
        NodePoints::Copc { laz, layout, count } => super::points::copc_vertices(bytes, laz, layout, grid, *count),
        NodePoints::Potree { layout, count } => super::points::potree_vertices(bytes, layout, grid, *count),
        NodePoints::LasFile => super::points::laz_file_vertices(bytes, grid),
    }
}

/// The tasks of a map's point clouds: the host they run on (native threads, the page's decoding workers), and the
/// results the host gave that their layer has not taken yet, by task. Each layer numbers its tasks with numbers no other
/// layer uses, and takes its results by those numbers (`take`)
#[derive(Default)]
pub struct PointCloudTasks {
    host: Option<Box<dyn Tasks>>,
    finished: HashMap<u32, Output>,
}

impl PointCloudTasks {
    /// Where the point clouds are loaded from now on; the tasks share no state: an empty one broadcast, which a host
    /// waits for before running any
    pub fn set_host(&mut self, mut host: Box<dyn Tasks>) {
        host.broadcast(0, &[]);
        self.host = Some(host);
    }

    /// Starts loading `task` as task `id`
    ///
    /// # Errors
    ///
    /// No host to load it on
    pub fn start(&mut self, id: u32, task: &PointCloudTask) -> Result<(), String> {
        let host = self.host.as_mut().ok_or_else(|| {
            format!(
                "{}: no host to load point clouds on (the page's decoding workers, the application's threads)",
                task.url()
            )
        })?;

        host.start(Task {
            id,
            input: task.to_bytes(),
            affinity: None,
            priority: if task.priority() == Priority::High {
                Priority::High
            } else {
                Priority::Low
            },
        });

        Ok(())
    }

    /// Task `id` is no longer wanted: not run if not yet, its result dropped
    pub fn cancel(&mut self, id: u32) {
        if let Some(host) = &mut self.host {
            host.cancel(id);
        }
        self.finished.remove(&id);
    }

    /// Task `id` finished through the host's own call (on the web)
    pub fn arrived(&mut self, id: u32, output: Output) {
        self.finished.insert(id, output);
    }

    /// What task `id` gave, once it finished: a head's or a page's bytes, files, a node's vertices, or why it could not
    /// be loaded
    pub fn take(&mut self, id: u32) -> Option<Result<Loaded, String>> {
        if let Some(host) = &mut self.host {
            self.finished.extend(host.finished());
        }

        self.finished.remove(&id).map(|output| output.and_then(Loaded::from_words))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;
    use std::task::{Context, Poll, Waker};

    /// A grid of one square: its four corners at the origin, up the z axis
    fn grid() -> PositionGrid {
        PositionGrid {
            min: [0.0, 0.0],
            max: [10.0, 10.0],
            side: 2,
            vertical_scale: 1.0,
            base: vec![glam::DVec3::ZERO; 4],
            up: vec![glam::DVec3::Z; 4],
        }
    }

    #[test]
    fn a_task_reads_back_what_it_loads() {
        let tasks = [
            PointCloudTask::Head {
                url: "https://a.test/b.copc.laz".to_owned(),
            },
            PointCloudTask::Page {
                url: "https://a.test/b.copc.laz".to_owned(),
                range: Some(1000..1320),
            },
            PointCloudTask::IndexTile((12, 2074, 1409)),
            PointCloudTask::Vpc {
                url: "data:application/json,{}".to_owned(),
            },
            PointCloudTask::Node(NodeTask {
                url: "https://a.test/b.copc.laz".to_owned(),
                range: Some(5000..9000),
                points: NodePoints::Copc {
                    laz: vec![1, 2, 3],
                    layout: Layout {
                        format: 6,
                        record_length: 30,
                        scale: [0.01; 3],
                        offset: [1.0, 2.0, 3.0],
                    },
                    count: 120,
                },
                grid: grid(),
                urgent: true,
            }),
            PointCloudTask::Node(NodeTask {
                url: "https://a.test/r0.las".to_owned(),
                range: None,
                points: NodePoints::LasFile,
                grid: grid(),
                urgent: false,
            }),
        ];

        for task in tasks {
            assert_eq!(PointCloudTask::from_bytes(&task.to_bytes()), Ok(task));
        }
        assert!(PointCloudTask::from_bytes(&[NODE, 9, 0]).is_err(), "cut short");
    }

    #[test]
    fn what_a_task_gave_reads_back_from_its_words() {
        let files = vec![
            PointCloudFile {
                url: "https://a.test/one.copc.laz".to_owned(),
                bbox: [2.3, 48.8, 2.31, 48.81],
            },
            PointCloudFile {
                url: "b".to_owned(),
                bbox: [-1.0, 0.5, 1.0, 1.5],
            },
        ];
        let read = |loaded: Loaded| Loaded::from_words(loaded.to_words());

        assert_eq!(read(Loaded::Files(files.clone())), Ok(Loaded::Files(files)));
        assert_eq!(
            read(Loaded::Children(b"head".to_vec())),
            Ok(Loaded::Children(b"head".to_vec()))
        );
        assert_eq!(read(Loaded::Throttled), Ok(Loaded::Throttled));

        let Ok(Loaded::Vertices(vertices)) = read(Loaded::Vertices(Vertices::new(&[7; 21]))) else {
            panic!("vertices");
        };

        assert_eq!(vertices.bytes(), [7; 21]);
        assert!(Loaded::from_words(Box::new([VERTICES, 40, 0])).is_err(), "cut short");
    }

    /// Answers in turn, recording the requests
    struct Answers(RefCell<Vec<Result<Option<Vec<u8>>, FetchError>>>, RefCell<Vec<Request>>);

    impl Fetch for Answers {
        type Body = Vec<u8>;

        #[expect(clippy::unused_async_trait_impl, reason = "answered at once")]
        async fn fetch(&self, request: &Request) -> Result<Option<Vec<u8>>, FetchError> {
            self.1.borrow_mut().push(request.clone());
            self.0.borrow_mut().remove(0)
        }
    }

    /// `future` run to its end: the answers are there at once
    fn now<T>(future: impl Future<Output = T>) -> T {
        match std::pin::pin!(future).poll(&mut Context::from_waker(Waker::noop())) {
            Poll::Ready(value) => value,
            Poll::Pending => unreachable!("answered at once"),
        }
    }

    #[test]
    fn a_server_asking_for_fewer_requests_is_said_apart_and_a_whole_file_cut_to_its_range() {
        let page = PointCloudTask::Page {
            url: "https://a.test/b.copc.laz".to_owned(),
            range: Some(2..5),
        };
        let run = |answer| {
            let answers = Answers(RefCell::new(vec![answer]), RefCell::default());
            let output = now(download_and_decode(&answers, &page.to_bytes()));

            (output.and_then(Loaded::from_words), answers.1.take())
        };

        assert_eq!(run(Err(FetchError::Status(429))).0, Ok(Loaded::Throttled));
        assert_eq!(run(Err(FetchError::Status(503))).0, Ok(Loaded::Throttled));
        assert_eq!(run(Err(FetchError::Refused)).0, Ok(Loaded::Refused));
        assert_eq!(run(Ok(None)).0, Ok(Loaded::Missing));
        assert!(run(Err(FetchError::Status(500))).0.is_err());

        let (cut, requests) = run(Ok(Some(b"0123456789".to_vec())));

        assert_eq!(cut, Ok(Loaded::Children(b"234".to_vec())), "the whole file cut");
        assert_eq!(requests[0].range, Some(2..5));
        assert_eq!(requests[0].priority, Priority::High);
    }
}
