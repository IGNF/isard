//! A model's file loaded away from the frame's thread, through the `Tasks` port. A task's input is the file's format
//! and URL (`ModelFormat::task_input`); its function, `download_and_decode`, downloads the file through the `Fetch`
//! port, decodes it (`decode`: a glTF binary read by the graphic engine, `Mesh::from_glb`, or a COLLADA document and
//! the textures next to it, `collada::decode`; turned from glTF's y-up to the map's z-up) and gives the mesh in one
//! buffer (`Mesh::to_words`), which the engine reads back (`Mesh::from_words`) and uploads. `ModelFiles` is the host the
//! engine starts and cancels these tasks through: one task per model layer, numbered by the layer. It reads no file
//! itself: the bytes come through `Fetch`.
//!
//! Natively, threads run `download_and_decode` (`isard_system::native::threads`). On the web the page's decoding workers
//! are the host, a task named by its file's format (`ModelFormat::name`), and hand each model back through their own
//! call: a glTF binary decoded by the 3D Tiles module, a COLLADA document by the COLLADA module (`decode_collada`, the
//! same function), an IFC file by web-ifc and the IFC module.

use futures_util::future::join_all;
use isard_graphic_engine::formats::collada;
use isard_graphic_engine::formats::gltf::{Mesh, y_up_to_z_up};
use isard_system::{Fetch, IntoBytes, Output, Priority, Request, Task, Tasks};
use std::collections::{BTreeSet, HashMap};
use std::hash::BuildHasher;

/// The format of a model's file (`ModelOptions::format`)
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ModelFormat {
    /// A glTF binary (`.glb`)
    #[default]
    Glb,
    /// A COLLADA document (`.dae`), its textures next to it
    Collada,
    /// An IFC file (`.ifc`): read on the web only, its geometry meshed there by web-ifc (`city::ifc`); natively
    /// refused, no IFC geometry reader in Rust (decision D1 of slice 19)
    Ifc,
}

impl ModelFormat {
    /// The format of its name in the API: `"glb"` (the default) or `"collada"`
    ///
    /// # Errors
    ///
    /// Another name
    pub fn of(name: Option<&str>) -> Result<Self, String> {
        match name {
            None | Some("glb") => Ok(Self::Glb),
            Some("collada") => Ok(Self::Collada),
            Some("ifc") => Ok(Self::Ifc),
            Some(other) => Err(format!("a model's format: 'glb', 'collada' or 'ifc', not '{other}'")),
        }
    }

    /// Its name in the API
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Glb => "glb",
            Self::Collada => "collada",
            Self::Ifc => "ifc",
        }
    }

    /// A model task's input: the format's name, a space, the file's URL (the name has no space, so the first one
    /// separates them)
    #[must_use]
    pub fn task_input(self, url: &str) -> Box<[u8]> {
        format!("{} {url}", self.name()).into_bytes().into()
    }

    /// The format and the URL of a model task's input (`task_input`)
    ///
    /// # Errors
    ///
    /// `input` is not text, has no space, or names a format not known
    pub fn read_task_input(input: &[u8]) -> Result<(Self, &str), String> {
        let input = std::str::from_utf8(input).map_err(|e| format!("a model task's input: {e}"))?;
        let (format, url) = input
            .split_once(' ')
            .ok_or_else(|| format!("a model task's input: a format and a URL, not '{input}'"))?;

        Ok((Self::of(Some(format))?, url))
    }
}

/// A model file decoded, glTF's y-up turned to the map's z-up; its Draco geometry decoded where the graphic engine has
/// its feature `draco` (natively)
///
/// # Errors
///
/// Not a glTF binary, or one malformed
pub fn decode(bytes: &[u8]) -> Result<Mesh, String> {
    Mesh::from_glb(bytes, &y_up_to_z_up())
}

