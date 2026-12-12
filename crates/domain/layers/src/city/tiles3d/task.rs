//! A 3D tile's content loaded away from the frame's thread, through the `Tasks` port. A task's input is the content's
//! URL and how to place it (`Tiles3dTask`); its function downloads the content through the `Fetch` port, tells what it
//! is by its bytes, and gives either the tile's children to read (a tileset or an implicit subtree: the D1 decision of
//! slice 20, the loading of a node gives a content or its children) or the tile decoded (`content::decode`: its SPZ
//! streams inflated here by `flate2`, its Draco geometry given by the host), in one buffer of words (`Loaded`).
//!
//! Natively, threads run `download_and_decode` (its Draco geometry decoded by `graphic-engine::formats::draco`). On the
//! web the page's decoding workers run the same steps through the 3D Tiles module (`bindings/tiles3d`): the download
//! (`download`), then the Draco geometry by the Draco module, then `run`.

use super::content::{self, Mesh};
use super::metadata::Properties;
use glam::DMat4;
use isard_graphic_engine::formats::draco;
use isard_graphic_engine::formats::gltf::{self, Inflated};
#[cfg(feature = "draco")]
use isard_system::IntoBytes;
use isard_system::{Fetch, FetchError, Output, Priority, Request, Task, Tasks};
use std::collections::HashMap;

/// A 3D tile's content to load: where it is, how it is placed, and whether the view waits for it
#[derive(Clone, Debug, PartialEq)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "independent flags of one request (axis, urgency, reload, compression), written as bytes one by one"
)]
pub struct Tiles3dTask {
    /// The content's URL, resolved against its tileset
    pub url: String,
    /// The tile's world transform
    pub transform: DMat4,
    /// Its glTF turned from y-up to z-up (`Tiles3dSource::placement`)
    pub y_up: bool,
    /// Among the first tiles the view wants: downloaded before the others
    pub urgent: bool,
    /// The content failed before: downloaded past the HTTP cache, which may hold the error (`Request::reload`)
    pub reload: bool,
    /// Its opaque images compressed for the GPU (BC1 or ETC1) where they are prepared: in the page's decoding workers
    /// (`compressTextures` of `addTiles3d`); natively the upload compresses them, by the layer's setting
    pub compress: bool,
}

impl Tiles3dTask {
    /// The task in bytes, for the `Tasks` port: the transform's 16 numbers (f64, little-endian, column-major), the up
    /// axis, the urgency, the reload, the compression, then the URL
    #[must_use]
    pub fn to_bytes(&self) -> Box<[u8]> {
        let mut out = Vec::with_capacity(16 * 8 + 4 + self.url.len());

        for number in self.transform.to_cols_array() {
            out.extend_from_slice(&number.to_le_bytes());
        }
        out.push(u8::from(self.y_up));
        out.push(u8::from(self.urgent));
        out.push(u8::from(self.reload));
        out.push(u8::from(self.compress));
        out.extend_from_slice(self.url.as_bytes());

        out.into()
    }

    /// A task read back from its bytes (`to_bytes`)
    ///
    /// # Errors
    ///
    /// Bytes too short, or a URL that is not UTF-8
    pub fn from_bytes(bytes: &[u8]) -> Result<Self, String> {
        let (numbers, rest) = bytes
            .split_at_checked(16 * 8)
            .ok_or("a 3D tile's task: its transform cut short")?;
        let [y_up, urgent, reload, compress, url @ ..] = rest else {
            return Err("a 3D tile's task: its flags cut short".to_owned());
        };
        let numbers: Vec<f64> = numbers
            .as_chunks::<8>()
            .0
            .iter()
            .map(|&b| f64::from_le_bytes(b))
            .collect();

        Ok(Self {
            url: String::from_utf8(url.to_vec()).map_err(|e| format!("a 3D tile's task: {e}"))?,
            transform: DMat4::from_cols_slice(&numbers),
            y_up: *y_up != 0,
            urgent: *urgent != 0,
            reload: *reload != 0,
            compress: *compress != 0,
        })
    }
}

