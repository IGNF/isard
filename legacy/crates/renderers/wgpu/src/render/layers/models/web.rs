//! A model's upload in a browser: the mesh the page's decoding workers decoded (`ModelTaskHost`), read back from its
//! words, with its images: prepared by the worker for a glTF binary, decoded by the browser for a COLLADA document
//! (`decode_image`); made images of the GPU's memory with the 3D Tiles' upload helpers (bitmaps mipmapped on the GPU)

use crate::layer::Frame;
use crate::render::layers::tiles3d::gpu::{Upload, prepared_image};
use isard_graphic_engine::formats::gltf::Mesh;
use isard_graphic_engine::formats::gltf::animation::Rig;
use isard_graphic_engine::renderer::meshes::UploadedMesh;
use isard_system::{DecodeSize, ImageDecode as _};
use wasm_bindgen::{JsCast, JsValue};

/// An image's bytes of media type `mime` decoded by the browser at its own size (the `ImageDecode` port); None, said,
/// where it cannot be
pub(super) async fn decode_image(bytes: &[u8], mime: &str) -> Option<JsValue> {
    let options = web_sys::BlobPropertyBag::new();

    options.set_type(mime);

    let parts = js_sys::Array::of1(&js_sys::Uint8Array::from(bytes));
    let blob = web_sys::Blob::new_with_u8_array_sequence_and_options(&parts, &options).ok()?;

    isard_system::web::images::Images::new(None, None)
        .decode(blob, DecodeSize::Own)
        .await
        .inspect_err(|e| crate::host::warn(&format!("a model's image: {e}")))
        .ok()
        .map(|decoded| decoded.image.unchecked_into())
}

/// A mesh read back from a worker's words put in the GPU's memory with its images (one per `Mesh::images`, none where
/// one could not be read: a glTF binary's prepared by the worker, a COLLADA document's decoded by the browser): its
/// mesh, its rig, how far it reaches from its foot
pub(super) fn upload_mesh(frame: &Frame, mesh: Mesh, images: Vec<Option<JsValue>>) -> (UploadedMesh, Option<Rig>, f64) {
    with_upload(frame, |up| {
        let images = images.into_iter().map(|image| prepared_image(up, image?)).collect();

        super::uploaded(up.memory, mesh, images)
    })
}

/// `fill` run with what the uploads need (the bitmaps' mipmaps, an encoder submitted after, the bitmaps closed then)
fn with_upload<T>(frame: &Frame, fill: impl FnOnce(&mut Upload) -> T) -> T {
    let mips = frame.shared.mips(frame.device);
    let mut encoder = frame
        .device
        .create_command_encoder(&wgpu::CommandEncoderDescriptor { label: Some("models") });
    let mut copied = Vec::new();
    let made = fill(&mut Upload {
        memory: &frame.shared.memory,
        device: frame.device,
        queue: frame.queue,
        mips: &mips,
        encoder: &mut encoder,
        copied: &mut copied,
    });

    frame.queue.submit([encoder.finish()]);
    for bitmap in copied {
        bitmap.close();
    }

    made
}

/// An IFC model's summary taken in (`IfcFile.summary`, parsed by the page): kept for `modelIfc` and `modelFeature`, its
/// place the model's instance while the page gives none (its altitude its elevation above the sea with
/// `altitudeReference: 'sea'`, else on the ground)
pub(super) fn take_ifc(layer: &mut super::ModelFileLayer, ifc: JsValue) {
    let number = |value: &JsValue, key: &str| crate::js::get(value, key).as_f64();
    // No place: `null` in the summary
    let place = Some(crate::js::get(&ifc, "place")).filter(JsValue::is_object);

    layer.file_place = place.and_then(|place| {
        let lon_lat = crate::js::get(&place, "lonLat");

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
