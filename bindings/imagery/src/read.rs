//! A calibrated panorama set's files read (`isard_layers::imagery::read`) for the SDK's panoramas: the orientations and
//! the cameras' calibration, read once when the panoramas are added; a 360° photo's camera. They cross as JSON, the
//! facade reading them back (`imagery/module.api.ts`)

use isard_geodesy::crs::CrsParameters;
use isard_layers::imagery::read::{self, CameraCalibration};
use wasm_bindgen::prelude::*;

/// The panoramas of an orientations file (GeoJSON points: each one's position, `id`, `heading`, `pitch`, `roll` in
/// the CRS's grid), their positions in `crs` (else the file's `crs` member, else Lambert-93), each turned to true north.
/// The CRSs the page registered by a proj4 definition come with it (`crsDefinitionsAfter`: their names, and their
/// parameters one after the other), this module not holding the geodesy module's names
///
/// # Errors
///
/// Throws when the text is not such a GeoJSON or its CRS is not known
#[cfg_attr(
    isard_api,
    api(function, module = "imagery", internal, json, returns = "PanoramaPlaces")
)]
#[wasm_bindgen(js_name = readPanoramaOrientations)]
#[expect(clippy::needless_pass_by_value, reason = "wasm-bindgen takes an optional text owned")]
pub fn read_panorama_orientations(
    text: &str,
    crs: Option<String>,
    registered_names: Vec<String>,
    registered_parameters: &[f64],
) -> Result<String, JsError> {
    let registered: Vec<_> = registered_names
        .into_iter()
        .zip(registered_parameters.as_chunks::<{ CrsParameters::NUMBERS }>().0)
        .filter_map(|(name, numbers)| Some((name, CrsParameters::from_numbers(numbers)?.crs()?)))
        .collect();
    let places = read::orientations(text, crs.as_deref(), &registered).map_err(|e| JsError::new(&e))?;

    Ok(serde_json::to_string(&places)?)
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