/// What a content's task gave, read back from its words (`Loaded::from_words`)
pub enum Loaded {
    /// A tileset or an implicit subtree: the tile's children, read by `Tiles3dSource::read`
    Children(Vec<u8>),
    /// The tile decoded (boxed: the others are small)
    Tile(Box<Mesh>),
    /// Nothing at its URL (204, 404, 410): a normal absence
    Missing,
    /// A URL the page's rules refuse (`setAllowedOrigins`): never asked again
    Refused,
}

/// The first word of a task's output: what follows
const CHILDREN: u64 = 0;
const TILE: u64 = 1;
const MISSING: u64 = 2;
const REFUSED: u64 = 3;
/// No properties after a tile's mesh
const NO_PROPERTIES: u64 = u64::MAX;

impl Loaded {
    /// In one buffer of words, for a thread or a worker to hand over: its kind, then a document's length and bytes,
    /// or a tile's mesh (`gltf::Mesh::to_words`, its length first) and its properties' length and bytes
    #[must_use]
    pub fn to_words(self) -> Box<[u64]> {
        match self {
            Self::Children(document) => {
                let mut out = vec![CHILDREN, document.len() as u64];

                push_bytes(&mut out, &document);

                out.into()
            }
            Self::Tile(tile) => {
                let tile = *tile;
                let properties = tile.properties.as_ref().map(Properties::to_bytes);
                let mesh = gltf::Mesh {
                    anchor: tile.anchor,
                    primitives: tile.primitives,
                    images: tile.images,
                    points: tile.points,
                    splats: tile.splats,
                    rig: tile.rig,
                    listed_features: 0,
                }
                .to_words();
                let mut out = Vec::with_capacity(mesh.len() + 3);

                out.extend_from_slice(&[TILE, mesh.len() as u64]);
                out.extend_from_slice(&mesh);
                match properties {
                    Some(bytes) => {
                        out.push(bytes.len() as u64);
                        push_bytes(&mut out, &bytes);
                    }
                    None => out.push(NO_PROPERTIES),
                }

                out.into()
            }
            Self::Missing => Box::new([MISSING]),
            Self::Refused => Box::new([REFUSED]),
        }
    }

    /// What a task gave, read back from its words (`to_words`)
    ///
    /// # Errors
    ///
    /// Words cut short or not made by `to_words`
    pub fn from_words(words: &[u64]) -> Result<Self, String> {
        let cut = || "a 3D tile's task: its output cut short".to_owned();

        match words.first() {
            Some(&CHILDREN) => {
                let length = usize::try_from(*words.get(1).ok_or_else(cut)?).map_err(|_| cut())?;

                Ok(Self::Children(bytes_of(&words[2..], length).ok_or_else(cut)?.to_vec()))
            }
            Some(&TILE) => {
                let length = usize::try_from(*words.get(1).ok_or_else(cut)?).map_err(|_| cut())?;
                let mesh = gltf::Mesh::from_words(words.get(2..2 + length).ok_or_else(cut)?)?;
                let rest = &words[2 + length..];
                let properties = match rest.first() {
                    Some(&NO_PROPERTIES) => None,
                    Some(&bytes) => {
                        let bytes = usize::try_from(bytes).map_err(|_| cut())?;

                        Some(Properties::from_bytes(bytes_of(&rest[1..], bytes).ok_or_else(cut)?)?)
                    }
                    None => return Err(cut()),
                };

                Ok(Self::Tile(Box::new(Mesh {
                    anchor: mesh.anchor,
                    primitives: mesh.primitives,
                    images: mesh.images,
                    points: mesh.points,
                    splats: mesh.splats,
                    properties,
                    rig: mesh.rig,
                })))
            }
            Some(&MISSING) => Ok(Self::Missing),
            Some(&REFUSED) => Ok(Self::Refused),
            _ => Err("a 3D tile's task: an output not known".to_owned()),
        }
    }
}

