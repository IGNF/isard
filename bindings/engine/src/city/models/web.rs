//! What a model layer does in a browser alone: the images of a COLLADA document decoded by the browser, an IFC model's
//! summary read

use crate::city::prepared_image::PreparedImage;
use isard_graphic_engine::renderer::images::MeshImage;
use isard_map::ground::AltitudeReference;
use isard_system::{DecodeSize, ImageDecode as _};
use wasm_bindgen::JsValue;

/// An image's bytes of media type `mime` decoded by the browser at its own size (the `ImageDecode` port); None, said,
/// where it cannot be
pub(super) async fn decode_image(bytes: &[u8], mime: &str) -> Option<Box<dyn MeshImage>> {
    let options = web_sys::BlobPropertyBag::new();

    options.set_type(mime);

    let parts = js_sys::Array::of1(&js_sys::Uint8Array::from(bytes));
    let blob = web_sys::Blob::new_with_u8_array_sequence_and_options(&parts, &options).ok()?;

    isard_system::web::images::Images::new(None, None)
        .decode(blob, DecodeSize::Own)
        .await
        .inspect_err(|e| isard_system::platform::warn(&format!("a model's image: {e}")))
        .ok()
        .map(|decoded| Box::new(PreparedImage(decoded.image.into())) as _)
}

/// An IFC model's summary taken in (`IfcFile.summary`, parsed by the page): kept for `modelIfc` and `modelFeature`, its
/// place the model's instance while the page gives none: at its elevation above the sea, or on the ground with
/// `altitudeReference: 'ground'`
pub(super) fn take_ifc(
    source: &mut super::ModelSource,
    held: &mut isard_layers::city::models::layer::HeldModels,
    ifc: JsValue,
) {
    let number = |value: &JsValue, key: &str| crate::js::get(value, key).as_f64();
    // No place: `null` in the summary
    let place = Some(crate::js::get(&ifc, "place")).filter(JsValue::is_object);

    source.file_place = place.and_then(|place| {
        let lon_lat = crate::js::get(&place, "lonLat");
        let (lon, lat) = (number(&lon_lat, "0")?, number(&lon_lat, "1")?);
        let above_the_sea = number(&place, "elevation").unwrap_or(0.0);

        Some(isard_layers::city::models::Instance {
            lon,
            lat,
            altitude: match held.models.reference() {
                AltitudeReference::Ground => 0.0,
                AltitudeReference::Sea => above_the_sea,
                AltitudeReference::Ellipsoid => above_the_sea + isard_geodesy::geoid::height(lon, lat),
            },
            heading: number(&place, "heading").unwrap_or(0.0),
            pitch: 0.0,
            roll: 0.0,
            scale: 1.0,
        })
    });
    source.ifc = ifc;
    if !source.instances_given {
        source.set_instances(held, None);
    }
}