/// A model task: the file whose format and URL are `input` (`ModelFormat::task_input`) downloaded through `fetch`,
/// decoded and packed; a COLLADA document's textures downloaded too, against its URL (one that fails left out: its
/// material takes its color)
///
/// # Errors
///
/// `input` is not a format and a URL, names an IFC file (read on the web only, D1), the file could not be downloaded,
/// is not there, or does not decode
pub async fn download_and_decode<F: Fetch<Body: IntoBytes>>(fetch: &F, input: &[u8]) -> Output {
    let (format, url) = ModelFormat::read_task_input(input)?;

    if format == ModelFormat::Ifc {
        return Err(format!(
            "{url}: IFC models are read on the web only (by web-ifc), not natively"
        ));
    }

    let body = download(fetch, url).await?.ok_or_else(|| format!("{url}: not found"))?;
    let mesh = match format {
        ModelFormat::Glb => decode(&body),
        ModelFormat::Collada => decode_collada(fetch, url, &body, &HashMap::<_, _>::new()).await,
        // Refused before its download
        ModelFormat::Ifc => Err("IFC: no geometry reader natively".to_owned()),
    };

    Ok(mesh.map_err(|e| format!("{url}: {e}"))?.to_words())
}

/// The COLLADA document at `url` (`document`, its bytes) decoded with its textures (`textures`), glTF's y-up turned to
/// the map's z-up: natively and in the decoding workers' COLLADA module (`bindings/collada`)
///
/// # Errors
///
/// The document is not XML, not COLLADA, or has no mesh in its scene
pub async fn decode_collada<F: Fetch<Body: IntoBytes>, S: BuildHasher>(
    fetch: &F,
    url: &str,
    document: &[u8],
    given: &HashMap<String, String, S>,
) -> Result<Mesh, String> {
    let images = textures(fetch, url, document, given).await?;

    collada::decode(document, &images, &y_up_to_z_up())
}

/// The textures of the COLLADA document at `url`, by their path in it, downloaded through `fetch` side by side: each
/// at the URL the page gave for its path (`given`: the `blob:` URL of bytes given with the layer), else next to the
/// document. One that fails or is not there is left out: its material takes its color
///
/// # Errors
///
/// The document is not XML
pub async fn textures<F: Fetch<Body: IntoBytes>, S: BuildHasher>(
    fetch: &F,
    url: &str,
    document: &[u8],
    given: &HashMap<String, String, S>,
) -> Result<HashMap<String, Vec<u8>>, String> {
    let paths = collada::image_paths(document)?;
    let bodies = join_all(paths.iter().map(|path| {
        let at = given
            .get(path)
            .cloned()
            .unwrap_or_else(|| isard_system::url::resolve(url, path));

        async move { download(fetch, &at).await }
    }))
    .await;

    Ok(paths
        .into_iter()
        .zip(bodies)
        .filter_map(|(path, body)| Some((path, body.ok()??)))
        .collect())
}

/// The bytes at `url` through `fetch`, None if not there
async fn download<F: Fetch<Body: IntoBytes>>(fetch: &F, url: &str) -> Result<Option<Vec<u8>>, String> {
    let request = Request {
        priority: Priority::High,
        ..Request::new(url)
    };
    let body = fetch.fetch(&request).await.map_err(|e| format!("{url}: {e}"))?;

    Ok(body.map(IntoBytes::into_bytes))
}

/// The model tasks of a map: the host they run on, the layers whose file is on its way, those whose file arrived
/// through the host's own call (on the web: what the host keeps for them, an IFC file the worker keeps open for its
/// elements' properties, let go with the layer)
#[derive(Default)]
pub struct ModelFiles {
    host: Option<Box<dyn Tasks>>,
    waiting: BTreeSet<u32>,
    arrived: BTreeSet<u32>,
}

impl ModelFiles {
    /// Where the model files are loaded from now on (the page's decoding workers, native threads); the tasks share no
    /// state: an empty one broadcast, which a host waits for before running any
    pub fn set_host(&mut self, mut host: Box<dyn Tasks>) {
        host.broadcast(0, &[]);
        self.host = Some(host);
    }

