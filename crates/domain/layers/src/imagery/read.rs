//! A calibrated panorama set's files read (Stereopolis, the iTowns immersive examples): the orientations, GeoJSON
//! points in a projected CRS (each panorama's place, its id and the vehicle's heading, pitch and roll in the CRS's grid),
//! and the calibration of the vehicle's cameras (rotation and position in the panorama frame, intrinsics, `MicMac`'s
//! radial distortion). The page converts the positions and gives each panorama's grid north (the geodesy module), and its
//! attitude is turned to true north here (`isard-geodesy`'s `Attitude`). A 360° photo's camera is a calibration too, its focal 0 (an equirectangular image).

use super::panorama::Camera;
use glam::{DMat3, DVec3};
use isard_geodesy::orientation::Attitude;
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// The CRS of the positions when neither the page nor the GeoJSON names one: Lambert-93
const DEFAULT_CRS: &str = "EPSG:2154";

/// A panorama's or a camera's id, as the files give it
#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
#[serde(untagged)]
pub enum Id {
    /// A number
    Number(f64),
    /// A text
    Text(String),
}

/// A camera of the vehicle, as its calibration file gives it (pixels and metres)
#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
#[cfg_attr(isard_api, api(record, module = "imagery", internal, json))]
pub struct CameraCalibration {
    /// Its id in the images' URLs (`{cameraId}`)
    #[cfg_attr(isard_api, api(ts = "number | string"))]
    pub id: Id,
    /// Panorama frame to camera (x right, y down, z forward), row-major
    pub rotation: [f64; 9],
    /// In the panorama frame, metres
    pub position: [f64; 3],
    /// The intrinsic matrix, row-major: focal x, skew, center x; 0, focal y, center y; 0, 0, 1. A focal of 0: a 360°
    /// camera, its image equirectangular
    pub projection: [f64; 9],
    /// The image's width and height
    pub size: [f64; 2],
    /// `MicMac`'s radial distortion, if any
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(isard_api, api(ts = "CameraDistortion"))]
    pub distortion: Option<Distortion>,
}

/// `MicMac`'s radial distortion: its principal point, its r³, r⁵, r⁷ coefficients, the radius it holds to (pixels)
#[derive(Clone, Copy, Debug, PartialEq, Deserialize, Serialize)]
#[cfg_attr(
    isard_api,
    api(record, module = "imagery", internal, json, name = "CameraDistortion")
)]
pub struct Distortion {
    /// The principal point of the distortion (pixels)
    pub pps: [f64; 2],
    /// The r³, r⁵, r⁷ coefficients
    pub poly357: [f64; 3],
    #[serde(default, skip_serializing_if = "Option::is_none")]
    /// The radius past which the distortion no longer holds (pixels)
    pub limit: Option<f64>,
}

impl CameraCalibration {
    /// The camera of a 360° photo whose middle faces `heading` (degrees clockwise from north), its frame east, north,
    /// up: x right, y down, z ahead
    #[must_use]
    pub fn photo(heading: f64) -> Self {
        let (sin, cos) = heading.to_radians().sin_cos();

        Self {
            id: Id::Number(0.0),
            rotation: [cos, -sin, 0.0, 0.0, 0.0, -1.0, sin, cos, 0.0],
            position: [0.0; 3],
            projection: [0.0; 9],
            size: [1.0, 1.0],
            distortion: None,
        }
    }

    /// The camera as the engines draw it
    #[must_use]
    pub fn camera(&self) -> Camera {
        let p = &self.projection;
        let d = self.distortion.unwrap_or(Distortion {
            pps: [0.0; 2],
            poly357: [0.0; 3],
            limit: None,
        });
        let limit = d.limit.filter(|limit| *limit > 0.0);

        Camera {
            rotation: DMat3::from_cols_array(&self.rotation).transpose(),
            position: DVec3::from_array(self.position),
            intrinsics: [p[0], p[4], p[2], p[5]].map(|v| v as f32),
            size: [p[1], self.size[0], self.size[1]].map(|v| v as f32),
            distortion: [d.pps[0], d.pps[1], d.poly357[0], d.poly357[1]].map(|v| v as f32),
            // The r⁷ coefficient, the square of the limit (none: no limit)
            limits: [
                d.poly357[2] as f32,
                limit.map_or(f32::MAX, |limit| (limit * limit) as f32),
            ],
        }
    }
}

