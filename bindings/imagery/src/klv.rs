//! A drone video's metadata (`isard_layers::imagery::klv`, MISB ST 0601) for the SDK: its packets read, a packet's
//! camera, the camera at a time of the video. The packets and the cameras cross as JSON, the facade reading them back
//! (`generated/imagery/module.ts`)

use std::cell::RefCell;

use isard_layers::imagery::klv::{self, KlvFrame};
use isard_layers::imagery::projector::ProjectorCamera;
use wasm_bindgen::prelude::*;

/// The JSON of a value made here (its types serialize without failing)
fn json(value: &impl serde::Serialize) -> String {
    serde_json::to_string(value).unwrap_or_else(|_| "null".to_owned())
}

/// The camera `camera` makes, as JSON, with the page's function giving the relief's altitude at a position (`[lon,
/// lat]`); what that function threw, if it did
fn aimed(
    ground_at: Option<&js_sys::Function>,
    camera: impl FnOnce(Option<&dyn Fn([f64; 2]) -> Option<f64>>) -> Option<ProjectorCamera>,
) -> Result<String, JsValue> {
    let Some(ground_at) = ground_at else {
        return Ok(json(&camera(None)));
    };
    let thrown = RefCell::new(None);
    let made = camera(Some(&|[lon, lat]| {
        let lon_lat = js_sys::Array::of2(&lon.into(), &lat.into());

        match ground_at.call1(&JsValue::NULL, &lon_lat) {
            Ok(altitude) => altitude.as_f64(),
            Err(error) => {
                thrown.borrow_mut().get_or_insert(error);
                None
            }
        }
    }));

    thrown.into_inner().map_or_else(|| Ok(json(&made)), Err)
}

/// The KLV packets (MISB ST 0601) of a drone video's metadata: the video's own MPEG-TS file (its metadata's stream,
/// timed from its first frame) or a stream of packets alone (timed by their Precision Time Stamp from the first), in
/// the order of their times
#[cfg_attr(
    isard_api,
    api(function, entry = "formats", module = "imagery", json, returns = "KlvFrame[]")
)]
#[wasm_bindgen(js_name = parseKlv)]
#[must_use]
pub fn parse_klv(#[cfg_attr(isard_api, api(ts = "ArrayBuffer | Uint8Array"))] data: &JsValue) -> String {
    json(&klv::parse(&js_sys::Uint8Array::new(data).to_vec()))
}

/// The camera a packet was taken from, as `addVideo` throws it (undefined without the sensor's place, altitude and
/// field of view): aimed at the frame's center, at the altitude `groundAt` gives there (the map's relief:
/// `map.elevationAt`), else the packet's; else by the platform's and the sensor's angles
///
/// # Errors
///
/// Throws when `frame` is not a packet, and what `groundAt` throws
#[cfg_attr(
    isard_api,
    api(
        function,
        entry = "formats",
        module = "imagery",
        json,
        returns = "ProjectorCamera | undefined"
    )
)]
#[wasm_bindgen(js_name = klvCamera)]
#[expect(
    clippy::needless_pass_by_value,
    reason = "wasm-bindgen gives an optional function of the page by value"
)]
pub fn klv_camera(
    #[cfg_attr(isard_api, api(ts = "KlvFrame", json))] frame: &str,
    #[cfg_attr(isard_api, api(ts = "(lonLat: LonLat) => number | undefined"))] ground_at: Option<js_sys::Function>,
) -> Result<String, JsValue> {
    let frame: KlvFrame = serde_json::from_str(frame).map_err(JsError::from)?;

    aimed(ground_at.as_ref(), |ground| klv::camera(&frame, ground))
}

/// The camera at `seconds` of the video of `frames` (`parseKlv`): between the two packets round it,
/// interpolated; before the first and after the last, theirs; undefined without one (as `klvCamera`)
///
/// # Errors
///
/// Throws when `frames` are not packets, and what `groundAt` throws
#[cfg_attr(
    isard_api,
    api(
        function,
        entry = "formats",
        module = "imagery",
        json,
        returns = "ProjectorCamera | undefined"
    )
)]
#[wasm_bindgen(js_name = klvCameraAt)]
#[expect(
    clippy::needless_pass_by_value,
    reason = "wasm-bindgen gives an optional function of the page by value"
)]
pub fn klv_camera_at(
    #[cfg_attr(isard_api, api(ts = "readonly KlvFrame[]", json))] frames: &str,
    seconds: f64,
    #[cfg_attr(isard_api, api(ts = "(lonLat: LonLat) => number | undefined"))] ground_at: Option<js_sys::Function>,
) -> Result<String, JsValue> {
    let frames: Vec<KlvFrame> = serde_json::from_str(frames).map_err(JsError::from)?;

    aimed(ground_at.as_ref(), |ground| klv::camera_at(&frames, seconds, ground))
}
