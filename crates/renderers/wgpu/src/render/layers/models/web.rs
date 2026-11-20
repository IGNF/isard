//! A model's loading in a browser: in the decoding workers when there is a pool (Draco and KTX2 decoded there), else
//! fetched and decoded here, its images decoded by the browser; the bitmaps and the transcoded textures made images of
//! the GPU's memory (mipmapped on the GPU), a worker's arrays put in the scene's mesh

use super::{Arrival, Images, Loading, ModelLayer};
use crate::engine::Engine;
use crate::layer::Frame;
use crate::render::layers::tiles3d::fetch::{
    abort_in_worker, close, close_decoded, decode_images, fetch_bytes, get_array, js_get, load_in_worker,
};
use crate::render::layers::tiles3d::gpu::{Upload, bitmap_texture, bytes_of, compressed_texture, copy_into};
use crate::render::layers::tiles3d::next_request;
use glam::{DMat4, DVec3};
use isard_core::draw::gpu::Image;
use isard_scene::city::meshes::{Mesh as SceneMesh, Morph, PrimitiveBytes};
use tiles3d::decode::{self, Rig};
use wasm_bindgen::{JsCast, JsValue};
use wasm_bindgen_futures::JsFuture;

impl ModelLayer {
    /// Starts loading the file: in a worker when there is a pool, else here
    pub(super) fn load(&self, engine: &Engine) -> Loading {
        let (inbox, redraw, url) = (self.inbox.clone(), engine.redraw.clone(), self.url.clone());
        let id = next_request();
        let deliver = move |arrival| {
            *inbox.borrow_mut() = Some(arrival);
            redraw();
        };

        if let Some(loader) = &engine.loader
            && let Some(promise) =
                load_in_worker(loader, id, &url, &DMat4::IDENTITY, (true, false, false, false), "high")
        {
            wasm_bindgen_futures::spawn_local(async move {
                deliver(match JsFuture::from(promise).await {
                    Ok(decoded) => Arrival::Worker(decoded),
                    Err(e) => Arrival::Failed(format!("{e:?}")),
                });
            });

            return Loading::Fetching(id, None, Some(loader.clone()));
        }

        let Ok(controller) = web_sys::AbortController::new() else {
            return Loading::Done;
        };
        let signal = controller.signal();

        wasm_bindgen_futures::spawn_local(async move {
            let arrival = match fetch_bytes(&url, Some(&signal), false, "high").await {
                Ok(bytes) => match decode::decode(&bytes, &DMat4::IDENTITY, true, &[], &[]) {
                    Ok(mesh) => {
                        let images = decode_images(&mesh).await;

                        Arrival::Decoded(Box::new(mesh), images)
                    }
                    Err(e) => Arrival::Failed(e),
                },
                Err(e) => Arrival::Failed(format!("{e:?}")),
            };

            if signal.aborted() {
                discard(arrival);
            } else {
                deliver(arrival);
            }
        });

        Loading::Fetching(id, Some(controller), None)
    }

    /// A model a worker decoded put in the GPU's memory (its arrays copied once into the wasm heap): its mesh, its rig,
    /// how far it reaches
    pub(super) fn decoded(&self, frame: &Frame, tile: &JsValue) -> Result<(SceneMesh, Option<Rig>, f64), String> {
        let mesh = with_upload(frame, |up| scene_mesh(frame, up, tile)).map_err(|e| {
            // Its images let go on a failure (else closed once copied)
            close_decoded(tile);

            format!("{e:?}")
        })?;
        let rig = js_get(tile, "rig")
            .dyn_into::<js_sys::Uint8Array>()
            .ok()
            .and_then(|bytes| {
                Rig::from_bytes(&bytes.to_vec())
                    .inspect_err(|e| crate::host::error(&format!("Model {}: {e}", self.url)))
                    .ok()
            });

        Ok((mesh, rig, decoded_reach(tile)))
    }

    /// Stops the download under way
    fn abort(&self) {
        match &self.loading {
            Loading::Fetching(_, Some(controller), _) => controller.abort(),
            Loading::Fetching(id, None, Some(loader)) => abort_in_worker(loader, *id),
            Loading::Fetching(..) | Loading::Done => {}
        }
    }
}

impl Drop for ModelLayer {
    /// Stops the download and frees the decoded images still waiting
    fn drop(&mut self) {
        self.abort();

        if let Some(arrival) = self.inbox.borrow_mut().take() {
            discard(arrival);
        }
    }
}

/// `make` run with what the uploads need (the 3D Tiles' mipmaps and layouts, an encoder submitted after, the bitmaps
/// closed then)
fn with_upload<T>(frame: &Frame, fill: impl FnOnce(&mut Upload) -> T) -> T {
    let tiles3d = crate::render::layers::tiles3d::draw::Pipelines::of(frame.device, frame.queue, frame.shared);
    let mut encoder = frame
        .device
        .create_command_encoder(&wgpu::CommandEncoderDescriptor { label: Some("models") });
    let (mut scratch, mut copied) = (Vec::new(), Vec::new());
    let made = fill(&mut Upload {
        device: frame.device,
        queue: frame.queue,
        mips: &tiles3d.mips,
        image_layout: &tiles3d.image_layout,
        splat_layout: &tiles3d.splat_layout,
        encoder: &mut encoder,
        scratch: &mut scratch,
        copied: &mut copied,
    });

    frame.queue.submit([encoder.finish()]);
    for bitmap in copied {
        bitmap.close();
    }

    made
}

