//! A model's file loaded away from the frame's thread, through the `Tasks` port. A task's input is the file's URL; its
//! function, `download_and_decode`, downloads the file through the `Fetch` port, decodes it (`decode`: a glTF binary,
//! its Draco geometry, its animations, turned from glTF's y-up to the map's z-up) and gives the mesh in one buffer
//! (`pack`), which the engine reads back (`unpack`) and uploads. `ModelFiles` is the host the engine starts and cancels
//! these tasks through: one task per model layer, numbered by the layer.
//!
//! Natively, threads run `download_and_decode` (`isard_system::native::threads`). On the web the page's decoding workers
//! are the host and hand each model back through their own call, decoded as the 3D Tiles' tiles are, until that
//! decoding leaves TypeScript (slices 20 and 27).

use glam::{DMat4, DVec3};
use isard_graphic_engine::formats::gltf::animation::Rig;
use isard_graphic_engine::formats::gltf::{Gltf, Mesh, MorphTargets, Primitive, parse_glb};
use isard_system::{Fetch, IntoBytes, Output, Priority, Request, Task, Tasks};
use std::collections::BTreeSet;

/// A model file decoded: glTF's y-up turned to the map's z-up, its Draco geometry decoded here (feature `model-files`)
///
/// # Errors
///
/// Not a glTF binary, or one malformed (a Draco primitive in a build without the Draco decoder included)
pub fn decode(bytes: &[u8]) -> Result<Mesh, String> {
    let (json, bin) = parse_glb(bytes)?;
    #[cfg(feature = "model-files")]
    let geometry = Gltf::new(&json, bin, &[], &[])
        .draco_requests()?
        .iter()
        .map(isard_graphic_engine::formats::draco::decode)
        .collect::<Result<Vec<_>, _>>()?;
    // Without the Draco decoder: a Draco primitive is an error of `Gltf::mesh`
    #[cfg(not(feature = "model-files"))]
    let geometry = Vec::new();

    Gltf::new(&json, bin, &geometry, &[]).mesh(&DMat4::from_rotation_x(std::f64::consts::FRAC_PI_2))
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

    Ok(pack(&decode(&body.into_bytes()).map_err(|e| format!("{url}: {e}"))?))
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
            .map(|(layer, output)| (layer, output.and_then(|words| unpack(&words))))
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

/// A decoded model in one buffer of 8-byte words, little-endian: its anchor, its primitives (positions, texture
/// coordinates, triangles, image, color, features, skins, morph targets), its encoded images and their media types,
/// its rig. Its points and splats are left out: a model layer draws its triangles
#[must_use]
pub fn pack(mesh: &Mesh) -> Box<[u64]> {
    let mut out = Writer::default();

    out.f64s(&mesh.anchor.to_array());
    out.count(mesh.primitives.len());
    for p in &mesh.primitives {
        out.f32s(&p.positions);
        out.f32s(&p.uvs);
        out.u32s(&p.indices);
        out.u32(p.image.map_or(NONE, |i| i as u32));
        out.f32s(&p.color);
        out.optional(p.features.as_deref(), Writer::f32s);
        out.optional(p.skin.as_deref(), |out, skin| {
            out.count(skin.len());
            for (joints, weights) in skin {
                out.u16x4(*joints);
                out.u16x4(*weights);
            }
        });
        out.optional(p.morph.as_ref(), |out, morph| {
            out.u32(morph.set);
            out.count(morph.offsets.len());
            for target in &morph.offsets {
                out.f32s(target);
            }
        });
    }
    out.count(mesh.images.len());
    for (bytes, mime) in &mesh.images {
        out.bytes(mime.as_bytes());
        out.bytes(bytes);
    }
    out.optional(mesh.rig.as_ref().map(Rig::to_bytes).as_deref(), Writer::bytes);

    out.words()
}

/// A decoded model read back from its buffer (`pack`)
///
/// # Errors
///
/// A buffer cut short or not made by `pack`
pub fn unpack(words: &[u64]) -> Result<Mesh, String> {
    let bytes: &[u8] = bytemuck::cast_slice(words);
    let mut r = Reader { bytes, at: 0 };
    let anchor = r.f64s()?;
    let anchor = DVec3::from_slice(anchor.get(..3).ok_or("a packed model: no anchor")?);
    let mut primitives = Vec::new();

    for _ in 0..r.u32()? {
        let positions = r.f32s()?;
        let uvs = r.f32s()?.into();
        let indices = r.u32s()?.into();
        let image = Some(r.u32()?).filter(|&i| i != NONE).map(|i| i as usize);
        let color = r
            .f32s()?
            .try_into()
            .map_err(|_| "a packed model: a color of 4 numbers expected")?;
        let features = r.optional(Reader::f32s)?.map(Into::into);
        let skin = r.optional(|r| (0..r.u32()?).map(|_| Ok((r.u16x4()?, r.u16x4()?))).collect())?;
        let morph = r.optional(|r| {
            let set = r.u32()?;
            let offsets = (0..r.u32()?).map(|_| r.f32s()).collect::<Result<_, _>>()?;

            Ok(MorphTargets { set, offsets })
        })?;

        primitives.push(Primitive {
            positions,
            uvs,
            indices,
            image,
            color,
            features,
            skin,
            morph,
        });
    }

    let images = (0..r.u32()?)
        .map(|_| {
            let mime = String::from_utf8(r.bytes()?.to_vec()).map_err(|e| format!("a packed model's image: {e}"))?;

            Ok((r.bytes()?.into(), mime))
        })
        .collect::<Result<_, String>>()?;
    let rig = r.optional(|r| Rig::from_bytes(r.bytes()?))?;

    Ok(Mesh {
        anchor,
        primitives,
        images,
        points: Vec::new(),
        splats: Vec::new(),
        rig,
    })
}

/// A length or index that is none (an absent array, a primitive without image)
const NONE: u32 = u32::MAX;

/// A packed model being written: lengths as u32, then the numbers
#[derive(Default)]
struct Writer(Vec<u8>);

impl Writer {
    fn u32(&mut self, n: u32) {
        self.0.extend_from_slice(&n.to_le_bytes());
    }

    fn count(&mut self, n: usize) {
        self.u32(n as u32);
    }

    fn bytes(&mut self, bytes: &[u8]) {
        self.count(bytes.len());
        self.0.extend_from_slice(bytes);
    }

    fn f64s(&mut self, numbers: &[f64]) {
        self.count(numbers.len());
        self.0.extend(numbers.iter().flat_map(|n| n.to_le_bytes()));
    }

    fn f32s(&mut self, numbers: &[f32]) {
        self.count(numbers.len());
        self.0.extend(numbers.iter().flat_map(|n| n.to_le_bytes()));
    }

    fn u32s(&mut self, numbers: &[u32]) {
        self.count(numbers.len());
        self.0.extend(numbers.iter().flat_map(|n| n.to_le_bytes()));
    }

    fn u16x4(&mut self, numbers: [u16; 4]) {
        self.0.extend(numbers.iter().flat_map(|n| n.to_le_bytes()));
    }

    /// `value` written by `write` after a 1, or a `NONE` alone
    fn optional<T: ?Sized>(&mut self, value: Option<&T>, write: impl FnOnce(&mut Self, &T)) {
        match value {
            Some(value) => {
                self.u32(1);
                write(self, value);
            }
            None => self.u32(NONE),
        }
    }

    /// The bytes in 8-byte words, the last one padded with zeros
    fn words(self) -> Box<[u64]> {
        self.0
            .chunks(8)
            .map(|chunk| {
                let mut word = [0; 8];

                word[..chunk.len()].copy_from_slice(chunk);

                u64::from_le_bytes(word)
            })
            .collect()
    }
}

/// A packed model being read
struct Reader<'a> {
    bytes: &'a [u8],
    at: usize,
}

