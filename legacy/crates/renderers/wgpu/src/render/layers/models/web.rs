//! A model's upload in a browser: the model the page's decoding workers decoded (`ModelTaskHost`), its arrays copied
//! once into the wasm heap and uploaded (`isard_graphic_engine::renderer::meshes`), its bitmaps and transcoded textures
//! made images of the GPU's memory (mipmapped on the GPU), with the 3D Tiles' upload helpers; or, for a COLLADA
//! document, the mesh read back from the worker's words and its images the browser decoded

use crate::layer::Frame;
use crate::render::layers::tiles3d::fetch::{close_decoded, get_array, js_get};
use crate::render::layers::tiles3d::gpu::{Upload, bitmap_image, bytes_of, copy_into, transcoded_image};
use glam::DVec3;
use isard_graphic_engine::formats::gltf::Mesh;
use isard_graphic_engine::formats::gltf::animation::Rig;
use isard_graphic_engine::renderer::meshes::{Morph, ReadyPrimitive, UploadedMesh};
use wasm_bindgen::{JsCast, JsValue};

/// A model a worker decoded put in the GPU's memory (its arrays copied once into the wasm heap, its images closed once
/// copied, or on a failure): its mesh, its rig, how far it reaches from its foot
///
/// # Errors
///
/// The worker's object is not a decoded model
pub(super) fn upload_model(frame: &Frame, tile: &JsValue) -> Result<(UploadedMesh, Option<Rig>, f64), String> {
    let mesh = with_upload(frame, |up| model_mesh(up, tile)).map_err(|e| {
        close_decoded(tile);

        format!("{e:?}")
    })?;
    let rig = match js_get(tile, "rig").dyn_into::<js_sys::Uint8Array>() {
        Ok(bytes) => Some(Rig::from_bytes(&bytes.to_vec())?),
        Err(_) => None,
    };

    Ok((mesh, rig, model_reach(tile)))
}

/// A mesh read back from a worker's words put in the GPU's memory with its images, which the browser decoded (one per
/// `Mesh::images`, none where it could not): its mesh, its rig, how far it reaches from its foot
pub(super) fn upload_mesh(
    frame: &Frame,
    mesh: Mesh,
    bitmaps: Vec<Option<web_sys::ImageBitmap>>,
) -> (UploadedMesh, Option<Rig>, f64) {
    with_upload(frame, |up| {
        let images = bitmaps.into_iter().map(|bitmap| bitmap_image(up, bitmap?)).collect();

        super::uploaded(up.memory, mesh, images)
    })
}

/// `fill` run with what the uploads need (the 3D Tiles' mipmaps, an encoder submitted after, the bitmaps closed then)
fn with_upload<T>(frame: &Frame, fill: impl FnOnce(&mut Upload) -> T) -> T {
    let tiles3d = crate::render::layers::tiles3d::draw::Pipelines::of(frame.device, frame.shared);
    let mut encoder = frame
        .device
        .create_command_encoder(&wgpu::CommandEncoderDescriptor { label: Some("models") });
    let (mut scratch, mut copied) = (Vec::new(), Vec::new());
    let made = fill(&mut Upload {
        memory: &frame.shared.memory,
        device: frame.device,
        queue: frame.queue,
        mips: &tiles3d.mips,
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

/// The uploaded mesh of a model a worker decoded: its primitives' arrays (f32 vertices, 16 or 32 bits indices, features,
/// skin, morph targets), its bitmaps and transcoded textures (the same object, the same texture)
fn model_mesh(up: &mut Upload, tile: &JsValue) -> Result<UploadedMesh, JsValue> {
    let anchor: js_sys::Float64Array = js_get(tile, "anchor").dyn_into()?;

    if anchor.length() < 3 {
        return Err("decoded model: an anchor of 3 numbers expected".into());
    }

    let mut mesh = UploadedMesh::new(DVec3::new(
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
                Ok(bitmap) => bitmap_image(up, bitmap),
                Err(_) => transcoded_image(up, &source)?,
            };
            let texture = made.map(|(image, bytes)| mesh.add_texture(image, bytes));

            shared.push((source, texture));

            texture
        };

        mesh.upload(
            up.memory,
            ReadyPrimitive {
                vertices: &vertices,
                indices: &indices,
                short,
                features: features.as_deref(),
                skin: skin.as_deref(),
                texture,
                color: model_color(&p),
                morph,
            },
        );
    }

    Ok(mesh)
}

/// The base color of a primitive a worker decoded: white when it has none
fn model_color(p: &JsValue) -> [f32; 4] {
    let mut color = [1.0; 4];

    if let Ok(given) = js_get(p, "color").dyn_into::<js_sys::Float32Array>()
        && given.length() == 4
    {
        given.copy_to(&mut color);
    }

    color
}

/// How far a model a worker decoded reaches from its foot: its primitives' interleaved vertices (x, y, z, u, v)
fn model_reach(tile: &JsValue) -> f64 {
    let Ok(anchor) = js_get(tile, "anchor").dyn_into::<js_sys::Float64Array>() else {
        return 0.0;
    };
    let anchor = DVec3::new(anchor.get_index(0), anchor.get_index(1), anchor.get_index(2));

    get_array(tile, "primitives")
        .iter()
        .filter_map(|p| js_get(&p, "vertices").dyn_into::<js_sys::Float32Array>().ok())
        .map(|vertices| {
            let vertices = vertices.to_vec();

            isard_layers::city::models::reach(
                anchor,
                vertices.as_chunks::<5>().0.iter().map(|&[x, y, z, ..]| [x, y, z]),
            )
        })
        .fold(0.0, f64::max)
}

/// An IFC model's summary taken in (`decodeIfc`'s, parsed by the page): kept for `modelIfc` and `modelFeature`, its
/// primitives' storeys given to the layer, its place the model's instance while the page gives none (its altitude its
/// elevation above the sea with `altitudeReference: 'sea'`, else on the ground)
pub(super) fn take_ifc(layer: &mut super::ModelFileLayer, ifc: JsValue) {
    let number = |value: &JsValue, key: &str| js_get(value, key).as_f64();
    let storeys = js_get(&ifc, "primitiveStoreys");
    // No place: `null` in the summary
    let place = Some(js_get(&ifc, "place")).filter(JsValue::is_object);

    if js_sys::Array::is_array(&storeys) {
        layer.models.set_primitive_storeys(
            js_sys::Array::from(&storeys)
                .iter()
                .map(|storey| storey.as_f64().map_or(u32::MAX, |s| s as u32))
                .collect(),
        );
    }
    layer.file_place = place.and_then(|place| {
        let lon_lat = js_get(&place, "lonLat");

        Some(isard_layers::city::models::Instance {
            lon: number(&lon_lat, "0")?,
            lat: number(&lon_lat, "1")?,
            altitude: if layer.models.ground() {
                0.0
            } else {
                number(&place, "elevation").unwrap_or(0.0)
            },
            heading: number(&place, "heading").unwrap_or(0.0),
            pitch: 0.0,
            roll: 0.0,
            scale: 1.0,
        })
    });
    layer.ifc = ifc;
    if !layer.instances_given {
        layer.set_instances(None);
    }
}