/// `bytes` appended to `words`, the last word padded with zeros
fn push_bytes(words: &mut Vec<u64>, bytes: &[u8]) {
    let start = words.len();

    words.resize(start + bytes.len().div_ceil(8), 0);
    bytemuck::cast_slice_mut::<u64, u8>(&mut words[start..])[..bytes.len()].copy_from_slice(bytes);
}

/// The first `length` bytes of `words`, None if they hold fewer
fn bytes_of(words: &[u64], length: usize) -> Option<&[u8]> {
    bytemuck::cast_slice::<u64, u8>(words).get(..length)
}

/// Whether a content is a JSON document (a tileset, or an implicit subtree's JSON, behind a URI that does not say so):
/// its first byte past the white space opens an object
#[must_use]
pub fn is_json(bytes: &[u8]) -> bool {
    bytes.trim_ascii_start().starts_with(b"{")
}

/// Whether a content is a zip: a SOG file of Gaussian splats (`addSplats`)
#[must_use]
pub fn is_zip(bytes: &[u8]) -> bool {
    bytes.starts_with(b"PK\x03\x04")
}

/// The Draco primitives of a content to decode before `run` (none in a JSON document or a SOG file)
///
/// # Errors
///
/// A malformed container (`content::draco_requests`)
pub fn draco_requests(bytes: &[u8]) -> Result<Vec<draco::Request>, String> {
    if is_json(bytes) || is_zip(bytes) {
        return Ok(Vec::new());
    }

    content::draco_requests(bytes)
}

/// The task's work once its content downloaded: the children of a JSON document, or the tile decoded (its SPZ streams
/// inflated here, its Draco geometry given in `draco`, decoded from `draco_requests`), to hand over in words
/// (`Loaded::to_words`)
///
/// # Errors
///
/// The content is malformed (`content::decode`), or a SPZ stream does not inflate
pub fn run(task: &Tiles3dTask, bytes: &[u8], draco: &[draco::Geometry]) -> Result<Loaded, String> {
    if is_json(bytes) {
        return Ok(Loaded::Children(bytes.to_vec()));
    }

    let mesh = decode_with(bytes, &task.transform, task.y_up, draco).map_err(|e| format!("{}: {e}", task.url))?;

    Ok(Loaded::Tile(Box::new(mesh)))
}

/// A tile decoded: its SPZ streams inflated (gzip, `flate2`), its Draco geometry given in `draco`
fn decode_with(bytes: &[u8], transform: &DMat4, y_up: bool, draco: &[draco::Geometry]) -> Result<Mesh, String> {
    let spz = if is_zip(bytes) {
        Vec::new()
    } else {
        content::spz_requests(bytes)?
            .into_iter()
            .map(|stream| {
                let mut inflated = Vec::new();

                std::io::Read::read_to_end(
                    &mut flate2::read::GzDecoder::new(stream.bytes.as_slice()),
                    &mut inflated,
                )
                .map_err(|e| format!("SPZ: {e}"))?;

                Ok(Inflated {
                    view: stream.view,
                    bytes: inflated,
                })
            })
            .collect::<Result<Vec<_>, String>>()?
    };

    content::decode(bytes, transform, y_up, draco, &spz)
}

/// A tile decoded on this thread: its Draco geometry decoded by `formats::draco`, its SPZ streams inflated (the native
/// threads' decoding, and the tests' and tools')
///
/// # Errors
///
/// The content is malformed, or its Draco geometry does not decode
#[cfg(feature = "draco")]
pub fn decode(bytes: &[u8], transform: &DMat4, y_up: bool) -> Result<Mesh, String> {
    let geometry = draco_requests(bytes)?
        .iter()
        .map(draco::decode)
        .collect::<Result<Vec<_>, _>>()?;

    decode_with(bytes, transform, y_up, &geometry)
}