/// A mesh's bitmaps made textures of the GPU's memory, mipmapped on the GPU, and their bytes there; the bitmaps
/// closed once submitted (`_url`: the model's, as the native path reports its failures)
pub(super) fn textures(_url: &str, frame: &Frame, images: Images) -> Vec<Option<(Image, usize)>> {
    with_upload(frame, |up| {
        images
            .into_iter()
            .map(|bitmap| {
                let (texture, bytes) = bitmap_texture(up, bitmap?);

                Some((frame.shared.memory.keep_view(view(&texture)), bytes))
            })
            .collect()
    })
}

/// A texture's view, as the GPU's memory keeps it
fn view(texture: &wgpu::Texture) -> wgpu::TextureView {
    texture.create_view(&wgpu::TextureViewDescriptor::default())
}

/// The scene's mesh of a model a worker decoded: its primitives' arrays (f32 vertices, 16 or 32 bits indices, features,
/// skin, morph targets), its bitmaps and transcoded textures (the same object, the same texture)
fn scene_mesh(frame: &Frame, up: &mut Upload, tile: &JsValue) -> Result<SceneMesh, JsValue> {
    let anchor: js_sys::Float64Array = js_get(tile, "anchor").dyn_into()?;

    if anchor.length() < 3 {
        return Err("decoded model: an anchor of 3 numbers expected".into());
    }

    let memory = &frame.shared.memory;
    let mut mesh = SceneMesh::new(DVec3::new(
        anchor.get_index(0),
        anchor.get_index(1),
        anchor.get_index(2),
    ));
    let mut shared: Vec<(JsValue, Option<usize>)> = Vec::new();

    for p in get_array(tile, "primitives").iter() {
        // Each array's bytes copied once into the wasm heap
        let copied = |array: js_sys::Uint8Array| {
            let mut bytes = Vec::new();

            copy_into(&mut bytes, &array);

            bytes
        };
        let floats = |a: js_sys::Float32Array| bytes_of((a.buffer(), a.byte_offset(), a.byte_length()));
        let vertices: js_sys::Float32Array = js_get(&p, "vertices").dyn_into()?;
        let (indices, short) = match js_get(&p, "indices").dyn_into::<js_sys::Uint16Array>() {
            Ok(a) => (copied(bytes_of((a.buffer(), a.byte_offset(), a.byte_length()))), true),
            Err(other) => {
                let a: js_sys::Uint32Array = other.dyn_into()?;

                (copied(bytes_of((a.buffer(), a.byte_offset(), a.byte_length()))), false)
            }
        };
        let features = js_get(&p, "features")
            .dyn_into::<js_sys::Float32Array>()
            .ok()
            .map(|f| copied(floats(f)));
        let skin = js_get(&p, "skin").dyn_into::<js_sys::Uint8Array>().ok().map(copied);
        // Morph targets: the vertices at rest kept to blend them again as the weights change
        let morph = match (
            js_get(&p, "morph").dyn_into::<js_sys::Float32Array>(),
            js_get(&p, "morphSet").as_f64(),
        ) {
            (Ok(offsets), Some(set)) => Morph::new(vertices.to_vec(), &offsets.to_vec(), set as usize),
            _ => None,
        };
        let vertices = copied(floats(vertices));
        let (bitmap, compressed) = (js_get(&p, "bitmap"), js_get(&p, "texture"));
        let source = if bitmap.is_object() { bitmap } else { compressed };
        let texture = if !source.is_object() {
            None
        } else if let Some((_, texture)) = shared.iter().find(|(s, _)| js_sys::Object::is(s, &source)) {
            *texture
        } else {
            let made = match source.clone().dyn_into::<web_sys::ImageBitmap>() {
                Ok(bitmap) => Some(bitmap_texture(up, bitmap)),
                Err(_) => compressed_texture(up, &source)?,
            };
            let texture = made.map(|(texture, bytes)| mesh.add_texture(memory.keep_view(view(&texture)), bytes));

            shared.push((source, texture));

            texture
        };

        mesh.add(
            memory,
            PrimitiveBytes {
                vertices: &vertices,
                indices: &indices,
                short,
                features: features.as_deref(),
                skin: skin.as_deref(),
                texture,
                color: color_of(&p),
                morph,
            },
        );
    }

    Ok(mesh)
}

/// The base color of a primitive a worker decoded: white when it has none
fn color_of(p: &JsValue) -> [f32; 4] {
    let mut color = [1.0; 4];

    if let Ok(given) = js_get(p, "color").dyn_into::<js_sys::Float32Array>()
        && given.length() == 4
    {
        given.copy_to(&mut color);
    }

    color
}

/// How far a model a worker decoded reaches from its foot: its primitives' interleaved vertices (x, y, z, u, v)
fn decoded_reach(tile: &JsValue) -> f64 {
    let Ok(anchor) = js_get(tile, "anchor").dyn_into::<js_sys::Float64Array>() else {
        return 0.0;
    };
    let anchor = DVec3::new(anchor.get_index(0), anchor.get_index(1), anchor.get_index(2));

    get_array(tile, "primitives")
        .iter()
        .filter_map(|p| js_get(&p, "vertices").dyn_into::<js_sys::Float32Array>().ok())
        .map(|vertices| {
            let vertices = vertices.to_vec();

            SceneMesh::reach(
                anchor,
                vertices.as_chunks::<5>().0.iter().map(|&[x, y, z, ..]| [x, y, z]),
            )
        })
        .fold(0.0, f64::max)
}

/// Frees what an arrival holds outside the wasm heap (decoded images)
fn discard(arrival: Arrival) {
    match arrival {
        Arrival::Decoded(_, images) => close(images),
        Arrival::Worker(tile) => close_decoded(&tile),
        Arrival::Failed(_) => {}
    }
}