    /// Starts loading the file at `url`, in `format`, for the model layer `layer`
    ///
    /// # Errors
    ///
    /// No host to load it on
    pub fn load(&mut self, layer: u32, url: &str, format: ModelFormat) -> Result<(), String> {
        let host = self
            .host
            .as_mut()
            .ok_or_else(|| format!("{url}: no host to load models on (the page's decoding workers, `workers`)"))?;

        host.start(Task {
            id: layer,
            input: format.task_input(url),
            affinity: None,
            priority: Priority::High,
        });
        self.waiting.insert(layer);

        Ok(())
    }

    /// The model layer `layer` is gone: its file no longer wanted, or what the host kept for it let go
    pub fn cancel(&mut self, layer: u32) {
        let Some(host) = &mut self.host else {
            return;
        };

        if self.waiting.remove(&layer) {
            host.cancel(layer);
        } else if self.arrived.remove(&layer) {
            host.forget(layer);
        }
    }

    /// A model layer's file arrived through the host's own call (on the web): no longer waited for, what the host
    /// keeps for it let go with the layer (`cancel`)
    pub fn arrived(&mut self, layer: u32) {
        if self.waiting.remove(&layer) {
            self.arrived.insert(layer);
        }
    }

    /// The files loaded since the last call (natively), by layer: each mesh, or why it could not be
    pub fn finished(&mut self) -> Vec<(u32, Result<Mesh, String>)> {
        let Some(host) = &mut self.host else {
            return Vec::new();
        };

        host.finished()
            .into_iter()
            .filter(|(layer, _)| self.waiting.remove(layer))
            .map(|(layer, output)| (layer, output.and_then(|words| Mesh::from_words(&words))))
            .collect()
    }
}