/// The content of task `input` (`Tiles3dTask::to_bytes`) downloaded through `fetch`, at a high priority when urgent
///
/// # Errors
///
/// `input` is not a task's, or the download failed (refused: `FetchError::Refused`)
pub async fn download<F: Fetch>(fetch: &F, task: &Tiles3dTask) -> Result<Option<F::Body>, FetchError> {
    let request = Request {
        priority: if task.urgent { Priority::High } else { Priority::Low },
        reload: task.reload,
        ..Request::new(task.url.clone())
    };

    fetch.fetch(&request).await
}

/// A content's task as the native threads run it: its content downloaded through `fetch`, then `run` (its Draco
/// geometry decoded here); nothing there or a URL refused said in its words (`Loaded`)
///
/// # Errors
///
/// `input` is not a task's, the download failed, or the content does not decode
#[cfg(feature = "draco")]
pub async fn download_and_decode<F: Fetch<Body: IntoBytes>>(fetch: &F, input: &[u8]) -> Output {
    let task = Tiles3dTask::from_bytes(input)?;
    let bytes = match download(fetch, &task).await {
        Ok(Some(body)) => body.into_bytes(),
        Ok(None) => return Ok(Loaded::Missing.to_words()),
        Err(FetchError::Refused) => return Ok(Loaded::Refused.to_words()),
        Err(e) => return Err(format!("{}: {e}", task.url)),
    };
    let geometry = draco_requests(&bytes)?
        .iter()
        .map(draco::decode)
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| format!("{}: {e}", task.url))?;

    Ok(run(&task, &bytes, &geometry)?.to_words())
}

/// The content tasks of a map's 3D Tiles layers: the host they run on (native threads, the page's decoding workers),
/// and the results the host gave that their layer has not taken yet, by task. Each layer numbers its tasks with numbers
/// no other layer uses, and takes its results by those numbers (`take`)
#[derive(Default)]
pub struct ContentTasks {
    host: Option<Box<dyn Tasks>>,
    finished: HashMap<u32, Output>,
}

impl ContentTasks {
    /// Where the contents are loaded from now on; the tasks share no state: an empty one broadcast, which a host waits
    /// for before running any
    pub fn set_host(&mut self, mut host: Box<dyn Tasks>) {
        host.broadcast(0, &[]);
        self.host = Some(host);
    }

