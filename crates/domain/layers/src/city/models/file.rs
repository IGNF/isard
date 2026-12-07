//! A model's file loaded away from the frame's thread, through the `Tasks` port. A task's input is the file's URL; its
//! function, `download_and_decode`, downloads the file through the `Fetch` port, decodes it (`decode`: a glTF binary
//! read by the graphic engine, `Mesh::from_glb`, turned from glTF's y-up to the map's z-up) and gives the mesh in one
//! buffer (`Mesh::to_words`), which the engine reads back (`Mesh::from_words`) and uploads. `ModelFiles` is the host the
//! engine starts and cancels these tasks through: one task per model layer, numbered by the layer. It reads no file
//! itself: the bytes come through `Fetch`.
//!
//! Natively, threads run `download_and_decode` (`isard_system::native::threads`). On the web the page's decoding workers
//! are the host and hand each model back through their own call, decoded as the 3D Tiles' tiles are, until that
//! decoding leaves TypeScript (slices 20 and 27).

use glam::DMat4;
use isard_graphic_engine::formats::gltf::Mesh;
use isard_system::{Fetch, IntoBytes, Output, Priority, Request, Task, Tasks};
use std::collections::BTreeSet;

/// A model file decoded, glTF's y-up turned to the map's z-up; its Draco geometry decoded where the graphic engine has
/// its feature `draco` (natively)
///
/// # Errors
///
/// Not a glTF binary, or one malformed
pub fn decode(bytes: &[u8]) -> Result<Mesh, String> {
    Mesh::from_glb(bytes, &DMat4::from_rotation_x(std::f64::consts::FRAC_PI_2))
}

/// A model task: the file at the URL `input` downloaded through `fetch`, decoded and packed
///
/// # Errors
///
/// `input` is not a URL, the file could not be downloaded, is not there, or is not a glTF binary
pub async fn download_and_decode<F: Fetch<Body: IntoBytes>>(fetch: &F, input: &[u8]) -> Output {
    let url = std::str::from_utf8(input).map_err(|e| format!("a model task's URL: {e}"))?;
    let request = Request {
        priority: Priority::High,
        ..Request::new(url)
    };
    let body = fetch
        .fetch(&request)
        .await
        .map_err(|e| format!("{url}: {e}"))?
        .ok_or_else(|| format!("{url}: not found"))?;

    Ok(decode(&body.into_bytes())
        .map_err(|e| format!("{url}: {e}"))?
        .to_words())
}

/// The model tasks of a map: the host they run on, the layers whose file is on its way
#[derive(Default)]
pub struct ModelFiles {
    host: Option<Box<dyn Tasks>>,
    waiting: BTreeSet<u32>,
}

impl ModelFiles {
    /// Where the model files are loaded from now on (the page's decoding workers, native threads); the tasks share no
    /// state: an empty one broadcast, which a host waits for before running any
    pub fn set_host(&mut self, mut host: Box<dyn Tasks>) {
        host.broadcast(0, &[]);
        self.host = Some(host);
    }

    /// Starts loading the file at `url` for the model layer `layer`
    ///
    /// # Errors
    ///
    /// No host to load it on
    pub fn load(&mut self, layer: u32, url: &str) -> Result<(), String> {
        let host = self
            .host
            .as_mut()
            .ok_or_else(|| format!("{url}: no host to load models on (the page's decoding workers, `workers`)"))?;

        host.start(Task {
            id: layer,
            input: url.as_bytes().into(),
            affinity: None,
            priority: Priority::High,
        });
        self.waiting.insert(layer);

        Ok(())
    }

    /// The model layer `layer` is gone: its file no longer wanted
    pub fn cancel(&mut self, layer: u32) {
        if self.waiting.remove(&layer)
            && let Some(host) = &mut self.host
        {
            host.cancel(layer);
        }
    }

    /// A model layer's file arrived through the host's own call (on the web): no longer waited for, and what the host
    /// kept for it let go
    pub fn arrived(&mut self, layer: u32) {
        if self.waiting.remove(&layer)
            && let Some(host) = &mut self.host
        {
            host.forget(layer);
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

/// The map is gone (destroyed, or its device lost): the files still on their way no longer wanted
impl Drop for ModelFiles {
    fn drop(&mut self) {
        if let Some(host) = &mut self.host {
            for layer in std::mem::take(&mut self.waiting) {
                host.cancel(layer);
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
    fn a_layer_gets_its_file_unless_it_is_gone() {
        let held = Held::default();
        let mut files = ModelFiles::default();

        assert!(files.load(1, "a.glb").is_err(), "no host yet");
        files.set_host(Box::new(held.clone()));
        files.load(1, "a.glb").unwrap();
        files.load(2, "b.glb").unwrap();
        files.cancel(2);
        held.0.borrow_mut().results = vec![(1, Err("not found".to_owned())), (2, Err("late".to_owned()))];

        let finished = files.finished();

        assert_eq!(held.0.borrow().started, [1, 2]);
        assert_eq!(held.0.borrow().cancelled, [2]);
        assert_eq!(finished.len(), 1, "the cancelled layer's result dropped");
        assert!(matches!(&finished[0], (1, Err(e)) if e == "not found"));
    }

    #[test]
    fn a_file_arrived_is_forgotten_and_those_on_their_way_cancelled_with_the_map() {
        let held = Held::default();
        let mut files = ModelFiles::default();

        files.set_host(Box::new(held.clone()));
        files.load(1, "a.glb").unwrap();
        files.load(2, "b.glb").unwrap();
        files.arrived(1);
        drop(files);

        assert_eq!(held.0.borrow().forgotten, [1]);
        assert_eq!(held.0.borrow().cancelled, [2], "only the file still on its way");
    }
}