/// The map is gone (destroyed, or its device lost): the files still on their way no longer wanted, what the host kept
/// for those arrived let go
impl Drop for ModelFiles {
    fn drop(&mut self) {
        if let Some(host) = &mut self.host {
            for layer in std::mem::take(&mut self.waiting) {
                host.cancel(layer);
            }
            for layer in std::mem::take(&mut self.arrived) {
                host.forget(layer);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What a held host saw: the tasks started, those cancelled, and the results the test gives
    #[derive(Default)]
    struct Seen {
        started: Vec<u32>,
        cancelled: Vec<u32>,
        forgotten: Vec<u32>,
        results: Vec<(u32, Output)>,
    }

    /// A host that runs nothing: what it sees kept for the test
    #[derive(Clone, Default)]
    struct Held(std::rc::Rc<std::cell::RefCell<Seen>>);

    impl Tasks for Held {
        fn broadcast(&mut self, _: u32, _: &[u8]) {}

        fn start(&mut self, task: Task) {
            self.0.borrow_mut().started.push(task.id);
        }

        fn cancel(&mut self, id: u32) {
            self.0.borrow_mut().cancelled.push(id);
        }

        fn forget(&mut self, id: u32) {
            self.0.borrow_mut().forgotten.push(id);
        }

        fn finished(&mut self) -> Vec<(u32, Output)> {
            std::mem::take(&mut self.0.borrow_mut().results)
        }
    }

    #[test]
    fn a_task_input_reads_back_its_format_and_url_and_refuses_anything_else() {
        let input = ModelFormat::Collada.task_input("https://a.test/a b.dae");

        assert_eq!(
            ModelFormat::read_task_input(&input),
            Ok((ModelFormat::Collada, "https://a.test/a b.dae"))
        );
        assert!(ModelFormat::read_task_input(b"a.glb").is_err(), "no format");
        assert_eq!(ModelFormat::of(Some("ifc")), Ok(ModelFormat::Ifc));
        assert!(
            ModelFormat::read_task_input(b"obj a.obj").is_err(),
            "a format not known"
        );
    }

    /// Bodies by URL; the URLs asked, in order
    struct Bodies(HashMap<&'static str, &'static [u8]>, std::cell::RefCell<Vec<String>>);

    impl Fetch for Bodies {
        type Body = Vec<u8>;

        #[expect(clippy::unused_async_trait_impl, reason = "answered at once")]
        async fn fetch(&self, request: &Request) -> Result<Option<Vec<u8>>, isard_system::FetchError> {
            self.1.borrow_mut().push(request.url.clone());

            Ok(self.0.get(request.url.as_str()).map(|body| body.to_vec()))
        }
    }

    /// The textures' case recorded on the workers' former TypeScript (`tests/fixtures/task-results.json`, "a COLLADA
    /// model with textures"): one the page gave, one next to the document, one not there
    #[test]
    fn a_collada_document_s_textures_come_from_the_page_else_next_to_it_and_one_missing_is_left_out() {
        let document = br#"<COLLADA><library_images>
            <image id="a"><init_from>a.png</init_from></image>
            <image id="b"><init_from>tex/b.png</init_from></image>
            <image id="m"><init_from>missing.png</init_from></image>
        </library_images></COLLADA>"#;
        let fetch = Bodies(
            HashMap::from([
                ("blob:https://example.org/given", &[7][..]),
                ("https://example.org/models/tex/b.png", &[8, 9][..]),
            ]),
            std::cell::RefCell::default(),
        );
        let given = HashMap::from([("a.png".to_owned(), "blob:https://example.org/given".to_owned())]);
        let textures = std::pin::pin!(textures(&fetch, "https://example.org/models/a.dae", document, &given));
        let std::task::Poll::Ready(textures) =
            textures.poll(&mut std::task::Context::from_waker(std::task::Waker::noop()))
        else {
            panic!("nothing waits: done at the first poll");
        };
        let mut asked = fetch.1.take();

        asked.sort();
        assert_eq!(
            textures.unwrap(),
            HashMap::from([("a.png".to_owned(), vec![7]), ("tex/b.png".to_owned(), vec![8, 9])])
        );
        assert_eq!(
            asked,
            [
                "blob:https://example.org/given",
                "https://example.org/models/missing.png",
                "https://example.org/models/tex/b.png"
            ]
        );
    }

    #[test]
    fn a_layer_gets_its_file_unless_it_is_gone() {
        let held = Held::default();
        let mut files = ModelFiles::default();

        assert!(files.load(1, "a.glb", ModelFormat::Glb).is_err(), "no host yet");
        files.set_host(Box::new(held.clone()));
        files.load(1, "a.glb", ModelFormat::Glb).unwrap();
        files.load(2, "b.glb", ModelFormat::Glb).unwrap();
        files.cancel(2);
        held.0.borrow_mut().results = vec![(1, Err("not found".to_owned())), (2, Err("late".to_owned()))];

        let finished = files.finished();

        assert_eq!(held.0.borrow().started, [1, 2]);
        assert_eq!(held.0.borrow().cancelled, [2]);
        assert_eq!(finished.len(), 1, "the cancelled layer's result dropped");
        assert!(matches!(&finished[0], (1, Err(e)) if e == "not found"));
    }

    #[test]
    fn a_file_arrived_is_forgotten_with_its_layer_or_the_map_and_those_on_their_way_cancelled() {
        let held = Held::default();
        let mut files = ModelFiles::default();

        files.set_host(Box::new(held.clone()));
        files.load(1, "a.glb", ModelFormat::Glb).unwrap();
        files.load(2, "b.glb", ModelFormat::Glb).unwrap();
        files.load(3, "c.ifc", ModelFormat::Ifc).unwrap();
        files.arrived(1);
        files.arrived(3);
        assert!(held.0.borrow().forgotten.is_empty(), "kept while its layer is there");
        files.cancel(3);
        assert_eq!(held.0.borrow().forgotten, [3], "its layer removed");
        drop(files);

        assert_eq!(held.0.borrow().forgotten, [3, 1]);
        assert_eq!(held.0.borrow().cancelled, [2], "only the file still on its way");
    }
}