impl<'a> Reader<'a> {
    fn take(&mut self, length: usize) -> Result<&'a [u8], String> {
        let taken = self
            .at
            .checked_add(length)
            .and_then(|end| self.bytes.get(self.at..end))
            .ok_or("a packed model cut short")?;

        self.at += length;

        Ok(taken)
    }

    fn u32(&mut self) -> Result<u32, String> {
        Ok(u32::from_le_bytes(self.take(4)?.try_into().unwrap_or_default()))
    }

    fn bytes(&mut self) -> Result<&'a [u8], String> {
        let length = self.u32()? as usize;

        self.take(length)
    }

    /// `length` numbers of `size` bytes each, read by `read`
    fn numbers<T>(&mut self, size: usize, read: impl Fn(&[u8]) -> T) -> Result<Vec<T>, String> {
        let length = self.u32()? as usize;
        let bytes = self.take(length.checked_mul(size).ok_or("a packed model's length overflows")?)?;

        Ok(bytes.chunks_exact(size).map(read).collect())
    }

    fn f64s(&mut self) -> Result<Vec<f64>, String> {
        self.numbers(8, |b| f64::from_le_bytes(b.try_into().unwrap_or_default()))
    }

    fn f32s(&mut self) -> Result<Vec<f32>, String> {
        self.numbers(4, |b| f32::from_le_bytes(b.try_into().unwrap_or_default()))
    }

    fn u32s(&mut self) -> Result<Vec<u32>, String> {
        self.numbers(4, |b| u32::from_le_bytes(b.try_into().unwrap_or_default()))
    }

    fn u16x4(&mut self) -> Result<[u16; 4], String> {
        let b = self.take(8)?;

        Ok([0, 1, 2, 3].map(|i| u16::from_le_bytes([b[2 * i], b[2 * i + 1]])))
    }

    /// What `pack` wrote with `Writer::optional`
    fn optional<T>(&mut self, read: impl FnOnce(&mut Self) -> Result<T, String>) -> Result<Option<T>, String> {
        match self.u32()? {
            NONE => Ok(None),
            _ => read(self).map(Some),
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
