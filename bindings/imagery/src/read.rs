//! A calibrated panorama set's files read (`isard_layers::imagery::read`) for the SDK's panoramas: the orientations and
//! the cameras' calibration, read once when the panoramas are added; a 360° photo's camera. They cross as JSON, the
//! facade reading them back (`generated/imagery/module.ts`)

use isard_layers::imagery::read::{self, CameraCalibration};
use wasm_bindgen::prelude::*;

/// The panoramas of an orientations file (GeoJSON points: each one's position, `id`, `heading`, `pitch`, `roll` in
/// the CRS's grid), as it gives them, and its `crs` member (else Lambert-93). The page converts their positions with the
/// geodesy module, which knows its CRSs, and turns them to true north with `panoramasToTrueNorth`
///
/// # Errors
///
/// Throws when the text is not such a GeoJSON
#[cfg_attr(
    isard_api,
    api(function, module = "imagery", internal, json, returns = "PanoramaOrientations")
)]
#[wasm_bindgen(js_name = readPanoramaOrientations)]
pub fn read_panorama_orientations(text: &str) -> Result<String, JsError> {
    let orientations = read::orientations(text).map_err(|e| JsError::new(&e))?;

    Ok(serde_json::to_string(&orientations)?)
}

/// Panoramas turned to true north: given each one's heading, pitch and roll in the grid (`attitudes`, three numbers
/// each, degrees) and the bearing of the grid's north where it stands (`grid_norths`, degrees, the geodesy module's
/// `gridNorth`), each one's heading from true north then its frame to east, north, up, row-major (ten numbers each)
#[cfg_attr(isard_api, api(function, module = "imagery", internal))]
#[wasm_bindgen(js_name = panoramasToTrueNorth)]
#[must_use]
pub fn panoramas_to_true_north(attitudes: &[f64], grid_norths: &[f64]) -> Vec<f64> {
    attitudes
        .as_chunks::<3>()
        .0
        .iter()
        .zip(grid_norths)
        .flat_map(|(attitude, &grid_north)| {
            let (heading, rotation) = read::to_true_north(*attitude, grid_north);

            std::iter::once(heading).chain(rotation)
        })
        .collect()
}

/// The cameras of a calibration file (a JSON array: `id`, `rotation`, `position`, `projection`, `size`,
/// `distortion`), checked
///
/// # Errors
///
/// Throws when the text is not such an array
#[cfg_attr(
    isard_api,
    api(function, module = "imagery", internal, json, returns = "CameraCalibration[]")
)]
#[wasm_bindgen(js_name = readPanoramaCalibrations)]
pub fn read_panorama_calibrations(text: &str) -> Result<String, JsError> {
    let cameras = read::calibrations(text).map_err(|e| JsError::new(&e))?;

    Ok(serde_json::to_string(&cameras)?)
}

/// The camera of a 360° photo whose middle faces `heading` (degrees clockwise from north)
///
/// # Errors
///
/// Never in practice: a camera always makes its JSON
#[cfg_attr(
    isard_api,
    api(function, module = "imagery", internal, json, returns = "CameraCalibration")
)]
#[wasm_bindgen(js_name = panoramaPhotoCamera)]
pub fn panorama_photo_camera(heading: f64) -> Result<String, JsError> {
    Ok(serde_json::to_string(&CameraCalibration::photo(heading))?)
}
