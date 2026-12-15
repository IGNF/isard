//! A calibrated panorama set's files read (Stereopolis, the iTowns immersive examples): the orientations, GeoJSON
//! points in a projected CRS (each panorama's place, its id and the vehicle's heading, pitch and roll in the CRS's grid),
//! and the calibration of the vehicle's cameras (rotation and position in the panorama frame, intrinsics, `MicMac`'s
//! radial distortion). Each panorama's attitude is turned to true north by `isard-geodesy`. A 360° photo's camera is a
//! calibration too, its focal 0 (an equirectangular image).

use super::panorama::Camera;
use glam::{DMat3, DVec2, DVec3};
use isard_geodesy::crs::Crs;
use isard_geodesy::orientation::Attitude;
use isard_geodesy::proj4;
use serde::{Deserialize, Serialize};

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
#[cfg_attr(isard_api, api(record, module = "imagery", json))]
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
#[cfg_attr(isard_api, api(record, module = "imagery", json, name = "CameraDistortion"))]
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

/// A panorama of the orientations file: where it is, which way it faces, its frame
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(isard_api, api(record, module = "imagery", json))]
pub struct PanoramaPlace {
    /// Its id in the images' URLs (`{panoId}`), its order in the file without one
    #[cfg_attr(isard_api, api(ts = "number | string"))]
    pub id: Id,
    /// Longitude, latitude (degrees)
    #[cfg_attr(isard_api, api(ts = "LonLat"))]
    pub lon_lat: [f64; 2],
    /// Metres, as the file gives it (above the geoid in Lambert-93)
    pub altitude: f64,
    /// The vehicle's heading, degrees clockwise from true north
    pub heading: f64,
    /// The panorama frame to east, north, up, row-major: the vehicle's attitude turned to true north
    pub rotation: [f64; 9],
}

/// The panoramas of an orientations file, and the CRS their positions were read in
#[derive(Clone, Debug, PartialEq, Serialize)]
#[cfg_attr(isard_api, api(record, module = "imagery", json))]
pub struct PanoramaPlaces {
    /// Its name: the page's, else the GeoJSON's `crs` member, else `EPSG:2154`
    pub crs: String,
    /// In the file's order
    #[cfg_attr(isard_api, api(ts = "PanoramaPlace[]"))]
    pub panoramas: Vec<PanoramaPlace>,
}

#[derive(Deserialize)]
struct Orientations {
    crs: Option<NamedCrs>,
    features: Vec<Feature>,
}

#[derive(Deserialize)]
struct NamedCrs {
    properties: CrsName,
}

#[derive(Deserialize)]
struct CrsName {
    name: String,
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

/// The panoramas of an orientations file (GeoJSON points), their positions in `crs` (else the file's, else
/// Lambert-93): a CRS the page registered (`registered`, by name, over a built-in one of that name), a CRS name built
/// into `isard-geodesy` or a proj4 definition
///
/// # Errors
///
/// When the text is not such a GeoJSON or its CRS is not known
pub fn orientations(text: &str, crs: Option<&str>, registered: &[(String, Crs)]) -> Result<PanoramaPlaces, String> {
    let file: Orientations = serde_json::from_str(text).map_err(|e| format!("orientations: {e}"))?;
    let name = crs
        .map(str::to_owned)
        .or_else(|| file.crs.map(|crs| crs.properties.name))
        .unwrap_or_else(|| DEFAULT_CRS.to_owned());
    let projection = registered
        .iter()
        .find(|(registered, _)| *registered == name)
        .map(|(_, crs)| *crs)
        .or_else(|| Crs::from_name(&name))
        .or_else(|| proj4::parse(&name).ok())
        .ok_or_else(|| format!("orientations: unknown CRS {name}"))?;
    let panoramas = file
        .features
        .into_iter()
        .enumerate()
        .map(|(index, feature)| {
            let [x, y, altitude] = [0, 1, 2].map(|k| feature.geometry.coordinates.get(k).copied().unwrap_or(0.0));
            let lon_lat = projection.inverse(DVec2::new(x, y));
            let p = feature.properties;
            let in_grid = Attitude {
                heading: p.heading,
                pitch: p.pitch,
                roll: p.roll,
            };
            // The file's attitude counts from the grid's north
            let true_north = in_grid.true_north(projection.convergence(lon_lat.x, lon_lat.y));

            PanoramaPlace {
                id: p.id.unwrap_or(Id::Number(index as f64)),
                lon_lat: lon_lat.to_array(),
                altitude,
                heading: true_north.heading.rem_euclid(360.0),
                rotation: true_north.rotation().transpose().to_cols_array(),
            }
        })
        .collect();

    Ok(PanoramaPlaces { crs: name, panoramas })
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
    fn positions_read_in_the_files_crs_by_default() {
        let text = r#"{"features":[{"geometry":{"coordinates":[2.0,48.0,30.0]},"properties":{"heading":10}}]}"#;
        let places = orientations(text, Some("EPSG:4326"), &[]).unwrap();

        assert_eq!(places.panoramas[0].lon_lat, [2.0, 48.0]);
        assert_eq!(places.panoramas[0].id, Id::Number(0.0));
        assert!((places.panoramas[0].heading - 10.0).abs() < 1e-9);
        assert!(orientations(text, Some("EPSG:1"), &[]).is_err());
        assert_eq!(orientations(text, None, &[]).unwrap().crs, DEFAULT_CRS);
    }

    #[test]
    fn a_crs_the_page_registered_reads_the_positions() {
        let text =
            r#"{"crs":{"properties":{"name":"EPSG:1"}},"features":[{"geometry":{"coordinates":[2.0,48.0,30.0]}}]}"#;
        let registered = [("EPSG:1".to_owned(), Crs::from_name("EPSG:4326").unwrap())];
        let places = orientations(text, None, &registered).unwrap();

        assert_eq!(places.crs, "EPSG:1");
        assert_eq!(places.panoramas[0].lon_lat, [2.0, 48.0]);
    }
}