/// A panorama of the orientations file as the file gives it: its position and the vehicle's attitude in the CRS's grid
#[derive(Clone, Debug, PartialEq, Serialize)]
#[cfg_attr(isard_api, api(record, module = "imagery", internal, json))]
pub struct GridPanorama {
    /// Its id in the images' URLs (`{panoId}`), its order in the file without one
    #[cfg_attr(isard_api, api(ts = "number | string"))]
    pub id: Id,
    /// x, y and altitude in the file's CRS (the altitude above the geoid in Lambert-93), metres
    #[cfg_attr(isard_api, api(ts = "[x: number, y: number, altitude: number]"))]
    pub position: [f64; 3],
    /// The vehicle's heading (clockwise from the grid's north), pitch and roll, degrees
    #[cfg_attr(isard_api, api(ts = "[heading: number, pitch: number, roll: number]"))]
    pub attitude: [f64; 3],
}

/// The panoramas of an orientations file, and the CRS it names
#[derive(Clone, Debug, PartialEq, Serialize)]
#[cfg_attr(isard_api, api(record, module = "imagery", internal, json))]
pub struct PanoramaOrientations {
    /// The GeoJSON's `crs` member, else `EPSG:2154`
    pub crs: String,
    /// In the file's order
    #[cfg_attr(isard_api, api(ts = "GridPanorama[]"))]
    pub panoramas: Vec<GridPanorama>,
}

#[derive(Deserialize)]
struct Orientations {
    crs: Option<NamedCrs>,
    features: Vec<Feature>,
}

#[derive(Default, Deserialize)]
struct NamedCrs {
    #[serde(default)]
    properties: CrsName,
}

/// Its name, or its EPSG code (iTowns' samples)
#[derive(Default, Deserialize)]
struct CrsName {
    name: Option<String>,
    #[serde(default)]
    code: Value,
}

#[derive(Deserialize)]
struct Feature {
    geometry: Point,
    #[serde(default)]
    properties: Properties,
}

#[derive(Deserialize)]
struct Point {
    coordinates: Vec<f64>,
}

#[derive(Default, Deserialize)]
struct Properties {
    id: Option<Id>,
    #[serde(default)]
    heading: f64,
    #[serde(default)]
    pitch: f64,
    #[serde(default)]
    roll: f64,
}

/// The panoramas of an orientations file (GeoJSON points), as it gives them
///
/// # Errors
///
/// When the text is not such a GeoJSON
pub fn orientations(text: &str) -> Result<PanoramaOrientations, String> {
    let file: Orientations = serde_json::from_str(text).map_err(|e| format!("orientations: {e}"))?;
    let panoramas = file
        .features
        .into_iter()
        .enumerate()
        .map(|(index, feature)| {
            let p = feature.properties;

            GridPanorama {
                id: p.id.unwrap_or(Id::Number(index as f64)),
                position: [0, 1, 2].map(|k| feature.geometry.coordinates.get(k).copied().unwrap_or(0.0)),
                attitude: [p.heading, p.pitch, p.roll],
            }
        })
        .collect();
    let CrsName { name, code } = file.crs.unwrap_or_default().properties;
    let crs = match (name, code) {
        (Some(name), _) => name,
        (None, Value::Null) => DEFAULT_CRS.to_owned(),
        (None, code) => {
            epsg(&code).ok_or_else(|| format!("orientations: a CRS of code {code} (an EPSG code is read)"))?
        }
    };

    Ok(PanoramaOrientations { crs, panoramas })
}