    /// Starts loading `task` as task `id`
    ///
    /// # Errors
    ///
    /// No host to load it on
    pub fn start(&mut self, id: u32, task: &Tiles3dTask) -> Result<(), String> {
        let host = self.host.as_mut().ok_or_else(|| {
            format!(
                "{}: no host to load 3D Tiles on (the page's decoding workers, the application's threads)",
                task.url
            )
        })?;

        host.start(Task {
            id,
            input: task.to_bytes(),
            affinity: None,
            priority: if task.urgent { Priority::High } else { Priority::Low },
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

    /// What task `id` gave, once it finished: its content's children, its tile, or why it could not be loaded
    pub fn take(&mut self, id: u32) -> Option<Result<Loaded, String>> {
        if let Some(host) = &mut self.host {
            self.finished.extend(host.finished());
        }

        self.finished
            .remove(&id)
            .map(|output| output.and_then(|words| Loaded::from_words(&words)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use isard_data::features::PropertyValue;

    #[test]
    fn a_task_reads_back_its_url_its_place_and_its_urgency() {
        let task = Tiles3dTask {
            url: "https://a.test/tiles/0 1.b3dm".to_owned(),
            transform: DMat4::from_translation(glam::DVec3::new(4.2e6, 1.7e5, 4.8e6)),
            y_up: true,
            urgent: false,
            reload: true,
            compress: false,
        };

        assert_eq!(Tiles3dTask::from_bytes(&task.to_bytes()), Ok(task));
        assert!(Tiles3dTask::from_bytes(&[0; 12]).is_err(), "cut short");
    }

    #[test]
    fn a_document_is_given_as_children_and_a_zip_has_no_draco() {
        let task = Tiles3dTask {
            url: "a.json".to_owned(),
            transform: DMat4::IDENTITY,
            y_up: false,
            urgent: true,
            reload: false,
            compress: true,
        };
        let words = run(&task, b"  {\"root\": {}}", &[]).unwrap().to_words();

        assert!(matches!(Loaded::from_words(&words), Ok(Loaded::Children(bytes)) if bytes == b"  {\"root\": {}}"));
        assert!(draco_requests(b"PK\x03\x04rest").unwrap().is_empty());
        assert!(run(&task, b"not a tile", &[]).is_err());
    }

    #[test]
    fn a_tile_and_its_properties_read_back_from_their_words() {
        let properties = Properties {
            names: vec!["name".to_owned(), "height".to_owned(), "listed".to_owned()],
            features: vec![
                vec![
                    PropertyValue::Text("Mairie".to_owned()),
                    PropertyValue::Number(31.5),
                    PropertyValue::Bool(true),
                ],
                vec![
                    PropertyValue::Null,
                    PropertyValue::Number(-2.0),
                    PropertyValue::Bool(false),
                ],
            ],
        };
        let tile = Mesh {
            anchor: glam::DVec3::new(4.2e6, 1.7e5, 4.8e6),
            primitives: Vec::new(),
            images: vec![(std::rc::Rc::from(&b"jpeg"[..]), "image/jpeg".to_owned())],
            points: vec![gltf::Points {
                positions: vec![1.0, 2.0, 3.0],
                colors: vec![[1, 2, 3, 255]],
                normals: Vec::new(),
            }],
            splats: Vec::new(),
            properties: Some(properties.clone()),
            rig: None,
        };
        let Ok(Loaded::Tile(read)) = Loaded::from_words(&Loaded::Tile(Box::new(tile)).to_words()) else {
            panic!("a tile");
        };

        assert_eq!(read.anchor, glam::DVec3::new(4.2e6, 1.7e5, 4.8e6));
        assert_eq!(read.images[0].1, "image/jpeg");
        assert_eq!(read.points[0].colors, [[1, 2, 3, 255]]);
        assert_eq!(read.properties, Some(properties));
        assert!(matches!(
            Loaded::from_words(&Loaded::Missing.to_words()),
            Ok(Loaded::Missing)
        ));
        assert!(Loaded::from_words(&[TILE, 9]).is_err(), "cut short");
    }

    /// A host that runs nothing: the tasks it was given, and those cancelled
    #[derive(Clone, Default)]
    struct Held(std::rc::Rc<std::cell::RefCell<(Vec<u32>, Vec<u32>)>>);

    impl Tasks for Held {
        fn broadcast(&mut self, _: u32, _: &[u8]) {}

        fn start(&mut self, task: Task) {
            self.0.borrow_mut().0.push(task.id);
        }

        fn cancel(&mut self, id: u32) {
            self.0.borrow_mut().1.push(id);
        }

        fn forget(&mut self, _: u32) {}

        fn finished(&mut self) -> Vec<(u32, Output)> {
            Vec::new()
        }
    }

    #[test]
    fn a_task_result_is_taken_once_by_its_number_unless_cancelled() {
        let held = Held::default();
        let mut tasks = ContentTasks::default();
        let task = Tiles3dTask {
            url: "t.b3dm".to_owned(),
            transform: DMat4::IDENTITY,
            y_up: true,
            urgent: true,
            reload: false,
            compress: false,
        };

        assert!(tasks.start(1, &task).is_err(), "no host yet");
        tasks.set_host(Box::new(held.clone()));
        tasks.start(1, &task).unwrap();
        tasks.start(2, &task).unwrap();
        tasks.arrived(1, Ok(Loaded::Missing.to_words()));
        tasks.arrived(2, Err("HTTP 500".to_owned()));
        tasks.cancel(2);

        assert!(matches!(tasks.take(1), Some(Ok(Loaded::Missing))));
        assert!(tasks.take(1).is_none(), "taken once");
        assert!(tasks.take(2).is_none(), "cancelled");
        assert_eq!(*held.0.borrow(), (vec![1, 2], vec![2]));
    }
}
