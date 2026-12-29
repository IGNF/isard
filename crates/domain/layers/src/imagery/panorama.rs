//! Panoramas: the oriented images of a street-level panorama (a vehicle's cameras around one position, or a 360° photo:
//! one equirectangular camera) projected onto the scene. What the page sets (where the panorama is, how it is turned,
//! its cameras with their intrinsics and radial distortion), and each camera's matrix from the local frame of a view.
//! The engines sample the images over the screen

use super::read::CameraCalibration;
use glam::{DMat3, DMat4, DVec3};
use isard_graphic_engine::renderer::projections::panorama::{CameraFrame, PanoramaFrame};
use isard_map::camera::View;
use isard_rhi::memory::Object;

/// Cameras of a panorama at most
pub use isard_graphic_engine::renderer::projections::panorama::CAMERAS;
/// Metres around the panorama its images color, seen from above (the street it was taken in)
pub const REACH_FROM_ABOVE: f64 = 40.0;

/// A camera of the panorama, as given
#[derive(Clone, Copy, Debug)]
pub struct Camera {
    /// Panorama frame to camera (x right, y down, z forward)
    pub rotation: DMat3,
    /// In the panorama frame, metres
    pub position: DVec3,
    /// Focal x, y, center x, y (pixels); a focal of 0: a 360° camera, its image equirectangular
    pub intrinsics: [f32; 4],
    /// Skew, width, height
    pub size: [f32; 3],
    /// Principal point of the distortion x, y, its r³ and r⁵ coefficients
    pub distortion: [f32; 4],
    /// The r⁷ coefficient and the square of the distortion's limit (`f32::MAX`: none)
    pub limits: [f32; 2],
}

/// What the page set: where the panorama is, how it is turned, its cameras
#[derive(Clone, Debug)]
pub struct Settings {
    /// Longitude, latitude (degrees), ellipsoidal height (metres)
    pub position: DVec3,
    /// Panorama frame to east, north, up
    pub rotation: DMat3,
    /// Its cameras (`CAMERAS` at most)
    pub cameras: Vec<Camera>,
    /// Metres of the backdrop sphere
    pub radius: f64,
    /// The images' opacity (0-1)
    pub opacity: f32,
}

impl Settings {
    /// At `lon`, `lat` (degrees) and `height` (metres above the ellipsoid), turned by `rotation` (9 numbers,
    /// row-major: its frame to east, north, up), its `cameras` (`CAMERAS` at most), a backdrop sphere of `radius`
    /// metres, at `opacity`
    ///
    /// # Errors
    ///
    /// When `rotation` holds fewer than 9 numbers
    pub fn new(
        (lon, lat, height): (f64, f64, f64),
        rotation: &[f64],
        cameras: &[CameraCalibration],
        radius: f64,
        opacity: f32,
    ) -> Result<Self, &'static str> {
        let Some(rows) = rotation.first_chunk::<9>() else {
            return Err("setPanorama: a rotation of 9 numbers expected");
        };

        Ok(Self {
            position: DVec3::new(lon, lat, height),
            rotation: DMat3::from_cols_array(rows).transpose(),
            cameras: cameras.iter().take(CAMERAS).map(CameraCalibration::camera).collect(),
            radius: if radius.is_finite() && radius > 0.0 {
                radius
            } else {
                1000.0
            },
            opacity: opacity.clamp(0.0, 1.0),
        })
    }

    /// Each camera's matrix from the local frame's offsets to the panorama (pixels) to the camera (metres), through
    /// east-north-up, the panorama frame, the camera; `to_enu` takes the local frame to the panorama's east-north-up
    /// frame (metres)
    #[must_use]
    pub fn camera_matrices(&self, to_enu: &DMat4) -> Vec<DMat4> {
        let offset = DMat4::from_mat3(DMat3::from_cols(
            to_enu.x_axis.truncate(),
            to_enu.y_axis.truncate(),
            to_enu.z_axis.truncate(),
        ));

        self.cameras
            .iter()
            .map(|c| {
                let rotation = c.rotation * self.rotation.transpose();

                DMat4::from_mat3(rotation) * DMat4::from_translation(-(self.rotation * c.position)) * offset
            })
            .collect()
    }

    /// What the pass reads of a frame seen from `view` on a canvas of `canvas` (device pixels), its cameras put into
    /// `cameras`; `street`: the camera at street level, the images reaching the backdrop (from above, only the street
    /// within `REACH_FROM_ABOVE`); `camera_depth` the camera's depth of the solid scene
    #[must_use]
    pub fn frame<'a>(
        &self,
        cameras: &'a mut Vec<CameraFrame>,
        (view, canvas, street): (&View, (u32, u32), bool),
        camera_depth: Object,
    ) -> PanoramaFrame<'a> {
        let per_metre = view.pixels_per_metre(self.position.y);
        // The panorama's east-north-up frame (metres) in the local frame (pixels), and back
        let enu = view.enu_matrix(self.position);
        let reach = if street { self.radius } else { REACH_FROM_ABOVE };
        let matrices = self.camera_matrices(&enu.inverse());

        cameras.clear();
        cameras.extend(self.cameras.iter().zip(matrices).map(|(camera, matrix)| CameraFrame {
            matrix,
            intrinsics: camera.intrinsics,
            size: camera.size,
            distortion: camera.distortion,
            limits: camera.limits,
        }));

        PanoramaFrame {
            inverse: view.inverse,
            center: enu.transform_point3(DVec3::ZERO),
            reach: (self.radius * per_metre, reach * per_metre),
            backdrop: street,
            canvas,
            opacity: self.opacity,
            cameras,
            camera_depth,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cameras_as_calibrated() {
        let identity = [1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0];
        let camera = CameraCalibration {
            id: super::super::read::Id::Number(1.0),
            rotation: identity,
            position: [0.0, 0.0, 2.0],
            projection: [1000.0, 0.0, 960.0, 0.0, 1000.0, 540.0, 0.0, 0.0, 1.0],
            size: [1920.0, 1080.0],
            distortion: None,
        };
        let s = Settings::new((2.0, 48.0, 50.0), &identity, &[camera], f64::NAN, 2.0).expect("a rotation");

        assert_eq!(s.cameras.len(), 1);
        assert_eq!(s.cameras[0].limits[1], f32::MAX);
        assert!((s.radius - 1000.0).abs() < 1e-12 && (s.opacity - 1.0).abs() < 1e-6);
        assert!(Settings::new((0.0, 0.0, 0.0), &[1.0], &[], 1.0, 1.0).is_err());

        // A camera 2 m up the panorama: a point 2 m up is its origin
        let m = s.camera_matrices(&DMat4::IDENTITY)[0];

        assert!(m.transform_point3(DVec3::new(0.0, 0.0, 2.0)).length() < 1e-12);
    }
}