/// The CRS of an EPSG code: a number, or a text of its digits, after `EPSG:` or not. None for any other value
fn epsg(code: &Value) -> Option<String> {
    let number = match code {
        Value::String(text) => text.strip_prefix("EPSG:").unwrap_or(text).parse().ok(),
        code => code.as_u64(),
    }?;

    Some(format!("EPSG:{number}"))
}

/// A panorama's heading from true north (0 to 360 degrees) and its frame to east, north, up (row-major), from the
/// vehicle's heading, pitch and roll in the grid (`attitude`, degrees) and the bearing of the grid's north where it
/// stands (`grid_north`, degrees clockwise from true north)
#[must_use]
pub fn to_true_north(attitude: [f64; 3], grid_north: f64) -> (f64, [f64; 9]) {
    let [heading, pitch, roll] = attitude;
    let true_north = Attitude { heading, pitch, roll }.true_north(grid_north.to_radians());

    (
        true_north.heading.rem_euclid(360.0),
        true_north.rotation().transpose().to_cols_array(),
    )
}

/// The cameras of a calibration file (a JSON array)
///
/// # Errors
///
/// When the text is not such an array
pub fn calibrations(text: &str) -> Result<Vec<CameraCalibration>, String> {
    serde_json::from_str(text).map_err(|e| format!("calibrations: {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_photo_camera_faces_its_heading() {
        let camera = CameraCalibration::photo(90.0).camera();
        // Facing east: the camera's z (ahead) is east
        let ahead = camera.rotation.transpose() * DVec3::Z;

        assert!((ahead - DVec3::X).length() < 1e-12);
        assert_eq!(camera.intrinsics, [0.0; 4]);
        assert_eq!(camera.limits[1], f32::MAX);
    }

    #[test]
    fn the_files_panoramas_and_its_crs_lambert_93_by_default() {
        let text = r#"{"features":[{"geometry":{"coordinates":[2.0,48.0,30.0]},"properties":{"heading":10}}]}"#;
        let read = orientations(text).unwrap();

        assert_eq!(read.crs, DEFAULT_CRS);
        assert_eq!(read.panoramas[0].position, [2.0, 48.0, 30.0]);
        assert_eq!(read.panoramas[0].attitude, [10.0, 0.0, 0.0]);
        assert_eq!(read.panoramas[0].id, Id::Number(0.0));
        let named = r#"{"crs":{"properties":{"name":"EPSG:4326"}},"features":[]}"#;

        assert_eq!(orientations(named).unwrap().crs, "EPSG:4326");
        // iTowns' Paris sample: an EPSG code, no name
        let coded = r#"{"crs":{"type":"EPSG","properties":{"code":2154}},"features":[]}"#;

        assert_eq!(orientations(coded).unwrap().crs, "EPSG:2154");
        assert_eq!(orientations(&coded.replace("2154", "32631")).unwrap().crs, "EPSG:32631");
        for text in ["\"32631\"", "\"EPSG:32631\""] {
            assert_eq!(orientations(&coded.replace("2154", text)).unwrap().crs, "EPSG:32631");
        }
        // A code that cannot be read is an error: taken as no code, the panoramas would be placed in Lambert-93
        for unreadable in ["[32631]", "\"IGNF:LAMB93\"", "-1"] {
            let error = orientations(&coded.replace("2154", unreadable)).unwrap_err();

            assert!(error.contains("EPSG"), "{error}");
        }
    }

    #[test]
    fn a_heading_in_the_grid_turned_to_true_north_by_the_grid_north() {
        let (heading, rotation) = to_true_north([350.0, 0.0, 0.0], 15.0);

        assert!((heading - 5.0).abs() < 1e-9);
        // The same as a heading of 5° from the true north
        let (_, expected) = to_true_north([5.0, 0.0, 0.0], 0.0);

        assert!(
            rotation.iter().zip(expected).all(|(a, b)| (a - b).abs() < 1e-12),
            "{rotation:?}"
        );
    }
}
