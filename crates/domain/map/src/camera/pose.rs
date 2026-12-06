//! Where a camera stands, in the application's terms: what the camera methods take and give, what the flights and
//! the controls move between

use super::Camera;
use isard_geodesy::crs::lon_lat;

/// Where a camera stands, as the application gives it: longitude and latitude (degrees), zoom, pitch and bearing
/// (degrees)
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pose {
    /// Longitude (degrees)
    pub lon: f64,
    /// Latitude (degrees)
    pub lat: f64,
    /// Zoom level
    pub zoom: f64,
    /// Pitch (degrees, 0 straight down)
    pub pitch: f64,
    /// Bearing (degrees clockwise from north)
    pub bearing: f64,
}

impl Pose {
    /// Where `camera` stands, its center in degrees
    #[must_use]
    pub fn of(camera: &Camera) -> Self {
        let center = lon_lat(camera.center);

        Self {
            lon: center.x,
            lat: center.y,
            zoom: camera.zoom,
            pitch: camera.pitch,
            bearing: camera.bearing,
        }
    }
}
